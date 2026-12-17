//! COPERNICIUM_V1 S02 → **UNBIQUADIUM_V1 D5(WO-122 令④)改判两源**验收:
//! 官网 = 驱动类 Base URL 底座参数(实例 `config.website` > manifest 内置),
//! 一键跳官网创建凭证的数据源随管理/用户两面实例 DTO `website` 下发。
//! 退役面锁存:管理端覆写注册表(`PUT /admin/provider-drivers/websites` +
//! settings KV `driver_website_<name>`)随业主令④「实现完全理解错位」拆除,
//! 端点须 404;`website` 形态校验(http(s):// + ≤512,拒 `javascript:`)保留
//! 于 validate_config 共享保留键,错误码 `driver_website_invalid` 沿用。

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
    req = req.header("authorization", format!("Bearer {token}"));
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

async fn setup() -> (
    AppState,
    sqlx::SqlitePool,
    tempfile::TempDir,
    String,
    String,
) {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, String::new()).await;
    let admin = users::register_auto(&pool, "cn-admin", Some("cn@x.com"), "h")
        .await
        .unwrap();
    let user = users::register_auto(&pool, "cn-user", None, "h")
        .await
        .unwrap();
    let admin_token = access_token(&state, &admin.id);
    let user_token = access_token(&state, &user.id);
    (state, pool, dir, admin_token, user_token)
}

/// 退役面:覆写注册表端点 404(路由已拆;settings KV 原语同步拆除)。
#[tokio::test]
async fn driver_websites_registry_endpoint_retired() {
    let (state, _pool, _dir, admin, _user) = setup().await;
    let (status, _) = call(
        &state,
        "PATCH",
        "/api/v1/admin/provider-drivers/websites",
        &admin,
        Some(json!({ "websites": { "custom": "https://example.com" } })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// 两源落地:实例 config.website 写入/回读 + 管理 DTO 生效值;未声明键仍拒。
#[tokio::test]
async fn instance_website_two_tier_roundtrip() {
    let (state, _pool, _dir, admin, _user) = setup().await;
    let (status, body) = call(
        &state,
        "POST",
        "/api/v1/admin/provider-instances",
        &admin,
        Some(json!({
            "display_name": "CN Site Instance",
            "driver_name": "custom",
            "base_url": "https://upstream.example/v1",
            "protocols": ["openai-completions"],
            "config": { "website": "https://my-upstream.example" }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let id = body["provider_instance"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let (status, body) = call(
        &state,
        "GET",
        &format!("/api/v1/admin/provider-instances/{id}"),
        &admin,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let inst = &body["provider_instance"];
    assert_eq!(
        inst["config"]["website"], "https://my-upstream.example",
        "{inst}"
    );
    // 生效值 = 解析单源(实例覆盖 > manifest 内置;custom 内置 None ⇒ 实例值)
    assert_eq!(inst["website"], "https://my-upstream.example", "{inst}");
    // 未声明键仍拒(白名单面未放宽)
    let (status, body) = call(
        &state,
        "PATCH",
        &format!("/api/v1/admin/provider-instances/{id}"),
        &admin,
        Some(json!({ "config": { "bogus_key": "x" } })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
}

/// 形态校验:非 http(s)/超长/伪协议一律 400 `driver_website_invalid`
/// (值进凭证面外链 href,javascript: 必须拒 = 防 XSS)。
#[tokio::test]
async fn instance_website_shape_rejected() {
    let (state, _pool, _dir, admin, _user) = setup().await;
    for bad in ["ftp://nope.example", "notaurl", "javascript:alert(1)"] {
        let (status, body) = call(
            &state,
            "POST",
            "/api/v1/admin/provider-instances",
            &admin,
            Some(json!({
                "display_name": "Bad Site",
                "driver_name": "custom",
                "base_url": "https://upstream.example/v1",
                "protocols": ["openai-completions"],
                "config": { "website": bad }
            })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}: {body}");
        assert_eq!(
            body["error"]["code"], "driver_website_invalid",
            "{bad}: {body}"
        );
    }
    let long = format!("https://a.example/{}", "x".repeat(600));
    let (status, body) = call(
        &state,
        "POST",
        "/api/v1/admin/provider-instances",
        &admin,
        Some(json!({
            "display_name": "Bad Site",
            "driver_name": "custom",
            "base_url": "https://upstream.example/v1",
            "protocols": ["openai-completions"],
            "config": { "website": long }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "driver_website_invalid", "{body}");
}

/// 两源优先级单元断言(改判后 = 实例 config > manifest 内置;空值防御性跳层)。
#[test]
fn resolve_driver_website_priority_is_locked() {
    use hermes_router_gateway::api::provider_instances::resolve_driver_website as resolve;
    let cfg_with_website = json!({ "website": "https://instance.example" });
    let cfg_other = json!({ "region": "cn" });
    // ① 实例 config.website 优先(非空即生效;零厂商名感知)
    assert_eq!(
        resolve(Some("https://builtin"), &cfg_with_website).as_deref(),
        Some("https://instance.example")
    );
    // ② 无实例键 → manifest 内置
    assert_eq!(
        resolve(Some("https://builtin"), &cfg_other).as_deref(),
        Some("https://builtin")
    );
    // ③ 双空 → None;空串/空白实例值防御性跳层(回落内置)
    assert_eq!(resolve(None, &cfg_other), None);
    assert_eq!(
        resolve(Some("https://builtin"), &json!({ "website": "   " })).as_deref(),
        Some("https://builtin")
    );
    assert_eq!(resolve(None, &json!({ "website": "  " })), None);
}
