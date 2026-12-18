//! HYDRARGYUM_V1 D7b 验收(任务书 §3 D7 / AC-18):
//! 上游错误**原文**完整落账(第七十次业主令③「管理员在全局用量界面可以看到
//! 上游的错误信息」)。
//!
//! 旧形态只有 `error_message`(客户端语义位,写点 `truncate(…, 500)`)⇒ 上游返回
//! 的长 JSON / 大 HTML 后半丢失,运维无从取证。判据两条:
//! * AC-18① 上游返 >500 字符原文 ⇒ `call_logs.upstream_detail` 含**全文尾部**
//!   (证明日志层零截断),且驱动层摄入上限(8 KiB)远大于该长度;
//! * AC-18② 平台自产错误与成功行 = NULL(事实位不伪造)。

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::IntoResponse;
use axum::routing::post;
use axum::Router;
use common::*;
use hermes_router_gateway::{build_app, AppState};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use sqlx::SqlitePool;
use tower::ServiceExt;

/// 自建上游:任意 POST 恒返 502 + **非信封体**(`{"detail": …}`)且原文远超 500 字符。
async fn spawn_long_body_upstream() -> (String, tokio::task::JoinHandle<()>) {
    // 头部与尾部各一枚可判标记:尾部在册才能证明「不是被截断后正好命中头部」。
    let payload = format!("{}TAIL-MARKER-9f3a", "L".repeat(1_200));
    let app = Router::new().route(
        "/{*path}",
        post(move |JsonBody(_b): JsonBody| {
            let payload = payload.clone();
            async move {
                (
                    StatusCode::BAD_GATEWAY,
                    axum::Json(json!({ "detail": { "error": { "message": payload } } })),
                )
                    .into_response()
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (format!("http://{addr}"), handle)
}

async fn chat(state: &AppState, token: &str) -> (StatusCode, Value) {
    let mut builder = Request::builder()
        .method("POST")
        .uri("/v1/chat/completions")
        .header("content-type", "application/json");
    for (k, v) in bearer(token) {
        builder = builder.header(k.unwrap(), v);
    }
    let resp = build_app(state.clone())
        .oneshot(
            builder
                .body(Body::from(
                    json!({"model": "my-gpt", "messages": [{"role": "user", "content": "hi"}]})
                        .to_string(),
                ))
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

async fn last_failure_detail(pool: &SqlitePool, user_id: &str) -> Option<String> {
    sqlx::query_scalar(
        "SELECT upstream_detail FROM call_logs WHERE user_id = ? AND status = 0 \
         ORDER BY id DESC LIMIT 1",
    )
    .bind(user_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// AC-18①:>500 字符的上游原文**完整**入台账(尾部标记必须在)。
#[tokio::test]
async fn upstream_error_detail_is_stored_in_full() {
    let (pool, dir) = setup_db().await;
    let (base, _h) = spawn_long_body_upstream().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, base.clone()).await;
    let seed = seed_full(&pool, &base, "priority_weight", 1).await;
    let token = access_token(&state, &seed.user_id);

    let (status, body) = chat(&state, &token).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY, "{body}");
    assert_eq!(
        body["error"]["code"].as_str(),
        Some("upstream_envelope_unrecognized"),
        "非信封体必须仍归域(V-008 语义位不被原文占据)"
    );

    state.business.reporter.flush().await.unwrap();
    let detail = last_failure_detail(&pool, &seed.user_id)
        .await
        .expect("上游侧失败必须有 upstream_detail(令③ 管理端取证位)");
    assert!(
        detail.len() > 500,
        "原文长度必须超过旧的 500 截断线,实得 {} 字符",
        detail.len()
    );
    assert!(
        detail.contains("TAIL-MARKER-9f3a"),
        "原文**尾部**必须在册(证明日志层零截断)"
    );
    assert!(
        detail.contains(&"L".repeat(1_200)),
        "全文 1200 枚标记字符必须逐字在册"
    );
}

/// AC-18②:成功行不伪造事实位(NULL ≠ 空串)。
#[tokio::test]
async fn success_rows_carry_no_upstream_detail() {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let token = access_token(&state, &seed.user_id);

    let (status, body) = chat(&state, &token).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    state.business.reporter.flush().await.unwrap();

    let detail: Option<String> = sqlx::query_scalar(
        "SELECT upstream_detail FROM call_logs WHERE user_id = ? AND status = 1 \
         ORDER BY id DESC LIMIT 1",
    )
    .bind(&seed.user_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        detail.is_none(),
        "成功行 upstream_detail 必须为 NULL(不伪造)"
    );
}
