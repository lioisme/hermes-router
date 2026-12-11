//! 平台模型关联路由的服役状态。
//!
//! 四态 = `active` / `cooling`(TTL) / `open`(TTL) / `retired`(永不自动恢复)。
//! 只有 `ModelUnavailable`(模型不存在/不支持)写本表；同一上游模型被多个平台
//! 模型引用时，只影响实际命中的那条关联路由。

use std::collections::{HashMap, HashSet};

use hermes_core_routing::resilience::{HealthAction, ResilienceParams};
use sqlx::{SqliteConnection, SqlitePool};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteHealthSnapshot {
    pub state: String,
    pub reason: String,
    pub cooldown_until: Option<i64>,
    pub failure_streak: i64,
    pub cooldown_count: i64,
    pub open_count: i64,
    pub last_success_at: Option<i64>,
    pub last_failure_at: Option<i64>,
    pub updated_at: i64,
}

const MAX_OPEN_EPISODES: i64 = 3;

fn open_ttl_secs(params: &ResilienceParams, retry_after: Option<u32>) -> u64 {
    params.cooldown_secs(params.max_cooldowns.max(1), retry_after.map(u64::from))
}

#[allow(clippy::too_many_arguments)]
async fn write_state(
    tx: &mut SqliteConnection,
    route_id: i64,
    state: &str,
    reason: &str,
    cooldown_until: Option<i64>,
    failure_streak: i64,
    cooldown_count: i64,
    open_count: i64,
    now: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO virtual_model_route_health \
         (route_id, state, reason, cooldown_until, failure_streak, cooldown_count, \
          open_count, last_failure_at, updated_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8) \
         ON CONFLICT(route_id) DO UPDATE SET \
             state = excluded.state, reason = excluded.reason, \
             cooldown_until = excluded.cooldown_until, \
             failure_streak = excluded.failure_streak, \
             cooldown_count = excluded.cooldown_count, \
             open_count = excluded.open_count, \
             last_failure_at = excluded.last_failure_at, \
             updated_at = excluded.updated_at",
    )
    .bind(route_id)
    .bind(state)
    .bind(reason)
    .bind(cooldown_until)
    .bind(failure_streak)
    .bind(cooldown_count)
    .bind(open_count)
    .bind(now)
    .execute(tx)
    .await?;
    Ok(())
}

/// 模型不可用 → 冷却/熔断/退役。其余失败类别零写入。
pub async fn record_failure(
    pool: &SqlitePool,
    route_id: i64,
    retry_after: Option<u32>,
    now: i64,
    params: &ResilienceParams,
) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let existing: Option<(String, i64, i64, i64)> = sqlx::query_as(
        "SELECT state, failure_streak, cooldown_count, open_count \
         FROM virtual_model_route_health WHERE route_id = ?",
    )
    .bind(route_id)
    .fetch_optional(&mut *tx)
    .await?;
    let (state, streak, cooldown_count, open_count) =
        existing.unwrap_or_else(|| ("active".into(), 0, 0, 0));
    if state == "retired" {
        tx.commit().await?;
        return Ok(());
    }
    let streak = streak + 1;
    match params.health_action(streak, cooldown_count, retry_after.map(u64::from)) {
        HealthAction::None => {
            write_state(
                &mut tx,
                route_id,
                "active",
                "",
                None,
                streak,
                cooldown_count,
                open_count,
                now,
            )
            .await?;
        }
        HealthAction::Cool { secs, count } => {
            write_state(
                &mut tx,
                route_id,
                "cooling",
                "model_unavailable",
                Some(now.saturating_add(secs.min(i64::MAX as u64) as i64)),
                streak,
                count,
                open_count,
                now,
            )
            .await?;
        }
        HealthAction::Disable => {
            let next_open = open_count + 1;
            let (next_state, reason, until) = if next_open >= MAX_OPEN_EPISODES {
                ("retired", "repeated_failures", None)
            } else {
                (
                    "open",
                    "repeated_failures",
                    Some(now.saturating_add(open_ttl_secs(params, retry_after) as i64)),
                )
            };
            write_state(
                &mut tx, route_id, next_state, reason, until, streak, 0, next_open, now,
            )
            .await?;
        }
    }
    tx.commit().await?;
    Ok(())
}

