//! HYDRARGYUM_V1 D10 验收(任务书 §3 D10 / AC-22 半区 · 审计 V-019);
//! POLONIUM_V1 D8b/D8e(第七十二次业主令⑥;ADR-PO-06)**同批改判**:
//! 预扣制(请求前冻结 → 在途三态机 → 结算释放差额 → 超期回收 TTL)整链退役 ⇒
//! 本件的判据从「冻结行 / 回收闸」改为「只读闸 + 单次条件扣款」。
//!
//! 现网实证(= 本件存在的理由):mismatches=1(户流水和 vs 余额差 87,178 micros)
//! 被当噪声放过。判据三条:
//! * ① 一元恒等式(`Σ 流水 = 余额`)漂移可被报告读到(户 + 差额),管理端横幅据此常驻;
//! * ② 只读准入:不足只回 `sufficient=false`(零写库、零落行),余额充足即放行;
//! * ③ 结算幂等 + 欠额如实:同 `request_id` 二次结算返回既有金额且不再扣款,
//!   余额不足时实扣 = 可用余额、欠额入账、余额永不为负;
//! * ④ 本面只读:`auto_reconcile` 恒 false(禁自动平账)。

mod common;

use common::*;
use hermes_router_gateway::db::{users, wallet, TimeStamp};
use hermes_router_gateway::AppState;
use sqlx::SqlitePool;

async fn setup() -> (AppState, SqlitePool, tempfile::TempDir, String, String) {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into());
    let admin_row = users::register_auto(&pool, "root", Some("root@x.com"), "hash")
        .await
        .unwrap();
    let admin = state
        .platform
        .jwt
        .issue_access(&admin_row.id, 0, 900)
        .unwrap();
    (state, pool, dir, admin, admin_row.id)
}

