//! HARMONY_V1 D9 定向测试:auth 面 per-IP 节流 + 错误信封 type 分类 +
//! last_login 快照兑现。
//!
//! * 节流:`auth_rate_limit_rpm` 阈值内放行、超限 429 `rate_limit_exceeded`
//!   + Retry-After;0 = 不限(测试面缺省值,见 common::setup_db)。
//! * 信封 type:401 → `authentication_error`、429 → `rate_limit_error`
//!   (F28:不再恒 `invalid_request_error`)。
//! * last_login:注册/登录成功后 /auth/me 回传 `last_login_at`/`last_login_ip`。

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::{build_app, AppState};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

/// 发送请求并返回(状态码, 全部响应头, JSON 体)。
async fn send(
    state: &AppState,
    method: &str,
    path: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Vec<(String, String)>, Value) {
    let mut builder = Request::builder().method(method).uri(path);
    if let Some(t) = token {
        builder = builder.header("authorization", format!("Bearer {t}"));
    }
    let resp = build_app(state.clone())
        .oneshot(
            builder
                .header("content-type", "application/json")
                .body(Body::from(body.map(|v| v.to_string()).unwrap_or_default()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = resp.status();
    let headers: Vec<(String, String)> = resp
        .headers()
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_str().unwrap_or_default().to_string()))
        .collect();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        headers,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn set_rpm(pool: &sqlx::SqlitePool, value: i64) {
    sqlx::query(
        "INSERT INTO system_settings(key, value, updated_at) VALUES ('auth_rate_limit_rpm', ?, 'test') \
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
    )
    .bind(value.to_string())
    .execute(pool)
    .await
    .unwrap();
}

/// 测试装配:临时库(节流缺省关,见 common::setup_db)+ 网关全路由。
async fn setup_db_state() -> (AppState, sqlx::SqlitePool, tempfile::TempDir) {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, String::new()).await;
    (state, pool, dir)
}

#[tokio::test]
async fn auth_rate_limit_blocks_with_retry_after_then_unlimited_at_zero() {
    let (state, pool, _dir) = setup_db_state().await;
    set_rpm(&pool, 3).await;
    // 前 3 次:放行(register 429 之外的任何状态都算「未被节流」)
    for i in 0..3 {
        let (status, _, body) = send(
            &state,
            "POST",
            "/api/v1/auth/register",
            None,
            Some(json!({
                "username": format!("user{i}"),
                "email": format!("user{i}@x.com"),
                "password": "Passw0rd8"
            })),
        )
        .await;
        assert_ne!(
            status,
            StatusCode::TOO_MANY_REQUESTS,
            "第 {i} 次不应被节流: {body}"
        );
    }
    // 第 4 次:429 + Retry-After + code/type 双正确(F26 + F28)
    let (status, headers, body) = send(
        &state,
        "POST",
        "/api/v1/auth/register",
        None,
        Some(json!({
            "username": "userX",
            "email": "userX@x.com",
            "password": "Passw0rd8"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(body["error"]["code"], json!("rate_limit_exceeded"));
    assert_eq!(body["error"]["type"], json!("rate_limit_error"));
    let retry_after = headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("retry-after"))
        .map(|(_, v)| v.clone());
    let wait: u64 = retry_after
        .expect("429 must carry Retry-After")
        .parse()
        .unwrap();
    assert!((1..=60).contains(&wait), "Retry-After ∈ [1,60], got {wait}");
    // STACK_V1 S3.1:X-RateLimit-Limit/Remaining/Reset(P3 行业约定)
    let header = |name: &str| {
        headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.clone())
    };
    assert_eq!(
        header("x-ratelimit-limit").as_deref(),
        Some("3"),
        "Limit = 本窗生效限额"
    );
    assert_eq!(header("x-ratelimit-remaining").as_deref(), Some("0"));
    let reset: i64 = header("x-ratelimit-reset")
        .expect("429 must carry X-RateLimit-Reset")
        .parse()
        .unwrap();
    assert!(
        reset >= hermes_core_primitives::time::now_epoch(),
        "Reset = 出窗 epoch 下界, got {reset}"
    );
    // 阈值置 0 = 不限 → 立即恢复放行
    set_rpm(&pool, 0).await;
    let (status, _, _) = send(
        &state,
        "POST",
        "/api/v1/auth/register",
        None,
        Some(json!({
            "username": "userY",
            "email": "userY@x.com",
            "password": "Passw0rd8"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "0 = 不限,须立即恢复");
}

#[tokio::test]
async fn auth_error_envelope_type_is_status_classified() {
    let (state, _pool, _dir) = setup_db_state().await;
    let (status, _, body) = send(
        &state,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({"username": "ghost", "password": "WrongPass1"})),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"]["type"], json!("authentication_error"));
    assert_eq!(body["error"]["code"], json!("invalid_credentials"));
}

#[tokio::test]
async fn last_login_snapshot_exposed_via_me() {
    let (state, _pool, _dir) = setup_db_state().await;
    let (status, _, body) = send(
        &state,
        "POST",
        "/api/v1/auth/register",
        None,
        Some(json!({
            "username": "harvey",
            "email": "harvey@x.com",
            "password": "Passw0rd8"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    // 注册响应 = RETURNING 写前快照(touch_login_snapshot 在落库后执行),
    // 故此处仅断言字段已在契约面;权威断言以 /auth/me 重读为准
    assert!(
        body["user"].get("last_login_at").is_some(),
        "last_login_at 须在用户契约面: {}",
        body["user"]
    );
    // 登录换 token → /auth/me 回传快照(HARMONY_V1 D9 兑现)
    let (status, _, body) = send(
        &state,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({"username": "harvey", "password": "Passw0rd8"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let access = body["access_token"].as_str().unwrap().to_string();
    let (status, _, me) = send(&state, "GET", "/api/v1/auth/me", Some(&access), None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        me["user"]["last_login_at"].is_string(),
        "me.last_login_at: {me}"
    );
    assert!(
        me["user"]["last_login_ip"]
            .as_str()
            .map(str::len)
            .unwrap_or(0)
            > 0,
        "me.last_login_ip: {me}"
    );
}
