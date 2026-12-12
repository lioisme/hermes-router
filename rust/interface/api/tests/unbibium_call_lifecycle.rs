#[path = "common/mod.rs"]
mod common;
use hermes_router_gateway::router::inflight::{AttemptRef, InflightBegin, InflightState};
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
        created_at: hermes_core_primitives::time::now_epoch(),
        video_task: None,
        matches: Vec::new(),
    }
}
async fn begin(
    s: &SqliteUsageSink,
    id: &str,
) -> hermes_router_gateway::router::record::RequestGuard {
    s.begin(InflightBegin {
        request_id: id.into(),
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
    .unwrap()
}

#[tokio::test]
async fn lifecycle_confirmed_retry_cancel_and_atomic_finalize() {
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
    let owner = begin(&sink, "success").await;
    let active: (Option<i64>, String) =
        sqlx::query_as("SELECT status,phase FROM call_logs WHERE request_id='success'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(active, (None, "requesting".into()));
    sink.transition("success", InflightState::Matching, None)
        .await
        .unwrap();
    sink.finalize(record("success", true, 0)).await.unwrap();
    sink.finalize(record("success", true, 0)).await.unwrap();
    drop(owner);
    sink.flush().await.unwrap();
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
        let guard = begin(&sink, id).await;
        sink.finalize(record(id, success, estimated)).await.unwrap();
        drop(guard);
    }
    let guard = begin(&sink, "cancel").await;
    drop(guard);
    sink.flush().await.unwrap();
    assert_eq!(
        hermes_router_commerce::wallet::balance(&pool, "u1")
            .await
            .unwrap(),
        900
    );
    let final_state: (i64, Option<String>, i64) =
        sqlx::query_as("SELECT status,phase,quote_micros FROM call_logs WHERE request_id='cancel'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(final_state, (0, None, 0));
    let ongoing = begin(&sink, "shutdown-active").await;
    sink.shutdown().await.unwrap();
    drop(ongoing);
    let active: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM call_logs WHERE status IS NULL")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(active, 0, "关停不能保留永久进行时");
}

#[tokio::test]
async fn retries_are_distinct_production_rows_and_atomic_failure_rolls_back_wallet() {
    let (pool, _dir) = common::setup_db().await;
    let seed = common::seed_full(&pool, "http://127.0.0.1:1", "failover", 1).await;
    let sink = SqliteUsageSink::new(Arc::new(SqliteUsageReporter::spawn(
        pool.clone(),
        Arc::new(hermes_router_gateway::usage::SqliteAttributionExistence),
        100,
        1,
        1,
    )));
    let id = "retry";
    let guard = sink
        .begin(InflightBegin {
            request_id: id.into(),
            user_id: seed.user_id.clone(),
            api_key_id: None,
            started_at: hermes_core_primitives::time::now_epoch(),
            client_ip: "".into(),
            user_agent: "".into(),
            stream: false,
            request_path: "/v1/chat/completions".into(),
            reasoning_effort: None,
        })
        .await
        .unwrap();
    let who = AttemptRef {
        physical_model_id: seed.physical_model_ids[0],
        channel_id: seed.channel_id,
        endpoint_id: None,
        credential_id: None,
        producer_user_id: None,
        upstream_path: None, // 批3R(Q7):测试腿无出站,诚实缺位
    };
    sink.attempt(id, who.clone()).await.unwrap();
    // UNBITRIUM D4:attempt_outcome 九参(上游状态/网关状态/失败类/客户端文案/原文/耗时)
    sink.attempt_outcome(
        id,
        who.clone(),
        false,
        Some(503),
        Some(503),
        Some("upstream_server_error".into()),
        Some("no".into()),
        Some("no".into()),
        350,
    )
    .await
    .unwrap();
    sink.attempt(id, who.clone()).await.unwrap();
    let before = hermes_router_commerce::wallet::balance(&pool, &seed.user_id)
        .await
        .unwrap();
    sqlx::query("CREATE TRIGGER reject_finalize BEFORE UPDATE ON call_logs WHEN NEW.request_id='retry' AND NEW.status=1 BEGIN SELECT RAISE(ABORT,'test atomic rollback'); END").execute(&pool).await.unwrap();
    let mut r = record(id, true, 0);
    r.user_id = seed.user_id.clone();
    r.physical_model_id = Some(seed.physical_model_ids[0]);
    r.channel_id = Some(seed.channel_id);
    assert!(sink.finalize(r.clone()).await.is_err());
    assert_eq!(
        hermes_router_commerce::wallet::balance(&pool, &seed.user_id)
            .await
            .unwrap(),
        before
    );
    sqlx::query("DROP TRIGGER reject_finalize")
        .execute(&pool)
        .await
        .unwrap();
    sink.finalize(r).await.unwrap();
    drop(guard);
    sink.flush().await.unwrap();
    let attempt_ms: i64 = sqlx::query_scalar(
        "SELECT elapsed_ms FROM call_matches WHERE request_id='retry' AND attempt_no=1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        attempt_ms, 350,
        "失败尝试耗时 = 调用点 Instant 单源毫秒(亚秒不截零)"
    );
    let legs:Vec<(i64,i64,i64)>=sqlx::query_as("SELECT attempt_no,status,quote_micros FROM call_logs WHERE request_id='retry' AND record_type='production' ORDER BY attempt_no").fetch_all(&pool).await.unwrap();
    assert_eq!(legs, vec![(1, 0, 0), (2, 1, 100)]);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM call_matches WHERE request_id='retry'")
            .fetch_one(&pool)
            .await
            .unwrap(),
        2
    );
    sink.shutdown().await.unwrap();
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
        let owner = begin(&sink, id).await;
        let mut r = record(id, success, 1);
        r.billing_mode = "per_request";
        r.prompt_tokens = 0;
        r.completion_tokens = 0;
        r.total_tokens = 0;
        sink.finalize(r).await.unwrap();
        drop(owner);
    }
    sink.flush().await.unwrap();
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
    sink.shutdown().await.unwrap();
}

/// WO-156 D11:归属在选腿时刻即落列 —— 进行时行已是 `call`(own),不再等结算。
#[tokio::test]
async fn attempt_freezes_ownership_before_terminal() {
    use hermes_router_usage_sqlite::CredentialOwnership;

    let (pool, _dir) = common::setup_db().await;
    let seed = common::seed_full(&pool, "http://upstream.test", "priority_weight", 1).await;
    let sink = SqliteUsageSink::new(Arc::new(SqliteUsageReporter::spawn(
        pool.clone(),
        Arc::new(hermes_router_gateway::usage::SqliteAttributionExistence),
        100,
        1,
        1,
    )));
    let guard = sink
        .begin(InflightBegin {
            request_id: "inflight-own".into(),
            user_id: seed.user_id.clone(),
            api_key_id: None,
            started_at: hermes_core_primitives::time::now_epoch(),
            client_ip: "".into(),
            user_agent: "".into(),
            stream: false,
            request_path: "/v1/chat/completions".into(),
            reasoning_effort: None,
        })
        .await
        .unwrap();
    sink.transition(
        "inflight-own",
        InflightState::Matching,
        Some(seed.virtual_model_id),
    )
    .await
    .unwrap();
    sink.attempt(
        "inflight-own",
        AttemptRef {
            physical_model_id: seed.physical_model_ids[0],
            channel_id: seed.channel_id,
            endpoint_id: None,
            credential_id: None,
            producer_user_id: Some(seed.user_id.clone()),
            upstream_path: None,
        },
    )
    .await
    .unwrap();
    // PHOSPHORUS_V1 起 attempt = 非阻塞投递(不等 writer ack);flush = 同一队列屏障,
    // 保证断言读到已落库的归属列(旧形在队列未消费时读默认 other = 竞态假红)。
    sink.flush().await.unwrap();
    let ownership: String = sqlx::query_scalar(
        "SELECT credential_ownership FROM call_logs WHERE request_id='inflight-own' AND status IS NULL",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(ownership, CredentialOwnership::Own.as_str());
    drop(guard);
    sink.flush().await.unwrap();
}

async fn wait_for_outbox(pool: &sqlx::SqlitePool, request_id: &str) {
    for _ in 0..200 {
        let n: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM settlement_outbox WHERE event_id = ?")
                .bind(request_id)
                .fetch_one(pool)
                .await
                .unwrap();
        if n > 0 {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    panic!("settlement intent {request_id} was never enqueued");
}

/// CALL_LEDGER_DECOUPLE_V1: finalize must commit the call row and the intent
/// without touching a single wallet/ledger table.
#[tokio::test]
async fn finalize_enqueues_intent_without_touching_the_wallet() {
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
    let guard = begin(&sink, "decoupled").await;
    sink.finalize(record("decoupled", true, 0)).await.unwrap();
    drop(guard);
    wait_for_outbox(&pool, "decoupled").await;

    let wallet_tx: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM wallet_transactions WHERE ref_id = 'decoupled'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        wallet_tx, 0,
        "request transaction must not write wallet rows"
    );
    assert_eq!(
        hermes_router_commerce::wallet::balance(&pool, "u1")
            .await
            .unwrap(),
        1_000
    );
    let status: String =
        sqlx::query_scalar("SELECT status FROM settlement_outbox WHERE event_id = 'decoupled'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(status, "pending");

    hermes_router_gateway::usage::settlement::drain(&pool)
        .await
        .unwrap();
    assert_eq!(
        hermes_router_commerce::wallet::balance(&pool, "u1")
            .await
            .unwrap(),
        900
    );
    let wallet_tx: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM wallet_transactions WHERE ref_id = 'decoupled' AND kind = 'usage'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(wallet_tx, 1);

    // Replay is idempotent: a second drain must not charge again.
    hermes_router_gateway::usage::settlement::drain(&pool)
        .await
        .unwrap();
    assert_eq!(
        hermes_router_commerce::wallet::balance(&pool, "u1")
            .await
            .unwrap(),
        900
    );
}

/// A wallet failure must not roll back or block the call record.
#[tokio::test]
async fn wallet_failure_does_not_roll_back_the_call_record() {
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
    sqlx::raw_sql(
        "CREATE TRIGGER reject_settlement BEFORE INSERT ON wallet_transactions \
         WHEN NEW.ref_id = 'boom' BEGIN SELECT RAISE(ABORT, 'boom'); END;",
    )
    .execute(&pool)
    .await
    .unwrap();
    let sink = SqliteUsageSink::new(Arc::new(SqliteUsageReporter::spawn(
        pool.clone(),
        Arc::new(hermes_router_gateway::usage::SqliteAttributionExistence),
        100,
        1,
        1,
    )));
    let guard = begin(&sink, "boom").await;
    sink.finalize(record("boom", true, 0)).await.unwrap();
    drop(guard);
    wait_for_outbox(&pool, "boom").await;

    hermes_router_gateway::usage::settlement::drain(&pool)
        .await
        .unwrap();
    let call: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM call_logs WHERE request_id = 'boom' AND status = 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(call, 1, "call record survives a wallet failure");
    let state: (String, i64) =
        sqlx::query_as("SELECT status, attempts FROM settlement_outbox WHERE event_id = 'boom'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(state.0, "pending");
    assert!(state.1 >= 1);

    sqlx::raw_sql("DROP TRIGGER reject_settlement;")
        .execute(&pool)
        .await
        .unwrap();
    for _ in 0..200 {
        hermes_router_gateway::usage::settlement::drain(&pool)
            .await
            .unwrap();
        let done: String =
            sqlx::query_scalar("SELECT status FROM settlement_outbox WHERE event_id = 'boom'")
                .fetch_one(&pool)
                .await
                .unwrap();
        if done == "done" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert_eq!(
        hermes_router_commerce::wallet::balance(&pool, "u1")
            .await
            .unwrap(),
        900
    );
}

/// A hold with a live settlement intent must survive its TTL.
#[tokio::test]
async fn pending_intent_keeps_the_hold_alive() {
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
    let now = hermes_core_primitives::time::now_epoch();
    hermes_router_commerce::wallet::place_hold(
        &pool,
        "u1",
        "held-call",
        300,
        1,
        hermes_core_data::TimeStamp(now - 10),
    )
    .await
    .unwrap();
    let mut conn = pool.acquire().await.unwrap();
    hermes_router_commerce::settlement::enqueue_tx(
        &mut conn,
        hermes_router_commerce::settlement::NewIntent {
            event_id: "held-call",
            event_type: "usage_release",
            subject_user_id: "u1",
            amount_micros: 0,
            payload: r#"{"request_id":"held-call"}"#,
            now,
        },
    )
    .await
    .unwrap();
    drop(conn);
    let expired = hermes_router_commerce::wallet::expire_holds(&pool, now, 100)
        .await
        .unwrap();
    assert_eq!(expired, 0, "a hold with a live intent must not expire");

    hermes_router_gateway::usage::settlement::drain(&pool)
        .await
        .unwrap();
    let hold_state: String =
        sqlx::query_scalar("SELECT state FROM wallet_holds WHERE request_id = 'held-call'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(hold_state, "settled");
}
