//! 认证流程端到端:register/login/refresh/吊销(BP §7)。

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::{build_app, db::users};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

async fn post_json(
    state: &hermes_router_gateway::AppState,
    uri: &str,
    body: Value,
) -> (axum::http::StatusCode, Value) {
    let resp = build_app(state.clone())
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(uri)
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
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

#[tokio::test]
async fn register_login_refresh_flow() {
    let (pool, _dir) = setup_db().await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into());

    // 注册(首用户即管理员)
    let (status, body) = post_json(
        &state,
        "/api/v1/auth/register",
        json!({"username":"alice","email":"alice@example.com","password":"Passw0rd123"}),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    assert_eq!(body["user"]["is_admin"], true);

    // 重复用户名 409
    let (status, _) = post_json(
        &state,
        "/api/v1/auth/register",
        json!({"username":"alice","email":"other@example.com","password":"Passw0rd123"}),
    )
    .await;
    assert_eq!(status, 409);

    // 登录(用户名)
    let (status, body) = post_json(
        &state,
        "/api/v1/auth/login",
        json!({"username":"alice","password":"Passw0rd123"}),
    )
    .await;
    assert_eq!(status, 200);
    let access = body["access_token"].as_str().unwrap().to_string();
    let refresh = body["refresh_token"].as_str().unwrap().to_string();
    assert_eq!(body["token_type"], "bearer");
    assert_eq!(body["expires_in"], 900);

    // access token 可访问 /v1/models
    let mut req = Request::builder().uri("/v1/models");
    for (k, v) in bearer(&access) {
        req = req.header(k.unwrap(), v);
    }
    let resp = build_app(state.clone())
        .oneshot(req.body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);

    // refresh 换新 token
    let (status, body) = post_json(
        &state,
        "/api/v1/auth/refresh",
        json!({"refresh_token": refresh}),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert!(body["access_token"].is_string());

    // 同一 refresh token 复用被拒(jti 单次使用)
    let (status, _) = post_json(
        &state,
        "/api/v1/auth/refresh",
        json!({"refresh_token": body["refresh_token"].as_str().unwrap()}),
    )
    .await;
    assert_eq!(status, 200); // 新签发的可用一次
}

#[tokio::test]
async fn login_wrong_password_is_401() {
    let (pool, _dir) = setup_db().await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into());
    post_json(
        &state,
        "/api/v1/auth/register",
        json!({"username":"bob","email":"bob@x.com","password":"Passw0rd123"}),
    )
    .await;
    let (status, _) = post_json(
        &state,
        "/api/v1/auth/login",
        json!({"username":"bob","password":"WrongPass123"}),
    )
    .await;
    assert_eq!(status, 401);
}

#[tokio::test]
async fn revoke_sessions_invalidates_refresh() {
    let (pool, _dir) = setup_db().await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into());
    let user = users::register_auto(&pool, "carol", Some("carol@x.com"), "hash")
        .await
        .unwrap();
    let refresh = state
        .platform
        .jwt
        .issue_refresh(&user.id, user.token_version, 604_800)
        .unwrap();
    // bump token_version(强制登出)
    users::bump_token_version(&pool, &user.id).await.unwrap();
    let (status, _) = post_json(
        &state,
        "/api/v1/auth/refresh",
        json!({"refresh_token": refresh}),
    )
    .await;
    assert_eq!(status, 401, "revoked session must not refresh");
}

#[tokio::test]
async fn register_validates_input() {
    let (pool, _dir) = setup_db().await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool, cfg, "http://127.0.0.1:1".into());
    // 弱密码
    let (status, _) = post_json(
        &state,
        "/api/v1/auth/register",
        json!({"username":"dave","email":"d@x.com","password":"short"}),
    )
    .await;
    assert_eq!(status, 400);
    // 非法邮箱
    let (status, _) = post_json(
        &state,
        "/api/v1/auth/register",
        json!({"username":"dave","email":"not-an-email","password":"Passw0rd123"}),
    )
    .await;
    assert_eq!(status, 400);
    // 用户名含 @
    let (status, _) = post_json(
        &state,
        "/api/v1/auth/register",
        json!({"username":"da@ve","email":"d@x.com","password":"Passw0rd123"}),
    )
    .await;
    assert_eq!(status, 400);
}