async fn fund(pool: &SqlitePool, user_id: &str, micros: i64) {
    // PLUTONIUM_V1 压力冒烟整改:钱包与复式账本同生命周期 ⇒ 夹具注资必须同口径。
    // 旧 `wallet::adjust` 只动旧钱包,`charge_usage` 的账本腿会以「账本余额 0」
    // 拒绝一笔完全合法的扣款(negative balance policy),即夹具自造的口径破口。
    // UNTRITRIUM_V1 D1:夹具同样不得破坏全站守恒 —— 平台账户等额反向配对。
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
    let row = wallet::adjust_with_ledger_tx(
        &mut tx,
        user_id,
        micros,
        "topup",
        "fixture",
        None,
        wallet::LedgerTxnType::Adjustment,
        "wallet_adjust",
        "PLATFORM_EQUITY",
        TimeStamp::now(),
    )
    .await
    .unwrap()
    .unwrap();
    hermes_router_gateway::db::platform_wallet::mirror_tx(
        &mut tx,
        hermes_router_gateway::db::platform_wallet::PlatformEntryKind::Transfer,
        -micros,
        "user",
        Some(user_id),
        "wallet_adjust",
        Some(&row.id.to_string()),
        "fixture pairing",
        TimeStamp::now(),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// ② 只读准入:零写库、零落行;`required <= 0` 恒放行;无钱包行按 0 余额。
#[tokio::test]
async fn balance_gate_is_read_only_and_exact() {
    let (_state, pool, _dir, _admin, user_id) = setup().await;
    fund(&pool, &user_id, 1_000).await;
    let tx_before: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM wallet_transactions")
        .fetch_one(&pool)
        .await
        .unwrap();

    // 恰好足额 ⇒ 放行(边界含等号,与条件 UPDATE 的守卫同律)
    let gate = wallet::check_balance(&pool, &user_id, 1_000).await.unwrap();
    assert_eq!(gate.balance_micros, 1_000);
    assert!(gate.sufficient, "余额 = 要求额必须放行");
    // 一分之差 ⇒ 拒付
    let gate = wallet::check_balance(&pool, &user_id, 1_001).await.unwrap();
    assert!(!gate.sufficient, "余额不足必须拒付");
    // 零价档(required <= 0)⇒ 恒放行
    assert!(
        wallet::check_balance(&pool, &user_id, 0)
            .await
            .unwrap()
            .sufficient
    );
    assert!(
        wallet::check_balance(&pool, &user_id, -1)
            .await
            .unwrap()
            .sufficient
    );
    // 无钱包行 = 0 余额(读侧不建占位行)
    let gate = wallet::check_balance(&pool, "ghost-user", 1).await.unwrap();
    assert_eq!(gate.balance_micros, 0);
    assert!(!gate.sufficient);

    // 只读:零流水新增、零余额变动、零钱包行新增
    let tx_after: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM wallet_transactions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(tx_before, tx_after, "只读闸不得落任何流水");
    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM wallets WHERE user_id = 'ghost-user'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, 0, "只读闸不得建钱包行");
    assert_eq!(wallet::balance(&pool, &user_id).await.unwrap(), 1_000);
}

/// ③ 单次条件扣款:幂等锚 + 欠额如实 + 余额绝不为负(恒等式同步降为一元)。
#[tokio::test]
async fn charge_usage_is_idempotent_and_reports_the_unbilled_remainder() {
    let (_state, pool, _dir, _admin, user_id) = setup().await;
    fund(&pool, &user_id, 1_000).await;

    // 首次:应扣 2,500 > 可用 1,000 ⇒ 实扣 1,000、欠额 1,500
    let out = wallet::settle_usage(
        &pool,
        hermes_router_commerce::wallet::SettlementRequest {
            user_id: &user_id,
            request_id: "req-1",
            chargeable_micros: 2_500,
            payer: hermes_router_commerce::wallet::Payer::User,
            payee: hermes_router_commerce::wallet::Payee::Platform,
            producer_user_id: None,
            producer_receivable_micros: 0,
            platform_covered_micros: 0,
            now: TimeStamp::now(),
        },
    )
    .await
    .unwrap();
    assert_eq!(out.charged_micros, 1_000, "实扣 = min(应扣, 可用余额)");
    assert_eq!(out.unbilled_micros, 1_500, "欠额必须如实(不静默、不为负)");
    assert!(out.ledger_written, "首次结算必须落幂等锚流水");
    assert_eq!(wallet::balance(&pool, &user_id).await.unwrap(), 0);

    // 重放:同 request_id 不再扣款,返回既有金额
    let replay = wallet::settle_usage(
        &pool,
        hermes_router_commerce::wallet::SettlementRequest {
            user_id: &user_id,
            request_id: "req-1",
            chargeable_micros: 2_500,
            payer: hermes_router_commerce::wallet::Payer::User,
            payee: hermes_router_commerce::wallet::Payee::Platform,
            producer_user_id: None,
            producer_receivable_micros: 0,
            platform_covered_micros: 0,
            now: TimeStamp::now(),
        },
    )
    .await
    .unwrap();
    assert_eq!(replay.charged_micros, 1_000, "重放返回既有金额");
    assert!(!replay.ledger_written, "重放不得落第二条流水");
    let n: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM wallet_transactions WHERE kind = 'usage' AND ref_id = 'req-1'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(n, 1, "一次调用至多一条 usage 流水");

    // 余额不足以扣任何一分 ⇒ 实扣 0 也落锚(否则同请求号会被反复尝试扣款)。
    // POLONIUM_V1 D8:余额必须**经流水**归零 —— 旧夹具直接 `UPDATE wallets`
    // 绕过 `wallet_transactions` ⇒ Σ流水(+100) ≠ 余额(0) = 夹具自造的恒等式破口
    // (一元化后这条更硬:流水是余额的唯一解释)。故改为一次等额扣款排空。
    fund(&pool, &user_id, 100).await;
    let drain = wallet::settle_usage(
        &pool,
        hermes_router_commerce::wallet::SettlementRequest {
            user_id: &user_id,
            request_id: "req-drain",
            chargeable_micros: 100,
            payer: hermes_router_commerce::wallet::Payer::User,
            payee: hermes_router_commerce::wallet::Payee::Platform,
            producer_user_id: None,
            producer_receivable_micros: 0,
            platform_covered_micros: 0,
            now: TimeStamp::now(),
        },
    )
    .await
    .unwrap();
    assert_eq!(drain.charged_micros, 100, "排空必须实扣");
    assert_eq!(wallet::balance(&pool, &user_id).await.unwrap(), 0);
    let zero = wallet::settle_usage(
        &pool,
        hermes_router_commerce::wallet::SettlementRequest {
            user_id: &user_id,
            request_id: "req-zero",
            chargeable_micros: 700,
            payer: hermes_router_commerce::wallet::Payer::User,
            payee: hermes_router_commerce::wallet::Payee::Platform,
            producer_user_id: None,
            producer_receivable_micros: 0,
            platform_covered_micros: 0,
            now: TimeStamp::now(),
        },
    )
    .await
    .unwrap();
    assert_eq!(zero.charged_micros, 0);
    assert_eq!(zero.unbilled_micros, 700);
    assert!(zero.ledger_written, "settled = 0 也要落幂等锚");
}
