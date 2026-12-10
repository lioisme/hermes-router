//! 营销任务证据查询（usage 域所有权；UNHEXHEXIUM_V1 W1 令⑦）。
//!
//! 为什么住 usage 域而不是宿主 `db/reward_evidence`：调用事实与识别维预聚合
//! 的第一性属主是 `hermes-router-usage-sqlite`；营销是通用基础设施，证据由各域
//! 公开函数提供，宿主只做组合编排（零跨域直读 SQL）。
//!
//! 口径（令③噪音治理）：客户端维表写侧只落成功行（`upsert_dim_rollup_row`）；
//! Token 走主 rollup 且只计 `status = 1` 行。

use sqlx::SqlitePool;

/// 用户产生过成功调用的客户端识别键集合（`client_whitelist.name` 键域）。
pub async fn clients_called_of_user(
    pool: &SqlitePool,
    user_id: &str,
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT DISTINCT dim_key FROM usage_call_rollup_dim_user_hourly \
         WHERE dim = 'client' AND user_id = ? AND calls > 0 \
         ORDER BY dim_key",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await
}

/// 指定客户端识别键是否产生过成功调用。
pub async fn client_called(
    pool: &SqlitePool,
    user_id: &str,
    client: &str,
) -> Result<bool, sqlx::Error> {
    let n: i64 = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM usage_call_rollup_dim_user_hourly \
         WHERE dim = 'client' AND user_id = ? AND dim_key = ? AND calls > 0)",
    )
    .bind(user_id)
    .bind(client)
    .fetch_one(pool)
    .await?;
    Ok(n != 0)
}

/// 累计 Token 用量（调用轨成功行；终身口径）。
pub async fn total_tokens(pool: &SqlitePool, user_id: &str) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COALESCE(SUM(total_tokens), 0) FROM usage_call_rollup_hourly \
         WHERE user_id = ? AND status = 1",
    )
    .bind(user_id)
    .fetch_one(pool)
    .await
}

/// Token 用量（调用轨成功行）：可按模型过滤、可按起始时刻开窗。
///
/// `since` = epoch 秒；按整点桶下取整（`hour_ts` 为小时起点）。
pub async fn tokens_of_user(
    pool: &SqlitePool,
    user_id: &str,
    model_id: Option<i64>,
    since: Option<i64>,
) -> Result<i64, sqlx::Error> {
    let mut sql = String::from(
        "SELECT COALESCE(SUM(total_tokens), 0) FROM usage_call_rollup_hourly \
         WHERE user_id = ? AND status = 1",
    );
    if model_id.is_some() {
        sql.push_str(" AND virtual_model_id = ?");
    }
    if since.is_some() {
        sql.push_str(" AND hour_ts >= ?");
    }
    let mut q = sqlx::query_scalar::<_, i64>(&sql).bind(user_id);
    if let Some(model_id) = model_id {
        q = q.bind(model_id);
    }
    if let Some(since) = since {
        q = q.bind(since - since.rem_euclid(3_600));
    }
    q.fetch_one(pool).await
}

/// 窗口内有效调用数（调用轨成功行；UTC 小时桶）。
pub async fn calls_of_user_since(
    pool: &SqlitePool,
    user_id: &str,
    since: i64,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COALESCE(SUM(calls), 0) FROM usage_call_rollup_hourly \
         WHERE user_id = ? AND status = 1 AND hour_ts >= ?",
    )
    .bind(user_id)
    .bind(since - since.rem_euclid(3_600))
    .fetch_one(pool)
    .await
}

/// 已产生成功调用的客户端数（营销进度用，单查）。
pub async fn client_call_count(pool: &SqlitePool, user_id: &str) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COUNT(DISTINCT dim_key) FROM usage_call_rollup_dim_user_hourly \
         WHERE dim = 'client' AND user_id = ? AND calls > 0",
    )
    .bind(user_id)
    .fetch_one(pool)
    .await
}
