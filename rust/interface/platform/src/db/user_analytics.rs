//! 管理端用户分析聚合(MAGNESIUM_V1 D5;业主令⑤)。
//!
//! 数据源全部是既有表,零 schema 变更:
//! * 增长 = `users.created_at` 按 UTC 日桶(整数日序数;SQL 零 `strftime`);
//! * 活跃 = `call_logs` 当日去重 `user_id`(走 `idx_call_logs_created_at`;与用量域
//!   `active_users` 同义 —— 有模型调用才算活跃);
//! * 邮箱 = `users.email` / `email_verified` 三分类(含「未绑定」);
//! * 第三方 = `user_oauth_identities` × `oauth_providers.display_name`,按用户去重。
//!
//! 守恒:`verified + unverified + without = total`；`bound + unbound = total`；
//! 平台分布逐项去重和 = `bound`。
use chrono::DateTime;
use hermes_core_primitives::time::now_epoch;
use sqlx::SqlitePool;

/// 日桶秒数(UTC 日序数 = `ts.div_euclid(86_400)`)。
pub const DAY_SECS: i64 = 86_400;

/// 允许的分析窗口(闭集;业主令⑤「增长/活跃」按日)。
pub const ANALYTICS_WINDOWS: [u32; 3] = [7, 30, 90];

/// 单日新增用户(缺日由调用方补零)。
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct GrowthRow {
    pub day_idx: i64,
    pub new_users: i64,
}

/// 单日活跃用户(当日 `call_logs` 去重)。
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ActivityRow {
    pub day_idx: i64,
    pub active_users: i64,
}

/// 邮箱绑定三分类。
#[derive(Debug, Clone, Copy)]
pub struct EmailCounts {
    pub total: i64,
    pub with_email_verified: i64,
    pub with_email_unverified: i64,
    pub without_email: i64,
}

/// 第三方平台绑定分布。
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct OAuthProviderRow {
    pub provider: String,
    pub label: String,
    pub users: i64,
}

/// UTC 日序数。
pub fn day_index(ts: i64) -> i64 {
    ts.div_euclid(DAY_SECS)
}

/// 日序数 → `YYYY-MM-DD`。
pub fn day_key(idx: i64) -> String {
    DateTime::from_timestamp(idx * DAY_SECS, 0)
        .map(|d| d.format("%Y-%m-%d").to_string())
        .unwrap_or_default()
}

/// 区间起点(含)与终点(不含):`[today-(days-1) 00:00, 明天 00:00)`。
pub fn window_epoch(days: u32) -> (i64, i64) {
    let today = day_index(now_epoch());
    let from = today - i64::from(days - 1);
    (from * DAY_SECS, (today + 1) * DAY_SECS)
}

/// 全量用户数(邮箱分布的分母 = 全量,含未绑定)。
pub async fn total_users(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT COUNT(*) FROM users")
        .fetch_one(pool)
        .await
}

/// 区间前的存量用户数(累计序列的起点)。
pub async fn total_before(pool: &SqlitePool, from_ts: i64) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE created_at < ?")
        .bind(from_ts)
        .fetch_one(pool)
        .await
}

/// 区间内逐日新增用户(SQL 零 strftime;缺日由调用方补零)。
pub async fn growth(
    pool: &SqlitePool,
    from_ts: i64,
    to_ts: i64,
) -> Result<Vec<GrowthRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT (created_at / 86400) AS day_idx, COUNT(*) AS new_users \
         FROM users WHERE created_at >= ? AND created_at < ? \
         GROUP BY day_idx ORDER BY day_idx",
    )
    .bind(from_ts)
    .bind(to_ts)
    .fetch_all(pool)
    .await
}

/// 区间内逐日活跃用户(当日去重;空 user_id 不计)。
pub async fn activity(
    pool: &SqlitePool,
    from_ts: i64,
    to_ts: i64,
) -> Result<Vec<ActivityRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT (created_at / 86400) AS day_idx, COUNT(DISTINCT user_id) AS active_users \
         FROM call_logs \
         WHERE created_at >= ? AND created_at < ? AND user_id IS NOT NULL AND user_id <> '' \
         GROUP BY day_idx ORDER BY day_idx",
    )
    .bind(from_ts)
    .bind(to_ts)
    .fetch_all(pool)
    .await
}

/// 区间内活跃用户(窗口级去重;跨日求和会重复计人,故单列)。
pub async fn active_users_window(
    pool: &SqlitePool,
    from_ts: i64,
    to_ts: i64,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COUNT(DISTINCT user_id) FROM call_logs \
         WHERE created_at >= ? AND created_at < ? AND user_id IS NOT NULL AND user_id <> ''",
    )
    .bind(from_ts)
    .bind(to_ts)
    .fetch_one(pool)
    .await
}

/// 邮箱三分类(全量用户;未绑定也入图 —— 业主令⑤)。
pub async fn email_counts(pool: &SqlitePool) -> Result<EmailCounts, sqlx::Error> {
    let (total, with_email_verified, with_email_unverified): (i64, i64, i64) = sqlx::query_as(
        "SELECT COUNT(*), \
                COALESCE(SUM(CASE WHEN email IS NOT NULL AND email <> '' AND email_verified <> 0 THEN 1 ELSE 0 END), 0), \
                COALESCE(SUM(CASE WHEN email IS NOT NULL AND email <> '' AND email_verified = 0 THEN 1 ELSE 0 END), 0) \
         FROM users",
    )
    .fetch_one(pool)
    .await?;
    Ok(EmailCounts {
        total,
        with_email_verified,
        with_email_unverified,
        without_email: total - with_email_verified - with_email_unverified,
    })
}

/// 绑定用户总数(去重;`user_oauth_identities` 一行一平台账号)。
pub async fn oauth_bound_users(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT COUNT(DISTINCT user_id) FROM user_oauth_identities")
        .fetch_one(pool)
        .await
}

/// 逐平台绑定用户分布(按用户去重;标签优先 `oauth_providers.display_name`)。
pub async fn oauth_providers(pool: &SqlitePool) -> Result<Vec<OAuthProviderRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT i.provider, \
                COALESCE(NULLIF(p.display_name, ''), i.provider) AS label, \
                COUNT(DISTINCT i.user_id) AS users \
         FROM user_oauth_identities i \
         LEFT JOIN oauth_providers p ON p.provider = i.provider \
         GROUP BY i.provider \
         ORDER BY users DESC, i.provider",
    )
    .fetch_all(pool)
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn day_index_uses_utc_floor() {
        assert_eq!(day_index(0), 0);
        assert_eq!(day_index(DAY_SECS - 1), 0);
        assert_eq!(day_index(DAY_SECS), 1);
        assert_eq!(day_key(0), "1970-01-01");
        assert_eq!(day_key(20_000), "2024-10-04");
    }

    #[test]
    fn window_is_inclusive_days_ending_tomorrow() {
        let (from, to) = window_epoch(7);
        assert_eq!((to - from) / DAY_SECS, 7);
        assert!(from <= now_epoch() && now_epoch() < to);
    }
}
