//! Catalog 同步编排(PLATINUM_V2 D4 建;ROENTGENIUM TG08 D5 治理化)。
//!
//! 链路(业主令 TG08):多源优先级 → 字段映射 → 冲突合并 → **缓存**(HTTP 条件
//! 抓取 ETag/If-Modified-Since,304 = 短路成功零写)→ 落库(幂等变化检测)→
//! **版本治理**(快照保留 10 份)+ **失败回退**(restore 走合并路径,人工覆盖
//! 恒胜)→ **审计**(运行史 `detail_json` 字段级 diff)。
//! 失败 fail-closed:解析/抓取失败零写入,运行史留证;快照失败 fail-open(仅记警)。
//!
//! **缓存口径**:请求路径不读本模块;`model_catalog_entries` 本身 = 源事实的持久
//! 快照,HTTP 条件抓取只省抓取带宽,不构成请求路径缓存。

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use sqlx::SqlitePool;

use super::{apply_records, modelsdev, preset, ApplyReport, CatalogRecord};
use crate::db::catalog::{source_url, SyncRun};
use crate::price_sync::PriceSourceKind;

/// 外部源响应体上限(models.dev 当前数 MiB;32 MiB 是安全边界,不是呈现口径)。
pub const MAX_SOURCE_BYTES: usize = 32 * 1024 * 1024;
// models.dev 当前载荷 ≈6.7MB;慢网/跨境窗 15s 会在 body 中途失败(真实源验证发现
// `error decoding response body`)⇒ 给足读取窗口,仍由 MAX_SOURCE_BYTES 封顶。
const FETCH_TIMEOUT: Duration = Duration::from_secs(120);

fn run_error(source: &str, started_at: i64, started: Instant, error: impl Into<String>) -> SyncRun {
    let finished = hermes_core_primitives::time::now_epoch();
    SyncRun {
        source: source.to_string(),
        started_at,
        finished_at: Some(finished),
        duration_ms: Some(started.elapsed().as_millis() as i64),
        error: Some(error.into().chars().take(1000).collect()),
        ..SyncRun::default()
    }
}

