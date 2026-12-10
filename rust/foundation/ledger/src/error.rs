//! 账本错误闭集。呈现层只按稳定码映射，不依赖内部文案。

/// 账本错误。
#[derive(Debug, thiserror::Error)]
pub enum LedgerError {
    #[error("database error: {0}")]
    Sqlx(#[from] sqlx::Error),

    #[error("invalid transaction: {0}")]
    InvalidTransaction(String),

    #[error("account {0} not found")]
    AccountNotFound(i64),

    #[error("account {account_id} has insufficient available balance: available {available_micros}, required {required_micros}")]
    InsufficientBalance {
        account_id: i64,
        available_micros: i64,
        required_micros: i64,
    },

    #[error("account {account_id} would violate negative balance policy: new balance {new_balance_micros}, limit {negative_limit_micros}")]
    NegativeBalance {
        account_id: i64,
        new_balance_micros: i64,
        negative_limit_micros: i64,
    },

    #[error("currency mismatch: transaction {txn_currency} vs account {account_currency}")]
    CurrencyMismatch {
        txn_currency: String,
        account_currency: String,
    },

    #[error("hold {0} is not active")]
    HoldNotActive(String),

    #[error("capture amount {actual_micros} exceeds hold amount {hold_micros}")]
    CaptureExceedsHold {
        actual_micros: i64,
        hold_micros: i64,
    },

    #[error("idempotency key {0} already used by a different transaction")]
    IdempotencyConflict(String),
}

pub type Result<T> = std::result::Result<T, LedgerError>;
