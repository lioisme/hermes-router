//! UNHEXUNIUM_V1 D1(部署方 P0 工单验收 1/2/3):**归属补偿 × 终态触发器契约**。
//!
//! 生产事故(WO-158):启动补偿 `interrupt(None)` 全表广播的归属回填 UPDATE
//! 缺 `AND status IS NULL` → 命中「other + 终态 + 凭证匹配」行 →
//! `trg_call_logs_terminal_frozen`(baseline:3436)RAISE 1811 → worker 静默死亡
//! → 通道关闭 → 全站 500 "call writer closed"。触发器只在 'other'→'own' 时开火
//! ⇒ all-own 测试库对该路径结构性不可测(工单 §5)—— 本档即生产形态等价 fixture:
//! 播种「other+终态+匹配」与「other+开放+匹配」两行后实例化 sink,断言
//! ①writer 存活(旧码在此 1811 → begin 必败 = 负控承载)、②终态行归属零触碰、
//! ③开放行被修正为 own、④含 other 行的关停 drain 同样不触发(工单 P2-3)。

mod common;

use common::*;
use hermes_router_gateway::router::record::UsageSink;
use hermes_router_usage_sqlite::SqliteUsageReporter;
use sqlx::SqlitePool;
use std::sync::Arc;
use std::time::Duration;

fn make_sink(pool: &SqlitePool) -> Arc<dyn UsageSink> {
    Arc::new(hermes_router_gateway::usage::sink::SqliteUsageSink::new(
        Arc::new(SqliteUsageReporter::spawn(
            pool.clone(),
            Arc::new(hermes_router_gateway::usage::SqliteAttributionExistence),
            100,
            1,
            1,
        )),
    ))
}

/// 播种凭证链(channel_credentials → provider_instances → provider_credentials),
/// 返回 channel_credential_id(与 `caller_user_id` 构成 own 匹配对)。
async fn seed_credential_match(pool: &SqlitePool, channel_id: i64, submitter: &str) -> i64 {
    let credential_id = hermes_router_gateway::db::channel_credentials::create(
        pool,
        channel_id,
        "j58",
        b"placeholder",
        "••••",
    )
    .await
    .unwrap()
    .id;
    ensure_instance(pool, channel_id).await;
    let instance_id: i64 =
        sqlx::query_scalar("SELECT id FROM provider_instances WHERE channel_id = ?")
            .bind(channel_id)
            .fetch_one(pool)
            .await
            .unwrap();
    sqlx::query(
        "INSERT INTO provider_credentials \
         (credential_uid, instance_id, channel_credential_id, submitter_user_id, auth_method, created_at, updated_at) \
         VALUES (?, ?, ?, ?, 'api_key', 0, 0)",
    )
    .bind(hermes_router_gateway::db::provider_credentials::new_credential_uid())
    .bind(instance_id)
    .bind(credential_id)
    .bind(submitter)
    .execute(pool)
    .await
    .unwrap();
    credential_id
}

/// 播种一条 call_logs 行(ownership 列 = other 由表缺省承载;open=false = 终态 SUCCESS)。
async fn seed_call_row(
    pool: &SqlitePool,
    request_id: &str,
    user: &str,
    credential_id: i64,
    open: bool,
) {
    let now = hermes_core_primitives::time::now_epoch();
    let sql = if open {
        // 在途行三件套 = phase NOT NULL + status NULL + finished_at NULL(表 CHECK)
        "INSERT INTO call_logs (request_id, user_id, caller_user_id, credential_id, record_type, \
         attempt_no, started_at, started_at_source, created_at, phase, status) \
         VALUES (?, ?, ?, ?, 'consumption', 0, ?, 'captured', ?, 'matching', NULL)"
    } else {
        "INSERT INTO call_logs (request_id, user_id, caller_user_id, credential_id, record_type, \
         attempt_no, started_at, started_at_source, finished_at, created_at, status, quote_micros) \
         VALUES (?, ?, ?, ?, 'consumption', 0, ?, 'captured', ?, ?, 1, 100)"
    };
    let q = sqlx::query(sql)
        .bind(request_id)
        .bind(user)
        .bind(user)
        .bind(credential_id)
        .bind(now);
    let q = if open {
        q.bind(now)
    } else {
        q.bind(now).bind(now)
    };
    q.execute(pool).await.unwrap();
}

#[tokio::test]
async fn startup_recovery_touches_only_open_rows() {
    let (pool, _dir) = setup_db().await;
    let seed = seed_full(&pool, "http://127.0.0.1:1", "priority_weight", 1).await;
    let credential_id = seed_credential_match(&pool, seed.channel_id, &seed.user_id).await;
    // 行 A = other + 终态 + 凭证匹配(触发器不变量的靶;旧码在此 1811)
    seed_call_row(&pool, "terminal-other", &seed.user_id, credential_id, false).await;
    // 行 B = other + 开放 + 凭证匹配(启动补偿应修正为 own)
    seed_call_row(&pool, "open-other", &seed.user_id, credential_id, true).await;

    let sink = make_sink(&pool);
    // ①writer 存活:begin 成功 = 通道活着(旧码:startup recovery 1811 → begin 必败)
    let guard = tokio::time::timeout(
        Duration::from_secs(10),
        sink.begin(hermes_router_gateway::router::inflight::InflightBegin {
            request_id: "live-1".into(),
            user_id: seed.user_id.clone(),
            api_key_id: None,
            started_at: hermes_core_primitives::time::now_epoch(),
            client_ip: String::new(),
            user_agent: String::new(),
            stream: false,
            request_path: "/v1/chat/completions".into(),
            reasoning_effort: None,
        }),
    )
    .await
    .expect("begin 未在窗口内确认")
    .expect("writer 必须存活(旧码 = 1811 → call writer closed)");
    drop(guard);
    // ④关停 drain 径:含 other 行的库上 Shutdown 广播同样不得触发 1811(工单 P2-3)
    sink.shutdown().await.unwrap();

    // ②终态行归属零触碰(触发器不变量保持)
    let (ownership_a,): (String,) = sqlx::query_as(
        "SELECT credential_ownership FROM call_logs WHERE request_id = 'terminal-other'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(ownership_a, "other", "终态行归属必须零触碰(已定型事实)");
    // ③开放行被启动补偿修正为 own,并被关停清扫终态(interrupt 503 径)
    let (ownership_b, status_b): (String, i64) = sqlx::query_as(
        "SELECT credential_ownership, status FROM call_logs WHERE request_id = 'open-other'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(ownership_b, "own", "开放行必须被启动补偿修正为 own");
    assert_eq!(status_b, 0, "开放行必须被关停清扫终态(interrupt 径)");
}
