//! ACTINIUM_V1 D3/D4 验收:多 BaseURL 接入点池(第八十八次业主令⑤)。
//!
//! 判据(任务书 AC-18…AC-25 / AC-27):
//!  * AC-19 创建即按**驱动声明**种入多条内置接入点(`account_kind` 过滤生效);
//!  * AC-20 编辑保存后接入点条数不变(旧形态在此塌成 1 条 —— 本文件的回归靶);
//!  * AC-21 排序 = `priority` 全表重编号,读回序与提交序一致;
//!  * AC-22 护栏:重复地址 / 全停用 / 空集 / 锁定驱动内置行消失 = 显式拒绝;
//!  * AC-24 `base_url` 快照恒由启用集合派生,写面不收该字段(400 显式失败);
//!  * AC-27 用户面不下发 `config` / `base_url`(业主令⑥边界)。
//!
//! 全部走真 HTTP 面(与线上同路径),不假设内部实现。

mod common;

use axum::body::Body;
use axum::http::{HeaderMap, Request, StatusCode};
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
) -> (StatusCode, Value, HeaderMap) {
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
    let headers = resp.headers().clone();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        headers,
    )
}

async fn setup() -> (AppState, String) {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let cfg = test_config(&pool_path(&dir));
    // 驱动:custom(无内置声明)+ opencode 双门面(**有内置接入点声明**;
    // G2-T1 门面唯一注册后注册名闭集 = opencode-zen/go)+ deepseek(同前)
    let mut drivers = drivers_by_name(&["custom", "deepseek"]);
    drivers.extend(drivers_by_name(&["opencode-zen", "opencode-go"]));
    let state = build_state_with_drivers(pool.clone(), cfg, drivers).await;
    let admin = users::register_auto(&pool, "actinium-admin", Some("ac@x.com"), "h")
        .await
        .unwrap();
    let token = access_token(&state, &admin.id);
    // tempdir / mock 必须活到用例结束:泄漏到进程结束(集成测试进程短命)
    std::mem::forget(dir);
    std::mem::forget(mock);
    (state, token)
}

