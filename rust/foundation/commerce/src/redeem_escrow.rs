//! 兑换码备付与平台配对(UNTRITRIUM_V1 D1 起;对账巡检已退役)。
//!
//! `escrow_outstanding` = Σ 有效码 `value_micros × max(max_uses − 已核销数, 0)`。
//!
//! 配对纪律:每一笔用户钱包变动必须与 `platform_wallet` 等额反向变动**同事务**
//! 配对(kind=`transfer`);兑换码走 `escrow` 备付(铸造冻结/核销释放/停用·删除回笼)。
//! 所有腿与业务写同事务提交,不存在事后对账/补账路径。

use hermes_core_data::TimeStamp;
use sqlx::SqliteConnection;

/// 单码未核销备付(启停/删除时的冻结↔回笼口径;`active_only` = 仅计活跃码。
/// 码不存在 = 0。调用方须按**计量时点的目标态**传参:停用前按活跃计量、
/// 重启后按活跃计量)。
pub(crate) async fn code_outstanding_tx(
    conn: &mut SqliteConnection,
    code_id: i64,
    active_only: bool,
) -> Result<i64, sqlx::Error> {
    let active_cond = if active_only {
        " AND rc.is_active = 1"
    } else {
        ""
    };
    sqlx::query_scalar(&format!(
        "SELECT COALESCE(SUM(value_micros * MAX(max_uses - COALESCE(\
             (SELECT COUNT(*) FROM wallet_redeem_code_claims WHERE code_id = rc.id), 0), 0)), 0) \
         FROM wallet_redeem_codes rc WHERE rc.id = ?1{active_cond}"
    ))
    .bind(code_id)
    .fetch_one(&mut *conn)
    .await
}

/// 平台科目间两腿过账(借 `debit_code` / 贷 `credit_code`;备付腿单源)。
async fn post_platform_two_legs(
    conn: &mut SqliteConnection,
    debit_code: &str,
    credit_code: &str,
    amount_micros: i64,
    ref_kind: &str,
    ref_id: &str,
) -> Result<(), sqlx::Error> {
    use hermes_router_ledger::{
        account as ledger_account, post as ledger_post, types as ledger_types,
    };
    let missing =
        |c: &str| sqlx::Error::Protocol(format!("platform account {c} missing (escrow legs)"));
    let debit = ledger_account::account_by_code_tx(
        conn,
        debit_code,
        ledger_types::OwnerKind::Platform,
        None,
        "usd",
    )
    .await
    .map_err(crate::wallet::ledger_sqlx)?
    .ok_or_else(|| missing(debit_code))?;
    let credit = ledger_account::account_by_code_tx(
        conn,
        credit_code,
        ledger_types::OwnerKind::Platform,
        None,
        "usd",
    )
    .await
    .map_err(crate::wallet::ledger_sqlx)?
    .ok_or_else(|| missing(credit_code))?;
    let txn = ledger_types::NewTransaction::two_legs(
        format!(
            "escrow:{ref_kind}:{ref_id}:{}",
            uuid::Uuid::now_v7().simple()
        ),
        ledger_types::TxnType::Adjustment,
        ref_kind,
        ref_id,
        debit.id,
        credit.id,
        amount_micros,
        None,
    );
    ledger_post::post_transaction_tx(conn, txn)
        .await
        .map(|_| ())
        .map_err(crate::wallet::ledger_sqlx)
}

/// 铸造备付冻结(批量;守恒律要求平台账户出账,无备付即拒绝铸造)。
/// 双层同事务:对公净头寸镜像(escrow 负流水)+ 复式腿(借 PLATFORM_EQUITY /
/// 贷 PLATFORM_REDEEM_ESCROW)。越透支下限 = Err(调用方整体回滚,端点层映射 422)。
pub(crate) async fn freeze_escrow_tx(
    conn: &mut SqliteConnection,
    total_micros: i64,
    now: TimeStamp,
) -> Result<(), sqlx::Error> {
    crate::platform_wallet::mirror_tx(
        conn,
        crate::platform_wallet::PlatformEntryKind::Escrow,
        -total_micros,
        "platform",
        None,
        "redeem_batch",
        None,
        "兑换码铸造备付冻结",
        now,
    )
    .await?;
    let ref_id = uuid::Uuid::now_v7().simple().to_string();
    post_platform_two_legs(
        conn,
        "PLATFORM_EQUITY",
        "PLATFORM_REDEEM_ESCROW",
        total_micros,
        "redeem_batch",
        &ref_id,
    )
    .await
}

