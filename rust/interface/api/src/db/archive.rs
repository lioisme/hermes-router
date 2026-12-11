//! COLD_ARCHIVE_V1:按行数阈值把最旧的已结算调用记录导出到冷文件。
//!
//! 热表只保留 `HERMES_ROUTER_ARCHIVE_CALL_LOGS_ROWS` 行;超过阈值后归档并
//! 删除到低水位(`..._LOW_WATER_PCT`,默认 50%)。冷文件 = NDJSON(.gz,
//! 一行一条记录,可直接 `zcat file | jq`),`archive_runs` 留清单,
//! `archive_state` 留水位。
//!
//! 预聚合表(`usage_*_rollup_*`)永不在这里删除 —— 归档后 KPI/排行仍完整。
//! 只归档终态且已结算的行;未结算/有在飞意图的调用留在热表。
//!
//! 为什么不是冷 SQLite 文件:当前 sqlx 版本在 boxed `for<'a>` 维护任务里对
//! `&mut SqliteConnection` 的 `Executor` 生命周期无法泛化(Send 失败);
//! NDJSON 用池查询 + 流式 gzip,边界更小且不依赖 ATTACH。

use std::io::Write;
use std::path::{Path, PathBuf};

use flate2::write::GzEncoder;
use flate2::Compression;
use serde_json::{Map, Value};
use sqlx::{Column, Row, SqlitePool, TypeInfo};

#[derive(Debug, Clone)]
pub struct ArchiveReport {
    pub rows: u64,
    pub path: PathBuf,
    pub max_id: i64,
}

fn env_i64(name: &str, default: i64, min: i64, max: i64) -> i64 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.trim().parse::<i64>().ok())
        .unwrap_or(default)
        .clamp(min, max)
}

fn enabled() -> bool {
    std::env::var("HERMES_ROUTER_ARCHIVE_ENABLED")
        .ok()
        .map(|v| {
            !matches!(
                v.trim().to_ascii_lowercase().as_str(),
                "0" | "false" | "off"
            )
        })
        .unwrap_or(true)
}

fn archive_dir(database_url: &str) -> PathBuf {
    if let Ok(dir) = std::env::var("HERMES_ROUTER_ARCHIVE_DIR") {
        let dir = dir.trim();
        if !dir.is_empty() {
            return PathBuf::from(dir);
        }
    }
    let db = Path::new(database_url);
    db.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .join("archive")
}

/// Candidate predicate: terminal, settled, and no live settlement intent.
pub(crate) const ARCHIVABLE: &str = "status IS NOT NULL AND settlement_status <> 'unsettled' \
     AND NOT EXISTS (SELECT 1 FROM settlement_outbox o \
                     WHERE o.event_id = call_logs.request_id \
                       AND o.status IN ('pending','processing'))";

fn value_of(row: &sqlx::sqlite::SqliteRow, idx: usize) -> Value {
    let type_name = row.column(idx).type_info().name().to_ascii_uppercase();
    match type_name.as_str() {
        "INTEGER" | "INT" | "BIGINT" => row
            .try_get::<Option<i64>, _>(idx)
            .ok()
            .flatten()
            .map_or(Value::Null, Value::from),
        "REAL" | "FLOAT" | "DOUBLE" => row
            .try_get::<Option<f64>, _>(idx)
            .ok()
            .flatten()
            .map_or(Value::Null, Value::from),
        "TEXT" => row
            .try_get::<Option<String>, _>(idx)
            .ok()
            .flatten()
            .map_or(Value::Null, Value::from),
        _ => Value::Null,
    }
}

fn row_json(row: &sqlx::sqlite::SqliteRow) -> Value {
    let mut map = Map::with_capacity(row.len());
    for (idx, column) in row.columns().iter().enumerate() {
        map.insert(column.name().to_string(), value_of(row, idx));
    }
    Value::Object(map)
}

