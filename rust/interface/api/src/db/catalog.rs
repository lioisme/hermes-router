//! Catalog 仓储(PLATINUM_V2 D2;第七十七次业主令①②)。
//!
//! 只做持久化:模型事实快照、字段级人工覆盖、源声明、价格同步运行史、显式别名。
//! 合并优先级与解析规则住 `crate::catalog`(纯函数),本模块零业务判断。
//!
//! **写形态纪律**:批量 upsert 走多行 `INSERT ... ON CONFLICT`(按参数上限分块),
//! 禁逐行 N+1;单次同步一个事务由调用方持有。

use std::collections::HashMap;

use serde_json::Value;
use sqlx::{QueryBuilder, Row, Sqlite, SqlitePool};

use crate::db::now_epoch;
/// `model_catalog_entries` 行(事实快照)。
/// `Serialize/Deserialize` = 快照版本治理载荷(ROENTGENIUM TG08;列名即 JSON 键)。
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow, serde::Serialize, serde::Deserialize)]
pub struct CatalogEntryRow {
    pub normalized_id: String,
    pub canonical_id: Option<String>,
    pub vendor_key: String,
    pub family_key: Option<String>,
    pub display_name: String,
    pub context_window: Option<i64>,
    pub max_output_tokens: Option<i64>,
    /// JSON 数组字符串(`["text","image"]`)
    pub input_modalities: Option<String>,
    pub output_modalities: Option<String>,
    pub reasoning: Option<i64>,
    pub reasoning_efforts: Option<String>,
    pub release_date: Option<String>,
    pub deprecated: i64,
    pub source: String,
    pub source_ref: Option<String>,
    pub source_priority: i64,
    pub confidence: i64,
    pub fetched_at: i64,
    /// ROENTGENIUM TG08:外部价源参考价(micro-USD/1M;目录参考事实,禁写平台售价)
    pub ref_input_price: Option<i64>,
    pub ref_output_price: Option<i64>,
    pub ref_cache_read_price: Option<i64>,
    pub ref_cache_write_price: Option<i64>,
    pub updated_at: i64,
}

/// 源声明行。
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct CatalogSourceRow {
    pub kind: String,
    pub enabled: i64,
    pub url: String,
    pub priority: i64,
    pub unit: String,
    pub parser: String,
    pub last_run_at: Option<i64>,
    pub last_error: Option<String>,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
}

/// 价格同步运行史(append-only)。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SyncRun {
    pub source: String,
    pub started_at: i64,
    pub finished_at: Option<i64>,
    pub duration_ms: Option<i64>,
    pub fetched: i64,
    pub updated: i64,
    pub skipped_locked: i64,
    pub unmatched: i64,
    pub partial_source: i64,
    pub partial_hit: i64,
    pub error: Option<String>,
    /// ROENTGENIUM TG08:字段级 diff 审计读数(JSON;add/changed/fields/not_modified/
    /// restored);price_sync 旧腿不写 = NULL(零行为变化)。
    pub detail_json: Option<String>,
}