/// 单码备付重新冻结(停用码重新启用时;越下限 = 整体回滚拒绝启用)。
pub(crate) async fn freeze_code_escrow_tx(
    conn: &mut SqliteConnection,
    code_id: i64,
    amount_micros: i64,
    now: TimeStamp,
) -> Result<(), sqlx::Error> {
    crate::platform_wallet::mirror_tx(
        conn,
        crate::platform_wallet::PlatformEntryKind::Escrow,
        -amount_micros,
        "platform",
        None,
        "redeem_code",
        Some(&code_id.to_string()),
        "兑换码启用备付冻结",
        now,
    )
    .await?;
    post_platform_two_legs(
        conn,
        "PLATFORM_EQUITY",
        "PLATFORM_REDEEM_ESCROW",
        amount_micros,
        "redeem_code",
        &code_id.to_string(),
    )
    .await
}

/// 备付回笼(停用/删除有效码时,未核销余量退回平台账户;正向,守卫恒过)。
/// 复式腿与冻结反向(借 PLATFORM_REDEEM_ESCROW / 贷 PLATFORM_EQUITY)。
pub(crate) async fn release_escrow_tx(
    conn: &mut SqliteConnection,
    code_id: i64,
    amount_micros: i64,
    now: TimeStamp,
) -> Result<(), sqlx::Error> {
    crate::platform_wallet::mirror_tx(
        conn,
        crate::platform_wallet::PlatformEntryKind::Escrow,
        amount_micros,
        "platform",
        None,
        "redeem_code",
        Some(&code_id.to_string()),
        "兑换码备付回笼",
        now,
    )
    .await?;
    post_platform_two_legs(
        conn,
        "PLATFORM_REDEEM_ESCROW",
        "PLATFORM_EQUITY",
        amount_micros,
        "redeem_code",
        &code_id.to_string(),
    )
    .await
}

#[cfg(test)]
mod tests {
    //! 备付域内锁定:铸造/核销/停用/删除/结算/提现后,平台余额与未核销备付
    //! 逐项对得上(不再依赖全站守恒基线)。
    use crate::tests_support::test_pool;
    use crate::wallet::{self, SealedRedeemCode};
    use hermes_core_data::TimeStamp;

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

    async fn escrow_outstanding(pool: &sqlx::SqlitePool) -> i64 {
        sqlx::query_scalar(
            "SELECT COALESCE(SUM(rc.value_micros * MAX(rc.max_uses - COALESCE(c.n, 0), 0)), 0) \
               FROM wallet_redeem_codes rc \
               LEFT JOIN (SELECT code_id, COUNT(*) AS n FROM wallet_redeem_code_claims \
                          GROUP BY code_id) c ON c.code_id = rc.id \
              WHERE rc.is_active = 1",
        )
        .fetch_one(pool)
        .await
        .unwrap()
    }

    async fn platform_balance(pool: &sqlx::SqlitePool) -> i64 {
        crate::platform_wallet::balance(pool).await.unwrap()
    }