/// 抓取并同步 models.dev 元数据。
///
/// `force=false` 时受 `catalog_auto_sync_enabled` + 间隔双闸;`force=true` 跳过双闸。
/// 返回写入/更新行数。
pub async fn sync_models_dev(
    pool: &SqlitePool,
    http: &reqwest::Client,
    force: bool,
) -> Result<usize, String> {
    let now = hermes_core_primitives::time::now_epoch();
    let started = Instant::now();
    if !force {
        let enabled = hermes_router_platform::db::settings::catalog_auto_sync_enabled(pool)
            .await
            .map_err(|e| format!("catalog auto sync setting: {e}"))?;
        if !enabled {
            return Ok(0);
        }
        let interval_hours =
            hermes_router_platform::db::settings::catalog_sync_interval_hours(pool)
                .await
                .map_err(|e| format!("catalog sync interval: {e}"))?
                .max(1);
        if let Some(last) = crate::db::catalog::last_success_at(pool, "catalog:models_dev")
            .await
            .map_err(|e| format!("catalog last run: {e}"))?
        {
            if now.saturating_sub(last) < interval_hours.saturating_mul(3600) {
                return Ok(0);
            }
        }
    }

    // TG08 源治理:行 URL 恒胜(非空),枚举默认兜底 —— 源声明表是唯一编辑位。
    // 单源(models.dev)直连;GitHub/通用前置代理已整链移除。
    let url = source_url(pool, "models_dev")
        .await
        .unwrap_or_else(|| PriceSourceKind::ModelsDev.url().to_string());
    // ROENTGENIUM TG08 D5:HTTP 条件抓取凭据(源声明表 etag/last_modified 列;
    // 304 = 「内容未变」的成功短路,零写零解析)
    let cached = source_conditionals(pool, "models_dev").await;
    let result = async {
        // gzip/brotli 解压已由 workspace reqwest 显式启用(压缩载荷显著缩短慢网窗口)。
        let mut req = http.get(&url).timeout(FETCH_TIMEOUT);
        if let Some(etag) = cached.0.as_deref() {
            req = req.header("if-none-match", etag);
        }
        if let Some(lm) = cached.1.as_deref() {
            req = req.header("if-modified-since", lm);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| format!("models_dev fetch: {e}"))?;
        let status = resp.status();
        let etag = resp
            .headers()
            .get("etag")
            .and_then(|v| v.to_str().ok())
            .map(|s| s.to_string());
        let last_modified = resp
            .headers()
            .get("last-modified")
            .and_then(|v| v.to_str().ok())
            .map(|s| s.to_string());
        if status == reqwest::StatusCode::NOT_MODIFIED {
            return Ok((ApplyReport::default(), Some((etag, last_modified)), true));
        }
        if !status.is_success() {
            return Err(format!("models_dev upstream status {status}"));
        }
        if let Some(len) = resp.content_length() {
            if len as usize > MAX_SOURCE_BYTES {
                return Err(format!("models_dev body too large: {len} bytes"));
            }
        }
        let body = resp
            .bytes()
            .await
            .map_err(|e| format!("models_dev body: {e}"))?;
        if body.len() > MAX_SOURCE_BYTES {
            return Err(format!("models_dev body too large: {} bytes", body.len()));
        }
        let value: Value =
            serde_json::from_slice(&body).map_err(|e| format!("models_dev json: {e}"))?;
        let priority = source_priority(pool, "models_dev").await.unwrap_or(100);
        let mut records = modelsdev::parse_metadata(&value, now, priority);
        // 预设优先级最高(人工核实 > 公共目录);空文件 = 无贡献。
        let presets = preset::parse(preset::PRESET_JSON, now, 120)
            .map_err(|e| format!("preset json: {e}"))?;
        records.extend(presets);
        if records.is_empty() {
            return Err("models_dev: no model entries".to_string());
        }
        let ids: Vec<String> = records.iter().map(|r| r.normalized_id.clone()).collect();
        let overrides = crate::db::catalog::load_overrides_batch(pool, &ids)
            .await
            .map_err(|e| format!("catalog overrides: {e}"))?;
        let report = apply_records(pool, &records, &overrides, now)
            .await
            .map_err(|e| format!("catalog write: {e}"))?;
        Ok((report, Some((etag, last_modified)), false))
    }
    .await;

    let finished = hermes_core_primitives::time::now_epoch();
    // 快照 = 版本治理载体(成功合并后全量条目;fail-open:失败仅运行史记警)
    let mut snapshot_error: Option<String> = None;
    let mut snapshot_id: Option<i64> = None;
    if let Ok((report, _, not_modified)) = &result {
        if !not_modified {
            match crate::db::catalog::list_all_entries(pool).await {
                Ok(entries) => {
                    match crate::db::catalog::insert_snapshot(pool, "catalog:models_dev", &entries)
                        .await
                    {
                        Ok(id) => snapshot_id = Some(id),
                        Err(e) => snapshot_error = Some(format!("snapshot: {e}")),
                    }
                }
                Err(e) => snapshot_error = Some(format!("snapshot read: {e}")),
            }
            let _ = report;
        }
    }
    let run = match &result {
        Ok((report, _, not_modified)) => {
            let mut detail = json!({
                "added": report.added,
                "changed": report.changed,
                "fields": report.fields,
            });
            if *not_modified {
                detail["not_modified"] = json!(true);
            }
            if let Some(id) = snapshot_id {
                detail["snapshot_id"] = json!(id);
            }
            if let Some(err) = &snapshot_error {
                detail["snapshot_error"] = json!(err);
            }
            SyncRun {
                source: "catalog:models_dev".into(),
                started_at: now,
                finished_at: Some(finished),
                duration_ms: Some(started.elapsed().as_millis() as i64),
                fetched: 0,
                updated: report.changed as i64,
                error: None,
                detail_json: Some(detail.to_string()),
                ..SyncRun::default()
            }
        }
        Err(e) => SyncRun {
            error: Some(e.chars().take(1000).collect()),
            ..run_error("catalog:models_dev", now, started, e.clone())
        },
    };
    let _ = crate::db::catalog::insert_run(pool, &run).await;
    let (etag_out, lm_out) = match &result {
        Ok((_, Some((e, lm)), _)) => (e.as_deref(), lm.as_deref()),
        _ => (None, None),
    };
    let _ = crate::db::catalog::record_source_result(
        pool,
        "models_dev",
        finished,
        result.as_ref().err().map(|s| s.as_str()),
        etag_out,
        lm_out,
    )
    .await;
    match &result {
        Ok((report, _, not_modified)) => {
            // 304 短路 = 成功且零写;常规成功返回 changed 数
            Ok(if *not_modified { 0 } else { report.changed })
        }
        Err(e) => Err(e.clone()),
    }
}