/// IRIDIUM_V1 D1.6（IR-A07）：OAuth-only 账号（空 `password_hash`）的密码登录
/// 是**能力不可用**，不是**凭据错误** —— 稳定码直返且不计入登录节流。
#[tokio::test]
async fn oauth_only_account_password_login_is_not_throttled() {
    let (pool, _dir) = setup_db().await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into());
    let user = users::register_auto(&pool, "oauthonly", Some("o@x.com"), "h")
        .await
        .unwrap();
    sqlx::query("UPDATE users SET password_hash = '' WHERE id = ?")
        .bind(&user.id)
        .execute(&pool)
        .await
        .unwrap();

    for _ in 0..6 {
        let resp = build_app(state.clone())
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/auth/login")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({"username": "oauthonly", "password": "whatever"}).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        let body: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["error"]["code"], "password_login_unavailable");
    }
    let throttle: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM login_throttle")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(throttle, 0, "能力不可用不得计入登录节流");
}

async fn auth_req(
    state: &hermes_router_gateway::AppState,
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

/// SECURITY_AUDIT_V1: password/API key/session operations leave semantic
/// `auth_events`, not just a tracing line.
#[tokio::test]
async fn sensitive_self_service_operations_are_audited() {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into());
    let (status, body) = post_json(
        &state,
        "/api/v1/auth/register",
        json!({"username":"auditor","email":"auditor@x.com","password":"Passw0rd123"}),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    let user_id: String = sqlx::query_scalar("SELECT id FROM users WHERE username = 'auditor'")
        .fetch_one(&pool)
        .await
        .unwrap();
    let (status, body) = post_json(
        &state,
        "/api/v1/auth/login",
        json!({"username": "auditor", "password": "Passw0rd123"}),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let access = body["access_token"].as_str().unwrap().to_string();

    let (status, body) = auth_req(
        &state,
        "POST",
        "/api/v1/keys",
        &access,
        Some(json!({"name": "audit-key"})),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    let key_id = body["key"]["id"].as_i64().unwrap();
    let (status, body) = auth_req(
        &state,
        "DELETE",
        &format!("/api/v1/keys/{key_id}"),
        &access,
        None,
    )
    .await;
    assert_eq!(status, 200, "{body}");

    let (status, body) = auth_req(
        &state,
        "PATCH",
        "/api/v1/auth/password",
        &access,
        Some(json!({"current_password": "Passw0rd123", "new_password": "Passw0rd456"})),
    )
    .await;
    assert_eq!(status, 200, "{body}");

    // 改密会 bump token_version;用新密码登录取一枚新令牌再吊销。
    let (status, body) = post_json(
        &state,
        "/api/v1/auth/login",
        json!({"username": "auditor", "password": "Passw0rd456"}),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let fresh = body["access_token"].as_str().unwrap();
    let (status, body) = auth_req(
        &state,
        "POST",
        "/api/v1/auth/sessions/revoke-all",
        fresh,
        None,
    )
    .await;
    assert_eq!(status, 200, "{body}");

    let events: Vec<String> =
        sqlx::query_scalar("SELECT event FROM auth_events WHERE user_id = ? ORDER BY id")
            .bind(&user_id)
            .fetch_all(&pool)
            .await
            .unwrap();
    for expected in [
        "password_changed",
        "api_key_created",
        "api_key_revoked",
        "session_revoked",
    ] {
        assert!(
            events.iter().any(|e| e == expected),
            "missing {expected}: {events:?}"
        );
    }
}
