//! 网关端到端:chat completions、强制计费、权益校验、流式、限流(BP §6/§9)。

#![allow(unused_imports, dead_code, unused_variables)]

mod common;

use axum::body::Body;
use axum::http::Request;
use common::*;
use hermes_router_gateway::{
    build_app,
    db::{channel_endpoints, channels, physical_models, users, virtual_models},
    AppState,
};
use http_body_util::BodyExt;
use serde_json::json;
use std::sync::atomic::Ordering;
use tower::ServiceExt;

async fn chat(state: &AppState, token: &str, body: serde_json::Value) -> axum::response::Response {
    let mut req = Request::builder()
        .method("POST")
        .uri("/v1/chat/completions")
        .header("content-type", "application/json");
    for (k, v) in bearer(token) {
        req = req.header(k.unwrap(), v);
    }
    build_app(state.clone())
        .oneshot(req.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap()
}

async fn json_body(resp: axum::response::Response) -> serde_json::Value {
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn chat_completions_success_bills_and_logs() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    let token = access_token(&state, &seed.user_id);

    let resp = chat(
        &state,
        &token,
        json!({"model":"my-gpt","messages":[{"role":"user","content":"hi"}]}),
    )
    .await;
    assert_eq!(resp.status(), 200);
    let body = json_body(resp).await;
    assert_eq!(body["object"], "chat.completion");
    assert_eq!(body["choices"][0]["message"]["content"], "hello");
    assert_eq!(body["usage"]["total_tokens"], 18);

    // 强制计费:call_logs 落一行,含 latency_ms、cost_micros、total_tokens(BP §4/§8.2)
    state.business.reporter.flush().await.unwrap();
    let row: (i64, i64, i64, i64, Option<i64>, Option<i64>, i64) = sqlx::query_as(
        "SELECT prompt_tokens, completion_tokens, total_tokens, quote_micros, latency_ms, ttft_ms, status \
         FROM call_logs WHERE user_id = ?",
    )
    .bind(&seed.user_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(row.0, 10);
    assert_eq!(row.1, 8);
    assert_eq!(row.2, 18);
    // CALIBER_V1 G3 + AURUM_V1 D1:cost = ((10−6)/1M)×10 + (8/1M)×30 + (6/1M)×2
    // = 0.000292 USD = 292 micros(金额持久化整数 micro-USD 单源)
    assert_eq!(row.3, 292, "quote_micros {0}", row.3);
    assert!(row.4.unwrap() >= 0, "latency_ms must be recorded");
    // HORIZON_V1 D11 / V-6:非流式无首 Token 语义 → ttft_ms 恒 NULL(禁 0)
    assert_eq!(row.5, None, "非流式行 ttft_ms 必须 NULL");
    assert_eq!(row.6, 1, "APOGEE V2:status 整数轨(1 = success)");
    // OSMIUM_V1 D10(业主要求⑩):耗时 = 网关受理→落账,与延迟(上游段)是两枚
    // 独立度量;起点更早 ⇒ 结构上 duration ≥ latency,等号仅在零排队时成立。
    let duration: Option<i64> =
        sqlx::query_scalar("SELECT duration_ms FROM call_logs WHERE user_id = ?")
            .bind(&seed.user_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let duration = duration.expect("OSMIUM D10:成功行 duration_ms 必须有值");
    assert!(
        duration >= row.4.unwrap(),
        "耗时 {duration}ms 不得小于延迟 {}ms(受理锚点早于上流锚点)",
        row.4.unwrap()
    );
    assert_eq!(mock.hits.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn chat_completions_requires_auth() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool, cfg, mock.base_url).await;
    let resp = build_app(state)
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/chat/completions")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({"model":"my-gpt","messages":[{"role":"user","content":"hi"}]})
                        .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), 401);
}

#[tokio::test]
async fn chat_completions_model_not_in_plan_is_404() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    let token = access_token(&state, &seed.user_id);

    let resp = chat(
        &state,
        &token,
        json!({"model":"nope","messages":[{"role":"user","content":"hi"}]}),
    )
    .await;
    assert_eq!(resp.status(), 404);
    // 权益失败也记错误日志(BP §6.2 任何调用都无法绕过)
    state.business.reporter.flush().await.unwrap();
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM call_logs WHERE status = 0")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(n, 1);
}

#[tokio::test]
async fn chat_completions_unknown_model_is_404() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    // 无任何模型种子 → 目录为空 → 未知模型 404(TOPAZ_V1 D2 后不再 403)
    let user = users::register_auto(&pool, "bob", Some("bob@x.com"), "h")
        .await
        .unwrap();
    let token = access_token(&state, &user.id);
    let resp = chat(
        &state,
        &token,
        json!({"model":"my-gpt","messages":[{"role":"user","content":"hi"}]}),
    )
    .await;
    assert_eq!(resp.status(), 404);
}

