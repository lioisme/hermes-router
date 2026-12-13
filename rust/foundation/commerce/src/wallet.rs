//! 钱包仓储(AURUM_V1 D2/D3):余额 + append-only 流水,金额一律整数
//! micro-USD(shared::money 单源)。
//!
//! 不变量:
//! * 写路径唯一形态 = 事务内「先条件更新余额、后插流水」,余额下限由
//!   条件 UPDATE(`balance_micros + delta >= 0`)守卫,影响行数 0 = 余额不足;
//! * 流水 append-only(无 UPDATE/DELETE 端点),余额可由流水重放校验;
//! * 钱包行惰性创建(读路径 COALESCE 0,首笔写时 upsert),用户创建路径零侵入;
//! * 用户删除 → 钱包与流水 CASCADE(迁移 021),无业务表孤儿。

use hermes_core_data::TimeStamp;
use hermes_router_ledger::{account as ledger_account, post as ledger_post, types as ledger_types};
use serde::Serialize;
use sqlx::{FromRow, SqliteConnection, SqlitePool};

/// 平台权益科目的可承担空间(余额, 负向限额)。铸造/调账预检用 —— 平台侧
/// 只有复式科目，没有独立钱包。
pub async fn platform_equity_backing(pool: &SqlitePool) -> Result<(i64, i64), sqlx::Error> {
    let Some(account) = ledger_account::account_by_code(
        pool,
        "PLATFORM_EQUITY",
        ledger_types::OwnerKind::Platform,
        None,
        "usd",
    )
    .await
    .map_err(ledger_sqlx)?
    else {
        return Ok((0, 0));
    };
    let balance = ledger_account::balance(pool, account.id)
        .await
        .map_err(ledger_sqlx)?
        .map(|b| b.balance_micros)
        .unwrap_or(0);
    Ok((balance, account.negative_limit_micros))
}

pub(crate) fn ledger_sqlx(e: hermes_router_ledger::LedgerError) -> sqlx::Error {
    sqlx::Error::Protocol(e.to_string())
}

/// 单笔流水行(`kind ∈ topup|adjust|usage|producer_income|withdraw|redeem`,六值闭集;
/// WO-153 令③:兑换码核销独立为 `redeem`(平台发放),与在线充值的真金白银分域;
/// 迁移 2075 扩闭集 + 2076 订阅档退役 + 2078 对手方两列 —— 旧「021 闭集」
/// 注释已随链演进失真,本行即修准(DUBNIUM D8 / 审计 DU-G5)。
/// `amount_micros` 带符号:负 = 支出,正 = 充值/调整/生产收入入账)
#[derive(Debug, Clone, FromRow, Serialize)]
pub struct TransactionRow {
    pub id: i64,
    pub user_id: String,
    pub kind: String,
    pub amount_micros: i64,
    pub balance_after: i64,
    pub ref_id: Option<String>,
    pub memo: String,
    pub created_at: TimeStamp,
}

/// 当前余额(缺行 = 0;惰性创建语义的读取侧)。
pub async fn balance(pool: &sqlx::SqlitePool, user_id: &str) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT COALESCE((SELECT balance_micros FROM wallets WHERE user_id = ?), 0)")
        .bind(user_id)
        .fetch_one(pool)
        .await
}

/// 累计入账 / 累计支出(UNQUADUNIUM_V1 令⑮:协议面余额端点的 credit_grants 口径)。
/// 钱包流水正额 = 入账,负额 = 支出;返回 `(granted_micros, used_micros)`。
pub async fn grant_totals(
    pool: &sqlx::SqlitePool,
    user_id: &str,
) -> Result<(i64, i64), sqlx::Error> {
    sqlx::query_as(
        "SELECT \
             COALESCE(SUM(CASE WHEN amount_micros > 0 THEN amount_micros ELSE 0 END), 0), \
             COALESCE(SUM(CASE WHEN amount_micros < 0 THEN -amount_micros ELSE 0 END), 0) \
         FROM wallet_transactions WHERE user_id = ?",
    )
    .bind(user_id)
    .fetch_one(pool)
    .await
}

/// 批量余额(管理端用户列表;WO-120 令③)。
///
/// 单条 `IN` 查询返回 `user_id → balance_micros`，缺行 = 0（惰性创建语义）。
/// 存在理由 = AP15 禁 N+1：逐用户 `balance()` 是 N 次写锁窗口外的 N 次往返。
pub async fn balances_for<'e, E>(
    exec: E,
    user_ids: &[String],
) -> Result<std::collections::HashMap<String, i64>, sqlx::Error>
where
    E: sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    if user_ids.is_empty() {
        return Ok(std::collections::HashMap::new());
    }
    let placeholders = std::iter::repeat_n("?", user_ids.len())
        .collect::<Vec<_>>()
        .join(", ");
    let sql =
        format!("SELECT user_id, balance_micros FROM wallets WHERE user_id IN ({placeholders})");
    let mut q = sqlx::query_as::<_, (String, i64)>(&sql);
    for id in user_ids {
        q = q.bind(id);
    }
    let rows = q.fetch_all(exec).await?;
    Ok(rows
        .into_iter()
        .collect::<std::collections::HashMap<_, _>>())
}

/// 事务内余额(订阅扣费同事务读取)。
pub async fn balance_tx(conn: &mut SqliteConnection, user_id: &str) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT COALESCE((SELECT balance_micros FROM wallets WHERE user_id = ?), 0)")
        .bind(user_id)
        .fetch_one(conn)
        .await
}

/// 事务内确保钱包行存在(余额 0 起步;幂等)。
pub async fn ensure_row_tx(
    conn: &mut SqliteConnection,
    user_id: &str,
    now: TimeStamp,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT OR IGNORE INTO wallets (user_id, balance_micros, updated_at) VALUES (?, 0, ?)",
    )
    .bind(user_id)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(())
}

/// 事务内余额唯一写入口(业主令⑥):所有增减都经此条件 UPDATE。
/// `Ok(false)` = 余额不足(负向);调用方决定回滚/返回 `insufficient_balance`。
/// 上层组合原语必须在同一事务内紧随 `record_tx` 落流水 —— 余额与流水成对。
pub(crate) async fn apply_delta_tx(
    conn: &mut SqliteConnection,
    user_id: &str,
    delta_micros: i64,
    now: TimeStamp,
) -> Result<bool, sqlx::Error> {
    ensure_row_tx(conn, user_id, now).await?;
    let updated = sqlx::query(
        "UPDATE wallets SET balance_micros = balance_micros + ?, updated_at = ? \
         WHERE user_id = ? AND balance_micros + ? >= 0",
    )
    .bind(delta_micros)
    .bind(now)
    .bind(user_id)
    .bind(delta_micros)
    .execute(conn)
    .await?
    .rows_affected();
    Ok(updated > 0)
}

/// 事务内扣款:`amount_micros > 0`;余额不足返回 `Ok(false)`(调用方以
/// `insufficient_balance` 400 中止并整体回滚)。行不存在视为余额 0。
/// CURIUM D5(CU-10):**漏斗内私有** —— 余额减值只许经资金漏斗(扣款必伴随
/// `kind` 流水,见各组合原语);crate 外禁直调(单写漏斗纪律,源码扫描臂钉)。
pub(crate) async fn deduct_tx(
    conn: &mut SqliteConnection,
    user_id: &str,
    amount_micros: i64,
    now: TimeStamp,
) -> Result<bool, sqlx::Error> {
    debug_assert!(amount_micros > 0, "deduct amount must be positive");
    apply_delta_tx(conn, user_id, -amount_micros, now).await
}

/// 流水插入参数(append-only;调用方持有事务边界)。
pub struct LedgerInsert<'a> {
    pub user_id: &'a str,
    pub kind: &'a str,
    pub amount_micros: i64,
    pub balance_after: i64,
    pub ref_id: Option<&'a str>,
    pub memo: &'a str,
    pub now: TimeStamp,
}

/// 事务内记一笔流水(append-only;调用方持有事务边界)。
/// CURIUM D5(CU-10):**漏斗内私有** —— append-only 财务行的写入面收敛:
/// crate 外禁直插(此前平台层曾越域 `UPDATE wallet_transactions.memo`,
/// 现走 [`annotate_withdraw_tx`]);crate 内组合原语(deduct+record 成对)是
/// 唯一合法形态。单写漏斗纪律,源码扫描臂钉。
/// 流水对手方(LAWRENCIUM_V1 D7):由 kind 机械派生 —— 单读自洽,免 join 账本。
/// topup/withdraw 对外部(PSP/银行);usage/producer_income/adjust/redeem 对平台
/// (redeem = 平台以兑换码备付发放,对手方是平台权益而非外部现金通道)。
pub(crate) fn counterparty_kind(kind: &str) -> &'static str {
    match kind {
        "topup" | "withdraw" => "external",
        _ => "platform",
    }
}

pub(crate) async fn record_tx(
    conn: &mut SqliteConnection,
    entry: LedgerInsert<'_>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO wallet_transactions \
         (user_id, kind, amount_micros, balance_after, ref_id, memo, counterparty_kind, created_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(entry.user_id)
    .bind(entry.kind)
    .bind(entry.amount_micros)
    .bind(entry.balance_after)
    .bind(entry.ref_id)
    .bind(entry.memo)
    .bind(counterparty_kind(entry.kind))
    .bind(entry.now)
    .execute(conn)
    .await?;
    Ok(())
}

/// 提现流水说明注解(CURIUM D5 / CU-10):打款凭证回写 / 驳回原因回写
/// `kind='withdraw'` 行的 `memo` 列。**唯一写入口** —— 此前平台层直接
/// `UPDATE wallet_transactions`(越域直写财务表),现收敛到 commerce 漏斗
/// (调用方持事务边界;memo 是表现层语义,不动金额/余额/恒等式)。
pub async fn annotate_withdraw_tx(
    conn: &mut SqliteConnection,
    withdrawal_no: &str,
    memo: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE wallet_transactions SET memo = ? WHERE kind = 'withdraw' AND ref_id = ?")
        .bind(memo)
        .bind(withdrawal_no)
        .execute(conn)
        .await?;
    Ok(())
}

