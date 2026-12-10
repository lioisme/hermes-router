//! 凭证服役状态(TELLURIUM H2.2 / TELLURIUM_V1)。
//!
//! 三态闭集:`active`(可选中)/ `cooling`(TTL 前不选中)/ `disabled`(永不选中,
//! 人工重新启用)。写入按 `FailureClass` 决策,而不是二元成功/失败:
//! * `Credential`(401/403/invalid key)→ disabled(auth_rejected);
//! * `Billing`(402/insufficient_quota)→ disabled(billing_exhausted);
//! * `Quota`(429 限流)→ cooling,线性 N/2N/3N,连续达到上限 → disabled;
//! * 其余类别(模型/上游宕机/传输/客户端)→ 本表零写入(由模型/接入点/渠道层处理)。
//!
//! 成功 = 一次校验通过:`last_success_at` 推进、streak/cooldown 清零、状态回
//! active;稳态行不重复写(WAL 热路径零写放大)。

use std::collections::{HashMap, HashSet};

use hermes_core_drivers::fault::FailureClass;
use hermes_core_routing::resilience::{HealthAction, ResilienceParams};
use sqlx::SqlitePool;

/// 管理端/路由读模型(零密文)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HealthSnapshot {
    pub state: String,
    pub reason: String,
    pub cooldown_until: Option<i64>,
    pub failure_streak: i64,
    pub cooldown_count: i64,
    pub last_success_at: Option<i64>,
    pub last_failure_at: Option<i64>,
    pub updated_at: i64,
}

impl HealthSnapshot {
    /// cooling 是否仍在生效(`disabled` 恒 true)。
    pub fn is_blocked(&self, now: i64) -> bool {
        match self.state.as_str() {
            "disabled" => true,
            "cooling" => self.cooldown_until.is_some_and(|t| t > now),
            _ => false,
        }
    }
}

fn disable_reason(class: FailureClass) -> Option<&'static str> {
    match class {
        FailureClass::Credential => Some("auth_rejected"),
        FailureClass::Billing => Some("billing_exhausted"),
        _ => None,
    }
}

/// 失败归类 → 状态写点。非凭证性失败(模型/上游 5xx/传输/客户端)零写入。
pub async fn record_failure(
    pool: &SqlitePool,
    credential_id: i64,
    class: FailureClass,
    retry_after: Option<u32>,
    now: i64,
    params: &ResilienceParams,
) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let existing: Option<(String, i64, i64)> = sqlx::query_as(
        "SELECT state, failure_streak, cooldown_count FROM provider_credential_health \
         WHERE credential_id = ?",
    )
    .bind(credential_id)
    .fetch_optional(&mut *tx)
    .await?;
    let (state, streak, count) = existing.unwrap_or_else(|| ("active".into(), 0, 0));

    // 已熔断凭证是人工恢复域:后续失败不得把它降级成 cooling(否则会绕过人工)。
    if state == "disabled" {
        tx.commit().await?;
        return Ok(());
    }

    if let Some(reason) = disable_reason(class) {
        sqlx::query(
            "INSERT INTO provider_credential_health \
             (credential_id, state, reason, cooldown_until, failure_streak, cooldown_count, \
              last_failure_at, updated_at) \
             VALUES (?1, 'disabled', ?2, NULL, 1, 0, ?3, ?3) \
             ON CONFLICT(credential_id) DO UPDATE SET \
                 state = 'disabled', reason = excluded.reason, cooldown_until = NULL, \
                 failure_streak = provider_credential_health.failure_streak + 1, \
                 cooldown_count = 0, last_failure_at = excluded.last_failure_at, \
                 updated_at = excluded.updated_at",
        )
        .bind(credential_id)
        .bind(reason)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        return Ok(());
    }

    if class != FailureClass::Quota {
        // 模型不存在/上游宕机/传输/客户端错误:不属于凭证健康域。
        tx.commit().await?;
        return Ok(());
    }

    let streak = streak + 1;
    match params.health_action(streak, count, retry_after.map(u64::from)) {
        HealthAction::None => {
            sqlx::query(
                "UPDATE provider_credential_health SET failure_streak = ?, \
                 last_failure_at = ?, updated_at = ? WHERE credential_id = ?",
            )
            .bind(streak)
            .bind(now)
            .bind(now)
            .bind(credential_id)
            .execute(&mut *tx)
            .await?;
        }
        HealthAction::Cool { secs, count } => {
            sqlx::query(
                "INSERT INTO provider_credential_health \
                 (credential_id, state, reason, cooldown_until, failure_streak, cooldown_count, \
                  last_failure_at, updated_at) \
                 VALUES (?1, 'cooling', 'rate_limited', ?2, ?3, ?4, ?5, ?5) \
                 ON CONFLICT(credential_id) DO UPDATE SET \
                     state = 'cooling', reason = 'rate_limited', \
                     cooldown_until = excluded.cooldown_until, \
                     failure_streak = excluded.failure_streak, \
                     cooldown_count = excluded.cooldown_count, \
                     last_failure_at = excluded.last_failure_at, \
                     updated_at = excluded.updated_at",
            )
            .bind(credential_id)
            .bind(now.saturating_add(secs.min(i64::MAX as u64) as i64))
            .bind(streak)
            .bind(count)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        }
        HealthAction::Disable => {
            sqlx::query(
                "INSERT INTO provider_credential_health \
                 (credential_id, state, reason, cooldown_until, failure_streak, cooldown_count, \
                  last_failure_at, updated_at) \
                 VALUES (?1, 'disabled', 'repeated_failures', NULL, ?2, ?3, ?4, ?4) \
                 ON CONFLICT(credential_id) DO UPDATE SET \
                     state = 'disabled', reason = 'repeated_failures', cooldown_until = NULL, \
                     failure_streak = excluded.failure_streak, \
                     cooldown_count = excluded.cooldown_count, \
                     last_failure_at = excluded.last_failure_at, \
                     updated_at = excluded.updated_at",
            )
            .bind(credential_id)
            .bind(streak)
            .bind(count)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        }
    }
    tx.commit().await?;
    Ok(())
}

