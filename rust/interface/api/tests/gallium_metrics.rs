//! GALLIUM_V1 批次二验收(任务书 `历史任务书` §8):
//! TTFT 锚点(D4/AC-06)· 成功行尝试轨迹(D3/AC-07)· 估算诚实位(D9/AC-08)·
//! 失败行尝试耗时(D3/AC-09)· 迁移 048(AC-10)· 断连估算档(D13/AC-17)。
//!
//! 判据全部是**行为级**:`call_logs` 行的三个延迟值、轨迹串、诚实位与计费,
//! 不量代码形状。写入侧锚点与估算档的语义权威 = `docs/TERMS.md` §13。

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::{build_app, db::users, AppState};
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
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        // GERMANIUM_V1 AC-01:真实客户端恒带 UA ⇒ 测试客户端也带,采集链才可失败
        .header("user-agent", "germanium-test-client/1");
    for (k, v) in bearer(token) {
        builder = builder.header(k.unwrap(), v);
    }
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

fn chat_body(stream: bool) -> Value {
    json!({"model": "my-gpt", "stream": stream,
           "messages": [{"role": "user", "content": "hi"}]})
}

async fn req_raw(state: &AppState, token: &str, body: Value) -> (StatusCode, axum::body::Body) {
    let resp = build_app(state.clone())
        .oneshot(
            Request::post("/v1/chat/completions")
                .header("content-type", "application/json")
                .header("authorization", format!("Bearer {token}"))
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    (resp.status(), resp.into_body())
}

/// 最近一行明细(落账走 reporter 批量轨:读前先 flush)。
async fn last_row(state: &AppState, pool: &sqlx::SqlitePool, user_id: &str) -> (i64, i64, i64) {
    state.business.reporter.flush().await.unwrap();
    sqlx::query_as(
        "SELECT status, COALESCE(prompt_tokens, -1), COALESCE(completion_tokens, -1) \
         FROM call_logs WHERE user_id = ? ORDER BY id DESC LIMIT 1",
    )
    .bind(user_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// AC-06(D4 / V149):TTFT 锚点 = **出站发送**(含建连+TTFB 段)。
///
/// mock 在响应头之前延迟 400ms —— 旧锚点(响应头已收后才起表)测到 ttft≈0,
/// 生产实测低估两个数量级(GP-08)。新语义三名三值且互异:
/// `ttft ≤ latency ≤ duration`(起点依次推迟、终点同刻,构造保证)。
#[tokio::test]
async fn gallium_ttft_anchor_includes_connection_phase() {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::StreamSlow).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let user = access_token(&state, &seed.user_id);

    let (status, body) = req_raw(&state, &user, chat_body(true)).await;
    assert_eq!(status, StatusCode::OK);
    let text = String::from_utf8_lossy(&body.collect().await.unwrap().to_bytes()).to_string();
    assert!(text.contains("[DONE]"), "流必须正常收尾: {text}");

    state.business.reporter.flush().await.unwrap();
    let row: (Option<i64>, Option<i64>, Option<i64>, i64, Option<i64>) = sqlx::query_as(
        "SELECT ttft_ms, latency_ms, duration_ms, status, stream FROM call_logs \
         WHERE user_id = ? ORDER BY id DESC LIMIT 1",
    )
    .bind(&seed.user_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let (ttft, latency, duration, status, stream) = row;
    assert_eq!(status, 1, "流正常收尾 = 成功行");
    // SELENIUM_V1 D5(V177):流式行 stream = 1(旧形态无此列;置位在 wrap_stream 单点)
    assert_eq!(stream, Some(1), "流式行必须带 stream=1");
    let ttft = ttft.expect("流式行 ttft 必非空");
    let latency = latency.expect("流式行 latency 必非空");
    let duration = duration.expect("duration 必非空");
    assert!(
        ttft >= 300,
        "TTFT 锚点必须含建连+TTFB 段(mock 延迟 400ms;旧锚点测到 ≈0ms): {ttft}"
    );
    assert!(
        latency >= ttft,
        "latency(出站发送→流尾)≥ ttft(出站发送→首帧),同锚构造保证: {latency} < {ttft}"
    );
    assert!(
        duration >= latency,
        "duration(受理→终态)≥ latency(出站发送→流尾): {duration} < {latency}"
    );
}

/// AC-04(GERMANIUM D1 / V156):failover 成功行必须与其它终态**同维** ——
/// 携带客户端上下文(UA)与上游请求 ID,且 latency_ms = 成功腿耗时。
///
/// 原靶(行级尝试轨迹列)按业主令① 退役:两枚指标不得半接线 ⇒ 同批物理删除,
/// 本用例改钉「新两列在成功腿真的落库」这一条可失败判据(mock 上游被贴了
/// `x-request-id`;删掉驱动采头一行,本断言当场红)。
#[tokio::test]
async fn gallium_failover_success_row_carries_context() {
    let (pool, dir) = setup_db().await;
    let broken = spawn_mock_upstream(MockMode::Fail).await;
    let healthy = spawn_mock_upstream(MockMode::Ok).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, broken.base_url.clone()).await;
    let seed = seed_full(&pool, &broken.base_url, "priority_weight", 1).await;
    let second = add_leg(&pool, seed.virtual_model_id, &healthy.base_url, 1).await;
    let user = access_token(&state, &seed.user_id);

    let (status, body) = req(
        &state,
        "POST",
        "/v1/chat/completions",
        &user,
        Some(chat_body(false)),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    state.business.reporter.flush().await.unwrap();
    // (status, upstream_request_id, user_agent, latency_ms, usage_estimated,
    //  request_path, stream, reasoning_effort) —— 后三枚 = SELENIUM_V1 D5/V177
    type LedgerRow = (
        i64,
        Option<String>,
        String,
        Option<i64>,
        i64,
        String,
        Option<i64>,
        Option<String>,
    );
    let row: LedgerRow = sqlx::query_as(
        "SELECT status, upstream_request_id, user_agent, latency_ms, usage_estimated, \
             request_path, stream, reasoning_effort \
             FROM call_logs WHERE user_id = ? ORDER BY id DESC LIMIT 1",
    )
    .bind(&seed.user_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let (status, rid, user_agent, latency, estimated, request_path, stream, effort) = row;
    assert_eq!(status, 1);
    assert_eq!(
        rid.as_deref(),
        Some("mock-upstream-rid-1"),
        "AC-02:成功行必须记上游请求 ID"
    );
    assert_eq!(
        user_agent, "germanium-test-client/1",
        "AC-01:UA 原样随行落库(截断只在上限之外)"
    );
    // SELENIUM_V1 D5(V177,业主令④):非流式行三伴随 —— 路径 = 受理腿常量、
    // stream = 0、未要求推理档 = NULL(不伪造)。
    assert_eq!(request_path, "/v1/chat/completions", "受理腿路径随行");
    assert_eq!(stream, Some(0), "非流式行 stream=0");
    assert_eq!(effort, None, "未要求推理档 = NULL");
    let _ = second;
    assert!(
        latency.is_some(),
        "成功行 latency = 成功腿耗时(存在性;本地 mock 可亚毫秒)"
    );
    assert_eq!(estimated, 0, "Ok 形态带 usage 帧 = 精确行");
}

/// AC-08(D9 / V150 / 迁移 048):估算诚实位 —— 估算行 1、精确行 0,
/// `/v1` 与 `/admin` 明细行出参可见。
#[tokio::test]
async fn gallium_usage_estimated_bit_and_contract() {
    let (pool, dir) = setup_db().await;
    let nousage = spawn_mock_upstream(MockMode::NoUsage).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, nousage.base_url.clone()).await;
    // root 先于 seed 注册 = 首用户成管(首用户成管策略,iam::store::register)
    let root = users::register_auto(&pool, "root", Some("root@x.com"), "hash")
        .await
        .unwrap();
    let admin = access_token(&state, &root.id);
    let seed = seed_full(&pool, &nousage.base_url, "priority_weight", 1).await;
    let user = access_token(&state, &seed.user_id);

    // ① 整份无 usage：未知量为零，不估字符。
    let (status, body) = req(
        &state,
        "POST",
        "/v1/chat/completions",
        &user,
        Some(chat_body(false)),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, prompt, completion) = last_row(&state, &pool, &seed.user_id).await;
    assert_eq!(status, 1);
    let estimated: i64 = sqlx::query_scalar(
        "SELECT usage_estimated FROM call_logs WHERE user_id = ? ORDER BY id DESC LIMIT 1",
    )
    .bind(&seed.user_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((prompt, completion), (0, 0), "NoUsage 不估字符");
    assert_eq!(estimated, 1, "缺 usage 的不可靠计量标志保真");
    let cost: i64 = sqlx::query_scalar("SELECT SUM(quote_micros) FROM call_logs WHERE user_id = ?")
        .bind(&seed.user_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(cost, 0, "无可靠 usage 不收 token 费用");

    // ② /v1 明细出参可见(计量位,非归因位 —— 不在 V146 禁入集)
    let (_, body) = req(&state, "GET", "/api/v1/usage/logs", &user, None).await;
    assert_eq!(
        body["data"][0]["usage_estimated"].as_i64(),
        Some(1),
        "/v1 logs 行必须附带 usage_estimated: {}",
        body["data"][0]
    );

    // ③ /admin 明细出参可见
    let (_, body) = req(&state, "GET", "/api/v1/admin/usage/logs", &admin, None).await;
    assert_eq!(
        body["data"][0]["usage_estimated"].as_i64(),
        Some(1),
        "/admin logs 行必须附带 usage_estimated: {}",
        body["data"][0]
    );

    // ④ 精确行(带 usage 帧)诚实位 = 0(停用估算腿,路由落到 Ok 腿)
    let ok = spawn_mock_upstream(MockMode::Ok).await;
    let _second = add_leg(&pool, seed.virtual_model_id, &ok.base_url, 1).await;
    sqlx::query("UPDATE physical_models SET is_active = 0 WHERE id = ?1")
        .bind(seed.physical_model_ids[0])
        .execute(&pool)
        .await
        .unwrap();
    let (status, body) = req(
        &state,
        "POST",
        "/v1/chat/completions",
        &user,
        Some(chat_body(false)),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    state.business.reporter.flush().await.unwrap();
    let estimated: i64 = sqlx::query_scalar(
        "SELECT usage_estimated FROM call_logs WHERE user_id = ? ORDER BY id DESC LIMIT 1",
    )
    .bind(&seed.user_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(estimated, 0, "精确行不得带诚实位");
}

/// AC-09(D3 / V-012):失败行 `latency_ms` = **该次失败尝试**的实测耗时;
/// exhausted / 终臂行(无单次尝试可指)保持 NULL,宁缺毋造。
///
/// 生产取证:失败行 latency 仅 845/20 024 有值(恰 = Drop 路径),失败半边的
/// 腿级延迟分析结构性缺失(GP-07 同源)。mock 先延迟 350ms 再回非换腿 4xx
/// ⇒ inline 落账,latency ≥ 250ms;500(换腿)耗尽终臂行 latency NULL。
#[tokio::test]
async fn gallium_failure_row_carries_attempt_duration() {
    let (pool, dir) = setup_db().await;
    // ① inline 落账(非换腿 4xx):latency = 尝试实测(含 mock 的 350ms 延迟段)
    let slow400 = spawn_mock_upstream(MockMode::SlowClient400).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, slow400.base_url.clone()).await;
    let seed = seed_full(&pool, &slow400.base_url, "priority_weight", 1).await;
    let user = access_token(&state, &seed.user_id);

    let (status, _) = req(
        &state,
        "POST",
        "/v1/chat/completions",
        &user,
        Some(chat_body(false)),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    state.business.reporter.flush().await.unwrap();
    // 2026-12-12 业主令②:上下文超限 = 用户责任 ⇒ 不换腿，inline 落账；
    // latency = 本次尝试实测（旧令③「非 200 一律重匹配」已改判）。
    let row: (Option<i64>, Option<i64>, Option<String>) = sqlx::query_as(
        "SELECT latency_ms, duration_ms, upstream_request_id FROM call_logs \
         WHERE user_id = ? ORDER BY id DESC LIMIT 1",
    )
    .bind(&seed.user_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        row.0.is_some_and(|ms| ms >= 250),
        "用户责任 4xx 不换腿，latency = 尝试实测"
    );
    let duration = row.1.expect("终臂行 duration = 受理→终态实测,不得恒 NULL");
    assert!(
        duration >= 250,
        "duration 必须含 mock 的 350ms 延迟段: {duration}"
    );
    assert_eq!(
        row.2.as_deref(),
        Some("mock-upstream-rid-1"),
        "AC-02:上游被拒的应答同样带单号(4xx 腿)"
    );
    let attempt_ms: Option<i64> = sqlx::query_scalar(
        "SELECT m.elapsed_ms FROM call_matches m \
         WHERE m.request_id = (SELECT request_id FROM call_logs WHERE user_id = ? ORDER BY id DESC LIMIT 1) \
           AND m.attempt_no = 1",
    )
    .bind(&seed.user_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        attempt_ms.unwrap_or(0) >= 250,
        "令③:失败尝试实测耗时落 call_matches.elapsed_ms(轨迹单源): {attempt_ms:?}"
    );

    // ② 终臂行(换腿型失败耗尽):attempt_ms = None ⇒ latency NULL,轨迹仍在
    // (独立库:seed_full 硬编码用户名,同库双种会撞唯一约束)
    let (pool2, _dir2) = setup_db().await;
    let failing = spawn_mock_upstream(MockMode::Fail).await;
    let cfg2 = test_config(&pool_path(&_dir2));
    let state2 = build_state(pool2.clone(), cfg2, failing.base_url.clone()).await;
    let seed2 = seed_full(&pool2, &failing.base_url, "priority_weight", 1).await;
    let user2 = access_token(&state2, &seed2.user_id);
    let (status, _) = req(
        &state2,
        "POST",
        "/v1/chat/completions",
        &user2,
        Some(chat_body(false)),
    )
    .await;
    // OGANESSON_V1 T3.4:上游 5xx → 网关自有 502。
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    state2.business.reporter.flush().await.unwrap();
    let row: (Option<i64>, Option<i64>, Option<String>, Option<i64>) = sqlx::query_as(
        "SELECT latency_ms, duration_ms, upstream_request_id, channel_id FROM call_logs \
         WHERE user_id = ? ORDER BY id DESC LIMIT 1",
    )
    .bind(&seed2.user_id)
    .fetch_one(&pool2)
    .await
    .unwrap();
    assert_eq!(
        row.0, None,
        "终臂行(候选全灭)latency 必须保持 NULL(宁缺毋造)"
    );
    assert!(row.1.is_some(), "duration 必在");
    assert_eq!(
        row.2.as_deref(),
        Some("mock-upstream-rid-1"),
        "终臂行同样记上游单号(最后一个产出错误的上游)"
    );
    assert!(
        row.3.is_some(),
        "终臂 last_leg 归因维持(CADMIUM AC-05 回归)"
    );
}

/// AC-10(迁移 048):列在位、账本版本 = 48、存量行默认 0。
#[tokio::test]
async fn gallium_migration_048_estimated_column() {
    let (pool, _dir) = setup_db().await;
    let cols: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM pragma_table_info('call_logs') WHERE name = 'usage_estimated'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cols, 1, "迁移 048 必须落 usage_estimated 列");
    // UNQUADBIUM 令③:代次封印断言(user_version = SCHEMA_GENERATION)
    let version: i64 = sqlx::query_scalar("PRAGMA user_version")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        version,
        hermes_router_gateway::db_init::SCHEMA_GENERATION,
        "库代次必须与常量同源(基线压扁后唯一事实源)"
    );
    let nonzero: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM call_logs WHERE usage_estimated != 0")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(nonzero, 0, "存量行默认 0(宁缺毋造)");
}

/// 客户端断连保留失败归域；按已透传字符**估算 completion**，并按 2026-12-12
/// 业主令②对已交付用量计费（失败行仍 `status=0` / `usage_estimated=1`）。
/// 存量行不改写。
#[tokio::test]
async fn gallium_disconnect_bills_delivered_usage() {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::StreamHang).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let user = access_token(&state, &seed.user_id);

    // 存量哨兵:旧行(旧代码写的零断连行)不得被新写入改写(不回填)
    sqlx::query(
        "WITH wo121_fixture(f0,f1,f2,f3,f4,f5,f6,f7,f8,f9,f10,f11,f12,f13,f14) AS (VALUES ('legacy-row', ?1, ?2, 0, 0, 0, 0, 0, 0, 'client disconnected mid-stream',           NULL, NULL, '', 0, 0)) INSERT INTO call_logs (request_id,user_id,virtual_model_id,prompt_tokens,completion_tokens,total_tokens,cached_tokens,quote_micros,status,error_message,error_code,error_source,client_ip,created_at,usage_estimated,record_type,attempt_no,started_at,started_at_source,finished_at,settlement_ref) SELECT f0,f1,f2,f3,f4,f5,f6,f7,f8,f9,f10,f11,f12,f13,f14,'consumption',0,f13,'unknown',f13,NULL FROM wo121_fixture",
    )
    .bind(&seed.user_id)
    .bind(seed.virtual_model_id)
    .execute(&pool)
    .await
    .unwrap();

    // 客户端拿到首帧后**弃体** = 生产断连形态(上游还在产出,客户端不消费了)
    let (status, body) = req_raw(&state, &user, chat_body(true)).await;
    assert_eq!(status, StatusCode::OK);
    let mut body = body;
    let first = BodyExt::frame(&mut body).await.unwrap().unwrap();
    let sent = String::from_utf8_lossy(first.data_ref().unwrap()).to_string();
    assert!(sent.contains("hi"), "首帧必须已透传: {sent}");
    drop(body);
    // Drop 兜底经 spawn 送达 reporter;稍候再 flush,防「还没入队」竞态
    tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    state.business.reporter.flush().await.unwrap();

    let row: (i64, String, String, i64, i64, i64, i64) = sqlx::query_as(
        "SELECT status, error_code, error_source, prompt_tokens, completion_tokens, \
         quote_micros, usage_estimated FROM call_logs \
         WHERE user_id = ? AND request_id != 'legacy-row' ORDER BY id DESC LIMIT 1",
    )
    .bind(&seed.user_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let (status, code, source, prompt, completion, cost, estimated) = row;
    assert_eq!(
        (status, code.as_str(), source.as_str()),
        (0, "client_disconnected", "client")
    );
    assert!(prompt > 0, "断连 prompt 由请求体估算");
    assert!(completion > 0, "断连按已透传字符估算 completion(142 批令⑤)");
    assert_eq!(estimated, 1, "断连缺 usage，保留不可靠计量标志");
    assert!(
        cost > 0,
        "2026-12-12 令②:成功响应已建立后断连，已交付用量仍产生支出"
    );
    let charged: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM wallet_transactions WHERE kind IN ('usage', 'producer_income')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(charged >= 1, "断连已交付用量必须产生扣款");

    // 存量行零改写
    let legacy: (i64, i64) = sqlx::query_as(
        "SELECT usage_estimated, COALESCE(completion_tokens, 0) FROM call_logs \
         WHERE request_id = 'legacy-row'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(legacy, (0, 0), "历史行不回填(宁缺毋造)");
}

/// WO-149 T2(settle 竞态根修,业主令①):客户端**收完全部帧后**立即弃体
/// (SSE 客户端的正常收尾形态)⇒ 行必须记 SUCCESS(协议终止符已见,usage
/// 取上游自报),不得误记 client_disconnected。旧形把流尾 finalize 拴在
/// 连接寿命上,本窗口被掐断 → 生产「200 中断」↔「200 成功」交替(根因 A1b)。
#[tokio::test]
async fn gallium_disconnect_after_terminal_records_success() {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::StreamSlow).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let user = access_token(&state, &seed.user_id);

    let (status, body) = req_raw(&state, &user, chat_body(true)).await;
    assert_eq!(status, StatusCode::OK);
    let mut body = body;
    // 读到流自然结束:终止符([DONE])与 usage 帧全部送达客户端
    loop {
        match BodyExt::frame(&mut body).await {
            Some(Ok(frame)) => assert!(!frame.data_ref().unwrap().is_empty()),
            Some(Err(e)) => panic!("流读取失败: {e}"),
            None => break,
        }
    }
    // 终止符后立即弃体 = 竞态窗口(末字节已发 ⇄ finalize 落库)
    drop(body);
    // finalize 在泵任务中收尾;稍候再 flush,防「还没入队」竞态
    tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    state.business.reporter.flush().await.unwrap();

    let row: (i64, Option<String>, Option<String>, i64, i64, i64, i64) = sqlx::query_as(
        "SELECT status, error_code, error_source, prompt_tokens, completion_tokens, \
         upstream_bytes, downstream_bytes FROM call_logs \
         WHERE user_id = ? ORDER BY id DESC LIMIT 1",
    )
    .bind(&seed.user_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let (status, code, source, prompt, completion, up_bytes, down_bytes) = row;
    assert_eq!(
        status, 1,
        "终止符后断开必须记成功,不得误记中断: {code:?}/{source:?}"
    );
    assert_eq!((prompt, completion), (10, 8), "usage 取上游自报(10/8)");
    // WO-149 T4(业主令③):流量计量 —— 上行 = 请求体,下行 = 透传字节(含帧语)
    assert!(up_bytes > 0, "上行流量必须计量: {up_bytes}");
    assert!(down_bytes > 0, "下行流量必须计量: {down_bytes}");
}

/// AC-10..AC-12(业主令② 改判 / V159 V160):用户面**只出一个成功率**,
/// 且该值 = 服务端责任口径(后端 `AGG_METRICS` 唯一表达式)。
///
/// 责任四分不在用户面呈现:`client_failure_count` 与 `failure_domain` 两枚键
/// 一律不出 `/v1`(审计位在管理端 `/admin/usage/*`);客户端上下文两枚
/// (UA / 上游单号)则必须在册 —— 它们是事实不是判责。
///
/// 三行形态:Ok(成功)/ Fail(上游 5xx)/ StreamHang 弃体(客户端断连)。
#[tokio::test]
async fn gallium_summary_carries_responsibility_fields() {
    let (pool, dir) = setup_db().await;
    let ok = spawn_mock_upstream(MockMode::Ok).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, ok.base_url.clone()).await;
    let seed = seed_full(&pool, &ok.base_url, "priority_weight", 1).await;
    let user = access_token(&state, &seed.user_id);
    // 第二腿 = 500(上游主责)
    let broken = spawn_mock_upstream(MockMode::Fail).await;
    let failing = add_leg(&pool, seed.virtual_model_id, &broken.base_url, 1).await;
    let _ = failing;
    // 停用第一腿 → 路由落到 500 腿(单失败行,零成功行干扰)
    sqlx::query("UPDATE physical_models SET is_active = 0 WHERE id = ?1")
        .bind(seed.physical_model_ids[0])
        .execute(&pool)
        .await
        .unwrap();
    let (status, _) = req(
        &state,
        "POST",
        "/v1/chat/completions",
        &user,
        Some(chat_body(false)),
    )
    .await;
    // OGANESSON_V1 T3.4:上游 5xx → 网关自有 502。
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    // 恢复第一腿(Ok)→ 成功行
    sqlx::query("UPDATE physical_models SET is_active = 1 WHERE id = ?1")
        .bind(seed.physical_model_ids[0])
        .execute(&pool)
        .await
        .unwrap();
    let (status, _) = req(
        &state,
        "POST",
        "/v1/chat/completions",
        &user,
        Some(chat_body(false)),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    state.business.reporter.flush().await.unwrap();

    // WO-151(业主令②):缺省方向 = all(三向 + total 信封);消费单形锚显式 consumed。
    let s = req(
        &state,
        "GET",
        "/api/v1/usage/summary?direction=consumed",
        &user,
        None,
    )
    .await
    .1;
    assert_eq!(s["calls"].as_i64(), Some(2));
    assert_eq!(s["success_count"].as_i64(), Some(1));
    // M-P 尺:分母 = 2 − 0(client)= 2 → success_rate = 0.5;error_count = 1
    assert!(
        s.get("client_failure_count").is_none(),
        "业主令②:责任划分参数不得出 /v1: {}",
        s
    );
    assert!((s["success_rate"].as_f64().unwrap() - 0.5).abs() < 1e-9);
    assert_eq!(s["error_count"].as_i64(), Some(1));
    // V154:cache_hit_rate 后端单点(6 cached / 10 prompt)
    assert!(
        (s["cache_hit_rate"].as_f64().unwrap() - 0.6).abs() < 1e-9,
        "{}",
        s
    );

    // 用户面行零责任键(六值内部词与二值投影都不得直穿),但客户端上下文必须在
    let rows = req(&state, "GET", "/api/v1/usage/logs", &user, None)
        .await
        .1;
    let data = rows["data"].as_array().cloned().unwrap_or_default();
    assert!(!data.is_empty(), "用户面看得见自己的行: {rows}");
    for row in &data {
        for banned in [
            "failure_domain",
            "error_source",
            "error_code",
            "client_failure_count",
        ] {
            assert!(
                row.get(banned).is_none(),
                "用户面行不得带责任键 {banned}: {row}"
            );
        }
        assert!(
            row.get("user_agent").is_some(),
            "客户端上下文必须在册: {row}"
        );
    }

    // 断连行 → failure_domain = "client"
    let hang = spawn_mock_upstream(MockMode::StreamHang).await;
    let hang_leg = add_leg(&pool, seed.virtual_model_id, &hang.base_url, 0).await;
    // 无跨请求冷却后，必须只保留 hang 这一条腿才能让断连场景命中。
    sqlx::query(
        "UPDATE physical_models SET is_active = CASE WHEN id = ?1 THEN 1 ELSE 0 END \
         WHERE id IN (SELECT physical_model_id FROM virtual_model_routes WHERE virtual_model_id = ?2)",
    )
    .bind(hang_leg)
    .bind(seed.virtual_model_id)
    .execute(&pool)
    .await
    .unwrap();
    let (status, body) = req_raw(&state, &user, chat_body(true)).await;
    assert_eq!(status, StatusCode::OK);
    drop(body);
    tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    state.business.reporter.flush().await.unwrap();
    // 断连行:用户面仍只有一个口径(断连不进分母 ⇒ 卡上比率不动),
    // 而管理面必须答得出「这一行主责在客户端」= 审计位仍在(AC-12)。
    let s = req(
        &state,
        "GET",
        "/api/v1/usage/summary?direction=consumed",
        &user,
        None,
    )
    .await
    .1;
    // 断连属请求侧预期失败 ⇒ 有效调用 2(不进任何统计范畴)。
    assert_eq!(s["calls"].as_i64(), Some(2), "{}", s);
    assert_eq!(s["success_count"].as_i64(), Some(1), "{}", s);
    assert!(
        (s["success_rate"].as_f64().unwrap() - 0.5).abs() < 1e-9,
        "客户端断连不得改变平台口径的分母: {}",
        s
    );
    // 管理端令牌 = 首用户成管(与本文件 triage 用例同法;零新增夹具)。
    let root = users::register_auto(&pool, "germanium-root", Some("g@x.com"), "hash")
        .await
        .unwrap();
    // 本用例里 seed_full 先注册 ⇒ 首位管理员已他人占位,显式升管(测试直写 SQL 合法)
    sqlx::query("UPDATE users SET is_admin = 1, admin_role = 'super_admin' WHERE id = ?1")
        .bind(&root.id)
        .execute(&pool)
        .await
        .unwrap();
    let admin = access_token(&state, &root.id);
    let admin = req(
        &state,
        "GET",
        "/api/v1/admin/usage/logs?error_source=client",
        &admin,
        None,
    )
    .await
    .1;
    let admin_rows = admin["data"].as_array().cloned().unwrap_or_default();
    assert!(
        admin_rows.iter().any(|r| r["error_source"] == "client"),
        "审计面必须筛得出客户端主责行: {admin}"
    );
}

/// AC-12(D6):`/admin/usage/sources` 六行恒出(零值行)+ unattributed +
/// protection_rejected;非法筛选 400 族不回归。
#[tokio::test]
async fn gallium_sources_endpoint_triage() {
    let (pool, dir) = setup_db().await;
    let ok = spawn_mock_upstream(MockMode::Ok).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, ok.base_url.clone()).await;
    // root 先于 seed 注册 = 首用户成管
    let root = users::register_auto(&pool, "root", Some("root@x.com"), "hash")
        .await
        .unwrap();
    let admin = access_token(&state, &root.id);
    let seed = seed_full(&pool, &ok.base_url, "priority_weight", 1).await;
    let user = access_token(&state, &seed.user_id);
    let (status, _) = req(
        &state,
        "POST",
        "/v1/chat/completions",
        &user,
        Some(chat_body(false)),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    // 存量哨兵:未归因失败行(045 前形态)+ 保护性拒绝行(平台自保生效)
    sqlx::query(
        "WITH wo121_fixture(f0,f1,f2,f3,f4,f5,f6) AS (VALUES ('legacy', ?1, ?2, 0, 'boom', '', 0)) INSERT INTO call_logs (request_id,user_id,virtual_model_id,status,error_message,client_ip,created_at,record_type,attempt_no,started_at,started_at_source,finished_at,settlement_ref) SELECT f0,f1,f2,f3,f4,f5,f6,'consumption',0,f6,'unknown',f6,NULL FROM wo121_fixture",
    )
    .bind(&seed.user_id)
    .bind(seed.virtual_model_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "WITH wo121_fixture(f0,f1,f2,f3,f4,f5,f6,f7,f8) AS (VALUES ('prot', ?1, ?2, 0, 'slow down', 'rate_limit_exceeded', 'platform', '', 0)) INSERT INTO call_logs (request_id,user_id,virtual_model_id,status,error_message,error_code,error_source,client_ip,created_at,record_type,attempt_no,started_at,started_at_source,finished_at,settlement_ref) SELECT f0,f1,f2,f3,f4,f5,f6,f7,f8,'consumption',0,f8,'unknown',f8,NULL FROM wo121_fixture",
    )
    .bind(&seed.user_id)
    .bind(seed.virtual_model_id)
    .execute(&pool)
    .await
    .unwrap();

    // WO-153 令①:分诊面走识别维预聚合 ⇒ 直插夹具先重建(与生产同源)。
    hermes_router_usage_sqlite::call_logs::rebuild_dim_rollup(&pool)
        .await
        .unwrap();
    let (status, body) = req(&state, "GET", "/api/v1/admin/usage/sources", &admin, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let sources = body["sources"].as_array().expect("sources 数组").clone();
    assert_eq!(sources.len(), 6, "六值恒六行(V151): {body}");
    let by: std::collections::HashMap<String, i64> = sources
        .iter()
        .map(|r| {
            (
                r["source"].as_str().unwrap().to_string(),
                r["calls"].as_i64().unwrap(),
            )
        })
        .collect();
    assert_eq!(by["client"], 0, "零值行必须显式出 0");
    assert_eq!(by["platform"], 1);
    assert_eq!(body["unattributed"].as_i64(), Some(1));
    assert_eq!(body["protection_rejected"].as_i64(), Some(1));

    // 非法筛选 400 族不回归(status 闭集校验,与 logs 同尺)
    let (status, _) = req(
        &state,
        "GET",
        "/api/v1/admin/usage/sources?status=bogus",
        &admin,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "非法 status 必须 400");
}

/// AC-18(D14 / V-020 / GP-06)+ **TOPAZ_V1 D2/V303 改判**:模型应答**两态分离** ——
/// 真不存在 404 `model_not_found`(client)/ 存在但停用 503 `model_withdrawn`(offer);
/// 「活跃但无订阅」一态随目录开放退役(V16):无订阅用户可直接调用,不再 403。
/// 两态稳定码互不串味;服务中模型不得误报 404(GP-06 间歇谎报的回归臂)。
#[tokio::test]
async fn gallium_model_response_three_states() {
    let (pool, dir) = setup_db().await;
    let ok = spawn_mock_upstream(MockMode::Ok).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, ok.base_url.clone()).await;
    let seed = seed_full(&pool, &ok.base_url, "priority_weight", 1).await;
    let user = access_token(&state, &seed.user_id);

    // ① 真不存在 → 404 model_not_found,主责 = client(用户错,U3)
    let (status, body) = req(
        &state,
        "POST",
        "/v1/chat/completions",
        &user,
        Some(json!({"model": "definitely-not-a-real-model-xyz", "messages": [{"role": "user", "content": "hi"}]})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["error"]["code"], "model_not_found", "{body}");
    state.business.reporter.flush().await.unwrap();
    let (code, source): (Option<String>, Option<String>) = sqlx::query_as(
        "SELECT error_code, error_source FROM call_logs WHERE user_id = ? ORDER BY id DESC LIMIT 1",
    )
    .bind(&seed.user_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        (code.as_deref(), source.as_deref()),
        (Some("model_not_found"), Some("client"))
    );

    // ② 存在但停用 → 503 model_withdrawn,主责 = offer(平台下架,非「不存在」)
    sqlx::query("UPDATE virtual_models SET is_active = 0 WHERE id = ?1")
        .bind(seed.virtual_model_id)
        .execute(&pool)
        .await
        .unwrap();
    let (status, body) = req(
        &state,
        "POST",
        "/v1/chat/completions",
        &user,
        Some(chat_body(false)),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert_eq!(body["error"]["code"], "model_withdrawn", "{body}");
    assert!(
        !body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("does not exist"),
        "下架话术不得谎报「不存在」(GP-06): {}",
        body["error"]["message"]
    );
    state.business.reporter.flush().await.unwrap();
    let (code, source): (Option<String>, Option<String>) = sqlx::query_as(
        "SELECT error_code, error_source FROM call_logs WHERE user_id = ? ORDER BY id DESC LIMIT 1",
    )
    .bind(&seed.user_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        (code.as_deref(), source.as_deref()),
        (Some("model_withdrawn"), Some("offer"))
    );

    // ③ 活跃但无订阅 → **放行**(TOPAZ_V1 D2/V303:目录开放,订阅不再作准入前置;
    // 旧 403 insufficient_quota 一态退役)
    sqlx::query("UPDATE virtual_models SET is_active = 1 WHERE id = ?1")
        .bind(seed.virtual_model_id)
        .execute(&pool)
        .await
        .unwrap();
    let bob = users::register_auto(&pool, "bob", Some("bob@x.com"), "hash")
        .await
        .unwrap();
    // LUTETIUM_V2 D2/D3(令①③):无订阅 = **按量档**(目录开放、可调用),
    // 但调用前按上限估算冻结 ⇒ 按量档同样需要余额(402 是「没钱」不是「没订阅」)。
    fund_wallet(&pool, &bob.id, FIXTURE_FUNDING_MICROS).await;
    let bob_token = access_token(&state, &bob.id);
    let (status, body) = req(
        &state,
        "POST",
        "/v1/chat/completions",
        &bob_token,
        Some(chat_body(false)),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "TOPAZ_V1 D2:无订阅用户可直接调用(旧 403 insufficient_quota 退役): {body}"
    );

    // 回归臂:服务中的模型(路由与渠道均活跃)正常透传,不得间歇 404(GP-06)
    let (status, body) = req(
        &state,
        "POST",
        "/v1/chat/completions",
        &user,
        Some(chat_body(false)),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "服务中模型必须可用: {body}");
}
