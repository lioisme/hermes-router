//! OGANESSON_V1 T4.1(F3):实例出网代理加密落库 + 脱敏回显 + reveal。
//!
//! 判据:
//! 1. 创建/更新携带 `config.proxy_url` ⇒ 密文列落库(AAD 绑定实例行 id)、
//!    `config` 不再保留明文、DTO 只回显 `proxy_url_hint`(scheme://host:port);
//! 2. reveal 端点返回明文(无代理 = null);清除后密文/回显同步清空;
//! 3. 非法代理 URL 400 `proxy_url_invalid`。
mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::{build_app, db::users, AppState};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

async fn call(
    state: &AppState,
    method: &str,
    uri: &str,
    token: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut req = Request::builder().method(method).uri(uri);
    for (k, v) in bearer(token) {
        req = req.header(k.unwrap(), v);
    }
    let body = match body {
        Some(v) => {
            req = req.header("content-type", "application/json");
            Body::from(v.to_string())
        }
        None => Body::empty(),
    };
    let resp = build_app(state.clone())
        .oneshot(req.body(body).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn setup() -> (AppState, String) {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state_with_drivers(pool.clone(), cfg, drivers_by_name(&["openrouter"])).await;
    let admin = users::register_auto(&pool, "proxy-admin", Some("px@x.com"), "h")
        .await
        .unwrap();
    let token = access_token(&state, &admin.id);
    std::mem::forget(dir);
    (state, token)
}

#[tokio::test]
async fn proxy_url_is_sealed_masked_and_revealable() {
    let (state, token) = setup().await;
    let (status, body) = call(
        &state,
        "POST",
        "/api/v1/admin/provider-instances",
        &token,
        Some(json!({
            "display_name": "Proxy Test",
            "driver_name": "openrouter",
            "endpoints": [{ "base_url": "https://openrouter.example/v1" }],
            "config": { "proxy_url": "http://user:secret@proxy.example:8080" }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let inst = &body["provider_instance"];
    let uid = inst["id"].as_str().unwrap().to_string();
    assert_eq!(
        inst["proxy_url_hint"], "http://proxy.example:8080",
        "{body}"
    );
    assert_eq!(inst["has_proxy_url"], true);
    assert!(
        inst["config"].get("proxy_url").is_none(),
        "config 不得回显明文代理: {body}"
    );

    // 落库形态:密文列 + 脱敏 hint;config 无 proxy_url
    let (config, cipher, hint): (String, Vec<u8>, String) = sqlx::query_as(
        "SELECT config, proxy_url_cipher, proxy_url_hint FROM provider_instances WHERE instance_uid = ?",
    )
    .bind(&uid)
    .fetch_one(&state.platform.pool)
    .await
    .unwrap();
    assert!(!config.contains("proxy_url"), "{config}");
    assert_eq!(hint, "http://proxy.example:8080");
    let row_id: i64 =
        sqlx::query_scalar("SELECT id FROM provider_instances WHERE instance_uid = ?")
            .bind(&uid)
            .fetch_one(&state.platform.pool)
            .await
            .unwrap();
    let plain = hermes_router_platform::crypto::instance_proxy_secret::decrypt(
        &state.platform.config.channel_secret,
        row_id,
        &cipher,
    )
    .unwrap();
    assert_eq!(plain, "http://user:secret@proxy.example:8080");

    // reveal 返回明文
    let (status, body) = call(
        &state,
        "GET",
        &format!("/api/v1/admin/provider-instances/{uid}/proxy-url/reveal"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["proxy_url"], "http://user:secret@proxy.example:8080");

    // 更新为 vless 链接:密文/回显随动,config 仍无明文
    let (status, body) = call(
        &state,
        "PATCH",
        &format!("/api/v1/admin/provider-instances/{uid}"),
        &token,
        Some(json!({
            "config": { "proxy_url": "vless://11111111-2222-3333-4444-555555555555@edge.example:443?security=tls" }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["provider_instance"]["proxy_url_hint"],
        "vless://edge.example:443"
    );
    assert!(body["provider_instance"]["config"]
        .get("proxy_url")
        .is_none());

    // 清除:proxy_url: null ⇒ 密文与回显清空,reveal 返回 null
    let (status, body) = call(
        &state,
        "PATCH",
        &format!("/api/v1/admin/provider-instances/{uid}"),
        &token,
        Some(json!({ "config": { "proxy_url": null } })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["provider_instance"]["has_proxy_url"], false);
    assert_eq!(body["provider_instance"]["proxy_url_hint"], "");
    let (status, body) = call(
        &state,
        "GET",
        &format!("/api/v1/admin/provider-instances/{uid}/proxy-url/reveal"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body["proxy_url"].is_null(), "{body}");

    // 非法代理:显式 400(不写库)
    let (status, body) = call(
        &state,
        "PATCH",
        &format!("/api/v1/admin/provider-instances/{uid}"),
        &token,
        Some(json!({ "config": { "proxy_url": "ftp://proxy.example:21" } })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "proxy_url_invalid");
}
