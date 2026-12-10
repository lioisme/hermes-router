//! FERRUM_V1 D7 提现域验收(AC-26…28):申请 → 打款/驳回;负控三态。
//!
//! 走**生产路径**:`build_app` 全装配 + `/v1/wallet/withdrawals*`(用户)与
//! `/admin/withdrawals/*`(财政面)HTTP 端点;账本恒等式在库面复核。

#![allow(unused_imports, dead_code, unused_variables)]

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::{build_app, db::users, AppState};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

async fn req(
    state: &AppState,
    method: &str,
    uri: &str,
    token: &str,
    idempotency_key: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    for (k, v) in bearer(token) {
        builder = builder.header(k.unwrap(), v);
    }
    if let Some(key) = idempotency_key {
        builder = builder.header("idempotency-key", key);
    }
    let body = match body {
        Some(v) => {
            builder = builder.header("content-type", "application/json");
            Body::from(v.to_string())
        }
        None => Body::empty(),
    };
    let resp = build_app(state.clone())
        .oneshot(builder.body(body).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

struct WithdrawFixture {
    state: AppState,
    pool: sqlx::SqlitePool,
    _dir: tempfile::TempDir,
    admin: String,
    user_token: String,
    user_id: String,
}

/// 首用户 = 管理员(库内零用户置位);次用户 = 普通消费者,先经管理员调账
/// 入金 100 USD(走 `adjust_with_ledger_tx` 真实双写路径)。
async fn fixture() -> WithdrawFixture {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into());
    let root = users::register_auto(&pool, "root", Some("root@x.com"), "hash")
        .await
        .unwrap();
    let admin = state.platform.jwt.issue_access(&root.id, 0, 900).unwrap();
    let consumer = users::register_auto(&pool, "consumer", Some("c@x.com"), "hash")
        .await
        .unwrap();
    let user_token = access_token(&state, &consumer.id);
    // UNTRIHEXIUM_V1 令②:提出厂 = 停用(164 播种)⇒ 提现流程用例显式开闸
    // (等价生产管理员动作;闸默认值判据住 settings_seed_parity)
    sqlx::query("UPDATE system_settings SET value = 'true' WHERE key = 'withdraw_enabled'")
        .execute(&pool)
        .await
        .unwrap();
    // 入金 100 USD(管理员调账;金额 USD 十进制)
    let (status, body) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/users/{}/wallet/adjust", consumer.id),
        &admin,
        None,
        Some(json!({ "amount": 100.0, "memo": "ferrum withdrawal seed" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "admin adjust seed: {body}");
    WithdrawFixture {
        state,
        pool,
        _dir: dir,
        admin,
        user_token,
        user_id: consumer.id,
    }
}

async fn wallet_balance(s: &WithdrawFixture) -> f64 {
    let (status, body) = req(&s.state, "GET", "/api/v1/wallet", &s.user_token, None, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["balance"].as_f64().unwrap()
}

/// AC-26 前半 + AC-27 幂等:申请(扣款 + 单 requested)→ 打款(单 paid;
/// 账本腿 PAYABLE→PSP)→ 用户流水 withdraw 行;同幂等键重放零副作用。
#[tokio::test]
async fn withdrawal_apply_pay_end_to_end() {
    let s = fixture().await;
    assert!((wallet_balance(&s).await - 100.0).abs() < 1e-9);

    // 申请 30 USD(带幂等键)
    let (status, body) = req(
        &s.state,
        "POST",
        "/api/v1/wallet/withdrawals",
        &s.user_token,
        Some("wd-key-1"),
        Some(json!({ "amount": 30.0 })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "申请提现: {body}");
    let order = unw(&body, "withdrawal");
    let order_id = order["id"].as_i64().unwrap();
    assert_eq!(order["status"], "requested");
    assert!((order["amount"].as_f64().unwrap() - 30.0).abs() < 1e-9);

    // 余额扣减(100 - 30)
    assert!((wallet_balance(&s).await - 70.0).abs() < 1e-9, "申请即扣款");

    // 同幂等键重放:同一单,零副作用(余额不再变)
    let (status, replayed) = req(
        &s.state,
        "POST",
        "/api/v1/wallet/withdrawals",
        &s.user_token,
        Some("wd-key-1"),
        Some(json!({ "amount": 30.0 })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "重放回放同响应: {replayed}");
    assert_eq!(
        unw(&replayed, "withdrawal")["id"].as_i64().unwrap(),
        order_id,
        "重放必须回放同一单"
    );
    assert!(
        (wallet_balance(&s).await - 70.0).abs() < 1e-9,
        "重放零副作用"
    );

    // 管理端队列:requested 筛选可见该单
    let (status, body) = req(
        &s.state,
        "GET",
        "/api/v1/admin/withdrawals?status=requested",
        &s.admin,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(
        body["withdrawals"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w["id"].as_i64() == Some(order_id)),
        "队列须含该单: {body}"
    );

    // 打款
    let (status, body) = req(
        &s.state,
        "POST",
        &format!("/api/v1/admin/withdrawals/{order_id}/pay"),
        &s.admin,
        None,
        Some(json!({ "psp_ref": "psp-txn-1" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "打款: {body}");
    let paid = unw(&body, "withdrawal");
    assert_eq!(paid["status"], "paid");
    assert_eq!(paid["psp_ref"], "psp-txn-1");

    // 用户流水:withdraw 行(负数金额)
    let (status, body) = req(
        &s.state,
        "GET",
        "/api/v1/wallet/transactions?page_size=50",
        &s.user_token,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let tx = body["transactions"].as_array().unwrap();
    let wd = tx
        .iter()
        .find(|t| t["kind"] == "withdraw")
        .expect("必须存在 withdraw 流水");
    assert!(
        (wd["amount"].as_f64().unwrap() + 30.0).abs() < 1e-9,
        "负数金额"
    );

    // 账本:试算平衡 + PSP 出金 -30 + 应付款清结为 0
    let trial = hermes_router_ledger::account::trial_balance(&s.pool)
        .await
        .unwrap();
    assert_eq!(trial.difference_micros, 0, "账本恒平衡");
    // URANIUM_V1 D3(Q-3 A):打款凭证回写 withdraw 流水行说明(单账本承载)
    let memo = sqlx::query_scalar::<_, Option<String>>(
        "SELECT memo FROM wallet_transactions WHERE kind = 'withdraw' AND ref_id = (\
         SELECT withdrawal_no FROM withdrawal_orders WHERE id = ?)",
    )
    .bind(order_id)
    .fetch_one(&s.pool)
    .await
    .unwrap();
    assert_eq!(memo.as_deref(), Some("psp-txn-1"));

    let (psp, payable) = ledger_pair(&s.pool).await;
    assert_eq!(psp, -30_000_000, "打款 = PSP 减少");
    assert_eq!(payable, 0, "申请贷 +30 / 打款借 -30 ⇒ 应付款清结");

    // 重复打款 = 409(状态机幂等)
    let (status, body) = req(
        &s.state,
        "POST",
        &format!("/api/v1/admin/withdrawals/{order_id}/pay"),
        &s.admin,
        None,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "重复打款: {body}");
    assert_eq!(body["error"]["code"], "withdrawal_already_decided");
}

/// AC-26 后半:驳回 = 余额回滚 + 单 rejected + adjust 流水。
#[tokio::test]
async fn withdrawal_reject_rolls_back_balance() {
    let s = fixture().await;
    let (status, body) = req(
        &s.state,
        "POST",
        "/api/v1/wallet/withdrawals",
        &s.user_token,
        None,
        Some(json!({ "amount": 40.0 })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let order_id = unw(&body, "withdrawal")["id"].as_i64().unwrap();
    assert!((wallet_balance(&s).await - 60.0).abs() < 1e-9);

    let (status, body) = req(
        &s.state,
        "POST",
        &format!("/api/v1/admin/withdrawals/{order_id}/reject"),
        &s.admin,
        None,
        Some(json!({ "reason": "bank account mismatch" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "驳回: {body}");
    let rejected = unw(&body, "withdrawal");
    assert_eq!(rejected["status"], "rejected");
    assert_eq!(rejected["failure_reason"], "bank account mismatch");

    // 余额回滚(100)+ adjust 流水
    assert!((wallet_balance(&s).await - 100.0).abs() < 1e-9, "驳回回滚");
    let (status, body) = req(
        &s.state,
        "GET",
        "/api/v1/wallet/transactions?page_size=50",
        &s.user_token,
        None,
        None,
    )
    .await;
    let tx = body["transactions"].as_array().unwrap();
    assert!(
        tx.iter()
            .any(|t| t["kind"] == "adjust" && (t["amount"].as_f64().unwrap() - 40.0).abs() < 1e-9),
        "驳回须落 adjust 正数流水: {body}"
    );

    // 驳回后可再申请(单活动单已释放)
    let (status, _) = req(
        &s.state,
        "POST",
        "/api/v1/wallet/withdrawals",
        &s.user_token,
        None,
        Some(json!({ "amount": 1.0 })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "驳回后单活动单释放");

    // 账本试算仍平衡
    let trial = hermes_router_ledger::account::trial_balance(&s.pool)
        .await
        .unwrap();
    assert_eq!(trial.difference_micros, 0);
}

/// AC-27 负控:余额不足 400 / 金额非法 400 / 已有未决单 409 / 越权 404。
#[tokio::test]
async fn withdrawal_negative_controls() {
    let s = fixture().await;

    // 金额非法(0 与负数)
    for bad in [0.0, -5.0] {
        let (status, body) = req(
            &s.state,
            "POST",
            "/api/v1/wallet/withdrawals",
            &s.user_token,
            None,
            Some(json!({ "amount": bad })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "amount={bad}: {body}");
        assert_eq!(body["error"]["code"], "invalid_amount");
    }

    // 余额不足(100 余额取 500)
    let (status, body) = req(
        &s.state,
        "POST",
        "/api/v1/wallet/withdrawals",
        &s.user_token,
        None,
        Some(json!({ "amount": 500.0 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "insufficient_balance");

    // 已有未决单 ⇒ 409
    let (status, body) = req(
        &s.state,
        "POST",
        "/api/v1/wallet/withdrawals",
        &s.user_token,
        None,
        Some(json!({ "amount": 10.0 })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let order_id = unw(&body, "withdrawal")["id"].as_i64().unwrap();
    let (status, body) = req(
        &s.state,
        "POST",
        "/api/v1/wallet/withdrawals",
        &s.user_token,
        None,
        Some(json!({ "amount": 10.0 })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], "withdrawal_active_exists");

    // 越权:另一用户查他人单 = 404(不泄漏存在性);本人 = 200
    let other = users::register_auto(&s.pool, "other", Some("o@x.com"), "hash")
        .await
        .unwrap();
    let other_token = access_token(&s.state, &other.id);
    let (status, body) = req(
        &s.state,
        "GET",
        &format!("/api/v1/wallet/withdrawals/{order_id}"),
        &other_token,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "越权: {body}");
    assert_eq!(body["error"]["code"], "withdrawal_not_found");
    let (status, body) = req(
        &s.state,
        "GET",
        &format!("/api/v1/wallet/withdrawals/{order_id}"),
        &s.user_token,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "本人: {body}");
    assert_eq!(unw(&body, "withdrawal")["id"].as_i64().unwrap(), order_id);

    // 打款不存在单 = 404
    let (status, body) = req(
        &s.state,
        "POST",
        "/api/v1/admin/withdrawals/999999/pay",
        &s.admin,
        None,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
}

/// 账本对账(AC-28 半区):PSP_CLEARING 与 PLATFORM_WITHDRAW_PAYABLE 两账户余额。
async fn ledger_pair(pool: &sqlx::SqlitePool) -> (i64, i64) {
    let psp: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(b.balance_micros), 0) FROM ledger_accounts a \
         LEFT JOIN ledger_balances b ON b.account_id = a.id WHERE a.code = 'PSP_CLEARING'",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    let payable: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(b.balance_micros), 0) FROM ledger_accounts a \
         LEFT JOIN ledger_balances b ON b.account_id = a.id \
         WHERE a.code = 'PLATFORM_WITHDRAW_PAYABLE'",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    (psp, payable)
}

/// URANIUM_V1 D3(业主第九十一次令⑤):提现入口闸 —— `withdraw_enabled=false`
/// ⇒ 403 `withdraw_disabled`;恢复启用(写规范形态)后申请照常。缺行 = 启用
/// (protocol_enabled 同款泛化语义),本用例同时覆盖显式 false/true 两态。
#[tokio::test]
async fn withdrawal_gate_blocks_when_disabled() {
    let s = fixture().await;
    sqlx::query(
        "INSERT INTO system_settings (key, value, updated_at) \
         VALUES ('withdraw_enabled', 'false', strftime('%s','now')) \
         ON CONFLICT(key) DO UPDATE SET value = 'false'",
    )
    .execute(&s.pool)
    .await
    .unwrap();
    let (status, body) = req(
        &s.state,
        "POST",
        "/api/v1/wallet/withdrawals",
        &s.user_token,
        Some("wd-gate-1"),
        Some(json!({ "amount": 10.0 })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"]["code"], "withdraw_disabled");

    sqlx::query("UPDATE system_settings SET value = 'true' WHERE key = 'withdraw_enabled'")
        .execute(&s.pool)
        .await
        .unwrap();
    let (status, body) = req(
        &s.state,
        "POST",
        "/api/v1/wallet/withdrawals",
        &s.user_token,
        Some("wd-gate-2"),
        Some(json!({ "amount": 10.0 })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "恢复启用后照常申请: {body}");
}

/// URANIUM_V1 D3(业主第九十一次令⑤)/ WO-153 令②:充值入口闸 = **唯一**开关 ——
/// `topup_enabled=false` ⇒ 403 `topup_disabled`(收款总闸已退役,不再有组合态)。
#[tokio::test]
async fn topup_gate_blocks_when_disabled() {
    let s = fixture().await;
    sqlx::query(
        "INSERT INTO system_settings (key, value, updated_at) \
         VALUES ('topup_enabled', 'false', strftime('%s','now')) \
         ON CONFLICT(key) DO UPDATE SET value = 'false'",
    )
    .execute(&s.pool)
    .await
    .unwrap();
    let (status, body) = req(
        &s.state,
        "POST",
        "/api/v1/payment/orders",
        &s.user_token,
        None,
        Some(json!({ "provider_id": 999_999, "purpose": "topup", "amount_usd": 50.0 })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"]["code"], "topup_disabled");

    sqlx::query("UPDATE system_settings SET value = 'true' WHERE key = 'topup_enabled'")
        .execute(&s.pool)
        .await
        .unwrap();
    let (status, body) = req(
        &s.state,
        "POST",
        "/api/v1/payment/orders",
        &s.user_token,
        None,
        Some(json!({ "provider_id": 999_999, "purpose": "topup", "amount_usd": 50.0 })),
    )
    .await;
    assert_ne!(
        body["error"]["code"], "topup_disabled",
        "恢复启用后不再是入口闸拦截(PSP 面不在本用例范围): {status} {body}"
    );
}
