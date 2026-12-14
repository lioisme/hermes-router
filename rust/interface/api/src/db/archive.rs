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
//! T13(2026-12-14 大令⑬)按表注册表扩容:`run` 依次处理五表——
//! call_logs/call_matches(沿用,导出后删)、settlement_outbox 终态行
//! (导出后删)、quota_card_usage(导出后删);wallet_transactions 与
//! ledger 四表受不可变账本触发器约束,**仅导出冷存+水位标记、热表不删**
//! (冷备份语义)。阈值解析口径:system_settings 热层 > env > 缺省。
//!
//! 为什么不是冷 SQLite 文件:当前 sqlx 版本在 boxed `for<'a>` 维护任务里对
//! `&mut SqliteConnection` 的 `Executor` 生命周期无法泛化(Send 失败);
//! NDJSON 用池查询 + 流式 gzip,边界更小且不依赖 ATTACH。

use std::io::Write;
use std::path::{Path, PathBuf};

use flate2::write::GzEncoder;
use flate2::Compression;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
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

/// T7:管理面下载/删除的路径边界 —— 冷文件必须位于归档根内(canonical 后判定)。
pub fn archive_root(database_url: &str) -> PathBuf {
    archive_dir(database_url)
}

/// Candidate predicate: terminal, settled, and no live settlement intent.
pub(crate) const ARCHIVABLE: &str = "status IS NOT NULL AND settlement_status <> 'unsettled' \
     AND NOT EXISTS (SELECT 1 FROM settlement_outbox o \
                     WHERE o.event_id = call_logs.request_id \
                       AND o.status IN ('pending','processing'))";

/// T13 按表归档注册项。
pub struct ArchiveTableSpec {
    /// archive_runs/archive_state 的 table_name。
    pub table: &'static str,
    /// settings 阈值键名(与 settings.rs 登记一致)。
    pub settings_key: &'static str,
    /// env 初值键名。
    pub env_key: &'static str,
    /// 缺省热行阈值。
    pub default_rows: i64,
    /// 可归档谓词(最旧行优先)。
    pub predicate: &'static str,
    /// true = 导出校验后删除热行;false = 仅导出+水位(不可变账本)。
    pub deletable: bool,
}

/// 五表注册表(顺序 = 每趟执行序)。
pub const ARCHIVE_TABLES: &[ArchiveTableSpec] = &[
    ArchiveTableSpec {
        table: "settlement_outbox",
        settings_key: "archive_outbox_rows",
        env_key: "HERMES_ROUTER_ARCHIVE_OUTBOX_ROWS",
        default_rows: 100_000,
        predicate: "status IN ('done', 'dead')",
        deletable: true,
    },
    ArchiveTableSpec {
        table: "quota_card_usage",
        settings_key: "archive_quota_usage_rows",
        env_key: "HERMES_ROUTER_ARCHIVE_QUOTA_USAGE_ROWS",
        default_rows: 500_000,
        predicate: "1 = 1",
        deletable: true,
    },
    ArchiveTableSpec {
        table: "wallet_transactions",
        settings_key: "archive_wallet_tx_rows",
        env_key: "HERMES_ROUTER_ARCHIVE_WALLET_TX_ROWS",
        default_rows: 1_000_000,
        predicate: "1 = 1",
        deletable: false,
    },
    ArchiveTableSpec {
        table: "ledger_entries",
        settings_key: "archive_ledger_rows",
        env_key: "HERMES_ROUTER_ARCHIVE_LEDGER_ROWS",
        default_rows: 2_000_000,
        predicate: "1 = 1",
        deletable: false,
    },
];

/// call_logs 热行阈值(T13 热调):settings 行在场以 settings 为准,
/// 否则回落 env `HERMES_ROUTER_ARCHIVE_CALL_LOGS_ROWS`(既有 100k..20M 钳制)。
pub async fn call_logs_threshold(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    let has_row: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM system_settings WHERE key = 'archive_call_logs_rows')",
    )
    .fetch_one(pool)
    .await?;
    if has_row {
        let (settings, _, _) =
            hermes_router_platform::db::settings::archive_thresholds(pool).await?;
        if let Some(v) = settings.get("archive_call_logs_rows") {
            return Ok(*v);
        }
    }
    Ok(env_i64(
        "HERMES_ROUTER_ARCHIVE_CALL_LOGS_ROWS",
        1_000_000,
        100_000,
        20_000_000,
    ))
}

