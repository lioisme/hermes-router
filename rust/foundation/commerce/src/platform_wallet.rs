//! 平台对公钱包账户(RUTHERFORDIUM_V1 D4 / RT-C10,Q-1/A;业主令④;
//! UNTRITRIUM_V1 D1 改守恒语义)。
//!
//! 语义:平台 = **对公账户** —— 标准余额、标准收支名字(kind 闭集)、
//! 支持负余额(透支),下限 `negative_limit_micros` 由**条件 UPDATE** 结构性把守
//! (与用户钱包同范式:影响行数 0 = 越限拒绝);流水 append-only(迁移触发器)。
//! 与用户 `wallets`(个人账户,`CHECK(balance >= 0)` 四代不动)严格分表;
//! 与复式账本科目互为镜像(本表 = 平台净头寸,科目 = 经济事实)。
//!
//! **守恒律(UNTRITRIUM_V1 D1,I-CONS)**:每一笔用户钱包变动必须与本表
//! 等额反向变动**同事务**配对(`Transfer`);兑换码走 `Escrow` 备付
//! (铸造冻结 / 核销释放 / 停用·删除回笼);唯一例外 = `Inject`(外部注资)。
//! 备付腿与平台配对住 `redeem_escrow` 模块。
//!
//! 镜像腿(`mirror_tx` / `mirror_unconditional_tx`,同事务调用):
//! * 结算实收:`+charged`;生产者分成:`−producer_cost`(刚性,无条件);
//! * 充值出账:`−wallet_credit`(用户已付真金白银,刚性,无条件);
//! * 提现申请回笼:`+amount`(打款为对外结算,不再动本表);
//! * 管理调账 / 铸币批准:`∓delta`(自主发放,受下限把守);
//! * 兑换码铸造备付:`−value×max_uses`(Escrow;受下限把守 = 无备付禁铸造);
//! * 注资(`inject`):管理端显式动作(外部 → 平台)。

use hermes_core_data::TimeStamp;
use sqlx::SqliteConnection;

/// 收支名字闭集(与迁移 CHECK 同集;五语词表住 webui locales platformWallet 块)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatformEntryKind {
    /// 平台注资(外部资金注入;管理端显式动作)
    Inject,
    /// 结算净收入(历史档;UNTRITRIUM 起结算改走 Transfer 全额配对,本档停写)
    Revenue,
    /// 提支(历史档:提现打款对外;UNTRITRIUM 起打款为对外结算不动本表,本档停写)
    Withdraw,
    /// 人工调整(历史档;UNTRITRIUM 起调账走 Transfer 配对,本档停写)
    Adjust,
    /// 费用(预留,RT-C7;启用前零写者)
    Fee,
    /// 兑换码备付(UNTRITRIUM D1:铸造冻结为负 / 释放·回笼为正)
    Escrow,
    /// 与用户钱包的等额反向配对转移(UNTRITRIUM D1:充值/调账/铸币/结算/分成/提现回笼)
    Transfer,
}

impl PlatformEntryKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Inject => "inject",
            Self::Revenue => "revenue",
            Self::Withdraw => "withdraw",
            Self::Adjust => "adjust",
            Self::Fee => "fee",
            Self::Escrow => "escrow",
            Self::Transfer => "transfer",
        }
    }
}

/// 对公账户余额(单行;缺行 = 0 —— 迁移已种行,防御性读取)。
pub async fn balance(pool: &sqlx::SqlitePool) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COALESCE((SELECT balance_micros FROM platform_wallet WHERE id = 1), 0)",
    )
    .fetch_one(pool)
    .await
}

/// 透支下限(≤0 即不可透支;业主政策位)。
pub async fn negative_limit(pool: &sqlx::SqlitePool) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COALESCE((SELECT negative_limit_micros FROM platform_wallet WHERE id = 1), 0)",
    )
    .fetch_one(pool)
    .await
}