async fn export_table(
    pool: &SqlitePool,
    table: &str,
    predicate: &str,
    max_id: i64,
    path: &Path,
) -> Result<u64, sqlx::Error> {
    let file = std::fs::File::create(path).map_err(sqlx::Error::Io)?;
    let mut gz = GzEncoder::new(file, Compression::fast());
    let mut last_id = 0i64;
    let mut rows_written = 0u64;
    loop {
        let sql = format!(
            "SELECT * FROM {table} WHERE id > ? AND id <= ? AND ({predicate}) \
             ORDER BY id LIMIT 5000"
        );
        let rows = sqlx::query(&sql)
            .bind(last_id)
            .bind(max_id)
            .fetch_all(pool)
            .await?;
        if rows.is_empty() {
            break;
        }
        for row in &rows {
            let id: i64 = row.try_get("id")?;
            last_id = id;
            let line = row_json(row);
            serde_json::to_writer(&mut gz, &line)
                .map_err(|e| sqlx::Error::Protocol(e.to_string()))?;
            gz.write_all(b"\n").map_err(sqlx::Error::Io)?;
            rows_written += 1;
        }
        if rows.len() < 5000 {
            break;
        }
    }
    gz.finish().map_err(sqlx::Error::Io)?;
    Ok(rows_written)
}

/// Run one bounded archive pass. Returns `None` when the hot table is below the
/// threshold or archiving is disabled.
pub async fn run(
    pool: &SqlitePool,
    database_url: &str,
    now: i64,
) -> Result<Option<ArchiveReport>, sqlx::Error> {
    if !enabled() {
        return Ok(None);
    }
    let threshold = env_i64(
        "HERMES_ROUTER_ARCHIVE_CALL_LOGS_ROWS",
        1_000_000,
        100_000,
        20_000_000,
    );
    let low_water = env_i64("HERMES_ROUTER_ARCHIVE_LOW_WATER_PCT", 50, 10, 90);
    let batch = env_i64("HERMES_ROUTER_ARCHIVE_BATCH_ROWS", 100_000, 10_000, 500_000);
    run_with(pool, database_url, now, threshold, low_water, batch).await
}

