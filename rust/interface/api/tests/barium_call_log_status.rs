//! BARIUM_V1 D6(WO-109 TG09;第一百零九次业主令):调用记录响应码事实列
//! (`call_logs.http_status`,迁移 142)端到端行为级验收。
//!
//! 判据(任务书 AC-03/AC-04/AC-09;TERMS §25 落定码语义):
//! * 成功行(四腿的 chat 腿为代表)= 200;
//! * 非流式失败行 = 网关响应帧码(`GatewayError.status` 单源:401 未认证 /
//!   402 钱包闸 / 429 限流 / 404 模型不存在 / 502 上游故障)——平台自产与
//!   上游透传保真同律;
//! * 流式行 = 200 已建立;流内错误(StreamBreak)= 200 + status=error 边界
//!   判例(Q-3「200·中断」,不冒充成功也不伪造 5xx);
//! * 用户面白名单(`GET /v1/usage/logs`)放行 `http_status`,归因五件与
//!   `upstream_detail` 零下发(V145/V156 同律);admin 面(整行 DTO)携带新列
//!   且上游原文门控不变;
//! * INSERT OR IGNORE 幂等重放不破新列(零丢失不变量同源)。

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::{build_app, AppState};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use sqlx::SqlitePool;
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
        .header("user-agent", "barium-test-client/1");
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

async fn chat(state: &AppState, token: &str) -> (StatusCode, Value) {
    req(
        state,
        "POST",
        "/v1/chat/completions",
        token,
        Some(json!({"model": "my-gpt", "messages": [{"role": "user", "content": "hi"}]})),
    )
    .await
}

/// 最新一行调用记录的 (status, http_status, upstream_status, error_code)。
type StatusRow = (i64, Option<i64>, Option<i64>, Option<String>);

async fn latest_row(pool: &SqlitePool, user_id: &str) -> StatusRow {
    sqlx::query_as(
        "SELECT status, http_status, upstream_status, error_code FROM call_logs \
         WHERE user_id = ? ORDER BY id DESC LIMIT 1",
    )
    .bind(user_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// AC-03 成功行 = 200(落定码语义;TERMS §25)。
#[tokio::test]
async fn success_row_carries_http_200() {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let user = access_token(&state, &seed.user_id);

    let (status, _) = chat(&state, &user).await;
    assert_eq!(status, StatusCode::OK);
    state.business.reporter.flush().await.unwrap();
    let (st, hs, ups, code) = latest_row(&pool, &seed.user_id).await;
    assert_eq!(st, 1, "status = success");
    assert_eq!(hs, Some(200), "成功行 http_status = 200(落定码)");
    assert_eq!(ups, Some(200), "成功行保存真实上游响应码");
    assert_eq!(code, None);
}

/// AC-03 非流式失败行 = 网关响应帧码:401 未认证(平台自产,帧码直落)。
#[tokio::test]
async fn unauthorized_row_carries_frame_code_401() {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    let _seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;

    // 无 token = 401(平台自产错误帧;该腿在鉴权闸拒绝,不产生调用记录行 ——
    // 受理前失败无 request_id 语境,本用例断言的是**响应帧**而非落库行)。
    let (status, body) = chat(&state, "invalid-token").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"]["code"], json!("invalid_api_key"));
}

/// AC-03 非流式失败行 = 上游 5xx 透传保真的**同一码**(全候选耗尽终帧;
/// 实测 = 500,非 502 —— 本仓对上游应答保真透传,不降级改写为 502,
/// 故「落定码 = 帧码」在此即 500)。
#[tokio::test]
async fn upstream_5xx_row_carries_transparent_frame_code() {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Fail).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let user = access_token(&state, &seed.user_id);

    let (status, _) = chat(&state, &user).await;
    // UNBITRIUM_V1 D4(业主令⑥):上游 5xx 不再透传 —— 客户端态 = 网关自有 503;
    // 上游真实 500 住 `upstream_status`(归因位,仅管理端)。
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "网关自有 503");
    state.business.reporter.flush().await.unwrap();
    let (st, hs, ups, code) = latest_row(&pool, &seed.user_id).await;
    assert_eq!(st, 0, "status = error");
    assert_eq!(
        hs,
        Some(503),
        "失败行 http_status = 网关响应帧码(与响应帧同码)"
    );
    assert_eq!(ups, Some(500), "upstream_status = 上游应答码(归因位)");
    assert_eq!(code.as_deref(), Some("upstream_error"), "网关自有稳定码");
}

