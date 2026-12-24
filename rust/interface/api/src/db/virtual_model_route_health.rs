//! 兼容读模型：路由健康不再跨请求持久化；失败只在当前请求内换候选。

use std::collections::{HashMap, HashSet};

use hermes_core_routing::resilience::ResilienceParams;
use sqlx::SqlitePool;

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

pub async fn record_failure(
    _pool: &SqlitePool,
    _route_id: i64,
    _retry_after: Option<u32>,
    _now: i64,
    _params: &ResilienceParams,
) -> Result<(), sqlx::Error> {
    Ok(())
}

pub async fn record_success(
    _pool: &SqlitePool,
    _route_id: i64,
    _now: i64,
) -> Result<(), sqlx::Error> {
    Ok(())
}

pub async fn record_success_for_physical_model(
    _pool: &SqlitePool,
    _physical_model_id: i64,
    _now: i64,
) -> Result<(), sqlx::Error> {
    Ok(())
}

pub async fn blocked_ids(
    _pool: &SqlitePool,
    _route_ids: &[i64],
    _now: i64,
) -> Result<HashSet<i64>, sqlx::Error> {
    Ok(HashSet::new())
}

pub async fn snapshots(
    _pool: &SqlitePool,
    _route_ids: &[i64],
) -> Result<HashMap<i64, RouteHealthSnapshot>, sqlx::Error> {
    Ok(HashMap::new())
}

pub async fn reset(_pool: &SqlitePool, _route_id: i64, _now: i64) -> Result<(), sqlx::Error> {
    Ok(())
}

pub async fn sweep_expired(_pool: &SqlitePool, _now: i64) -> Result<u64, sqlx::Error> {
    Ok(0)
}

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
