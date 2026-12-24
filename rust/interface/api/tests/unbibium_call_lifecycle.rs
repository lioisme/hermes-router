#[path = "common/mod.rs"]
mod common;
use hermes_router_gateway::router::inflight::InflightBegin;
use hermes_router_gateway::router::record::{UsageRecord, UsageSink, UsageStatus};
use hermes_router_gateway::usage::{SqliteUsageReporter, SqliteUsageSink};
use std::sync::Arc;

fn record(id: &str, success: bool, estimated: i64) -> UsageRecord {
    UsageRecord {
        request_id: id.into(),
        user_id: "u1".into(),
        credential_ownership: hermes_router_usage_sqlite::CredentialOwnership::Other,
        api_key_id: None,
        virtual_model_id: None,
        physical_model_id: None,
        channel_id: None,
        credential_id: None,
        prompt_tokens: 10,
        completion_tokens: 8,
        total_tokens: 18,
        cached_tokens: 0,
        cache_write_tokens: 0,
        cache_write_1h_tokens: 0,
        reasoning_tokens: 0,
        list_micros: 100,
        sale_quote_micros: 100,
        sale_multiplier_ppm: 1_000_000,
        purchase_multiplier_ppm: 1_000_000,
        production: None,
        payer_kind: "user",
        payee_kind: "platform",
        settlement_status: "unsettled",
        price_version_id: None,
        billing_mode: "per_token",
        rate_input_micros: 0,
        rate_output_micros: 0,
        rate_cache_read_micros: 0,
        rate_cache_write_micros: 0,
        conversion_json: None,
        latency_ms: Some(1),
        ttft_ms: None,
        duration_ms: Some(1),
        usage_estimated: estimated,
        // UNQUADPENTIUM_V1 令⑤:本夹具钉「估算不计费」关态语义。
        bill_estimated: false,
        status: if success {
            UsageStatus::Success
        } else {
            UsageStatus::Error
        },
        error_message: None,
        error_code: None,
        error_source: None,
        upstream_status: None,
        http_status: None,
        client_ip: "".into(),
        user_agent: "".into(),
        upstream_request_id: None,
        request_path: "/v1/chat/completions".into(),
        stream: Some(0),
        reasoning_effort: None,
        upstream_detail: None,
        upstream_bytes: 0,
        downstream_bytes: 0,
        upstream_path: None,
        created_at: hermes_core_primitives::time::now_epoch(),
        video_task: None,
        matches: Vec::new(),
    }
}

#[tokio::test]
async fn lifecycle_finalize_charges_in_same_transaction() {
    let (pool, _dir) = common::setup_db().await;
    hermes_router_gateway::db::users::register(
        &pool,
        "u1",
        "user1",
        Some("user1@example.com"),
        "hash",
    )
    .await
    .unwrap();
    common::fund_wallet(&pool, "u1", 1_000).await;
    let sink = SqliteUsageSink::new(Arc::new(SqliteUsageReporter::spawn(
        pool.clone(),
        Arc::new(hermes_router_gateway::usage::SqliteAttributionExistence),
        100,
        1,
        1,
    )));
    let guard = sink
        .begin(InflightBegin {
            request_id: "success".into(),
            user_id: "u1".into(),
            api_key_id: None,
            started_at: hermes_core_primitives::time::now_epoch(),
            client_ip: "".into(),
            user_agent: "".into(),
            stream: false,
            request_path: "/v1/chat/completions".into(),
            reasoning_effort: Some("high".into()),
        })
        .await
        .unwrap();
    let active: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM call_logs WHERE request_id='success'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(active, 0, "进行中不落跨请求行");
    sink.finalize(record("success", true, 0)).await.unwrap();
    sink.finalize(record("success", true, 0)).await.unwrap();
    drop(guard);
    assert_eq!(
        hermes_router_commerce::wallet::balance(&pool, "u1")
            .await
            .unwrap(),
        900
    );
    let calls: i64 = sqlx::query_scalar("SELECT SUM(calls) FROM usage_call_rollup_hourly")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(calls, 1);
    for (id, success, estimated) in [("failure", false, 0), ("estimated", true, 1)] {
        sink.finalize(record(id, success, estimated)).await.unwrap();
    }
    assert_eq!(
        hermes_router_commerce::wallet::balance(&pool, "u1")
            .await
            .unwrap(),
        900
    );
    let zero: Vec<(String, i64)> = sqlx::query_as(
        "SELECT settlement_status, quote_micros FROM call_logs WHERE record_type='consumption' AND request_id IN ('failure','estimated') ORDER BY request_id",
    ).fetch_all(&pool).await.unwrap();
    assert_eq!(
        zero,
        vec![("zero_value".into(), 0), ("zero_value".into(), 0)]
    );
}

#[tokio::test]
async fn complete_per_request_needs_no_tokens_but_failure_never_charges() {
    let (pool, _dir) = common::setup_db().await;
    hermes_router_gateway::db::users::register(&pool, "u1", "perrequest", None, "hash")
        .await
        .unwrap();
    common::fund_wallet(&pool, "u1", 1_000).await;
    let sink = SqliteUsageSink::new(Arc::new(SqliteUsageReporter::spawn(
        pool.clone(),
        Arc::new(hermes_router_gateway::usage::SqliteAttributionExistence),
        100,
        1,
        1,
    )));
    for (id, success) in [("request-ok", true), ("request-fail", false)] {
        let mut r = record(id, success, 1);
        r.billing_mode = "per_request";
        r.prompt_tokens = 0;
        r.completion_tokens = 0;
        r.total_tokens = 0;
        sink.finalize(r).await.unwrap();
    }
    assert_eq!(
        hermes_router_commerce::wallet::balance(&pool, "u1")
            .await
            .unwrap(),
        900
    );
    let quote: i64 =
        sqlx::query_scalar("SELECT quote_micros FROM call_logs WHERE request_id='request-fail'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(quote, 0);
}

#[tokio::test]
async fn retry_trail_and_failure_rollback_are_atomic() {
    let (pool, _dir) = common::setup_db().await;
    let seed = common::seed_full(&pool, "http://127.0.0.1:1", "failover", 1).await;
    let sink = SqliteUsageSink::new(Arc::new(SqliteUsageReporter::spawn(
        pool.clone(),
        Arc::new(hermes_router_gateway::usage::SqliteAttributionExistence),
        100,
        1,
        1,
    )));
    let mut r = record("retry", true, 0);
    r.user_id = seed.user_id.clone();
    r.physical_model_id = Some(seed.physical_model_ids[0]);
    r.channel_id = Some(seed.channel_id);
    let before = hermes_router_commerce::wallet::balance(&pool, &seed.user_id)
        .await
        .unwrap();
    sqlx::query("CREATE TRIGGER reject_finalize BEFORE INSERT ON wallet_transactions WHEN NEW.ref_id='retry' BEGIN SELECT RAISE(ABORT,'test atomic rollback'); END")
        .execute(&pool).await.unwrap();
    assert!(sink.finalize(r.clone()).await.is_err());
    assert_eq!(
        hermes_router_commerce::wallet::balance(&pool, &seed.user_id)
            .await
            .unwrap(),
        before
    );
    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM call_logs WHERE request_id='retry'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, 0, "失败终态不留下半条调用事实");
    sqlx::query("DROP TRIGGER reject_finalize")
        .execute(&pool)
        .await
        .unwrap();
    sink.finalize(r).await.unwrap();
    let charged: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM wallet_transactions WHERE kind='usage' AND ref_id='retry'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(charged, 1);
}
