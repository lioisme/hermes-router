//! 兼容读模型：凭证是否可调用只看显式 `is_active` 与本次请求结果。
//!
//! 不再持久化 cooling/open/retired 自动状态，也不在成功/失败时写健康表；
//! 请求内失败直接换下一候选，管理员通过启用/禁用控制持久开关。

use std::collections::{HashMap, HashSet};

use hermes_core_drivers::fault::FailureClass;
use hermes_core_routing::resilience::ResilienceParams;
use sqlx::SqlitePool;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HealthSnapshot {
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

impl HealthSnapshot {
    pub fn is_blocked(&self, _now: i64) -> bool {
        self.state == "retired"
    }
}

pub async fn record_failure(
    _pool: &SqlitePool,
    _credential_id: i64,
    _class: FailureClass,
    _retry_after: Option<u32>,
    _now: i64,
    _params: &ResilienceParams,
) -> Result<(), sqlx::Error> {
    Ok(())
}

pub async fn record_success(
    _pool: &SqlitePool,
    _credential_id: i64,
    _now: i64,
) -> Result<(), sqlx::Error> {
    Ok(())
}

pub async fn blocked_ids(
    _pool: &SqlitePool,
    _credential_ids: &[i64],
    _now: i64,
) -> Result<(HashSet<i64>, HashSet<i64>), sqlx::Error> {
    Ok((HashSet::new(), HashSet::new()))
}

pub async fn snapshots(
    _pool: &SqlitePool,
    _credential_ids: &[i64],
) -> Result<HashMap<i64, HealthSnapshot>, sqlx::Error> {
    Ok(HashMap::new())
}

pub async fn retire(
    _pool: &SqlitePool,
    _credential_id: i64,
    _now: i64,
    _reason: &str,
) -> Result<(), sqlx::Error> {
    Ok(())
}

pub async fn reset(_pool: &SqlitePool, _credential_id: i64, _now: i64) -> Result<(), sqlx::Error> {
    Ok(())
}

pub async fn sweep_expired(_pool: &SqlitePool, _now: i64) -> Result<u64, sqlx::Error> {
    Ok(0)
}