/// 成功 = 校验通过:状态回 active、冷却清空、streak/cooldown 清零。
///
/// 稳态 active 行(无失败计数、最近成功 < 60s)不写库:成功是热路径,健康表
/// 只在第一次成功/失败后需要落事实。
pub async fn record_success(
    pool: &SqlitePool,
    credential_id: i64,
    now: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO provider_credential_health \
             (credential_id, state, reason, cooldown_until, failure_streak, cooldown_count, \
              last_success_at, updated_at) \
         VALUES (?1, 'active', '', NULL, 0, 0, ?2, ?2) \
         ON CONFLICT(credential_id) DO UPDATE SET \
             state = 'active', \
             reason = '', \
             cooldown_until = NULL, \
             failure_streak = 0, \
             cooldown_count = 0, \
             last_success_at = excluded.last_success_at, \
             updated_at = excluded.updated_at \
         WHERE provider_credential_health.state != 'disabled' \
           AND (provider_credential_health.state != 'active' \
            OR provider_credential_health.failure_streak > 0 \
            OR provider_credential_health.cooldown_count > 0 \
            OR provider_credential_health.last_success_at IS NULL \
            OR provider_credential_health.last_success_at < excluded.last_success_at - 60)",
    )
    .bind(credential_id)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(())
}

/// 选中排除集:`disabled` 恒排除;`cooling` 仅在到期前排除。
/// 返回 `(blocked, cooling_only)` —— 后者供调用方在全冷却时 fail-open。
pub async fn blocked_ids(
    pool: &SqlitePool,
    credential_ids: &[i64],
    now: i64,
) -> Result<(HashSet<i64>, HashSet<i64>), sqlx::Error> {
    if credential_ids.is_empty() {
        return Ok(Default::default());
    }
    let ids = serde_json::json!(credential_ids).to_string();
    let rows: Vec<(i64, String, Option<i64>)> = sqlx::query_as(
        "SELECT credential_id, state, cooldown_until FROM provider_credential_health \
         WHERE credential_id IN (SELECT value FROM json_each(?))",
    )
    .bind(ids)
    .fetch_all(pool)
    .await?;
    let mut blocked = HashSet::new();
    let mut cooling_only = HashSet::new();
    for (id, state, until) in rows {
        match state.as_str() {
            "disabled" => {
                blocked.insert(id);
            }
            "cooling" if until.is_some_and(|t| t > now) => {
                blocked.insert(id);
                cooling_only.insert(id);
            }
            _ => {}
        }
    }
    Ok((blocked, cooling_only))
}

