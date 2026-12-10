//! 提现域（FERRUM_V1 D7 / 第七十次业主令⑥；审计 FR-38/AC-26…28）。
//!
//! 人工打款 MVP（任务书 Q-2 裁定）：用户申请 → 管理员打款/驳回；风控最小集 =
//! **余额校验 + 幂等 + 单活动单**。资金三面同事务：
//!   ① `withdrawal_orders`（状态机 requested → paid | rejected；单活动单由
//!      部分唯一索引 `ux_withdrawal_active_user` 兜底）；
//!   ② `wallets.balance_micros` 条件扣减/回滚 + `wallet_transactions` 流水
//!      （申请 = `kind='withdraw'`，负数；驳回回滚 = `kind='adjust'` 正数）；
//!   ③ 复式账本两腿：申请 = 借 `USER_WALLET` / 贷 `PLATFORM_WITHDRAW_PAYABLE`；
//!      打款 = 借 `PLATFORM_WITHDRAW_PAYABLE` / 贷 `PSP_CLEARING`；
//!      驳回 = 借 `PLATFORM_WITHDRAW_PAYABLE` / 贷 `USER_WALLET`。
//!
//! 幂等锚：同一提现单至多一条 `withdraw` 流水（`idx_wallet_tx_withdraw_ref`，
//! `ref_id = withdrawal_no`）；状态机守卫（`WHERE status='requested'`）保证
//! 打款/驳回至多生效一次；重复打款 → [`DecideOutcome::AlreadyDecided`]（409）。

use hermes_core_data::TimeStamp;
use hermes_router_ledger::{account as ledger_account, post as ledger_post, types as ledger_types};
use serde::Serialize;
use sqlx::{FromRow, SqliteConnection, SqlitePool};

use crate::wallet::{self, LedgerInsert, LedgerTxnType};

fn ledger_sqlx(e: hermes_router_ledger::LedgerError) -> sqlx::Error {
    sqlx::Error::Protocol(format!("ledger: {e}"))
}

/// 提现单行（列面 = 迁移 103 终态）。
#[derive(Debug, Clone, FromRow, Serialize)]
pub struct WithdrawalOrderRow {
    pub id: i64,
    pub withdrawal_no: String,
    pub user_id: String,
    pub amount_micros: i64,
    pub currency: String,
    pub status: String,
    pub psp_ref: Option<String>,
    pub failure_reason: Option<String>,
    pub requested_at: i64,
    pub decided_by: Option<String>,
    pub decided_at: Option<i64>,
    pub updated_at: i64,
}

const ORDER_COLS: &str = "id, withdrawal_no, user_id, amount_micros, currency, status, \
     psp_ref, failure_reason, requested_at, decided_by, decided_at, updated_at";

/// 申请结果（端点层逐态映射稳定码）。
#[derive(Debug)]
pub enum RequestOutcome {
    Created(Box<WithdrawalOrderRow>),
    /// 金额 ≤ 0 或超出上界（micro-USD）
    InvalidAmount,
    /// 已有未决单（单活动单）
    ActiveExists,
    /// 余额不足（附当前余额，观测面用）
    InsufficientBalance {
        balance_micros: i64,
    },
}

/// 打款/驳回结果。
#[derive(Debug)]
pub enum DecideOutcome {
    Decided(Box<WithdrawalOrderRow>),
    NotFound,
    /// 非 requested 态（重复打款/已驳回）
    AlreadyDecided {
        status: String,
    },
}

