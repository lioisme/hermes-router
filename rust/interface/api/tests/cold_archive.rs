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

/// T7(2026-12-15 令⑦):阈值量纲 = 未归档行数(COUNT),不是 `COUNT - max_id`。
/// 稀疏 id 场景:首趟推进水位后,新增行仍应再次触发。
#[tokio::test]
async fn archive_threshold_uses_row_count_not_watermark_id() {
    let (pool, dir) = common::setup_db().await;
    let now = hermes_core_primitives::time::now_epoch();
    let db_path = dir.path().join("router.db").to_string_lossy().to_string();

    let insert = |id: i64, tag: String| {
        sqlx::query(
            "INSERT INTO call_logs \
             (id, request_id, record_type, attempt_no, status, started_at, started_at_source, \
              finished_at, settlement_status, created_at) \
             VALUES (?, ?, 'consumption', 0, 1, ?, 'captured', ?, 'user_paid', ?)",
        )
        .bind(id)
        .bind(tag)
        .bind(now - 100)
        .bind(now - 100)
        .bind(now - 100)
    };

    // 高起点稀疏 id:旧实现 `COUNT(*) - watermark(max_id)` 在首趟后转负。
    for i in 0..10 {
        insert(100_000 + i, format!("sparse-{i}"))
            .execute(&pool)
            .await
            .unwrap();
    }
    let first = hermes_router_gateway::db::archive::run_with(&pool, &db_path, now, 5, 50, 100)
        .await
        .unwrap()
        .expect("首趟应触发");
    assert_eq!(first.rows, 8, "release = 10 - 5*50% = 8");

    // 低于阈值:不再触发(防止每趟空转)。
    let quiet = hermes_router_gateway::db::archive::run_with(&pool, &db_path, now, 5, 50, 100)
        .await
        .unwrap();
    assert!(quiet.is_none(), "热行 2 <= 阈值 5 时不应触发");

    // 新增后再次超阈值:旧实现因 watermark(≈100007)远大于行数而永不触发。
    for i in 0..6 {
        insert(200_000 + i, format!("sparse-new-{i}"))
            .execute(&pool)
            .await
            .unwrap();
    }
    let again = hermes_router_gateway::db::archive::run_with(&pool, &db_path, now, 5, 50, 100)
        .await
        .unwrap()
        .expect("新增后应再次触发");
    assert!(again.rows > 0);
}

/// T7:自动 `run()` 与手动路径同吃 settings 的 low_water/batch(env 仅初值)。
#[tokio::test]
async fn auto_archive_uses_settings_low_water_and_batch() {
    use hermes_router_platform::db::settings;

    let (pool, dir) = common::setup_db().await;
    let now = hermes_core_primitives::time::now_epoch();
    let db_path = dir.path().join("router.db").to_string_lossy().to_string();

    let total = 10_005i64;
    sqlx::query(
        "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c WHERE x < ?) \
         INSERT INTO call_logs \
         (request_id, record_type, attempt_no, status, started_at, started_at_source, \
          finished_at, settlement_status, created_at) \
         SELECT 'bulk-' || x, 'consumption', 0, 1, ?, 'captured', ?, 'user_paid', ? FROM c",
    )
    .bind(total)
    .bind(now - 100)
    .bind(now - 100)
    .bind(now - 100)
    .execute(&pool)
    .await
    .unwrap();

    settings::set(&pool, settings::KEY_ARCHIVE_CALL_LOGS_ROWS, "10000")
        .await
        .unwrap();
    // 低水位 90% + 每趟 5000(settings 热层):release = 10005 - 9000 = 1005。
    settings::set(&pool, settings::KEY_ARCHIVE_LOW_WATER_PCT, "90")
        .await
        .unwrap();
    settings::set(&pool, settings::KEY_ARCHIVE_BATCH_ROWS, "5000")
        .await
        .unwrap();

    let reports = hermes_router_gateway::db::archive::run(&pool, &db_path, now)
        .await
        .unwrap();
    let call_logs = reports
        .iter()
        .find(|r| r.path.to_string_lossy().contains("call_logs"))
        .expect("自动路径应归档 call_logs");
    assert_eq!(call_logs.rows, 1_005, "settings low_water=90 生效");
}

/// T7:归档清单落 checksum 与 call_matches 伴生路径。
#[tokio::test]
async fn archive_run_records_checksum_and_companion_path() {
    let (pool, dir) = common::setup_db().await;
    let now = hermes_core_primitives::time::now_epoch();
    let db_path = dir.path().join("router.db").to_string_lossy().to_string();
    for i in 0..6 {
        let tag = format!("ck-{i}");
        sqlx::query(
            "INSERT INTO call_logs \
             (request_id, record_type, attempt_no, status, started_at, started_at_source, \
              finished_at, settlement_status, created_at) \
             VALUES (?, 'consumption', 0, 1, ?, 'captured', ?, 'user_paid', ?)",
        )
        .bind(&tag)
        .bind(now - 100)
        .bind(now - 100)
        .bind(now - 100)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO call_matches \
             (request_id, attempt_no, outcome, started_at, elapsed_ms, created_at) \
             VALUES (?, 0, 'matched', ?, 0, ?)",
        )
        .bind(&tag)
        .bind(now - 100)
        .bind(now - 100)
        .execute(&pool)
        .await
        .unwrap();
    }
    hermes_router_gateway::db::archive::run_with(&pool, &db_path, now, 3, 50, 10)
        .await
        .unwrap()
        .expect("应触发归档");

    let (checksum, companion): (Option<String>, Option<String>) = sqlx::query_as(
        "SELECT checksum, companion_path FROM archive_runs ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let checksum = checksum.expect("checksum 应落库");
    assert_eq!(checksum.len(), 64, "SHA-256 hex");
    let companion = companion.expect("call_matches 伴生路径应落库");
    assert!(std::path::Path::new(&companion).exists());
}

