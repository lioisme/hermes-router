//! 兑换码管理读模型(平台域):铸币日累计口径单点。
//!
//! 自 `api/platform/redeem_admin.rs` 内联 SQL 下沉(业主令⑧:handler 零 SQL;
//! C15 覆盖 platform API 面后仍应保持“呈现层只编排”)。

use sqlx::SqlitePool;

/// 自 `day_start`(业务/UTC 日界由调用方给)起已承诺的铸币敞口:
/// `Σ(value_micros × max_uses)`。只读标量,走 `wallet_redeem_codes`。
pub async fn minted_since(pool: &SqlitePool, day_start: i64) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COALESCE(SUM(value_micros * max_uses), 0) \
         FROM wallet_redeem_codes WHERE created_at >= ?1",
    )
    .bind(day_start)
    .fetch_one(pool)
    .await
}