/// 管理员调整(充值/扣减;AURUM_V1 D3):独立事务,先条件更新余额再落流水。
/// 负向透支 → `Ok(None)`(端点层 400 `insufficient_balance`)。
/// `kind` = `topup`(delta > 0)/ `adjust`(delta < 0),由端点层判定传入。
pub async fn adjust(
    pool: &sqlx::SqlitePool,
    user_id: &str,
    delta_micros: i64,
    kind: &str,
    memo: &str,
    now: TimeStamp,
) -> Result<Option<TransactionRow>, sqlx::Error> {
    debug_assert!(delta_micros != 0, "adjust amount must be non-zero");
    // DID-V-002:余额条件更新为资金写事务,BEGIN IMMEDIATE 串行化,根除并发
    // 写升级 SQLITE_BUSY(500);条件 UPDATE 守卫语义不变。
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let out = adjust_tx(&mut tx, user_id, delta_micros, kind, memo, None, now).await?;
    if out.is_none() {
        // 透支失败:整体回滚(不落 ensure_row 的占位行,与历史行为一致)
        tx.rollback().await?;
        return Ok(None);
    }
    tx.commit().await?;
    Ok(out)
}

/// 事务内调整(调用方持有事务;STACK_V1 S1.3:Idempotency-Key 预留/完成须与
/// 资金写同事务,端点经本变体在自身事务内编排)。语义与 [`adjust`] 一致。
///
/// `ref_id`(ARSENIC_V1 D-04):资金流水的回溯锚 —— 管理员调整为 None,
/// 换计划折算为「被让位的旧订阅 id」。**余额条件与流水仍在一处**,
/// 不在别处再写第二份入账形态。
pub async fn adjust_tx(
    conn: &mut SqliteConnection,
    user_id: &str,
    delta_micros: i64,
    kind: &str,
    memo: &str,
    ref_id: Option<&str>,
    now: TimeStamp,
) -> Result<Option<TransactionRow>, sqlx::Error> {
    debug_assert!(delta_micros != 0, "adjust amount must be non-zero");
    if !apply_delta_tx(conn, user_id, delta_micros, now).await? {
        return Ok(None);
    }
    let balance_after: i64 =
        sqlx::query_scalar("SELECT balance_micros FROM wallets WHERE user_id = ?")
            .bind(user_id)
            .fetch_one(&mut *conn)
            .await?;
    sqlx::query(
        "INSERT INTO wallet_transactions \
         (user_id, kind, amount_micros, balance_after, ref_id, memo, counterparty_kind, created_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(user_id)
    .bind(kind)
    .bind(delta_micros)
    .bind(balance_after)
    // ARSENIC_V1 D-04:退款/折算类流水须可回溯到引发它的那张单(旧订阅 id);
    // 一般管理员调整传 None(与历史形态逐字节一致)。
    .bind(ref_id)
    .bind(memo)
    .bind(counterparty_kind(kind))
    .bind(now)
    .execute(&mut *conn)
    .await?;
    let tx_id: i64 = sqlx::query_scalar("SELECT last_insert_rowid()")
        .fetch_one(&mut *conn)
        .await?;
    let row = sqlx::query_as::<_, TransactionRow>(
        "SELECT id, user_id, kind, amount_micros, balance_after, ref_id, memo, created_at \
         FROM wallet_transactions WHERE id = ?",
    )
    .bind(tx_id)
    .fetch_one(&mut *conn)
    .await?;
    Ok(Some(row))
}

/// 复式补腿使用的账本交易类型(经 commerce 转导出,避免平台层直依赖 ledger crate)。
pub use hermes_router_ledger::types::TxnType as LedgerTxnType;

/// 礼品余额入账:平台发放(`kind='redeem'`),与礼品发放单同事务。
///
/// `contra_code` 由资金来源决定:活动 = `PLATFORM_EQUITY`,兑换码 =
/// `PLATFORM_REDEEM_ESCROW`(铸造时已冻结的备付)。`issue_id` 是幂等锚:
/// 重复调用返回同一 `ref_id`,不重复加钱、不重复记账。
pub async fn grant_gift_tx(
    conn: &mut SqliteConnection,
    user_id: &str,
    amount_micros: i64,
    contra_code: &str,
    issue_id: i64,
    memo: &str,
    now: TimeStamp,
) -> Result<Option<String>, sqlx::Error> {
    if amount_micros <= 0 {
        return Ok(None);
    }
    let ref_id = format!("gift:{issue_id}");
    let seen: Option<i64> = sqlx::query_scalar(
        "SELECT 1 FROM wallet_transactions WHERE kind = 'redeem' AND ref_id = ? LIMIT 1",
    )
    .bind(&ref_id)
    .fetch_optional(&mut *conn)
    .await?;
    if seen.is_some() {
        return Ok(Some(ref_id));
    }
    let Some(_) = adjust_tx(
        conn,
        user_id,
        amount_micros,
        "redeem",
        memo,
        Some(&ref_id),
        now,
    )
    .await?
    else {
        return Ok(None);
    };
    post_ledger_delta_tx(
        conn,
        user_id,
        amount_micros,
        LedgerTxnType::Adjustment,
        "gift_issue",
        &issue_id.to_string(),
        contra_code,
        Some(format!("gift:{issue_id}")),
    )
    .await
    .map_err(ledger_sqlx)?;
    Ok(Some(ref_id))
}

/// PLUTONIUM_V1 压力冒烟整改(P0-01):旧钱包单边写的**复式补腿**。
///
/// PLUTONIUM 把「消费扣款 / 充值」接进复式账本后,**所有**旧钱包写路径都必须
/// 与账本**同事务同额**移动,否则:
/// * `wallets.balance_micros` 与 `ledger_balances(USER_WALLET)` 漂移;
/// * 消费扣款的账本腿因 `USER_WALLET` 不足而整笔回滚 ⇒ 调用成功但**零扣费**
///   (静默免单,日志只留一行 `wallet charge failed`)。
///
/// 映射(`delta` = 旧钱包余额变化):
/// * `delta > 0`(平台给用户加钱):借 `contra_code` / 贷 `USER_WALLET`;
/// * `delta < 0`(从用户扣钱):借 `USER_WALLET` / 贷 `contra_code`。
///
/// `idempotency_key` = None 时以调用方事务 + 业务唯一锚保证一次;需要跨重试
/// 幂等的路径(充值结算)仍走各自的既有幂等键。
#[allow(clippy::too_many_arguments)]
pub async fn post_ledger_delta_tx(
    conn: &mut SqliteConnection,
    user_id: &str,
    delta_micros: i64,
    txn_type: LedgerTxnType,
    ref_type: &str,
    ref_id: &str,
    contra_code: &str,
    idempotency_key: Option<String>,
) -> Result<(), hermes_router_ledger::LedgerError> {
    if delta_micros == 0 {
        return Ok(());
    }
    ledger_account::ensure_user_accounts_tx(conn, user_id).await?;
    let wallet = ledger_account::account_by_code_tx(
        conn,
        "USER_WALLET",
        ledger_types::OwnerKind::User,
        Some(user_id),
        "usd",
    )
    .await?
    .ok_or_else(|| {
        hermes_router_ledger::LedgerError::InvalidTransaction("USER_WALLET account missing".into())
    })?;
    let contra = ledger_account::account_by_code_tx(
        conn,
        contra_code,
        ledger_types::OwnerKind::Platform,
        None,
        "usd",
    )
    .await?
    .ok_or_else(|| {
        hermes_router_ledger::LedgerError::InvalidTransaction(format!(
            "platform account {contra_code} missing"
        ))
    })?;
    let (debit, credit, amount) = if delta_micros > 0 {
        (contra.id, wallet.id, delta_micros)
    } else {
        (wallet.id, contra.id, -delta_micros)
    };
    // txn_no 必须全局唯一:业务 ref 可能复用(同一订阅先后退款/扣费、同一用户多次
    // 调账),UUIDv7 后缀只提供身份,不承担幂等语义(幂等锚在业务键)。
    let txn = ledger_types::NewTransaction::two_legs(
        format!("{ref_type}:{ref_id}:{}", uuid::Uuid::now_v7().simple()),
        txn_type,
        ref_type,
        ref_id,
        debit,
        credit,
        amount,
        idempotency_key,
    );
    ledger_post::post_transaction_tx(conn, txn).await?;
    Ok(())
}

/// [`adjust`]/[`adjust_tx`] 的复式版:条件钱包调整 + 同事务账本补腿。
///
/// `ledger_ref_type` 描述钱因何而动(`wallet_adjust` / `subscription` /
/// `redeem_code`);账本 `ref_id` 缺省 = 钱包流水 id(可回溯到唯一一笔流水)。
#[allow(clippy::too_many_arguments)]
pub async fn adjust_with_ledger_tx(
    conn: &mut SqliteConnection,
    user_id: &str,
    delta_micros: i64,
    kind: &str,
    memo: &str,
    wallet_ref_id: Option<&str>,
    txn_type: LedgerTxnType,
    ledger_ref_type: &str,
    contra_code: &str,
    now: TimeStamp,
) -> Result<Option<TransactionRow>, sqlx::Error> {
    let Some(row) = adjust_tx(conn, user_id, delta_micros, kind, memo, wallet_ref_id, now).await?
    else {
        return Ok(None);
    };
    let ledger_ref_id = wallet_ref_id
        .map(str::to_owned)
        .unwrap_or_else(|| row.id.to_string());
    post_ledger_delta_tx(
        conn,
        user_id,
        delta_micros,
        txn_type,
        ledger_ref_type,
        &ledger_ref_id,
        contra_code,
        None,
    )
    .await
    .map_err(ledger_sqlx)?;
    Ok(Some(row))
}

/// 管理端概览(余额 + 流水分页一次取齐;R8 豁免:流水时间序倒排)。
pub async fn wallet_overview(
    pool: &sqlx::SqlitePool,
    user_id: &str,
    limit: i64,
    offset: i64,
) -> Result<(i64, Vec<TransactionRow>, i64), sqlx::Error> {
    let balance = balance(pool, user_id).await?;
    let (rows, total) = list_transactions(pool, user_id, limit, offset).await?;
    Ok((balance, rows, total))
}

/// 流水分页(时间序倒排;R8 豁免登记:流水按时间序,非名称序)。
pub async fn list_transactions(
    pool: &sqlx::SqlitePool,
    user_id: &str,
    limit: i64,
    offset: i64,
) -> Result<(Vec<TransactionRow>, i64), sqlx::Error> {
    // APOGEE_V1 D1.5:两段式分页收口 data crate 单源(AP16)
    let mut f = hermes_core_data::Filter::new();
    f.cond(
        "user_id = ?",
        Some(hermes_core_data::Bind::Text(user_id.to_string())),
    );
    let page = hermes_core_data::run_paged(
        pool,
        hermes_core_data::PagedArgs {
            count_sql: &format!("SELECT COUNT(*) FROM wallet_transactions{}", f.where_sql()),
            list_sql: &format!(
                "SELECT id, user_id, kind, amount_micros, balance_after, ref_id, memo, created_at \
                 FROM wallet_transactions{} ORDER BY id DESC",
                f.where_sql()
            ),
            filter: &f,
            window: hermes_core_data::PageWindow { limit, offset },
        },
    )
    .await?;
    Ok((page.items, page.meta.total))
}

/// 全站钱包流水分页(UNTRINILIUM_V1 D3,WO-129 令⑤:平台账户「全站钱包流水」
/// 管理面数据源)。时间序倒排(R8 豁免同 `list_transactions`);可选 kind 等值、
/// user_id 集合过滤(用户名模糊搜索由 handler 解析成 id 集 —— 业务表关联不入
/// 本层,`usernames_for_ids` 批查补展示名,防 N+1)。
pub async fn list_all_transactions(
    pool: &sqlx::SqlitePool,
    kind: Option<&str>,
    user_ids: &[String],
    limit: i64,
    offset: i64,
) -> Result<(Vec<TransactionRow>, i64), sqlx::Error> {
    // APOGEE_V1 D1.5:两段式分页收口 data crate 单源(AP16)
    let mut f = hermes_core_data::Filter::new();
    if let Some(kind) = kind {
        f.cond(
            "kind = ?",
            Some(hermes_core_data::Bind::Text(kind.to_string())),
        );
    }
    f.cond_in(
        "user_id",
        user_ids
            .iter()
            .map(|u| hermes_core_data::Bind::Text(u.clone()))
            .collect(),
    );
    let page = hermes_core_data::run_paged(
        pool,
        hermes_core_data::PagedArgs {
            count_sql: &format!("SELECT COUNT(*) FROM wallet_transactions{}", f.where_sql()),
            list_sql: &format!(
                "SELECT id, user_id, kind, amount_micros, balance_after, ref_id, memo, created_at \
                 FROM wallet_transactions{} ORDER BY id DESC",
                f.where_sql()
            ),
            filter: &f,
            window: hermes_core_data::PageWindow { limit, offset },
        },
    )
    .await?;
    Ok((page.items, page.meta.total))
}

#[cfg(test)]
mod tests {
    //! VM-07 / TERRA_V1 D6:钱包钱路径不变量的**域内**锁定(此前只有
    //! `tests/platform_kit.rs` 两枚行为用例,条件更新防透支与 append-only
    //! 流水全靠调用方自觉)。
    use super::*;
    use crate::tests_support::test_pool;

    fn ts(e: i64) -> TimeStamp {
        TimeStamp(e)
    }

    /// wallets.user_id 外键指向身份表 ⇒ 测试先落真实用户行(FK 由迁移链建,
    /// 零手抄 DDL;account 在 dev-dependencies 内)。
    async fn seed_user(pool: &sqlx::SqlitePool, name: &str) -> String {
        let id = hermes_router_account::store::new_user_id();
        hermes_router_account::store::register(pool, &id, name, None, "x")
            .await
            .unwrap();
        id
    }

    async fn balance_of(pool: &sqlx::SqlitePool, user: &str) -> i64 {
        balance(pool, user).await.unwrap()
    }

    #[tokio::test]
    async fn adjust_writes_balance_and_one_ledger_row_per_call() {
        let (pool, _dir) = test_pool().await;
        let u1 = seed_user(&pool, "w-u1").await;
        let topup = adjust(&pool, &u1, 5_000_000, "topup", "manual", ts(100))
            .await
            .unwrap()
            .expect("充值成功");
        assert_eq!(topup.balance_after, 5_000_000);
        adjust(&pool, &u1, -1_000_000, "adjust", "扣减", ts(200))
            .await
            .unwrap()
            .expect("余额充足时扣减成功");
        assert_eq!(balance_of(&pool, &u1).await, 4_000_000);
        let (rows, total) = list_transactions(&pool, &u1, 10, 0).await.unwrap();
        assert_eq!(total, 2, "每笔调整恰一条流水(append-only,零原地改)");
        // 倒序:最新在前,且 balance_after 逐笔可对账
        assert_eq!(rows[0].kind, "adjust");
        assert_eq!(rows[0].balance_after, 4_000_000);
        assert_eq!(rows[1].kind, "topup");
        assert_eq!(rows[1].balance_after, 5_000_000);
    }

    /// UNTRINILIUM_V1 D3(令⑤):全站钱包流水 —— 跨用户倒序、kind 等值、
    /// user_id 集合过滤、分页窗口、未知类型空集。
    #[tokio::test]
    async fn list_all_transactions_filters_and_orders() {
        let (pool, _dir) = test_pool().await;
        let ua = seed_user(&pool, "w-all-a").await;
        let ub = seed_user(&pool, "w-all-b").await;
        adjust(&pool, &ua, 3_000_000, "topup", "a1", ts(100))
            .await
            .unwrap();
        adjust(&pool, &ub, 4_000_000, "topup", "b1", ts(200))
            .await
            .unwrap();
        adjust(&pool, &ua, -1_000_000, "adjust", "a2", ts(300))
            .await
            .unwrap();

        // 无过滤:全站三行,id 倒序(最新在前)
        let (rows, total) = list_all_transactions(&pool, None, &[], 10, 0)
            .await
            .unwrap();
        assert_eq!(total, 3);
        assert_eq!(
            rows.iter().map(|r| r.memo.as_str()).collect::<Vec<_>>(),
            ["a2", "b1", "a1"]
        );

        // kind 等值:只算 adjust
        let (rows, total) = list_all_transactions(&pool, Some("adjust"), &[], 10, 0)
            .await
            .unwrap();
        assert_eq!(total, 1);
        assert_eq!(rows[0].memo, "a2");

        // 未知类型 = 空集(如实回空,非报错)
        let (_, total) = list_all_transactions(&pool, Some("nope"), &[], 10, 0)
            .await
            .unwrap();
        assert_eq!(total, 0);

        // user_id 集合过滤:只看 ub
        let (rows, total) = list_all_transactions(&pool, None, std::slice::from_ref(&ub), 10, 0)
            .await
            .unwrap();
        assert_eq!(total, 1);
        assert_eq!(rows[0].user_id, ub);

        // 分页窗口:limit 2 首页 + 偏移第二页
        let (rows, total) = list_all_transactions(&pool, None, &[], 2, 0).await.unwrap();
        assert_eq!(total, 3);
        assert_eq!(rows.len(), 2);
        let (rows, _) = list_all_transactions(&pool, None, &[], 2, 2).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].memo, "a1");
    }

    #[tokio::test]
    async fn overdraft_is_refused_without_trace() {
        let (pool, _dir) = test_pool().await;
        let u2 = seed_user(&pool, "w-u2").await;
        adjust(&pool, &u2, 4_000_000, "topup", "", ts(100))
            .await
            .unwrap();
        let (_, total_before) = list_transactions(&pool, &u2, 1, 0).await.unwrap();
        let out = adjust(&pool, &u2, -10_000_000, "adjust", "透支", ts(200))
            .await
            .unwrap();
        assert!(out.is_none(), "余额不足必须拒绝而非写成负数");
        assert_eq!(balance_of(&pool, &u2).await, 4_000_000);
        let (_, total_after) = list_transactions(&pool, &u2, 1, 0).await.unwrap();
        assert_eq!(total_before, total_after, "被拒调整不得留半行流水");
    }

    #[tokio::test]
    async fn deduct_guard_is_exact_and_single_micro_fair() {
        let (pool, _dir) = test_pool().await;
        let u3 = seed_user(&pool, "w-u3").await;
        adjust(&pool, &u3, 1_000, "topup", "", ts(100))
            .await
            .unwrap();
        let mut tx = pool.begin().await.unwrap();
        // 恰好清零 → 放行
        assert!(deduct_tx(&mut tx, &u3, 1_000, ts(200)).await.unwrap());
        // 一分之差也不允许透支(条件 UPDATE 守卫,非读-改-写)
        assert!(!deduct_tx(&mut tx, &u3, 1, ts(300)).await.unwrap());
        tx.commit().await.unwrap();
        assert_eq!(balance_of(&pool, &u3).await, 0);
    }

    #[tokio::test]
    async fn schema_check_rejects_negative_balance() {
        // 域外裸写(绕过仓储)也必须被 DDL 挡住 —— 条件 UPDATE 与 CHECK 是两道独立闸
        let (pool, _dir) = test_pool().await;
        assert_eq!(
            balance(&pool, "ghost").await.unwrap(),
            0,
            "无行用户余额视图恒 0(读侧不建占位行)"
        );
        let u4 = seed_user(&pool, "w-u4").await;
        adjust(&pool, &u4, 1_000, "topup", "", ts(100))
            .await
            .unwrap();
        let bad = sqlx::query("UPDATE wallets SET balance_micros = -1 WHERE user_id = ?")
            .bind(&u4)
            .execute(&pool)
            .await;
        assert!(bad.is_err(), "CHECK (balance_micros >= 0) 必须拒绝负余额");
        assert_eq!(balance_of(&pool, &u4).await, 1_000, "被拒写入零副作用");
    }

    #[tokio::test]
    async fn ledger_is_per_user_scoped() {
        let (pool, _dir) = test_pool().await;
        let ua = seed_user(&pool, "w-ua").await;
        let ub = seed_user(&pool, "w-ub").await;
        adjust(&pool, &ua, 1_000_000, "topup", "", ts(100))
            .await
            .unwrap();
        adjust(&pool, &ub, 2_000_000, "topup", "", ts(100))
            .await
            .unwrap();
        let (rows, total) = list_transactions(&pool, &ua, 10, 0).await.unwrap();
        assert_eq!(total, 1, "流水分页按 user_id 收窄,禁跨用户泄漏");
        assert_eq!(rows[0].user_id, ua);
        assert_eq!(balance_of(&pool, &ub).await, 2_000_000);
    }

    // ── UNTRIHEXIUM_V1(134次令⑪):冻结/消费/回收/覆盖律 域内锁定 ──────────

    #[tokio::test]
    async fn hold_place_settle_releases_reservation() {
        let (pool, _dir) = test_pool().await;
        let u = seed_user(&pool, "w-h1").await;
        adjust(&pool, &u, 1_000_000, "topup", "", ts(100))
            .await
            .unwrap();
        let g = place_hold(&pool, &u, "req-1", 600_000, 900, ts(200))
            .await
            .unwrap();
        assert!(g.placed, "可用额充足 ⇒ 冻结成功");
        assert_eq!(holds_outstanding(&pool, &u).await.unwrap(), 600_000);
        assert_eq!(balance_of(&pool, &u).await, 1_000_000, "冻结不动余额");
        // 并发窗口的第二个冻结:600k + 500k > 1M 余额 ⇒ 0 行 = 拒
        let g2 = place_hold(&pool, &u, "req-2", 500_000, 900, ts(210))
            .await
            .unwrap();
        assert!(!g2.placed, "Σheld 超余额 ⇒ 结构性拒冻");
        // 结算按实扣消费预留,差额退
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
        settle_hold_tx(&mut tx, "req-1", 200_000).await.unwrap();
        tx.commit().await.unwrap();
        assert_eq!(holds_outstanding(&pool, &u).await.unwrap(), 0);
        assert_eq!(
            balance_of(&pool, &u).await,
            1_000_000,
            "消费预留仍不动余额(实扣走结算链)"
        );
        let (state, settled, refund): (String, i64, i64) = sqlx::query_as(
            "SELECT state, settled_micros, refund_micros FROM wallet_holds WHERE request_id = 'req-1'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(
            (state.as_str(), settled, refund),
            ("settled", 200_000, 400_000)
        );
    }

    #[tokio::test]
    async fn hold_replay_same_request_is_idempotent() {
        let (pool, _dir) = test_pool().await;
        let u = seed_user(&pool, "w-h2").await;
        adjust(&pool, &u, 500_000, "topup", "", ts(100))
            .await
            .unwrap();
        assert!(
            place_hold(&pool, &u, "req-A", 100_000, 900, ts(200))
                .await
                .unwrap()
                .placed
        );
        let again = place_hold(&pool, &u, "req-A", 100_000, 900, ts(210))
            .await
            .unwrap();
        assert!(again.placed, "同请求号重放 = 放行不二次冻结");
        assert_eq!(holds_outstanding(&pool, &u).await.unwrap(), 100_000);
        // 零价档:恒放行零落行
        assert!(
            place_hold(&pool, &u, "req-B", 0, 900, ts(220))
                .await
                .unwrap()
                .placed
        );
        assert_eq!(holds_outstanding(&pool, &u).await.unwrap(), 100_000);
    }

    #[tokio::test]
    async fn expire_holds_recovers_only_due_rows() {
        let (pool, _dir) = test_pool().await;
        let u = seed_user(&pool, "w-h3").await;
        adjust(&pool, &u, 1_000_000, "topup", "", ts(100))
            .await
            .unwrap();
        place_hold(&pool, &u, "req-old", 300_000, 60, ts(1_000))
            .await
            .unwrap();
        place_hold(&pool, &u, "req-live", 300_000, 60, ts(9_000))
            .await
            .unwrap();
        let n = expire_holds(&pool, 2_000, 100).await.unwrap();
        assert_eq!(n, 1, "仅 TTL 到期行回收");
        assert_eq!(holds_outstanding(&pool, &u).await.unwrap(), 300_000);
        // 到期行再结算 = 零作用(非 held 态),实扣照常走结算链
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
        settle_hold_tx(&mut tx, "req-old", 50_000).await.unwrap();
        tx.commit().await.unwrap();
        let state: String =
            sqlx::query_scalar("SELECT state FROM wallet_holds WHERE request_id = 'req-old'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(state, "expired");
        assert!(hold_coverage_violations(&pool).await.unwrap() == 0);
    }

    #[tokio::test]
    async fn hold_settle_records_unbilled_when_charge_exceeds_hold() {
        let (pool, _dir) = test_pool().await;
        let u = seed_user(&pool, "w-h4").await;
        adjust(&pool, &u, 1_000_000, "topup", "", ts(100))
            .await
            .unwrap();
        place_hold(&pool, &u, "req-U", 100_000, 900, ts(200))
            .await
            .unwrap();
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
        settle_hold_tx(&mut tx, "req-U", 300_000).await.unwrap();
        tx.commit().await.unwrap();
        let (settled, refund, unbilled): (i64, i64, i64) = sqlx::query_as(
            "SELECT settled_micros, refund_micros, unbilled_micros FROM wallet_holds WHERE request_id = 'req-U'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(
            (settled, refund, unbilled),
            (100_000, 0, 200_000),
            "实扣超冻结 ⇒ 欠额入观测面"
        );
    }

    #[tokio::test]
    async fn hold_coverage_arm_catches_bare_writes() {
        let (pool, _dir) = test_pool().await;
        let u = seed_user(&pool, "w-h5").await;
        adjust(&pool, &u, 100_000, "topup", "", ts(100))
            .await
            .unwrap();
        assert_eq!(hold_coverage_violations(&pool).await.unwrap(), 0);
        // 域外裸写(绕过条件 INSERT)—— 覆盖律臂必须盯住这类静默毁约
        sqlx::query(
             "INSERT INTO wallet_holds (user_id, request_id, hold_micros, state, created_at, expires_at) \
             VALUES (?1, 'req-ghost', 500000, 'held', 200, 1100)",
        )
        .bind(&u)
        .execute(&pool)
        .await
        .unwrap();
        assert_eq!(hold_coverage_violations(&pool).await.unwrap(), 1);
    }
}

