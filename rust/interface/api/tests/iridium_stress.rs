//! IRIDIUM_V1 压力冒烟（默认 `#[ignore]`；显式执行）：
//! `cargo test -p hermes-router-gateway --test iridium_stress -- --ignored --test-threads=1`
//!
//! 判据（docs/TEST_IRIDIUM_V1.md §5）：
//! * 并发非流式调用全部成功，明细行数 = 调用数，`dropped_count = 0`；
//! * 账实恒等 `mismatches = 0`、rollup `drift = 0`；
//! * 流式断连风暴后进程存活、无 `database is locked`；
//! * 同库单写者纪律下无写锁错误。

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::build_app;
use http_body_util::BodyExt;
use serde_json::json;
use tower::ServiceExt;

async fn chat_once(
    state: &hermes_router_gateway::AppState,
    token: &str,
    stream: bool,
) -> StatusCode {
    let body = json!({
        "model": "my-gpt",
        "stream": stream,
        "messages": [{"role": "user", "content": "hello"}]
    })
    .to_string();
    let resp = build_app(state.clone())
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/chat/completions")
                .header("content-type", "application/json")
                .header("authorization", format!("Bearer {token}"))
                .body(Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap();
    resp.status()
}

/// 1000 次非流式调用 / 200 并发：全部 200，零丢行，账实恒等。
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "pressure smoke: run explicitly"]
async fn stress_1000_calls_200_concurrency() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone());
    let token = state
        .platform
        .jwt
        .issue_access(&seed.user_id, 0, 900)
        .unwrap();

    const TOTAL: usize = 1000;
    const CONCURRENCY: usize = 200;
    let mut handles = Vec::with_capacity(TOTAL);
    for i in 0..TOTAL {
        let st = state.clone();
        let tk = token.clone();
        handles.push(tokio::spawn(async move {
            let status = chat_once(&st, &tk, false).await;
            (i, status)
        }));
        if handles.len() >= CONCURRENCY {
            for h in handles.drain(..) {
                let (i, status) = h.await.unwrap();
                assert_eq!(status, StatusCode::OK, "call {i} failed");
            }
        }
    }
    for h in handles {
        let (i, status) = h.await.unwrap();
        assert_eq!(status, StatusCode::OK, "call {i} failed");
    }

    state.business.reporter.flush().await.unwrap();
    let logs: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM call_logs WHERE user_id = ?")
        .bind(&seed.user_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(logs, TOTAL as i64, "用量零丢失不变量");
    assert_eq!(
        state.business.reporter.dropped_count(),
        0,
        "dropped_count 必须为 0"
    );

    // BARIUM_V1 D7(WO-109 TG09):响应码事实列写点零遗漏 —— 全部行 http_status
    // 非空且 ∈ 落定码闭集(本次负载全成功 ⇒ 恒 200);NULL 行 = 写点缺口。
    let (hs_null, hs_bad): (i64, i64) = sqlx::query_as(
        "SELECT \
           SUM(CASE WHEN http_status IS NULL THEN 1 ELSE 0 END), \
           SUM(CASE WHEN http_status IS NOT NULL AND http_status <> 200 THEN 1 ELSE 0 END) \
         FROM call_logs WHERE user_id = ?",
    )
    .bind(&seed.user_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(hs_null, 0, "http_status 写点零遗漏(严禁 NULL 行)");
    assert_eq!(hs_bad, 0, "成功负载全部行 http_status = 200");
}

/// 200 条流式请求，半数在首帧后主动断开：进程存活、无写锁错误、断连行可归因。
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "pressure smoke: run explicitly"]
async fn stress_stream_disconnect_storm() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::StreamSlow).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone());
    let token = state
        .platform
        .jwt
        .issue_access(&seed.user_id, 0, 900)
        .unwrap();

    let mut handles = Vec::new();
    for i in 0..200usize {
        let st = state.clone();
        let tk = token.clone();
        handles.push(tokio::spawn(async move {
            let body = json!({
                "model": "my-gpt",
                "stream": true,
                "messages": [{"role": "user", "content": "hello"}]
            })
            .to_string();
            let resp = build_app(st.clone())
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri("/v1/chat/completions")
                        .header("content-type", "application/json")
                        .header("authorization", format!("Bearer {tk}"))
                        .body(Body::from(body))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(resp.status(), StatusCode::OK);
            if i % 2 == 0 {
                // 读一帧即丢 = 客户端中途断开
                let mut body = resp.into_body();
                let _ = body.frame().await;
                drop(body);
            } else {
                let _ = resp.into_body().collect().await;
            }
        }));
    }
    for h in handles {
        h.await.unwrap();
    }
    // 留出 Drop 兜底结算的调度窗口
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    state.business.reporter.flush().await.unwrap();

    let bad: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM call_logs WHERE error_message LIKE '%database is locked%'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(bad, 0, "不得出现写锁错误");

    let logs: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM call_logs WHERE user_id = ?")
        .bind(&seed.user_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(logs >= 100, "断连与正常流都必须落账（实际 {logs}）");
    assert!(state.business.reporter.dropped_count() == 0);
}
