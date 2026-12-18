//! MENDELEVIUM_V1 D8(MD-G4):`POST /v1/embeddings` 透传腿判据。
//!
//! 覆盖:①`model` 缺失 = 400 `invalid_embeddings_request`(入口契约);
//! ②上游信封原样透传 + `usage.prompt_tokens` 强制 token 计费(实付 ≡ 应付,
//! 落账 request_path = /v1/embeddings);③零可路由腿 = 502
//! `model_no_embedding_route`(平台配置归因,不冒充上游故障)。

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::{build_app, db::virtual_models, AppState};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

async fn post(state: &AppState, token: &str, uri: &str, body: Value) -> (StatusCode, Value) {
    let mut req = Request::builder()
        .method("POST")
        .uri(uri)
        .header("content-type", "application/json");
    for (k, v) in bearer(token) {
        req = req.header(k.unwrap(), v);
    }
    let resp = build_app(state.clone())
        .oneshot(req.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

/// GET 助手(WO-150 T2 口径一致性断言用;与 post 同形)。
async fn get(state: &AppState, token: &str, uri: &str) -> (StatusCode, Value) {
    let mut req = Request::builder().method("GET").uri(uri);
    for (k, v) in bearer(token) {
        req = req.header(k.unwrap(), v);
    }
    let resp = build_app(state.clone())
        .oneshot(req.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn embeddings_missing_model_is_rejected() {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let state = build_state(
        pool.clone(),
        test_config(&pool_path(&dir)),
        mock.base_url.clone(),
    )
    .await;
    let token = access_token(&state, &seed.user_id);
    let (status, body) = post(&state, &token, "/v1/embeddings", json!({"input": "hi"})).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "invalid_embeddings_request");
}

#[tokio::test]
async fn embeddings_passthrough_bills_prompt_tokens() {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let state = build_state(
        pool.clone(),
        test_config(&pool_path(&dir)),
        mock.base_url.clone(),
    )
    .await;
    let token = access_token(&state, &seed.user_id);
    let (status, body) = post(
        &state,
        &token,
        "/v1/embeddings",
        json!({"model": "my-gpt", "input": "hello world"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // 上游信封原样透传(向量数据在库)
    assert_eq!(body["object"], "list");
    assert!(body["data"][0]["embedding"].is_array());
    assert_eq!(body["usage"]["prompt_tokens"], 7);
    state.business.reporter.flush().await.unwrap();
    let row: (i64, i64, i64, String, i64) = sqlx::query_as(
        "SELECT prompt_tokens, completion_tokens, quote_micros, request_path, status \
         FROM call_logs WHERE record_type = 'consumption' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(row.0, 7, "prompt_tokens 来自上游 usage");
    assert_eq!(row.1, 0, "embeddings 无补全轴");
    assert!(row.2 > 0, "输入价 × prompt_tokens 计费: {}", row.2);
    assert_eq!(row.3, "/v1/embeddings", "受理腿路径落账");
    assert_eq!(row.4, 1, "成功行");
    // 原价 ≡ 折后应结额(标准价单轨,倍率 1)
    let (quote, list): (i64, i64) = sqlx::query_as(
        "SELECT quote_micros, list_micros FROM call_logs \
         WHERE record_type = 'consumption' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(quote, list);
}

#[tokio::test]
async fn embeddings_without_route_is_platform_fault() {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    // 零腿平台模型:除 seed 的 my-gpt 外新建一个无路由腿模型
    virtual_models::create(&pool, "lonely", "", 1_000_000, 2_000_000, 0, "normal", true)
        .await
        .unwrap();
    let state = build_state(
        pool.clone(),
        test_config(&pool_path(&dir)),
        mock.base_url.clone(),
    )
    .await;
    let token = access_token(&state, &seed.user_id);
    let (status, body) = post(
        &state,
        &token,
        "/v1/embeddings",
        json!({"model": "lonely", "input": "hi"}),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_GATEWAY, "{body}");
    assert_eq!(body["error"]["code"], "model_no_embedding_route");
}

/// MENDELEVIUM_V1 D8(MD-G2):生产者身份 = 凭证提交者,生产收入按平台模型
/// 收购价入账;`call_logs.producer_user_id` 是方向筛选的唯一行属性。
#[tokio::test]
async fn producer_identity_is_credential_submitter() {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let state = build_state(
        pool.clone(),
        test_config(&pool_path(&dir)),
        mock.base_url.clone(),
    )
    .await;
    let token = access_token(&state, &seed.user_id);
    // 收购价 > 0(生产腿 cost > 0 才会出现身份)
    let vm = virtual_models::find_by_name(&pool, "my-gpt")
        .await
        .unwrap()
        .unwrap();
    // LAWRENCIUM_V1 D5:收购倍率 0.5 ×(生产者应收 < 消费者应付,毛利为正)
    virtual_models::set_multipliers(&pool, vm.id, 1_000_000, 500_000)
        .await
        .unwrap();
    // 种子夹具只造裸执行腿(零凭据行 = 匿名 attempt);补凭据行 + 平台侧凭证行
    // (provider_credentials 承载「提交者」= 生产者身份,与真实用户提交同形)。
    let channel_id = seed.channel_id;
    // DUBNIUM D8:夹具凭据新域重封(AAD = hermes-router:credential:{id};与运行时
    // 唯一解密入口同轨 —— 旧渠道域已在重加密钩子中清零)。
    let credential_id = hermes_router_gateway::db::channel_credentials::create(
        &pool,
        channel_id,
        "j38",
        b"placeholder",
        "••••",
    )
    .await
    .unwrap()
    .id;
    let cipher = hermes_router_platform::crypto::credential_secret::encrypt(
        TEST_CHANNEL_SECRET,
        credential_id,
        "mock-key",
    )
    .unwrap();
    let hint = hermes_router_platform::crypto::channel_secret::key_hint("mock-key");
    sqlx::query("UPDATE channel_credentials SET key_cipher = ?, key_hint = ? WHERE id = ?")
        .bind(&cipher)
        .bind(&hint)
        .bind(credential_id)
        .execute(&pool)
        .await
        .unwrap();
    ensure_instance(&pool, channel_id).await;
    let instance_id: i64 =
        sqlx::query_scalar("SELECT id FROM provider_instances WHERE channel_id = ?")
            .bind(channel_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    // UNQUADPENTIUM_V1 令④⑤:生产/消费交易要求凭证提交者 ≠ 调用者 ——
    // 调用者用自有凭证 = 调用模型(免费,零结算)。生产者 = 另一名真实用户。
    let producer = hermes_router_account::store::register_auto(&pool, "mnd-producer", None, "hash")
        .await
        .unwrap();
    sqlx::query("INSERT INTO wallets (user_id, balance_micros, updated_at) VALUES (?, 0, 0)")
        .bind(&producer.id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        // DUBNIUM_V1 D4:夹具行带专业 ID(派生单源)。
        "INSERT INTO provider_credentials \
         (credential_uid, instance_id, channel_credential_id, submitter_user_id, auth_method, created_at, updated_at) \
         VALUES (?, ?, ?, ?, 'api_key', 0, 0)",
    )
    .bind(hermes_router_gateway::db::provider_credentials::new_credential_uid())
    .bind(instance_id)
    .bind(credential_id)
    .bind(&producer.id)
    .execute(&pool)
    .await
    .unwrap();
    let submitter: Option<String> = sqlx::query_scalar(
        "SELECT submitter_user_id FROM provider_credentials ORDER BY id LIMIT 1",
    )
    .fetch_optional(&pool)
    .await
    .unwrap();
    assert!(submitter.is_some(), "凭证行须有提交者");
    let (status, body) = post(
        &state,
        &token,
        "/v1/chat/completions",
        json!({"model":"my-gpt","messages":[{"role":"user","content":"hi"}]}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    state.business.reporter.flush().await.unwrap();
    // FLEROVIUM D1/D3:一次调用两行 —— 生产行行为人 = 凭证提交者
    let row: (String, i64, i64) = sqlx::query_as(
        "SELECT user_id, quote_micros, list_micros FROM call_logs \
         WHERE record_type = 'production' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(Some(row.0), submitter, "生产身份 = 凭证提交者");
    assert!(row.1 > 0, "生产应收 = 原价 × 收购倍率: {}", row.1);
    assert!(row.2 > row.1, "原价 > 收购应收(收购倍率 < 1)");
    // WO-118 令⑩:记录层明文不污染 —— 生产行落端点与调用方 IP 真值(脱敏只在 API 层)
    let wire: (String, String) = sqlx::query_as(
        "SELECT client_ip, request_path FROM call_logs \
         WHERE record_type = 'production' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(!wire.0.is_empty(), "生产行 client_ip = 调用方真值");
    assert!(!wire.1.is_empty(), "生产行 request_path = 端点真值");
    let consumption: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM call_logs WHERE record_type = 'consumption'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(consumption > 0, "消费记录必须同在");
}

// ─── WO-149 T3(业主令②):own 调用一等公民 —— 终态不得残留消费/生产行 ───

fn chat_body(stream: bool) -> Value {
    json!({"model": "my-gpt", "stream": stream,
           "messages": [{"role": "user", "content": "hi"}]})
}

/// 夹具:凭证提交者 = 调用者本人(own 场景;其余同 producer_identity 测试)。
async fn seed_own_credential(pool: &sqlx::SqlitePool, seed: &Seed) {
    let vm = virtual_models::find_by_name(pool, "my-gpt")
        .await
        .unwrap()
        .unwrap();
    virtual_models::set_multipliers(pool, vm.id, 1_000_000, 500_000)
        .await
        .unwrap();
    let credential_id = hermes_router_gateway::db::channel_credentials::create(
        pool,
        seed.channel_id,
        "own-cred",
        b"placeholder",
        "••••",
    )
    .await
    .unwrap()
    .id;
    let cipher = hermes_router_platform::crypto::credential_secret::encrypt(
        TEST_CHANNEL_SECRET,
        credential_id,
        "mock-key",
    )
    .unwrap();
    let hint = hermes_router_platform::crypto::channel_secret::key_hint("mock-key");
    sqlx::query("UPDATE channel_credentials SET key_cipher = ?, key_hint = ? WHERE id = ?")
        .bind(&cipher)
        .bind(&hint)
        .bind(credential_id)
        .execute(pool)
        .await
        .unwrap();
    ensure_instance(pool, seed.channel_id).await;
    let instance_id: i64 =
        sqlx::query_scalar("SELECT id FROM provider_instances WHERE channel_id = ?")
            .bind(seed.channel_id)
            .fetch_one(pool)
            .await
            .unwrap();
    sqlx::query(
        "INSERT INTO provider_credentials \
         (credential_uid, instance_id, channel_credential_id, submitter_user_id, auth_method, created_at, updated_at) \
         VALUES (?, ?, ?, ?, 'api_key', 0, 0)",
    )
    .bind(hermes_router_gateway::db::provider_credentials::new_credential_uid())
    .bind(instance_id).bind(credential_id).bind(&seed.user_id)
    .execute(pool).await.unwrap();
}

async fn assert_only_own_rows(pool: &sqlx::SqlitePool) {
    // WO-155 T3:own 调用 = consumption + 归属 own,不再有第三类型/生产行。
    let stale: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM call_logs WHERE record_type = 'production'")
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(stale, 0, "own 调用终态不得残留生产行");
    // WO-150 T1(业主令②③)+ T3:own 调用**每请求恰一条**记录
    // (混合 failover 也收敛单行)。
    let dupes: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM (SELECT request_id FROM call_logs \
         WHERE credential_ownership = 'own' GROUP BY request_id HAVING COUNT(*) > 1)",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(dupes, 0, "own 调用每请求只允许一条记录");
    let own: (i64, i64, i64) = sqlx::query_as(
        "SELECT COUNT(*), COALESCE(MAX(quote_micros),0), COALESCE(MAX(list_micros),0) \
         FROM call_logs WHERE credential_ownership = 'own'",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    assert!(own.0 >= 1, "调用模型(own)行必须在册");
    assert_eq!(own.1, 0, "own 免费:零应结");
    assert_eq!(own.2, 0, "own 免费:零原价");
}

#[tokio::test]
async fn own_call_success_leaves_only_own_rows() {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let state = build_state(
        pool.clone(),
        test_config(&pool_path(&dir)),
        mock.base_url.clone(),
    )
    .await;
    let token = access_token(&state, &seed.user_id);
    seed_own_credential(&pool, &seed).await;
    let (status, body) = post(&state, &token, "/v1/chat/completions", chat_body(false)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    state.business.reporter.flush().await.unwrap();
    assert_only_own_rows(&pool).await;
    // WO-150 T2(业主令②⑦):summary(all) 三向分解 ⇄ 明细(all) 同窗一致 ——
    // own 调用只进「调用模型」,不进消费/生产。
    let (_, summary) = get(&state, &token, "/api/v1/usage/summary?direction=all").await;
    assert_eq!(
        summary["called"]["calls"], 1,
        "own 调用计入调用模型: {summary}"
    );
    assert_eq!(summary["consumed"]["calls"], 0, "own 不进消费: {summary}");
    assert_eq!(summary["produced"]["calls"], 0, "own 不进生产: {summary}");
    let (_, logs) = get(&state, &token, "/api/v1/usage/logs?direction=all").await;
    assert_eq!(logs["total"], 1, "own 调用明细仅一条: {logs}");
    // WO-155 T3:own = consumption + 归属 own(方向标注 called),不再是第三类型。
    assert_eq!(logs["data"][0]["record_type"], "consumption", "{logs}");
    assert_eq!(logs["data"][0]["direction"], "called", "{logs}");
}

/// 中断的自有凭证调用同样改判 `own`(interrupt 与 finalize 同律);
/// 旧形中断径不改判 ⇒ own 调用永久残留为消费+生产行(业主所见类型错乱)。
#[tokio::test]
async fn own_call_interrupted_leaves_only_own_rows() {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::StreamHang).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let state = build_state(
        pool.clone(),
        test_config(&pool_path(&dir)),
        mock.base_url.clone(),
    )
    .await;
    let token = access_token(&state, &seed.user_id);
    seed_own_credential(&pool, &seed).await;
    let resp = build_app(state.clone())
        .oneshot(
            Request::post("/v1/chat/completions")
                .header("content-type", "application/json")
                .header("authorization", format!("Bearer {token}"))
                .body(Body::from(chat_body(true).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let mut body = resp.into_body();
    // 读首帧即弃 = 客户端断连(上游挂起,终止符永不到)
    let _ = BodyExt::frame(&mut body).await;
    drop(body);
    // Drop 兜底经泵任务/写者送达;稍候再 flush,防「还没入队」竞态
    tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    state.business.reporter.flush().await.unwrap();
    assert_only_own_rows(&pool).await;
    let row: (i64, Option<String>) = sqlx::query_as(
        "SELECT status, error_code FROM call_logs WHERE credential_ownership = 'own' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool).await.unwrap();
    assert_eq!(row.0, 0, "中断 own 行 = 失败终态");
    assert_eq!(
        row.1.as_deref(),
        Some("client_disconnected"),
        "归因 = 客户端断连"
    );
}