/// 阈值解析:settings 热层优先,缺行回落 env,再回落缺省(越界钳制)。
async fn threshold_for(pool: &SqlitePool, spec: &ArchiveTableSpec) -> Result<i64, sqlx::Error> {
    let (settings, _, _) = hermes_router_platform::db::settings::archive_thresholds(pool).await?;
    // env 显式设置时覆盖缺省位——但 settings 行已存在则以 settings 为准。
    if let Some(v) = settings.get(spec.settings_key) {
        let has_row: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM system_settings WHERE key = ?)")
                .bind(spec.settings_key)
                .fetch_one(pool)
                .await?;
        if has_row {
            return Ok(*v);
        }
    }
    Ok(env_i64(spec.env_key, spec.default_rows, 10_000, 20_000_000))
}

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

/// T7:导出文件 SHA-256 hex(回读校验后落库,供管理面展示与复核)。
fn sha256_file(path: &Path) -> Result<String, sqlx::Error> {
    let raw = std::fs::read(path).map_err(sqlx::Error::Io)?;
    let digest = Sha256::digest(&raw);
    use std::fmt::Write as _;
    let mut hex = String::with_capacity(64);
    for b in digest.iter() {
        let _ = write!(hex, "{b:02x}");
    }
    Ok(hex)
}