/// 源声明表的条件抓取凭据(etag, last_modified)。
async fn source_conditionals(pool: &SqlitePool, kind: &str) -> (Option<String>, Option<String>) {
    crate::db::catalog::list_sources(pool)
        .await
        .ok()
        .and_then(|rows| rows.into_iter().find(|s| s.kind == kind))
        .map(|s| (s.etag, s.last_modified))
        .unwrap_or((None, None))
}

async fn source_priority(pool: &SqlitePool, kind: &str) -> Option<i64> {
    crate::db::catalog::list_sources(pool)
        .await
        .ok()?
        .into_iter()
        .find(|s| s.kind == kind)
        .map(|s| s.priority)
}

/// 自动同步入口(维护任务):双闸全关时零开销。
pub async fn run_auto_sync(pool: &SqlitePool, http: &reqwest::Client) -> Result<usize, String> {
    sync_models_dev(pool, http, false).await
}

/// 应用一次 provider `/models` 目录体(管理端手动同步;零出网,便于测试)。
/// 返回 [`ApplyReport`](字段级审计读数;幂等 = 同体重跑 changed=0)。
pub async fn apply_provider_catalog(
    pool: &SqlitePool,
    body: &Value,
    channel_id: i64,
    source_priority: i64,
) -> Result<ApplyReport, String> {
    let now = hermes_core_primitives::time::now_epoch();
    let records: Vec<CatalogRecord> = super::provider::parse(
        body,
        now,
        source_priority,
        Some(format!("channel:{channel_id}")),
    );
    if records.is_empty() {
        return Err("provider: no model entries".to_string());
    }
    let ids: Vec<String> = records.iter().map(|r| r.normalized_id.clone()).collect();
    let overrides = crate::db::catalog::load_overrides_batch(pool, &ids)
        .await
        .map_err(|e| format!("catalog overrides: {e}"))?;
    apply_records(pool, &records, &overrides, now)
        .await
        .map_err(|e| format!("catalog write: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn test_pool() -> SqlitePool {
        let (pool, dir) = crate::tests_support::test_pool().await;
        std::mem::forget(dir);
        pool
    }

    #[tokio::test]
    async fn provider_catalog_applies_and_is_idempotent() {
        let pool = test_pool().await;
        let body = serde_json::json!({
            "data": [{
                "id": "claude-sonnet-4-5",
                "context_length": 200000,
                "max_output_tokens": 64000,
                "architecture": {"input_modalities": ["text"], "output_modalities": ["text"]}
            }]
        });
        assert_eq!(
            apply_provider_catalog(&pool, &body, 1, 50)
                .await
                .unwrap()
                .changed,
            1
        );
        let rows = crate::db::catalog::find_entries(&pool, &["claude-sonnet-4-5".to_string()])
            .await
            .unwrap();
        assert_eq!(rows[0].context_window, Some(200_000));
        assert_eq!(rows[0].source, "provider_models");
    }

    #[tokio::test]
    async fn empty_provider_catalog_fails_closed_without_write() {
        let pool = test_pool().await;
        let err = apply_provider_catalog(&pool, &serde_json::json!({}), 1, 50)
            .await
            .unwrap_err();
        assert!(err.contains("no model entries"));
        assert!(crate::db::catalog::list_entries(&pool, None, 10, 0)
            .await
            .unwrap()
            .is_empty());
    }

    // ── ROENTGENIUM TG08 D6(AC-13…AC-19)────────────────────────────────────

    /// 幂等:同体双跑第二次 changed = 0(SQL 变化检测;TG08-G2 修复的钉死面)。
    #[tokio::test]
    async fn sync_is_idempotent_double_run_zero_changes() {
        let pool = test_pool().await;
        let body = serde_json::json!({
            "data": [{"id": "claude-x", "context_length": 200000,
                      "pricing": {"prompt": 0.000003, "completion": 0.000015}}]
        });
        let first = apply_provider_catalog(&pool, &body, 1, 50).await.unwrap();
        assert_eq!(first.changed, 1);
        assert_eq!(first.added, 1);
        let second = apply_provider_catalog(&pool, &body, 1, 50).await.unwrap();
        assert_eq!(second.changed, 0, "同体重跑必须零写");
        assert_eq!(second.added, 0);
        assert!(second.fields.is_empty());
    }

    /// 快照版本治理 + 失败回退(restore 走合并路径,人工覆盖恒胜)。
    #[tokio::test]
    async fn snapshot_prune_and_restore_with_override_wins() {
        let pool = test_pool().await;
        let body = serde_json::json!({
            "data": [{"id": "claude-x", "context_length": 100000,
                      "pricing": {"prompt": 0.000003}}]
        });
        apply_provider_catalog(&pool, &body, 1, 50).await.unwrap();
        let before = crate::db::catalog::find_entries(&pool, &["claude-x".into()])
            .await
            .unwrap();
        assert_eq!(before[0].context_window, Some(100_000));
        // 快照落盘 + 人工覆盖(覆盖 = 上下文 300_000)
        let snap_id = crate::db::catalog::insert_snapshot(&pool, "catalog:models_dev", &before)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO model_catalog_overrides (normalized_id, field, value_json, updated_at) \
             VALUES ('claude-x', 'context_window', '300000', ?)",
        )
        .bind(hermes_core_primitives::time::now_epoch())
        .execute(&pool)
        .await
        .unwrap();
        let broken = serde_json::json!({
            "data": [{"id": "claude-x", "context_length": 42}]
        });
        apply_provider_catalog(&pool, &broken, 1, 50).await.unwrap();
        let after = crate::db::catalog::find_entries(&pool, &["claude-x".into()])
            .await
            .unwrap();
        // 人工覆盖恒胜:坏同步没写进 context(60 优先级 < 覆盖),display_name 无变
        assert_eq!(after[0].context_window, Some(300_000));
        // 回退:restore 快照(50 优先级 < 60)→ 覆盖仍恒胜,值不被快照冲掉
        let payload = crate::db::catalog::get_snapshot_payload(&pool, snap_id)
            .await
            .unwrap()
            .expect("snapshot payload");
        assert_eq!(
            payload[0].context_window,
            Some(100_000),
            "快照载荷 = 落盘时点值"
        );
        let now = hermes_core_primitives::time::now_epoch();
        let records: Vec<CatalogRecord> = payload
            .iter()
            .map(|r| CatalogRecord {
                normalized_id: r.normalized_id.clone(),
                canonical_id: r.canonical_id.clone(),
                display_name: r.display_name.clone(),
                vendor_key: r.vendor_key.clone(),
                family_key: r.family_key.clone(),
                context_window: r.context_window,
                max_output_tokens: r.max_output_tokens,
                input_modalities: None,
                output_modalities: None,
                reasoning: r.reasoning.map(|v| v != 0),
                reasoning_efforts: None,
                release_date: r.release_date.clone(),
                deprecated: r.deprecated != 0,
                source: r.source.clone(),
                source_ref: r.source_ref.clone(),
                source_priority: r.source_priority,
                confidence: r.confidence,
                fetched_at: r.fetched_at,
                ref_input_price: r.ref_input_price,
                ref_output_price: r.ref_output_price,
                ref_cache_read_price: r.ref_cache_read_price,
                ref_cache_write_price: r.ref_cache_write_price,
            })
            .collect();
        let overrides_map = crate::db::catalog::load_overrides_batch(&pool, &["claude-x".into()])
            .await
            .unwrap();
        super::apply_records(&pool, &records, &overrides_map, now)
            .await
            .unwrap();
        let restored = crate::db::catalog::find_entries(&pool, &["claude-x".into()])
            .await
            .unwrap();
        assert_eq!(
            restored[0].context_window,
            Some(300_000),
            "回退不冲掉人工覆盖(合并路径)"
        );
        assert_eq!(
            restored[0].ref_input_price,
            Some(3_000_000),
            "回退恢复参考价(快照时点值)"
        );
    }

    /// 快照裁剪:保留最近 10 份(版本治理上界)。
    #[tokio::test]
    async fn snapshot_prune_keeps_recent_ten() {
        let pool = test_pool().await;
        let body = serde_json::json!({"data": [{"id": "m"}]});
        apply_provider_catalog(&pool, &body, 1, 50).await.unwrap();
        let entries = crate::db::catalog::find_entries(&pool, &["m".into()])
            .await
            .unwrap();
        for _ in 0..12 {
            crate::db::catalog::insert_snapshot(&pool, "catalog:models_dev", &entries)
                .await
                .unwrap();
        }
        let snaps = crate::db::catalog::list_snapshots(&pool, 10).await.unwrap();
        assert_eq!(snaps.len(), 10, "超出 10 份必须裁剪");
    }

    /// AC-18(TG08 侧):同步/回退全链路不触碰 virtual_models 价格列(TG07 解耦)。
    #[tokio::test]
    async fn catalog_sync_never_touches_platform_prices() {
        let pool = test_pool().await;
        // 平台模型带非零价格(走仓储单点 = RG-05 写点闭集同律;禁裸 SQL 第二写点)
        crate::db::virtual_models::create(
            &pool, "vm-a", "", 5_000_000, 9_000_000, 0, "normal", true,
        )
        .await
        .unwrap();
        let before: (i64, i64) = sqlx::query_as(
            "SELECT input_price, output_price FROM virtual_models WHERE name = 'vm-a'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        let body = serde_json::json!({
            "data": [{"id": "vm-a", "context_length": 999,
                      "pricing": {"prompt": 0.5, "completion": 1.0}}]
        });
        apply_provider_catalog(&pool, &body, 1, 50).await.unwrap();
        let after: (i64, i64) = sqlx::query_as(
            "SELECT input_price, output_price FROM virtual_models WHERE name = 'vm-a'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(before, after, "目录同步禁写平台售价(TG07 解耦)");
        // 目录参考价已摄入(同名 normalized_id 撞车 = 平台模型与目录条目是两个域)
        let entry = crate::db::catalog::find_entries(&pool, &["vm-a".into()])
            .await
            .unwrap();
        assert_eq!(
            entry[0].ref_input_price,
            Some(500_000_000_000),
            "0.5 USD/token ×1e12"
        );
    }

    /// ETag 条件抓取(AC-15):200 携 ETag 持久化 → 二跑 If-None-Match 在飞 →
    /// 304 短路成功零写(detail.not_modified);行 URL 恒胜源治理。
    #[tokio::test]
    async fn etag_conditional_fetch_short_circuits_on_304() {
        use std::sync::atomic::{AtomicI64, Ordering};
        use std::sync::Arc;
        let listener = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
            .await
            .unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicI64::new(0));
        let hits_cloned = hits.clone();
        let body_str = r#"{"acme":{"models":{"mock-a":{"id":"mock-a","name":"Mock A","cost":{"input":0.000002,"output":0.000004},"limit":{"context":12345,"output":678}}}}}"#;
        tokio::spawn(async move {
            loop {
                let (mut sock, _) = match listener.accept().await {
                    Ok(v) => v,
                    Err(_) => break,
                };
                let hits = hits_cloned.clone();
                tokio::spawn(async move {
                    use tokio::io::{AsyncReadExt, AsyncWriteExt};
                    let mut buf = [0u8; 4096];
                    let _ = sock.read(&mut buf).await;
                    let req = String::from_utf8_lossy(&buf);
                    hits.fetch_add(1, Ordering::SeqCst);
                    let conditional = req.contains("if-none-match");
                    let resp = if conditional {
                        "HTTP/1.1 304 Not Modified\r\nETag: W/\"v1\"\r\n\r\n".to_string()
                    } else {
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nETag: W/\"v1\"\r\nContent-Length: {}\r\n\r\n{}",
                            body_str.len(),
                            body_str
                        )
                    };
                    let _ = sock.write_all(resp.as_bytes()).await;
                });
            }
        });
        let pool = test_pool().await;
        // 行 URL 恒胜:指到本地 mock(源治理 = 行 URL 唯一编辑位)
        sqlx::query("UPDATE model_catalog_sources SET url = ? WHERE kind = 'models_dev'")
            .bind(format!("http://{addr}/api.json"))
            .execute(&pool)
            .await
            .unwrap();
        let http = reqwest::Client::new();
        // 单源直连(前置代理已整链移除)。
        // 第一跑:200 + ETag 持久化 + 条目落库
        let n1 = sync_models_dev(&pool, &http, true).await.unwrap();
        assert_eq!(n1, 1, "首跑落 1 条");
        let (etag, _lm) = {
            let src = crate::db::catalog::list_sources(&pool).await.unwrap();
            let row = src.iter().find(|s| s.kind == "models_dev").unwrap().clone();
            (row.etag, row.last_modified)
        };
        assert_eq!(etag.as_deref(), Some("W/\"v1\""), "ETag 必须持久化");
        // 第二跑:If-None-Match 在飞 → 304 短路零写
        let n2 = sync_models_dev(&pool, &http, true).await.unwrap();
        assert_eq!(n2, 0, "304 短路 = 零写");
        // 运行史审计:not_modified 在 detail
        let runs = crate::db::catalog::recent_runs(&pool, Some("catalog:models_dev"), 2)
            .await
            .unwrap();
        assert!(
            runs.iter().any(|r| r
                .detail_json
                .as_deref()
                .is_some_and(|d| d.contains("not_modified"))),
            "304 运行必须留 not_modified 审计: {:?}",
            runs.iter()
                .map(|r| r.detail_json.clone())
                .collect::<Vec<_>>()
        );
        assert!(hits.load(Ordering::SeqCst) >= 2, "mock 至少被击中两次");
    }

    /// 批量同步压力(AC-19):合成 ≥5000 条目解析+落库,完成且计数正确。
    #[tokio::test]
    async fn batch_sync_stress_5000_entries() {
        let pool = test_pool().await;
        let mut models = serde_json::Map::new();
        for i in 0..5000i64 {
            models.insert(
                format!("bulk-model-{i}"),
                serde_json::json!({
                    "id": format!("bulk-model-{i}"),
                    "name": format!("Bulk Model {i}"),
                    "cost": {"input": 0.000001, "output": 0.000002},
                    "limit": {"context": 100000 + i, "output": 8192},
                    "modalities": {"input": ["text"], "output": ["text"]}
                }),
            );
        }
        // provider dict 形 = 顶层即模型字典(不吃 provider 包裹层;解析器口径)
        let body = serde_json::Value::Object(models);
        let started = std::time::Instant::now();
        let report = apply_provider_catalog(&pool, &body, 1, 50).await.unwrap();
        let elapsed = started.elapsed();
        // 期望值 = 身份归一后的 distinct normalized_id 数(尾号数字可能被
        // ModelIdentity 归一折叠 —— 与生产解析同口径,精确断言)
        let expected: std::collections::HashSet<String> = (0..5000i64)
            .map(|i| {
                hermes_core_ai_lexicon::modelidentity::ModelIdentity::resolve(&format!(
                    "bulk-model-{i}"
                ))
                .normalized
            })
            .collect();
        assert_eq!(report.added, expected.len(), "全量新增计数");
        assert_eq!(report.changed, expected.len());
        println!("5000-entry catalog apply: {elapsed:?}");
        // 幂等:同体重跑零写(压力面 + 幂等面合一)
        let again = apply_provider_catalog(&pool, &body, 1, 50).await.unwrap();
        assert_eq!(again.changed, 0, "5000 行重跑必须零写");
    }
}
