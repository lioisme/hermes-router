//! 钱包域端到端(AURUM_V1 D3):管理员充值/扣减、append-only 流水、
//! 透支/非法金额拒绝、用户侧只读端点、/auth/me 余额、用户级联删除。

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::{build_app, db::users, AppState};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use sqlx::SqlitePool;
use tower::ServiceExt;

async fn req(
    state: &AppState,
    method: &str,
    uri: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(t) = token {
        builder = builder.header("authorization", format!("Bearer {t}"));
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

async fn app() -> (AppState, SqlitePool, tempfile::TempDir, String, String) {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into());
    let admin = users::register_auto(&pool, "root", Some("root@x.com"), "h")
        .await
        .unwrap();
    sqlx::query("UPDATE users SET is_admin = 1, admin_role = 'super_admin' WHERE id = ?")
        .bind(&admin.id)
        .execute(&pool)
        .await
        .unwrap();
    let user = users::register_auto(&pool, "alice", Some("alice@x.com"), "h")
        .await
        .unwrap();
    let admin_token = state.platform.jwt.issue_access(&admin.id, 0, 900).unwrap();
    let user_token = state.platform.jwt.issue_access(&user.id, 0, 900).unwrap();
    (state, pool, dir, admin_token, user_token)
}

#[tokio::test]
async fn wallet_adjust_roundtrip_and_ledger_order() {
    let (state, pool, _dir, admin_token, _) = app().await;
    let (uid,): (String,) = sqlx::query_as("SELECT id FROM users WHERE username='alice'")
        .fetch_one(&pool)
        .await
        .unwrap();
    // 充值 +10
    let (status, body) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/users/{uid}/wallet/adjust"),
        Some(&admin_token),
        Some(json!({"amount": 10.0, "memo": "线下转账 #1"})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["balance"], json!(10.0));
    assert_eq!(body["transaction"]["kind"], json!("topup"));
    assert_eq!(body["transaction"]["amount"], json!(10.0));
    assert_eq!(body["transaction"]["balance_after"], json!(10.0));
    // 扣减 -3.5
    let (status, body) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/users/{uid}/wallet/adjust"),
        Some(&admin_token),
        Some(json!({"amount": -3.5, "memo": "冲正"})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["balance"], json!(6.5));
    assert_eq!(body["transaction"]["kind"], json!("adjust"));
    assert_eq!(body["transaction"]["amount"], json!(-3.5));
    assert_eq!(body["transaction"]["balance_after"], json!(6.5));
    // 流水倒序 + balance_after 链式一致(append-only,时间序 R8 豁免)
    let (status, body) = req(
        &state,
        "GET",
        &format!("/api/v1/admin/users/{uid}/wallet"),
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["balance"], json!(6.5));
    let txs = body["transactions"].as_array().unwrap();
    assert_eq!(txs.len(), 2);
    assert_eq!(txs[0]["amount"], json!(-3.5));
    assert_eq!(txs[1]["amount"], json!(10.0));
    // 余额可由流水重放校验(流水即真相)
    let replay: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(amount_micros),0) FROM wallet_transactions WHERE user_id = ?",
    )
    .bind(&uid)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(replay, 6_500_000);
}

#[tokio::test]
async fn wallet_adjust_rejects_invalid_and_overdraft() {
    let (state, pool, _dir, admin_token, _) = app().await;
    let (uid,): (String,) = sqlx::query_as("SELECT id FROM users WHERE username='alice'")
        .fetch_one(&pool)
        .await
        .unwrap();
    // 零额 → 400 invalid_amount
    let (status, body) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/users/{uid}/wallet/adjust"),
        Some(&admin_token),
        Some(json!({"amount": 0.0})),
    )
    .await;
    assert_eq!(status, 400);
    assert_eq!(body["error"]["code"], json!("invalid_amount"));
    // 余额 0 时扣减 → 400 insufficient_balance(不产生流水)
    let (status, body) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/users/{uid}/wallet/adjust"),
        Some(&admin_token),
        Some(json!({"amount": -0.01})),
    )
    .await;
    assert_eq!(status, 400);
    assert_eq!(body["error"]["code"], json!("insufficient_balance"));
    // memo 超长 → 400 invalid_memo
    let (status, body) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/users/{uid}/wallet/adjust"),
        Some(&admin_token),
        Some(json!({"amount": 1.0, "memo": "x".repeat(257)})),
    )
    .await;
    assert_eq!(status, 400);
    assert_eq!(body["error"]["code"], json!("invalid_memo"));
    // 非用户 → 404
    let (status, _) = req(
        &state,
        "POST",
        "/api/v1/admin/users/99999/wallet/adjust",
        Some(&admin_token),
        Some(json!({"amount": 1.0})),
    )
    .await;
    assert_eq!(status, 404);
    // 非管理员 → 403
    let (_, user_token) = app_adminless_token(&state, &pool).await;
    let (status, _) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/users/{uid}/wallet/adjust"),
        Some(&user_token),
        Some(json!({"amount": 1.0})),
    )
    .await;
    assert_eq!(status, 403);
    let tx_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM wallet_transactions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(tx_count, 0, "全部拒绝路径不得产生流水");
    let _ = pool;
}