/// 打款/驳回指令。
#[derive(Debug, Clone, Copy)]
pub enum WithdrawalDecision<'a> {
    Paid { psp_ref: Option<&'a str> },
    Rejected { reason: &'a str },
}

/// 生成提现单号（全局唯一锚；账本/钱包流水 `ref_id` 同源）。
fn new_withdrawal_no() -> String {
    format!("wo-{}", uuid::Uuid::now_v7().simple())
}

/// 申请提现（调用方持有事务；端点层 `BEGIN IMMEDIATE` 串行化资金写）。
///
/// 顺序：单活动单预检 → 条件扣减（守卫在 SQL 内）→ 落单 → 落流水 → 账本两腿。
/// 任一步 `Err` 由调用方整体回滚；[`RequestOutcome`] 的非 Created 态**不落任何行**。
pub async fn request_tx(
    conn: &mut SqliteConnection,
    user_id: &str,
    amount_micros: i64,
    now: TimeStamp,
) -> Result<RequestOutcome, sqlx::Error> {
    // 上界 = 单笔 1e7 USD（与钱包调整端点同界的 micro 形态），防手滑天文数字
    if amount_micros <= 0 || amount_micros >= 10_000_000 * 1_000_000 {
        return Ok(RequestOutcome::InvalidAmount);
    }
    // ① 单活动单预检（快路径友好码；唯一索引仍兜并发）
    let active: Option<i64> = sqlx::query_scalar(
        "SELECT id FROM withdrawal_orders WHERE user_id = ? AND status = 'requested' LIMIT 1",
    )
    .bind(user_id)
    .fetch_optional(&mut *conn)
    .await?;
    if active.is_some() {
        return Ok(RequestOutcome::ActiveExists);
    }
    // ② 条件扣减（余额不足 ⇒ 不落占位行，整体由调用方回滚）
    let balance_micros = wallet::balance_tx(conn, user_id).await?;
    if balance_micros < amount_micros {
        return Ok(RequestOutcome::InsufficientBalance { balance_micros });
    }
    let deducted = wallet::deduct_tx(conn, user_id, amount_micros, now).await?;
    if !deducted {
        return Ok(RequestOutcome::InsufficientBalance { balance_micros });
    }
    let withdrawal_no = new_withdrawal_no();
    // ③ 落单（214 无脑防御：并发同户双单在此被唯一索引拒绝 → 端点 409）
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO withdrawal_orders \
         (withdrawal_no, user_id, amount_micros, currency, status, requested_at, updated_at) \
         VALUES (?, ?, ?, 'usd', 'requested', ?, ?) RETURNING id",
    )
    .bind(&withdrawal_no)
    .bind(user_id)
    .bind(amount_micros)
    .bind(now)
    .bind(now)
    .fetch_one(&mut *conn)
    .await?;
    // ④ 流水：kind='withdraw'（负数），ref_id = 单号（唯一索引 = 幂等锚）
    let balance_after = wallet::balance_tx(conn, user_id).await?;
    wallet::record_tx(
        conn,
        LedgerInsert {
            user_id,
            kind: "withdraw",
            amount_micros: -amount_micros,
            balance_after,
            ref_id: Some(&withdrawal_no),
            memo: "withdrawal requested",
            now,
        },
    )
    .await?;
    // UNTRITRIUM_V1 D1(第一百三十一次业主令①):提现申请 = 用户余额**回笼平台**
    // (守恒配对:用户 −X ⇄ 平台 +X;打款是平台对外结算,不再动对公净头寸)。
    crate::platform_wallet::mirror_tx(
        conn,
        crate::platform_wallet::PlatformEntryKind::Transfer,
        amount_micros,
        "user",
        Some(user_id),
        "withdrawal",
        Some(&withdrawal_no),
        "提现申请回笼",
        now,
    )
    .await?;
    // ⑤ 账本两腿：借 USER_WALLET（负债↓）/ 贷 PLATFORM_WITHDRAW_PAYABLE（负债↑）
    post_withdraw_legs(
        conn,
        user_id,
        amount_micros,
        LedgerTxnType::Withdraw,
        "withdrawal",
        &withdrawal_no,
        WithdrawLegs::Apply,
        Some(format!("withdrawal-request:{withdrawal_no}")),
    )
    .await?;
    let row = order_by_id(conn, id)
        .await?
        .ok_or_else(|| sqlx::Error::Protocol("withdrawal insert did not materialize".into()))?;
    Ok(RequestOutcome::Created(Box::new(row)))
}

