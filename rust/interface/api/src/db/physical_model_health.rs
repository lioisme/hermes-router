//! 上游模型服役状态(TELLURIUM_V1)。
//!
//! 与凭证/渠道解耦:只有 `ModelUnavailable`(模型不存在/不支持/未知模型)写本表。
//! 上游 5xx/传输/容量失败由接入点/渠道层处理;凭证 401/402/429 由凭证层处理。
//! 三态与凭证一致:`active` / `cooling`(TTL 前跳过)/ `disabled`(人工恢复)。

use std::collections::{HashMap, HashSet};

use hermes_core_drivers::fault::FailureClass;
use hermes_core_routing::resilience::{HealthAction, ResilienceParams};
use sqlx::SqlitePool;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelHealthSnapshot {
    pub state: String,
    pub reason: String,
    pub cooldown_until: Option<i64>,
    pub failure_streak: i64,
    pub cooldown_count: i64,
    pub last_success_at: Option<i64>,
    pub last_failure_at: Option<i64>,
    pub updated_at: i64,
}

/// 模型不可用 → 冷却/熔断。其余类别零写入(责任不在模型)。
pub async fn record_failure(
    pool: &SqlitePool,
    physical_model_id: i64,
    class: FailureClass,
    retry_after: Option<u32>,
    now: i64,
    params: &ResilienceParams,
) -> Result<(), sqlx::Error> {
    if class != FailureClass::ModelUnavailable {
        return Ok(());
    }
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let existing: Option<(String, i64, i64)> = sqlx::query_as(
        "SELECT state, failure_streak, cooldown_count FROM physical_model_health \
         WHERE physical_model_id = ?",
    )
    .bind(physical_model_id)
    .fetch_optional(&mut *tx)
    .await?;
    let (state, streak, count) = existing.unwrap_or_else(|| ("active".into(), 0, 0));
    if state == "disabled" {
        tx.commit().await?;
        return Ok(());
    }
    let streak = streak + 1;
    match params.health_action(streak, count, retry_after.map(u64::from)) {
        HealthAction::None => {
            sqlx::query(
                "UPDATE physical_model_health SET failure_streak = ?, \
                 last_failure_at = ?, updated_at = ? WHERE physical_model_id = ?",
            )
            .bind(streak)
            .bind(now)
            .bind(now)
            .bind(physical_model_id)
            .execute(&mut *tx)
            .await?;
        }
        HealthAction::Cool { secs, count } => {
            sqlx::query(
                "INSERT INTO physical_model_health \
                 (physical_model_id, state, reason, cooldown_until, failure_streak, cooldown_count, \
                  last_failure_at, updated_at) \
                 VALUES (?1, 'cooling', 'model_unavailable', ?2, ?3, ?4, ?5, ?5) \
                 ON CONFLICT(physical_model_id) DO UPDATE SET \
                     state = 'cooling', reason = 'model_unavailable', \
                     cooldown_until = excluded.cooldown_until, \
                     failure_streak = excluded.failure_streak, \
                     cooldown_count = excluded.cooldown_count, \
                     last_failure_at = excluded.last_failure_at, \
                     updated_at = excluded.updated_at",
            )
            .bind(physical_model_id)
            .bind(now.saturating_add(secs.min(i64::MAX as u64) as i64))
            .bind(streak)
            .bind(count)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        }
        HealthAction::Disable => {
            sqlx::query(
                "INSERT INTO physical_model_health \
                 (physical_model_id, state, reason, cooldown_until, failure_streak, cooldown_count, \
                  last_failure_at, updated_at) \
                 VALUES (?1, 'disabled', 'repeated_failures', NULL, ?2, ?3, ?4, ?4) \
                 ON CONFLICT(physical_model_id) DO UPDATE SET \
                     state = 'disabled', reason = 'repeated_failures', cooldown_until = NULL, \
                     failure_streak = excluded.failure_streak, \
                     cooldown_count = excluded.cooldown_count, \
                     last_failure_at = excluded.last_failure_at, \
                     updated_at = excluded.updated_at",
            )
            .bind(physical_model_id)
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

/// 成功 = 模型可用:清失败记忆;稳态行不写。
pub async fn record_success(
    pool: &SqlitePool,
    physical_model_id: i64,
    now: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO physical_model_health \
             (physical_model_id, state, reason, cooldown_until, failure_streak, cooldown_count, \
              last_success_at, updated_at) \
         VALUES (?1, 'active', '', NULL, 0, 0, ?2, ?2) \
         ON CONFLICT(physical_model_id) DO UPDATE SET \
             state = CASE WHEN physical_model_health.state = 'disabled' \
                          THEN 'disabled' ELSE 'active' END, \
             reason = CASE WHEN physical_model_health.state = 'disabled' \
                           THEN physical_model_health.reason ELSE '' END, \
             cooldown_until = CASE WHEN physical_model_health.state = 'disabled' \
                                   THEN physical_model_health.cooldown_until ELSE NULL END, \
             failure_streak = CASE WHEN physical_model_health.state = 'disabled' \
                                   THEN physical_model_health.failure_streak ELSE 0 END, \
             cooldown_count = CASE WHEN physical_model_health.state = 'disabled' \
                                   THEN physical_model_health.cooldown_count ELSE 0 END, \
             last_success_at = excluded.last_success_at, \
             updated_at = excluded.updated_at \
         WHERE physical_model_health.state != 'disabled' \
           AND (physical_model_health.state != 'active' \
            OR physical_model_health.failure_streak > 0 \
            OR physical_model_health.cooldown_count > 0 \
            OR physical_model_health.last_success_at IS NULL \
            OR physical_model_health.last_success_at < excluded.last_success_at - 60)",
    )
    .bind(physical_model_id)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(())
}

/// 选中排除集(disabled 恒排除;cooling 到期前排除)。缺行 = active。
pub async fn blocked_ids(
    pool: &SqlitePool,
    physical_model_ids: &[i64],
    now: i64,
) -> Result<HashSet<i64>, sqlx::Error> {
    if physical_model_ids.is_empty() {
        return Ok(HashSet::new());
    }
    let ids = serde_json::json!(physical_model_ids).to_string();
    let rows: Vec<(i64, String, Option<i64>)> = sqlx::query_as(
        "SELECT physical_model_id, state, cooldown_until FROM physical_model_health \
         WHERE physical_model_id IN (SELECT value FROM json_each(?))",
    )
    .bind(ids)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|(id, state, until)| match state.as_str() {
            "disabled" => Some(id),
            "cooling" if until.is_some_and(|t| t > now) => Some(id),
            _ => None,
        })
        .collect())
}