// ─── POLONIUM_V1 D8b/D8e(第七十二次业主令⑥;ADR-PO-06):只读准入 + 单次结算 ──────
//
// 预扣制整链退役:① 请求前按上界冻结资金、② 在途行三态机、③ 结算按实扣 + 释放差额、
// ④ 超期回收 TTL、⑤ 含在途项的二元恒等式 —— 全部退场(表由迁移 2014 归档后退表)。
//
// 现在只剩两条资金事实:
//   * 准入 = [`check_balance`]:**纯读**,不写库、不落行;余额不足 ⇒ 调用方沿用 402;
//   * 结算 = [`charge_usage`]:请求结束后按**实际用量**单事务条件扣款,幂等锚 =
//     `wallet_transactions(kind='usage', ref_id=request_id)`(部分唯一索引
//     `idx_wallet_tx_usage_ref`;同请求号重放 ⇒ 返回既有金额且不再扣款)。
//
// 金额恒等式(I-02,巡检任务 `wallet_ledger_integrity` 守)自此为**一元**:
//   Σ wallet_transactions.amount_micros = wallets.balance_micros
// (旧式左端还要减「在途冻结额」—— 该项随表退役,恒等式不再有第二项。)

/// 只读余额闸结果(`sufficient` = 余额 ≥ 要求额;不含任何在途/冻结概念)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BalanceGate {
    pub balance_micros: i64,
    pub sufficient: bool,
}