/// 打款/驳回（调用方持有事务；状态机守卫 `WHERE status='requested'`）。
pub async fn decide_tx(
    conn: &mut SqliteConnection,
    order_id: i64,
    admin_id: &str,
    decision: WithdrawalDecision<'_>,
    now: TimeStamp,
) -> Result<DecideOutcome, sqlx::Error> {
    let Some(current) = order_by_id(conn, order_id).await? else {
        return Ok(DecideOutcome::NotFound);
    };
    if current.status != "requested" {
        return Ok(DecideOutcome::AlreadyDecided {
            status: current.status,
        });
    }
    // 状态迁移（守卫内建：并发双打款恰一人生效）
    let updated = match decision {
        WithdrawalDecision::Paid { psp_ref } => sqlx::query(
            "UPDATE withdrawal_orders SET status = 'paid', psp_ref = ?, decided_by = ?, \
             decided_at = ?, updated_at = ? WHERE id = ? AND status = 'requested'",
        )
        .bind(psp_ref)
        .bind(admin_id)
        .bind(now)
        .bind(now)
        .bind(order_id)
        .execute(&mut *conn)
        .await?
        .rows_affected(),
        WithdrawalDecision::Rejected { reason } => sqlx::query(
            "UPDATE withdrawal_orders SET status = 'rejected', failure_reason = ?, \
             decided_by = ?, decided_at = ?, updated_at = ? \
             WHERE id = ? AND status = 'requested'",
        )
        .bind(reason)
        .bind(admin_id)
        .bind(now)
        .bind(now)
        .bind(order_id)
        .execute(&mut *conn)
        .await?
        .rows_affected(),
    };
    if updated == 0 {
        // 并发窗口内被他人先判（读-改-写之间；IMMEDIATE 事务下实际不可达，仍留防御）
        let status = order_by_id(conn, order_id)
            .await?
            .map(|r| r.status)
            .unwrap_or_else(|| "unknown".to_string());
        return Ok(DecideOutcome::AlreadyDecided { status });
    }
    match decision {
        WithdrawalDecision::Paid { .. } => {
            // 打款腿：借 PLATFORM_WITHDRAW_PAYABLE（负债清结）/ 贷 PSP_CLEARING（资金出）
            // UNTRITRIUM_V1 D1(令①):打款 = 平台**对外**结算 —— 申请日用户余额
            // 已回笼对公账户(+X),打款日不再动对公净头寸(守恒律:系统内无增减;
            // 对外支付由平台真实资金承担,属账本 PSP_CLEARING 腿的对外语义)。
            post_withdraw_legs(
                conn,
                &current.user_id,
                current.amount_micros,
                LedgerTxnType::Withdraw,
                "withdrawal_payout",
                &current.withdrawal_no,
                WithdrawLegs::Payout,
                Some(format!("withdrawal-payout:{}", current.withdrawal_no)),
            )
            .await?;
        }
        WithdrawalDecision::Rejected { reason } => {
            // 驳回回滚：余额加回 + kind='adjust' 流水；账本反向两腿
            let refunded = wallet::adjust_tx(
                conn,
                &current.user_id,
                current.amount_micros,
                "adjust",
                &format!("withdrawal rejected: {reason}"),
                Some(&current.withdrawal_no),
                now,
            )
            .await?;
            if refunded.is_none() {
                return Err(sqlx::Error::Protocol(
                    "withdrawal refund would overdraw".into(),
                ));
            }
            // UNTRITRIUM_V1 D1:驳回 = 申请回笼的**反向配对**(用户 +X ⇄ 平台 −X;
            // 刚性:退回不得因平台头寸触及下限而失败 ⇒ 无条件镜像)。
            crate::platform_wallet::mirror_unconditional_tx(
                conn,
                crate::platform_wallet::PlatformEntryKind::Transfer,
                -current.amount_micros,
                "user",
                Some(&current.user_id),
                "withdrawal",
                Some(&current.withdrawal_no),
                "提现驳回退回",
                now,
            )
            .await?;
            post_withdraw_legs(
                conn,
                &current.user_id,
                current.amount_micros,
                LedgerTxnType::Withdraw,
                "withdrawal_reject",
                &current.withdrawal_no,
                WithdrawLegs::Reject,
                Some(format!("withdrawal-reject:{}", current.withdrawal_no)),
            )
            .await?;
        }
    }
    let row = order_by_id(conn, order_id)
        .await?
        .ok_or_else(|| sqlx::Error::Protocol("withdrawal decide vanished".into()))?;
    Ok(DecideOutcome::Decided(Box::new(row)))
}

/// 提现记账腿形态（借贷方向单源，调用点不得各写各的）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WithdrawLegs {
    /// 申请：借 USER_WALLET（用户余额负债↓）/ 贷 PLATFORM_WITHDRAW_PAYABLE（应付款负债↑）
    Apply,
    /// 打款：借 PLATFORM_WITHDRAW_PAYABLE（清结）/ 贷 PSP_CLEARING（资金出）
    Payout,
    /// 驳回：借 PLATFORM_WITHDRAW_PAYABLE（清结）/ 贷 USER_WALLET（余额回滚）
    Reject,
}

