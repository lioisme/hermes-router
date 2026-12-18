//! COPERNICIUM_V1 S06(G7-T3,令⑨):凭证自动备注三腿同律 —— 用户显式填了以
//! 用户为准;否则可用身份材料(铸造腿 = `identity_from_meta(meta)`,手贴/
//! 平台腿 = `account_key`);无材料回落腿缺省。OAuth 腿的判定逻辑 = 纯函数
//! 单元锁定(优先级表 + 空值防御 + 无身份信封判例);手贴/平台腿 =
//! HTTP 层集成;显式优先在三腿各自钉死。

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

async fn setup_custom() -> (
    AppState,
    sqlx::SqlitePool,
    tempfile::TempDir,
    String,
    String,
) {
    let (pool, dir) = setup_db().await;
    // 提交面 validate_secret 会真连上游目录(/models) ⇒ 夹具走 mock 上游。
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    let admin = users::register_auto(&pool, "g7l-admin", Some("g7l@x.com"), "h")
        .await
        .unwrap();
    let token = access_token(&state, &admin.id);
    let (status, body) = call(
        &state,
        "POST",
        "/api/v1/admin/provider-instances",
        &token,
        Some(json!({
            "display_name": "G7 Labels",
            "driver_name": "custom",
            "base_url": mock.base_url,
            "protocols": ["openai-completions"]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let uid = body["provider_instance"]["id"]
        .as_str()
        .expect("instance id is a uid string")
        .to_string();
    (state, pool, dir, token, uid)
}

fn label_of(body: &Value) -> String {
    body["provider_credential"]["label"]
        .as_str()
        .expect("label in response")
        .to_string()
}

/// 手贴腿(用户提交):无材料 = "credential";账密材料 = account_key;显式恒优先。
#[tokio::test]
async fn submit_label_three_tier() {
    let (state, _pool, _dir, admin, uid) = setup_custom().await;
    let uri = format!("/api/v1/provider-instances/{uid}/credentials");
    // ① 无任何材料 → 腿缺省
    let (status, body) = call(
        &state,
        "POST",
        &uri,
        &admin,
        Some(json!({ "api_key": "sk-no-label" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(label_of(&body), "credential", "{body}");
    // ② 账密材料可用 → account_key 作备注名(令⑨「本来就是用户名密码的方式」)
    let (status, body) = call(
        &state,
        "POST",
        &uri,
        &admin,
        Some(json!({ "api_key": "sk-with-account", "account_key": "alice@example.com" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(label_of(&body), "alice@example.com", "{body}");
    // ③ 用户显式填了以用户为准(即使 account_key 也在场)
    let (status, body) = call(
        &state,
        "POST",
        &uri,
        &admin,
        Some(json!({
            "api_key": "sk-explicit",
            "account_key": "alice@example.com",
            "label": "  我的生产 Key  "
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(label_of(&body), "我的生产 Key", "{body}");
}

/// 平台引导腿:同律,缺省 = "platform"。
#[tokio::test]
async fn platform_label_three_tier() {
    let (state, _pool, _dir, admin, uid) = setup_custom().await;
    let uri = format!("/api/v1/admin/provider-instances/{uid}/credentials");
    let (status, body) = call(
        &state,
        "POST",
        &uri,
        &admin,
        Some(json!({ "api_key": "sk-platform-no-label" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(label_of(&body), "platform", "{body}");
    let (status, body) = call(
        &state,
        "POST",
        &uri,
        &admin,
        Some(json!({ "api_key": "sk-platform-account", "account_key": "ops@corp.example" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(label_of(&body), "ops@corp.example", "{body}");
    let (status, body) = call(
        &state,
        "POST",
        &uri,
        &admin,
        Some(json!({ "api_key": "sk-platform-explicit", "label": "平台引导" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(label_of(&body), "平台引导", "{body}");
}

/// 铸造腿判定逻辑(纯函数单元锁):身份键优先级表 + 空白防御 +
/// 无身份信封判例(meta 仅 vendor/via ⇒ None ⇒ 回落展示名)。
#[test]
fn identity_from_meta_priority_is_locked() {
    use hermes_router_gateway::api::upstream_oauth::{
        identity_from_meta, resolve_credential_label,
    };
    // 优先级:email > user_id > userid > uid > username > nickname > display_name > phone
    assert_eq!(
        identity_from_meta(&json!({"email":"a@x.com","user_id":"u1","uid":"z9"})),
        Some("a@x.com")
    );
    assert_eq!(
        identity_from_meta(&json!({"user_id":"u1","userid":"c1"})),
        Some("u1")
    );
    assert_eq!(
        identity_from_meta(&json!({"userid":"c1","uid":"z9"})),
        Some("c1")
    );
    assert_eq!(
        identity_from_meta(&json!({"uid":"z9","username":"nm"})),
        Some("z9")
    );
    assert_eq!(
        identity_from_meta(&json!({"nickname":"昵称","display_name":"显示名","phone":"138"})),
        Some("昵称")
    );
    assert_eq!(
        identity_from_meta(&json!({"display_name":"显示名","phone":"138"})),
        Some("显示名")
    );
    assert_eq!(
        identity_from_meta(&json!({"phone":" 13800000000 "})),
        Some("13800000000")
    );
    // 空串/纯空白防御性跳键;非字符串值不取
    assert_eq!(
        identity_from_meta(&json!({"email":"  ","user_id":"u1"})),
        Some("u1")
    );
    assert_eq!(identity_from_meta(&json!({"uid":42})), None);
    // 无身份信封判例:交换信封无身份材料(TENNESSINE D8 后 meta 仅 vendor/via)
    assert_eq!(
        identity_from_meta(&json!({"vendor":"custom","via":"authorization_code"})),
        None
    );
    // 三腿同律封装:显式(含纯空白)> 身份 > 缺省
    assert_eq!(
        resolve_credential_label(Some("  显式  "), &json!({"uid":"z9"}), "fallback"),
        "显式"
    );
    assert_eq!(
        resolve_credential_label(Some("   "), &json!({"uid":"z9"}), "fallback"),
        "z9"
    );
    assert_eq!(
        resolve_credential_label(None, &json!({}), "fallback"),
        "fallback"
    );
}
