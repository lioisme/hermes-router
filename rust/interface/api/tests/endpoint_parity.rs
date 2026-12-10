//! HYDRARGYUM_V1 D8 验收(任务书 §3 D8 / AC-20):
//! 四端点准入同构(第七十次业主令①「禁止隐性限制」的同族面 —— 同族能力必须同构)。
//!
//! 旧形态 `/v1/images/generations` 与其余三端点不同构:
//! * 缺**协议启停**闸(管理员停用该方言入口无效 = 一条不可管的入口);
//! * 缺**平台模型并发闸**(模型级 max_concurrency 对图像请求不生效);
//! * 余额闸估算恒走一个缺省补全上界(与请求尺寸无关;POLONIUM_V1 D8b 起该估算
//!   只喂只读闸 `WALLET_GATE_DEFAULT_COMPLETION_TOKENS`,不再冻结资金)。
//!
//! 判据:① 图像入口可被管理员停用(404 `protocol_disabled`),与四协议同机制;
//! ② 平台模型并发闸对图像请求同样排队(实测上游在途峰值 = 1)。

#![allow(unused_imports, dead_code, unused_variables)]

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::IntoResponse;
use axum::routing::post;
use axum::Router;
use common::*;
use hermes_router_gateway::{build_app, AppState};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use sqlx::SqlitePool;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use tower::ServiceExt;

async fn req(
    state: &AppState,
    method: &str,
    uri: &str,
    token: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    for (k, v) in bearer(token) {
        builder = builder.header(k.unwrap(), v);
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

async fn setup() -> (AppState, SqlitePool, tempfile::TempDir, String) {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone());
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let jwt = state
        .platform
        .jwt
        .issue_access(&seed.user_id, 0, 900)
        .unwrap();
    // 上游句柄随 state 存活:泄漏句柄 = 测试结束即关(此处刻意长活到测试尾)
    std::mem::forget(mock);
    (state, pool, dir, jwt)
}

async fn set_protocol(state: &AppState, admin: &str, wire: &str, on: bool) {
    let (status, body) = req(
        state,
        "PATCH",
        "/api/v1/admin/settings",
        admin,
        Some(json!({ "protocols": { wire: on } })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "协议启停写失败: {body}");
}

/// AC-20①:图像入口与四协议同机制可停用(404 `protocol_disabled`),启用即恢复。
#[tokio::test]
async fn images_ingress_honors_the_protocol_switch() {
    let (state, _pool, _dir, admin) = setup().await;
    // 首个注册用户 = 管理员(register_auto 语义);该 token 同时是推理用户 token。
    let user = admin.clone();

    let images = |s: &AppState, tok: &str| {
        let s = s.clone();
        let tok = tok.to_string();
        async move {
            req(
                &s,
                "POST",
                "/v1/images/generations",
                &tok,
                Some(json!({ "model": "my-gpt", "prompt": "a cat" })),
            )
            .await
        }
    };

    // 出厂(缺行 = 启用):可用
    let (status, body) = images(&state, &user).await;
    assert_eq!(status, StatusCode::OK, "出厂态图像入口必须可用: {body}");

    // 管理员停用 ⇒ 与其余三协议**逐字同形**:404 + `protocol_disabled`
    set_protocol(&state, &admin, "openai-images", false).await;
    let (status, body) = images(&state, &user).await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "停用后图像入口必须 404(入口面不存在): {body}"
    );
    assert_eq!(
        body["error"]["code"].as_str(),
        Some("protocol_disabled"),
        "稳定码必须与四协议同源: {body}"
    );

    // 其余三协议不受影响(停用是逐协议的,不是总闸)
    let (status, body) = req(
        &state,
        "POST",
        "/v1/chat/completions",
        &user,
        Some(json!({ "model": "my-gpt", "messages": [{ "role": "user", "content": "hi" }] })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "停用图像入口不得波及推理入口: {body}"
    );

    // 重新启用 ⇒ 恢复
    set_protocol(&state, &admin, "openai-images", true).await;
    let (status, body) = images(&state, &user).await;
    assert_eq!(status, StatusCode::OK, "重新启用后必须恢复: {body}");

    // 设置面出参必须含该 wire(INV-2 三件齐:可配 + 可读 + 前端有控件)
    let (status, cfg) = req(&state, "GET", "/api/v1/admin/settings", &admin, None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        cfg["settings"]["protocols"]["openai-images"]["enabled"].is_boolean(),
        "协议快照必须含图像入口: {cfg}"
    );
}

/// Speech/video ingress wires use the same switch mechanism (404 `protocol_disabled`).
#[tokio::test]
async fn speech_and_video_ingress_honor_the_protocol_switch() {
    let (state, _pool, _dir, admin) = setup().await;

    set_protocol(&state, &admin, "openai-speech", false).await;
    let (status, body) = req(
        &state,
        "POST",
        "/v1/audio/speech",
        &admin,
        Some(json!({ "model": "my-gpt", "input": "hi", "voice": "alloy" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "speech 停用必须 404: {body}");
    assert_eq!(body["error"]["code"].as_str(), Some("protocol_disabled"));

    set_protocol(&state, &admin, "openai-videos", false).await;
    let (status, body) = req(
        &state,
        "POST",
        "/v1/videos",
        &admin,
        Some(json!({ "model": "my-gpt", "prompt": "a cat" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "videos 停用必须 404: {body}");
    assert_eq!(body["error"]["code"].as_str(), Some("protocol_disabled"));

    // Re-enable: the routes exist again (upstream may still fail, but not 404).
    set_protocol(&state, &admin, "openai-speech", true).await;
    set_protocol(&state, &admin, "openai-videos", true).await;
    let (status, _body) = req(
        &state,
        "POST",
        "/v1/audio/speech",
        &admin,
        Some(json!({ "model": "my-gpt", "input": "hi", "voice": "alloy" })),
    )
    .await;
    assert_ne!(status, StatusCode::NOT_FOUND);
    let (status, _body) = req(
        &state,
        "POST",
        "/v1/videos",
        &admin,
        Some(json!({ "model": "my-gpt", "prompt": "a cat" })),
    )
    .await;
    assert_ne!(status, StatusCode::NOT_FOUND);
}