/// 批量健康快照(管理端列表/详情;缺行 = 从未失败,按 active 呈现由调用方决定)。
pub async fn snapshots(
    pool: &SqlitePool,
    credential_ids: &[i64],
) -> Result<HashMap<i64, HealthSnapshot>, sqlx::Error> {
    type HealthRow = (
        i64,
        String,
        String,
        Option<i64>,
        i64,
        i64,
        Option<i64>,
        Option<i64>,
        i64,
    );
    if credential_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let ids = serde_json::json!(credential_ids).to_string();
    let rows: Vec<HealthRow> = sqlx::query_as(
        "SELECT credential_id, state, reason, cooldown_until, failure_streak, cooldown_count, \
                last_success_at, last_failure_at, updated_at \
         FROM provider_credential_health \
         WHERE credential_id IN (SELECT value FROM json_each(?))",
    )
    .bind(ids)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(
            |(
                id,
                state,
                reason,
                cooldown_until,
                failure_streak,
                cooldown_count,
                last_success_at,
                last_failure_at,
                updated_at,
            )| {
                (
                    id,
                    HealthSnapshot {
                        state,
                        reason,
                        cooldown_until,
                        failure_streak,
                        cooldown_count,
                        last_success_at,
                        last_failure_at,
                        updated_at,
                    },
                )
            },
        )
        .collect())
}

/// 人工重置(启用/校验成功/管理端恢复):清空失败记忆与冷却。
pub async fn reset(pool: &SqlitePool, credential_id: i64, now: i64) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO provider_credential_health \
         (credential_id, state, reason, cooldown_until, failure_streak, cooldown_count, updated_at) \
         VALUES (?1, 'active', '', NULL, 0, 0, ?2) \
         ON CONFLICT(credential_id) DO UPDATE SET \
             state = 'active', reason = '', cooldown_until = NULL, failure_streak = 0, \
             cooldown_count = 0, updated_at = excluded.updated_at",
    )
    .bind(credential_id)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(())
}