/// 镜像腿:同事务推进对公余额并落一条 append-only 流水。
///
/// `delta_micros` 带符号(正 = 平台净入,负 = 平台净出);越下限 = 条件 UPDATE
/// 影响行数 0 ⇒ 显式错误(调用方回滚整个结算事务 = 拒绝该笔动账)。
#[allow(clippy::too_many_arguments)]
pub async fn mirror_tx(
    conn: &mut SqliteConnection,
    kind: PlatformEntryKind,
    delta_micros: i64,
    counterparty_kind: &str,
    counterparty_id: Option<&str>,
    ref_kind: &str,
    ref_id: Option<&str>,
    memo: &str,
    now: TimeStamp,
) -> Result<(), sqlx::Error> {
    if delta_micros == 0 {
        return Ok(());
    }
    let updated = sqlx::query(
        "UPDATE platform_wallet \
         SET balance_micros = balance_micros + ?1, updated_at = ?2 \
         WHERE id = 1 AND balance_micros + ?1 >= -negative_limit_micros",
    )
    .bind(delta_micros)
    .bind(now)
    .execute(&mut *conn)
    .await?
    .rows_affected();
    if updated == 0 {
        return Err(sqlx::Error::Protocol(
            "platform wallet would breach negative limit (corporate overdraft cap)".into(),
        ));
    }
    insert_flow_row(
        conn,
        kind,
        delta_micros,
        counterparty_kind,
        counterparty_id,
        ref_kind,
        ref_id,
        memo,
        now,
    )
    .await
}

/// 无条件镜像腿(UNTRITRIUM D1):**刚性义务**专用 —— 用户已付款的充值入账、
/// 生产者已提供服务的分成、驳回退回等,不得因平台头寸触及透支下限而失败。
/// 与 [`mirror_tx`] 唯一差异 = 余额 UPDATE 不带下限守卫(可突破
/// `negative_limit_micros`;政策位只约束**自主发放**,不约束刚性负债)。
#[allow(clippy::too_many_arguments)]
pub async fn mirror_unconditional_tx(
    conn: &mut SqliteConnection,
    kind: PlatformEntryKind,
    delta_micros: i64,
    counterparty_kind: &str,
    counterparty_id: Option<&str>,
    ref_kind: &str,
    ref_id: Option<&str>,
    memo: &str,
    now: TimeStamp,
) -> Result<(), sqlx::Error> {
    if delta_micros == 0 {
        return Ok(());
    }
    sqlx::query(
        "UPDATE platform_wallet \
         SET balance_micros = balance_micros + ?1, updated_at = ?2 WHERE id = 1",
    )
    .bind(delta_micros)
    .bind(now)
    .execute(&mut *conn)
    .await?;
    insert_flow_row(
        conn,
        kind,
        delta_micros,
        counterparty_kind,
        counterparty_id,
        ref_kind,
        ref_id,
        memo,
        now,
    )
    .await
}

/// append-only 流水行单点(两种镜像共用的落账尾段)。
#[allow(clippy::too_many_arguments)]
async fn insert_flow_row(
    conn: &mut SqliteConnection,
    kind: PlatformEntryKind,
    delta_micros: i64,
    counterparty_kind: &str,
    counterparty_id: Option<&str>,
    ref_kind: &str,
    ref_id: Option<&str>,
    memo: &str,
    now: TimeStamp,
) -> Result<(), sqlx::Error> {
    let balance_after: i64 =
        sqlx::query_scalar("SELECT balance_micros FROM platform_wallet WHERE id = 1")
            .fetch_one(&mut *conn)
            .await?;
    sqlx::query(
        "INSERT INTO platform_wallet_transactions \
         (kind, amount_micros, balance_after, counterparty_kind, counterparty_id, \
          ref_kind, ref_id, memo, created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
    )
    .bind(kind.as_str())
    .bind(delta_micros)
    .bind(balance_after)
    .bind(counterparty_kind)
    .bind(counterparty_id)
    .bind(ref_kind)
    .bind(ref_id)
    .bind(memo)
    .bind(now)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// 透支下限设定(管理端政策位;≥0 由调用方校验)。
pub async fn set_negative_limit(
    pool: &sqlx::SqlitePool,
    negative_limit_micros: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE platform_wallet SET negative_limit_micros = ?1, updated_at = ?2 WHERE id = 1",
    )
    .bind(negative_limit_micros)
    .bind(TimeStamp::now())
    .execute(pool)
    .await?;
    Ok(())
}

