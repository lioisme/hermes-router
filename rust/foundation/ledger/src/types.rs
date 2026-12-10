//! 账本值类型（PLUTONIUM_V1 D1）。
//!
//! 金额一律整数 micro-USD（`hermes_core_primitives::money` 单源）；时间一律 epoch 秒
//! （`hermes_core_data::TimeStamp` 在 API 边界派生 RFC3339）。

use hermes_core_data::TimeStamp;
use serde::{Deserialize, Serialize};

/// 账户类型。正常余额方向：
/// * `asset` / `expense`：借方增加；
/// * `liability` / `equity` / `revenue`：贷方增加。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountType {
    Asset,
    Liability,
    Equity,
    Revenue,
    Expense,
}

impl AccountType {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Asset => "asset",
            Self::Liability => "liability",
            Self::Equity => "equity",
            Self::Revenue => "revenue",
            Self::Expense => "expense",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "asset" => Some(Self::Asset),
            "liability" => Some(Self::Liability),
            "equity" => Some(Self::Equity),
            "revenue" => Some(Self::Revenue),
            "expense" => Some(Self::Expense),
            _ => None,
        }
    }

    /// 借方是否增加该账户的正常余额。
    pub const fn debit_increases(self) -> bool {
        matches!(self, Self::Asset | Self::Expense)
    }
}

/// 账户所有者类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OwnerKind {
    Platform,
    User,
}

impl OwnerKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Platform => "platform",
            Self::User => "user",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "platform" => Some(Self::Platform),
            "user" => Some(Self::User),
            _ => None,
        }
    }
}

/// 分录方向。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Debit,
    Credit,
}

impl Direction {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Debit => "debit",
            Self::Credit => "credit",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "debit" => Some(Self::Debit),
            "credit" => Some(Self::Credit),
            _ => None,
        }
    }
}

/// 交易类型闭集（与迁移 CHECK 同集；FERRUM_V1 D6 清算：settlement/reversal/fee
/// 三值零写者退役 —— 结算命令整链删除后无产出者）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TxnType {
    Topup,
    Withdraw,
    UsageCharge,
    ProducerIncome,
    Refund,
    Adjustment,
}

impl TxnType {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Topup => "topup",
            Self::Withdraw => "withdraw",
            Self::UsageCharge => "usage_charge",
            Self::ProducerIncome => "producer_income",
            Self::Refund => "refund",
            Self::Adjustment => "adjustment",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "topup" => Some(Self::Topup),
            "withdraw" => Some(Self::Withdraw),
            "usage_charge" => Some(Self::UsageCharge),
            "producer_income" => Some(Self::ProducerIncome),
            "refund" => Some(Self::Refund),
            "adjustment" => Some(Self::Adjustment),
            _ => None,
        }
    }
}

/// 账户声明（启动/首次使用时幂等创建）。
#[derive(Debug, Clone)]
pub struct AccountSpec<'a> {
    pub code: &'a str,
    pub name: &'a str,
    pub account_type: AccountType,
    pub owner_kind: OwnerKind,
    pub owner_id: Option<&'a str>,
    pub currency: &'a str,
    pub allow_negative: bool,
    pub negative_limit_micros: i64,
}

impl AccountSpec<'_> {
    /// 用户可用余额账户（平台负债；禁止负值）。
    pub fn user_wallet(user_id: &str) -> AccountSpec<'_> {
        AccountSpec {
            code: "USER_WALLET",
            name: "User wallet",
            account_type: AccountType::Liability,
            owner_kind: OwnerKind::User,
            owner_id: Some(user_id),
            currency: "usd",
            allow_negative: false,
            negative_limit_micros: 0,
        }
    }
}

/// 单条分录输入。
#[derive(Debug, Clone)]
pub struct EntryInput {
    pub account_id: i64,
    pub direction: Direction,
    pub amount_micros: i64,
}

/// 一笔新交易（调用方已决定借贷；本模块只做不变量校验与落账）。
#[derive(Debug, Clone)]
pub struct NewTransaction {
    pub txn_no: String,
    pub txn_type: TxnType,
    pub currency: String,
    pub idempotency_key: Option<String>,
    pub ref_type: String,
    pub ref_id: String,
    pub reversal_of: Option<i64>,
    pub metadata: serde_json::Value,
    pub entries: Vec<EntryInput>,
}

