//! 计价三额与「实付 = 折后应结额」基线集成判据。
//!
//! 改判留痕:本文件原为 TOPAZ_V1 D1「订阅包含额度」判据,LUTETIUM_V2 改判
//! 「实付 ≡ 应付」;FLEROVIUM_V1(第一百一十三次业主令⑥⑤)再改判 ——
//! * 原价(`list_micros`)与折后应结额(`quote_micros`)分列,倍率只作用于折后额;
//! * 资金实付归钱包域(`wallet_transactions.kind='usage'`),调用行零金额列;
//! * rollup 双列恒等(V5)语义随迁:`cost=Σquote`、`payable=Σlist`(仅消费行)。
//!
//! 文件名为历史锚(TOPAZ 批次),判据归属以本头注为准。

mod common;

use axum::body::Body;
use axum::http::Request;
use common::*;
use hermes_router_gateway::{build_app, AppState};
use serde_json::json;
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

async fn last_prices(pool: &sqlx::SqlitePool) -> (i64, i64, i64) {
    sqlx::query_as(
        "SELECT list_micros, multiplier_ppm, quote_micros \
         FROM call_logs WHERE record_type = 'consumption' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

/// AC-03 基线(FLEROVIUM 改判):标准档倍率 1× ⇒ 折后应结额 = 原价;
/// 钱包实付(usage 流水绝对值)= 折后应结额;连续两呼同值同律。
#[tokio::test]
async fn charged_equals_payable_on_standard_tier() {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    let token = access_token(&state, &seed.user_id);

    let body = json!({"model":"my-gpt","messages":[{"role":"user","content":"hi"}]});
    for round in 0..2 {
        let r = chat(&state, &token, body.clone()).await;
        assert_eq!(r.status(), 200, "第 {round} 呼应成功");
        state.business.reporter.flush().await.unwrap();
        let (list, multiplier, quote) = last_prices(&pool).await;
        assert!(list > 0, "原价恒算(仅计价模式+模型价): {list}");
        assert_eq!(multiplier, 1_000_000, "标准档缺省 1×");
        assert_eq!(quote, list, "令⑥:倍率 1 ⇒ 折后应结额 = 原价(第 {round} 呼)");
        // 实付 = 钱包 usage 流水(资金权威);调用行零金额列
        let paid: i64 = sqlx::query_scalar(
            "SELECT -amount_micros FROM wallet_transactions \
             WHERE kind = 'usage' AND ref_id = (\
               SELECT settlement_ref FROM call_logs \
               WHERE record_type = 'consumption' ORDER BY id DESC LIMIT 1)",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(paid, quote, "实付 = 折后应结额(第 {round} 呼)");
    }

    // 账本零 0 元成功行(改判前「额度内」会的形态)
    let zero_rows: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM call_logs \
         WHERE record_type = 'consumption' AND quote_micros = 0 AND list_micros > 0",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(zero_rows, 0, "不得再有「原价 > 0 而应结 0」的行");
}

/// AC-03 后半:rollup 双列恒等(V5;FLEROVIUM 语义 = cost=Σquote,payable=Σlist,仅消费行)。
#[tokio::test]
async fn rollup_identity_holds_for_both_price_columns() {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    let token = access_token(&state, &seed.user_id);

    let r = chat(
        &state,
        &token,
        json!({"model":"my-gpt","messages":[{"role":"user","content":"hi"}]}),
    )
    .await;
    assert_eq!(r.status(), 200);
    state.business.reporter.flush().await.unwrap();

    let (rc, rp): (i64, i64) = sqlx::query_as(
        // WO-155 T3:调用度量轨只含事实行;恒等按整表比较。
        "SELECT COALESCE(SUM(cost_micros),0), COALESCE(SUM(payable_micros),0) \
         FROM usage_call_rollup_hourly",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let (lc, lp): (i64, i64) = sqlx::query_as(
        "SELECT COALESCE(SUM(quote_micros),0), COALESCE(SUM(list_micros),0) FROM call_logs \
         WHERE record_type = 'consumption'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((rc, rp), (lc, lp), "V5 恒等(应结/原价双列;仅消费行)");
}

/// 按量档用户:折后应结额 = 原价(倍率 1;FERRUM_V1 D5 订阅族退役 ⇒ 全量同律)。
#[tokio::test]
async fn unsubscribed_charged_equals_payable() {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    let token = access_token(&state, &seed.user_id);

    let r = chat(
        &state,
        &token,
        json!({"model":"my-gpt","messages":[{"role":"user","content":"hi"}]}),
    )
    .await;
    assert_eq!(r.status(), 200);
    state.business.reporter.flush().await.unwrap();
    let (list, _multiplier, quote) = last_prices(&pool).await;
    assert!(list > 0);
    assert_eq!(quote, list, "未订阅 = 按量档 = 标准价(倍率 1)");
}
