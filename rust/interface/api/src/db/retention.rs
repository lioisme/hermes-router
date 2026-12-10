//! 数据生命周期:可配置 TTL 释放(DATA_RETENTION_V1)。
//!
//! 低频维护闸调用一次;每张表按 `HERMES_ROUTER_RETENTION_<TABLE>_DAYS`
//! (默认见 [`RULES`],钳制在 min..=max)删除过期行。删除按 5 万行一批,
//! 避免一次长事务占住 SQLite 单写锁。
//!
//! 长期/按量归档的数据不在本模块:调用/账单走冷归档(见 `archive`),本模块
//! 只处理「按策略直接释放」的营销与安全审计类数据。

use sqlx::SqlitePool;

/// (日志名, 表, 过滤列表达式, 环境变量, 默认, 最小, 最大)
const RULES: &[(&str, &str, &str, &str, i64, i64, i64)] = &[
    (
        "auth_events",
        "auth_events",
        "created_at",
        "HERMES_ROUTER_RETENTION_AUTH_EVENTS_DAYS",
        180,
        30,
        730,
    ),
    (
        "admin_events",
        "admin_events",
        "at",
        "HERMES_ROUTER_RETENTION_ADMIN_EVENTS_DAYS",
        365,
        30,
        1825,
    ),
    (
        "routing_decisions",
        "routing_decisions",
        "created_at",
        "HERMES_ROUTER_RETENTION_ROUTING_DECISIONS_DAYS",
        30,
        7,
        180,
    ),
    (
        "debug_captures",
        "debug_captures",
        "created_at",
        "HERMES_ROUTER_RETENTION_DEBUG_CAPTURES_DAYS",
        7,
        1,
        30,
    ),
    (
        "announcement_reads",
        "announcement_reads",
        "first_viewed_at",
        "HERMES_ROUTER_RETENTION_ANNOUNCEMENT_READS_DAYS",
        90,
        7,
        365,
    ),
    (
        "email_verifications",
        "email_verifications",
        "expires_at",
        "HERMES_ROUTER_RETENTION_EMAIL_VERIFICATIONS_DAYS",
        7,
        1,
        30,
    ),
    (
        "invite_codes",
        "invite_codes",
        "expires_at",
        "HERMES_ROUTER_RETENTION_INVITE_CODES_DAYS",
        90,
        7,
        730,
    ),
    (
        "quota_cards",
        "quota_cards",
        "expires_at",
        "HERMES_ROUTER_RETENTION_QUOTA_CARDS_DAYS",
        30,
        7,
        365,
    ),
    (
        "video_tasks",
        "video_tasks",
        "expires_at",
        "HERMES_ROUTER_RETENTION_VIDEO_TASKS_DAYS",
        30,
        7,
        365,
    ),
    (
        "wallet_holds",
        "wallet_holds",
        "created_at",
        "HERMES_ROUTER_RETENTION_WALLET_HOLDS_DAYS",
        30,
        7,
        365,
    ),
    (
        "payment_notify_attempts",
        "payment_notify_attempts",
        "created_at",
        "HERMES_ROUTER_RETENTION_PAYMENT_ATTEMPTS_DAYS",
        30,
        7,
        365,
    ),
];

fn days(name: &str, default: i64, min: i64, max: i64) -> i64 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.trim().parse::<i64>().ok())
        .unwrap_or(default)
        .clamp(min, max)
}

const BATCH: i64 = 50_000;

async fn prune(
    pool: &SqlitePool,
    table: &str,
    column: &str,
    cutoff: i64,
) -> Result<u64, sqlx::Error> {
    let mut total = 0u64;
    loop {
        let sql = format!(
            "DELETE FROM {table} WHERE rowid IN \
             (SELECT rowid FROM {table} WHERE {column} < ? LIMIT {BATCH})"
        );
        let n = sqlx::query(&sql)
            .bind(cutoff)
            .execute(pool)
            .await?
            .rows_affected();
        total += n;
        if n < BATCH as u64 {
            break;
        }
    }
    Ok(total)
}

/// 执行全部 TTL 规则;返回 (规则名, 删除行数) 便于审计日志。
pub async fn run(pool: &SqlitePool, now: i64) -> Result<Vec<(&'static str, u64)>, sqlx::Error> {
    let mut report = Vec::with_capacity(RULES.len());
    for &(name, table, column, env_key, default, min, max) in RULES {
        let cutoff =
            now - days(env_key, default, min, max) * hermes_core_primitives::time::DAY_SECS;
        let n = prune(pool, table, column, cutoff).await?;
        if n > 0 {
            tracing::info!(table = %name, purged = n, cutoff, "retention purged expired rows");
        }
        report.push((name, n));
    }
    // 公告本身按 expires_at + 宽限期释放;reads 由外键 CASCADE 同批删除。
    let cutoff = now
        - days("HERMES_ROUTER_RETENTION_ANNOUNCEMENTS_DAYS", 30, 7, 365)
            * hermes_core_primitives::time::DAY_SECS;
    let n =
        sqlx::query("DELETE FROM announcements WHERE expires_at IS NOT NULL AND expires_at < ?")
            .bind(cutoff)
            .execute(pool)
            .await?
            .rows_affected();
    if n > 0 {
        tracing::info!(purged = n, "expired announcements released");
    }
    report.push(("announcements", n));
    Ok(report)
}