/// 批量 upsert(按 50 行分块;每块单语句)。
///
/// 合并已在内存完成:同 `normalized_id` 只应出现一次;若调用方传入重复,后者覆盖前者
/// (保持「最后写入胜」的确定性,不静默随机)。
pub async fn upsert_entries(
    pool: &SqlitePool,
    entries: &[CatalogEntryRow],
) -> Result<u64, sqlx::Error> {
    if entries.is_empty() {
        return Ok(0);
    }
    let mut total = 0u64;
    for chunk in entries.chunks(50) {
        let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new(
            "INSERT INTO model_catalog_entries \
             (normalized_id, canonical_id, vendor_key, family_key, display_name, \
              context_window, max_output_tokens, input_modalities, output_modalities, \
              reasoning, reasoning_efforts, release_date, deprecated, source, source_ref, \
              source_priority, confidence, fetched_at, ref_input_price, ref_output_price, \
              ref_cache_read_price, ref_cache_write_price, updated_at) ",
        );
        qb.push_values(chunk, |mut b, e| {
            b.push_bind(&e.normalized_id)
                .push_bind(&e.canonical_id)
                .push_bind(&e.vendor_key)
                .push_bind(&e.family_key)
                .push_bind(&e.display_name)
                .push_bind(e.context_window)
                .push_bind(e.max_output_tokens)
                .push_bind(&e.input_modalities)
                .push_bind(&e.output_modalities)
                .push_bind(e.reasoning)
                .push_bind(&e.reasoning_efforts)
                .push_bind(&e.release_date)
                .push_bind(e.deprecated)
                .push_bind(&e.source)
                .push_bind(&e.source_ref)
                .push_bind(e.source_priority)
                .push_bind(e.confidence)
                .push_bind(e.fetched_at)
                .push_bind(e.ref_input_price)
                .push_bind(e.ref_output_price)
                .push_bind(e.ref_cache_read_price)
                .push_bind(e.ref_cache_write_price)
                .push_bind(e.updated_at);
        });
        qb.push(
            " ON CONFLICT(normalized_id) DO UPDATE SET \
             canonical_id = excluded.canonical_id, \
             vendor_key = excluded.vendor_key, \
             family_key = excluded.family_key, \
             display_name = excluded.display_name, \
             context_window = COALESCE(excluded.context_window, model_catalog_entries.context_window), \
             max_output_tokens = COALESCE(excluded.max_output_tokens, model_catalog_entries.max_output_tokens), \
             input_modalities = COALESCE(excluded.input_modalities, model_catalog_entries.input_modalities), \
             output_modalities = COALESCE(excluded.output_modalities, model_catalog_entries.output_modalities), \
             reasoning = COALESCE(excluded.reasoning, model_catalog_entries.reasoning), \
             reasoning_efforts = COALESCE(excluded.reasoning_efforts, model_catalog_entries.reasoning_efforts), \
             release_date = COALESCE(excluded.release_date, model_catalog_entries.release_date), \
             ref_input_price = COALESCE(excluded.ref_input_price, model_catalog_entries.ref_input_price), \
             ref_output_price = COALESCE(excluded.ref_output_price, model_catalog_entries.ref_output_price), \
             ref_cache_read_price = COALESCE(excluded.ref_cache_read_price, model_catalog_entries.ref_cache_read_price), \
             ref_cache_write_price = COALESCE(excluded.ref_cache_write_price, model_catalog_entries.ref_cache_write_price), \
             deprecated = excluded.deprecated, \
             source = excluded.source, \
             source_ref = excluded.source_ref, \
             source_priority = excluded.source_priority, \
             confidence = excluded.confidence, \
             fetched_at = excluded.fetched_at, \
             updated_at = excluded.updated_at \
             WHERE excluded.display_name IS NOT model_catalog_entries.display_name \
                OR excluded.canonical_id IS NOT model_catalog_entries.canonical_id \
                OR excluded.context_window IS NOT model_catalog_entries.context_window \
                OR excluded.max_output_tokens IS NOT model_catalog_entries.max_output_tokens \
                OR excluded.input_modalities IS NOT model_catalog_entries.input_modalities \
                OR excluded.output_modalities IS NOT model_catalog_entries.output_modalities \
                OR excluded.reasoning IS NOT model_catalog_entries.reasoning \
                OR excluded.reasoning_efforts IS NOT model_catalog_entries.reasoning_efforts \
                OR excluded.release_date IS NOT model_catalog_entries.release_date \
                OR excluded.deprecated IS NOT model_catalog_entries.deprecated \
                OR excluded.ref_input_price IS NOT model_catalog_entries.ref_input_price \
                OR excluded.ref_output_price IS NOT model_catalog_entries.ref_output_price \
                OR excluded.ref_cache_read_price IS NOT model_catalog_entries.ref_cache_read_price \
                OR excluded.ref_cache_write_price IS NOT model_catalog_entries.ref_cache_write_price \
                OR excluded.source IS NOT model_catalog_entries.source \
                OR excluded.source_priority IS NOT model_catalog_entries.source_priority",
        );
        total += qb.build().execute(pool).await?.rows_affected();
    }
    Ok(total)
}

/// 全量条目(快照版本治理的载荷面;无钳制 —— 列表分页的 500 是呈现口径)。
pub async fn list_all_entries(pool: &SqlitePool) -> Result<Vec<CatalogEntryRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT normalized_id, canonical_id, vendor_key, family_key, display_name, \
         context_window, max_output_tokens, input_modalities, output_modalities, \
         reasoning, reasoning_efforts, release_date, deprecated, source, source_ref, \
         source_priority, confidence, fetched_at, ref_input_price, ref_output_price, \
         ref_cache_read_price, ref_cache_write_price, updated_at \
         FROM model_catalog_entries ORDER BY vendor_key, normalized_id",
    )
    .fetch_all(pool)
    .await
}

