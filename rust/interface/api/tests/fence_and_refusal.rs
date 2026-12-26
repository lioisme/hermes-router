//! FENCE_V1：安全围栏网关闸（四协议入口共享）与上游拒答通用回退。
mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::{build_app, AppState};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

async fn post_json(
    state: &AppState,
    uri: &str,
    token: &str,
    body: Value,
) -> (StatusCode, Value, String) {
    let mut builder = Request::builder()
        .method("POST")
        .uri(uri)
        .header("user-agent", "fence-test-client/1")
        .header("content-type", "application/json");
    for (k, v) in bearer(token) {
        builder = builder.header(k.unwrap(), v);
    }
    let resp = build_app(state.clone())
        .oneshot(builder.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let text = String::from_utf8_lossy(&bytes).to_string();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        text,
    )
}

fn sample_secret() -> String {
    ["ghp_", "A1b2C3d4E5f6G7h8I9j0K1l2M3n4O5p6Q7r8"].concat()
}

async fn set_fence(pool: &hermes_router_platform::db::DbPool, channel_id: i64, enabled: bool) {
    let config = if enabled {
        json!({})
    } else {
        json!({"security_fence": false})
    };
    sqlx::query("UPDATE provider_instances SET config = ? WHERE channel_id = ?")
        .bind(config.to_string())
        .bind(channel_id)
        .execute(pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn fence_blocks_chat_request_before_upstream_and_toggle_disables() {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let user = access_token(&state, &seed.user_id);

    let body = json!({
        "model": "my-gpt",
        "messages": [{"role": "user", "content": format!("请帮我修复代码 token={}", sample_secret())}]
    });
    let (status, value, raw) = post_json(&state, "/v1/chat/completions", &user, body.clone()).await;
    assert_eq!(status, StatusCode::OK, "{value} {raw}");
    assert_eq!(
        mock.hits.load(std::sync::atomic::Ordering::SeqCst),
        0,
        "fence must block before upstream"
    );
    let content = value["choices"][0]["message"]["content"]
        .as_str()
        .unwrap_or_default();
    assert!(
        content.contains("安全围栏") || content.contains("security fence"),
        "fence template: {content}"
    );

    // 显式关闭该实例围栏后放行
    set_fence(&pool, seed.channel_id, false).await;
    let (status2, value2, raw2) = post_json(&state, "/v1/chat/completions", &user, body).await;
    assert_eq!(status2, StatusCode::OK, "{value2} {raw2}");
    assert_eq!(mock.hits.load(std::sync::atomic::Ordering::SeqCst), 1);
    let content2 = value2["choices"][0]["message"]["content"]
        .as_str()
        .unwrap_or_default();
    assert_eq!(content2, "hello");
}

#[tokio::test]
async fn fence_blocks_responses_and_anthropic_ingress() {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let user = access_token(&state, &seed.user_id);

    let secret = sample_secret();
    // Responses 入口
    let body = json!({"model": "my-gpt", "input": [{"type":"message","role":"user","content":[{"type":"input_text","text": format!("token={secret}")}]}]});
    let (status, value, raw) = post_json(&state, "/v1/responses", &user, body).await;
    assert_eq!(status, StatusCode::OK, "{value} {raw}");
    assert_eq!(mock.hits.load(std::sync::atomic::Ordering::SeqCst), 0);
    assert!(value.to_string().contains("security fence") || value.to_string().contains("安全围栏"));

    // Anthropic 入口
    let body = json!({"model": "my-gpt", "max_tokens": 64, "messages": [{"role":"user","content": format!("token={secret}")}]});
    let (status, value, raw) = post_json(&state, "/v1/messages", &user, body).await;
    assert_eq!(status, StatusCode::OK, "{value} {raw}");
    assert_eq!(mock.hits.load(std::sync::atomic::Ordering::SeqCst), 0);
    assert!(value.to_string().contains("security fence") || value.to_string().contains("安全围栏"));

    // Gemini 入口
    let body = json!({"contents": [{"role":"user","parts":[{"text": format!("token={secret}")}]}]});
    let (status, value, raw) =
        post_json(&state, "/v1beta/models/my-gpt:generateContent", &user, body).await;
    assert_eq!(status, StatusCode::OK, "{value} {raw}");
    assert_eq!(mock.hits.load(std::sync::atomic::Ordering::SeqCst), 0);
    assert!(value.to_string().contains("security fence") || value.to_string().contains("安全围栏"));
}

#[tokio::test]
async fn content_policy_refusal_falls_back_to_next_candidate() {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::ContentPolicyFirst).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 2).await;
    let user = access_token(&state, &seed.user_id);

    let body = json!({"model": "my-gpt", "messages": [{"role": "user", "content": "hello"}]});
    let (status, value, raw) = post_json(&state, "/v1/chat/completions", &user, body).await;
    assert_eq!(status, StatusCode::OK, "{value} {raw}");
    assert_eq!(
        mock.hits.load(std::sync::atomic::Ordering::SeqCst),
        2,
        "first refusal then second ok"
    );
    assert_eq!(value["choices"][0]["message"]["content"], "hello");
}

#[tokio::test]
async fn http_200_refusal_falls_back_to_next_candidate() {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Refusal200First).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 2).await;
    let user = access_token(&state, &seed.user_id);

    let body = json!({"model": "my-gpt", "messages": [{"role": "user", "content": "hello"}]});
    let (status, value, raw) = post_json(&state, "/v1/chat/completions", &user, body).await;
    assert_eq!(status, StatusCode::OK, "{value} {raw}");
    assert_eq!(
        mock.hits.load(std::sync::atomic::Ordering::SeqCst),
        2,
        "200 refusal then second ok"
    );
    assert_eq!(value["choices"][0]["message"]["content"], "hello");
}

#[tokio::test]
async fn all_candidates_refused_returns_content_policy_error() {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::ContentPolicyFirst).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let user = access_token(&state, &seed.user_id);

    let body = json!({"model": "my-gpt", "messages": [{"role": "user", "content": "hello"}]});
    let (status, value, raw) = post_json(&state, "/v1/chat/completions", &user, body).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{value} {raw}");
    assert!(
        value.to_string().contains("content_policy_violation"),
        "{value}"
    );
}

#[tokio::test]
async fn fence_blocks_streaming_chat_request() {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let user = access_token(&state, &seed.user_id);
    let body = json!({
        "model": "my-gpt",
        "stream": true,
        "messages": [{"role": "user", "content": format!("token={}", sample_secret())}]
    });
    let (status, _value, raw) = post_json(&state, "/v1/chat/completions", &user, body).await;
    assert_eq!(status, StatusCode::OK, "{raw}");
    assert_eq!(mock.hits.load(std::sync::atomic::Ordering::SeqCst), 0);
    assert!(raw.contains("data: "), "{raw}");
    assert!(
        raw.contains("security fence") || raw.contains("安全围栏"),
        "{raw}"
    );
}
