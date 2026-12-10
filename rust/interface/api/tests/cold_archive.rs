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