// ─── UNTRIHEXIUM_V1(134次令⑪;ADR-UH-01):调用资金冻结(预扣制复活)──────────
//
// **改判留痕**:预扣制整链曾按第七十二次业主令⑥退役(POLONIUM D8,迁移 2014);
// 业主 2026-11-19 令⑪明令重启 —— 「调用模型时需要冻结一笔资金,避免短时间内
// 超量请求导致欠费…不会出现一笔资金长期被冻结」。
//
// 与退役前设计的本质差别:冻结 = **虚拟预留**,不写流水、不动余额:
//   * 可用额 = `balance − Σheld(user)`;冻结点用**条件 INSERT**(`hold_micros ≤
//     可用额` 写在 SQL 里)一次语句完成「查-占」,并发下 Σheld 永不超出余额
//     ⇒ 透支在冻结点结构性不可表达(与条件 UPDATE 同一纪律);
//   * 钱包恒等式 `Σ流水 = 余额` 保持**一元成立**(held 不是资金事实);
//     新增不变量 = 覆盖律 `Σheld ≤ balance`(integrity 巡检盯);
//   * 「不长期冻结」的根 = 三重释放:①终态事务按实扣消费(settle,差额退);
//     ②无结算的请求(中断/半途失败)零额消费;③TTL 到期维护任务全额回收
//     (expired)。同请求幂等锚防二次冻结与二次释放。

/// 冻结结果(`placed = false` = 可用额不足,调用方 402;`hold_micros = 0` =
/// 零价档免冻结,恒放行)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HoldGate {
    pub placed: bool,
    pub hold_micros: i64,
    pub balance_micros: i64,
}

