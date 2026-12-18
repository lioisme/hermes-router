//! UNUNENNIUM_V1 D8(WO-118 令④)验收:管理端凭证批量启停/删除。
//!
//! 端点 = `POST /admin/provider-credentials/batch`(契约镜像用户面 batch:
//! 闭集 action + 非空 + 去重 ≤ 500 + 计数);无属主谓词(管理员全域,
//! 平台引导行同面);set-based 单语句/单事务。测试载体独立成文(radon.rs
//! 在飞归属并行会话,零交集纪律)。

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

#[allow(dead_code)] // mock 需存活到用例结束(凭证创建走 catalog 验证腿)
async fn setup() -> (AppState, sqlx::SqlitePool, String, MockUpstream) {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    let admin = users::register_auto(&pool, "unn-admin", Some("unn@x.com"), "h")
        .await
        .unwrap();
    let token = access_token(&state, &admin.id);
    (state, pool, token, mock)
}

async fn create_platform_credential(
    state: &AppState,
    token: &str,
    instance_uid: &str,
    label: &str,
) -> String {
    let (status, body, _) = call(
        state,
        "POST",
        &format!("/api/v1/admin/provider-instances/{instance_uid}/credentials"),
        token,
        Some(json!({ "label": label, "api_key": format!("sk-{label}") })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    body["provider_credential"]["id"]
        .as_str()
        .expect("credential id is a uid string")
        .to_string()
}

#[tokio::test]
async fn admin_credential_batch_enable_disable_delete_and_guards() {
    let (state, pool, token, mock) = setup().await;
    let (status, body, _) = call(
        &state,
        "POST",
        "/api/v1/admin/provider-instances",
        &token,
        Some(json!({
            "display_name": "Unn Instance",
            "driver_name": "custom",
            "base_url": mock.base_url,
            "protocols": ["openai-completions"]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let instance_uid = body["provider_instance"]["id"]
        .as_str()
        .unwrap()
        .to_string();

    let crd_a = create_platform_credential(&state, &token, &instance_uid, "a").await;
    let crd_b = create_platform_credential(&state, &token, &instance_uid, "b").await;

    // 批量停用(含一个未知 uid ⇒ skipped 不存在项,requested 只计命中)
    let (status, body, _) = call(
        &state,
        "POST",
        "/api/v1/admin/provider-credentials/batch",
        &token,
        Some(json!({ "action": "disable", "ids": [crd_a, crd_b, "crd_no-such"] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["updated"], 2);
    assert_eq!(body["requested"], 2);
    // WO-121(迁移 153)后 is_active 单源住 channel_credentials —— 侧表裸列已 DROP,
    // 本查询随 schema 演进改判(S06 终验轮归因:非本批回归,WO-121 后首跑到此)。
    let actives: Vec<(i64,)> = sqlx::query_as(
        "SELECT cc.is_active FROM provider_credentials pc \
         JOIN channel_credentials cc ON cc.id = pc.channel_credential_id \
         WHERE pc.credential_uid IN (?, ?)",
    )
    .bind(&crd_a)
    .bind(&crd_b)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(actives, vec![(0,), (0,)]);

    // 批量启用
    let (status, body, _) = call(
        &state,
        "POST",
        "/api/v1/admin/provider-credentials/batch",
        &token,
        Some(json!({ "action": "enable", "ids": [crd_a, crd_b] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["updated"], 2);

    // 批量删除(密文行随删,FK CASCADE 清侧表)
    let (status, body, _) = call(
        &state,
        "POST",
        "/api/v1/admin/provider-credentials/batch",
        &token,
        Some(json!({ "action": "delete", "ids": [crd_a, crd_b] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["deleted"], 2);
    let left: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM provider_credentials WHERE credential_uid IN (?, ?)",
    )
    .bind(&crd_a)
    .bind(&crd_b)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(left, 0);

    // 负控:未知 action / 空 ids / 超限
    let (status, body, _) = call(
        &state,
        "POST",
        "/api/v1/admin/provider-credentials/batch",
        &token,
        Some(json!({ "action": "purge", "ids": [crd_a] })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "invalid_credential_batch");
    let (status, ..) = call(
        &state,
        "POST",
        "/api/v1/admin/provider-credentials/batch",
        &token,
        Some(json!({ "action": "enable", "ids": [] })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let big: Vec<String> = (0..501).map(|i| format!("crd_x{i}")).collect();
    let (status, ..) = call(
        &state,
        "POST",
        "/api/v1/admin/provider-credentials/batch",
        &token,
        Some(json!({ "action": "enable", "ids": big })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}