/// 单手两腿记账（腿向由 [`WithdrawLegs`] 单源给出）。
#[allow(clippy::too_many_arguments)]
async fn post_withdraw_legs(
    conn: &mut SqliteConnection,
    user_id: &str,
    amount_micros: i64,
    txn_type: LedgerTxnType,
    ref_type: &str,
    ref_id: &str,
    legs: WithdrawLegs,
    idempotency_key: Option<String>,
) -> Result<(), sqlx::Error> {
    ledger_account::ensure_user_accounts_tx(conn, user_id)
        .await
        .map_err(ledger_sqlx)?;
    let payable =
        ledger_account::ensure_account_tx(conn, &platform_spec("PLATFORM_WITHDRAW_PAYABLE"))
            .await
            .map_err(ledger_sqlx)?;
    let wallet = ledger_account::account_by_code_tx(
        conn,
        "USER_WALLET",
        ledger_types::OwnerKind::User,
        Some(user_id),
        "usd",
    )
    .await
    .map_err(ledger_sqlx)?
    .ok_or_else(|| sqlx::Error::Protocol("USER_WALLET account missing".into()))?;
    let (debit, credit) = match legs {
        WithdrawLegs::Apply => (wallet.id, payable.id),
        WithdrawLegs::Payout => {
            let psp = ledger_account::ensure_account_tx(conn, &platform_spec("PSP_CLEARING"))
                .await
                .map_err(ledger_sqlx)?;
            (payable.id, psp.id)
        }
        WithdrawLegs::Reject => (payable.id, wallet.id),
    };
    let txn = ledger_types::NewTransaction::two_legs(
        format!("{ref_type}:{ref_id}:{}", uuid::Uuid::now_v7().simple()),
        txn_type,
        ref_type,
        ref_id,
        debit,
        credit,
        amount_micros,
        idempotency_key,
    );
    ledger_post::post_transaction_tx(conn, txn)
        .await
        .map_err(ledger_sqlx)?;
    Ok(())
}

/// 平台账户规格（单源 = ledger::account::platform_specs，按代码取）。
fn platform_spec(code: &str) -> ledger_types::AccountSpec<'static> {
    hermes_router_ledger::account::platform_specs()
        .into_iter()
        .find(|s| s.code == code)
        .unwrap_or_else(|| panic!("platform account {code} not declared"))
}

async fn order_by_id(
    conn: &mut SqliteConnection,
    id: i64,
) -> Result<Option<WithdrawalOrderRow>, sqlx::Error> {
    sqlx::query_as::<_, WithdrawalOrderRow>(&format!(
        "SELECT {ORDER_COLS} FROM withdrawal_orders WHERE id = ?"
    ))
    .bind(id)
    .fetch_optional(&mut *conn)
    .await
}

/// 用户侧分页列表（时间序倒排；R8 豁免）。
pub async fn list_user(
    pool: &SqlitePool,
    user_id: &str,
    limit: i64,
    offset: i64,
) -> Result<(Vec<WithdrawalOrderRow>, i64), sqlx::Error> {
    let rows = sqlx::query_as::<_, WithdrawalOrderRow>(&format!(
        "SELECT {ORDER_COLS} FROM withdrawal_orders WHERE user_id = ? \
         ORDER BY id DESC LIMIT ? OFFSET ?"
    ))
    .bind(user_id)
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?;
    let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM withdrawal_orders WHERE user_id = ?")
        .bind(user_id)
        .fetch_one(pool)
        .await?;
    Ok((rows, total))
}

/// 用户侧单查（越权 = None ⇒ 端点 404；AC-27）。
pub async fn find_user_order(
    pool: &SqlitePool,
    user_id: &str,
    id: i64,
) -> Result<Option<WithdrawalOrderRow>, sqlx::Error> {
    sqlx::query_as::<_, WithdrawalOrderRow>(&format!(
        "SELECT {ORDER_COLS} FROM withdrawal_orders WHERE id = ? AND user_id = ?"
    ))
    .bind(id)
    .bind(user_id)
    .fetch_optional(pool)
    .await
}

/// 管理端分页列表（可筛 status；时间序倒排）。
pub async fn list_admin(
    pool: &SqlitePool,
    status: Option<&str>,
    limit: i64,
    offset: i64,
) -> Result<(Vec<WithdrawalOrderRow>, i64), sqlx::Error> {
    let (where_sql, total): (&str, i64) = match status {
        Some(s) => (
            "WHERE status = ?",
            sqlx::query_scalar("SELECT COUNT(*) FROM withdrawal_orders WHERE status = ?")
                .bind(s)
                .fetch_one(pool)
                .await?,
        ),
        None => (
            "",
            sqlx::query_scalar("SELECT COUNT(*) FROM withdrawal_orders")
                .fetch_one(pool)
                .await?,
        ),
    };
    let sql = format!(
        "SELECT {ORDER_COLS} FROM withdrawal_orders {where_sql} ORDER BY id DESC LIMIT ? OFFSET ?"
    );
    let mut q = sqlx::query_as::<_, WithdrawalOrderRow>(&sql);
    if let Some(s) = status {
        q = q.bind(s);
    }
    let rows = q.bind(limit).bind(offset).fetch_all(pool).await?;
    Ok((rows, total))
}