#[tokio::test]
async fn streaming_passthrough_and_bills() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    let token = access_token(&state, &seed.user_id);

    let resp = chat(
        &state,
        &token,
        json!({"model":"my-gpt","messages":[{"role":"user","content":"hi"}],"stream":true}),
    )
    .await;
    assert_eq!(resp.status(), 200);
    assert!(resp
        .headers()
        .get("content-type")
        .unwrap()
        .to_str()
        .unwrap()
        .starts_with("text/event-stream"));
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let text = String::from_utf8_lossy(&bytes).to_string();
    assert!(text.contains("data: [DONE]"), "{text}");

    state.business.reporter.flush().await.unwrap();
    let (status, total, ttft, latency, duration): (i64, i64, Option<i64>, Option<i64>, Option<i64>) =
        sqlx::query_as(
            "SELECT status, total_tokens, ttft_ms, latency_ms, duration_ms FROM call_logs WHERE user_id = ?",
        )
    .bind(&seed.user_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status, 1, "APOGEE V2:status 整数轨");
    assert_eq!(total, 18);
    // HORIZON_V1 D11:流式首个内容帧(mock 首帧即 delta content)→ ttft_ms 必落值;
    // 与 latency_ms 同一 Instant 起点 → ttft ≤ latency(BIL-01/03 口径)
    let ttft = ttft.expect("流式行 ttft_ms 必须有值(首个内容帧闩锁)");
    assert!(ttft >= 0, "V-6:ttft_ms 禁负值");
    let latency = latency.expect("流式行 latency_ms 必须有值");
    assert!(
        ttft <= latency,
        "TTFT {ttft}ms 不得超过总耗时 {latency}ms(同一 Instant 起点)"
    );
    // OSMIUM_V1 D10:三枚度量在同一行内必须有序且互不冒充
    // (首字 ≤ 延迟(上游段) ≤ 耗时(受理→落账))。
    let duration = duration.expect("OSMIUM D10:流式行 duration_ms 必须有值");
    assert!(
        latency <= duration,
        "延迟 {latency}ms 不得大于耗时 {duration}ms(起点不同,禁同值并呈)"
    );
}

#[tokio::test]
async fn failover_retries_next_candidate_on_5xx() {
    let (pool, _dir) = setup_db().await;
    // 两台物理模型:第一台指向 fail mock,第二台指向 ok mock
    let fail = spawn_mock_upstream(MockMode::Fail).await;
    let ok = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &fail.base_url, "failover", 1).await;
    // 追加一台 ok 物理模型(优先级更低;接入点=第二渠道指向 ok mock)
    let ok_channel = channels::create(&pool, "openai-ok", &seed.user_id, "", true, "[]")
        .await
        .unwrap();
    // C5 ghost-audit 收口(S10/G14):候选腿必须有实例行(可服务集 = 目录可见集,
    // ROUTABLE_WHERE 的 JOIN 同尺)—— 旧夹具第二渠道无实例行 = agnes 幽灵形态。
    ensure_instance(&pool, ok_channel.id).await;
    // RECTIFY_V1:接入点驻子表(008)
    channel_endpoints::create(&pool, ok_channel.id, &ok.base_url, 100, true)
        .await
        .unwrap();
    let pm = physical_models::create(&pool, ok_channel.id, "gpt-4o-ok", &json!({}), true)
        .await
        .unwrap();
    virtual_models::create_route(&pool, seed.virtual_model_id, pm.id, 100, 9, true)
        .await
        .unwrap();
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, ok.base_url.clone()).await;
    let token = access_token(&state, &seed.user_id);

    let resp = chat(
        &state,
        &token,
        json!({"model":"my-gpt","messages":[{"role":"user","content":"hi"}]}),
    )
    .await;
    assert_eq!(
        resp.status(),
        200,
        "failover should recover on second candidate"
    );
    assert_eq!(fail.hits.load(Ordering::SeqCst), 1);
    assert_eq!(ok.hits.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn list_models_returns_catalog_virtual_models() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool, cfg, mock.base_url).await;
    let token = access_token(&state, &seed.user_id);
    let mut req = Request::builder().uri("/v1/models");
    for (k, v) in bearer(&token) {
        req = req.header(k.unwrap(), v);
    }
    let resp = build_app(state)
        .oneshot(req.body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    let body = json_body(resp).await;
    assert_eq!(body["object"], "list");
    assert_eq!(body["data"][0]["id"], "my-gpt");
}

/// TOPAZ_V1 D2 / V303(AC-04):目录开放 —— 无订阅仍可见全部可服务模型。
/// V16「订阅即目录」退役前,清掉订阅后 `/v1/models` 会返回空集。
#[tokio::test]
async fn list_models_open_catalog_without_subscription() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    // FERRUM_V1 D5(ADR-FR-10):订阅族 6 表已随 2076 归档-DROP ⇒ 旧「清订阅」
    // 前置动作物理消失;本用例保留为**开放目录**回归位(零订阅概念的目录面)。
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool, cfg, mock.base_url).await;
    let token = access_token(&state, &seed.user_id);
    let mut req = Request::builder().uri("/v1/models");
    for (k, v) in bearer(&token) {
        req = req.header(k.unwrap(), v);
    }
    let resp = build_app(state)
        .oneshot(req.body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    let body = json_body(resp).await;
    assert_eq!(body["object"], "list");
    assert_eq!(
        body["data"][0]["id"], "my-gpt",
        "无订阅仍可见可服务模型(V16 退役)"
    );
}

/// TOPAZ_V1 D2 / V303(AC-05):无订阅用户可调用平台模型(V16 授权前置退役)。
#[tokio::test]
async fn chat_completions_without_subscription_is_allowed() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    // FERRUM_V1 D5:订阅表归档-DROP(同上一用例);保留为**无授权前置**回归位。
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool, cfg, mock.base_url).await;
    let token = access_token(&state, &seed.user_id);
    let resp = chat(
        &state,
        &token,
        json!({"model":"my-gpt","messages":[{"role":"user","content":"hi"}]}),
    )
    .await;
    assert_eq!(resp.status(), 200, "无订阅不再 403 insufficient_quota");
}
