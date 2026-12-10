//! HYDRARGYUM_V1 D7b 验收(任务书 §3 D7 / 审计 V-012):
//! 流式失败**归域随分支事实**,不再与平台超时共用硬编码 `upstream`。
//!
//! 旧形态:流内两条终态(`upstream_stream_error` / `stream_idle_timeout`)在消费点
//! 统一写 `error_source = "upstream"` ⇒ **平台自己的空闲超时被记成上游故障**
//! (运维据此排查上游,方向完全错)。判据:空闲超时行的归域必须是 `platform`,
//! 且该行**不计入** `upstream_errors_total` 观测轨(一处两判同源)。

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::{build_app, AppState};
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

/// 空闲超时 = 平台侧事实 ⇒ 台账归 `platform`,且不进上游错误计数。
#[tokio::test]
async fn idle_timeout_is_attributed_to_platform_not_upstream() {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::StreamHang).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone());
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let admin = state
        .platform
        .jwt
        .issue_access(&seed.user_id, 0, 900)
        .unwrap();

    // 空闲超时压到**域下限 10s**(出厂 120s):判据要跑得动,且**走管理面**改(顺带证可管)。
    // 代价 = 本用例真等一个超时窗(~10s);这是「平台超时」唯一可复现的真实路径。
    let (status, body) = req(
        &state,
        "PATCH",
        "/api/v1/admin/settings",
        &admin,
        Some(json!({ "stream_idle_timeout_secs": 10 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // 流式请求:客户端**持续消费**(不弃体)⇒ 触发的是平台空闲超时,不是客户端断连
    let resp = build_app(state.clone())
        .oneshot(
            Request::post("/v1/chat/completions")
                .header("content-type", "application/json")
                .header("authorization", format!("Bearer {admin}"))
                .body(Body::from(
                    json!({"model": "my-gpt", "stream": true,
                           "messages": [{"role": "user", "content": "hi"}]})
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK, "流以 200 建立");
    // 收完全部帧(超时后流自行收敛)
    let _ = resp.into_body().collect().await.unwrap().to_bytes();

    state.business.reporter.flush().await.unwrap();
    let (code, source): (Option<String>, Option<String>) = sqlx::query_as(
        "SELECT error_code, error_source FROM call_logs WHERE user_id = ? AND status = 0 \
         ORDER BY id DESC LIMIT 1",
    )
    .bind(&seed.user_id)
    .fetch_one(&pool)
    .await
    .expect("空闲超时必须落失败行");

    assert_eq!(
        code.as_deref(),
        Some("stream_idle_timeout"),
        "码必须仍是稳定码 `stream_idle_timeout`"
    );
    assert_eq!(
        source.as_deref(),
        Some("platform"),
        "平台空闲超时必须归 `platform`(V-012:旧形态误记 upstream)"
    );

    // 观测轨同源:该行不得计入上游错误(否则运维按上游故障排查,方向错)
    let metrics = state.business.metrics.render(0, 0, &[], (0, 0, 0));
    let upstream_total: i64 = metrics
        .lines()
        .find(|l| l.starts_with("hermes_router_upstream_errors_total "))
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    assert_eq!(
        upstream_total, 0,
        "平台空闲超时不得计入 upstream_errors_total: {metrics}"
    );
}