/// 管理端单查（打款/驳回端点用；404 语义见端点）。
pub async fn find_order(
    pool: &SqlitePool,
    id: i64,
) -> Result<Option<WithdrawalOrderRow>, sqlx::Error> {
    sqlx::query_as::<_, WithdrawalOrderRow>(&format!(
        "SELECT {ORDER_COLS} FROM withdrawal_orders WHERE id = ?"
    ))
    .bind(id)
    .fetch_optional(pool)
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
    use sqlx::{Connection as _, SqliteConnection};

    async fn test_pool() -> (SqlitePool, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("withdrawal.db");
        {
            let mut conn = SqliteConnection::connect_with(
                &SqliteConnectOptions::new()
                    .filename(&path)
                    .create_if_missing(true)
                    .foreign_keys(false)
                    .journal_mode(SqliteJournalMode::Wal),
            )
            .await
            .unwrap();
            // UNQUADBIUM 令③:测试夹具直接应用全仓基线(零迁移链)。
            sqlx::raw_sql(include_str!("../../../db/schema_baseline.sql"))
                .execute(&mut conn)
                .await
                .unwrap();
            sqlx::raw_sql("PRAGMA user_version = 1;")
                .execute(&mut conn)
                .await
                .unwrap();
            let _ = conn.close().await;
        }
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(
                SqliteConnectOptions::new()
                    .filename(&path)
                    .create_if_missing(true)
                    .foreign_keys(true)
                    .journal_mode(SqliteJournalMode::Wal),
            )
            .await
            .unwrap();
        (pool, dir)
    }

    async fn seed_user(pool: &SqlitePool, name: &str) -> String {
        hermes_router_account::store::register_auto(pool, name, None, "hash")
            .await
            .unwrap()
            .id
    }

    async fn topup(pool: &SqlitePool, user: &str, micros: i64, now: TimeStamp) {
        // 充值走「钱包 + 账本双写」真实形态(contra = PLATFORM_EQUITY),
        // 否则无账本背书时提现腿会撞负余额政策(测试自证面必须同生产链)。
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
        let row = crate::wallet::adjust_with_ledger_tx(
            &mut tx,
            user,
            micros,
            "topup",
            "seed",
            None,
            LedgerTxnType::Topup,
            "wallet_adjust",
            "PLATFORM_EQUITY",
            now,
        )
        .await
        .unwrap();
        assert!(row.is_some());
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn request_deducts_and_marks_single_active() {
        let (pool, _dir) = test_pool().await;
        let now = TimeStamp::now();
        let u = seed_user(&pool, "wo_user1").await;
        topup(&pool, &u, 50_000_000, now).await;

        let mut tx = pool.begin().await.unwrap();
        let out = request_tx(&mut tx, &u, 20_000_000, now).await.unwrap();
        let RequestOutcome::Created(order) = out else {
            panic!("expected Created, got {out:?}");
        };
        tx.commit().await.unwrap();
        assert_eq!(order.status, "requested");
        assert_eq!(order.amount_micros, 20_000_000);

        // 余额扣减 + withdraw 流水
        let balance = crate::wallet::balance(&pool, &u).await.unwrap();
        assert_eq!(balance, 30_000_000);
        let kinds: Vec<String> = sqlx::query_scalar(
            "SELECT kind FROM wallet_transactions WHERE user_id = ? ORDER BY id",
        )
        .bind(&u)
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(kinds, vec!["topup", "withdraw"]);

        // 单活动单：第二单被拒
        let mut tx = pool.begin().await.unwrap();
        let out2 = request_tx(&mut tx, &u, 1_000_000, now).await.unwrap();
        assert!(matches!(out2, RequestOutcome::ActiveExists));
        tx.rollback().await.unwrap();

        // 余额不足
        let u2 = seed_user(&pool, "wo_user2").await;
        let mut tx = pool.begin().await.unwrap();
        let out3 = request_tx(&mut tx, &u2, 1_000_000, now).await.unwrap();
        assert!(matches!(
            out3,
            RequestOutcome::InsufficientBalance { balance_micros: 0 }
        ));
        tx.rollback().await.unwrap();

        // 非正金额
        let mut tx = pool.begin().await.unwrap();
        let out4 = request_tx(&mut tx, &u, 0, now).await.unwrap();
        assert!(matches!(out4, RequestOutcome::InvalidAmount));
        tx.rollback().await.unwrap();
    }

    #[tokio::test]
    async fn decide_paid_posts_payout_legs_and_is_idempotent() {
        let (pool, _dir) = test_pool().await;
        let now = TimeStamp::now();
        let u = seed_user(&pool, "wo_user3").await;
        let admin = seed_user(&pool, "wo_admin3").await;
        topup(&pool, &u, 10_000_000, now).await;
        let mut tx = pool.begin().await.unwrap();
        let RequestOutcome::Created(order) = request_tx(&mut tx, &u, 4_000_000, now).await.unwrap()
        else {
            panic!("expected Created");
        };
        tx.commit().await.unwrap();

        let mut tx = pool.begin().await.unwrap();
        let out = decide_tx(
            &mut tx,
            order.id,
            &admin,
            WithdrawalDecision::Paid {
                psp_ref: Some("psp-1"),
            },
            now,
        )
        .await
        .unwrap();
        let DecideOutcome::Decided(row) = out else {
            panic!("expected Decided, got {out:?}");
        };
        tx.commit().await.unwrap();
        assert_eq!(row.status, "paid");
        assert_eq!(row.psp_ref.as_deref(), Some("psp-1"));

        // 重复打款 = AlreadyDecided
        let mut tx = pool.begin().await.unwrap();
        let again = decide_tx(
            &mut tx,
            order.id,
            &admin,
            WithdrawalDecision::Paid { psp_ref: None },
            now,
        )
        .await
        .unwrap();
        assert!(matches!(again, DecideOutcome::AlreadyDecided { .. }));
        tx.rollback().await.unwrap();

        // 账本：两条 withdraw 交易 + 试算平衡；PSP 余额 = 出金
        let (txn_count,): (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM ledger_transactions WHERE txn_type = 'withdraw'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(txn_count, 2, "申请 + 打款两笔账本交易");
        let trial = hermes_router_ledger::account::trial_balance(&pool)
            .await
            .unwrap();
        assert_eq!(trial.difference_micros, 0, "账本恒平衡");
        let psp = hermes_router_ledger::account::account_by_code(
            &pool,
            "PSP_CLEARING",
            ledger_types::OwnerKind::Platform,
            None,
            "usd",
        )
        .await
        .unwrap()
        .unwrap();
        let psp_balance = hermes_router_ledger::account::balance(&pool, psp.id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(psp_balance.balance_micros, -4_000_000, "出金 = PSP 减少");
    }

    #[tokio::test]
    async fn decide_rejected_refunds_and_records_adjust() {
        let (pool, _dir) = test_pool().await;
        let now = TimeStamp::now();
        let u = seed_user(&pool, "wo_user4").await;
        let admin = seed_user(&pool, "wo_admin4").await;
        topup(&pool, &u, 10_000_000, now).await;
        let mut tx = pool.begin().await.unwrap();
        let RequestOutcome::Created(order) = request_tx(&mut tx, &u, 7_000_000, now).await.unwrap()
        else {
            panic!("expected Created");
        };
        tx.commit().await.unwrap();
        assert_eq!(crate::wallet::balance(&pool, &u).await.unwrap(), 3_000_000);

        let mut tx = pool.begin().await.unwrap();
        let out = decide_tx(
            &mut tx,
            order.id,
            &admin,
            WithdrawalDecision::Rejected {
                reason: "invalid bank account",
            },
            now,
        )
        .await
        .unwrap();
        assert!(matches!(out, DecideOutcome::Decided(_)));
        tx.commit().await.unwrap();

        // 余额回滚 + adjust 流水
        assert_eq!(crate::wallet::balance(&pool, &u).await.unwrap(), 10_000_000);
        let row = find_order(&pool, order.id).await.unwrap().unwrap();
        assert_eq!(row.status, "rejected");
        assert_eq!(row.failure_reason.as_deref(), Some("invalid bank account"));
        let (adjust_count,): (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM wallet_transactions WHERE user_id = ? AND kind = 'adjust'",
        )
        .bind(&u)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(adjust_count, 1);
    }
}
