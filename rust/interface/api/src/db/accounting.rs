//! FERRUM_V1 D6（令⑥「实时结算」）—— 平台账户**只读**读模型。
//!
//! C15 纪律：呈现层（`api/`）禁内联 SQL；本文件是平台账户财务面的唯一仓储位。
//! 结算批次写入与逐生产者待结算投影随结算机制退役（实时结算 = 钱在
//! `wallets`/`wallet_transactions` 两域，不再有中间态科目）。

use sqlx::SqlitePool;

/// 平台科目余额（code, name, account_type, balance_micros）。
pub async fn platform_balances(
    pool: &SqlitePool,
) -> Result<Vec<(String, String, String, i64)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT a.code, a.name, a.account_type, COALESCE(b.balance_micros, 0) \
         FROM ledger_accounts a LEFT JOIN ledger_balances b ON b.account_id = a.id \
         WHERE a.owner_kind = 'platform' ORDER BY a.code",
    )
    .fetch_all(pool)
    .await
}