/// 请求前冻结一笔虚拟预留(条件 INSERT 单语句,`BEGIN` 外零显式事务):
///
/// * `hold_micros <= 0` ⇒ 恒放行不落行(零价档);
/// * 同 `request_id` 已有行(任意态)⇒ 重放,放行不二次冻结;
/// * 否则 `hold_micros ≤ 余额 − Σheld` 才落 `held` 行;0 行 = 可用额不足。
pub async fn place_hold(
    pool: &SqlitePool,
    user_id: &str,
    request_id: &str,
    hold_micros: i64,
    ttl_secs: i64,
    now: TimeStamp,
) -> Result<HoldGate, sqlx::Error> {
    if hold_micros <= 0 {
        return Ok(HoldGate {
            placed: true,
            hold_micros: 0,
            balance_micros: balance(pool, user_id).await?,
        });
    }
    let existing: Option<i64> =
        sqlx::query_scalar("SELECT hold_micros FROM wallet_holds WHERE request_id = ?")
            .bind(request_id)
            .fetch_optional(pool)
            .await?;
    if let Some(held) = existing {
        return Ok(HoldGate {
            placed: true,
            hold_micros: held,
            balance_micros: balance(pool, user_id).await?,
        });
    }
    let inserted = sqlx::query(
        "INSERT INTO wallet_holds (user_id, request_id, hold_micros, state, created_at, expires_at) \
         SELECT ?1, ?2, ?3, 'held', ?4, ?4 + ?5 WHERE ?3 <= \
           (SELECT COALESCE((SELECT balance_micros FROM wallets WHERE user_id = ?1), 0) \
                  - MAX((SELECT COALESCE(SUM(hold_micros), 0) FROM wallet_holds \
                         WHERE user_id = ?1 AND state = 'held'), \
                        (SELECT COALESCE(SUM(amount_micros), 0) FROM settlement_outbox \
                         WHERE subject_user_id = ?1 AND status IN ('pending','processing'))))",
    )
    .bind(user_id)
    .bind(request_id)
    .bind(hold_micros)
    .bind(now.0)
    .bind(ttl_secs.max(1))
    .execute(pool)
    .await?
    .rows_affected();
    Ok(HoldGate {
        placed: inserted > 0,
        hold_micros,
        balance_micros: balance(pool, user_id).await?,
    })
}

/// 终态事务内按实扣消费预留(幂等:非 `held` 态零作用)。
/// `charged = 0`(失败/零结算/中断)⇒ 全额退;实扣 > 冻结 ⇒ 差额记
/// `unbilled`(观测红态,资金事实仍由应收切片承载)。
pub async fn settle_hold_tx(
    tx: &mut SqliteConnection,
    request_id: &str,
    charged_micros: i64,
) -> Result<(), sqlx::Error> {
    let charged = charged_micros.max(0);
    sqlx::query(
        "UPDATE wallet_holds SET state = 'settled', \
           settled_micros = MIN(hold_micros, ?2), \
           refund_micros = hold_micros - MIN(hold_micros, ?2), \
           unbilled_micros = MAX(0, ?2 - hold_micros) \
         WHERE request_id = ?1 AND state = 'held'",
    )
    .bind(request_id)
    .bind(charged)
    .execute(tx)
    .await?;
    Ok(())
}

/// 用户当前在途冻结额(可用额 = `balance − 本值`)。
pub async fn holds_outstanding(pool: &SqlitePool, user_id: &str) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COALESCE(SUM(hold_micros), 0) FROM wallet_holds \
         WHERE user_id = ? AND state = 'held'",
    )
    .bind(user_id)
    .fetch_one(pool)
    .await
}

/// 全量零额释放(网关关停广播 `interrupt(None)`:单写者进程内全部在途调用
/// 同批终态 ⇒ 全部在途冻结同批释放;幂等:非 held 态零作用)。
pub async fn release_all_holds_tx(tx: &mut SqliteConnection) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE wallet_holds SET state = 'settled', settled_micros = 0, \
           refund_micros = hold_micros WHERE state = 'held'",
    )
    .execute(tx)
    .await?;
    Ok(())
}

/// TTL 到期的在途冻结全额回收(维护任务调用;返回回收行数)。
/// 释放后该请求若仍来结算,`settle_hold_tx` 对 `held` 守卫零作用 —— 实扣照常。
pub async fn expire_holds(pool: &SqlitePool, now: i64, limit: i64) -> Result<u64, sqlx::Error> {
    // CALL_LEDGER_DECOUPLE_V1: a hold whose settlement intent is still pending
    // must survive its TTL; releasing it early would let a call escape billing.
    let n = sqlx::query(
        "UPDATE wallet_holds SET state = 'expired', refund_micros = hold_micros \
         WHERE id IN (SELECT h.id FROM wallet_holds h \
                      WHERE h.state = 'held' AND h.expires_at <= ?1 \
                        AND NOT EXISTS (SELECT 1 FROM settlement_outbox o \
                                        WHERE o.event_id = h.request_id \
                                          AND o.status IN ('pending','processing')) \
                      LIMIT ?2)",
    )
    .bind(now)
    .bind(limit)
    .execute(pool)
    .await?
    .rows_affected();
    Ok(n as u64)
}

/// 测试臂:覆盖律违例计数(Σheld(user) > balance(user) 的用户数)。
/// 冻结点条件 INSERT 在结构上排除此态;仅由域内单测断言使用。
#[cfg(test)]
pub async fn hold_coverage_violations(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM (SELECT h.user_id FROM wallet_holds h \
         LEFT JOIN wallets w ON w.user_id = h.user_id \
         WHERE h.state = 'held' GROUP BY h.user_id \
         HAVING SUM(h.hold_micros) > COALESCE(w.balance_micros, 0))",
    )
    .fetch_one(pool)
    .await
}

/// 请求前**只读**余额检查:零写库、零落行(用户无钱包行按 0 余额处理)。
/// `required_micros <= 0`(零价档)⇒ 恒 `sufficient = true`。
pub async fn check_balance(
    pool: &SqlitePool,
    user_id: &str,
    required_micros: i64,
) -> Result<BalanceGate, sqlx::Error> {
    let balance_micros = balance(pool, user_id).await?;
    // In-flight economic reservations: holds and pending settlement intents
    // describe the same calls, so take the larger, never the sum.
    let holds = holds_outstanding(pool, user_id).await?;
    let pending = crate::settlement::pending_micros(pool, user_id).await?;
    let available = balance_micros.saturating_sub(holds.max(pending));
    Ok(BalanceGate {
        balance_micros,
        sufficient: required_micros <= 0 || available >= required_micros,
    })
}

/// 结算结果:实扣 / 欠额 / 是否落了流水(同请求号重放 = false)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChargeOutcome {
    /// 本笔实际扣款(micro-USD;平台代付 = 0)
    pub charged_micros: i64,
    /// 应扣超出可用余额的欠额(> 0 = 平台应收承接;绝不写成负余额)
    pub unbilled_micros: i64,
    /// 平台代付金额(= 生产者应收;payer=Platform 时)
    pub subsidy_micros: i64,
    /// WO-162:平台承担的消费者应付(奖励额度卡折让;payer=User 的部分覆盖)
    pub covered_micros: i64,
    /// 生产者实收(=  producer_cost;Payee::Platform 时为 0)
    pub producer_received_micros: i64,
    /// 是否落了 usage 流水(重放 = false)
    pub ledger_written: bool,
}

/// 按实际用量**单次**结算(`BEGIN IMMEDIATE` 单事务;禁读-改-写):
///
/// ① 幂等 —— 已有 `kind='usage' AND ref_id=request_id` 流水 ⇒ 返回既有金额且
///    **不再扣款**(`ledger_written = false`);
/// ② 否则读余额,`settled = min(charged, available)`、`unbilled = charged − settled`;
/// ③ **条件 UPDATE**(`balance_micros >= settled` 写在 SQL 里,`rows_affected()`
///    判定;余额 CHECK 不得被突破)。0 行 = 并发下余额已不足 ⇒ 回滚 + `Err`
///    (宁可不结算,也不落「记了账却没扣钱」或负余额的行);
/// ④ 插一条 `kind='usage'` 流水(`amount_micros = −settled`,`balance_after` = 新余额)。
///    **`settled = 0` 也插**:它同时是幂等锚 —— 否则同一请求号会被反复尝试扣款。
///
/// AURUM_V2 D2 初中期生产者分账腿；FERRUM_V1 D6 起 = **实时入钱包**（不再有
/// 待结算缓冲）。
#[derive(Debug, Clone, Copy)]
pub struct ProducerAccrual<'a> {
    pub user_id: &'a str,
    /// 生产者成本（micro-USD；0 = 不落生产者腿）。
    pub cost_micros: i64,
}

/// 结算支付方(LAWRENCIUM_V1 D6 / 业主令⑩):消费者钱包 / 平台代付。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Payer {
    User,
    Platform,
}

/// 结算收款方(令⑨):用户生产者(凭证提交者) / 平台自营供应。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Payee {
    Producer,
    Platform,
}

/// 结算派生单源(UNQUADPENTIUM_V1 令⑥边界收口:自网关 invoker 下沉 ——
/// payer/payee/status 三派生只有这一份,调用记录与钱包流水同源)。
///
/// 类型 → 支付方(LAWRENCIUM_V1 D6 令⑩:free/test = 平台代付)。
pub fn settlement_payer(model_tier: &str) -> Payer {
    match model_tier {
        "free" | "test" => Payer::Platform,
        _ => Payer::User,
    }
}

/// 有无用户生产者 → 收款方(令⑨)。
pub fn settlement_payee(has_producer: bool) -> Payee {
    if has_producer {
        Payee::Producer
    } else {
        Payee::Platform
    }
}

/// 结算状态闭集(与调用台账结算状态 CHECK 同集;两侧取值域逐字一致)。
pub fn settlement_status(
    payer: Payer,
    payee: Payee,
    quote_micros: i64,
    unbilled_micros: i64,
) -> &'static str {
    if payee == Payee::Platform {
        return "platform_supplied";
    }
    match payer {
        Payer::Platform => "platform_paid",
        Payer::User if unbilled_micros > 0 => "partial_unbilled",
        Payer::User if quote_micros > 0 => "user_paid",
        Payer::User => "zero_value",
    }
}