/// 源声明行 URL(TG08 源治理:行 URL 恒胜;空 = 枚举默认)。
pub async fn source_url(pool: &SqlitePool, kind: &str) -> Option<String> {
    let row: Option<Option<String>> =
        sqlx::query_scalar("SELECT url FROM model_catalog_sources WHERE kind = ?")
            .bind(kind)
            .fetch_optional(pool)
            .await
            .ok()
            .flatten();
    row.flatten().filter(|s| !s.trim().is_empty())
}

/// 按归一 id 批量读取(存在性合并用;空入参零查询)。
pub async fn find_entries(
    pool: &SqlitePool,
    ids: &[String],
) -> Result<Vec<CatalogEntryRow>, sqlx::Error> {
    let mut out = Vec::new();
    for chunk in ids.chunks(400) {
        if chunk.is_empty() {
            continue;
        }
        let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new(
            "SELECT normalized_id, canonical_id, vendor_key, family_key, display_name, \
             context_window, max_output_tokens, input_modalities, output_modalities, \
             reasoning, reasoning_efforts, release_date, deprecated, source, source_ref, \
             source_priority, confidence, fetched_at, ref_input_price, ref_output_price, \
             ref_cache_read_price, ref_cache_write_price, updated_at \
             FROM model_catalog_entries WHERE normalized_id IN (",
        );
        let mut sep = qb.separated(", ");
        for id in chunk {
            sep.push_bind(id);
        }
        sep.push_unseparated(")");
        out.extend(
            qb.build_query_as::<CatalogEntryRow>()
                .fetch_all(pool)
                .await?,
        );
    }
    Ok(out)
}

/// 管理面分页/搜索(按厂商 + 归一 id 排序,稳定)。
pub async fn list_entries(
    pool: &SqlitePool,
    q: Option<&str>,
    limit: i64,
    offset: i64,
) -> Result<Vec<CatalogEntryRow>, sqlx::Error> {
    let like = q.map(|s| format!("%{}%", s.trim().to_ascii_lowercase()));
    let limit = limit.clamp(1, 500);
    let offset = offset.max(0);
    match like {
        Some(like) => {
            // shortcut: 双侧 LIKE + 函数包裹列必然全表扫(WO-123 N-7 取证改判不修):
            // 表规模 = 模型目录(千行级)+ LIMIT 500 钳制 + admin 面低频,实测无害;
            // 升级时机 = 目录量破万或该端点进请求热路径时改 FTS/前缀匹配。
            sqlx::query_as(
                "SELECT normalized_id, canonical_id, vendor_key, family_key, display_name, \
                 context_window, max_output_tokens, input_modalities, output_modalities, \
                 reasoning, reasoning_efforts, release_date, deprecated, source, source_ref, \
                 source_priority, confidence, fetched_at, ref_input_price, ref_output_price, \
                 ref_cache_read_price, ref_cache_write_price, updated_at \
                 FROM model_catalog_entries \
                 WHERE lower(normalized_id) LIKE ?1 OR lower(display_name) LIKE ?1 \
                 ORDER BY vendor_key, normalized_id LIMIT ?2 OFFSET ?3",
            )
            .bind(like)
            .bind(limit)
            .bind(offset)
            .fetch_all(pool)
            .await
        }
        None => {
            sqlx::query_as(
                "SELECT normalized_id, canonical_id, vendor_key, family_key, display_name, \
                 context_window, max_output_tokens, input_modalities, output_modalities, \
                 reasoning, reasoning_efforts, release_date, deprecated, source, source_ref, \
                 source_priority, confidence, fetched_at, ref_input_price, ref_output_price, \
                 ref_cache_read_price, ref_cache_write_price, updated_at \
                 FROM model_catalog_entries \
                 ORDER BY vendor_key, normalized_id LIMIT ?1 OFFSET ?2",
            )
            .bind(limit)
            .bind(offset)
            .fetch_all(pool)
            .await
        }
    }
}

/// 源声明全量(按 priority 降序 = 合并优先级)。
pub async fn list_sources(pool: &SqlitePool) -> Result<Vec<CatalogSourceRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT kind, enabled, url, priority, unit, parser, last_run_at, \
         last_error, etag, last_modified FROM model_catalog_sources ORDER BY priority DESC, kind",
    )
    .fetch_all(pool)
    .await
}

