//! LAWRENCIUM_V1 D8(第一百次业主令⑪):平台铸币双人复核 + 日累计上限。
//!
//! 判据(全部走真路由):
//!   * 大额调账(≥ 1000 USD)→ **202 待批单**,钱包零变动;
//!   * 发起人自批 → 409 `mint_self_approval_forbidden`;
//!   * 另一名财务管理员批准 → 入账(复式腿 + 流水 + `ref_id = mint:<id>`);
//!   * 重复决定 → 409 `mint_request_already_decided`;
//!   * 小额直调不受双人复核影响(端点契约向后兼容);
//!   * 日累计上限:同用户当日铸币合计越界 → 400 `mint_daily_cap_exceeded`。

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

/// 双财务管理员夹具(root = 发起人;finance = 批准人)。
async fn app() -> (
    AppState,
    SqlitePool,
    tempfile::TempDir,
    String,
    String,
    String,
) {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into());
    let admin = users::register_auto(&pool, "lc-mint-root", Some("root@x.com"), "h")
        .await
        .unwrap();
    sqlx::query("UPDATE users SET is_admin = 1, admin_role = 'super_admin' WHERE id = ?")
        .bind(&admin.id)
        .execute(&pool)
        .await
        .unwrap();
    let finance = users::register_auto(&pool, "lc-mint-finance", Some("fin@x.com"), "h")
        .await
        .unwrap();
    sqlx::query("UPDATE users SET is_admin = 1, admin_role = 'finance_admin' WHERE id = ?")
        .bind(&finance.id)
        .execute(&pool)
        .await
        .unwrap();
    let user = users::register_auto(&pool, "lc-mint-user", Some("u@x.com"), "h")
        .await
        .unwrap();
    // UNTRITRIUM_V1 D1(令①):自主发放(调账/铸币批准)受平台备付把守(守恒律)
    // ⇒ 夹具先注资(资本充足平台),再走发放链。
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
    hermes_router_gateway::db::platform_wallet::mirror_tx(
        &mut tx,
        hermes_router_gateway::db::platform_wallet::PlatformEntryKind::Inject,
        20_000_000_000_000,
        "external",
        None,
        "inject",
        None,
        "fixture capital",
        hermes_router_gateway::db::TimeStamp::now(),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let admin_token = state.platform.jwt.issue_access(&admin.id, 0, 900).unwrap();
    let finance_token = state
        .platform
        .jwt
        .issue_access(&finance.id, 0, 900)
        .unwrap();
    (state, pool, dir, admin_token, finance_token, user.id)
}

#[tokio::test]
async fn large_adjust_becomes_pending_and_dual_approval_applies() {
    let (state, pool, _dir, admin_token, finance_token, user_id) = app().await;
    // 大额:创建待批单(202,零变动)
    let (status, body) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/users/{user_id}/wallet/adjust"),
        Some(&admin_token),
        Some(json!({"amount": 2000.0, "memo": "lc-mint"})),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    let req_id = body["mint_request"]["id"].as_i64().unwrap();
    assert_eq!(body["mint_request"]["status"], "pending");
    // 钱包行惰性创建(首次资金动作才有行)⇒ 缺行 = 0 余额(生产口径)。
    let (balance,): (i64,) = sqlx::query_as(
        "SELECT COALESCE((SELECT balance_micros FROM wallets WHERE user_id = ?), 0)",
    )
    .bind(&user_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(balance, 0, "待批单不动账");

    // 自批 → 409
    let (status, body) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/mint-requests/{req_id}/approve"),
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], "mint_self_approval_forbidden");

    // 另一名财务管理员批准 → 入账
    let (status, body) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/mint-requests/{req_id}/approve"),
        Some(&finance_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // 钱包行惰性创建(首次资金动作才有行)⇒ 缺行 = 0 余额(生产口径)。
    let (balance,): (i64,) = sqlx::query_as(
        "SELECT COALESCE((SELECT balance_micros FROM wallets WHERE user_id = ?), 0)",
    )
    .bind(&user_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(balance, 2_000_000_000, "2000 USD = 2e9 micro");
    // 铸币审计:流水 ref_id = mint:<id>(单读可回溯)
    let (kind, ref_id): (String, Option<String>) = sqlx::query_as(
        "SELECT kind, ref_id FROM wallet_transactions WHERE user_id = ? ORDER BY id DESC LIMIT 1",
    )
    .bind(&user_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(kind, "topup");
    assert_eq!(ref_id.as_deref(), Some("mint:1"));

    // 重复决定 → 409
    let (status, body) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/mint-requests/{req_id}/approve"),
        Some(&finance_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], "mint_request_already_decided");
}

#[tokio::test]
async fn small_adjust_stays_direct_and_daily_cap_bounds_mint() {
    let (state, pool, _dir, admin_token, finance_token, user_id) = app().await;
    // 小额直调(端点契约向后兼容,不受双人复核影响)
    let (status, body) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/users/{user_id}/wallet/adjust"),
        Some(&admin_token),
        Some(json!({"amount": 5.0, "memo": "small"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // 日累计上限(1e7 USD):第一笔 6e6 大额走双人复核入账;第二笔在**创建时**
    // 即越界(6,000,005 + 6,000,000 > 1e7)→ 400 `mint_daily_cap_exceeded`。
    let (status, body) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/users/{user_id}/wallet/adjust"),
        Some(&admin_token),
        Some(json!({"amount": 6_000_000.0, "memo": "cap-probe"})),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    let req_id = body["mint_request"]["id"].as_i64().unwrap();
    let (status, body) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/mint-requests/{req_id}/approve"),
        Some(&finance_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, body) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/users/{user_id}/wallet/adjust"),
        Some(&admin_token),
        Some(json!({"amount": 6_000_000.0, "memo": "cap-probe-2"})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "mint_daily_cap_exceeded", "{body}");

    // 钱未动:余额 = 5 USD 直调 + 6e6 USD 批准单;无第二笔待批单遗留。
    let (balance,): (i64,) = sqlx::query_as(
        "SELECT COALESCE((SELECT balance_micros FROM wallets WHERE user_id = ?), 0)",
    )
    .bind(&user_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(balance, 5_000_000 + 6_000_000_000_000i64);
    let (status, listed) = req(
        &state,
        "GET",
        "/api/v1/admin/mint-requests?status=pending",
        Some(&finance_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{listed}");
    assert_eq!(listed["total"], 0, "{listed}");
}