pub async fn record_success(pool: &SqlitePool, route_id: i64, now: i64) -> Result<(), sqlx::Error> {
    let due: i64 = sqlx::query_scalar(
        "SELECT COALESCE((SELECT CASE WHEN state != 'retired' AND \
             (state != 'active' OR failure_streak > 0 OR cooldown_count > 0 OR open_count > 0 \
              OR last_success_at IS NULL OR last_success_at < ?2 - 60) \
             THEN 1 ELSE 0 END FROM virtual_model_route_health WHERE route_id = ?1), 1)",
    )
    .bind(route_id)
    .bind(now)
    .fetch_one(pool)
    .await?;
    if due == 0 {
        return Ok(());
    }
    sqlx::query(
        "INSERT INTO virtual_model_route_health \
             (route_id, state, reason, cooldown_until, failure_streak, cooldown_count, \
              open_count, last_success_at, updated_at) \
         VALUES (?1, 'active', '', NULL, 0, 0, 0, ?2, ?2) \
         ON CONFLICT(route_id) DO UPDATE SET \
             state = 'active', reason = '', cooldown_until = NULL, failure_streak = 0, \
             cooldown_count = 0, open_count = 0, \
             last_success_at = excluded.last_success_at, updated_at = excluded.updated_at \
         WHERE virtual_model_route_health.state != 'retired'",
    )
    .bind(route_id)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(())
}

/// 成功复位该上游模型关联的全部路由(成功是良性事实，宽复位不会误伤)。
pub async fn record_success_for_physical_model(
    pool: &SqlitePool,
    physical_model_id: i64,
    now: i64,
) -> Result<(), sqlx::Error> {
    let routes: Vec<i64> =
        sqlx::query_scalar("SELECT id FROM virtual_model_routes WHERE physical_model_id = ?")
            .bind(physical_model_id)
            .fetch_all(pool)
            .await?;
    for route_id in routes {
        record_success(pool, route_id, now).await?;
    }
    Ok(())
}

/// 选中排除集：retired 恒排除；cooling/open 在 TTL 到期前排除。
pub async fn blocked_ids(
    pool: &SqlitePool,
    route_ids: &[i64],
    now: i64,
) -> Result<HashSet<i64>, sqlx::Error> {
    if route_ids.is_empty() {
        return Ok(HashSet::new());
    }
    let ids = serde_json::json!(route_ids).to_string();
    let rows: Vec<(i64, String, Option<i64>)> = sqlx::query_as(
        "SELECT route_id, state, cooldown_until FROM virtual_model_route_health \
         WHERE route_id IN (SELECT value FROM json_each(?))",
    )
    .bind(ids)
    .fetch_all(pool)
    .await?;
    let mut blocked = HashSet::new();
    for (id, state, until) in rows {
        match state.as_str() {
            "retired" => {
                blocked.insert(id);
            }
            "cooling" | "open" if until.is_some_and(|t| t > now) => {
                blocked.insert(id);
            }
            _ => {}
        }
    }
    Ok(blocked)
}

pub async fn snapshots(
    pool: &SqlitePool,
    route_ids: &[i64],
) -> Result<HashMap<i64, RouteHealthSnapshot>, sqlx::Error> {
    type Row = (
        i64,
        String,
        String,
        Option<i64>,
        i64,
        i64,
        i64,
        Option<i64>,
        Option<i64>,
        i64,
    );
    if route_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let ids = serde_json::json!(route_ids).to_string();
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT route_id, state, reason, cooldown_until, failure_streak, cooldown_count, \
                open_count, last_success_at, last_failure_at, updated_at \
         FROM virtual_model_route_health \
         WHERE route_id IN (SELECT value FROM json_each(?))",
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
                open_count,
                last_success_at,
                last_failure_at,
                updated_at,
            )| {
                (
                    id,
                    RouteHealthSnapshot {
                        state,
                        reason,
                        cooldown_until,
                        failure_streak,
                        cooldown_count,
                        open_count,
                        last_success_at,
                        last_failure_at,
                        updated_at,
                    },
                )
            },
        )
        .collect())
}

pub async fn reset(pool: &SqlitePool, route_id: i64, now: i64) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO virtual_model_route_health \
         (route_id, state, reason, cooldown_until, failure_streak, cooldown_count, open_count, updated_at) \
         VALUES (?1, 'active', '', NULL, 0, 0, 0, ?2) \
         ON CONFLICT(route_id) DO UPDATE SET \
             state = 'active', reason = '', cooldown_until = NULL, failure_streak = 0, \
             cooldown_count = 0, open_count = 0, updated_at = excluded.updated_at",
    )
    .bind(route_id)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn sweep_expired(pool: &SqlitePool, now: i64) -> Result<u64, sqlx::Error> {
    let result = sqlx::query(
        "UPDATE virtual_model_route_health SET state = 'active', cooldown_until = NULL, \
         updated_at = ? WHERE state IN ('cooling','open') AND cooldown_until IS NOT NULL \
         AND cooldown_until <= ?",
    )
    .bind(now)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(result.rows_affected())
}

/// 平台模型路由的 route id(唯一键 = virtual_model_id + physical_model_id)。
pub async fn route_id_for(
    pool: &SqlitePool,
    virtual_model_id: i64,
    physical_model_id: i64,
) -> Result<Option<i64>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT id FROM virtual_model_routes \
         WHERE virtual_model_id = ? AND physical_model_id = ?",
    )
    .bind(virtual_model_id)
    .bind(physical_model_id)
    .fetch_optional(pool)
    .await
}