pub async fn snapshots(
    pool: &SqlitePool,
    physical_model_ids: &[i64],
) -> Result<HashMap<i64, ModelHealthSnapshot>, sqlx::Error> {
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
    if physical_model_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let ids = serde_json::json!(physical_model_ids).to_string();
    let rows: Vec<HealthRow> = sqlx::query_as(
        "SELECT physical_model_id, state, reason, cooldown_until, failure_streak, \
                cooldown_count, last_success_at, last_failure_at, updated_at \
         FROM physical_model_health \
         WHERE physical_model_id IN (SELECT value FROM json_each(?))",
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
                    ModelHealthSnapshot {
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

pub async fn reset(pool: &SqlitePool, physical_model_id: i64, now: i64) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO physical_model_health \
         (physical_model_id, state, reason, cooldown_until, failure_streak, cooldown_count, updated_at) \
         VALUES (?1, 'active', '', NULL, 0, 0, ?2) \
         ON CONFLICT(physical_model_id) DO UPDATE SET \
             state = 'active', reason = '', cooldown_until = NULL, failure_streak = 0, \
             cooldown_count = 0, updated_at = excluded.updated_at",
    )
    .bind(physical_model_id)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn sweep_expired(pool: &SqlitePool, now: i64) -> Result<u64, sqlx::Error> {
    let result = sqlx::query(
        "UPDATE physical_model_health SET state = 'active', cooldown_until = NULL, \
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
            "INSERT INTO physical_models (id, channel_id, vendor_model_id) VALUES (1, 1, 'm')",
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
    async fn model_unavailable_cools_only_the_model() {
        let pool = pool().await;
        record_failure(
            &pool,
            1,
            FailureClass::ModelUnavailable,
            None,
            100,
            &params(),
        )
        .await
        .unwrap();
        let blocked = blocked_ids(&pool, &[1], 101).await.unwrap();
        assert!(blocked.contains(&1));
        let snap = snapshots(&pool, &[1]).await.unwrap();
        assert_eq!(snap[&1].state, "cooling");
        assert_eq!(snap[&1].cooldown_until, Some(160));
    }

    #[tokio::test]
    async fn other_failures_do_not_penalize_the_model() {
        let pool = pool().await;
        for class in [
            FailureClass::Credential,
            FailureClass::Quota,
            FailureClass::UpstreamServerError,
            FailureClass::Transport,
            FailureClass::InvalidPayload,
        ] {
            record_failure(&pool, 1, class, None, 100, &params())
                .await
                .unwrap();
        }
        assert!(blocked_ids(&pool, &[1], 101).await.unwrap().is_empty());
        assert!(snapshots(&pool, &[1]).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn repeated_model_failures_escalate_to_disabled() {
        let pool = pool().await;
        for i in 0..4 {
            record_failure(
                &pool,
                1,
                FailureClass::ModelUnavailable,
                None,
                100 + i * 1000,
                &params(),
            )
            .await
            .unwrap();
        }
        let snap = snapshots(&pool, &[1]).await.unwrap();
        assert_eq!(snap[&1].cooldown_count, 4);
        record_failure(
            &pool,
            1,
            FailureClass::ModelUnavailable,
            None,
            5000,
            &params(),
        )
        .await
        .unwrap();
        let snap = snapshots(&pool, &[1]).await.unwrap();
        assert_eq!(snap[&1].state, "disabled");
        assert_eq!(snap[&1].reason, "repeated_failures");
    }

    #[tokio::test]
    async fn success_and_reset_clear_the_model() {
        let pool = pool().await;
        record_failure(
            &pool,
            1,
            FailureClass::ModelUnavailable,
            None,
            100,
            &params(),
        )
        .await
        .unwrap();
        record_success(&pool, 1, 200).await.unwrap();
        let snap = snapshots(&pool, &[1]).await.unwrap();
        assert_eq!(snap[&1].state, "active");
        record_failure(
            &pool,
            1,
            FailureClass::ModelUnavailable,
            None,
            300,
            &params(),
        )
        .await
        .unwrap();
        reset(&pool, 1, 400).await.unwrap();
        let snap = snapshots(&pool, &[1]).await.unwrap();
        assert_eq!(snap[&1].state, "active");
        assert_eq!(snap[&1].failure_streak, 0);
    }

    #[tokio::test]
    async fn disabled_model_is_not_revived_by_success() {
        let pool = pool().await;
        for i in 0..5 {
            record_failure(
                &pool,
                1,
                FailureClass::ModelUnavailable,
                None,
                100 + i * 1000,
                &params(),
            )
            .await
            .unwrap();
        }
        record_success(&pool, 1, 9000).await.unwrap();
        let snap = snapshots(&pool, &[1]).await.unwrap();
        assert_eq!(snap[&1].state, "disabled");
    }
}
