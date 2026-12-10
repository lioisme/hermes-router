//! 账户与余额仓储（唯一写入口在 [`crate::post`]）。

use hermes_core_data::TimeStamp;
use sqlx::{SqliteConnection, SqlitePool};

use crate::error::{LedgerError, Result};
use crate::types::{AccountRow, AccountSpec, BalanceRow, OwnerKind};

const ACCOUNT_COLS: &str = "id, code, name, account_type, owner_kind, owner_id, currency, \
     allow_negative, negative_limit_micros, status, created_at";

/// 平台账户种子（与迁移 4000 同集；代码侧幂等重建，供独立测试库/组件复用）。
pub fn platform_specs() -> Vec<AccountSpec<'static>> {
    vec![
        AccountSpec {
            code: "PLATFORM_CLEARING",
            name: "Platform clearing",
            account_type: crate::types::AccountType::Asset,
            owner_kind: OwnerKind::Platform,
            owner_id: None,
            currency: "usd",
            allow_negative: true,
            negative_limit_micros: 10_000_000_000,
        },
        AccountSpec {
            code: "PSP_CLEARING",
            name: "PSP clearing",
            account_type: crate::types::AccountType::Asset,
            owner_kind: OwnerKind::Platform,
            owner_id: None,
            currency: "usd",
            allow_negative: true,
            negative_limit_micros: 10_000_000_000,
        },
        AccountSpec {
            code: "PLATFORM_REVENUE",
            name: "Platform revenue",
            account_type: crate::types::AccountType::Revenue,
            owner_kind: OwnerKind::Platform,
            owner_id: None,
            currency: "usd",
            allow_negative: false,
            negative_limit_micros: 0,
        },
        AccountSpec {
            code: "PLATFORM_COST",
            name: "Platform producer cost",
            account_type: crate::types::AccountType::Expense,
            owner_kind: OwnerKind::Platform,
            owner_id: None,
            currency: "usd",
            allow_negative: false,
            negative_limit_micros: 0,
        },
        // LAWRENCIUM_V1 D6(令⑩⑪):平台代付 / 应收 / 自营供应三科目。
        // 与 4002 迁移同集(账本账户目录单一来源;门禁双向差集为空)。
        AccountSpec {
            code: "PLATFORM_SUBSIDY",
            name: "Platform subsidy",
            account_type: crate::types::AccountType::Expense,
            owner_kind: OwnerKind::Platform,
            owner_id: None,
            currency: "usd",
            allow_negative: false,
            negative_limit_micros: 0,
        },
        AccountSpec {
            code: "PLATFORM_RECEIVABLE",
            name: "Platform receivable",
            account_type: crate::types::AccountType::Asset,
            owner_kind: OwnerKind::Platform,
            owner_id: None,
            currency: "usd",
            allow_negative: false,
            negative_limit_micros: 0,
        },
        AccountSpec {
            code: "PLATFORM_OWNED_SUPPLY",
            name: "Platform owned supply",
            account_type: crate::types::AccountType::Revenue,
            owner_kind: OwnerKind::Platform,
            owner_id: None,
            currency: "usd",
            allow_negative: false,
            negative_limit_micros: 0,
        },
        // 4000 已播种、代码侧此前缺失的四枚(目录同集补齐):
        AccountSpec {
            code: "PLATFORM_PSP_RECEIVABLE",
            name: "Platform PSP receivable",
            account_type: crate::types::AccountType::Asset,
            owner_kind: OwnerKind::Platform,
            owner_id: None,
            currency: "usd",
            allow_negative: false,
            negative_limit_micros: 0,
        },
        AccountSpec {
            code: "PLATFORM_FEE",
            name: "Platform fee revenue",
            account_type: crate::types::AccountType::Revenue,
            owner_kind: OwnerKind::Platform,
            owner_id: None,
            currency: "usd",
            allow_negative: false,
            negative_limit_micros: 0,
        },
        AccountSpec {
            code: "PLATFORM_PAYABLE_PRODUCER",
            name: "Platform payable producer",
            account_type: crate::types::AccountType::Liability,
            owner_kind: OwnerKind::Platform,
            owner_id: None,
            currency: "usd",
            allow_negative: false,
            negative_limit_micros: 0,
        },
        AccountSpec {
            code: "PLATFORM_SUSPENSE",
            name: "Platform suspense",
            account_type: crate::types::AccountType::Liability,
            owner_kind: OwnerKind::Platform,
            owner_id: None,
            currency: "usd",
            allow_negative: true,
            negative_limit_micros: 1_000_000_000,
        },
        // FERRUM_V1 D6/D7（令⑥「实时结算 + 提现」）：提现应付款科目 ——
        // 申请即贷本账户（平台对用户的提现负债），打款借本账户（负债清结）。
        AccountSpec {
            code: "PLATFORM_WITHDRAW_PAYABLE",
            name: "Platform withdrawal payable",
            account_type: crate::types::AccountType::Liability,
            owner_kind: OwnerKind::Platform,
            owner_id: None,
            currency: "usd",
            allow_negative: false,
            negative_limit_micros: 0,
        },
        AccountSpec {
            code: "PLATFORM_EQUITY",
            name: "Platform equity",
            account_type: crate::types::AccountType::Equity,
            owner_kind: OwnerKind::Platform,
            owner_id: None,
            currency: "usd",
            allow_negative: false,
            negative_limit_micros: 0,
        },
        // UNTRITRIUM_V1 D1(第一百三十一次业主令①⑤):兑换码备付科目(负债)。
        // 铸造冻结 = 贷本科目(借 PLATFORM_EQUITY);核销兑付 = 借本科目
        // (贷 USER_WALLET)——与 4004 迁移同集。
        AccountSpec {
            code: "PLATFORM_REDEEM_ESCROW",
            name: "Platform redeem-code escrow",
            account_type: crate::types::AccountType::Liability,
            owner_kind: OwnerKind::Platform,
            owner_id: None,
            currency: "usd",
            allow_negative: false,
            negative_limit_micros: 0,
        },
    ]
}

