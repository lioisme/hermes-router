//! 15D D09 验收:管理员与测试人员身份正交(V-D9)。
//!
//! 行为级判据:
//! * 初始管理员可被(自己或他人管理员)设为测试人员 —— `is_tester` 是可逆
//!   能力位,不属于「初始管理员不可变资料」保护面;
//! * 仍受保护的字段:username/email/email_verified 对初始管理员 400
//!   `cannot_modify_initial_admin`;
//! * 管理建户支持复合身份(`is_admin + is_tester` 同置);
//! * 测试档模型门禁与身份正交:`is_admin=1 ∧ is_tester=0` 调 test 档 →
//!   403 `model_test_only`;`is_tester=1` 放行(目录可见)。

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::{build_app, db, AppState};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

async fn admin_req(
    state: &AppState,
    method: &str,
    uri: &str,
    token: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    builder = builder.header("authorization", format!("Bearer {token}"));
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

/// 种子:root = 首注册初始管理员(is_admin=1 + is_initial_admin=1)。
/// 目录可见性判据 = 「活跃 ∧ 有可服务腿」,故同批种一条渠道 + 上游模型 +
/// 路由腿(与 admin.rs 装配链同形),保证测试档模型可出现在目录。
async fn setup() -> (AppState, sqlx::SqlitePool, tempfile::TempDir, String) {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, String::new());
    // FERRUM_V1 D3(ADR-FR-03):vendor 名表退役 —— 夹具不再需要驱动目录同步。
    let user = db::users::register_auto(&pool, "root", Some("root@x.com"), "hash")
        .await
        .unwrap();
    let token = state.platform.jwt.issue_access(&user.id, 0, 900).unwrap();
    (state, pool, dir, token)
}