/// 维护闸:冷却 TTL 到期的行回 active(保留 streak/cooldown_count,
/// 下一次失败仍按连续冷却次数升级)。
pub async fn sweep_expired(pool: &SqlitePool, now: i64) -> Result<u64, sqlx::Error> {
    let result = sqlx::query(
        "UPDATE provider_credential_health SET state = 'active', cooldown_until = NULL, \
         updated_at = ? WHERE state = 'cooling' AND cooldown_until IS NOT NULL \
         AND cooldown_until <= ?",
    )
    .bind(now)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(result.rows_affected())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::sqlite::SqlitePoolOptions;

    async fn pool() -> SqlitePool {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::raw_sql(crate::db_init::BASELINE_SQL)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO channels (id, slug) VALUES (1, 't')")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO channel_credentials (id, channel_id, key_cipher) VALUES (1, 1, x'00')",
        )
        .execute(&pool)
        .await
        .unwrap();
        pool
    }

    fn params() -> ResilienceParams {
        ResilienceParams::default()
    }

    #[tokio::test]
    async fn auth_failure_disables_until_reset() {
        let pool = pool().await;
        record_failure(&pool, 1, FailureClass::Credential, None, 100, &params())
            .await
            .unwrap();
        let (blocked, _) = blocked_ids(&pool, &[1], 101).await.unwrap();
        assert!(blocked.contains(&1));
        let snap = snapshots(&pool, &[1]).await.unwrap();
        assert_eq!(snap[&1].state, "disabled");
        assert_eq!(snap[&1].reason, "auth_rejected");

        // disabled 是人工恢复域:裸成功不得绕过(调用路径也不会选中它)。
        record_success(&pool, 1, 102).await.unwrap();
        assert!(blocked_ids(&pool, &[1], 103).await.unwrap().0.contains(&1));
        reset(&pool, 1, 104).await.unwrap();
        let (blocked, _) = blocked_ids(&pool, &[1], 105).await.unwrap();
        assert!(blocked.is_empty());
    }

    #[tokio::test]
    async fn billing_failure_disables_with_its_own_reason() {
        let pool = pool().await;
        record_failure(&pool, 1, FailureClass::Billing, None, 100, &params())
            .await
            .unwrap();
        let snap = snapshots(&pool, &[1]).await.unwrap();
        assert_eq!(snap[&1].state, "disabled");
        assert_eq!(snap[&1].reason, "billing_exhausted");
    }

    #[tokio::test]
    async fn rate_limit_is_linear_and_escalates_to_disabled() {
        let pool = pool().await;
        record_failure(&pool, 1, FailureClass::Quota, Some(120), 100, &params())
            .await
            .unwrap();
        let snap = snapshots(&pool, &[1]).await.unwrap();
        assert_eq!(snap[&1].state, "cooling");
        assert_eq!(snap[&1].cooldown_until, Some(220), "120 × 1");

        // 第二/第三次连续冷却:base 60 × 2/3 → 120/180。
        record_failure(&pool, 1, FailureClass::Quota, None, 400, &params())
            .await
            .unwrap();
        let snap = snapshots(&pool, &[1]).await.unwrap();
        assert_eq!(snap[&1].cooldown_count, 2);
        assert_eq!(snap[&1].cooldown_until, Some(520));

        record_failure(&pool, 1, FailureClass::Quota, None, 700, &params())
            .await
            .unwrap();
        let snap = snapshots(&pool, &[1]).await.unwrap();
        assert_eq!(snap[&1].cooldown_count, 3);
        assert_eq!(snap[&1].cooldown_until, Some(880));

        record_failure(&pool, 1, FailureClass::Quota, None, 1100, &params())
            .await
            .unwrap();
        record_failure(&pool, 1, FailureClass::Quota, None, 1500, &params())
            .await
            .unwrap();
        let (blocked, cooling) = blocked_ids(&pool, &[1], 1501).await.unwrap();
        assert!(blocked.contains(&1));
        assert!(!cooling.contains(&1), "熔断不是 cooling");
        let snap = snapshots(&pool, &[1]).await.unwrap();
        assert_eq!(snap[&1].state, "disabled");
        assert_eq!(snap[&1].reason, "repeated_failures");
    }

    #[tokio::test]
    async fn cooling_expiry_restores_eligibility_but_keeps_count() {
        let pool = pool().await;
        record_failure(&pool, 1, FailureClass::Quota, Some(60), 100, &params())
            .await
            .unwrap();
        let (blocked, _) = blocked_ids(&pool, &[1], 161).await.unwrap();
        assert!(blocked.is_empty(), "TTL 到期 = 恢复候选");
        let snap = snapshots(&pool, &[1]).await.unwrap();
        assert_eq!(snap[&1].cooldown_count, 1, "连续次数跨 TTL 保留");
        let swept = sweep_expired(&pool, 161).await.unwrap();
        assert_eq!(swept, 1);
        let snap = snapshots(&pool, &[1]).await.unwrap();
        assert_eq!(snap[&1].state, "active");
    }

    #[tokio::test]
    async fn non_credential_failures_do_not_penalize() {
        let pool = pool().await;
        for class in [
            FailureClass::ModelUnavailable,
            FailureClass::UpstreamServerError,
            FailureClass::Transport,
            FailureClass::Parse,
            FailureClass::InvalidPayload,
            FailureClass::UnsupportedParam,
            FailureClass::UpstreamRejected,
        ] {
            record_failure(&pool, 1, class, None, 100, &params())
                .await
                .unwrap();
        }
        let (blocked, _) = blocked_ids(&pool, &[1], 101).await.unwrap();
        assert!(blocked.is_empty());
        assert!(snapshots(&pool, &[1]).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn client_errors_do_not_penalize() {
        let pool = pool().await;
        for status in [400, 404, 422] {
            let _ = status;
            record_failure(&pool, 1, FailureClass::InvalidPayload, None, 100, &params())
                .await
                .unwrap();
        }
        let (blocked, _) = blocked_ids(&pool, &[1], 101).await.unwrap();
        assert!(blocked.is_empty());
    }

    #[tokio::test]
    async fn reset_clears_manual_disabled_state() {
        let pool = pool().await;
        record_failure(&pool, 1, FailureClass::Credential, None, 100, &params())
            .await
            .unwrap();
        reset(&pool, 1, 200).await.unwrap();
        let snap = snapshots(&pool, &[1]).await.unwrap();
        assert_eq!(snap[&1].state, "active");
        assert_eq!(snap[&1].failure_streak, 0);
    }

    #[tokio::test]
    async fn success_keeps_manual_disabled_untouched() {
        let pool = pool().await;
        record_failure(&pool, 1, FailureClass::Credential, None, 100, &params())
            .await
            .unwrap();
        // 人工重新启用必须先走 validate + reset;裸成功不得复活熔断。
        record_success(&pool, 1, 102).await.unwrap();
        let snap = snapshots(&pool, &[1]).await.unwrap();
        assert_eq!(
            snap[&1].state, "disabled",
            "disabled 只能由 reset/校验成功恢复"
        );
    }
}