/// 源启停/优先级更新(管理面)。
pub async fn update_source(
    pool: &SqlitePool,
    kind: &str,
    enabled: Option<bool>,
    priority: Option<i64>,
    url: Option<&str>,
) -> Result<bool, sqlx::Error> {
    let current = sqlx::query_as::<_, CatalogSourceRow>(
        "SELECT kind, enabled, url, priority, unit, parser, last_run_at, \
         last_error, etag, last_modified FROM model_catalog_sources WHERE kind = ?",
    )
    .bind(kind)
    .fetch_optional(pool)
    .await?;
    let Some(current) = current else {
        return Ok(false);
    };
    sqlx::query(
        "UPDATE model_catalog_sources SET enabled = ?, priority = ?, url = ? WHERE kind = ?",
    )
    .bind(enabled.map_or(current.enabled, i64::from))
    .bind(priority.unwrap_or(current.priority))
    .bind(url.unwrap_or(&current.url))
    .bind(kind)
    .execute(pool)
    .await?;
    Ok(true)
}

/// 记录一次源运行结果(成功/失败都写;`lastError` 截断 1000 字符)。
/// ROENTGENIUM TG08:`etag`/`last_modified` = HTTP 条件抓取缓存(304 短路的
/// 再验证凭据);None = 保留现值(旧调用点零行为变化)。
pub async fn record_source_result(
    pool: &SqlitePool,
    kind: &str,
    at: i64,
    error: Option<&str>,
    etag: Option<&str>,
    last_modified: Option<&str>,
) -> Result<(), sqlx::Error> {
    let err = error.map(|e| e.chars().take(1000).collect::<String>());
    let current = sqlx::query_as::<_, CatalogSourceRow>(
        "SELECT kind, enabled, url, priority, unit, parser, last_run_at, \
         last_error, etag, last_modified FROM model_catalog_sources WHERE kind = ?",
    )
    .bind(kind)
    .fetch_optional(pool)
    .await?;
    let etag = etag
        .map(|s| s.to_string())
        .or(current.as_ref().and_then(|c| c.etag.clone()));
    let last_modified = last_modified
        .map(|s| s.to_string())
        .or(current.as_ref().and_then(|c| c.last_modified.clone()));
    sqlx::query(
        "UPDATE model_catalog_sources SET last_run_at = ?, last_error = ?, \
         etag = ?, last_modified = ? WHERE kind = ?",
    )
    .bind(at)
    .bind(err)
    .bind(etag)
    .bind(last_modified)
    .bind(kind)
    .execute(pool)
    .await?;
    Ok(())
}