/// T7(2026-12-15 令⑦):失败趟尽量登记(`status='failed'`;错误进日志)。
/// 归档管理面因此能看到失败历史,而不是只剩进程日志。
async fn record_failed_run(
    pool: &SqlitePool,
    table: &str,
    path: &Path,
    min_id: i64,
    max_id: i64,
    now: i64,
    error: &sqlx::Error,
) {
    tracing::warn!(table, error = %error, "archive run failed");
    let _ = sqlx::query(
        "INSERT INTO archive_runs \
         (table_name, file_path, min_id, max_id, rows, bytes, status, created_at, finished_at) \
         VALUES (?, ?, ?, ?, 0, 0, 'failed', ?, ?)",
    )
    .bind(table)
    .bind(path.to_string_lossy().to_string())
    .bind(min_id)
    .bind(max_id)
    .bind(now)
    .bind(now)
    .execute(pool)
    .await;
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

/// T13 泛化单表归档趟:超阈值 → 导出最旧已终态行到低水位 → sha256 回读校验
/// → (deletable 时)短事务分块删 → 水位推进 + archive_runs 置 verified/done。
/// 不可删表(账本)仅导出+水位,水位之后行下一趟不再重导。
/// T7(2026-12-15 令⑦):触发量纲 = **未归档/热行数**(COUNT),不是
/// `COUNT(*) - watermark(max_id)`。旧式把 id 当行数:可删表首趟后差值转负,
/// 自动归档长期不再触发;稀疏 id 时又严重高估。
pub async fn run_one_table(
    pool: &SqlitePool,
    database_url: &str,
    now: i64,
    spec: &ArchiveTableSpec,
    threshold: i64,
    low_water: i64,
    batch: i64,
) -> Result<Option<ArchiveReport>, sqlx::Error> {
    let watermark: i64 =
        sqlx::query_scalar("SELECT watermark_id FROM archive_state WHERE table_name = ?")
            .bind(spec.table)
            .fetch_one(pool)
            .await
            .unwrap_or(0);
    // 待归档行 = 谓词命中且 id > 水位(可删表删后自然减少;账本表以未归档行计)。
    let pending: i64 = sqlx::query_scalar(&format!(
        "SELECT COUNT(*) FROM {} WHERE id > ? AND ({})",
        spec.table, spec.predicate
    ))
    .bind(watermark)
    .fetch_one(pool)
    .await?;
    if pending <= threshold {
        return Ok(None);
    }
    let target = threshold * low_water / 100;
    let release = (pending - target).min(batch);
    if release <= 0 {
        return Ok(None);
    }
    let cutoff: Option<i64> = sqlx::query_scalar(&format!(
        "SELECT MAX(id) FROM (SELECT id FROM {} WHERE id > ? AND ({}) ORDER BY id LIMIT ?)",
        spec.table, spec.predicate
    ))
    .bind(watermark)
    .bind(release)
    .fetch_one(pool)
    .await?;
    let Some(max_id) = cutoff else {
        return Ok(None);
    };
    let min_id: i64 = sqlx::query_scalar(&format!(
        "SELECT COALESCE(MIN(id), 0) FROM {} WHERE id > ? AND id <= ? AND ({})",
        spec.table, spec.predicate
    ))
    .bind(watermark)
    .bind(max_id)
    .fetch_one(pool)
    .await?;
    let expected: i64 = sqlx::query_scalar(&format!(
        "SELECT COUNT(*) FROM {} WHERE id > ? AND id <= ? AND ({})",
        spec.table, spec.predicate
    ))
    .bind(watermark)
    .bind(max_id)
    .fetch_one(pool)
    .await?;
    if expected <= 0 {
        return Ok(None);
    }
    let dir = archive_dir(database_url).join(spec.table);
    std::fs::create_dir_all(&dir).map_err(sqlx::Error::Io)?;
    let path = dir.join(format!("{}-{now}-{max_id}.ndjson.gz", spec.table));
    let written = match export_table(
        pool,
        spec.table,
        &format!("id > {watermark} AND ({})", spec.predicate),
        max_id,
        &path,
    )
    .await
    {
        Ok(n) => n,
        Err(e) => {
            record_failed_run(pool, spec.table, &path, min_id, max_id, now, &e).await;
            return Err(e);
        }
    };
    if written != expected as u64 {
        let _ = std::fs::remove_file(&path);
        let err = sqlx::Error::Protocol(format!(
            "archive verify failed ({table}): expected {expected}, wrote {written}",
            table = spec.table
        ));
        record_failed_run(pool, spec.table, &path, min_id, max_id, now, &err).await;
        return Err(err);
    }
    let bytes = std::fs::metadata(&path)
        .map(|m| m.len() as i64)
        .unwrap_or(0);
    // T13/T7:导出后回读 sha256(verified 状态即校验通过;摘要随行落库)。
    let checksum = sha256_file(&path)?;
    let run_id: i64 = sqlx::query_scalar(
        "INSERT INTO archive_runs \
         (table_name, file_path, min_id, max_id, rows, bytes, status, created_at, checksum) \
         VALUES (?, ?, ?, ?, ?, ?, 'verified', ?, ?) RETURNING id",
    )
    .bind(spec.table)
    .bind(path.to_string_lossy().to_string())
    .bind(min_id)
    .bind(max_id)
    .bind(expected)
    .bind(bytes)
    .bind(now)
    .bind(&checksum)
    .fetch_one(pool)
    .await?;
    let mut deleted_total = 0i64;
    if spec.deletable {
        loop {
            let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
            let deleted = sqlx::query(&format!(
                "DELETE FROM {} WHERE id IN                  (SELECT id FROM {} WHERE id > ? AND id <= ? AND ({}) ORDER BY id LIMIT 5000)",
                spec.table, spec.table, spec.predicate
            ))
            .bind(watermark)
            .bind(max_id)
            .execute(&mut *tx)
            .await?
            .rows_affected();
            tx.commit().await?;
            deleted_total += deleted as i64;
            if deleted < 5000 {
                break;
            }
            tokio::task::yield_now().await;
            if deleted_total >= expected {
                break;
            }
        }
    }
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    sqlx::query(
        "INSERT INTO archive_state          (table_name, watermark_id, watermark_created_at, archived_rows, updated_at)          VALUES (?, ?, 0, ?, ?)          ON CONFLICT(table_name) DO UPDATE SET              watermark_id = MAX(archive_state.watermark_id, excluded.watermark_id),              archived_rows = archive_state.archived_rows + excluded.archived_rows,              updated_at = excluded.updated_at",
    )
    .bind(spec.table)
    .bind(max_id)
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
        table = spec.table,
        rows = expected,
        deleted = deleted_total,
        deletable = spec.deletable,
        checksum = %checksum,
        path = %path.display(),
        "cold archive pass completed"
    );
    Ok(Some(ArchiveReport {
        rows: expected as u64,
        path,
        max_id,
    }))
}

