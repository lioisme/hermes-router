//! UNQUADUNIUM_V1 令⑮:协议面余额查询端点(API Key → 本人钱包)。
//!
//! 覆盖:OpenAI 官方账单两端点 / Gemini 命名空间等价端点 / Anthropic 风格 `/v1/balance`;
//! 鉴权 = 网关 API Key;越权 = 只见本人。

mod common;

use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::{build_app, AppState};
use serde_json::{json, Value};
use tower::ServiceExt;

async fn req(state: &AppState, uri: &str, token: &str) -> (StatusCode, Value) {
    let resp = build_app(state.clone())
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(uri)
                .header("authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let status = resp.status();
    let bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn user_with_key(pool: &sqlx::SqlitePool, state: &AppState, name: &str) -> (String, String) {
    let user = hermes_router_gateway::db::users::register_auto(
        pool,
        name,
        Some(&format!("{name}@x.com")),
        "hash",
    )
    .await
    .unwrap();
    let jwt = state.platform.jwt.issue_access(&user.id, 0, 900).unwrap();
    let resp = build_app(state.clone())
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/keys")
                .header("authorization", format!("Bearer {jwt}"))
                .header("content-type", "application/json")
                .body(Body::from(json!({"name": "balance-test"}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let body: Value =
        serde_json::from_slice(&to_bytes(resp.into_body(), usize::MAX).await.unwrap()).unwrap();
    let sk = body["key"]["key"].as_str().unwrap().to_string();
    (user.id, sk)
}

async fn fund(pool: &sqlx::SqlitePool, user_id: &str) {
    sqlx::query("INSERT INTO wallets (user_id, balance_micros, updated_at) VALUES (?, 2500000, 0)")
        .bind(user_id)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO wallet_transactions (user_id, kind, amount_micros, balance_after, created_at, memo) \
         VALUES (?, 'topup', 3000000, 3000000, 0, 'seed'), \
                (?, 'usage', -500000, 2500000, 0, 'seed')",
    )
    .bind(user_id)
    .bind(user_id)
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn api_key_reads_own_balance_in_each_protocol_namespace() {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into());
    let (user_id, sk) = user_with_key(&pool, &state, "alice").await;
    fund(&pool, &user_id).await;

    // OpenAI 标准账单端点
    let (status, sub) = req(&state, "/v1/dashboard/billing/subscription", &sk).await;
    assert_eq!(status, StatusCode::OK, "{sub}");
    assert_eq!(sub["object"], "billing_subscription");
    assert_eq!(sub["hard_limit_usd"], 2.5);

    let (status, grants) = req(&state, "/v1/dashboard/billing/credit_grants", &sk).await;
    assert_eq!(status, StatusCode::OK, "{grants}");
    assert_eq!(grants["total_granted"], 3.0);
    assert_eq!(grants["total_used"], 0.5);
    assert_eq!(grants["total_available"], 2.5);
    assert_eq!(grants["grants"][0]["available_amount"], 2.5);

    // Gemini 命名空间等价端点
    let (status, sub_g) = req(&state, "/v1beta/dashboard/billing/subscription", &sk).await;
    assert_eq!(status, StatusCode::OK, "{sub_g}");
    assert_eq!(sub_g["hard_limit_usd"], 2.5);

    // Anthropic 风格等价端点
    let (status, bal) = req(&state, "/v1/balance", &sk).await;
    assert_eq!(status, StatusCode::OK, "{bal}");
    assert_eq!(bal["currency"], "usd");
    assert_eq!(bal["total_available"], 2.5);

    // 第二个用户:只看自己的 0,不见他人余额
    let (_bob_id, bob_sk) = user_with_key(&pool, &state, "bob").await;
    let (status, bob_sub) = req(&state, "/v1/dashboard/billing/subscription", &bob_sk).await;
    assert_eq!(status, StatusCode::OK, "{bob_sub}");
    assert_eq!(bob_sub["hard_limit_usd"], 0.0);

    // 无凭据 = 401(余额不是匿名面)
    let resp = build_app(state.clone())
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/v1/balance")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
}