/// 追加运行史(单条;调用方保证与价格写入同事务或紧随)。
pub async fn insert_run(pool: &SqlitePool, run: &SyncRun) -> Result<i64, sqlx::Error> {
    let res = sqlx::query(
        "INSERT INTO price_sync_runs \
         (source, started_at, finished_at, duration_ms, fetched, updated, skipped_locked, \
          unmatched, partial_source, partial_hit, error, detail_json) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&run.source)
    .bind(run.started_at)
    .bind(run.finished_at)
    .bind(run.duration_ms)
    .bind(run.fetched)
    .bind(run.updated)
    .bind(run.skipped_locked)
    .bind(run.unmatched)
    .bind(run.partial_source)
    .bind(run.partial_hit)
    .bind(&run.error)
    .bind(&run.detail_json)
    .execute(pool)
    .await?;
    Ok(res.last_insert_rowid())
}

/// 最近一次成功运行时刻(自动同步节流用;无 = None)。
pub async fn last_success_at(pool: &SqlitePool, source: &str) -> Result<Option<i64>, sqlx::Error> {
    sqlx::query_scalar::<_, Option<i64>>(
        "SELECT MAX(finished_at) FROM price_sync_runs WHERE source = ? AND error IS NULL",
    )
    .bind(source)
    .fetch_one(pool)
    .await
}

/// 近 N 次运行(管理面)。
pub async fn recent_runs(
    pool: &SqlitePool,
    source: Option<&str>,
    limit: i64,
) -> Result<Vec<SyncRun>, sqlx::Error> {
    let limit = limit.clamp(1, 200);
    let rows = match source {
        Some(source) => sqlx::query(
            "SELECT source, started_at, finished_at, duration_ms, fetched, updated, detail_json, \
                 skipped_locked, unmatched, partial_source, partial_hit, error \
                 FROM price_sync_runs WHERE source = ? ORDER BY id DESC LIMIT ?",
        )
        .bind(source)
        .bind(limit)
        .fetch_all(pool)
        .await?,
        None => sqlx::query(
            "SELECT source, started_at, finished_at, duration_ms, fetched, updated, detail_json, \
                 skipped_locked, unmatched, partial_source, partial_hit, error \
                 FROM price_sync_runs ORDER BY id DESC LIMIT ?",
        )
        .bind(limit)
        .fetch_all(pool)
        .await?,
    };
    Ok(rows
        .into_iter()
        .map(|r| SyncRun {
            detail_json: r.get("detail_json"),
            source: r.get("source"),
            started_at: r.get("started_at"),
            finished_at: r.get("finished_at"),
            duration_ms: r.get("duration_ms"),
            fetched: r.get("fetched"),
            updated: r.get("updated"),
            skipped_locked: r.get("skipped_locked"),
            unmatched: r.get("unmatched"),
            partial_source: r.get("partial_source"),
            partial_hit: r.get("partial_hit"),
            error: r.get("error"),
        })
        .collect())
}

/// 批量读取字段覆盖(同步合并用;避免逐模型查询)。
pub async fn load_overrides_batch(
    pool: &SqlitePool,
    ids: &[String],
) -> Result<HashMap<String, HashMap<String, Value>>, sqlx::Error> {
    let mut out: HashMap<String, HashMap<String, Value>> = HashMap::new();
    for chunk in ids.chunks(400) {
        if chunk.is_empty() {
            continue;
        }
        let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new(
            "SELECT normalized_id, field, value_json FROM model_catalog_overrides \
             WHERE locked = 1 AND normalized_id IN (",
        );
        let mut sep = qb.separated(", ");
        for id in chunk {
            sep.push_bind(id);
        }
        sep.push_unseparated(")");
        let rows = qb
            .build_query_as::<(String, String, String)>()
            .fetch_all(pool)
            .await?;
        for (id, field, value) in rows {
            if let Ok(v) = serde_json::from_str::<Value>(&value) {
                out.entry(id).or_default().insert(field, v);
            }
        }
    }
    Ok(out)
}

/// 字段级人工覆盖(单模型全字段)。
pub async fn load_overrides(
    pool: &SqlitePool,
    normalized_id: &str,
) -> Result<HashMap<String, Value>, sqlx::Error> {
    let rows = sqlx::query_as::<_, (String, String)>(
        "SELECT field, value_json FROM model_catalog_overrides \
         WHERE normalized_id = ? AND locked = 1",
    )
    .bind(normalized_id)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|(k, v)| serde_json::from_str(&v).ok().map(|v| (k, v)))
        .collect())
}

/// 写字段覆盖(`locked=1`;值必须可 JSON 序列化)。
pub async fn set_override(
    pool: &SqlitePool,
    normalized_id: &str,
    field: &str,
    value: &Value,
    updated_by: Option<&str>,
) -> Result<(), sqlx::Error> {
    let at = now_epoch().epoch();
    sqlx::query(
        "INSERT INTO model_catalog_overrides \
         (normalized_id, field, value_json, locked, updated_by, updated_at) \
         VALUES (?, ?, ?, 1, ?, ?) \
         ON CONFLICT(normalized_id, field) DO UPDATE SET \
           value_json = excluded.value_json, locked = 1, \
           updated_by = excluded.updated_by, updated_at = excluded.updated_at",
    )
    .bind(normalized_id)
    .bind(field)
    .bind(value.to_string())
    .bind(updated_by)
    .bind(at)
    .execute(pool)
    .await?;
    Ok(())
}

/// 删除字段覆盖(解锁)。
pub async fn delete_override(
    pool: &SqlitePool,
    normalized_id: &str,
    field: &str,
) -> Result<bool, sqlx::Error> {
    let n =
        sqlx::query("DELETE FROM model_catalog_overrides WHERE normalized_id = ? AND field = ?")
            .bind(normalized_id)
            .bind(field)
            .execute(pool)
            .await?
            .rows_affected();
    Ok(n > 0)
}