/// 第二个普通用户的 JWT(权限面用例;root 已在 app() 种入)。
async fn app_adminless_token(state: &AppState, pool: &SqlitePool) -> (String, String) {
    let user = users::register_auto(pool, "bob", Some("bob@x.com"), "h")
        .await
        .unwrap();
    (
        user.id.clone(),
        state.platform.jwt.issue_access(&user.id, 0, 900).unwrap(),
    )
}

#[tokio::test]
async fn wallet_user_endpoints_and_me_balance() {
    let (state, pool, _dir, admin_token, user_token) = app().await;
    // 初始余额 0(惰性行缺省)
    let (status, body) = req(&state, "GET", "/api/v1/wallet", Some(&user_token), None).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["balance"], json!(0.0));
    let (status, me) = req(&state, "GET", "/api/v1/auth/me", Some(&user_token), None).await;
    assert_eq!(status, 200);
    assert_eq!(me["balance"], json!(0.0));
    // 管理员充值后,用户侧余额与流水同步可见
    let (uid,): (String,) = sqlx::query_as("SELECT id FROM users WHERE username='alice'")
        .fetch_one(&pool)
        .await
        .unwrap();
    let (status, _) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/users/{uid}/wallet/adjust"),
        Some(&admin_token),
        Some(json!({"amount": 5.0, "memo": "topup"})),
    )
    .await;
    assert_eq!(status, 200);
    let (status, body) = req(&state, "GET", "/api/v1/wallet", Some(&user_token), None).await;
    assert_eq!(status, 200);
    assert_eq!(body["balance"], json!(5.0));
    let (status, body) = req(
        &state,
        "GET",
        "/api/v1/wallet/transactions?page=1&page_size=10",
        Some(&user_token),
        None,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["total"], json!(1));
    assert_eq!(body["transactions"][0]["kind"], json!("topup"));
    let (status, me) = req(&state, "GET", "/api/v1/auth/me", Some(&user_token), None).await;
    assert_eq!(status, 200);
    assert_eq!(me["balance"], json!(5.0));
}

#[tokio::test]
async fn wallet_cascade_on_user_delete() {
    let (state, pool, _dir, admin_token, _) = app().await;
    let (uid,): (String,) = sqlx::query_as("SELECT id FROM users WHERE username='alice'")
        .fetch_one(&pool)
        .await
        .unwrap();
    let (status, _) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/users/{uid}/wallet/adjust"),
        Some(&admin_token),
        Some(json!({"amount": 7.0})),
    )
    .await;
    assert_eq!(status, 200);
    // UNHEXTRIUM W6：有余额禁止物理删除（422）—— 先清算（调账归零）再删
    let (status, body) = req(
        &state,
        "DELETE",
        &format!("/api/v1/admin/users/{uid}"),
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(status, 422, "{body}");
    assert_eq!(body["error"]["code"], json!("user_wallet_not_empty"));
    let (status, _) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/users/{uid}/wallet/adjust"),
        Some(&admin_token),
        Some(json!({"amount": -7.0})),
    )
    .await;
    assert_eq!(status, 200);
    // 硬删除(ORBIT_V1 D5)→ 钱包与流水 CASCADE(迁移 021)
    let (status, body) = req(
        &state,
        "DELETE",
        &format!("/api/v1/admin/users/{uid}"),
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let wallets: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM wallets WHERE user_id = ?")
        .bind(&uid)
        .fetch_one(&pool)
        .await
        .unwrap();
    let txs: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM wallet_transactions WHERE user_id = ?")
        .bind(&uid)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!((wallets, txs), (0, 0), "用户删除须级联清理钱包域");
}