/// 幂等确保平台账户存在。
pub async fn ensure_platform_accounts(pool: &SqlitePool) -> Result<Vec<AccountRow>> {
    let mut out = Vec::new();
    for spec in platform_specs() {
        out.push(ensure_account(pool, &spec).await?);
    }
    Ok(out)
}

/// 幂等确保用户账户存在（FERRUM_V1 D6：待结算/可提现两账户随实时结算退役，
/// 只剩钱包账户）。
pub async fn ensure_user_accounts(pool: &SqlitePool, user_id: &str) -> Result<Vec<AccountRow>> {
    let mut out = Vec::new();
    out.push(ensure_account(pool, &AccountSpec::user_wallet(user_id)).await?);
    Ok(out)
}

/// 幂等确保账户存在；已存在时返回现有行（不覆盖名称/限额，避免运行期漂移）。
pub async fn ensure_account(pool: &SqlitePool, spec: &AccountSpec<'_>) -> Result<AccountRow> {
    let now = TimeStamp::now();
    sqlx::query(
        "INSERT OR IGNORE INTO ledger_accounts \
         (code, name, account_type, owner_kind, owner_id, currency, allow_negative, \
          negative_limit_micros, status, created_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, 'active', ?)",
    )
    .bind(spec.code)
    .bind(spec.name)
    .bind(spec.account_type.as_str())
    .bind(spec.owner_kind.as_str())
    .bind(spec.owner_id)
    .bind(spec.currency)
    .bind(i64::from(spec.allow_negative))
    .bind(spec.negative_limit_micros)
    .bind(now)
    .execute(pool)
    .await?;
    account_by_code(
        pool,
        spec.code,
        spec.owner_kind,
        spec.owner_id,
        spec.currency,
    )
    .await?
    .ok_or_else(|| LedgerError::InvalidTransaction("account insert did not materialize".into()))
}

/// 事务内幂等确保账户存在（业务写与账户物化同事务）。
pub async fn ensure_account_tx(
    conn: &mut SqliteConnection,
    spec: &AccountSpec<'_>,
) -> Result<AccountRow> {
    let now = TimeStamp::now();
    sqlx::query(
        "INSERT OR IGNORE INTO ledger_accounts \
         (code, name, account_type, owner_kind, owner_id, currency, allow_negative, \
          negative_limit_micros, status, created_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, 'active', ?)",
    )
    .bind(spec.code)
    .bind(spec.name)
    .bind(spec.account_type.as_str())
    .bind(spec.owner_kind.as_str())
    .bind(spec.owner_id)
    .bind(spec.currency)
    .bind(i64::from(spec.allow_negative))
    .bind(spec.negative_limit_micros)
    .bind(now)
    .execute(&mut *conn)
    .await?;
    account_by_code_tx(
        conn,
        spec.code,
        spec.owner_kind,
        spec.owner_id,
        spec.currency,
    )
    .await?
    .ok_or_else(|| LedgerError::InvalidTransaction("account insert did not materialize".into()))
}

/// 事务内幂等确保用户账户(钱包单账户;FERRUM_V1 D6)。
pub async fn ensure_user_accounts_tx(
    conn: &mut SqliteConnection,
    user_id: &str,
) -> Result<Vec<AccountRow>> {
    let mut out = Vec::new();
    out.push(ensure_account_tx(conn, &AccountSpec::user_wallet(user_id)).await?);
    Ok(out)
}