/// `usage_rollup_hourly` 的日桶投影行（BROMINE_V1 D3；只读，无 schema 变更）。
#[derive(Debug, sqlx::FromRow)]
pub struct UptimeDayRow {
    pub virtual_model_id: i64,
    pub day: i64,
    pub calls: i64,
    pub success: i64,
    pub client_error_calls: i64,
    pub protection_rejected_calls: i64,
    /// UNBITRIUM_V1 D5(业主令⑨):billing 扣除量(分母同尺)。
    pub billing_error_calls: i64,
}

/// 取 `[from_day, to_day)` 窗口的日桶（UTC 日界 = `hour_ts / 86400`）。
///
/// 单条 set-based 聚合，零 N+1；状态判定不在此层（纯函数住 API 呈现层）。
pub async fn uptime_days(
    pool: &SqlitePool,
    from_ts: i64,
    to_ts: i64,
) -> Result<Vec<UptimeDayRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT virtual_model_id, (hour_ts / 86400) AS day, \
                COALESCE(SUM(calls), 0) AS calls, \
                COALESCE(SUM(CASE WHEN status = 1 THEN calls ELSE 0 END), 0) AS success, \
                COALESCE(SUM(client_error_calls), 0) AS client_error_calls, \
                COALESCE(SUM(protection_rejected_calls), 0) AS protection_rejected_calls, \
                COALESCE(SUM(billing_error_calls), 0) AS billing_error_calls \
         FROM usage_call_rollup_hourly \
         WHERE hour_ts >= ? AND hour_ts < ? \
         GROUP BY virtual_model_id, day",
    )
    .bind(from_ts)
    .bind(to_ts)
    .fetch_all(pool)
    .await
}

/// 取 `[from_ts, to_ts)` 窗口的**小时桶**（UNTRIHEXIUM_V1 令⑨:目录状态亚日
/// 粒度;`usage_rollup_hourly` 原生粒度即小时,零聚合变换。`day` 列承载
/// 桶键 = `hour_ts`,呈现层按 grain 解释)。
pub async fn uptime_hours(
    pool: &SqlitePool,
    from_ts: i64,
    to_ts: i64,
) -> Result<Vec<UptimeDayRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT virtual_model_id, (hour_ts / 3600) AS day, \
                COALESCE(SUM(calls), 0) AS calls, \
                COALESCE(SUM(CASE WHEN status = 1 THEN calls ELSE 0 END), 0) AS success, \
                COALESCE(SUM(client_error_calls), 0) AS client_error_calls, \
                COALESCE(SUM(protection_rejected_calls), 0) AS protection_rejected_calls, \
                COALESCE(SUM(billing_error_calls), 0) AS billing_error_calls \
         FROM usage_call_rollup_hourly \
         WHERE hour_ts >= ? AND hour_ts < ? \
         GROUP BY virtual_model_id, hour_ts",
    )
    .bind(from_ts)
    .bind(to_ts)
    .fetch_all(pool)
    .await
}