/// 管理端读数:余额 + 透支下限 + 最近流水(对公账户卡)。
#[derive(Debug, serde::Serialize)]
pub struct PlatformWalletView {
    pub balance_micros: i64,
    pub negative_limit_micros: i64,
    pub transactions: Vec<PlatformWalletTxRow>,
}

#[derive(Debug, sqlx::FromRow, serde::Serialize)]
pub struct PlatformWalletTxRow {
    pub id: i64,
    pub kind: String,
    pub amount_micros: i64,
    pub balance_after: i64,
    pub counterparty_kind: String,
    pub counterparty_id: Option<String>,
    pub ref_kind: String,
    pub ref_id: Option<String>,
    pub memo: String,
    pub created_at: TimeStamp,
}

pub async fn view(pool: &sqlx::SqlitePool, limit: i64) -> Result<PlatformWalletView, sqlx::Error> {
    let balance_micros = balance(pool).await?;
    let negative_limit_micros = negative_limit(pool).await?;
    let transactions: Vec<PlatformWalletTxRow> = sqlx::query_as(
        "SELECT id, kind, amount_micros, balance_after, counterparty_kind, counterparty_id, \
         ref_kind, ref_id, memo, created_at FROM platform_wallet_transactions \
         ORDER BY id DESC LIMIT ?",
    )
    .bind(limit.clamp(1, 200))
    .fetch_all(pool)
    .await?;
    Ok(PlatformWalletView {
        balance_micros,
        negative_limit_micros,
        transactions,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests_support::test_pool;

    /// RT-C10:透支语义 —— 负余额可表达(≤ 下限),超限拒绝且不落流水。
    #[tokio::test]
    async fn negative_balance_within_limit() {
        let (pool, _dir) = test_pool().await;
        let mut conn = pool.acquire().await.unwrap();
        let now = TimeStamp::now();
        sqlx::query("UPDATE platform_wallet SET negative_limit_micros = 1_000_000 WHERE id = 1")
            .execute(&mut *conn)
            .await
            .unwrap();
        mirror_tx(
            &mut conn,
            PlatformEntryKind::Revenue,
            -600_000,
            "user",
            Some("u1"),
            "settle",
            Some("r1"),
            "",
            now,
        )
        .await
        .unwrap();
        // 越限:再透支 500_000 会击穿 -1M 下限 ⇒ 拒绝
        assert!(mirror_tx(
            &mut conn,
            PlatformEntryKind::Withdraw,
            -500_000,
            "external",
            None,
            "",
            None,
            "",
            now,
        )
        .await
        .is_err());
        drop(conn);
        assert_eq!(balance(&pool).await.unwrap(), -600_000);
        let view = view(&pool, 10).await.unwrap();
        assert_eq!(view.transactions.len(), 1);
        assert_eq!(view.transactions[0].balance_after, -600_000);
    }

    /// RT-C10:对公流水 append-only(触发器负控,同 4003 形)。
    #[tokio::test]
    async fn transactions_are_append_only() {
        let (pool, _dir) = test_pool().await;
        let mut conn = pool.acquire().await.unwrap();
        let now = TimeStamp::now();
        mirror_tx(
            &mut conn,
            PlatformEntryKind::Inject,
            100_000,
            "external",
            None,
            "",
            None,
            "",
            now,
        )
        .await
        .unwrap();
        assert!(
            sqlx::query("UPDATE platform_wallet_transactions SET amount_micros = 1")
                .execute(&mut *conn)
                .await
                .is_err()
        );
        assert!(sqlx::query("DELETE FROM platform_wallet_transactions")
            .execute(&mut *conn)
            .await
            .is_err());
    }
}