impl NewTransaction {
    /// 便捷构造：两分录交易。
    #[allow(clippy::too_many_arguments)] // 交易构造参数即账本事实，成组结构体反增映射层
    pub fn two_legs(
        txn_no: impl Into<String>,
        txn_type: TxnType,
        ref_type: impl Into<String>,
        ref_id: impl Into<String>,
        debit_account_id: i64,
        credit_account_id: i64,
        amount_micros: i64,
        idempotency_key: Option<String>,
    ) -> Self {
        Self {
            txn_no: txn_no.into(),
            txn_type,
            currency: "usd".to_string(),
            idempotency_key,
            ref_type: ref_type.into(),
            ref_id: ref_id.into(),
            reversal_of: None,
            metadata: serde_json::json!({}),
            entries: vec![
                EntryInput {
                    account_id: debit_account_id,
                    direction: Direction::Debit,
                    amount_micros,
                },
                EntryInput {
                    account_id: credit_account_id,
                    direction: Direction::Credit,
                    amount_micros,
                },
            ],
        }
    }
}

/// 交易行（出参）。
#[derive(Debug, Clone, sqlx::FromRow, Serialize)]
pub struct TransactionRow {
    pub id: i64,
    pub txn_no: String,
    pub txn_type: String,
    pub status: String,
    pub currency: String,
    pub idempotency_key: Option<String>,
    pub ref_type: String,
    pub ref_id: String,
    pub reversal_of: Option<i64>,
    pub metadata: String,
    pub created_at: TimeStamp,
    pub posted_at: Option<TimeStamp>,
}

/// 分录行（出参）。
#[derive(Debug, Clone, sqlx::FromRow, Serialize)]
pub struct EntryRow {
    pub id: i64,
    pub txn_id: i64,
    pub account_id: i64,
    pub direction: String,
    pub amount_micros: i64,
    pub currency: String,
    pub created_at: TimeStamp,
}

/// 账户行。
#[derive(Debug, Clone, sqlx::FromRow, Serialize)]
pub struct AccountRow {
    pub id: i64,
    pub code: String,
    pub name: String,
    pub account_type: String,
    pub owner_kind: String,
    pub owner_id: Option<String>,
    pub currency: String,
    pub allow_negative: i64,
    pub negative_limit_micros: i64,
    pub status: String,
    pub created_at: TimeStamp,
}

impl AccountRow {
    pub fn account_type(&self) -> AccountType {
        AccountType::parse(&self.account_type).unwrap_or(AccountType::Asset)
    }
}

/// 余额视图。
#[derive(Debug, Clone, sqlx::FromRow, Serialize)]
pub struct BalanceRow {
    pub account_id: i64,
    pub debit_total_micros: i64,
    pub credit_total_micros: i64,
    pub balance_micros: i64,
    pub available_micros: i64,
    pub pending_micros: i64,
    pub version: i64,
    pub updated_at: TimeStamp,
}

/// 冻结单。
#[derive(Debug, Clone, sqlx::FromRow, Serialize)]
pub struct HoldRow {
    pub id: i64,
    pub hold_no: String,
    pub account_id: i64,
    pub amount_micros: i64,
    pub status: String,
    pub ref_type: String,
    pub ref_id: String,
    pub expires_at: TimeStamp,
    pub created_at: TimeStamp,
    pub updated_at: TimeStamp,
}

/// 冻结请求。
#[derive(Debug, Clone)]
pub struct HoldRequest {
    pub hold_no: String,
    pub account_id: i64,
    pub amount_micros: i64,
    pub ref_type: String,
    pub ref_id: String,
    pub ttl_seconds: i64,
}

/// 试算平衡结果。
#[derive(Debug, Clone, Serialize)]
pub struct TrialBalance {
    pub debit_total_micros: i64,
    pub credit_total_micros: i64,
    pub difference_micros: i64,
    pub account_count: i64,
}