/// Run one bounded archive pass (auto worker). Threshold-gated per table; the
/// low-water/batch knobs come from settings (env is only the initial fallback)
/// so the automatic and manual paths share one behaviour. Returns one report per
/// table actually archived; empty when disabled or all tables are below threshold.
pub async fn run(
    pool: &SqlitePool,
    database_url: &str,
    now: i64,
) -> Result<Vec<ArchiveReport>, sqlx::Error> {
    if !enabled() {
        return Ok(Vec::new());
    }
    let (thresholds, low_water, batch) =
        hermes_router_platform::db::settings::archive_thresholds(pool).await?;
    let call_logs_threshold = thresholds
        .get(hermes_router_platform::db::settings::KEY_ARCHIVE_CALL_LOGS_ROWS)
        .copied()
        .unwrap_or_else(|| {
            env_i64(
                "HERMES_ROUTER_ARCHIVE_CALL_LOGS_ROWS",
                1_000_000,
                100_000,
                20_000_000,
            )
        });
    let mut reports = Vec::new();
    if let Some(report) = run_with(
        pool,
        database_url,
        now,
        call_logs_threshold,
        low_water,
        batch,
    )
    .await?
    {
        reports.push(report);
    }
    for spec in ARCHIVE_TABLES {
        let threshold = match threshold_for(pool, spec).await {
            Ok(v) => v,
            Err(e) => {
                tracing::error!(table = spec.table, error = %e, "archive threshold read failed");
                continue;
            }
        };
        match run_one_table(pool, database_url, now, spec, threshold, low_water, batch).await {
            Ok(Some(report)) => reports.push(report),
            Ok(None) => {}
            Err(e) => {
                tracing::error!(table = spec.table, error = %e, "archive pass failed for table");
            }
        }
    }
    Ok(reports)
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
    let eligible: i64 = sqlx::query_scalar(&format!(
        "SELECT COUNT(*) FROM call_logs WHERE {ARCHIVABLE}"
    ))
    .fetch_one(pool)
    .await?;
    if eligible <= threshold {
        return Ok(None);
    }
    let target = threshold * low_water / 100;
    let release = (eligible - target).min(batch);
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

    let logs_written = match export_table(pool, "call_logs", ARCHIVABLE, max_id, &path).await {
        Ok(n) => n,
        Err(e) => {
            record_failed_run(pool, "call_logs", &path, min_id, max_id, now, &e).await;
            return Err(e);
        }
    };
    if logs_written != expected as u64 {
        let _ = std::fs::remove_file(&path);
        let err = sqlx::Error::Protocol(format!(
            "archive verify failed: expected {expected}, wrote {logs_written}"
        ));
        record_failed_run(pool, "call_logs", &path, min_id, max_id, now, &err).await;
        return Err(err);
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
        record_failed_run(pool, "call_logs", &path, min_id, max_id, now, &e).await;
        return Err(e);
    }

    let bytes = std::fs::metadata(&path)
        .map(|m| m.len() as i64)
        .unwrap_or(0);
    let checksum = sha256_file(&path)?;
    let companion = matches_path.to_string_lossy().to_string();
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
         (table_name, file_path, min_id, max_id, rows, bytes, status, created_at, checksum, companion_path) \
         VALUES ('call_logs', ?, ?, ?, ?, ?, 'exported', ?, ?, ?) RETURNING id",
    )
    .bind(path.to_string_lossy().to_string())
    .bind(min_id)
    .bind(max_id)
    .bind(expected)
    .bind(bytes)
    .bind(now)
    .bind(&checksum)
    .bind(&companion)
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
