//! HARDEN_V1 专项测试(任务文档 §6 测试矩阵"新增"行):
//! T1.5/T1.6 渠道自定义 UA 贯通、T2.1 删除引用保护 409(call_logs)、
//! T2.2 渠道创建原子性、T3.1 限流收敛语义、T3.2 refresh 稳定错误码、
//! D1-D4 覆盖缺口(drivers/registry、channels 列表/单查、virtual-models 列表、
//! /metrics、refresh 重放拒绝 HTTP 层、409 稳定 code)。

#![allow(unused_variables, dead_code, unused_imports)]

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::db;
use hermes_router_gateway::usage::SqliteAttributionExistence;
use hermes_router_gateway::{build_app, AppState};
use hermes_router_usage_sqlite::call_logs;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use sqlx::SqlitePool;
use std::sync::Arc;
use tower::ServiceExt;

// ─── 请求助手 ────────────────────────────────────────────────────────────────

async fn req(
    state: &AppState,
    method: &str,
    uri: &str,
    token: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut b = Request::builder().method(method).uri(uri);
    for (k, v) in bearer(token) {
        b = b.header(k.unwrap(), v);
    }
    b = b.header("content-type", "application/json");
    let resp = build_app(state.clone())
        .oneshot(
            b.body(Body::from(body.unwrap_or(Value::Null).to_string()))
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

async fn get(state: &AppState, uri: &str, token: &str) -> (StatusCode, Value) {
    req(state, "GET", uri, token, None).await
}

async fn del(state: &AppState, uri: &str, token: &str) -> (StatusCode, Value) {
    req(state, "DELETE", uri, token, None).await
}

async fn post_auth(state: &AppState, uri: &str, body: Value) -> (StatusCode, Value) {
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

async fn chat(state: &AppState, token: &str, body: Value) -> axum::response::Response {
    let mut r = Request::builder()
        .method("POST")
        .uri("/v1/chat/completions")
        .header("content-type", "application/json");
    for (k, v) in bearer(token) {
        r = r.header(k.unwrap(), v);
    }
    build_app(state.clone())
        .oneshot(r.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap()
}

async fn resp_json(resp: axum::response::Response) -> Value {
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap_or(Value::Null)
}

/// 构造带 client 级默认 UA 的驱动(模拟 bootstrap 的 hermes-router-gateway/{version}),
/// 用于断言"渠道 UA 替换默认 / 空 UA 回退默认"的精确语义。
async fn state_with_bootstrap_ua(
    pool: SqlitePool,
    cfg: hermes_router_gateway::config::Config,
) -> AppState {
    let client = reqwest::Client::builder()
        .user_agent("hermes-router-gateway/test")
        .build()
        .unwrap();
    build_state_with_drivers(
        pool,
        cfg,
        vec![driver_by_name_with_client("custom", client)],
    )
    .await
}

// ─── T1.5/T1.6:渠道自定义 UA ─────────────────────────────────────────────────

/// 渠道设置自定义 UA → chat 调用 → mock 上游收到**替换后**的自定义 UA。
#[tokio::test]
async fn channel_custom_user_agent_reaches_upstream() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = state_with_bootstrap_ua(pool, cfg).await;

    sqlx::query("UPDATE channels SET user_agent = ?, user_agent_strategy = 'custom' WHERE id = ?")
        .bind("my-agent/9.9 (hardened)")
        .bind(seed.channel_id)
        .execute(&state.platform.pool)
        .await
        .unwrap();

    let token = access_token(&state, &seed.user_id);
    let resp = chat(
        &state,
        &token,
        json!({"model":"my-gpt","messages":[{"role":"user","content":"hi"}]}),
    )
    .await;
    let ua = mock.last_user_agent.lock().unwrap().clone();
    assert_eq!(
        ua.as_deref(),
        Some("my-agent/9.9 (hardened)"),
        "自定义 UA 必须替换网关默认(单 UA 头,不得 append 双值)"
    );
}

/// WO-156 D9:策略 gateway_default ⇒ 使用 RC 网关 UA(不落渠道自定义值)。
#[tokio::test]
async fn gateway_default_ua_strategy_uses_hermes_core_ua() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = state_with_bootstrap_ua(pool, cfg).await;

    sqlx::query(
        "UPDATE channels SET user_agent = 'should-be-ignored', user_agent_strategy = 'gateway_default' WHERE id = ?",
    )
    .bind(seed.channel_id)
    .execute(&state.platform.pool)
    .await
    .unwrap();

    let token = access_token(&state, &seed.user_id);
    let resp = chat(
        &state,
        &token,
        json!({"model":"my-gpt","messages":[{"role":"user","content":"hi"}]}),
    )
    .await;
    assert_eq!(resp.status(), 200);
    let ua = mock
        .last_user_agent
        .lock()
        .unwrap()
        .clone()
        .unwrap_or_default();
    assert!(
        ua.starts_with("hermes-core/"),
        "gateway_default 必须用 RC 网关 UA,实得 {ua}"
    );
    assert_ne!(ua, "should-be-ignored");
}

/// WO-156 D9:策略 passthrough ⇒ 入站客户端 UA 透传(公有商)。
#[tokio::test]
async fn passthrough_ua_strategy_forwards_client_ua() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed =
        seed_full_with_channel(&pool, "agnes-intl", &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&_dir));
    let client = reqwest::Client::builder()
        .user_agent("hermes-router-gateway/test")
        .build()
        .unwrap();
    let state = build_state_with_drivers(
        pool,
        cfg,
        vec![driver_by_name_with_client("agnes-intl", client)],
    )
    .await;
    sqlx::query("UPDATE channels SET user_agent_strategy = 'passthrough' WHERE id = ?")
        .bind(seed.channel_id)
        .execute(&state.platform.pool)
        .await
        .unwrap();

    let token = access_token(&state, &seed.user_id);
    let mut r = Request::builder()
        .method("POST")
        .uri("/v1/chat/completions")
        .header("content-type", "application/json")
        .header("user-agent", "client/1.2.3");
    for (k, v) in bearer(&token) {
        r = r.header(k.unwrap(), v);
    }
    let resp = build_app(state.clone())
        .oneshot(
            r.body(Body::from(
                json!({"model":"my-gpt","messages":[{"role":"user","content":"hi"}]}).to_string(),
            ))
            .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    let ua = mock.last_user_agent.lock().unwrap().clone();
    assert_eq!(ua.as_deref(), Some("client/1.2.3"));
}

/// 渠道未设置 UA → mock 收到 client 级默认 UA(bootstrap 场景 = hermes-router-gateway/{version})。
#[tokio::test]
async fn channel_default_user_agent_when_unset() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = state_with_bootstrap_ua(pool, cfg).await;

    let token = access_token(&state, &seed.user_id);
    let resp = chat(
        &state,
        &token,
        json!({"model":"my-gpt","messages":[{"role":"user","content":"hi"}]}),
    )
    .await;
    assert_eq!(resp.status(), 200);
    let ua = mock.last_user_agent.lock().unwrap().clone();
    assert_eq!(
        ua.as_deref(),
        Some("hermes-router-gateway/test"),
        "空 UA 不得覆盖 client 级默认"
    );
}

