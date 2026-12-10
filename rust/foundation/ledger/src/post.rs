//! 复式记账唯一写入口。
//!
//! 纪律：
//! * 一笔交易至少两分录，借方合计 = 贷方合计；
//! * `posted` 后不可修改；冲正 = 新交易 + `reversal_of`；
//! * 用户账户禁止负值；平台账户按 `allow_negative` + `negative_limit_micros` 约束；
//! * `idempotency_key` 唯一：重放返回既有交易，不二次落账。

use std::collections::BTreeMap;

use hermes_core_data::TimeStamp;
use sqlx::{SqliteConnection, SqlitePool};

use crate::account::{account_by_id_tx, balance_tx};
use crate::error::{LedgerError, Result};
use crate::types::{AccountRow, Direction, EntryRow, NewTransaction, TransactionRow};

const TXN_COLS: &str = "id, txn_no, txn_type, status, currency, idempotency_key, ref_type, \
     ref_id, reversal_of, metadata, created_at, posted_at";

/// 生成交易号（UUIDv7；时间有序，便于审计排序）。
pub fn new_txn_no() -> String {
    uuid::Uuid::now_v7().to_string()
}

/// 在独立事务中落一笔交易。
pub async fn post_transaction(
    pool: &SqlitePool,
    mut txn: NewTransaction,
) -> Result<(TransactionRow, Vec<EntryRow>)> {
    if txn.txn_no.trim().is_empty() {
        txn.txn_no = new_txn_no();
    }
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let out = post_transaction_tx(&mut tx, txn).await?;
    tx.commit().await?;
    Ok(out)
}