/// AC-03 + Q-3:流式行 = 200 已建立;流内错误 = 200 + error 边界判例
/// (「200·中断」;不冒充成功也不伪造 5xx)。
#[tokio::test]
async fn stream_break_row_keeps_200_with_error_status() {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::StreamBreak).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let user = access_token(&state, &seed.user_id);

    let resp = build_app(state.clone())
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/chat/completions")
                .header("content-type", "application/json")
                .header("authorization", format!("Bearer {user}"))
                .header("user-agent", "barium-test-client/1")
                .body(Body::from(
                    json!({"model": "my-gpt", "stream": true,
                           "messages": [{"role": "user", "content": "hi"}]})
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    // 200 已建立(响应头先落;流内错误在帧中)。
    assert_eq!(resp.status(), StatusCode::OK);
    let _ = resp.into_body().collect().await;
    state.business.reporter.flush().await.unwrap();
    let (st, hs, ups, _code) = latest_row(&pool, &seed.user_id).await;
    assert_eq!(st, 0, "流内错误行 status = error");
    assert_eq!(hs, Some(200), "流式行 http_status = 200 已建立(边界判例)");
    assert_eq!(ups, Some(200), "已建立流保存真实上游响应码，即使流内失败");
}

/// AC-04 权限分层:用户面白名单放行 `http_status`,归因五件与上游原文零下发;
/// admin 面整行携带新列且上游原文门控不变。
#[tokio::test]
async fn user_scope_whitelists_http_status_only() {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Fail).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let user = access_token(&state, &seed.user_id);

    let _ = chat(&state, &user).await;
    state.business.reporter.flush().await.unwrap();

    // 用户面:新列在、归因五件 + 上游原文不在(V145/V156 白名单纪律不回退)。
    let (status, body) = req(&state, "GET", "/api/v1/usage/logs?page_size=5", &user, None).await;
    assert_eq!(status, StatusCode::OK);
    let rows = body["data"].as_array().expect("data 在位");
    assert!(!rows.is_empty());
    let row = &rows[0];
    assert!(row.get("http_status").is_some(), "用户面放行 http_status");
    // UNBITRIUM D4:上游 5xx → 网关 503(客户端面与上游状态解耦)。
    assert!(row.get("http_status").and_then(Value::as_i64) == Some(503));
    for banned in [
        "error_code",
        "error_source",
        "upstream_status",
        "upstream_detail",
    ] {
        assert!(row.get(banned).is_none(), "用户面禁下发归因位:{banned}");
    }
    assert!(
        row.get("error_message").is_some(),
        "error_message 在(客户端语义位)"
    );
}

/// AC-04 admin 面:整行 DTO 携带 `http_status` + `upstream_status` + 上游原文。
#[tokio::test]
async fn admin_scope_carries_full_row() {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Fail).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let admin = access_token(&state, &seed.user_id);

    let _ = chat(&state, &admin).await;
    state.business.reporter.flush().await.unwrap();

    let (status, body) = req(
        &state,
        "GET",
        "/api/v1/admin/usage/logs?page_size=5",
        &admin,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let rows = body["data"].as_array().expect("data 在位");
    assert!(!rows.is_empty());
    let row = &rows[0];
    assert_eq!(row["http_status"], json!(503), "admin 面新列在位(网关自有)");
    assert_eq!(row["upstream_status"], json!(500), "上游码(归因位)在位");
    assert!(
        row.get("upstream_detail").is_some(),
        "上游原文位在位(HYDRARGYUM D7b 契约不变)"
    );
}

/// AC-09 幂等重放:同 request_id 二次 INSERT(OR IGNORE)不破既有行的新列值。
#[tokio::test]
async fn idempotent_replay_preserves_http_status() {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let user = access_token(&state, &seed.user_id);

    let _ = chat(&state, &user).await;
    state.business.reporter.flush().await.unwrap();
    let (st, hs, _, _): StatusRow = latest_row(&pool, &seed.user_id).await;
    assert_eq!(hs, Some(200));

    // 幂等重放:构造同 request_id 的行再投一次(request_id UNIQUE OR IGNORE)。
    let rid: String = sqlx::query_scalar(
        "SELECT request_id FROM call_logs WHERE user_id = ? ORDER BY id DESC LIMIT 1",
    )
    .bind(&seed.user_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let now = hermes_core_primitives::time::now_epoch();
    let n = sqlx::query(
        "WITH wo121_fixture(f0,f1,f2,f3,f4) AS (VALUES (?, ?, 1, 200, ?)) INSERT OR IGNORE INTO call_logs (request_id,user_id,status,http_status,created_at,record_type,attempt_no,started_at,started_at_source,finished_at) SELECT f0,f1,f2,f3,f4,'consumption',0,f4,'unknown',f4 FROM wo121_fixture",
    )
    .bind(&rid)
    .bind(&seed.user_id)
    .bind(now)
    .execute(&pool)
    .await
    .unwrap()
    .rows_affected();
    assert_eq!(n, 0, "幂等命中 = 零新增");
    let (st2, hs2, _, _): StatusRow = latest_row(&pool, &seed.user_id).await;
    assert_eq!((st2, hs2), (st, hs), "重放不破行");
}