/// Explicit-limit variant (tests / future runtime settings).
pub async fn run_with(
    pool: &SqlitePool,
    database_url: &str,
    now: i64,
    threshold: i64,
    low_water: i64,
    batch: i64,
) -> Result<Option<ArchiveReport>, sqlx::Error> {
    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM call_logs")
        .fetch_one(pool)
        .await?;
    if rows <= threshold {
        return Ok(None);
    }
    let target = threshold * low_water / 100;
    let release = (rows - target).min(batch);
    if release <= 0 {
        return Ok(None);
    }
    let cutoff: Option<i64> = sqlx::query_scalar(&format!(
        "SELECT MAX(id) FROM (SELECT id FROM call_logs \
         WHERE {ARCHIVABLE} ORDER BY id LIMIT ?)"
    ))
    .bind(release)
    .fetch_one(pool)
    .await?;
    let Some(max_id) = cutoff else {
        return Ok(None);
    };
    let min_id: i64 = sqlx::query_scalar(&format!(
        "SELECT COALESCE(MIN(id), 0) FROM call_logs WHERE id <= ? AND {ARCHIVABLE}"
    ))
    .bind(max_id)
    .fetch_one(pool)
    .await?;
    let expected: i64 = sqlx::query_scalar(&format!(
        "SELECT COUNT(*) FROM call_logs WHERE id <= ? AND {ARCHIVABLE}"
    ))
    .bind(max_id)
    .fetch_one(pool)
    .await?;
    if expected <= 0 {
        return Ok(None);
    }

    let dir = archive_dir(database_url).join("call_logs");
    std::fs::create_dir_all(&dir).map_err(sqlx::Error::Io)?;
    let path = dir.join(format!("call_logs-{now}-{max_id}.ndjson.gz"));
    let matches_path = dir.join(format!("call_matches-{now}-{max_id}.ndjson.gz"));

    let logs_written = export_table(pool, "call_logs", ARCHIVABLE, max_id, &path).await?;
    if logs_written != expected as u64 {
        let _ = std::fs::remove_file(&path);
        return Err(sqlx::Error::Protocol(format!(
            "archive verify failed: expected {expected}, wrote {logs_written}"
        )));
    }
    let matches_predicate = format!(
        "request_id IN (SELECT request_id FROM call_logs WHERE id <= {max_id} AND {ARCHIVABLE})"
    );
    if let Err(e) = export_table(
        pool,
        "call_matches",
        &matches_predicate,
        max_id,
        &matches_path,
    )
    .await
    {
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(&matches_path);
        return Err(e);
    }

    let bytes = std::fs::metadata(&path)
        .map(|m| m.len() as i64)
        .unwrap_or(0);
    // The export is read-only; the delete is split into short transactions so a
    // cold archive pass never holds the single SQLite write lock for a whole
    // 100k-row batch. Each chunk is independently durable; archive_state is
    // advanced only after every chunk succeeded.
    let watermark_created: i64 = sqlx::query_scalar(&format!(
        "SELECT COALESCE(MAX(created_at), 0) FROM call_logs \
         WHERE id <= ? AND {ARCHIVABLE}"
    ))
    .bind(max_id)
    .fetch_one(pool)
    .await?;
    let run_id: i64 = sqlx::query_scalar(
        "INSERT INTO archive_runs \
         (table_name, file_path, min_id, max_id, rows, bytes, status, created_at) \
         VALUES ('call_logs', ?, ?, ?, ?, ?, 'exported', ?) RETURNING id",
    )
    .bind(path.to_string_lossy().to_string())
    .bind(min_id)
    .bind(max_id)
    .bind(expected)
    .bind(bytes)
    .bind(now)
    .fetch_one(pool)
    .await?;
    const DELETE_CHUNK: i64 = 5_000;
    let mut deleted_total = 0i64;
    loop {
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
        sqlx::query("DROP TABLE IF EXISTS _archive_chunk")
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "CREATE TEMP TABLE _archive_chunk (id INTEGER PRIMARY KEY, request_id TEXT NOT NULL)",
        )
        .execute(&mut *tx)
        .await?;
        let selected = sqlx::query(&format!(
            "INSERT INTO _archive_chunk (id, request_id) \
             SELECT id, request_id FROM call_logs \
             WHERE id <= ? AND {ARCHIVABLE} ORDER BY id LIMIT ?"
        ))
        .bind(max_id)
        .bind(DELETE_CHUNK)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if selected == 0 {
            sqlx::query("DROP TABLE _archive_chunk")
                .execute(&mut *tx)
                .await?;
            tx.commit().await?;
            break;
        }
        sqlx::query(
            "DELETE FROM call_matches WHERE request_id IN \
             (SELECT request_id FROM _archive_chunk)",
        )
        .execute(&mut *tx)
        .await?;
        let deleted =
            sqlx::query("DELETE FROM call_logs WHERE id IN (SELECT id FROM _archive_chunk)")
                .execute(&mut *tx)
                .await?
                .rows_affected();
        sqlx::query("DROP TABLE _archive_chunk")
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        deleted_total += deleted as i64;
        if deleted == 0 {
            break;
        }
        // Give the request/settlement writers a turn between short chunks.
        tokio::task::yield_now().await;
    }
    if deleted_total != expected {
        tracing::warn!(
            run_id,
            expected,
            deleted_total,
            "archive delete count differs from exported rows"
        );
    }
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    sqlx::query(
        "INSERT INTO archive_state \
         (table_name, watermark_id, watermark_created_at, archived_rows, updated_at) \
         VALUES ('call_logs', ?, ?, ?, ?) \
         ON CONFLICT(table_name) DO UPDATE SET \
             watermark_id = excluded.watermark_id, \
             watermark_created_at = MAX(archive_state.watermark_created_at, excluded.watermark_created_at), \
             archived_rows = archive_state.archived_rows + excluded.archived_rows, \
             updated_at = excluded.updated_at",
    )
    .bind(max_id)
    .bind(watermark_created)
    .bind(expected)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    sqlx::query("UPDATE archive_runs SET status = 'done', finished_at = ? WHERE id = ?")
        .bind(now)
        .bind(run_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    tracing::info!(
        run_id,
        rows = expected,
        max_id,
        path = %path.display(),
        "call log cold archive completed"
    );
    Ok(Some(ArchiveReport {
        rows: expected as u64,
        path,
        max_id,
    }))
}