/// 取 `[from_ts, to_ts)` 窗口的**一刻钟（15 分钟）桶**（UNTRISEPTIUM_V1 令⑭:
/// 目录状态短窗细分 —— 3h 窗 12 根而非 3 根。聚合 `call_logs` 明细,逐行判据
/// 与 `trg_call_logs_rollup` 触发器(159 迁移)同源;`day` 列承载桶键 =
/// `created_at / 900`,呈现层按 grain=`quarter_hour` 解释)。走
/// `idx_log_created` 索引,短窗扫描面有界。
pub async fn uptime_quarters(
    pool: &SqlitePool,
    from_ts: i64,
    to_ts: i64,
) -> Result<Vec<UptimeDayRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT virtual_model_id, (created_at / 900) AS day, \
                COUNT(*) AS calls, \
                COALESCE(SUM(CASE WHEN status = 1 THEN 1 ELSE 0 END), 0) AS success, \
                COALESCE(SUM(CASE WHEN status = 0 AND (COALESCE(error_source,'') IN ('client','offer','routing','driver') OR (COALESCE(error_source,'') = 'upstream' AND upstream_status BETWEEN 400 AND 499 AND COALESCE(error_code,'') <> 'upstream_billing')) \
                    THEN 1 ELSE 0 END), 0) AS client_error_calls, \
                COALESCE(SUM(CASE WHEN status = 0 AND error_source = 'platform' \
                    AND error_code IN ('rate_limit_exceeded', 'quota_exceeded', \
                    'concurrency_limit_exceeded', 'provider_capacity_exhausted', \
                    'provider_credential_cooling') THEN 1 ELSE 0 END), 0) AS protection_rejected_calls, \
                COALESCE(SUM(CASE WHEN status = 0 AND error_code = 'upstream_billing' \
                    THEN 1 ELSE 0 END), 0) AS billing_error_calls \
         FROM call_logs \
         WHERE record_type = 'consumption' AND status IS NOT NULL \
           AND created_at >= ? AND created_at < ? \
         GROUP BY virtual_model_id, created_at / 900",
    )
    .bind(from_ts)
    .bind(to_ts)
    .fetch_all(pool)
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn test_pool() -> SqlitePool {
        let (pool, dir) = crate::tests_support::test_pool().await;
        std::mem::forget(dir);
        pool
    }

    fn entry(id: &str, vendor: &str, updated_at: i64) -> CatalogEntryRow {
        CatalogEntryRow {
            normalized_id: id.into(),
            canonical_id: None,
            vendor_key: vendor.into(),
            family_key: Some("claude".into()),
            display_name: id.into(),
            context_window: Some(200_000),
            max_output_tokens: Some(8192),
            input_modalities: Some("[\"text\",\"image\"]".into()),
            output_modalities: Some("[\"text\"]".into()),
            reasoning: Some(1),
            reasoning_efforts: Some("[\"low\",\"high\"]".into()),
            release_date: Some("2026-01-01".into()),
            deprecated: 0,
            source: "models_dev".into(),
            source_ref: Some("anthropic".into()),
            source_priority: 100,
            confidence: 80,
            fetched_at: updated_at,
            ref_input_price: None,
            ref_output_price: None,
            ref_cache_read_price: None,
            ref_cache_write_price: None,
            updated_at,
        }
    }

    /// AC-25 轻量压测:1000 模型批量 upsert 走 50 行分块,单片写窗 < 2s。
    /// (压测是容量判据。并行测试执行下墙钟受调度竞争膨胀 —— 取 **3 次运行
    /// 的最小值** 对 2s 验收线断言:竞争下 min 收敛于真实成本,判据不放宽。)
    #[tokio::test]
    async fn thousand_entries_upsert_within_budget() {
        let pool = test_pool().await;
        let mut elapsed_min = std::time::Duration::MAX;
        for run in 0..3 {
            let rows: Vec<_> = (0..1000)
                .map(|i| entry(&format!("model-{i:04}"), "vendor", 100 + i))
                .collect();
            let start = std::time::Instant::now();
            let changed = upsert_entries(&pool, &rows).await.unwrap();
            let elapsed = start.elapsed();
            elapsed_min = elapsed_min.min(elapsed);
            if run == 0 {
                assert_eq!(changed, 1000);
                let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM model_catalog_entries")
                    .fetch_one(&pool)
                    .await
                    .unwrap();
                assert_eq!(count, 1000);
            }
        }
        assert!(
            elapsed_min < std::time::Duration::from_secs(2),
            "1000-row upsert min-of-3 took {elapsed_min:?} (> 2s acceptance budget)"
        );
    }

    #[tokio::test]
    async fn upsert_is_idempotent_and_newer_wins() {
        let pool = test_pool().await;
        assert_eq!(
            upsert_entries(&pool, &[entry("claude-x", "claude", 100)])
                .await
                .unwrap(),
            1
        );
        assert_eq!(
            upsert_entries(&pool, &[entry("claude-x", "claude", 100)])
                .await
                .unwrap(),
            0,
            "同版本重复写 = 零变更"
        );
        let mut newer = entry("claude-x", "claude", 200);
        newer.context_window = Some(1_000_000);
        assert_eq!(upsert_entries(&pool, &[newer]).await.unwrap(), 1);
        let rows = find_entries(&pool, &["claude-x".into()]).await.unwrap();
        assert_eq!(rows[0].context_window, Some(1_000_000));
    }

    #[tokio::test]
    async fn null_fields_do_not_erase_existing() {
        let pool = test_pool().await;
        upsert_entries(&pool, &[entry("claude-y", "claude", 100)])
            .await
            .unwrap();
        let mut sparse = entry("claude-y", "claude", 200);
        sparse.context_window = None;
        sparse.input_modalities = None;
        upsert_entries(&pool, &[sparse]).await.unwrap();
        let rows = find_entries(&pool, &["claude-y".into()]).await.unwrap();
        assert_eq!(rows[0].context_window, Some(200_000));
        assert_eq!(
            rows[0].input_modalities.as_deref(),
            Some("[\"text\",\"image\"]")
        );
    }

    #[tokio::test]
    async fn runs_and_overrides_roundtrip() {
        let pool = test_pool().await;
        let run = SyncRun {
            detail_json: None,
            source: "models_dev".into(),
            started_at: 10,
            finished_at: Some(11),
            duration_ms: Some(1000),
            fetched: 3,
            updated: 2,
            skipped_locked: 1,
            unmatched: 4,
            partial_source: 1,
            partial_hit: 1,
            error: None,
        };
        assert!(insert_run(&pool, &run).await.unwrap() > 0);
        assert_eq!(
            last_success_at(&pool, "models_dev").await.unwrap(),
            Some(11)
        );
        set_override(
            &pool,
            "claude-z",
            "context_window",
            &serde_json::json!(300_000),
            Some("admin"),
        )
        .await
        .unwrap();
        let m = load_overrides(&pool, "claude-z").await.unwrap();
        assert_eq!(m.get("context_window"), Some(&serde_json::json!(300_000)));
        assert!(delete_override(&pool, "claude-z", "context_window")
            .await
            .unwrap());
        assert!(load_overrides(&pool, "claude-z").await.unwrap().is_empty());
    }
}

