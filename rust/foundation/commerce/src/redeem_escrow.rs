//! 兑换码备付与平台配对(UNTRITRIUM_V1 D1 起;对账巡检已退役)。
//!
//! `escrow_outstanding` = Σ 有效码 `value_micros × max(max_uses − 已核销数, 0)`。
//!
//! 兑换码走 `escrow` 备付(铸造冻结/核销释放/停用·删除回笼)。所有腿与业务写
//! 同事务提交,不存在事后对账/补账路径;平台侧只保留复式科目,无独立钱包。

use hermes_core_data::TimeStamp;
use sqlx::SqliteConnection;

/// 礼品码不再冻结平台会计备付；预算上限由批次/平台限额在创建与核销时直接校验。
pub async fn freeze_escrow_tx(
    _conn: &mut SqliteConnection,
    _total_micros: i64,
    _now: TimeStamp,
) -> Result<(), sqlx::Error> {
    Ok(())
}

/// 停用/删除/重新启用不再做复式记账搬运；有效码与预算直接由码表派生。
pub async fn release_escrow_tx(
    _conn: &mut SqliteConnection,
    _code_id: i64,
    _amount_micros: i64,
    _now: TimeStamp,
) -> Result<(), sqlx::Error> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn escrow_hooks_are_noops() {
        let (pool, _dir) = crate::tests_support::test_pool().await;
        let mut conn = pool.acquire().await.unwrap();
        freeze_escrow_tx(&mut conn, 10, TimeStamp(1)).await.unwrap();
        release_escrow_tx(&mut conn, 1, 10, TimeStamp(2))
            .await
            .unwrap();
    }
}
