//! RECTIFY_V3 T(G7 三协议矩阵):/v1/chat/completions、/v1/responses、/v1/messages
//! 三入口 × {非流式, 流式} × {计费落账, 错误信封方言}。

#![allow(unused_imports, dead_code, unused_variables)]

mod common;

use axum::body::Body;
use axum::http::Request;
use common::*;
use hermes_router_gateway::build_app;
use hermes_router_gateway::db::{channel_endpoints, channels};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

async fn post(
    state: &hermes_router_gateway::AppState,
    uri: &str,
    token: &str,
    body: Value,
) -> (axum::http::StatusCode, Value) {
    let resp = build_app(state.clone())
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(uri)
                .header("authorization", format!("Bearer {token}"))
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = resp.status();
    let bytes = BodyExt::collect(resp.into_body()).await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn post_sse(
    state: &hermes_router_gateway::AppState,
    uri: &str,
    token: &str,
    body: Value,
) -> (axum::http::StatusCode, String) {
    let resp = build_app(state.clone())
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(uri)
                .header("authorization", format!("Bearer {token}"))
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = resp.status();
    let text =
        String::from_utf8_lossy(&BodyExt::collect(resp.into_body()).await.unwrap().to_bytes())
            .to_string();
    (status, text)
}

async fn get(state: &hermes_router_gateway::AppState, uri: &str, token: &str) -> Value {
    let resp = build_app(state.clone())
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(uri)
                .header("authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        axum::http::StatusCode::OK,
        "GET {uri} failed"
    );
    let bytes = BodyExt::collect(resp.into_body()).await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap_or(Value::Null)
}

/// CALIBER_V1 D5:开启协议转换开关(转换链路回归前提;种子默认停用)。
async fn enable_protocol_conversion(pool: &sqlx::SqlitePool) {
    sqlx::query(
        "UPDATE system_settings SET value = 'true', updated_at = ? WHERE key = 'protocol_conversion_enabled'",
    )
    .bind(hermes_router_gateway::db::now_epoch())
    .execute(pool)
    .await
    .unwrap();
}

/// FERRUM_V1 D9(ADR-FR-07/12):跨协议转换**出厂开**(迁移 100 翻转)⇒
/// 「停用态门闩」用例须先显式关闭(开关仍在,只是默认值翻转)。
async fn disable_protocol_conversion(pool: &sqlx::SqlitePool) {
    sqlx::query(
        "UPDATE system_settings SET value = 'false', updated_at = ? WHERE key = 'protocol_conversion_enabled'",
    )
    .bind(hermes_router_gateway::db::now_epoch())
    .execute(pool)
    .await
    .unwrap();
}

/// NOVA_V1 D4 + FERRUM_V1 D3(ADR-FR-03):连接收窄到指定协议集
/// (`channels.protocols` JSON 数组文本;`vendor_config` 随厂商域归档-DROP)
/// —— 门禁用例的「单腿渠道」构造方式(模型协议集 = 连接有效集,收窄面在连接级)。
async fn narrow_channel_protocols(pool: &sqlx::SqlitePool, channel_id: i64, protocols: &[&str]) {
    let cfg = serde_json::json!(protocols).to_string();
    sqlx::query("UPDATE channels SET protocols = ? WHERE id = ?")
        .bind(cfg)
        .bind(channel_id)
        .execute(pool)
        .await
        .unwrap();
}

/// /v1/responses:非流式 200 + Responses 信封(object=response)+ usage 映射 + 计费落账。
/// CALIBER_V1 D5:seed 物理模型为 completions 腿 → 走转换链路须显式开启开关。
#[tokio::test]
async fn responses_endpoint_non_stream_roundtrip() {
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let (pool, _dir) = setup_db().await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    // UNBITRIUM_V1 D2(原生优先):custom 四协议集含 responses/messages ⇒ 该腿会
    // 直接选原生出站,而 mock 只讲 OpenAI chat 形。本组用例的意图 = 入口经
    // canonical **转换**链路 ⇒ 收窄连接协议集到唯一出口(mock 的真实能力面)。
    narrow_channel_protocols(&pool, seed.channel_id, &["openai-completions"]).await;
    enable_protocol_conversion(&pool).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    // CURIUM D6(CU-13):快照装载(fixture 直改库后构造,须吃真实库值而非 fallback)
    state.platform.reload_gateway_settings().await;
    let token = access_token(&state, &seed.user_id);

    let (status, body) = post(
        &state,
        "/v1/responses",
        &token,
        json!({"model": "my-gpt", "input": "hi", "max_output_tokens": 64}),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["object"], "response");
    assert_eq!(body["model"], "my-gpt");
    assert_eq!(body["output"][0]["content"][0]["text"], "hello");
    state.business.reporter.flush().await.unwrap();
    let (n, cost): (i64, i64) = sqlx::query_as(
        "SELECT COUNT(*), COALESCE(SUM(quote_micros),0) FROM call_logs \
         WHERE status = 1 AND record_type = 'consumption'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(n, 1, "计费落账(用量零丢失)");
    assert!(cost > 0, "计费金额须为正(micro-USD 整数, AURUM_V1 D1)");
}

/// /v1/responses:流式 200 + created/delta/completed 事件序列(转换链路:开关开启)。
#[tokio::test]
async fn responses_endpoint_stream_roundtrip() {
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let (pool, _dir) = setup_db().await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    // UNBITRIUM_V1 D2(原生优先):custom 四协议集含 responses/messages ⇒ 该腿会
    // 直接选原生出站,而 mock 只讲 OpenAI chat 形。本组用例的意图 = 入口经
    // canonical **转换**链路 ⇒ 收窄连接协议集到唯一出口(mock 的真实能力面)。
    narrow_channel_protocols(&pool, seed.channel_id, &["openai-completions"]).await;
    enable_protocol_conversion(&pool).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    // CURIUM D6(CU-13):快照装载(fixture 直改库后构造,须吃真实库值而非 fallback)
    state.platform.reload_gateway_settings().await;
    let token = access_token(&state, &seed.user_id);

    let (status, sse) = post_sse(
        &state,
        "/v1/responses",
        &token,
        json!({"model": "my-gpt", "input": "hi", "stream": true}),
    )
    .await;
    assert_eq!(status, 200, "{sse}");
    assert!(sse.contains("event: response.created"));
    assert!(sse.contains("event: response.output_text.delta"));
    assert!(sse.contains("event: response.completed"));
}

/// /v1/messages:非流式 200 + Anthropic 信封(type=message)+ usage 映射;错误走方言信封。
/// CALIBER_V1 D5:转换链路须显式开启开关。
#[tokio::test]
async fn messages_endpoint_non_stream_and_dialect_error() {
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let (pool, _dir) = setup_db().await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    // UNBITRIUM_V1 D2(原生优先):custom 四协议集含 responses/messages ⇒ 该腿会
    // 直接选原生出站,而 mock 只讲 OpenAI chat 形。本组用例的意图 = 入口经
    // canonical **转换**链路 ⇒ 收窄连接协议集到唯一出口(mock 的真实能力面)。
    narrow_channel_protocols(&pool, seed.channel_id, &["openai-completions"]).await;
    enable_protocol_conversion(&pool).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    // CURIUM D6(CU-13):快照装载(fixture 直改库后构造,须吃真实库值而非 fallback)
    state.platform.reload_gateway_settings().await;
    let token = access_token(&state, &seed.user_id);

    let (status, body) = post(
        &state,
        "/v1/messages",
        &token,
        json!({"model": "my-gpt", "max_tokens": 64, "messages": [{"role": "user", "content": "hi"}]}),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["type"], "message");
    assert_eq!(body["role"], "assistant");
    assert_eq!(body["content"][0]["text"], "hello");
    assert!(body["usage"]["input_tokens"].as_u64().unwrap_or(0) > 0);

    // 方言错误:未知模型 → Anthropic error 信封(非 OpenAI 四字段)
    let (status, body) = post(
        &state,
        "/v1/messages",
        &token,
        json!({"model": "no-such-vm", "max_tokens": 8, "messages": [{"role": "user", "content": "x"}]}),
    )
    .await;
    assert_eq!(status, 404, "{body}");
    assert_eq!(body["type"], "error");
    assert!(body["error"]["message"].is_string());

    // 契约校验:缺 max_tokens → 400(Anthropic 必填)
    let (status, body) = post(
        &state,
        "/v1/messages",
        &token,
        json!({"model": "my-gpt", "messages": [{"role": "user", "content": "x"}]}),
    )
    .await;
    assert_eq!(status, 400, "{body}");
}

/// /v1/messages:流式 200 + message_start/content_block_delta/message_stop 事件序列。
/// CALIBER_V1 D5:转换链路须显式开启开关。
#[tokio::test]
async fn messages_endpoint_stream_roundtrip() {
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let (pool, _dir) = setup_db().await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    // UNBITRIUM_V1 D2(原生优先):custom 四协议集含 responses/messages ⇒ 该腿会
    // 直接选原生出站,而 mock 只讲 OpenAI chat 形。本组用例的意图 = 入口经
    // canonical **转换**链路 ⇒ 收窄连接协议集到唯一出口(mock 的真实能力面)。
    narrow_channel_protocols(&pool, seed.channel_id, &["openai-completions"]).await;
    enable_protocol_conversion(&pool).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    // CURIUM D6(CU-13):快照装载(fixture 直改库后构造,须吃真实库值而非 fallback)
    state.platform.reload_gateway_settings().await;
    let token = access_token(&state, &seed.user_id);

    let (status, sse) = post_sse(
        &state,
        "/v1/messages",
        &token,
        json!({"model": "my-gpt", "max_tokens": 64, "stream": true,
               "messages": [{"role": "user", "content": "hi"}]}),
    )
    .await;
    assert_eq!(status, 200, "{sse}");
    assert!(sse.contains("event: message_start"));
    assert!(sse.contains("event: content_block_delta"));
    assert!(sse.contains("event: message_stop"));
}

/// FERRUM_V1 D9 改判:转换出厂**开**(`protocol_conversion_enabled` 迁移 100 翻转)
/// ⇒ 本用例改判为**显式关闭档**:关闭时必须 503(门闩仍在,默认值已翻转;
/// 开启档 200 由同文件 roundtrip 用例承接)。
#[tokio::test]
async fn native_gate_blocks_cross_protocol_messages_when_disabled() {
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let (pool, _dir) = setup_db().await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    narrow_channel_protocols(&pool, seed.channel_id, &["openai-completions"]).await;
    disable_protocol_conversion(&pool).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    // CURIUM D6(CU-13):快照装载(fixture 直改库后构造,须吃真实库值而非 fallback)
    state.platform.reload_gateway_settings().await;
    let token = access_token(&state, &seed.user_id);

    // 显式关闭:completions 单腿渠道不服务 messages 入口
    let (status, body) = post(
        &state,
        "/v1/messages",
        &token,
        json!({"model": "my-gpt", "max_tokens": 64, "messages": [{"role": "user", "content": "hi"}]}),
    )
    .await;
    // CADMIUM_V1 R3:平台配置(转换关闭 + 腿方言集)导致的不可服务 = 5xx,
    // 不再以 400 invalid_request_error 把服务端事实报成调用方错误。
    assert_eq!(status, 503, "{body}");
    assert_eq!(body["type"], "error");
    assert_eq!(body["error"]["code"], "protocol_not_supported_by_model");

    // 停用态门禁不计费(错误行仅归因可观测,不产生成功计费行)
    state.business.reporter.flush().await.unwrap();
    let (n,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM call_logs WHERE virtual_model_id IS NOT NULL AND status = 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(n, 0, "被门禁拦截的请求不得落成功计费行");

    // 开启开关 → 恢复转换链路
    enable_protocol_conversion(&pool).await;
    // CURIUM D6(CU-13):运行期直改库须热交换(生产对应 = admin PUT 即时)
    state.platform.reload_gateway_settings().await;
    let (status, body) = post(
        &state,
        "/v1/messages",
        &token,
        json!({"model": "my-gpt", "max_tokens": 64, "messages": [{"role": "user", "content": "hi"}]}),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["type"], "message");
}

/// 门禁(FERRUM_V1 D9 改判):completions 单腿渠道 + **显式关闭**转换态,
/// /v1/responses → 503 稳定码(OpenAI 信封;出厂默认已开,故本用例显式关闭)。
#[tokio::test]
async fn native_gate_blocks_cross_protocol_responses_when_disabled() {
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let (pool, _dir) = setup_db().await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    narrow_channel_protocols(&pool, seed.channel_id, &["openai-completions"]).await;
    disable_protocol_conversion(&pool).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    // CURIUM D6(CU-13):快照装载(fixture 直改库后构造,须吃真实库值而非 fallback)
    state.platform.reload_gateway_settings().await;
    let token = access_token(&state, &seed.user_id);

    let (status, body) = post(
        &state,
        "/v1/responses",
        &token,
        json!({"model": "my-gpt", "input": "hi", "max_output_tokens": 64}),
    )
    .await;
    // CADMIUM_V1 R3:同上 —— 稳定码不变,状态码归到服务端档
    assert_eq!(status, 503, "{body}");
    assert_eq!(body["error"]["code"], "protocol_not_supported_by_model");
}

/// UNBITRIUM_V1 D2 改判:多协议提供商(custom 四协议集)在同一平台模型上
/// 三入口全通 —— **但 mock 只讲 OpenAI chat 形**,故本用例收窄连接协议集,
/// 验证「任意入口 → canonical → 唯一出口」的转换面契约。
/// 原生多协议真值由真网关 E2E 覆盖(responses-only 上游 / MOSS chat+responses,
/// 见 `历史审计` 与任务书 §6)。
#[tokio::test]
async fn multi_protocol_vendor_serves_all_ingresses_via_conversion() {
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let (pool, _dir) = setup_db().await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    narrow_channel_protocols(&pool, seed.channel_id, &["openai-completions"]).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    // CURIUM D6(CU-13):快照装载(fixture 直改库后构造,须吃真实库值而非 fallback)
    state.platform.reload_gateway_settings().await;
    let token = access_token(&state, &seed.user_id);

    let (status, body) = post(
        &state,
        "/v1/responses",
        &token,
        json!({"model": "my-gpt", "input": "hi", "max_output_tokens": 64}),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["object"], "response");
    let (status, body) = post(
        &state,
        "/v1/messages",
        &token,
        json!({"model": "my-gpt", "max_tokens": 64, "messages": [{"role": "user", "content": "hi"}]}),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["type"], "message");
}

/// 门禁:同协议原生调用不受停用态影响(chat 入口 × completions 腿 = 原生直连)。
#[tokio::test]
async fn native_gate_allows_same_protocol_chat() {
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let (pool, _dir) = setup_db().await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    // CURIUM D6(CU-13):快照装载(fixture 直改库后构造,须吃真实库值而非 fallback)
    state.platform.reload_gateway_settings().await;
    let token = access_token(&state, &seed.user_id);

    let (status, body) = post(
        &state,
        "/v1/chat/completions",
        &token,
        json!({"model": "my-gpt", "messages": [{"role": "user", "content": "hi"}]}),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["object"], "chat.completion");
}

/// /v1/models(VERTEX_V1 D1/D2):出参 = 官方 Model 四字段,零非标扩展、
/// 零协议族过滤(订阅内模型恒全列;转换开关不改变目录集合)。
#[tokio::test]
async fn models_list_is_official_shape_and_unfiltered() {
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let (pool, _dir) = setup_db().await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    // CURIUM D6(CU-13):快照装载(fixture 直改库后构造,须吃真实库值而非 fallback)
    state.platform.reload_gateway_settings().await;
    let token = access_token(&state, &seed.user_id);

    // NOVA_V1 D4 → FERRUM_V1 D3:协议收窄面 = 连接协议集(新列)。
    let anth_channel = channels::create(
        &pool,
        "custom-anthropic",
        &seed.user_id,
        "",
        true,
        r#"["anthropic-messages"]"#,
    )
    .await
    .unwrap();
    channel_endpoints::create(&pool, anth_channel.id, &mock.base_url, 100, true)
        .await
        .unwrap();
    ensure_instance(&pool, anth_channel.id).await;
    let anthropic_vm = hermes_router_gateway::db::virtual_models::create(
        &pool,
        "vm-anthropic-only",
        "",
        0,
        0,
        0,
        "normal",
        true,
    )
    .await
    .unwrap();
    let pm_a = hermes_router_gateway::db::physical_models::create(
        &pool,
        anth_channel.id,
        "claude-a",
        &serde_json::json!({}),
        true,
    )
    .await
    .unwrap();
    hermes_router_gateway::db::virtual_models::create_route(
        &pool,
        anthropic_vm.id,
        pm_a.id,
        100,
        0,
        true,
    )
    .await
    .unwrap();

    let resp = get(&state, "/v1/models", &token).await;
    assert_eq!(resp["object"], "list");
    let ids: Vec<&str> = resp["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap())
        .collect();
    // VERTEX_V1 D1/D2(REQ-01/05):目录零协议族过滤 —— 订阅内模型恒全列,
    // 与「提供商有效集是否含 OpenAI 族」无关(网关不感知能力/协议可见性)
    assert!(ids.contains(&"my-gpt"), "{ids:?}");
    assert!(ids.contains(&"vm-anthropic-only"), "{ids:?}");
    for m in resp["data"].as_array().unwrap() {
        // 官方 OpenAI Model 对象四字段,零非标扩展
        assert_eq!(m["object"], "model");
        assert!(m["id"].is_string() && m["created"].is_i64() && m["owned_by"].is_string());
        for retired in [
            "supported_protocols",
            "input_modalities",
            "output_modalities",
            "shutdown_date",
        ] {
            assert!(m.get(retired).is_none(), "{retired} 出参禁回潮: {m}");
        }
    }

    // 开启转换 → 集合不变(过滤臂已随 D1 退役,转换只影响调用期出口方言)
    enable_protocol_conversion(&pool).await;
    let resp = get(&state, "/v1/models", &token).await;
    let ids: Vec<&str> = resp["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap())
        .collect();
    assert!(
        ids.contains(&"my-gpt") && ids.contains(&"vm-anthropic-only"),
        "{ids:?}"
    );
}

/// OSMIUM_V1 D11(业主要求⑧「模型不可用」根因之一)：接入点池**非空而无一服务本次
/// 出站协议** ⇒ 必须 fail-closed 为 503 `endpoint_leg_unavailable`，且**一次上游请求都不发**。
///
/// 旧形态把「池空」与「池被协议作用域筛空」混为一谈，用空 `base_url` 继续发这一次尝试，
/// 于是内置厂商的 `fallback_base_url` / 协议腿默认 host 把请求打到**别家上游**
/// （管理台三枚旗标全绿、用户读到的是上游 404/401 = 「模型不可用」）。
/// 目录腿早已为此 fail-closed（`upstream_catalog_unavailable`），本用例把推理腿钉在同一口径上。
#[tokio::test]
async fn endpoint_protocol_scope_exhausted_fails_closed_without_upstream_hit() {
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let (pool, _dir) = setup_db().await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    // 接入点收窄到 anthropic 腿,而本次入口 = /v1/chat/completions(转换关,egress=completions)
    sqlx::query("UPDATE channel_endpoints SET protocols = ? WHERE channel_id = ?")
        .bind(serde_json::json!(["anthropic-messages"]).to_string())
        .bind(seed.channel_id)
        .execute(&pool)
        .await
        .unwrap();
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    // CURIUM D6(CU-13):快照装载(fixture 直改库后构造,须吃真实库值而非 fallback)
    state.platform.reload_gateway_settings().await;
    let token = access_token(&state, &seed.user_id);

    let (status, body) = post(
        &state,
        "/v1/chat/completions",
        &token,
        json!({"model": "my-gpt", "messages": [{"role": "user", "content": "hi"}]}),
    )
    .await;
    assert_eq!(status, 503, "{body}");
    assert_eq!(
        body["error"]["code"], "endpoint_leg_unavailable",
        "协议作用域筛空必须是稳定码而非上游错话: {body}"
    );
    assert_eq!(
        mock.hits.load(std::sync::atomic::Ordering::SeqCst),
        0,
        "零接入点可走时不得向任何上游发出这一次请求"
    );
}

/// VELUM_V1 D1(VE-01):渠道**一行接入点都没有**而凭据可用时,旧形态造出
/// `base_url = ""` 的尝试 ⇒ 协议层 `unwrap_or(DEFAULT_BASE_URL)` 把该渠道的
/// 真实凭据发往 `api.openai.com`/`api.anthropic.com`(**凭据外泄**)。现口径 =
/// 503 `endpoint_leg_unavailable` 且零出网请求;零凭据零接入点的「免凭据通道」
/// 走驱动自描述 `fallback_base_url`,与本例严格区分。
#[tokio::test]
async fn zero_endpoint_rows_with_credential_fails_closed_without_upstream_hit() {
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let (pool, _dir) = setup_db().await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    // 渠道配一把活跃凭据,再删光接入点行 ⇒ 「有 Key 无处可发」
    hermes_router_gateway::db::channel_credentials::create(
        &pool,
        seed.channel_id,
        "only-key",
        b"cipher-placeholder",
        "hint",
    )
    .await
    .unwrap();
    for ep in hermes_router_gateway::db::channel_endpoints::list_for_channel(&pool, seed.channel_id)
        .await
        .unwrap()
    {
        hermes_router_gateway::db::channel_endpoints::delete(&pool, seed.channel_id, ep.id)
            .await
            .unwrap();
    }
    assert!(
        hermes_router_gateway::db::channel_endpoints::list_for_channel(&pool, seed.channel_id)
            .await
            .unwrap()
            .is_empty(),
        "夹具本身必须删光接入点行,否则下面什么也没测"
    );
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    // CURIUM D6(CU-13):快照装载(fixture 直改库后构造,须吃真实库值而非 fallback)
    state.platform.reload_gateway_settings().await;
    let token = access_token(&state, &seed.user_id);

    let (status, body) = post(
        &state,
        "/v1/chat/completions",
        &token,
        json!({"model": "my-gpt", "messages": [{"role": "user", "content": "hi"}]}),
    )
    .await;
    assert_eq!(status, 503, "{body}");
    assert_eq!(
        body["error"]["code"], "endpoint_leg_unavailable",
        "零接入点 + 有凭据不得以空 base_url 出网(= 发往出厂主机): {body}"
    );
    assert_eq!(
        mock.hits.load(std::sync::atomic::Ordering::SeqCst),
        0,
        "无处可发时不得把渠道凭据送往任何主机"
    );
}

/// VELUM_V1 D4(VE-05):路由腿指向已消失的行 = **数据腐坏**信号。旧形态三处
/// 裸 `continue`(不计数、不留痕)⇒ 落入无码 502,「库坏了」被伪装成「上游抖动」。
/// 现口径 = 503 `route_target_missing` + `tracing::warn` 可 grep。
#[tokio::test]
async fn dangling_route_leg_yields_stable_code() {
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let (pool, _dir) = setup_db().await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    // 正常路径级联删除不会留悬挂腿,且 FK 强制下常规 DELETE 直接 1811 —— 悬挂腿
    // 只能来自「恢复工具关 FK 写入」一类带外腐坏。本例在同一连接上关 FK 复现该态
    // (PRAGMA 在事务内是 no-op,须独立连接;sqlx 普通 execute 走 autocommit)。
    let mut conn = pool.acquire().await.unwrap();
    sqlx::query("PRAGMA foreign_keys = OFF")
        .execute(&mut *conn)
        .await
        .unwrap();
    sqlx::query("DELETE FROM physical_models WHERE id = ?")
        .bind(seed.physical_model_ids[0])
        .execute(&mut *conn)
        .await
        .unwrap();
    drop(conn);
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    // CURIUM D6(CU-13):快照装载(fixture 直改库后构造,须吃真实库值而非 fallback)
    state.platform.reload_gateway_settings().await;
    let token = access_token(&state, &seed.user_id);

    let (status, body) = post(
        &state,
        "/v1/chat/completions",
        &token,
        json!({"model": "my-gpt", "messages": [{"role": "user", "content": "hi"}]}),
    )
    .await;
    assert_eq!(status, 503, "{body}");
    assert_eq!(
        body["error"]["code"], "route_target_missing",
        "悬挂路由腿必须显式归因,不得伪装成上游故障: {body}"
    );
    assert_eq!(
        mock.hits.load(std::sync::atomic::Ordering::SeqCst),
        0,
        "数据腐坏时不得发出上游请求"
    );
}

/// OSMIUM_V1 D11(同族第二害)：凭据行**全过期**（OBSIDIAN_V2 D5 的 `list_active`
/// 按 `expires_at` 筛掉）时，旧形态以**空 api_key** 出网 ⇒ 用户读到上游 401，
/// 而「渠道其实配过凭据」这件事在数据层完全隐身。现口径 = 503 `credential_unavailable`
/// 且零出网请求。与「该渠道本就不需要凭据」（零行 = 匿名/内嵌凭据通道）严格区分。
#[tokio::test]
async fn all_credentials_expired_fails_closed_without_upstream_hit() {
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let (pool, _dir) = setup_db().await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    // 种子渠道本就**无凭据行**(custom + mock = 匿名可通 ⇒ 200 是正确行为);
    // 本例要造的是「配过凭据但全不可用」⇒ 显式落一行已过期的 OAuth 凭据。
    // (第一版写成 `UPDATE ... WHERE channel_id = ?`,匹配 0 行 ⇒ 测试假通过,
    //  被自家红信号照出 —— 登记入 §9-D。)
    let past = hermes_core_primitives::time::now_epoch() - 60;
    let row = hermes_router_gateway::db::channel_credentials::create_oauth(
        &pool,
        seed.channel_id,
        "expired-oauth",
        b"access-cipher-placeholder",
        "oauth",
        "custom",
        None,
        Some(past),
        "{}",
    )
    .await
    .unwrap();
    assert!(
        row.is_expired(hermes_core_primitives::time::now_epoch()),
        "夹具本身必须真过期,否则下面什么也没测: {row:?}"
    );
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    // CURIUM D6(CU-13):快照装载(fixture 直改库后构造,须吃真实库值而非 fallback)
    state.platform.reload_gateway_settings().await;
    let token = access_token(&state, &seed.user_id);

    let (status, body) = post(
        &state,
        "/v1/chat/completions",
        &token,
        json!({"model": "my-gpt", "messages": [{"role": "user", "content": "hi"}]}),
    )
    .await;
    assert_eq!(status, 503, "{body}");
    assert_eq!(
        body["error"]["code"], "credential_unavailable",
        "凭据全过期不得降级成空 Key 出网: {body}"
    );
    assert_eq!(
        mock.hits.load(std::sync::atomic::Ordering::SeqCst),
        0,
        "无可用凭据时不得发出这一次上游请求"
    );
}