/// 一次调用的结算请求(四要素显式:payer / payee / 应付 / 生产者应收)。
#[derive(Debug, Clone, Copy)]
pub struct SettlementRequest<'a> {
    pub user_id: &'a str,
    pub request_id: &'a str,
    /// 消费者应扣(原价 × 出售倍率;钱包按余额封顶) —— FLEROVIUM D2/D5
    pub chargeable_micros: i64,
    pub payer: Payer,
    pub payee: Payee,
    /// 生产者用户(仅 `Payee::Producer` 有值)
    pub producer_user_id: Option<&'a str>,
    /// 生产者应收(原价 × 收购倍率;`Payee::Platform` = 自营对价)
    pub producer_receivable_micros: i64,
    /// WO-162(令②):平台承担的消费者应付(奖励额度卡折让;0 = 无)。
    /// 仅 `Payer::User` 生效:用户应付 = chargeable − covered;复式腿
    /// 借 PLATFORM_SUBSIDY(covered)以保持借贷平衡。
    pub platform_covered_micros: i64,
    pub now: TimeStamp,
}

/// 按实际用量**单次**结算(LAWRENCIUM_V1 D6;唯一结算入口)。
///
/// 会计腿(同事务、成对平衡):
/// * payer=User 且 payable>0:借 USER_WALLET(实付) / 借 PLATFORM_RECEIVABLE(欠额) /
///   贷 PLATFORM_REVENUE(应付);
/// * producer_cost>0:借 PLATFORM_COST(payer=User)或 PLATFORM_SUBSIDY(payer=Platform) /
///   贷 生产者钱包(Payee::Producer)或 PLATFORM_OWNED_SUPPLY(Payee::Platform)。
///
/// 欠额不消失:由平台应收承接;生产者仍按应收全额入账(平台承担信用风险)。
/// 零值调用(应付 0 且生产者应收 0)不落账本,但 usage 流水仍落一条 amount 0
/// 的幂等锚。
pub async fn settle_usage(
    pool: &SqlitePool,
    req: SettlementRequest<'_>,
) -> Result<ChargeOutcome, sqlx::Error> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let outcome = settle_usage_tx(&mut tx, req).await?;
    tx.commit().await?;
    Ok(outcome)
}

/// 调用终态与资金共用事务；提交或回滚由调用方负责。
pub async fn settle_usage_tx(
    tx: &mut SqliteConnection,
    req: SettlementRequest<'_>,
) -> Result<ChargeOutcome, sqlx::Error> {
    let payable = req.chargeable_micros.max(0);
    let producer_cost = req.producer_receivable_micros.max(0);
    let producer_user = match req.payee {
        Payee::Producer => Some(req.producer_user_id.ok_or_else(|| {
            sqlx::Error::Protocol("producer settlement requires a submitter identity".into())
        })?),
        Payee::Platform => None,
    };
    ledger_account::ensure_user_accounts_tx(&mut *tx, req.user_id)
        .await
        .map_err(ledger_sqlx)?;
    if let Some(uid) = producer_user {
        ledger_account::ensure_user_accounts_tx(&mut *tx, uid)
            .await
            .map_err(ledger_sqlx)?;
    }
    // ① 幂等锚(按用户作用域;重放返回既有金额,不再扣款/不再入账)
    let existing: Option<i64> = sqlx::query_scalar(
        "SELECT amount_micros FROM wallet_transactions \
         WHERE kind = 'usage' AND ref_id = ? AND user_id = ? ORDER BY id DESC LIMIT 1",
    )
    .bind(req.request_id)
    .bind(req.user_id)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(amount_micros) = existing {
        let (unbilled_micros, producer_received_micros, subsidy_micros, covered_micros): (
            i64,
            i64,
            i64,
            i64,
        ) = sqlx::query_as(
            "SELECT \
                 COALESCE((SELECT SUM(amount_micros) FROM platform_receivables \
                           WHERE ref_kind = 'call' AND ref_id = ?1 AND user_id = ?2), 0), \
                 COALESCE((SELECT SUM(amount_micros) FROM wallet_transactions \
                           WHERE kind = 'producer_income' AND ref_id = ?1), 0), \
                 COALESCE((SELECT json_extract(metadata, '$.subsidy_micros') \
                           FROM ledger_transactions WHERE idempotency_key = 'usage:' || ?1), 0), \
                 COALESCE((SELECT json_extract(metadata, '$.platform_covered_micros') \
                           FROM ledger_transactions WHERE idempotency_key = 'usage:' || ?1), 0)",
        )
        .bind(req.request_id)
        .bind(req.user_id)
        .fetch_one(&mut *tx)
        .await?;
        return Ok(ChargeOutcome {
            charged_micros: -amount_micros,
            unbilled_micros,
            subsidy_micros,
            covered_micros,
            producer_received_micros,
            ledger_written: false,
        });
    }
    // ② 实付 / 欠额 / 平台代付(WO-162:奖励额度卡 = 平台承担 covered,用户付余下)
    let available = balance_tx(tx, req.user_id).await?;
    let covered = if req.payer == Payer::User {
        req.platform_covered_micros.clamp(0, payable)
    } else {
        0
    };
    let user_payable = payable - covered;
    let (charged, unbilled, subsidy) = match req.payer {
        Payer::User => {
            let charged = user_payable.min(available.max(0));
            (charged, user_payable - charged, 0)
        }
        Payer::Platform => (0, 0, producer_cost),
    };
    // RUTHERFORDIUM D3(RT-C4):欠额落**用户维应收切片**(同事务;充值按 FIFO
    // 冲抵,Σ未清 ⇄ PLATFORM_RECEIVABLE 科目余额由 integrity 巡检盯住)
    if unbilled > 0 {
        crate::receivable::record_tx(tx, req.user_id, unbilled, req.request_id, req.now).await?;
    }
    // 结算只写用户钱包 + 复式账本；平台侧不再有独立钱包/平台账户。
    // 未收欠额仍落 platform_receivables 切片账，充值冲抵时回笼。
    // ③ 条件扣款(守卫在唯一漏斗内;false = 并发窗口余额不足)
    if charged > 0 && !apply_delta_tx(tx, req.user_id, -charged, req.now).await? {
        return Err(sqlx::Error::Protocol(
            "wallet charge would overdraw balance (settled > available)".into(),
        ));
    }
    // ④ 消费者流水(amount 0 也落 = 幂等锚)
    let balance_after = balance_tx(tx, req.user_id).await?;
    let memo = "model call".to_string();
    record_tx(
        tx,
        LedgerInsert {
            user_id: req.user_id,
            kind: "usage",
            amount_micros: -charged,
            balance_after,
            ref_id: Some(req.request_id),
            memo: &memo,
            now: req.now,
        },
    )
    .await?;
    // ⑤ 复式结算(唯一 post 点)
    let ledger_written = post_settlement_tx(
        tx,
        &req,
        payable,
        charged,
        unbilled,
        covered,
        producer_cost,
        producer_user,
    )
    .await?;
    // ⑥ 生产者钱包即时入账(Payee::Producer;平台自营不产生用户入账)
    if let Some(uid) = producer_user {
        if !apply_delta_tx(tx, uid, producer_cost, req.now).await? {
            return Err(sqlx::Error::Protocol(
                "producer wallet delta failed after ensure_row".into(),
            ));
        }
        let producer_balance = balance_tx(tx, uid).await?;
        record_tx(
            tx,
            LedgerInsert {
                user_id: uid,
                kind: "producer_income",
                amount_micros: producer_cost,
                balance_after: producer_balance,
                ref_id: Some(req.request_id),
                memo: &format!("model provided (call {})", req.request_id),
                now: req.now,
            },
        )
        .await?;
    }
    Ok(ChargeOutcome {
        charged_micros: charged,
        unbilled_micros: unbilled,
        subsidy_micros: subsidy,
        covered_micros: covered,
        producer_received_micros: if producer_user.is_some() {
            producer_cost
        } else {
            0
        },
        ledger_written,
    })
}

