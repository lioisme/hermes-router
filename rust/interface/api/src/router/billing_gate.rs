//! Gateway balance admission; storage errors retain their SQLx classification.
use hermes_router_commerce::wallet;
use sqlx::SqlitePool;

/// Read-only balance snapshot; admission never reserves or changes funds.
pub struct BalanceGate {
    pub sufficient: bool,
    pub balance_micros: i64,
    pub required_micros: i64,
}

#[async_trait::async_trait]
pub trait BillingGate: Send + Sync {
    async fn check_balance(
        &self,
        user_id: &str,
        required_micros: i64,
    ) -> Result<BalanceGate, sqlx::Error>;
}

/// 钱包面余额闸(纯读;余额视图缺行 = 0;零状态写入不变式同 wallet::check_balance)。
#[derive(Clone)]
pub struct WalletBillingGate {
    pool: SqlitePool,
}

impl WalletBillingGate {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }
}

#[async_trait::async_trait]
impl BillingGate for WalletBillingGate {
    async fn check_balance(
        &self,
        user_id: &str,
        required_micros: i64,
    ) -> Result<BalanceGate, sqlx::Error> {
        wallet::check_balance(&self.pool, user_id, required_micros)
            .await
            .map(|g| BalanceGate {
                sufficient: g.sufficient,
                balance_micros: g.balance_micros,
                required_micros,
            })
    }
}
