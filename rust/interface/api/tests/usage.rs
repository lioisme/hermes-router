//! 用量查询端点:日志与汇总的用户隔离(BP §8.3)。

mod common;

use axum::body::Body;
use axum::http::Request;
use common::*;
use hermes_router_gateway::{build_app, db::users, AppState};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

async fn get(state: &AppState, uri: &str, token: &str) -> Value {
    let mut builder = Request::builder().uri(uri);
    for (k, v) in bearer(token) {
        builder = builder.header(k.unwrap(), v);
    }
    let resp = build_app(state.clone())
        .oneshot(builder.body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

/// 不断言 200 的取数腿(供「非法入参必 400」类判据使用)。
async fn get_any(state: &AppState, uri: &str, token: &str) -> (u16, Value) {
    let mut builder = Request::builder().uri(uri);
    for (k, v) in bearer(token) {
        builder = builder.header(k.unwrap(), v);
    }
    let resp = build_app(state.clone())
        .oneshot(builder.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let code = resp.status().as_u16();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let body = serde_json::from_slice(&bytes)
        .unwrap_or_else(|_| json!({"raw": String::from_utf8_lossy(&bytes).to_string()}));
    (code, body)
}

async fn chat(state: &AppState, token: &str) {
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
                    json!({"model":"my-gpt","messages":[{"role":"user","content":"hi"}]})
                        .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
}

#[tokio::test]
async fn usage_is_scoped_to_current_user() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone());
    let alice = state
        .platform
        .jwt
        .issue_access(&seed.user_id, 0, 900)
        .unwrap();

    // alice 调 2 次
    chat(&state, &alice).await;
    chat(&state, &alice).await;
    state.business.reporter.flush().await.unwrap();

    // 第二个用户 bob 有自己的订阅但没调用
    let bob = users::register_auto(&pool, "bob", Some("bob@x.com"), "hash")
        .await
        .unwrap();
    // IRIDIUM_V1 令⑬：订阅/计划已删除 —— 用户隔离不再需要订阅前提。
    let bob_token = state.platform.jwt.issue_access(&bob.id, 0, 900).unwrap();

    // alice 看到 2 条
    let logs = get(&state, "/api/v1/usage/logs", &alice).await;
    assert_eq!(logs["total"], 2);
    assert_eq!(logs["data"].as_array().unwrap().len(), 2);
    // bob 看到 0 条(隔离)
    let bob_logs = get(&state, "/api/v1/usage/logs", &bob_token).await;
    assert_eq!(bob_logs["total"], 0);

    // 汇总:alice total_tokens=36, cost = 2×0.000292 = 0.000584(CALIBER_V1 1M 口径)
    // WO-151(业主令②):缺省方向 = all(三向 + total 信封);消费单形锚显式 consumed。
    let summary = get(&state, "/api/v1/usage/summary?direction=consumed", &alice).await;
    assert_eq!(summary["calls"], 2);
    assert_eq!(summary["total_tokens"], 36);
    let cost = summary["cost"].as_f64().unwrap();
    assert!((cost - 0.000584).abs() < 1e-9, "cost {cost}");
    assert_eq!(summary["by_model"][0]["model"], "my-gpt");
}

#[tokio::test]
async fn usage_logs_filter_by_model() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone());
    let alice = state
        .platform
        .jwt
        .issue_access(&seed.user_id, 0, 900)
        .unwrap();
    chat(&state, &alice).await;
    state.business.reporter.flush().await.unwrap();
    // 命中虚拟模型名 → 1 条
    let logs = get(&state, "/api/v1/usage/logs?virtual_model=my-gpt", &alice).await;
    assert_eq!(logs["total"], 1);
    // 未来时间窗 → 0 条(时间筛选生效)
    // SELENIUM_V1 D6(V178):界 = UTC epoch 整数秒(2999-01-01T00:00:00Z)
    let logs = get(&state, "/api/v1/usage/logs?from=32503568400", &alice).await;
    assert_eq!(logs["total"], 0);
    // 旧 YMD/RFC3339 入参零兼容退役 → 400 invalid_usage_range(不静默忽略)
    let (status, stale) = get_any(&state, "/api/v1/usage/logs?from=2999-01-01", &alice).await;
    assert_eq!(status, 400, "{stale}");
    assert_eq!(
        stale["error"]["code"],
        serde_json::json!("invalid_usage_range"),
        "{stale}"
    );
}

/// IRIDIUM_V1 D2.1（IR-B01 / ADR-IR-03）：客户端 `x-request-id` **不得**成为
/// 计费幂等键。旧形同值重放时上游被真实再调一次，但扣款/账单全按「重放」跳过；
/// 现行内部 `request_id` 由服务端生成 ⇒ 两次调用必须产生两行明细与两笔钱包流水。
#[tokio::test]
async fn client_request_id_cannot_suppress_billing() {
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

    for _ in 0..2 {
        let mut builder = Request::builder()
            .method("POST")
            .uri("/v1/chat/completions")
            .header("content-type", "application/json")
            // 同一客户端请求号重复提交 = 旧形的「账单黑洞」触发条件
            .header("x-request-id", "fixed-client-rid");
        for (k, v) in bearer(&token) {
            builder = builder.header(k.unwrap(), v);
        }
        let resp = build_app(state.clone())
            .oneshot(
                builder
                    .body(Body::from(
                        json!({"model":"my-gpt","messages":[{"role":"user","content":"hi"}]})
                            .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
    }
    state.business.reporter.flush().await.unwrap();

    let logs: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM call_logs WHERE user_id = ?")
        .bind(&seed.user_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(logs, 2, "两次真实调用必须各落一行明细");
    let charges: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM wallet_transactions WHERE user_id = ? AND kind = 'usage'",
    )
    .bind(&seed.user_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(charges, 2, "两次真实调用必须各扣一笔");
}