/// 在调用方事务中落一笔交易（用于与业务写入同事务）。
pub async fn post_transaction_tx(
    conn: &mut SqliteConnection,
    txn: NewTransaction,
) -> Result<(TransactionRow, Vec<EntryRow>)> {
    if txn.entries.len() < 2 {
        return Err(LedgerError::InvalidTransaction(
            "a double-entry transaction requires at least two entries".into(),
        ));
    }
    if txn.txn_no.trim().is_empty() {
        return Err(LedgerError::InvalidTransaction("txn_no is required".into()));
    }
    if txn.currency.trim().is_empty() {
        return Err(LedgerError::InvalidTransaction(
            "currency is required".into(),
        ));
    }

    // 幂等：已存在则返回既有交易（同 key 不同语义 = 冲突）。
    if let Some(key) = txn.idempotency_key.as_deref() {
        if let Some(existing) = sqlx::query_as::<_, TransactionRow>(&format!(
            "SELECT {TXN_COLS} FROM ledger_transactions WHERE idempotency_key = ?"
        ))
        .bind(key)
        .fetch_optional(&mut *conn)
        .await?
        {
            if existing.txn_type != txn.txn_type.as_str()
                || existing.ref_type != txn.ref_type
                || existing.ref_id != txn.ref_id
            {
                return Err(LedgerError::IdempotencyConflict(key.to_string()));
            }
            let entries = entries_for_txn(conn, existing.id).await?;
            return Ok((existing, entries));
        }
    }

    let mut debit_total = 0i64;
    let mut credit_total = 0i64;
    let mut accounts: BTreeMap<i64, (AccountRow, i64, i64)> = BTreeMap::new();
    for entry in &txn.entries {
        if entry.amount_micros <= 0 {
            return Err(LedgerError::InvalidTransaction(
                "entry amount must be positive".into(),
            ));
        }
        let account = account_by_id_tx(conn, entry.account_id)
            .await?
            .ok_or(LedgerError::AccountNotFound(entry.account_id))?;
        if account.status != "active" {
            return Err(LedgerError::InvalidTransaction(format!(
                "account {} is {}",
                account.id, account.status
            )));
        }
        if account.currency != txn.currency {
            return Err(LedgerError::CurrencyMismatch {
                txn_currency: txn.currency.clone(),
                account_currency: account.currency.clone(),
            });
        }
        match entry.direction {
            Direction::Debit => debit_total = debit_total.saturating_add(entry.amount_micros),
            Direction::Credit => credit_total = credit_total.saturating_add(entry.amount_micros),
        }
        let slot = accounts.entry(account.id).or_insert((account, 0, 0));
        match entry.direction {
            Direction::Debit => slot.1 = slot.1.saturating_add(entry.amount_micros),
            Direction::Credit => slot.2 = slot.2.saturating_add(entry.amount_micros),
        }
    }
    if debit_total != credit_total {
        return Err(LedgerError::InvalidTransaction(format!(
            "unbalanced transaction: debit {debit_total} != credit {credit_total}"
        )));
    }

    let now = TimeStamp::now();
    let metadata = txn.metadata.to_string();
    let txn_id: i64 = sqlx::query_scalar(
        "INSERT INTO ledger_transactions \
         (txn_no, txn_type, status, currency, idempotency_key, ref_type, ref_id, reversal_of, \
          metadata, created_at, posted_at) \
         VALUES (?, ?, 'posted', ?, ?, ?, ?, ?, ?, ?, ?) RETURNING id",
    )
    .bind(&txn.txn_no)
    .bind(txn.txn_type.as_str())
    .bind(&txn.currency)
    .bind(txn.idempotency_key.as_deref())
    .bind(&txn.ref_type)
    .bind(&txn.ref_id)
    .bind(txn.reversal_of)
    .bind(&metadata)
    .bind(now)
    .bind(now)
    .fetch_one(&mut *conn)
    .await?;

    for entry in &txn.entries {
        sqlx::query(
            "INSERT INTO ledger_entries \
             (txn_id, account_id, direction, amount_micros, currency, created_at) \
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(txn_id)
        .bind(entry.account_id)
        .bind(entry.direction.as_str())
        .bind(entry.amount_micros)
        .bind(&txn.currency)
        .bind(now)
        .execute(&mut *conn)
        .await?;
    }

    for (account_id, (account, debit, credit)) in accounts {
        apply_balance_delta(conn, &account, debit, credit, now).await?;
        let _ = account_id;
    }

    let txn_row = transaction_by_id_tx(conn, txn_id)
        .await?
        .ok_or(LedgerError::AccountNotFound(txn_id))?;
    let entries = entries_for_txn(conn, txn_id).await?;
    Ok((txn_row, entries))
}

async fn apply_balance_delta(
    conn: &mut SqliteConnection,
    account: &AccountRow,
    debit: i64,
    credit: i64,
    now: TimeStamp,
) -> Result<()> {
    sqlx::query(
        "INSERT OR IGNORE INTO ledger_balances \
         (account_id, debit_total_micros, credit_total_micros, balance_micros, \
          available_micros, pending_micros, version, updated_at) \
         VALUES (?, 0, 0, 0, 0, 0, 0, ?)",
    )
    .bind(account.id)
    .bind(now)
    .execute(&mut *conn)
    .await?;

    let current = balance_tx(conn, account.id)
        .await?
        .ok_or(LedgerError::AccountNotFound(account.id))?;
    let signed = if account.account_type().debit_increases() {
        debit.saturating_sub(credit)
    } else {
        credit.saturating_sub(debit)
    };
    let new_balance = current.balance_micros.saturating_add(signed);
    let new_available = current.available_micros.saturating_add(signed);

    if !account.allow_negative() && new_balance < 0 {
        return Err(LedgerError::NegativeBalance {
            account_id: account.id,
            new_balance_micros: new_balance,
            negative_limit_micros: 0,
        });
    }
    if !account.allow_negative() && new_available < 0 {
        return Err(LedgerError::InsufficientBalance {
            account_id: account.id,
            available_micros: current.available_micros,
            required_micros: signed.saturating_neg(),
        });
    }
    if account.allow_negative() && new_balance < -account.negative_limit_micros {
        return Err(LedgerError::NegativeBalance {
            account_id: account.id,
            new_balance_micros: new_balance,
            negative_limit_micros: account.negative_limit_micros,
        });
    }

    sqlx::query(
        "UPDATE ledger_balances SET \
            debit_total_micros = debit_total_micros + ?, \
            credit_total_micros = credit_total_micros + ?, \
            balance_micros = ?, available_micros = ?, \
            version = version + 1, updated_at = ? \
         WHERE account_id = ?",
    )
    .bind(debit)
    .bind(credit)
    .bind(new_balance)
    .bind(new_available)
    .bind(now)
    .bind(account.id)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

impl AccountRow {
    pub fn allow_negative(&self) -> bool {
        self.allow_negative != 0
    }
}

pub async fn transaction_by_id_tx(
    conn: &mut SqliteConnection,
    id: i64,
) -> Result<Option<TransactionRow>> {
    Ok(sqlx::query_as::<_, TransactionRow>(&format!(
        "SELECT {TXN_COLS} FROM ledger_transactions WHERE id = ?"
    ))
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?)
}

pub async fn transaction_by_no(pool: &SqlitePool, txn_no: &str) -> Result<Option<TransactionRow>> {
    Ok(sqlx::query_as::<_, TransactionRow>(&format!(
        "SELECT {TXN_COLS} FROM ledger_transactions WHERE txn_no = ?"
    ))
    .bind(txn_no)
    .fetch_optional(pool)
    .await?)
}

pub async fn transaction_with_entries(
    pool: &SqlitePool,
    id: i64,
) -> Result<Option<(TransactionRow, Vec<EntryRow>)>> {
    let Some(txn) = sqlx::query_as::<_, TransactionRow>(&format!(
        "SELECT {TXN_COLS} FROM ledger_transactions WHERE id = ?"
    ))
    .bind(id)
    .fetch_optional(pool)
    .await?
    else {
        return Ok(None);
    };
    let entries = entries_for_txn_pool(pool, id).await?;
    Ok(Some((txn, entries)))
}

pub async fn entries_for_txn(conn: &mut SqliteConnection, txn_id: i64) -> Result<Vec<EntryRow>> {
    Ok(sqlx::query_as::<_, EntryRow>(
        "SELECT id, txn_id, account_id, direction, amount_micros, currency, created_at \
         FROM ledger_entries WHERE txn_id = ? ORDER BY id",
    )
    .bind(txn_id)
    .fetch_all(&mut *conn)
    .await?)
}

pub async fn entries_for_txn_pool(pool: &SqlitePool, txn_id: i64) -> Result<Vec<EntryRow>> {
    Ok(sqlx::query_as::<_, EntryRow>(
        "SELECT id, txn_id, account_id, direction, amount_micros, currency, created_at \
         FROM ledger_entries WHERE txn_id = ? ORDER BY id",
    )
    .bind(txn_id)
    .fetch_all(pool)
    .await?)
}

/// 列出交易（管理端/对账；时间倒序）。
pub async fn list_transactions(
    pool: &SqlitePool,
    limit: i64,
    offset: i64,
) -> Result<(Vec<TransactionRow>, i64)> {
    let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM ledger_transactions")
        .fetch_one(pool)
        .await?;
    let rows = sqlx::query_as::<_, TransactionRow>(&format!(
        "SELECT {TXN_COLS} FROM ledger_transactions ORDER BY id DESC LIMIT ? OFFSET ?"
    ))
    .bind(limit.clamp(1, 200))
    .bind(offset.max(0))
    .fetch_all(pool)
    .await?;
    Ok((rows, total))
}