/// AC-19:声明驱动的内置接入点**多条**种入。
/// COPERNICIUM_V1 S03(G2-T1,令⑧)改判:基座 opencode 注册退役,go 档位由门面
/// `opencode-go` 固化(配置无 account_kind 键,腿组随门面身份)。
#[tokio::test]
async fn create_seeds_declared_builtin_endpoints() {
    let (state, token) = setup().await;
    let (status, body, _) = call(
        &state,
        "POST",
        "/api/v1/admin/provider-instances",
        &token,
        Some(json!({
            "display_name": "OpenCode Go",
            "driver_name": "opencode-go",
            "config": {}
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let endpoints = body["provider_instance"]["endpoints"]
        .as_array()
        .expect("响应必须内嵌接入点集合")
        .clone();
    assert!(
        endpoints.len() >= 2,
        "opencode go 账号类型应有 ≥2 条内置接入点,实得 {}",
        endpoints.len()
    );
    assert!(
        endpoints.iter().all(|e| e["built_in"] == json!(true)),
        "声明种入行必须标记 built_in"
    );
    let urls: Vec<&str> = endpoints
        .iter()
        .filter_map(|e| e["base_url"].as_str())
        .collect();
    assert!(
        urls.iter().all(|u| u.contains("/go")),
        "go 账号类型不得拿到 zen 腿: {urls:?}"
    );
    let priorities: Vec<i64> = endpoints
        .iter()
        .filter_map(|e| e["priority"].as_i64())
        .collect();
    let mut sorted = priorities.clone();
    sorted.sort_unstable();
    assert_eq!(priorities, sorted, "读回序必须 = 优先级序");
}

/// AC-20/AC-21/AC-24:整表替换后条数守恒、序 = 提交序、快照 = 首个启用行。
#[tokio::test]
async fn update_keeps_pool_size_and_order() {
    let (state, token) = setup().await;
    let (status, body, _) = call(
        &state,
        "POST",
        "/api/v1/admin/provider-instances",
        &token,
        Some(json!({
            "display_name": "Pool",
            "driver_name": "custom",
            "endpoints": [
                { "base_url": "https://a.example/v1" },
                { "base_url": "https://b.example/v1" },
                { "base_url": "https://c.example/v1", "is_active": false }
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let id = body["provider_instance"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(
        body["provider_instance"]["endpoints"]
            .as_array()
            .unwrap()
            .len(),
        3
    );

    let (status, body, _) = call(
        &state,
        "PATCH",
        &format!("/api/v1/admin/provider-instances/{id}"),
        &token,
        Some(json!({
            "endpoints": [
                { "base_url": "https://c.example/v1" },
                { "base_url": "https://b.example/v1" },
                { "base_url": "https://a.example/v1" }
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let endpoints = body["provider_instance"]["endpoints"].as_array().unwrap();
    assert_eq!(endpoints.len(), 3, "编辑不得塌缩接入点池");
    let order: Vec<&str> = endpoints
        .iter()
        .filter_map(|e| e["base_url"].as_str())
        .collect();
    assert_eq!(
        order,
        vec![
            "https://c.example/v1",
            "https://b.example/v1",
            "https://a.example/v1"
        ]
    );
    assert_eq!(
        body["provider_instance"]["base_url"],
        "https://c.example/v1"
    );
}

/// AC-22:重复地址 / 全停用 / 空集 / 非 http(s) 一律显式拒绝。
#[tokio::test]
async fn endpoint_guards_are_fail_closed() {
    let (state, token) = setup().await;
    let (status, body, _) = call(
        &state,
        "POST",
        "/api/v1/admin/provider-instances",
        &token,
        Some(json!({
            "display_name": "Guarded",
            "driver_name": "custom",
            "endpoints": [{ "base_url": "https://a.example/v1" }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let id = body["provider_instance"]["id"]
        .as_str()
        .unwrap()
        .to_string();

    let (status, body, _) = call(
        &state,
        "PATCH",
        &format!("/api/v1/admin/provider-instances/{id}"),
        &token,
        Some(json!({
            "endpoints": [
                { "base_url": "https://a.example/v1" },
                { "base_url": "https://a.example/v1" }
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "endpoints_conflict_base_url");

    let (status, body, _) = call(
        &state,
        "PATCH",
        &format!("/api/v1/admin/provider-instances/{id}"),
        &token,
        Some(json!({ "endpoints": [{ "base_url": "https://a.example/v1", "is_active": false }] })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], "builtin_endpoint_last_active");

    let (status, body, _) = call(
        &state,
        "PATCH",
        &format!("/api/v1/admin/provider-instances/{id}"),
        &token,
        Some(json!({ "endpoints": [] })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "instance_base_url_required");

    let (status, body, _) = call(
        &state,
        "PATCH",
        &format!("/api/v1/admin/provider-instances/{id}"),
        &token,
        Some(json!({ "endpoints": [{ "base_url": "ftp://a.example" }] })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "instance_base_url_required");
}

/// 没有默认基址声明的驱动在创建时必须显式提供 base_url(否则 422)。
#[tokio::test]
async fn provider_without_default_base_url_requires_base_url() {
    let (state, token) = setup().await;
    let (status, body, _) = call(
        &state,
        "POST",
        "/api/v1/admin/provider-instances",
        &token,
        Some(json!({ "display_name": "Custom Bare", "driver_name": "custom" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"]["code"], "instance_base_url_required");
}

/// AC-22(PROTACTINIUM_V1 D2 改判):内置行 = 种子数据 —— 整表替换可移除内置行
/// (持久意图),唯渠道级「≥1 启用」守卫仍生效。
#[tokio::test]
async fn builtin_rows_are_replaceable_seeds() {
    let (state, token) = setup().await;
    let (status, body, _) = call(
        &state,
        "POST",
        "/api/v1/admin/provider-instances",
        &token,
        Some(json!({ "display_name": "DeepSeek", "driver_name": "deepseek" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let id = body["provider_instance"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let declared = body["provider_instance"]["endpoints"]
        .as_array()
        .unwrap()
        .first()
        .unwrap()["base_url"]
        .as_str()
        .unwrap()
        .to_string();

    // 整表替换(内置行移除)= 管理员持久意图 ⇒ OK(原「内置行不得消失」护栏退役)
    let (status, body, _) = call(
        &state,
        "PATCH",
        &format!("/api/v1/admin/provider-instances/{id}"),
        &token,
        Some(json!({ "endpoints": [{ "base_url": "https://evil.example/v1" }] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["provider_instance"]["endpoints"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    // 渠道级「≥1 启用」守卫续存:全停被拒
    let (status, body, _) = call(
        &state,
        "PATCH",
        &format!("/api/v1/admin/provider-instances/{id}"),
        &token,
        Some(json!({
            "endpoints": [
                { "base_url": declared, "is_active": false },
                { "base_url": "https://mirror.example/v1", "is_active": false }
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], "builtin_endpoint_last_active");
}

/// AC-19 反向:驱动默认参数经 `GET /admin/provider-drivers` 下发(前端零字面量)。
#[tokio::test]
async fn driver_defaults_are_shipped() {
    let (state, token) = setup().await;
    let (status, body, _) = call(
        &state,
        "GET",
        "/api/v1/admin/provider-drivers",
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let drivers = body["drivers"].as_array().unwrap();
    let opencode = drivers
        .iter()
        .find(|d| d["name"] == json!("opencode-zen"))
        .expect("opencode-zen 门面必须在册(G2-T1 门面唯一注册)");
    assert!(
        opencode["defaults"]["endpoints"].as_array().unwrap().len() >= 2,
        "默认参数集必须随驱动下发"
    );
    assert!(!opencode["defaults"]["protocols"]
        .as_array()
        .unwrap()
        .is_empty());
    assert!(opencode["defaults"]["enabled"].is_boolean());
    let custom = drivers
        .iter()
        .find(|d| d["name"] == json!("custom"))
        .expect("custom 驱动必须在册");
    assert_eq!(custom["defaults"]["endpoints"], json!([]));
    assert!(!custom["defaults"]["protocols"]
        .as_array()
        .unwrap()
        .is_empty());
}

/// AC-27:用户面不得下发平台 `config` 与接入点地址(业主令⑥边界)。
#[tokio::test]
async fn user_view_hides_platform_config() {
    let (state, token) = setup().await;
    let (status, body, _) = call(
        &state,
        "POST",
        "/api/v1/admin/provider-instances",
        &token,
        Some(json!({
            "display_name": "Boundary",
            "driver_name": "opencode-go",
            "config": {},
            "endpoints": [{ "base_url": "https://cf.example/v1" }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");

    let (status, body, _) = call(&state, "GET", "/api/v1/provider-instances", &token, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let rows = body["provider_instances"].as_array().unwrap();
    assert!(!rows.is_empty());
    for row in rows {
        assert!(
            row.get("config").is_none(),
            "用户面不得下发平台 config: {row}"
        );
        assert!(
            row.get("base_url").is_none(),
            "用户面不得下发接入点地址: {row}"
        );
    }
}