/// 复式结算腿(单点;返回是否落账本)。
/// 参数 = 结算四要素 + 结果三额 + 折让额,均为正交事实(不合并成 struct 反而增一层);
/// WO-162 新增 `covered` 后超 clippy 阈值,登记豁免而非拆包。
#[allow(clippy::too_many_arguments)]
async fn post_settlement_tx(
    tx: &mut sqlx::SqliteConnection,
    req: &SettlementRequest<'_>,
    payable: i64,
    charged: i64,
    unbilled: i64,
    covered: i64,
    producer_cost: i64,
    producer_user: Option<&str>,
) -> Result<bool, sqlx::Error> {
    use ledger_types::{Direction, EntryInput, OwnerKind};
    let mut entries: Vec<EntryInput> = Vec::new();
    if req.payer == Payer::User && payable > 0 {
        let wallet = ledger_account::account_by_code_tx(
            tx,
            "USER_WALLET",
            OwnerKind::User,
            Some(req.user_id),
            "usd",
        )
        .await
        .map_err(ledger_sqlx)?
        .ok_or_else(|| sqlx::Error::Protocol("USER_WALLET account missing".into()))?;
        let revenue = ledger_account::account_by_code_tx(
            tx,
            "PLATFORM_REVENUE",
            OwnerKind::Platform,
            None,
            "usd",
        )
        .await
        .map_err(ledger_sqlx)?
        .ok_or_else(|| sqlx::Error::Protocol("PLATFORM_REVENUE account missing".into()))?;
        if charged > 0 {
            entries.push(EntryInput {
                account_id: wallet.id,
                direction: Direction::Debit,
                amount_micros: charged,
            });
        }
        if unbilled > 0 {
            let receivable = ledger_account::account_by_code_tx(
                tx,
                "PLATFORM_RECEIVABLE",
                OwnerKind::Platform,
                None,
                "usd",
            )
            .await
            .map_err(ledger_sqlx)?
            .ok_or_else(|| sqlx::Error::Protocol("PLATFORM_RECEIVABLE account missing".into()))?;
            entries.push(EntryInput {
                account_id: receivable.id,
                direction: Direction::Debit,
                amount_micros: unbilled,
            });
        }
        // WO-162:奖励额度卡折让 = 平台费用(借方;与 REVENUE 全额贷方配对保持平衡)。
        if covered > 0 {
            let subsidy = ledger_account::account_by_code_tx(
                tx,
                "PLATFORM_SUBSIDY",
                OwnerKind::Platform,
                None,
                "usd",
            )
            .await
            .map_err(ledger_sqlx)?
            .ok_or_else(|| sqlx::Error::Protocol("PLATFORM_SUBSIDY account missing".into()))?;
            entries.push(EntryInput {
                account_id: subsidy.id,
                direction: Direction::Debit,
                amount_micros: covered,
            });
        }
        entries.push(EntryInput {
            account_id: revenue.id,
            direction: Direction::Credit,
            amount_micros: payable,
        });
    }
    if producer_cost > 0 {
        let debit_code = if req.payer == Payer::User {
            "PLATFORM_COST"
        } else {
            "PLATFORM_SUBSIDY"
        };
        let cost =
            ledger_account::account_by_code_tx(tx, debit_code, OwnerKind::Platform, None, "usd")
                .await
                .map_err(ledger_sqlx)?
                .ok_or_else(|| sqlx::Error::Protocol(format!("{debit_code} account missing")))?;
        entries.push(EntryInput {
            account_id: cost.id,
            direction: Direction::Debit,
            amount_micros: producer_cost,
        });
        let credit = match producer_user {
            Some(uid) => ledger_account::account_by_code_tx(
                tx,
                "USER_WALLET",
                OwnerKind::User,
                Some(uid),
                "usd",
            )
            .await
            .map_err(ledger_sqlx)?
            .ok_or_else(|| sqlx::Error::Protocol("producer USER_WALLET account missing".into()))?,
            None => ledger_account::account_by_code_tx(
                tx,
                "PLATFORM_OWNED_SUPPLY",
                OwnerKind::Platform,
                None,
                "usd",
            )
            .await
            .map_err(ledger_sqlx)?
            .ok_or_else(|| sqlx::Error::Protocol("PLATFORM_OWNED_SUPPLY account missing".into()))?,
        };
        entries.push(EntryInput {
            account_id: credit.id,
            direction: Direction::Credit,
            amount_micros: producer_cost,
        });
    }
    if entries.len() < 2 {
        return Ok(false);
    }
    let producer_cost_for_meta = if producer_user.is_some() {
        producer_cost
    } else {
        0
    };
    let txn = ledger_types::NewTransaction {
        txn_no: format!("usage:{}", req.request_id),
        txn_type: ledger_types::TxnType::UsageCharge,
        currency: "usd".to_string(),
        idempotency_key: Some(format!("usage:{}", req.request_id)),
        ref_type: "call".to_string(),
        ref_id: req.request_id.to_string(),
        reversal_of: None,
        metadata: serde_json::json!({
            "payer_kind": if req.payer == Payer::User { "user" } else { "platform" },
            "payee_kind": if producer_user.is_some() { "user" } else { "platform" },
            "chargeable_micros": payable,
            "charged_micros": charged,
            "unbilled_micros": unbilled,
            "subsidy_micros": if req.payer == Payer::Platform { producer_cost } else { 0 },
            // WO-162(令②):奖励额度卡折让(平台承担;仅 payer=User 的部分/全额覆盖)
            "platform_covered_micros": covered,
            "producer_user_id": producer_user,
            "producer_receivable_micros": producer_cost_for_meta,
            "platform_margin_micros": payable - producer_cost_for_meta,
        }),
        entries,
    };
    ledger_post::post_transaction_tx(tx, txn)
        .await
        .map_err(ledger_sqlx)?;
    Ok(true)
}

/// 一次调用（或一批调用）的资金事实只读投影（FLEROVIUM_V1 D5;令⑤）。
///
/// 调用记录域只存定价事实与状态；**金额权威**在钱包域(`wallet_transactions`)
/// 与应收域(`platform_receivables`)。账单读取时按页一次批量查询，两域以
/// `request_id` 弱关联；键 = `(request_id, user_id)`。
#[derive(Debug, Clone, Default)]
pub struct CallMoneyFacts {
    paid: std::collections::HashMap<(String, String), i64>,
    received: std::collections::HashMap<(String, String), i64>,
    unbilled: std::collections::HashMap<(String, String), i64>,
}

impl CallMoneyFacts {
    /// 实付（usage 流水绝对值；无流水 = None = 未结算）
    pub fn paid(&self, request_id: &str, user_id: &str) -> Option<i64> {
        self.paid
            .get(&(request_id.to_string(), user_id.to_string()))
            .copied()
    }

    /// 实收（producer_income 流水；无流水 = None = 未结算）
    pub fn received(&self, request_id: &str, user_id: &str) -> Option<i64> {
        self.received
            .get(&(request_id.to_string(), user_id.to_string()))
            .copied()
    }

    /// 欠额（应收切片原始金额;已清部分不改变“本次调用曾欠多少”）。
    pub fn unbilled(&self, request_id: &str, user_id: &str) -> i64 {
        self.unbilled
            .get(&(request_id.to_string(), user_id.to_string()))
            .copied()
            .unwrap_or(0)
    }
}

/// 批量读取资金事实（单查询/域;页大小 ≤ 100，零 N+1）。
pub async fn call_money_facts(
    pool: &SqlitePool,
    settlement_refs: &[String],
) -> Result<CallMoneyFacts, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let facts = call_money_facts_tx(&mut tx, settlement_refs).await?;
    tx.commit().await?;
    Ok(facts)
}