/// FERRUM_V1 D3(ADR-FR-03)改判:管理端「创商 / 改供给字段」写面整链退役 ⇒
/// 旧用例(POST 带 UA 创建 → PUT UA 校验/更新 → 上游收到新 UA)改判为:
///   ① 退役负控:POST 创建 405;PUT 供给字段(含 user_agent)422(无载荷位,
///      不再走 400 校验分支);
///   ② 读取路径回归:存量 UA 仍随 `/test` 出站到上游(读侧不随写侧退役);
///   ③ 审裁面 PUT(is_active)不触碰 user_agent。
#[tokio::test]
async fn channel_user_agent_admin_lifecycle() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    let token = access_token(&state, &seed.user_id); // 首用户 alice 即管理员

    // 存量行(旧写面的历史数据):UA 由仓储层替身直写
    let (status, body) = retired_channel_create(
        &pool,
        json!({
            "owner_user_id": seed.user_id,
            "name": "ua-ch", "vendor_config": {"protocols": ["openai-completions"]},
            "base_url": mock.base_url,
            "user_agent": "ua-legacy/1"
        }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let body = unw(&body, "channel");
    assert_eq!(body["user_agent"], "ua-legacy/1");
    let ch_id = body["id"].as_i64().unwrap();

    // ① 退役负控
    let (status, _) = req(
        &state,
        "POST",
        "/api/v1/admin/channels",
        &token,
        Some(json!({"name": "x"})),
    )
    .await;
    assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED, "平台创商面物理退役");
    for payload in [
        json!({"user_agent": "bad\nua"}),
        json!({"user_agent": "x".repeat(257)}),
        json!({"user_agent": "ua-updated/2"}),
    ] {
        let (status, _) = req(
            &state,
            "PATCH",
            &format!("/api/v1/admin/channels/{ch_id}"),
            &token,
            Some(payload),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "供给字段无载荷位(不再 400 校验分支)"
        );
    }

    // ② 读取路径:存量 UA 仍出站到上游
    let (status, body) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/channels/{ch_id}/test"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let ua = mock.last_user_agent.lock().unwrap().clone();
    assert_eq!(ua.as_deref(), Some("ua-legacy/1"));

    // ③ 审裁面:is_active 可写,UA 不动
    let (status, body) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/channels/{ch_id}"),
        &token,
        Some(json!({"is_active": true})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let body = unw(&body, "channel");
    assert_eq!(body["user_agent"], "ua-legacy/1");
}

// ─── T2.1:删除引用保护 409(call_logs)───────────────────────────────────────

fn harden_log(
    request_id: &str,
    user_id: String,
    vm_id: i64,
    pm_id: Option<i64>,
) -> hermes_router_usage_sqlite::call_logs::CallLog {
    hermes_router_usage_sqlite::call_logs::CallLog {
        // FERRUM_V1 D5:`billing_tier`/`rate_multiplier_permille` 随订阅倍率域退役。
        rate_input_micros: Some(0),
        rate_output_micros: Some(0),
        rate_cache_read_micros: Some(0),
        rate_cache_write_micros: Some(0),
        conversion_json: None,
        request_id: request_id.into(),
        record_type: hermes_router_usage_sqlite::call_logs::RecordType::Consumption,
        credential_ownership: hermes_router_usage_sqlite::call_logs::CredentialOwnership::Other,
        attempt_no: Some(0),
        settlement_ref: None,
        started_at_source: "captured".into(),
        user_id,
        caller_user_id: None,
        caller_api_key_id: None,
        api_key_id: None,
        virtual_model_id: Some(vm_id),
        physical_model_id: pm_id,
        channel_id: None,
        credential_id: None,
        prompt_tokens: 1,
        completion_tokens: 1,
        total_tokens: 2,
        cached_tokens: 0,
        cache_write_tokens: 0,
        cache_write_1h_tokens: 0,
        reasoning_tokens: 0,
        client_ip: String::new(),
        list_micros: 0,
        multiplier_ppm: 1_000_000,
        quote_micros: 0,
        payer_kind: "none".into(),
        payee_kind: "none".into(),
        settlement_status: "zero_value".into(),
        price_version_id: None,
        billing_mode: "per_token".into(),
        latency_ms: Some(1),
        ttft_ms: None,
        duration_ms: Some(2),
        usage_estimated: 0,
        status: hermes_router_gateway::db::Outcome::SUCCESS,
        error_message: None,
        started_at: 0,
        // CADMIUM_V1 R4:夹具为成功行,五枚失败归因列恒 None
        error_code: None,
        error_source: None,
        upstream_status: None,
        // BARIUM_V1(142):夹具为成功行 → 200(落定码语义)
        http_status: Some(200),
        // GERMANIUM_V1 D1:客户端上下文两枚(夹具取中性值)
        user_agent: String::new(),
        upstream_request_id: None,
        // SELENIUM_V1 D5(054):请求三伴随(夹具取中性值)
        request_path: String::new(),
        upstream_path: None,
        stream: Some(0),
        reasoning_effort: None,
        upstream_detail: None,
        upstream_bytes: 0,
        downstream_bytes: 0,
        created_at: hermes_router_gateway::db::now_epoch(),
    }
}

/// PINNACLE_V1 D8(业主要求⑧):有计费日志的上游模型删除 → 200(旧 409
/// `physical_model_has_call_logs` 守卫退役);用量零丢失不变量 = call_logs
/// 行保留、physical_model_id 归因 SET NULL(029)。
#[tokio::test]
async fn delete_physical_model_with_call_logs_preserves_log_rows() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    let token = access_token(&state, &seed.user_id);

    // 无路由的新物理模型 + 一条计费日志引用 → 删除无限制 200
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/physical-models",
        &token,
        Some(json!({"channel_id": seed.channel_id, "vendor_model_id": "mock-b"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let body = unw(&body, "physical_model");
    let uid = body["id"].as_str().unwrap().to_string(); // DUBNIUM D4:id = 专业 ID
                                                        // call_logs.physical_model_id = int FK 分析维(D4 保持 int,不属寻址面)⇒ uid 解行
    let with_history: i64 =
        sqlx::query_scalar("SELECT id FROM physical_models WHERE model_uid = ?")
            .bind(&uid)
            .fetch_one(&pool)
            .await
            .unwrap();
    call_logs::insert_once(
        &state.platform.pool,
        &SqliteAttributionExistence,
        &harden_log(
            "req-harden-1",
            seed.user_id.clone(),
            seed.virtual_model_id,
            Some(with_history),
        ),
    )
    .await
    .unwrap();
    let logs_before: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM call_logs")
        .fetch_one(&pool)
        .await
        .unwrap();

    let (status, body) = del(
        &state,
        &format!("/api/v1/admin/physical-models/{uid}"),
        &token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // CREST_V1 D2:无路由模型 → 级联报告零路由零受影响平台模型(形态单源)
    assert_eq!(body["cascade"]["deleted_routes"].as_i64().unwrap(), 0);
    assert_eq!(
        body["cascade"]["affected_virtual_models"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    // 用量零丢失:行保留,物理归因 SET NULL
    let logs_after: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM call_logs")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(logs_after, logs_before, "call_logs 行必须零丢失");
    let attribution: Option<i64> = sqlx::query_scalar(
        "SELECT physical_model_id FROM call_logs WHERE request_id = 'req-harden-1'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(attribution, None, "物理模型归因必须 SET NULL");

    // 无路由无历史的新物理模型可正常删除
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/physical-models",
        &token,
        Some(json!({"channel_id": seed.channel_id, "vendor_model_id": "mock-c"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let body = unw(&body, "physical_model");
    let free_id = body["id"].as_str().unwrap().to_string(); // DUBNIUM D4:id = 专业 ID
    let (status, _) = del(
        &state,
        &format!("/api/v1/admin/physical-models/{free_id}"),
        &token,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

/// 有计费日志的平台模型删除 → 200 且日志行零丢失(RECTIFY_V1 D1:
/// call_logs.virtual_model_id ON DELETE SET NULL,归因置空行保留)。
#[tokio::test]
async fn delete_virtual_model_with_call_logs_keeps_logs() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    let token = access_token(&state, &seed.user_id);

    // 不挂套餐的新虚拟模型 + 一条计费日志引用 → 200(可删)
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/virtual-models",
        &token,
        Some(json!({"name": "vm-with-history", "input_price": 0.01, "output_price": 0.03})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let body = unw(&body, "virtual_model");
    let vm_id = body["id"].as_i64().unwrap();
    call_logs::insert_once(
        &state.platform.pool,
        &SqliteAttributionExistence,
        &harden_log("req-harden-2", seed.user_id.clone(), vm_id, None),
    )
    .await
    .unwrap();

    let (status, body) = del(
        &state,
        &format!("/api/v1/admin/virtual-models/{vm_id}"),
        &token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // 日志行零丢失:行保留,归因列置空
    let (log_vm_id,): (Option<i64>,) =
        sqlx::query_as("SELECT virtual_model_id FROM call_logs WHERE request_id = 'req-harden-2'")
            .fetch_one(&state.platform.pool)
            .await
            .unwrap();
    assert_eq!(log_vm_id, None, "归因列 SET NULL");
    let (n,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM call_logs WHERE request_id = 'req-harden-2'")
            .fetch_one(&state.platform.pool)
            .await
            .unwrap();
    assert_eq!(n, 1, "日志行保留");
}

/// CREST_V1 D2(业主要求②):渠道删除无限制级联 —— 旧 409
/// `channel_has_physical_models` 删除保护退役。级联 = 渠道名下上游模型删除、
/// 其路由腿删除;平台模型保留;报告随响应下发(cascade 预检同口径)。
#[tokio::test]
async fn delete_channel_cascades_without_protection() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    let token = access_token(&state, &seed.user_id);

    let (status, body) = del(
        &state,
        &format!("/api/v1/admin/channels/{}", seed.channel_id),
        &token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(
        body["cascade"]["deleted_physical_models"].as_i64().unwrap() >= 1,
        "渠道名下上游模型必须随渠道级联删除: {body}"
    );
    assert!(
        body["cascade"]["deleted_routes"].as_i64().unwrap() >= 1,
        "路由腿必须级联删除: {body}"
    );
    assert!(
        body["cascade"]["affected_virtual_models"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["id"].as_i64() == Some(seed.virtual_model_id)),
        "受影响平台模型清单须含种子平台模型: {body}"
    );
    // 平台模型保留(CREST_V1 D2 业主裁定:删路由不删平台模型)
    let (status, _) = get(
        &state,
        &format!("/api/v1/admin/virtual-models/{}", seed.virtual_model_id),
        &token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "平台模型行必须存续");
}

// ─── T2.2:渠道创建原子性 ─────────────────────────────────────────────────────

/// RADON_V1 D7 改判:用户凭据提交在侧表写入失败时 ⇒ 5xx,且整事务回滚
/// (零 provider_credentials / 零 channel_credentials 新增)。
#[tokio::test]
async fn credential_submission_atomic_when_secret_missing() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    // DUBNIUM_V1 D4:实例提交面按 uid 寻址 —— 从库内取专业 ID(TEXT)。
    let instance_uid: String =
        sqlx::query_scalar("SELECT instance_uid FROM provider_instances WHERE channel_id = ?")
            .bind(seed.channel_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let creds_before: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM channel_credentials")
        .fetch_one(&pool)
        .await
        .unwrap();
    // 注入一次性失败:侧表 INSERT ABORT ⇒ 密文行必须同事务回滚。
    sqlx::query(
        "CREATE TRIGGER radon_test_abort BEFORE INSERT ON provider_credentials \
         BEGIN SELECT RAISE(ABORT, 'forced credential insert failure'); END",
    )
    .execute(&pool)
    .await
    .unwrap();
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    let token = access_token(&state, &seed.user_id);

    let (status, body) = req(
        &state,
        "POST",
        &format!("/api/v1/provider-instances/{instance_uid}/credentials"),
        &token,
        Some(json!({"label": "will-fail", "api_key": "sk-will-fail"})),
    )
    .await;
    assert!(status.is_server_error(), "{status}: {body}");

    sqlx::query("DROP TRIGGER radon_test_abort")
        .execute(&pool)
        .await
        .unwrap();
    let side_rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM provider_credentials")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(side_rows, 0, "封装失败必须整事务回滚:零侧表残留");
    let creds_after: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM channel_credentials")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        creds_after, creds_before,
        "封装失败必须整事务回滚:零密文残留"
    );
}

// ─── T3.1:限流收敛语义 ───────────────────────────────────────────────────────

/// IRIDIUM_V1 令⑨(ADR-IR-05):**模型调用不存在任何限额** —— 计划 rpm=2
/// 也必须对全部请求放行(旧形第 3 次 429 的判据已随限额物理删除)。
#[tokio::test]
async fn inference_has_no_model_call_limit() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    set_plan_rpm(&pool, seed.plan_id, 2).await;
    let token = access_token(&state, &seed.user_id);
    let body = json!({"model":"my-gpt","messages":[{"role":"user","content":"hi"}]});
    for i in 0..6 {
        let r = chat(&state, &token, body.clone()).await;
        assert_eq!(r.status(), 200, "第 {} 次调用不得被限额拒绝", i + 1);
    }
}

/// 无限额后，管理面/目录/用量端点天然不受推理闸影响（高频访问全部 200）。
#[tokio::test]
async fn admin_and_catalog_endpoints_are_never_throttled() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    set_plan_rpm(&pool, seed.plan_id, 1).await;
    let token = access_token(&state, &seed.user_id);

    for _ in 0..5 {
        let (status, _) = get(&state, "/v1/models", &token).await;
        assert_eq!(status, StatusCode::OK, "/v1/models 不得限流");
        let (status, _) = get(&state, "/api/v1/usage/summary", &token).await;
        assert_eq!(status, StatusCode::OK, "/api/v1/usage/summary 不得限流");
        let (status, _) = get(&state, "/api/v1/admin/channels", &token).await;
        assert_eq!(status, StatusCode::OK, "/api/v1/admin/channels 不得限流");
    }
}

// ─── T3.2 + D2:refresh 稳定错误码与重放拒绝 ─────────────────────────────────

#[tokio::test]
async fn refresh_replay_rejected_with_stable_code() {
    let (pool, _dir) = setup_db().await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, String::new()).await;

    let (status, _) = post_auth(
        &state,
        "/api/v1/auth/register",
        json!({"username":"alice","email":"alice@x.com","password":"Passw0rd123"}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, body) = post_auth(
        &state,
        "/api/v1/auth/login",
        json!({"username":"alice","password":"Passw0rd123"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let refresh = body["refresh_token"].as_str().unwrap().to_string();

    // 第一次 refresh 成功并轮换
    let (status, body2) = post_auth(
        &state,
        "/api/v1/auth/refresh",
        json!({"refresh_token": refresh}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body2}");
    let new_refresh = body2["refresh_token"].as_str().unwrap().to_string();

    // 并发刷新宽限:轮换后 30s 内旧 jti 仍可换一对(多标签/多端同刷不互踩)。
    let (status, body3) = post_auth(
        &state,
        "/api/v1/auth/refresh",
        json!({"refresh_token": refresh}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body3}");
    assert!(body3["refresh_token"].is_string(), "{body3}");

    // 超出宽限的旧 jti 重放 = 盗用信号 ⇒ 整会话吊销;轮换出的新 refresh 同失效。
    sqlx::query("UPDATE user_sessions SET last_seen_at = last_seen_at - 60")
        .execute(&pool)
        .await
        .unwrap();
    let (status, body4) = post_auth(
        &state,
        "/api/v1/auth/refresh",
        json!({"refresh_token": refresh}),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body4}");
    assert_eq!(body4["error"]["code"], "session_revoked", "{body4}");

    let (status, body) = post_auth(
        &state,
        "/api/v1/auth/refresh",
        json!({"refresh_token": new_refresh}),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "session revoked: {body}");
    assert_eq!(body["error"]["code"], "session_revoked", "{body}");

    // 伪造 token → 401 + refresh_invalid
    let (status, body4) = post_auth(
        &state,
        "/api/v1/auth/refresh",
        json!({"refresh_token": "garbage"}),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body4["error"]["code"], "refresh_invalid");
}

// ─── D1:覆盖缺口 ─────────────────────────────────────────────────────────────

#[tokio::test]
async fn coverage_admin_driver_registry_and_lists() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    let token = access_token(&state, &seed.user_id);

    // RADON_V1 D3:`/admin/provider-drivers` = 驱动目录单源(manifest + capabilities)。
    let (status, body) = get(&state, "/api/v1/admin/provider-drivers", &token).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body["drivers"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["name"] == "custom"));

    let (status, body) = get(&state, "/api/v1/admin/channels", &token).await;
    assert_eq!(status, StatusCode::OK);
    let list = body["channels"].as_array().unwrap();
    assert!(!list.is_empty());
    assert!(
        list[0].get("user_agent").is_some(),
        "渠道列表须回显 user_agent"
    );

    let (status, body) = get(&state, "/api/v1/admin/virtual-models", &token).await;
    assert_eq!(status, StatusCode::OK);
    assert!(!body["virtual_models"].as_array().unwrap().is_empty());

    // 非管理员 403
    let pleb = db::users::register_auto(&state.platform.pool, "pleb", Some("pleb@x.com"), "hash")
        .await
        .unwrap();
    let pleb_token = access_token(&state, &pleb.id);
    let (status, _) = get(&state, "/api/v1/admin/channels", &pleb_token).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn coverage_channel_get_single_endpoint() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    let token = access_token(&state, &seed.user_id);

    let (status, body) = get(
        &state,
        &format!("/api/v1/admin/channels/{}", seed.channel_id),
        &token,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["channel"]["id"], seed.channel_id);
    // RECTIFY_V1(008):凭据驻子表;种子渠道无凭据 → credential_count=0
    assert_eq!(body["channel"]["credential_count"], 0);
    assert_eq!(body["channel"]["endpoints"].as_array().unwrap().len(), 1);
    assert_eq!(body["channel"]["credentials"].as_array().unwrap().len(), 0);

    let (status, _) = get(&state, "/api/v1/admin/channels/99999", &token).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// GET /metrics:环回直连 200 + 指标名;非环回未配置 token 403。
#[tokio::test]
async fn coverage_metrics_endpoint_access_control() {
    let (pool, _dir) = setup_db().await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, String::new()).await;
    let _ =
        db::users::register_auto(&state.platform.pool, "root", Some("root@x.com"), "hash").await;

    // 环回直连(ConnectInfo 经请求扩展注入,模拟真实 socket)
    let loopback: std::net::SocketAddr = "127.0.0.1:51000".parse().unwrap();
    let resp = build_app(state.clone())
        .oneshot(
            Request::builder()
                .uri("/metrics")
                .extension(axum::extract::ConnectInfo(loopback))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    assert!(String::from_utf8_lossy(&bytes).contains("hermes_router_requests_total"));

    // 非环回 + 未配置 token → 403
    let remote: std::net::SocketAddr = "203.0.113.9:40000".parse().unwrap();
    let resp = build_app(state.clone())
        .oneshot(
            Request::builder()
                .uri("/metrics")
                .extension(axum::extract::ConnectInfo(remote))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);

    // 非环回 + x-metrics-token → 200
    let mut cfg = test_config(&pool_path(&_dir));
    cfg.metrics_token = "tok-metrics".into();
    let state2 = build_state(pool.clone(), cfg, String::new()).await;
    let resp = build_app(state2)
        .oneshot(
            Request::builder()
                .uri("/metrics")
                .header("x-metrics-token", "tok-metrics")
                .extension(axum::extract::ConnectInfo(remote))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
}

/// 计数辅助函数语义(删除保护的数据基座)。
#[tokio::test]
async fn call_logs_count_helpers() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    assert_eq!(
        call_logs::count_by_physical_model(&pool, seed.physical_model_ids[0])
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        call_logs::count_by_virtual_model(&pool, seed.virtual_model_id)
            .await
            .unwrap(),
        0
    );
    call_logs::insert_once(
        &pool,
        &SqliteAttributionExistence,
        &harden_log(
            "req-harden-3",
            seed.user_id.clone(),
            seed.virtual_model_id,
            Some(seed.physical_model_ids[0]),
        ),
    )
    .await
    .unwrap();
    assert_eq!(
        call_logs::count_by_physical_model(&pool, seed.physical_model_ids[0])
            .await
            .unwrap(),
        1
    );
    assert_eq!(
        call_logs::count_by_virtual_model(&pool, seed.virtual_model_id)
            .await
            .unwrap(),
        1
    );
}

// ─── SUMMIT_V1 D1:限额计划单源终态(系统默认退役;默认计划承载回落)──────────

/// IRIDIUM_V1 令⑨：订阅计划字段仍在库里（迁移删除前），但**不再参与任何
/// 判定** —— rpm=1 也不能阻止第二次调用（旧判据「第二次必须 429」已作废）。
#[tokio::test]
async fn plan_axis_is_not_consulted_for_model_calls() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    set_plan_rpm(&pool, seed.plan_id, 1).await;
    let token = access_token(&state, &seed.user_id);
    let body = json!({"model":"my-gpt","messages":[{"role":"user","content":"hi"}]});
    for i in 0..3 {
        let r = chat(&state, &token, body.clone()).await;
        assert_eq!(r.status(), 200, "第 {} 次调用不受计划 rpm 影响", i + 1);
    }
}

/// VERTEX/TOPAZ 旧口径(「内置默认计划」/ UA 形态强制)随 FERRUM_V1 D3/D5 整链退役。
/// 本用例改判为**供给写面退役负控 + 只读保真**:
///   ① 创商 405(不再存在「缺 UA 也能创建」的写路径);
///   ② PUT 供给字段 422(UA 形态校验分支物理不存在);
///   ③ 存量行 UA 原样回显(仓储替身直写的存量数据;写侧归一语义随写面同亡)。
#[tokio::test]
async fn custom_user_agent_optional_policy() {
    let (pool, _dir) = setup_db().await;
    let seed = seed_full(&pool, "https://up.example.com", "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, String::new()).await;
    let token = access_token(&state, &seed.user_id);

    // ① 退役负控
    let (status, _) = req(
        &state,
        "POST",
        "/api/v1/admin/channels",
        &token,
        Some(json!({"slug": "ua-x"})),
    )
    .await;
    assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);

    // ② 存量行读取面保真:缺 UA = 空串;完整串原样回显
    for (slug, ua, want) in [
        ("ua-missing", None, ""),
        ("ua-good", Some("test-runner/1.0"), "test-runner/1.0"),
    ] {
        let mut body = json!({
            "owner_user_id": seed.user_id,
            "slug": slug,
            "vendor_config": {"protocols": ["openai-completions"]},
        });
        if let Some(ua) = ua {
            body["user_agent"] = json!(ua);
        }
        let (status, res) = retired_channel_create(&pool, body).await;
        assert_eq!(status, StatusCode::CREATED, "{res}");
        let res = unw(&res, "channel");
        assert_eq!(res["user_agent"], json!(want), "读侧保真:{slug}");
    }

    // ③ 供给字段无载荷位(含 max_concurrency —— 限额域同批退役)
    let id: i64 = sqlx::query_scalar("SELECT id FROM channels WHERE slug = 'ua-good'")
        .fetch_one(&pool)
        .await
        .unwrap();
    for payload in [
        json!({"user_agent": "updated/9"}),
        json!({"max_concurrency": 2}),
    ] {
        let (status, _) = req(
            &state,
            "PATCH",
            &format!("/api/v1/admin/channels/{id}"),
            &token,
            Some(payload),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    }
    // 审裁面可写且不触碰 UA
    let (status, body) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/channels/{id}"),
        &token,
        Some(json!({"is_active": true})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        unw(&body, "channel")["user_agent"],
        json!("test-runner/1.0")
    );
}