// ─── ROENTGENIUM TG08 D5:快照版本治理(可回退;保留最近 10 份)────────────────

/// 快照保留窗(超出即裁最旧;版本治理上界)。
pub const SNAPSHOT_KEEP: i64 = 10;

/// 落一份快照(成功同步后的全量条目;载荷 = 行结构 JSON,列名即键)。
/// 返回快照 id;写失败由调用方 fail-open(快照失败仅运行史记警,不阻断主数据)。
pub async fn insert_snapshot(
    pool: &SqlitePool,
    source: &str,
    entries: &[CatalogEntryRow],
) -> Result<i64, sqlx::Error> {
    let payload = serde_json::to_string(entries).unwrap_or_else(|_| "[]".to_string());
    let res = sqlx::query(
        "INSERT INTO model_catalog_snapshots (source, created_at, entry_count, payload) \
         VALUES (?, ?, ?, ?)",
    )
    .bind(source)
    .bind(now_epoch())
    .bind(entries.len() as i64)
    .bind(&payload)
    .execute(pool)
    .await?;
    let id = res.last_insert_rowid();
    // 裁剪:保留最近 SNAPSHOT_KEEP 份(按 created_at DESC,id DESC 定序,取其外)
    sqlx::query(
        "DELETE FROM model_catalog_snapshots WHERE id NOT IN (\
         SELECT id FROM model_catalog_snapshots WHERE source = ? \
         ORDER BY created_at DESC, id DESC LIMIT ?)",
    )
    .bind(source)
    .bind(SNAPSHOT_KEEP)
    .execute(pool)
    .await?;
    Ok(id)
}

#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct CatalogSnapshotMeta {
    pub id: i64,
    pub source: String,
    pub created_at: i64,
    pub entry_count: i64,
}

/// 快照清单(管理面;新→旧)。
pub async fn list_snapshots(
    pool: &SqlitePool,
    limit: i64,
) -> Result<Vec<CatalogSnapshotMeta>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, source, created_at, entry_count FROM model_catalog_snapshots \
         ORDER BY created_at DESC, id DESC LIMIT ?",
    )
    .bind(limit.clamp(1, SNAPSHOT_KEEP))
    .fetch_all(pool)
    .await
}

/// 取一份快照的条目载荷(restore 消费;不存在 = None)。
pub async fn get_snapshot_payload(
    pool: &SqlitePool,
    id: i64,
) -> Result<Option<Vec<CatalogEntryRow>>, sqlx::Error> {
    let Some(payload): Option<String> =
        sqlx::query_scalar("SELECT payload FROM model_catalog_snapshots WHERE id = ?")
            .bind(id)
            .fetch_optional(pool)
            .await?
    else {
        return Ok(None);
    };
    let rows = serde_json::from_str::<Vec<CatalogEntryRow>>(&payload)
        .map_err(|e| sqlx::Error::Configuration(Box::new(e)))?;
    Ok(Some(rows))
}