/// 调用列表与资金投影共用只读事务快照。
pub async fn call_money_facts_tx(
    conn: &mut SqliteConnection,
    settlement_refs: &[String],
) -> Result<CallMoneyFacts, sqlx::Error> {
    let mut out = CallMoneyFacts::default();
    if settlement_refs.is_empty() {
        return Ok(out);
    }
    {
        let mut qb = sqlx::QueryBuilder::new(
            "SELECT ref_id, user_id, kind, amount_micros FROM wallet_transactions \
             WHERE kind IN ('usage', 'producer_income') AND ref_id IN (",
        );
        let mut sep = qb.separated(", ");
        for id in settlement_refs {
            sep.push_bind(id);
        }
        sep.push_unseparated(")");
        let rows: Vec<(String, String, String, i64)> =
            qb.build_query_as().fetch_all(&mut *conn).await?;
        for (ref_id, user_id, kind, amount) in rows {
            let key = (ref_id, user_id);
            if kind == "usage" {
                *out.paid.entry(key).or_default() -= amount;
            } else {
                *out.received.entry(key).or_default() += amount;
            }
        }
    }
    {
        let mut qb = sqlx::QueryBuilder::new(
            "SELECT ref_id, user_id, amount_micros FROM platform_receivables \
             WHERE ref_kind = 'call' AND ref_id IN (",
        );
        let mut sep = qb.separated(", ");
        for id in settlement_refs {
            sep.push_bind(id);
        }
        sep.push_unseparated(")");
        let rows: Vec<(String, String, i64)> = qb.build_query_as().fetch_all(&mut *conn).await?;
        for (ref_id, user_id, amount) in rows {
            *out.unbilled.entry((ref_id, user_id)).or_default() += amount;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod curium_funnel_tests {
    //! CURIUM_V1 D5(第九十三次业主令④ / CU-10):`balance_after` 快照列巡检
    //! 与提现 memo 注解唯一写入口的域内锁定。
    use super::*;
    use crate::tests_support::test_pool;

    fn ts(e: i64) -> TimeStamp {
        TimeStamp(e)
    }

    async fn seed_user(pool: &sqlx::SqlitePool, name: &str) -> String {
        let id = hermes_router_account::store::new_user_id();
        hermes_router_account::store::register(pool, &id, name, None, "x")
            .await
            .unwrap();
        id
    }

    #[tokio::test]
    async fn wallet_ledger_financial_columns_are_append_only() {
        let (pool, _dir) = test_pool().await;
        let u = seed_user(&pool, "h1-5-append").await;
        adjust(&pool, &u, 5_000_000, "topup", "fixture", ts(100))
            .await
            .unwrap()
            .expect("注资成功");

        let deleted = sqlx::query("DELETE FROM wallet_transactions WHERE user_id = ?")
            .bind(&u)
            .execute(&pool)
            .await
            .unwrap_err();
        assert!(deleted.to_string().contains("append-only"), "{deleted}");

        let mutated = sqlx::query(
            "UPDATE wallet_transactions SET amount_micros = amount_micros + 1 WHERE user_id = ?",
        )
        .bind(&u)
        .execute(&pool)
        .await
        .unwrap_err();
        assert!(
            mutated
                .to_string()
                .contains("financial columns are append-only"),
            "{mutated}"
        );

        // memo 是注解而非财务事实,仍可更新(withdraw psp ref 路径依赖)。
        sqlx::query("UPDATE wallet_transactions SET memo = 'annotated' WHERE user_id = ?")
            .bind(&u)
            .execute(&pool)
            .await
            .expect("memo update stays allowed");

        // 删户级联的验证属**宿主域**(账号生命周期):commerce 不认 `users` 表
        // (PL-07 边界),该用例已迁 `api/tests/orbit_users.rs`。
    }

    #[tokio::test]
    async fn annotate_withdraw_updates_memo_only() {
        let (pool, _dir) = test_pool().await;
        let u = seed_user(&pool, "curium-ann").await;
        let mut tx = pool.begin().await.unwrap();
        record_tx(
            &mut tx,
            LedgerInsert {
                user_id: &u,
                kind: "withdraw",
                amount_micros: -1_000_000,
                balance_after: 0,
                ref_id: Some("W20261027001"),
                memo: "",
                now: ts(100),
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let mut tx = pool.begin().await.unwrap();
        annotate_withdraw_tx(&mut tx, "W20261027001", "PSP-REF-1")
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let (memo, amount): (String, i64) = sqlx::query_as(
            "SELECT memo, amount_micros FROM wallet_transactions \
             WHERE kind = 'withdraw' AND ref_id = 'W20261027001'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(memo, "PSP-REF-1");
        assert_eq!(amount, -1_000_000, "注解只动 memo,金额面零变化");
    }
}

#[cfg(test)]
mod lawrencium_settlement_tests {
    //! LAWRENCIUM_V1 D6(业主令⑨⑩⑪):payer/payee 四要素结算 ——
    //! 平台代付、欠额资产化、平台自营三条主径。
    use super::*;
    use crate::tests_support::test_pool;

    fn ts(e: i64) -> TimeStamp {
        TimeStamp(e)
    }

    async fn seed_user(pool: &sqlx::SqlitePool, name: &str) -> String {
        let id = hermes_router_account::store::new_user_id();
        hermes_router_account::store::register(pool, &id, name, None, "x")
            .await
            .unwrap();
        id
    }

    async fn ledger_balance(pool: &sqlx::SqlitePool, code: &str) -> i64 {
        let id: Option<i64> = sqlx::query_scalar("SELECT id FROM ledger_accounts WHERE code = ?")
            .bind(code)
            .fetch_optional(pool)
            .await
            .unwrap();
        match id {
            Some(id) => hermes_router_ledger::account::balance(pool, id)
                .await
                .unwrap()
                .map(|b| b.balance_micros)
                .unwrap_or(0),
            None => 0,
        }
    }

    /// 钱包 + 账本双侧同额入金(生产路径由 topup 组合根完成;测试同构)。
    async fn fund(pool: &sqlx::SqlitePool, user: &str, amount: i64) {
        ledger_account::ensure_user_accounts(pool, user)
            .await
            .unwrap();
        let mut tx = pool.begin().await.unwrap();
        let wallet = ledger_account::account_by_code_tx(
            &mut tx,
            "USER_WALLET",
            ledger_types::OwnerKind::User,
            Some(user),
            "usd",
        )
        .await
        .unwrap()
        .unwrap();
        let equity = ledger_account::account_by_code_tx(
            &mut tx,
            "PLATFORM_EQUITY",
            ledger_types::OwnerKind::Platform,
            None,
            "usd",
        )
        .await
        .unwrap()
        .unwrap();
        let txn = ledger_types::NewTransaction::two_legs(
            format!("test-fund:{user}:{amount}"),
            ledger_types::TxnType::Topup,
            "test",
            user,
            equity.id,
            wallet.id,
            amount,
            None,
        );
        ledger_post::post_transaction_tx(&mut tx, txn)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        adjust(pool, user, amount, "topup", "seed", ts(1))
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn settlement_shares_the_callers_commit_and_rollback() {
        let (pool, _dir) = test_pool().await;
        let consumer = seed_user(&pool, "ub-atomic-consumer").await;
        let producer = seed_user(&pool, "ub-atomic-producer").await;
        fund(&pool, &consumer, 1_000).await;
        let req = SettlementRequest {
            user_id: &consumer,
            request_id: "ub-atomic-1",
            chargeable_micros: 400,
            payer: Payer::User,
            payee: Payee::Producer,
            producer_user_id: Some(&producer),
            producer_receivable_micros: 200,
            platform_covered_micros: 0,
            now: ts(2),
        };
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
        let outcome = settle_usage_tx(&mut tx, req).await.unwrap();
        assert_eq!(outcome.charged_micros, 400);
        assert_eq!(balance_tx(&mut tx, &consumer).await.unwrap(), 600);
        assert_eq!(balance_tx(&mut tx, &producer).await.unwrap(), 200);
        tx.rollback().await.unwrap();
        assert_eq!(balance(&pool, &consumer).await.unwrap(), 1_000);
        assert_eq!(balance(&pool, &producer).await.unwrap(), 0);
        let rows: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM wallet_transactions WHERE ref_id = 'ub-atomic-1'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(rows, 0);
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
        settle_usage_tx(&mut tx, req).await.unwrap();
        tx.commit().await.unwrap();
        let replay = settle_usage(&pool, req).await.unwrap();
        assert!(!replay.ledger_written);
        assert_eq!(balance(&pool, &consumer).await.unwrap(), 600);
        assert_eq!(balance(&pool, &producer).await.unwrap(), 200);
    }

    #[tokio::test]
    async fn platform_payer_subsidizes_producer_and_leaves_user_untouched() {
        let (pool, _dir) = test_pool().await;
        let consumer = seed_user(&pool, "lc-consumer").await;
        let producer = seed_user(&pool, "lc-producer").await;
        fund(&pool, &consumer, 1_000).await;

        let out = settle_usage(
            &pool,
            SettlementRequest {
                user_id: &consumer,
                request_id: "lc-free-1",
                chargeable_micros: 1_000,
                payer: Payer::Platform,
                payee: Payee::Producer,
                producer_user_id: Some(&producer),
                producer_receivable_micros: 500,
                platform_covered_micros: 0,
                now: ts(2),
            },
        )
        .await
        .unwrap();
        assert_eq!(out.charged_micros, 0, "free/test 用户实付 0");
        assert_eq!(out.unbilled_micros, 0);
        assert_eq!(out.subsidy_micros, 500, "平台代付 = 生产者应收");
        assert_eq!(out.producer_received_micros, 500);
        assert_eq!(balance(&pool, &consumer).await.unwrap(), 1_000);
        assert_eq!(balance(&pool, &producer).await.unwrap(), 500);
        assert_eq!(ledger_balance(&pool, "PLATFORM_SUBSIDY").await, 500);
        assert_eq!(ledger_balance(&pool, "PLATFORM_REVENUE").await, 0);
    }

    #[tokio::test]
    async fn reward_covered_splits_user_and_platform_and_replays() {
        let (pool, _dir) = test_pool().await;
        let consumer = seed_user(&pool, "rw-consumer").await;
        let producer = seed_user(&pool, "rw-producer").await;
        fund(&pool, &consumer, 1_000).await;

        let req = SettlementRequest {
            user_id: &consumer,
            request_id: "rw-1",
            chargeable_micros: 1_000,
            payer: Payer::User,
            payee: Payee::Producer,
            producer_user_id: Some(&producer),
            producer_receivable_micros: 400,
            platform_covered_micros: 600,
            now: ts(2),
        };
        let out = settle_usage(&pool, req).await.unwrap();
        assert_eq!(out.charged_micros, 400, "用户只付超出卡额度的部分");
        assert_eq!(out.covered_micros, 600);
        assert_eq!(out.unbilled_micros, 0);
        assert_eq!(balance(&pool, &consumer).await.unwrap(), 600);
        assert_eq!(balance(&pool, &producer).await.unwrap(), 400);
        assert_eq!(ledger_balance(&pool, "PLATFORM_SUBSIDY").await, 600);
        assert_eq!(ledger_balance(&pool, "PLATFORM_REVENUE").await, 1_000);
        assert_eq!(ledger_balance(&pool, "PLATFORM_COST").await, 400);

        // 同请求号重放:金额与承担额同源,不再扣款
        let replay = settle_usage(&pool, req).await.unwrap();
        assert!(!replay.ledger_written);
        assert_eq!(replay.charged_micros, 400);
        assert_eq!(replay.covered_micros, 600);
        assert_eq!(balance(&pool, &consumer).await.unwrap(), 600);

        // 全额覆盖 = 用户实扣 0(平台承担应付全额;生产者仍按应收入账)
        let out2 = settle_usage(
            &pool,
            SettlementRequest {
                user_id: &consumer,
                request_id: "rw-2",
                chargeable_micros: 500,
                payer: Payer::User,
                payee: Payee::Producer,
                producer_user_id: Some(&producer),
                producer_receivable_micros: 200,
                platform_covered_micros: 500,
                now: ts(3),
            },
        )
        .await
        .unwrap();
        assert_eq!(out2.charged_micros, 0);
        assert_eq!(out2.covered_micros, 500);
        assert_eq!(balance(&pool, &consumer).await.unwrap(), 600);
        assert_eq!(balance(&pool, &producer).await.unwrap(), 600);
    }

    #[tokio::test]
    async fn user_shortfall_is_booked_to_platform_receivable() {
        let (pool, _dir) = test_pool().await;
        let consumer = seed_user(&pool, "lc-short").await;
        let producer = seed_user(&pool, "lc-short-p").await;
        fund(&pool, &consumer, 100).await;

        let out = settle_usage(
            &pool,
            SettlementRequest {
                user_id: &consumer,
                request_id: "lc-short-1",
                chargeable_micros: 1_000,
                payer: Payer::User,
                payee: Payee::Producer,
                producer_user_id: Some(&producer),
                producer_receivable_micros: 500,
                platform_covered_micros: 0,
                now: ts(2),
            },
        )
        .await
        .unwrap();
        assert_eq!(out.charged_micros, 100);
        assert_eq!(out.unbilled_micros, 900, "欠额 = 应付 - 实付");
        assert_eq!(out.producer_received_micros, 500, "生产者按应收全额入账");
        assert_eq!(balance(&pool, &consumer).await.unwrap(), 0);
        assert_eq!(balance(&pool, &producer).await.unwrap(), 500);
        assert_eq!(ledger_balance(&pool, "PLATFORM_RECEIVABLE").await, 900);
        assert_eq!(ledger_balance(&pool, "PLATFORM_REVENUE").await, 1_000);
        assert_eq!(ledger_balance(&pool, "PLATFORM_COST").await, 500);
    }

    #[tokio::test]
    async fn platform_supply_does_not_credit_user_wallets() {
        let (pool, _dir) = test_pool().await;
        let consumer = seed_user(&pool, "lc-own").await;
        fund(&pool, &consumer, 1_000).await;

        let out = settle_usage(
            &pool,
            SettlementRequest {
                user_id: &consumer,
                request_id: "lc-own-1",
                chargeable_micros: 1_000,
                payer: Payer::User,
                payee: Payee::Platform,
                producer_user_id: None,
                producer_receivable_micros: 500,
                platform_covered_micros: 0,
                now: ts(2),
            },
        )
        .await
        .unwrap();
        assert_eq!(out.charged_micros, 1_000);
        assert_eq!(out.producer_received_micros, 0, "平台自营不产生用户收入");
        assert_eq!(balance(&pool, &consumer).await.unwrap(), 0);
        assert_eq!(ledger_balance(&pool, "PLATFORM_OWNED_SUPPLY").await, 500);
        assert_eq!(ledger_balance(&pool, "PLATFORM_COST").await, 500);
    }
}
