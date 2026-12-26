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
use serde::Serialize;
use sqlx::{FromRow, SqliteConnection, SqlitePool};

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
    hermes_router_db::changes::wallet(pool, user_id);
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

/// 历史调账调用点的类型标记；钱包层不再维护复式科目，仅保留签名兼容。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LedgerTxnType {
    Topup,
    Adjustment,
    Withdraw,
}

/// 礼品余额入账:平台发放(`kind='redeem'`),与礼品发放单同事务。
pub async fn grant_gift_tx(
    conn: &mut SqliteConnection,
    user_id: &str,
    amount_micros: i64,
    _contra_code: &str,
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
    if adjust_tx(
        conn,
        user_id,
        amount_micros,
        "redeem",
        memo,
        Some(&ref_id),
        now,
    )
    .await?
    .is_none()
    {
        return Ok(None);
    }
    Ok(Some(ref_id))
}

/// 兼容历史调用点的钱包调整：只做条件余额更新 + 一条流水。
#[allow(clippy::too_many_arguments)]
pub async fn adjust_with_ledger_tx(
    conn: &mut SqliteConnection,
    user_id: &str,
    delta_micros: i64,
    kind: &str,
    memo: &str,
    wallet_ref_id: Option<&str>,
    _txn_type: LedgerTxnType,
    _ledger_ref_type: &str,
    _contra_code: &str,
    now: TimeStamp,
) -> Result<Option<TransactionRow>, sqlx::Error> {
    adjust_tx(conn, user_id, delta_micros, kind, memo, wallet_ref_id, now).await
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
    let page = hermes_router_db::run_paged(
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
    let page = hermes_router_db::run_paged(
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BalanceGate {
    pub balance_micros: i64,
    pub sufficient: bool,
}

/// 请求前**只读**余额检查:零写库、零落行(用户无钱包行按 0 余额处理)。
/// `required_micros <= 0`(零价档)⇒ 恒 `sufficient = true`。
pub async fn check_balance(
    pool: &SqlitePool,
    user_id: &str,
    required_micros: i64,
) -> Result<BalanceGate, sqlx::Error> {
    let balance_micros = balance(pool, user_id).await?;
    Ok(BalanceGate {
        balance_micros,
        sufficient: required_micros <= 0 || balance_micros >= required_micros,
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
    if outcome.ledger_written {
        hermes_router_db::changes::wallet(pool, req.user_id);
        if let (Payee::Producer, Some(producer)) = (req.payee, req.producer_user_id) {
            hermes_router_db::changes::wallet(pool, producer);
        }
    }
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
    let covered = if req.payer == Payer::User {
        req.platform_covered_micros.clamp(0, payable)
    } else {
        0
    };
    let subsidy = if req.payer == Payer::Platform {
        producer_cost
    } else {
        0
    };
    let existing: Option<i64> = sqlx::query_scalar(
        "SELECT amount_micros FROM wallet_transactions \
         WHERE kind = 'usage' AND ref_id = ? AND user_id = ? ORDER BY id DESC LIMIT 1",
    )
    .bind(req.request_id)
    .bind(req.user_id)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(amount_micros) = existing {
        let (unbilled_micros, producer_received_micros): (i64, i64) = sqlx::query_as(
            "SELECT \
                 COALESCE((SELECT SUM(amount_micros) FROM platform_receivables \
                           WHERE ref_kind = 'call' AND ref_id = ?1 AND user_id = ?2), 0), \
                 COALESCE((SELECT SUM(amount_micros) FROM wallet_transactions \
                           WHERE kind = 'producer_income' AND ref_id = ?1), 0)",
        )
        .bind(req.request_id)
        .bind(req.user_id)
        .fetch_one(&mut *tx)
        .await?;
        return Ok(ChargeOutcome {
            charged_micros: -amount_micros,
            unbilled_micros,
            subsidy_micros: subsidy,
            covered_micros: covered,
            producer_received_micros,
            ledger_written: false,
        });
    }
    let available = balance_tx(tx, req.user_id).await?;
    let user_payable = payable - covered;
    let (charged, unbilled) = match req.payer {
        Payer::User => {
            let charged = user_payable.min(available.max(0));
            (charged, user_payable - charged)
        }
        Payer::Platform => (0, 0),
    };
    if unbilled > 0 {
        crate::receivable::record_tx(tx, req.user_id, unbilled, req.request_id, req.now).await?;
    }
    if charged > 0 && !apply_delta_tx(tx, req.user_id, -charged, req.now).await? {
        return Err(sqlx::Error::Protocol(
            "wallet charge would overdraw balance (settled > available)".into(),
        ));
    }
    let balance_after = balance_tx(tx, req.user_id).await?;
    record_tx(
        tx,
        LedgerInsert {
            user_id: req.user_id,
            kind: "usage",
            amount_micros: -charged,
            balance_after,
            ref_id: Some(req.request_id),
            memo: "model call",
            now: req.now,
        },
    )
    .await?;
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
        ledger_written: true,
    })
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
mod tests {
    use super::*;
    use crate::tests_support::test_pool;

    async fn seed_user(pool: &SqlitePool, name: &str) -> String {
        let id = hermes_router_account::store::new_user_id();
        hermes_router_account::store::register(pool, &id, name, None, "x")
            .await
            .unwrap();
        id
    }

    #[tokio::test]
    async fn adjust_and_overdraft_are_atomic() {
        let (pool, _dir) = test_pool().await;
        let u = seed_user(&pool, "wallet-basic").await;
        adjust(&pool, &u, 100, "topup", "seed", TimeStamp(10))
            .await
            .unwrap()
            .unwrap();
        assert!(adjust(&pool, &u, -101, "adjust", "too much", TimeStamp(11))
            .await
            .unwrap()
            .is_none());
        assert_eq!(balance(&pool, &u).await.unwrap(), 100);
    }

    #[tokio::test]
    async fn settle_usage_charges_once_and_records_unbilled() {
        let (pool, _dir) = test_pool().await;
        let u = seed_user(&pool, "wallet-settle").await;
        adjust(&pool, &u, 80, "topup", "seed", TimeStamp(10))
            .await
            .unwrap()
            .unwrap();
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
        let out = settle_usage_tx(
            &mut tx,
            SettlementRequest {
                user_id: &u,
                request_id: "req-1",
                chargeable_micros: 100,
                payer: Payer::User,
                payee: Payee::Platform,
                producer_user_id: None,
                producer_receivable_micros: 0,
                platform_covered_micros: 0,
                now: TimeStamp(11),
            },
        )
        .await
        .unwrap();
        assert_eq!(
            (out.charged_micros, out.unbilled_micros, out.ledger_written),
            (80, 20, true)
        );
        tx.commit().await.unwrap();
        assert_eq!(balance(&pool, &u).await.unwrap(), 0);
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
        let replay = settle_usage_tx(
            &mut tx,
            SettlementRequest {
                user_id: &u,
                request_id: "req-1",
                chargeable_micros: 100,
                payer: Payer::User,
                payee: Payee::Platform,
                producer_user_id: None,
                producer_receivable_micros: 0,
                platform_covered_micros: 0,
                now: TimeStamp(12),
            },
        )
        .await
        .unwrap();
        assert!(!replay.ledger_written);
        tx.commit().await.unwrap();
        let n: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM wallet_transactions WHERE kind='usage' AND ref_id='req-1'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(n, 1);
    }

    #[tokio::test]
    async fn consistency_tables_are_absent() {
        let (pool, _dir) = test_pool().await;
        let n: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name IN ('wallet_holds','settlement_outbox','ledger_accounts','ledger_balances','ledger_entries','ledger_transactions')",
        ).fetch_one(&pool).await.unwrap();
        assert_eq!(n, 0);
    }
}
