//! P0 回归:渠道池非空但全部凭据 disabled 时必须 fail-closed,
//! 绝不能把空候选池当成「免凭据渠道」发出匿名上游请求。

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::build_app;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use sqlx::SqlitePool;
use std::sync::atomic::Ordering;
use tower::ServiceExt;

async fn chat(state: &hermes_router_gateway::AppState, token: &str) -> (StatusCode, Value) {
    let mut builder = Request::builder()
        .method("POST")
        .uri("/v1/chat/completions")
        .header("user-agent", "credential-health-test/1");
    for (k, v) in bearer(token) {
        builder = builder.header(k.unwrap(), v);
    }
    let resp = build_app(state.clone())
        .oneshot(
            builder
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({"model": "my-gpt", "messages": [{"role": "user", "content": "hi"}]})
                        .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn add_active_credential(pool: &SqlitePool, channel_id: i64, secret: &str) -> i64 {
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO channel_credentials (channel_id, label, key_cipher, key_hint, is_active) \
         VALUES (?, 'health-test', x'00', '', 1) RETURNING id",
    )
    .bind(channel_id)
    .fetch_one(pool)
    .await
    .unwrap();
    let cipher =
        hermes_router_platform::crypto::credential_secret::encrypt(TEST_CHANNEL_SECRET, id, secret)
            .unwrap();
    sqlx::query("UPDATE channel_credentials SET key_cipher = ? WHERE id = ?")
        .bind(&cipher)
        .bind(id)
        .execute(pool)
        .await
        .unwrap();
    id
}

#[tokio::test]
async fn all_disabled_credentials_fail_closed_without_upstream_hit() {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let user = access_token(&state, &seed.user_id);

    // 池非空:一行活跃凭据 + 一条 disabled 健康事实。
    let credential_id: i64 = sqlx::query_scalar(
        "INSERT INTO channel_credentials (channel_id, label, key_cipher, key_hint, is_active) \
         VALUES (?, 'disabled-test', x'00', '', 1) RETURNING id",
    )
    .bind(seed.channel_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO provider_credential_health \
         (credential_id, state, reason, cooldown_until, failure_streak, updated_at) \
         VALUES (?, 'retired', 'manual', NULL, 0, 1)",
    )
    .bind(credential_id)
    .execute(&pool)
    .await
    .unwrap();

    let (status, body) = chat(&state, &user).await;
    assert_eq!(
        status,
        StatusCode::SERVICE_UNAVAILABLE,
        "全 disabled 必须 fail-closed: {body}"
    );
    assert_eq!(
        body["error"]["code"], "credential_unavailable",
        "必须是凭据不可用终态,而非匿名尝试: {body}"
    );
    assert_eq!(
        mock.hits.load(Ordering::SeqCst),
        0,
        "全 disabled 时不得发出任何上游请求"
    );
}

#[tokio::test]
async fn billing_failure_disables_credential_and_blocks_retry() {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::PaymentRequired).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let user = access_token(&state, &seed.user_id);
    let credential_id = add_active_credential(&pool, seed.channel_id, "sk-health-test").await;

    let (status, body) = chat(&state, &user).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert_eq!(
        body["error"]["code"], "upstream_billing",
        "402/insufficient_quota 必须归 billing: {body}"
    );
    let (state_str, reason): (String, String) = sqlx::query_as(
        "SELECT state, reason FROM provider_credential_health WHERE credential_id = ?",
    )
    .bind(credential_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(state_str, "open", "余额不足 = 熔断(TTL)，不是立即退役");
    assert_eq!(reason, "billing_exhausted");

    let hits = mock.hits.load(Ordering::SeqCst);
    let (status2, body2) = chat(&state, &user).await;
    assert_eq!(status2, StatusCode::SERVICE_UNAVAILABLE, "{body2}");
    assert_eq!(
        body2["error"]["code"], "credential_unavailable",
        "余额耗尽后不得匿名重撞: {body2}"
    );
    assert_eq!(
        mock.hits.load(Ordering::SeqCst),
        hits,
        "disabled 凭证不得再次出站"
    );
}

#[tokio::test]
async fn model_not_found_cools_only_that_upstream_model() {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::ModelNotFoundFirst).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 2).await;
    let user = access_token(&state, &seed.user_id);

    let (status, body) = chat(&state, &user).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "模型 0 缺模型必须切到模型 1: {body}"
    );
    let hits_after_first = mock.hits.load(Ordering::SeqCst);
    assert!(hits_after_first >= 2, "首请求应尝试两条腿");

    let state_str: String = sqlx::query_scalar(
        "SELECT rh.state FROM virtual_model_route_health rh \
         JOIN virtual_model_routes r ON r.id = rh.route_id \
         WHERE r.physical_model_id = ?",
    )
    .bind(seed.physical_model_ids[0])
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(state_str, "cooling", "只冷却缺模型的那条关联路由");

    let (status2, body2) = chat(&state, &user).await;
    assert_eq!(status2, StatusCode::OK, "{body2}");
    assert_eq!(
        mock.hits.load(Ordering::SeqCst),
        hits_after_first + 1,
        "第二次请求必须跳过冷却模型"
    );
}
