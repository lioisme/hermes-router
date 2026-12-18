//! MOSCOVIUM_V1 验收(WO-114;任务书 `历史任务书` AC-02/AC-05):
//! 撮合尝试留痕(`call_matches`)+ 重匹配(令③任何上游非 200 换候选)。
//!
//! 判据全部**行为级**:一请求两候选(leg1 = 未分类 400、leg2 = Ok)⇒ 客户端 200;
//! `call_matches` 恰两行(1=failed 400,2=matched 200),失败尝试零资金
//! (钱包恰一次结算);全部候选非 200 ⇒ 客户端拿到最后一个上游错误、轨迹全落。

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::{build_app, AppState};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use std::sync::atomic::Ordering;
use tower::ServiceExt;

async fn chat(state: &AppState, token: &str) -> (StatusCode, Value) {
    let builder = Request::builder()
        .method("POST")
        .uri("/v1/chat/completions")
        .header("user-agent", "moscovium-test-client/1")
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "application/json");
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

/// AC-05 + AC-02:未分类 400(令③旧终结面)重匹配到健康腿;轨迹全落、失败零资金。
#[tokio::test]
async fn moscovium_upstream_400_rematches_and_trail_lands() {
    let (pool, dir) = setup_db().await;
    let bad = spawn_mock_upstream(MockMode::Client400).await;
    let healthy = spawn_mock_upstream(MockMode::Ok).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, bad.base_url.clone()).await;
    let seed = seed_full(&pool, &bad.base_url, "priority_weight", 1).await;
    add_leg(&pool, seed.virtual_model_id, &healthy.base_url, 1).await;
    let user = access_token(&state, &seed.user_id);
    let wallet_before: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM wallet_transactions WHERE user_id = ?")
            .bind(&seed.user_id)
            .fetch_one(&pool)
            .await
            .unwrap();

    let (status, body) = chat(&state, &user).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "令③:上游非 200(未分类 400)必须重匹配到健康腿: {body}"
    );
    assert_eq!(bad.hits.load(Ordering::SeqCst), 1);
    assert_eq!(healthy.hits.load(Ordering::SeqCst), 1);
    state.business.reporter.flush().await.unwrap();

    // 轨迹:恰两行,1 = failed(400)、2 = matched(200);失败尝试零资金。
    let rows: Vec<(i64, String, Option<i64>, Option<String>)> = sqlx::query_as(
        "SELECT attempt_no, outcome, upstream_status, producer_user_id FROM call_matches \
         WHERE request_id = (SELECT request_id FROM call_logs WHERE user_id = ? ORDER BY id DESC LIMIT 1) \
         ORDER BY attempt_no",
    )
    .bind(&seed.user_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 2, "AC-02:每尝试一行(失败 + 成功): {rows:?}");
    assert_eq!(rows[0], (1, "failed".into(), Some(400), None));
    assert_eq!(rows[1], (2, "matched".into(), Some(200), None));

    // 账本:终态只落一行(平台凭据 ⇒ 无生产腿);失败尝试零资金 = 钱包恰一次结算。
    let ledger: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM call_logs WHERE user_id = ?")
        .bind(&seed.user_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(ledger, 1, "失败尝试不产生第二行账本(零资金)");
    let wallet_after: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM wallet_transactions WHERE user_id = ?")
            .bind(&seed.user_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        wallet_after - wallet_before,
        1,
        "两次上游尝试只结算一次(失败尝试零资金)"
    );
}

/// AC-05 耗尽面:全部候选非 200 ⇒ 客户端拿最后一个上游错误;两次失败尝试全落轨迹。
#[tokio::test]
async fn moscovium_exhausted_non200_returns_last_upstream_error() {
    let (pool, dir) = setup_db().await;
    let bad1 = spawn_mock_upstream(MockMode::Client400).await;
    let bad2 = spawn_mock_upstream(MockMode::Client400).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, bad1.base_url.clone()).await;
    let seed = seed_full(&pool, &bad1.base_url, "priority_weight", 1).await;
    add_leg(&pool, seed.virtual_model_id, &bad2.base_url, 1).await;
    let user = access_token(&state, &seed.user_id);

    let (status, _) = chat(&state, &user).await;
    assert_eq!(
        status,
        StatusCode::SERVICE_UNAVAILABLE,
        "候选耗尽 ⇒ 终端错误 = 最后一个上游错误;2026-12-12 令② 上游责任映射 503"
    );
    assert_eq!(bad1.hits.load(Ordering::SeqCst), 1);
    assert_eq!(bad2.hits.load(Ordering::SeqCst), 1);
    state.business.reporter.flush().await.unwrap();

    let (failed, matched): (i64, i64) = sqlx::query_as(
        "SELECT SUM(outcome = 'failed'), SUM(outcome = 'matched') FROM call_matches \
         WHERE request_id = (SELECT request_id FROM call_logs WHERE user_id = ? ORDER BY id DESC LIMIT 1)",
    )
    .bind(&seed.user_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(failed, 2, "两次失败尝试全落轨迹");
    assert_eq!(matched, 0, "无成功腿即无 matched 行");
}