/// 种一条可服务腿:渠道(custom,mock 上游)→ 上游模型 mock-a → 平台模型路由。
async fn seed_routable_test_model(state: &AppState, token: &str, name: &str) -> (i64, String) {
    let upstream = spawn_mock_upstream(MockMode::Ok).await;
    let (status, body) = retired_channel_create(&state.business.pool, json!({"owner_username":"root","name":"agnes","vendor":"custom","user_agent":"test-runner/1.0","vendor_config":{"protocols":["openai-completions"]},"base_url":upstream.base_url})).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let channel = unw(&body, "channel");
    let channel_id = channel["id"].as_i64().unwrap();

    let (status, body) = admin_req(
        state,
        "POST",
        "/api/v1/admin/physical-models",
        token,
        Some(json!({"channel_id": channel_id, "vendor_model_id":"mock-a"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let pm = unw(&body, "physical_model");
    let pm_uid = pm["id"].as_str().unwrap().to_string(); // DUBNIUM D4:id = 专业 ID

    let (status, body) = admin_req(
        state,
        "POST",
        "/api/v1/admin/virtual-models",
        token,
        Some(json!({"name": name, "model_tier": "test"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let vm = unw(&body, "virtual_model");
    let vm_id = vm["id"].as_i64().unwrap();
    assert_eq!(vm["model_tier"], "test");

    let (status, body) = admin_req(
        state,
        "POST",
        &format!("/api/v1/admin/virtual-models/{vm_id}/routes"),
        token,
        Some(json!({"physical_model_uid": pm_uid, "weight": 100, "priority": 0})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    (vm_id, vm["name"].as_str().unwrap().to_string())
}

#[tokio::test]
async fn initial_admin_can_become_tester_and_call_test_models() {
    let (state, pool, _dir, token) = setup().await;
    let root = db::users::find_by_username(&pool, "root")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(root.is_initial_admin, 1);

    // 初始管理员可以被设为测试人员(自我修改能力位)
    let (status, body) = admin_req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/users/{}", root.id),
        &token,
        Some(json!({"is_tester": true})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["user"]["is_tester"], true, "{body}");

    // 受保护资料字段对初始管理员依旧免疫
    let (status, body) = admin_req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/users/{}", root.id),
        &token,
        Some(json!({"username": "renamed"})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        body["error"]["code"], "cannot_modify_initial_admin",
        "{body}"
    );

    // 测试档模型:可服务 ⇒ 目录可见
    let (vm_id, test_name) = seed_routable_test_model(&state, &token, "probe-x").await;
    let (_, catalog) = admin_req(&state, "GET", "/api/v1/catalog/models", &token, None).await;
    assert_eq!(catalog["object"], "list");
    let names: Vec<&str> = catalog["data"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|r| r["name"].as_str())
        .collect();
    assert!(
        names.contains(&test_name.as_str()),
        "测试人员目录必须含测试档模型: {names:?}"
    );

    // 管理员身份不豁免测试门:撤销测试位后 catalog 不再出现该模型
    let (status, body) = admin_req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/users/{}", root.id),
        &token,
        Some(json!({"is_tester": false})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["user"]["is_tester"], false);
    let (_, catalog) = admin_req(&state, "GET", "/api/v1/catalog/models", &token, None).await;
    let names: Vec<&str> = catalog["data"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|r| r["name"].as_str())
        .collect();
    assert!(
        !names.contains(&test_name.as_str()),
        "非测试人员目录必须隐藏测试档模型: {names:?}"
    );
    let _ = vm_id;
}

/// **YTTERBIUM_V1 D2(业主令②)改判**:旧名 `admin_create_user_supports_composite_identity`
/// 断言「建户可复合 管理员+测试人员」。令② 后 `is_admin` 不再是可携带字段 ⇒
/// 建户恒普通用户,唯一仍可复合的是 `is_tester`;`is_admin:true` 被 serde 忽略。
#[tokio::test]
async fn admin_create_user_supports_tester_identity_without_admin() {
    let (state, pool, _dir, token) = setup().await;
    let (status, body) = admin_req(
        &state,
        "POST",
        "/api/v1/admin/users",
        &token,
        Some(json!({
            "username": "deputy",
            "password": "Abcd1234",
            "is_admin": true,
            "is_tester": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let user = unw(&body, "user");
    assert_eq!(user["is_admin"], false, "令②:建户恒非管理员(字段已删)");
    assert_eq!(user["is_tester"], true, "is_tester 与正交身份仍可复合");
    assert_eq!(user["is_initial_admin"], false, "建户恒非初始管理员");

    let row = db::users::find_by_username(&pool, "deputy")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.is_admin, 0, "令②:落库 is_admin 恒 0(非首用户)");
    assert_eq!(row.is_tester, 1);
}

/// 15D D01(V-D01):平台模型全用户访问 + 测试档仅测试人员 —— 调用面验收。
/// 普通用户(非管理员非测试人员):test 档 403 `model_test_only`(隐藏即不可调);
/// 设为测试人员后同键放行(mock 上游 200)。
#[tokio::test]
async fn non_tester_gets_403_on_test_tier_and_tester_passes() {
    let (state, pool, _dir, admin_token) = setup().await;
    let (_, test_name) = seed_routable_test_model(&state, &admin_token, "gated-x").await;

    // 普通用户(alice,非管理员)
    let alice = db::users::register_auto(&pool, "alice", None, "hash")
        .await
        .unwrap();
    let alice_token = state.platform.jwt.issue_access(&alice.id, 0, 900).unwrap();

    let (status, body) = admin_req(
        &state,
        "POST",
        "/v1/chat/completions",
        &alice_token,
        Some(json!({"model": test_name, "messages":[{"role":"user","content":"hi"}]})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"]["code"], "model_test_only", "{body}");

    // 管理员把 alice 设为测试人员 ⇒ 同键放行(直达 mock 上游)
    let (status, body) = admin_req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/users/{}", alice.id),
        &admin_token,
        Some(json!({"is_tester": true})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, body) = admin_req(
        &state,
        "POST",
        "/v1/chat/completions",
        &alice_token,
        Some(json!({"model": test_name, "messages":[{"role":"user","content":"hi"}]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["model"], test_name, "{body}");
}
