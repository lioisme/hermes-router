//! OGANESSON_V1 T3.5:提供商实例 `credential_policy` 与凭证调度三字段管理面。
mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::db::provider_credentials::{self, ProviderCredentialInsert};
use hermes_router_gateway::db::provider_instances;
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

async fn setup() -> (AppState, String, String) {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state_with_drivers(pool.clone(), cfg, drivers_by_name(&["openrouter"])).await;
    let admin = users::register_auto(&pool, "sched-admin", Some("sd@x.com"), "h")
        .await
        .unwrap();
    let token = access_token(&state, &admin.id);
    std::mem::forget(dir);
    (state, token, admin.id)
}

#[tokio::test]
async fn instance_policy_and_credential_scheduling_roundtrip() {
    let (state, token, admin_id) = setup().await;
    let (status, body) = call(
        &state,
        "POST",
        "/api/v1/admin/provider-instances",
        &token,
        Some(json!({
            "display_name": "Sched Test",
            "driver_name": "openrouter",
            "endpoints": [{ "base_url": "https://openrouter.example/v1" }],
            "config": {}
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let uid = body["provider_instance"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(body["provider_instance"]["credential_policy"], "rotate");

    // 渠道凭证策略:合法更新 + 非法值 400 invalid_policy_kind
    let (status, body) = call(
        &state,
        "PATCH",
        &format!("/api/v1/admin/provider-instances/{uid}"),
        &token,
        Some(json!({ "credential_policy": "weighted" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["provider_instance"]["credential_policy"], "weighted");
    let (status, body) = call(
        &state,
        "PATCH",
        &format!("/api/v1/admin/provider-instances/{uid}"),
        &token,
        Some(json!({ "credential_policy": "bogus" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "invalid_policy_kind");

    // 直接落一条平台凭证行(默认调度 0/1/0),避开驱动外呼校验;后续全走管理面。
    let instance = provider_instances::find_by_uid(&state.platform.pool, &uid)
        .await
        .unwrap()
        .unwrap();
    let master = state.platform.config.channel_secret.clone();
    let row = provider_credentials::create(
        &state.platform.pool,
        &ProviderCredentialInsert {
            instance_id: instance.id,
            channel_id: instance.channel_id,
            submitter_user_id: &admin_id,
            label: "sched-cred",
            auth_method: "api_key",
            visibility: "public",
            account_key: None,
            secret: "sk-sched-123",
            oauth_provider_id: None,
            refresh_secret: None,
            expires_at: None,
            oauth_meta: "{}",
            validated_at: None,
            master_secret: &master,
        },
    )
    .await
    .unwrap();
    let cred_uid = row.credential_uid;
    let (status, body) = call(
        &state,
        "GET",
        &format!("/api/v1/admin/provider-instances/{uid}/credentials"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let rows = body["provider_credentials"].as_array().unwrap();
    let row = rows.iter().find(|r| r["id"] == cred_uid.as_str()).unwrap();
    assert_eq!(row["priority"], 0);
    assert_eq!(row["weight"], 1);
    assert_eq!(row["position"], 0);

    let (status, body) = call(
        &state,
        "PATCH",
        &format!("/api/v1/admin/provider-credentials/{cred_uid}"),
        &token,
        Some(json!({ "priority": 5, "weight": 7, "position": 2 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let c = &body["provider_credential"];
    assert_eq!(c["priority"], 5);
    assert_eq!(c["weight"], 7);
    assert_eq!(c["position"], 2);

    // 列表回读三字段持久化
    let (status, body) = call(
        &state,
        "GET",
        &format!("/api/v1/admin/provider-instances/{uid}/credentials"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let row = body["provider_credentials"]
        .as_array()
        .or_else(|| body["credentials"].as_array())
        .and_then(|rows| rows.iter().find(|r| r["id"] == cred_uid.as_str()))
        .unwrap_or_else(|| panic!("credential row missing: {body}"));
    assert_eq!(row["priority"], 5);
    assert_eq!(row["weight"], 7);
    assert_eq!(row["position"], 2);

    // 负权重:显式 400 invalid_credential_weight(不写库)
    let (status, body) = call(
        &state,
        "PATCH",
        &format!("/api/v1/admin/provider-credentials/{cred_uid}"),
        &token,
        Some(json!({ "weight": -1 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "invalid_credential_weight");
}
