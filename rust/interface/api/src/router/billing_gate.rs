//! Gateway balance admission; storage errors retain their SQLx classification.
use hermes_router_commerce::wallet;
use sqlx::SqlitePool;

/// Read-only balance snapshot; admission never reserves or changes funds.
pub struct BalanceGate {
    pub sufficient: bool,
    pub balance_micros: i64,
    pub required_micros: i64,
}

/// 冻结结果快照(`placed = false` = 可用额不足 ⇒ 调用方 402;UNTRIHEXIUM 令⑪)。
pub struct HoldGate {
    pub placed: bool,
    pub hold_micros: i64,
    pub balance_micros: i64,
}

#[async_trait::async_trait]
pub trait BillingGate: Send + Sync {
    async fn check_balance(
        &self,
        user_id: &str,
        required_micros: i64,
    ) -> Result<BalanceGate, sqlx::Error>;

    /// 调用前冻结一笔虚拟预留(条件 INSERT;同请求号幂等;UNTRIHEXIUM 令⑪)。
    async fn place_hold(
        &self,
        user_id: &str,
        request_id: &str,
        hold_micros: i64,
        ttl_secs: i64,
        now: hermes_core_data::TimeStamp,
    ) -> Result<HoldGate, sqlx::Error>;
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

    async fn place_hold(
        &self,
        user_id: &str,
        request_id: &str,
        hold_micros: i64,
        ttl_secs: i64,
        now: hermes_core_data::TimeStamp,
    ) -> Result<HoldGate, sqlx::Error> {
        wallet::place_hold(&self.pool, user_id, request_id, hold_micros, ttl_secs, now)
            .await
            .map(|g| HoldGate {
                placed: g.placed,
                hold_micros: g.hold_micros,
                balance_micros: g.balance_micros,
            })
    }
}
