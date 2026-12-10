//! HYDRARGYUM_V1 D5(第七十次业主令① / 审计 V-006):上游账号禁用窗**事实源**。
//!
//! 归属论证:禁用窗是「运维事实」而不是「运行时状态」—— 它跨重启存活、需要
//! 管理端可见可解除、需要到期语义。进程内集合做不到这三件中的任何一件
//! (旧形 = 重启即失效 + 界面不可见 + 无 TTL 的人工窗)。
//!
//! 分层:`routing::health` 的 `blocked` 表退为**读路径缓存**(每请求命中,
//! 不可回源);本模块是唯一事实源,由组合根在启动时与维护闸调用
//! `seed_account_blocks` 整表重灌缓存(DB 为准)。
//!
//! 生效行判据 = `resolved_at IS NULL AND (blocked_until IS NULL OR blocked_until > now)`。

use sqlx::{Row, SqlitePool};

use crate::db::TimeStamp;

/// 一条账号禁用窗(生效行)。
#[derive(Debug, Clone, serde::Serialize)]
pub struct AccountBlockRow {
    pub id: i64,
    pub channel_id: i64,
    pub account_key: String,
    pub credential_id: Option<i64>,
    pub reason_code: String,
    /// `None` = 永久窗(人工解除唯一出口);`Some(epoch)` = 到期自动恢复候选。
    pub blocked_until: Option<i64>,
    pub created_at: i64,
}

/// 生效行(启动装载 / 维护闸 / 管理端列表共用同一判据 —— 三处一个 SQL 条件)。
const ACTIVE_PREDICATE: &str =
    "resolved_at IS NULL AND (blocked_until IS NULL OR blocked_until > ?)";

/// 写入/重开一个禁用窗(`(channel_id, account_key)` 唯一 ⇒ 冲突即重开并重新计时,
/// 同时清掉上一轮的解除痕迹)。
pub async fn upsert(
    pool: &SqlitePool,
    channel_id: i64,
    account_key: &str,
    credential_id: Option<i64>,
    reason_code: &str,
    blocked_until: Option<i64>,
) -> Result<(), sqlx::Error> {
    let now = TimeStamp::now().epoch();
    sqlx::query(
        "INSERT INTO upstream_account_blocks
             (channel_id, account_key, credential_id, reason_code, blocked_until, created_at, resolved_by, resolved_at)
         VALUES (?, ?, ?, ?, ?, ?, NULL, NULL)
         ON CONFLICT(channel_id, account_key) DO UPDATE SET
             credential_id = excluded.credential_id,
             reason_code   = excluded.reason_code,
             blocked_until = excluded.blocked_until,
             created_at    = excluded.created_at,
             resolved_by   = NULL,
             resolved_at   = NULL",
    )
    .bind(channel_id)
    .bind(account_key)
    .bind(credential_id)
    .bind(reason_code)
    .bind(blocked_until)
    .bind(now)
    .execute(pool)
    .await
    .map(|_| ())
}

/// 生效行清单(管理端列表;稳定序 = 渠道 + 账号,免分页抖动)。
pub async fn list_active(pool: &SqlitePool) -> Result<Vec<AccountBlockRow>, sqlx::Error> {
    let now = TimeStamp::now().epoch();
    let sql = format!(
        "SELECT id, channel_id, account_key, credential_id, reason_code, blocked_until, created_at
           FROM upstream_account_blocks
          WHERE {ACTIVE_PREDICATE}
          ORDER BY channel_id, account_key"
    );
    let rows = sqlx::query(&sql).bind(now).fetch_all(pool).await?;
    Ok(rows
        .iter()
        .map(|r| AccountBlockRow {
            id: r.get("id"),
            channel_id: r.get("channel_id"),
            account_key: r.get("account_key"),
            credential_id: r.get("credential_id"),
            reason_code: r.get("reason_code"),
            blocked_until: r.get("blocked_until"),
            created_at: r.get("created_at"),
        })
        .collect())
}

/// 缓存重灌面:`(channel_id, account_key, blocked_until)` 三元组(生效行)。
pub async fn active_tuples(
    pool: &SqlitePool,
) -> Result<Vec<(i64, String, Option<i64>)>, sqlx::Error> {
    let now = TimeStamp::now().epoch();
    let sql = format!(
        "SELECT channel_id, account_key, blocked_until
           FROM upstream_account_blocks
          WHERE {ACTIVE_PREDICATE}"
    );
    let rows = sqlx::query(&sql).bind(now).fetch_all(pool).await?;
    Ok(rows
        .iter()
        .map(|r| {
            (
                r.get::<i64, _>("channel_id"),
                r.get::<String, _>("account_key"),
                r.get::<Option<i64>, _>("blocked_until"),
            )
        })
        .collect())
}

/// 到期行标 resolved(维护闸;`blocked_until` 到期即自动解除 = 零人工)。
/// 返回本次解除条数。**只解到期行**,永久窗(`blocked_until IS NULL`)不动。
pub async fn resolve_expired(pool: &SqlitePool) -> Result<u64, sqlx::Error> {
    let now = TimeStamp::now().epoch();
    let res = sqlx::query(
        "UPDATE upstream_account_blocks
            SET resolved_by = 'auto:expired', resolved_at = ?
          WHERE resolved_at IS NULL AND blocked_until IS NOT NULL AND blocked_until <= ?",
    )
    .bind(now)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(res.rows_affected())
}

/// 管理端人工解除(AC-RG4/AC-12;解除人入 `resolved_by` = 审计痕迹)。
/// 返回是否确有生效行被解除(幂等;无窗 = false)。
pub async fn resolve(
    pool: &SqlitePool,
    channel_id: i64,
    account_key: &str,
    resolved_by: &str,
) -> Result<bool, sqlx::Error> {
    let now = TimeStamp::now().epoch();
    let res = sqlx::query(
        "UPDATE upstream_account_blocks
            SET resolved_by = ?, resolved_at = ?
          WHERE channel_id = ? AND account_key = ? AND resolved_at IS NULL",
    )
    .bind(resolved_by)
    .bind(now)
    .bind(channel_id)
    .bind(account_key)
    .execute(pool)
    .await?;
    Ok(res.rows_affected() > 0)
}