pub async fn account_by_id(pool: &SqlitePool, id: i64) -> Result<Option<AccountRow>> {
    Ok(sqlx::query_as::<_, AccountRow>(&format!(
        "SELECT {ACCOUNT_COLS} FROM ledger_accounts WHERE id = ?"
    ))
    .bind(id)
    .fetch_optional(pool)
    .await?)
}

pub async fn account_by_code(
    pool: &SqlitePool,
    code: &str,
    owner_kind: OwnerKind,
    owner_id: Option<&str>,
    currency: &str,
) -> Result<Option<AccountRow>> {
    Ok(sqlx::query_as::<_, AccountRow>(&format!(
        "SELECT {ACCOUNT_COLS} FROM ledger_accounts \
         WHERE code = ? AND owner_kind = ? AND COALESCE(owner_id, '') = COALESCE(?, '') \
           AND currency = ?"
    ))
    .bind(code)
    .bind(owner_kind.as_str())
    .bind(owner_id)
    .bind(currency)
    .fetch_optional(pool)
    .await?)
}

pub async fn account_by_code_tx(
    conn: &mut SqliteConnection,
    code: &str,
    owner_kind: OwnerKind,
    owner_id: Option<&str>,
    currency: &str,
) -> Result<Option<AccountRow>> {
    Ok(sqlx::query_as::<_, AccountRow>(&format!(
        "SELECT {ACCOUNT_COLS} FROM ledger_accounts \
         WHERE code = ? AND owner_kind = ? AND COALESCE(owner_id, '') = COALESCE(?, '') \
           AND currency = ?"
    ))
    .bind(code)
    .bind(owner_kind.as_str())
    .bind(owner_id)
    .bind(currency)
    .fetch_optional(&mut *conn)
    .await?)
}

pub async fn account_by_id_tx(conn: &mut SqliteConnection, id: i64) -> Result<Option<AccountRow>> {
    Ok(sqlx::query_as::<_, AccountRow>(&format!(
        "SELECT {ACCOUNT_COLS} FROM ledger_accounts WHERE id = ?"
    ))
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?)
}

pub async fn balance(pool: &SqlitePool, account_id: i64) -> Result<Option<BalanceRow>> {
    Ok(sqlx::query_as::<_, BalanceRow>(
        "SELECT account_id, debit_total_micros, credit_total_micros, balance_micros, \
                available_micros, pending_micros, version, updated_at \
         FROM ledger_balances WHERE account_id = ?",
    )
    .bind(account_id)
    .fetch_optional(pool)
    .await?)
}

pub async fn balance_tx(
    conn: &mut SqliteConnection,
    account_id: i64,
) -> Result<Option<BalanceRow>> {
    Ok(sqlx::query_as::<_, BalanceRow>(
        "SELECT account_id, debit_total_micros, credit_total_micros, balance_micros, \
                available_micros, pending_micros, version, updated_at \
         FROM ledger_balances WHERE account_id = ?",
    )
    .bind(account_id)
    .fetch_optional(&mut *conn)
    .await?)
}

/// 由分录重放账户余额（审计/对账用；不读物化余额）。
pub async fn replay_balance(pool: &SqlitePool, account_id: i64) -> Result<Option<BalanceRow>> {
    let account = account_by_id(pool, account_id).await?;
    let Some(account) = account else {
        return Ok(None);
    };
    let (debit, credit): (i64, i64) = sqlx::query_as(
        "SELECT COALESCE(SUM(CASE direction WHEN 'debit' THEN amount_micros ELSE 0 END), 0), \
                COALESCE(SUM(CASE direction WHEN 'credit' THEN amount_micros ELSE 0 END), 0) \
         FROM ledger_entries WHERE account_id = ?",
    )
    .bind(account_id)
    .fetch_one(pool)
    .await?;
    let raw = debit - credit;
    let balance = if account.account_type().debit_increases() {
        raw
    } else {
        -raw
    };
    // FERRUM_V1 D6:ledger_holds 冻结机制整链退役(零调用者)⇒ 可用 = 余额。
    Ok(Some(BalanceRow {
        account_id,
        debit_total_micros: debit,
        credit_total_micros: credit,
        balance_micros: balance,
        available_micros: balance,
        pending_micros: 0,
        version: 0,
        updated_at: TimeStamp::ZERO,
    }))
}

/// 试算平衡：Σ(debit_total − credit_total) 必须为 0。
pub async fn trial_balance(pool: &SqlitePool) -> Result<crate::types::TrialBalance> {
    let (debit, credit, count): (i64, i64, i64) = sqlx::query_as(
        "SELECT COALESCE(SUM(debit_total_micros), 0), COALESCE(SUM(credit_total_micros), 0), \
                COUNT(*) FROM ledger_balances",
    )
    .fetch_one(pool)
    .await?;
    Ok(crate::types::TrialBalance {
        debit_total_micros: debit,
        credit_total_micros: credit,
        difference_micros: debit - credit,
        account_count: count,
    })
}