/// T7:归档管理 API —— 清单/下载/批量删除,且拒绝归档根之外的文件。
#[tokio::test]
async fn archive_management_lists_downloads_and_deletes_safely() {
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    let (pool, dir) = common::setup_db().await;
    let cfg = common::test_config(&common::pool_path(&dir));
    let state = common::build_state(pool.clone(), cfg, String::new()).await;
    let root =
        hermes_router_gateway::db::users::register_auto(&pool, "arc-admin", Some("arc@x.com"), "h")
            .await
            .unwrap();
    let token = common::access_token(&state, &root.id);

    let archive_dir = dir.path().join("archive").join("call_logs");
    std::fs::create_dir_all(&archive_dir).unwrap();
    let good = archive_dir.join("call_logs-test-1.ndjson.gz");
    std::fs::write(&good, b"hello-archive").unwrap();
    let now = hermes_core_primitives::time::now_epoch();
    let good_id: i64 = sqlx::query_scalar(
        "INSERT INTO archive_runs \
         (table_name, file_path, min_id, max_id, rows, bytes, status, created_at, checksum) \
         VALUES ('call_logs', ?, 1, 1, 1, 13, 'done', ?, ?) RETURNING id",
    )
    .bind(good.to_string_lossy().to_string())
    .bind(now)
    .bind("a".repeat(64))
    .fetch_one(&pool)
    .await
    .unwrap();
    let outside_id: i64 = sqlx::query_scalar(
        "INSERT INTO archive_runs \
         (table_name, file_path, min_id, max_id, rows, bytes, status, created_at, checksum) \
         VALUES ('call_logs', '/etc/hosts', 1, 1, 1, 13, 'done', ?, ?) RETURNING id",
    )
    .bind(now)
    .bind("b".repeat(64))
    .fetch_one(&pool)
    .await
    .unwrap();

    let request = |method: &str, uri: String| {
        Request::builder()
            .method(method)
            .uri(uri)
            .header("authorization", format!("Bearer {token}"))
            .header("content-type", "application/json")
            .body(Body::empty())
            .unwrap()
    };

    let resp = hermes_router_gateway::build_app(state.clone())
        .oneshot(request(
            "GET",
            "/api/v1/admin/archive/runs?page=1&page_size=20".into(),
        ))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["total"], serde_json::json!(2));
    let rows = body["data"].as_array().unwrap();
    assert!(rows
        .iter()
        .any(|r| r["id"] == serde_json::json!(good_id)
            && r["file_exists"] == serde_json::json!(true)));
    assert!(rows
        .iter()
        .any(|r| r["id"] == serde_json::json!(outside_id)
            && r["file_exists"] == serde_json::json!(true)));

    // 根外文件:拒绝下载(404),不泄漏磁盘内容。
    let resp = hermes_router_gateway::build_app(state.clone())
        .oneshot(request(
            "GET",
            format!("/api/v1/admin/archive/runs/{outside_id}/download"),
        ))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);

    let resp = hermes_router_gateway::build_app(state.clone())
        .oneshot(request(
            "GET",
            format!("/api/v1/admin/archive/runs/{good_id}/download"),
        ))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert!(resp.headers().contains_key("content-disposition"));
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(&bytes[..], b"hello-archive");

    // 批量删除:删主文件 + 行。
    let body = serde_json::json!({"ids":[good_id], "op":"delete"});
    let resp = hermes_router_gateway::build_app(state.clone())
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/admin/archive/runs/batch")
                .header("authorization", format!("Bearer {token}"))
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let out: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(out["succeeded"], serde_json::json!(1));
    assert!(!good.exists(), "归档文件应删除");
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM archive_runs WHERE id = ?")
        .bind(good_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(left, 0, "归档行应删除");
}

/// T7:归档阈值并经 `PATCH /admin/settings` 热改(文档承诺的 runtime-editable)。
#[tokio::test]
async fn archive_thresholds_are_writable_via_settings_patch() {
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    let (pool, dir) = common::setup_db().await;
    let cfg = common::test_config(&common::pool_path(&dir));
    let state = common::build_state(pool.clone(), cfg, String::new()).await;
    let root =
        hermes_router_gateway::db::users::register_auto(&pool, "set-admin", Some("set@x.com"), "h")
            .await
            .unwrap();
    let token = common::access_token(&state, &root.id);

    let patch = serde_json::json!({
        "archive_call_logs_rows": 123_456,
        "archive_outbox_rows": 20_000,
        "archive_low_water_pct": 40,
        "archive_batch_rows": 20_000,
    });
    let resp = hermes_router_gateway::build_app(state.clone())
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri("/api/v1/admin/settings")
                .header("authorization", format!("Bearer {token}"))
                .header("content-type", "application/json")
                .body(Body::from(patch.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let resp = hermes_router_gateway::build_app(state.clone())
        .oneshot(
            Request::builder()
                .uri("/api/v1/admin/archive")
                .header("authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["call_logs_threshold"], serde_json::json!(123_456));
    assert_eq!(body["low_water_pct"], serde_json::json!(40));
    assert_eq!(body["batch_rows"], serde_json::json!(20_000));
    let outbox = body["tables"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["table"] == serde_json::json!("settlement_outbox"))
        .unwrap();
    assert_eq!(outbox["threshold"], serde_json::json!(20_000));
}