    /// 注资(外部 → 平台;唯一不配对用户侧的合法动账)。
    async fn inject(pool: &sqlx::SqlitePool, amount: i64) {
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
        crate::platform_wallet::mirror_tx(
            &mut tx,
            crate::platform_wallet::PlatformEntryKind::Inject,
            amount,
            "external",
            None,
            "inject",
            None,
            "test inject",
            ts(1),
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    /// 配对式入账(等价管理调账:用户 +X ⇄ 平台 −X,含账本 USER_WALLET 腿;
    /// 测试夹具不得凭空铸币)。
    async fn fund_paired(pool: &sqlx::SqlitePool, user: &str, amount: i64, now: TimeStamp) {
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
        let row = wallet::adjust_with_ledger_tx(
            &mut tx,
            user,
            amount,
            "topup",
            "seed",
            None,
            wallet::LedgerTxnType::Adjustment,
            "wallet_adjust",
            "PLATFORM_EQUITY",
            now,
        )
        .await
        .unwrap()
        .unwrap();
        crate::platform_wallet::mirror_tx(
            &mut tx,
            crate::platform_wallet::PlatformEntryKind::Transfer,
            -amount,
            "user",
            Some(user),
            "wallet_adjust",
            Some(&row.id.to_string()),
            "test funding",
            now,
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    fn sealed(code: &str) -> SealedRedeemCode {
        SealedRedeemCode {
            code_hash: hermes_core_primitives::crypto::sha256_hex(code.as_bytes()),
            code_cipher: vec![0, 1, 2],
            code_hint: "hint".into(),
        }
    }

    fn req<'a>(
        consumer: &'a str,
        producer: &'a str,
        rid: &'a str,
        chargeable: i64,
        producer_receivable: i64,
        payer: wallet::Payer,
    ) -> wallet::SettlementRequest<'a> {
        wallet::SettlementRequest {
            user_id: consumer,
            request_id: rid,
            chargeable_micros: chargeable,
            payer,
            payee: wallet::Payee::Producer,
            producer_user_id: Some(producer),
            producer_receivable_micros: producer_receivable,
            platform_covered_micros: 0,
            now: ts(30),
        }
    }

    #[tokio::test]
    async fn mint_redeem_toggle_delete_conserve() {
        let (pool, _dir) = test_pool().await;
        inject(&pool, 10_000_000).await;

        let u = seed_user(&pool, "cons-u1").await;
        let codes: Vec<SealedRedeemCode> = (0..2)
            .map(|i| sealed(&format!("code-{i}-abcdefgh")))
            .collect();
        let n = wallet::create_codes(&pool, &codes, 1_000, "t", None, ts(10), 3)
            .await
            .unwrap();
        assert_eq!(n, 2);
        assert_eq!(
            platform_balance(&pool).await,
            10_000_000 - 6_000,
            "铸造即备付:平台扣 2×1000×3"
        );
        assert_eq!(escrow_outstanding(&pool).await, 6_000);

        // 核销一枚:备付兑付给用户,平台净头寸不再动(业主令①:由平台账户给用户)
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
        let out = wallet::redeem_tx(&mut tx, &u, "code-0-abcdefgh", ts(20))
            .await
            .unwrap();
        tx.commit().await.unwrap();
        assert!(matches!(
            out,
            wallet::RedeemOutcome::Success {
                value_micros: 1_000,
                ..
            }
        ));
        assert_eq!(wallet::balance(&pool, &u).await.unwrap(), 1_000);
        // WO-153 令③:核销流水独立成 `redeem` 域(与在线充值的真金白银分账)
        let kind: String = sqlx::query_scalar(
            "SELECT kind FROM wallet_transactions WHERE user_id = ? ORDER BY id DESC LIMIT 1",
        )
        .bind(&u)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(kind, "redeem", "核销流水 kind 必须是 redeem 而非 topup");
        assert_eq!(platform_balance(&pool).await, 10_000_000 - 6_000);
        assert_eq!(escrow_outstanding(&pool).await, 5_000);

        // 停用另一枚:未核销备付回笼平台
        let id2: i64 = sqlx::query_scalar("SELECT id FROM wallet_redeem_codes WHERE code_hash = ?")
            .bind(&codes[1].code_hash)
            .fetch_one(&pool)
            .await
            .unwrap();
        wallet::set_code_active(&pool, id2, false).await.unwrap();
        assert_eq!(platform_balance(&pool).await, 10_000_000 - 3_000);
        assert_eq!(escrow_outstanding(&pool).await, 2_000);

        // 重新启用:重新冻结(平台有备付能力)
        wallet::set_code_active(&pool, id2, true).await.unwrap();
        assert_eq!(platform_balance(&pool).await, 10_000_000 - 6_000);

        // 删除:剩余备付回笼
        wallet::delete_code(&pool, id2).await.unwrap();
        assert_eq!(platform_balance(&pool).await, 10_000_000 - 3_000);
        assert_eq!(escrow_outstanding(&pool).await, 2_000);
    }

    #[tokio::test]
    async fn settlement_gross_pairing_conserves() {
        let (pool, _dir) = test_pool().await;
        inject(&pool, 10_000_000).await;
        let consumer = seed_user(&pool, "cons-c").await;
        let producer = seed_user(&pool, "cons-p").await;
        fund_paired(&pool, &consumer, 1_000, ts(5)).await;

        // 足额:实收 +700 与生产者分成 −300 两笔 gross 配对
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
        let out = wallet::settle_usage_tx(
            &mut tx,
            req(&consumer, &producer, "r1", 700, 300, wallet::Payer::User),
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(out.charged_micros, 700);
        assert_eq!(out.producer_received_micros, 300);

        // 欠额:余额只剩 300,应付 10_000 → 实收 300、欠额 9_700 不进平台净头寸
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
        let out = wallet::settle_usage_tx(
            &mut tx,
            req(&consumer, &producer, "r2", 10_000, 500, wallet::Payer::User),
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(out.charged_micros, 300);
        assert_eq!(out.unbilled_micros, 9_700);

        // 平台代付(free/test):生产者 +500 ⇄ 平台 −500(刚性,无条件)
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
        let out = wallet::settle_usage_tx(
            &mut tx,
            req(&consumer, &producer, "r3", 0, 500, wallet::Payer::Platform),
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(out.subsidy_micros, 500);
    }

    #[tokio::test]
    async fn reward_covered_settlement_conserves() {
        let (pool, _dir) = test_pool().await;
        inject(&pool, 10_000_000).await;
        let consumer = seed_user(&pool, "cons-rw-c").await;
        let producer = seed_user(&pool, "cons-rw-p").await;
        fund_paired(&pool, &consumer, 1_000, ts(5)).await;

        // 奖励额度卡部分覆盖:应付 700,平台承担 400,用户实扣 300
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
        let out = wallet::settle_usage_tx(
            &mut tx,
            wallet::SettlementRequest {
                user_id: &consumer,
                request_id: "rw-1",
                chargeable_micros: 700,
                payer: wallet::Payer::User,
                payee: wallet::Payee::Producer,
                producer_user_id: Some(&producer),
                producer_receivable_micros: 300,
                platform_covered_micros: 400,
                now: ts(30),
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(out.charged_micros, 300);
        assert_eq!(out.covered_micros, 400);
        assert_eq!(out.unbilled_micros, 0);
    }

    #[tokio::test]
    async fn withdrawal_lifecycle_conserves() {
        let (pool, _dir) = test_pool().await;
        inject(&pool, 10_000_000).await;
        let u = seed_user(&pool, "cons-w").await;
        // decided_by 有 FK ⇒ 打款人必须是真实用户行
        let admin = seed_user(&pool, "cons-admin").await;
        fund_paired(&pool, &u, 5_000, ts(5)).await;

        // 申请:用户 −2000 ⇄ 平台 +2000(回笼)
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
        let out = crate::withdrawal::request_tx(&mut tx, &u, 2_000, ts(10))
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let order = match out {
            crate::withdrawal::RequestOutcome::Created(o) => o,
            other => panic!("expected created, got {other:?}"),
        };

        // 打款:对外结算,系统内不再动(申请日已回笼)
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
        crate::withdrawal::decide_tx(
            &mut tx,
            order.id,
            &admin,
            crate::withdrawal::WithdrawalDecision::Paid {
                psp_ref: Some("psp-1"),
            },
            ts(20),
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();

        // 第二笔:申请 → 驳回(反向配对,余额退回)
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
        let out = crate::withdrawal::request_tx(&mut tx, &u, 1_000, ts(30))
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let order2 = match out {
            crate::withdrawal::RequestOutcome::Created(o) => o,
            other => panic!("expected created, got {other:?}"),
        };
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
        crate::withdrawal::decide_tx(
            &mut tx,
            order2.id,
            &admin,
            crate::withdrawal::WithdrawalDecision::Rejected { reason: "bad bank" },
            ts(40),
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(wallet::balance(&pool, &u).await.unwrap(), 3_000);
    }
}
