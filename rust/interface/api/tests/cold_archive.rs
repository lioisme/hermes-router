//! COLD_ARCHIVE_V1: count-threshold archive keeps the hot table bounded,
//! writes readable NDJSON.gz, and leaves rollups (KPIs) intact.

#[path = "common/mod.rs"]
mod common;

use std::io::{BufRead, BufReader};

use flate2::read::GzDecoder;

#[tokio::test]
async fn call_log_archive_trims_hot_rows_and_preserves_rollups() {
    let (pool, dir) = common::setup_db().await;
    let now = hermes_core_primitives::time::now_epoch();
    // 30 settled calls, one per hour, so the archived window ends on a clean
    // hour boundary.
    for i in 0..30 {
        let ts = now - (30 - i) * 3600;
        sqlx::query(
            "INSERT INTO call_logs \
             (request_id, record_type, attempt_no, status, started_at, started_at_source, \
              finished_at, settlement_status, created_at) \
             VALUES (?, 'consumption', 0, 1, ?, 'captured', ?, 'user_paid', ?)",
        )
        .bind(format!("req-{i}"))
        .bind(ts)
        .bind(ts)
        .bind(ts)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO call_matches \
             (request_id, attempt_no, outcome, started_at, elapsed_ms, created_at) \
             VALUES (?, 0, 'matched', ?, 0, ?)",
        )
        .bind(format!("req-{i}"))
        .bind(ts)
        .bind(ts)
        .execute(&pool)
        .await
        .unwrap();
    }

    let report = hermes_router_gateway::db::archive::run_with(
        &pool,
        &dir.path().join("router.db").to_string_lossy(),
        now,
        10, // threshold
        50, // low water: target 5, release min(25, 10) = 10
        10, // batch
    )
    .await
    .unwrap()
    .expect("archive should run");

    assert_eq!(report.rows, 10);
    let hot: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM call_logs")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(hot, 20, "hot table trimmed to 20");
    let matches: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM call_matches")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(matches, 20, "matches for archived requests removed too");

    let status: String =
        sqlx::query_scalar("SELECT status FROM archive_runs ORDER BY id DESC LIMIT 1")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(status, "done");
    let watermark: i64 = sqlx::query_scalar(
        "SELECT watermark_created_at FROM archive_state WHERE table_name='call_logs'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(watermark > 0);

    // NDJSON.gz: one archived line per row.
    let file = std::fs::File::open(&report.path).unwrap();
    let lines = BufReader::new(GzDecoder::new(file))
        .lines()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(lines.len(), 10);
    let first: serde_json::Value = serde_json::from_str(&lines[0]).unwrap();
    assert_eq!(first["record_type"], "consumption");

    // Rollups are append-only history: archive never deletes them, and a
    // rebuild only recomputes the hot window.
    let calls_before: i64 = sqlx::query_scalar("SELECT SUM(calls) FROM usage_call_rollup_hourly")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(calls_before, 30, "all 30 calls remain aggregated");
    hermes_router_usage_sqlite::call_logs::rebuild_rollup(&pool)
        .await
        .unwrap();
    let calls_after: i64 = sqlx::query_scalar("SELECT SUM(calls) FROM usage_call_rollup_hourly")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        calls_after, 30,
        "rebuild must not drop archived aggregate history"
    );
}

/// T13:按表归档——settlement_outbox 终态行导出后删除并推进水位;
/// wallet_transactions(用户存活禁删)仅导出+水位标记,热行保留。
#[tokio::test]
async fn per_table_archive_deletes_terminal_outbox_and_keeps_wallet_hot() {
    let (pool, dir) = common::setup_db().await;
    let now = hermes_core_primitives::time::now_epoch();
    let db_path = dir.path().join("router.db").to_string_lossy().to_string();

    // outbox:12 行 done(终态可归档)+ 3 行 pending(不可归档)。
    for i in 0..12 {
        sqlx::query(
            "INSERT INTO settlement_outbox (event_id, event_type, payload, status, attempts, next_attempt_at, created_at, updated_at) \
             VALUES (?, 'test.event', '{}', 'done', 1, ?, ?, ?)",
        )
        .bind(format!("evt-done-{i}"))
        .bind(now)
        .bind(now - 1000 + i)
        .bind(now - 1000 + i)
        .execute(&pool)
        .await
        .unwrap();
    }
    for i in 0..3 {
        sqlx::query(
            "INSERT INTO settlement_outbox (event_id, event_type, payload, status, attempts, next_attempt_at, created_at, updated_at) \
             VALUES (?, 'test.event', '{}', 'pending', 0, ?, ?, ?)",
        )
        .bind(format!("evt-pending-{i}"))
        .bind(now)
        .bind(now - 500 + i)
        .bind(now - 500 + i)
        .execute(&pool)
        .await
        .unwrap();
    }
    // wallet:插入一条用户流水(用户存活 => 禁删触发器在案,仅导出)。
    sqlx::query(
        "INSERT INTO users (id, username, password_hash, created_at, updated_at) \
         VALUES ('u-archive', 'archiver', 'x', ?, ?)",
    )
    .bind(now - 2000)
    .bind(now - 2000)
    .execute(&pool)
    .await
    .unwrap();
    for i in 0..5 {
        sqlx::query(
            "INSERT INTO wallet_transactions (user_id, kind, amount_micros, balance_after, created_at) \
             VALUES ('u-archive', 'topup', 1000, ?, ?)",
        )
        .bind(1000 * (i + 1))
        .bind(now - 900 + i)
        .execute(&pool)
        .await
        .unwrap();
    }

    // 显式阈值入口(不依赖进程 env,并行测试安全):outbox 阈值 10、wallet 阈值 3。
    for spec in hermes_router_gateway::db::archive::ARCHIVE_TABLES {
        let threshold = if spec.table == "settlement_outbox" {
            10
        } else {
            3
        };
        hermes_router_gateway::db::archive::run_one_table(
            &pool, &db_path, now, spec, threshold, 50, 100_000,
        )
        .await
        .unwrap();
    }

    let done_left: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM settlement_outbox WHERE status = 'done'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(done_left < 12, "终态 outbox 行应被导出删除,余 {done_left}");
    let pending_left: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM settlement_outbox WHERE status = 'pending'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(pending_left, 3, "pending 行不可归档");
    let wallet_hot: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM wallet_transactions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(wallet_hot, 5, "账本热行保留(禁删),仅导出标记");
    let wm: i64 = sqlx::query_scalar(
        "SELECT watermark_id FROM archive_state WHERE table_name = 'wallet_transactions'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(wm > 0, "wallet 水位应推进");
}
