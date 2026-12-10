//! 失败按次计费回归：只有完整成功才收费。
//!
//! per_request 上游 4xx、未出站拒绝、per_token 失败均为零，且无生产收入。

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::{build_app, db, AppState};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

async fn req(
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

/// 种子:管理员 + 用户 + 渠道 + 平台模型(默认 per_token)。
async fn setup() -> (
    AppState,
    sqlx::SqlitePool,
    tempfile::TempDir,
    String,
    String,
) {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, String::new());
    let root = db::users::register_auto(&pool, "root", Some("root@x.com"), "hash")
        .await
        .unwrap();
    let admin = state.platform.jwt.issue_access(&root.id, 0, 900).unwrap();
    let alice = db::users::register_auto(&pool, "alice", None, "hash")
        .await
        .unwrap();
    // LUTETIUM_V2 D3(令①⑨):推理前有预授权冻结 ⇒ 用例用户须有余额
    // (断言的是「成本/计费」,不是余额;注资额见 `FIXTURE_FUNDING_MICROS`)
    fund_wallet(&pool, &alice.id, FIXTURE_FUNDING_MICROS).await;
    let user = state.platform.jwt.issue_access(&alice.id, 0, 900).unwrap();
    (state, pool, dir, admin, user)
}

/// 建一个 per_request 平台模型 + 一条 mock 上游腿,返回模型名。
async fn seed_per_request_model(
    state: &AppState,
    admin: &str,
    upstream: MockMode,
    price_per_request: f64,
) -> String {
    let mock = spawn_mock_upstream(upstream).await;
    // FERRUM_V1 D3(ADR-FR-03):创商面退役 —— 仓储层替身建连接(owner = 首用户)。
    let (status, channel) = retired_channel_create(
        &state.business.pool,
        json!({"name":"agnes","user_agent":"test-runner/1.0",
                "vendor_config":{"protocols":["openai-completions"]},"base_url":mock.base_url}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{channel}");
    let channel_id = unw(&channel, "channel")["id"].as_i64().unwrap();

    let (status, body) = req(
        state,
        "POST",
        "/api/v1/admin/physical-models",
        admin,
        Some(json!({"channel_id": channel_id, "vendor_model_id":"mock-a"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let pm_id = unw(&body, "physical_model")["id"]
        .as_str()
        .unwrap()
        .to_string(); // DUBNIUM D4:id = 专业 ID

    let (status, body) = req(
        state,
        "POST",
        "/api/v1/admin/virtual-models",
        admin,
        Some(json!({"name":"fixed-call","pricing_mode":"per_request",
                    "price_per_request": price_per_request})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let vm = unw(&body, "virtual_model");
    let vm_id = vm["id"].as_i64().unwrap();
    let name = vm["name"].as_str().unwrap().to_string();

    let (status, body) = req(
        state,
        "POST",
        &format!("/api/v1/admin/virtual-models/{vm_id}/routes"),
        admin,
        Some(json!({"physical_model_uid": pm_id, "weight": 100, "priority": 0})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    name
}

// FLEROVIUM:失败行金额 = 折后应结额 quote(定价事实;实付在钱包域)
async fn last_error_cost(state: &AppState, user: &str) -> f64 {
    state.business.reporter.flush().await.unwrap();
    // UNHEXHEXIUM_V1 W7:明细默认只含有效调用;失败排查须显式 status=error
    // (口径自动切全量,请求侧预期失败行可见)。
    let (_, logs) = req(state, "GET", "/api/v1/usage/logs?status=error", user, None).await;
    let rows = logs["data"].as_array().expect("logs array");
    let row = rows.first().expect("至少一条失败日志");
    assert_eq!(row["status"].as_str(), Some("error"), "必须是真实失败行");
    row["quote"].as_f64().expect("失败金额必须显式存在")
}

#[tokio::test]
async fn per_request_upstream_400_is_free() {
    let (state, pool, _dir, admin, user) = setup().await;
    // 真实出站的上游 400 仍是失败，不收按次费。
    let name = seed_per_request_model(&state, &admin, MockMode::SlowClient400, 1.25).await;
    let (status, _) = req(
        &state,
        "POST",
        "/v1/chat/completions",
        &user,
        Some(json!({"model": name, "messages":[{"role":"user","content":"hi"}]})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let cost = last_error_cost(&state, &user).await;
    assert_eq!(cost, 0.0, "上游 4xx 失败不得收按次费");
    let rows: Vec<(i64, i64, Option<i64>)> =
        sqlx::query_as("SELECT status, quote_micros, upstream_status FROM call_logs")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(rows.len(), 2, "消费与实际出站生产各一行");
    for row in rows {
        assert_eq!(row, (0, 0, Some(400)));
    }
    let charged: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM wallet_transactions WHERE kind IN ('usage', 'producer_income')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(charged, 0, "失败不得产生扣款或收入");
}

#[tokio::test]
async fn platform_rejection_before_upstream_is_free() {
    let (state, _pool, _dir, admin, user) = setup().await;
    let _name = seed_per_request_model(&state, &admin, MockMode::Ok, 2.0).await;
    // 不存在的模型 = 未出站平台/客户端拒绝 ⇒ 0
    let (status, _) = req(
        &state,
        "POST",
        "/v1/chat/completions",
        &user,
        Some(json!({"model":"no-such","messages":[{"role":"user","content":"hi"}]})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let cost = last_error_cost(&state, &user).await;
    assert_eq!(cost, 0.0, "未出站失败不计费");
}

#[tokio::test]
async fn per_token_failure_is_free() {
    let (state, _pool, _dir, _admin, user) = setup().await;
    // 未出站平台拒绝(无模型):per_token 与 per_request 同尺 = 0
    let (status, _) = req(
        &state,
        "POST",
        "/v1/chat/completions",
        &user,
        Some(json!({"model":"no-such","messages":[{"role":"user","content":"hi"}]})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let cost = last_error_cost(&state, &user).await;
    assert_eq!(cost, 0.0, "平台拒绝与未出站失败恒 0");
}
