//! Catalog 域(PLATINUM_V2 D2/D4;第七十七次业主令①②)。
//!
//! 职责:把外部权威源( models.dev / provider `/models` / 内置预设 / 人工覆盖)的
//! **模型事实**归一、合并、落库;价格写入由 [`crate::price_sync`] 消费同一身份。
//!
//! 边界:外部源解析与归一事实住 `hermes-core-modelcatalog`;存储行投影、
//! 字段合并、人工覆盖与落库策略住宿主,消费面引用路径保持不变。
//!
//! * 参考价(`ref_*_price`)是**目录参考事实**:只住本域表,禁写
//!   `virtual_models` 价格列(TG07 价格列写点闭集;宪审 RG-05 双臂)。
//! * 元数据是**描述性**的:不参与请求准入(V9′;见 ADR-PT-01)。
//! * 合并只在内存完成(单源 = merge_entry),写库一次多行 upsert;禁逐行 N+1。
//! * 字段缺失 = 未知(NULL),**不猜、不回落**;人工覆盖字段恒胜。

pub mod metadata_sync;
pub mod sync;

// P4-⑦:归一面 re-export(消费面 `crate::catalog::*` 路径零改动)
pub use hermes_core_modelcatalog::modelsdev;
pub use hermes_core_modelcatalog::preset;
pub use hermes_core_modelcatalog::provider;
pub use hermes_core_modelcatalog::{endpoint_key, family_key, is_text_model, CatalogRecord};

use std::collections::HashMap;

use serde_json::Value;
use sqlx::SqlitePool;

use crate::db::catalog::{upsert_entries, CatalogEntryRow};

/// 字段级合并(纯函数)。
///
/// 优先级:`manual override`(locked)> 高 `source_priority` 的非空字段 > 低优先级。
/// 同优先级:新记录的非空字段胜(更新时间更新);NULL 永不覆盖非 NULL。
pub fn merge_entry(
    existing: Option<&CatalogEntryRow>,
    incoming: &CatalogRecord,
    overrides: &HashMap<String, Value>,
    now: i64,
) -> CatalogEntryRow {
    let mut row = existing
        .cloned()
        .unwrap_or_else(|| empty_row(incoming, now));
    let incoming_wins = existing.is_none_or(|e| incoming.source_priority >= e.source_priority);
    let mut contributed = existing.is_none();

    if !overrides.contains_key("context_window") {
        if let Some(v) = incoming.context_window {
            if (incoming_wins || row.context_window.is_none()) && row.context_window != Some(v) {
                row.context_window = Some(v);
                contributed = true;
            }
        }
    }
    if !overrides.contains_key("max_output_tokens") {
        if let Some(v) = incoming.max_output_tokens {
            if (incoming_wins || row.max_output_tokens.is_none())
                && row.max_output_tokens != Some(v)
            {
                row.max_output_tokens = Some(v);
                contributed = true;
            }
        }
    }
    if !overrides.contains_key("reasoning_efforts") {
        if let Some(v) = &incoming.reasoning_efforts {
            let encoded = Some(json_string_array(v));
            if (incoming_wins || row.reasoning_efforts.is_none())
                && row.reasoning_efforts != encoded
            {
                row.reasoning_efforts = encoded;
                contributed = true;
            }
        }
    }

    // 字符串/数组列单独处理(类型转换)
    if !overrides.contains_key("display_name")
        && incoming_wins
        && !incoming.display_name.is_empty()
        && row.display_name != incoming.display_name
    {
        row.display_name = incoming.display_name.clone();
        contributed = true;
    }
    if !overrides.contains_key("release_date") {
        if let Some(v) = &incoming.release_date {
            if (incoming_wins || row.release_date.is_none()) && row.release_date.as_ref() != Some(v)
            {
                row.release_date = Some(v.clone());
                contributed = true;
            }
        }
    }
    if !overrides.contains_key("input_modalities") {
        if let Some(v) = &incoming.input_modalities {
            let encoded = Some(json_string_array(v));
            if (incoming_wins || row.input_modalities.is_none()) && row.input_modalities != encoded
            {
                row.input_modalities = encoded;
                contributed = true;
            }
        }
    }
    if !overrides.contains_key("output_modalities") {
        if let Some(v) = &incoming.output_modalities {
            let encoded = Some(json_string_array(v));
            if (incoming_wins || row.output_modalities.is_none())
                && row.output_modalities != encoded
            {
                row.output_modalities = encoded;
                contributed = true;
            }
        }
    }
    if !overrides.contains_key("reasoning") {
        if let Some(v) = incoming.reasoning {
            let encoded = Some(i64::from(v));
            if (incoming_wins || row.reasoning.is_none()) && row.reasoning != encoded {
                row.reasoning = encoded;
                contributed = true;
            }
        }
    }
    if !overrides.contains_key("canonical_id")
        && incoming.canonical_id.is_some()
        && (incoming_wins || row.canonical_id.is_none())
        && row.canonical_id != incoming.canonical_id
    {
        row.canonical_id = incoming.canonical_id.clone();
        contributed = true;
    }
    // ROENTGENIUM TG08:参考价四列(整数 micro-USD/1M;NULL 纪律同律 ——
    // 缺 = 未声明不回落;0 = 免费参考事实,合法值)
    if !overrides.contains_key("ref_input_price")
        && incoming.ref_input_price.is_some()
        && (incoming_wins || row.ref_input_price.is_none())
        && row.ref_input_price != incoming.ref_input_price
    {
        row.ref_input_price = incoming.ref_input_price;
        contributed = true;
    }
    if !overrides.contains_key("ref_output_price")
        && incoming.ref_output_price.is_some()
        && (incoming_wins || row.ref_output_price.is_none())
        && row.ref_output_price != incoming.ref_output_price
    {
        row.ref_output_price = incoming.ref_output_price;
        contributed = true;
    }
    if !overrides.contains_key("ref_cache_read_price")
        && incoming.ref_cache_read_price.is_some()
        && (incoming_wins || row.ref_cache_read_price.is_none())
        && row.ref_cache_read_price != incoming.ref_cache_read_price
    {
        row.ref_cache_read_price = incoming.ref_cache_read_price;
        contributed = true;
    }
    if !overrides.contains_key("ref_cache_write_price")
        && incoming.ref_cache_write_price.is_some()
        && (incoming_wins || row.ref_cache_write_price.is_none())
        && row.ref_cache_write_price != incoming.ref_cache_write_price
    {
        row.ref_cache_write_price = incoming.ref_cache_write_price;
        contributed = true;
    }
    if !overrides.contains_key("deprecated") && incoming.deprecated {
        row.deprecated = 1;
        contributed = true;
    }

    // 人工覆盖恒胜(值必须与列类型匹配;不匹配 = 忽略覆盖并保留事实,避免坏管理数据击穿同步)
    apply_overrides(&mut row, overrides);
    row.normalized_id = incoming.normalized_id.clone();
    if incoming_wins || contributed {
        row.source = incoming.source.clone();
        row.source_ref = incoming.source_ref.clone();
        row.source_priority = incoming.source_priority;
        row.confidence = incoming.confidence;
    }
    row.updated_at = now;
    row
}

fn empty_row(incoming: &CatalogRecord, now: i64) -> CatalogEntryRow {
    CatalogEntryRow {
        normalized_id: incoming.normalized_id.clone(),
        canonical_id: incoming.canonical_id.clone(),
        vendor_key: incoming.vendor_key.clone(),
        family_key: incoming.family_key.clone(),
        display_name: incoming.display_name.clone(),
        context_window: incoming.context_window,
        max_output_tokens: incoming.max_output_tokens,
        input_modalities: incoming
            .input_modalities
            .as_ref()
            .map(|v| json_string_array(v)),
        output_modalities: incoming
            .output_modalities
            .as_ref()
            .map(|v| json_string_array(v)),
        reasoning: incoming.reasoning.map(i64::from),
        reasoning_efforts: incoming
            .reasoning_efforts
            .as_ref()
            .map(|v| json_string_array(v)),
        release_date: incoming.release_date.clone(),
        deprecated: i64::from(incoming.deprecated),
        source: incoming.source.clone(),
        source_ref: incoming.source_ref.clone(),
        source_priority: incoming.source_priority,
        confidence: incoming.confidence,
        fetched_at: incoming.fetched_at,
        ref_input_price: incoming.ref_input_price,
        ref_output_price: incoming.ref_output_price,
        ref_cache_read_price: incoming.ref_cache_read_price,
        ref_cache_write_price: incoming.ref_cache_write_price,
        updated_at: now,
    }
}

fn apply_overrides(row: &mut CatalogEntryRow, overrides: &HashMap<String, Value>) {
    let as_i64 = |v: &Value| v.as_i64().filter(|n| *n > 0);
    let as_string_list = |v: &Value| {
        v.as_array().map(|a| {
            json_string_array(
                &a.iter()
                    .filter_map(Value::as_str)
                    .map(|s| s.trim().to_ascii_lowercase())
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>(),
            )
        })
    };
    if let Some(v) = overrides.get("context_window").and_then(as_i64) {
        row.context_window = Some(v);
    }
    if let Some(v) = overrides.get("max_output_tokens").and_then(as_i64) {
        row.max_output_tokens = Some(v);
    }
    if let Some(v) = overrides.get("display_name").and_then(Value::as_str) {
        if !v.trim().is_empty() {
            row.display_name = v.trim().to_string();
        }
    }
    if let Some(v) = overrides.get("release_date").and_then(Value::as_str) {
        if !v.trim().is_empty() {
            row.release_date = Some(v.trim().to_string());
        }
    }
    if let Some(v) = overrides.get("input_modalities").and_then(&as_string_list) {
        row.input_modalities = Some(v);
    }
    if let Some(v) = overrides.get("output_modalities").and_then(&as_string_list) {
        row.output_modalities = Some(v);
    }
    if let Some(v) = overrides.get("reasoning_efforts").and_then(&as_string_list) {
        row.reasoning_efforts = Some(v);
    }
    if let Some(v) = overrides.get("reasoning").and_then(Value::as_bool) {
        row.reasoning = Some(i64::from(v));
    }
    if let Some(v) = overrides.get("deprecated").and_then(Value::as_bool) {
        row.deprecated = i64::from(v);
    }
    // ROENTGENIUM TG08:参考价覆盖(≥0 整数;负值/非整数 = 忽略覆盖保留事实)
    let as_ref_price = |v: &Value| v.as_i64().filter(|n| *n >= 0);
    if let Some(v) = overrides.get("ref_input_price").and_then(as_ref_price) {
        row.ref_input_price = Some(v);
    }
    if let Some(v) = overrides.get("ref_output_price").and_then(as_ref_price) {
        row.ref_output_price = Some(v);
    }
    if let Some(v) = overrides.get("ref_cache_read_price").and_then(as_ref_price) {
        row.ref_cache_read_price = Some(v);
    }
    if let Some(v) = overrides
        .get("ref_cache_write_price")
        .and_then(as_ref_price)
    {
        row.ref_cache_write_price = Some(v);
    }
    // 一致性钳制:max_output 不得大于 context(两者都有时);不静默丢弃,钳到 context。
    if let (Some(ctx), Some(out)) = (row.context_window, row.max_output_tokens) {
        if out > ctx {
            row.max_output_tokens = Some(ctx);
        }
    }
}

fn json_string_array(values: &[String]) -> String {
    serde_json::to_string(values).unwrap_or_else(|_| "[]".to_string())
}

/// 一次合并落库的审计读数(ROENTGENIUM TG08 D5;字段级 diff 住运行史 `detail_json`)。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ApplyReport {
    /// 新增条目数(库中无此 normalized_id)。
    pub added: usize,
    /// 实际发生变化的行数(SQL WHERE 变化检测;同体重跑 = 0)。
    pub changed: usize,
    /// 逐字段变化计数(仅 changed 行;键 = 列名)。
    pub fields: HashMap<String, usize>,
}

/// 变化检测列闭集(与 `upsert_entries` ON CONFLICT WHERE 同源;第二套判据 = 门禁红)。
const DIFF_COLUMNS: [&str; 16] = [
    "display_name",
    "canonical_id",
    "context_window",
    "max_output_tokens",
    "input_modalities",
    "output_modalities",
    "reasoning",
    "reasoning_efforts",
    "release_date",
    "deprecated",
    "source",
    "source_priority",
    "ref_input_price",
    "ref_output_price",
    "ref_cache_read_price",
    "ref_cache_write_price",
];

fn column_of(row: &CatalogEntryRow, col: &str) -> Option<String> {
    let v = match col {
        "display_name" => Some(row.display_name.clone()),
        "canonical_id" => row.canonical_id.clone(),
        "context_window" => row.context_window.map(|x| x.to_string()),
        "max_output_tokens" => row.max_output_tokens.map(|x| x.to_string()),
        "input_modalities" => row.input_modalities.clone(),
        "output_modalities" => row.output_modalities.clone(),
        "reasoning" => row.reasoning.map(|x| x.to_string()),
        "reasoning_efforts" => row.reasoning_efforts.clone(),
        "release_date" => row.release_date.clone(),
        "deprecated" => Some(row.deprecated.to_string()),
        "source" => Some(row.source.clone()),
        "source_priority" => Some(row.source_priority.to_string()),
        "ref_input_price" => row.ref_input_price.map(|x| x.to_string()),
        "ref_output_price" => row.ref_output_price.map(|x| x.to_string()),
        "ref_cache_read_price" => row.ref_cache_read_price.map(|x| x.to_string()),
        "ref_cache_write_price" => row.ref_cache_write_price.map(|x| x.to_string()),
        _ => None,
    };
    v.map(|x| x.trim_end().to_string())
}

/// 应用一批记录(读旧 → 合并 → 单事务多行写)。
///
/// `overrides` 由调用方按 normalized_id 批量预取;未提供 = 无覆盖。
pub async fn apply_records(
    pool: &SqlitePool,
    records: &[CatalogRecord],
    overrides: &HashMap<String, HashMap<String, Value>>,
    now: i64,
) -> Result<ApplyReport, sqlx::Error> {
    if records.is_empty() {
        return Ok(ApplyReport::default());
    }
    // 同批去重:同 id 取字段更多者(并列取后者,保持确定性)。
    let mut by_id: HashMap<&str, &CatalogRecord> = HashMap::new();
    for r in records {
        match by_id.get(r.normalized_id.as_str()) {
            Some(prev) if prev.field_count() >= r.field_count() => {}
            _ => {
                by_id.insert(r.normalized_id.as_str(), r);
            }
        }
    }
    let ids: Vec<String> = by_id.keys().map(|s| (*s).to_string()).collect();
    let existing = crate::db::catalog::find_entries(pool, &ids).await?;
    let existing_by_id: HashMap<&str, &CatalogEntryRow> = existing
        .iter()
        .map(|e| (e.normalized_id.as_str(), e))
        .collect();
    let empty = HashMap::new();
    let mut report = ApplyReport::default();
    let merged: Vec<CatalogEntryRow> = by_id
        .values()
        .map(|r| {
            let ov = overrides.get(&r.normalized_id).unwrap_or(&empty);
            let existing_row = existing_by_id.get(r.normalized_id.as_str()).copied();
            if existing_row.is_none() {
                report.added += 1;
            }
            merge_entry(existing_row, r, ov, now)
        })
        .collect();
    let changed = upsert_entries(pool, &merged).await?;
    report.changed = changed as usize;
    // 字段级 diff(仅 changed 行;列闭集与 SQL WHERE 同源)
    let mut rows_by_id: HashMap<&str, &CatalogEntryRow> = HashMap::new();
    for row in &merged {
        rows_by_id.insert(row.normalized_id.as_str(), row);
    }
    for r in by_id.values() {
        let Some(prev) = existing_by_id.get(r.normalized_id.as_str()) else {
            continue;
        };
        let Some(new) = rows_by_id.get(r.normalized_id.as_str()) else {
            continue;
        };
        for col in DIFF_COLUMNS {
            if column_of(prev, col) != column_of(new, col) {
                *report.fields.entry(col.to_string()).or_insert(0) += 1;
            }
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(id: &str, priority: i64) -> CatalogRecord {
        let identity = hermes_core_ai_lexicon::modelidentity::ModelIdentity::resolve(id);
        let mut r = CatalogRecord::from_identity(
            &identity,
            "models_dev",
            Some("anthropic".into()),
            priority,
            100,
        );
        r.context_window = Some(200_000);
        r.max_output_tokens = Some(8192);
        r.input_modalities = Some(vec!["text".into(), "image".into()]);
        r.output_modalities = Some(vec!["text".into()]);
        r.reasoning = Some(true);
        r.reasoning_efforts = Some(vec!["low".into(), "high".into()]);
        r.release_date = Some("2026-01-01".into());
        r
    }

    #[test]
    fn merge_keeps_higher_priority_fields_and_fills_missing() {
        let high = record("claude-x", 100);
        let row = merge_entry(None, &high, &HashMap::new(), 100);
        assert_eq!(row.context_window, Some(200_000));
        let mut low = record("claude-x", 60);
        low.context_window = Some(1_000_000);
        low.max_output_tokens = None;
        low.input_modalities = None;
        let merged = merge_entry(Some(&row), &low, &HashMap::new(), 200);
        assert_eq!(
            merged.context_window,
            Some(200_000),
            "低优先级不得覆盖高优先级非空字段"
        );
        assert_eq!(merged.source_priority, 100);
    }

    #[test]
    fn merge_fills_missing_and_newer_same_priority_wins() {
        let mut first = record("claude-y", 100);
        first.input_modalities = None;
        let row = merge_entry(None, &first, &HashMap::new(), 100);
        let full = record("claude-y", 100);
        let merged = merge_entry(Some(&row), &full, &HashMap::new(), 200);
        assert_eq!(
            merged.input_modalities.as_deref(),
            Some("[\"text\",\"image\"]")
        );
        assert_eq!(merged.updated_at, 200);
    }

    #[test]
    fn manual_override_wins_and_clamps_output_to_context() {
        let rec = record("claude-z", 100);
        let mut ov = HashMap::new();
        ov.insert("context_window".into(), serde_json::json!(300_000));
        ov.insert("max_output_tokens".into(), serde_json::json!(400_000));
        let row = merge_entry(None, &rec, &ov, 100);
        assert_eq!(row.context_window, Some(300_000));
        assert_eq!(
            row.max_output_tokens,
            Some(300_000),
            "max_output 钳到 context"
        );
    }

    /// ROENTGENIUM TG08(AC-13):参考价多源冲突矩阵 —— 优先级/同级新者/NULL
    /// 不覆盖/人工覆盖恒胜。
    #[test]
    fn merge_ref_price_conflict_matrix() {
        let mut high = record("claude-p", 100);
        high.ref_input_price = Some(3_000_000);
        let row = merge_entry(None, &high, &HashMap::new(), 100);
        assert_eq!(row.ref_input_price, Some(3_000_000));
        // 低优先级异值:不得覆盖高优先级非空参考价
        let mut low = record("claude-p", 60);
        low.ref_input_price = Some(9_999_999);
        let merged = merge_entry(Some(&row), &low, &HashMap::new(), 200);
        assert_eq!(merged.ref_input_price, Some(3_000_000));
        // 同级新者胜
        let mut same = record("claude-p", 100);
        same.ref_input_price = Some(3_500_000);
        let merged = merge_entry(Some(&row), &same, &HashMap::new(), 200);
        assert_eq!(merged.ref_input_price, Some(3_500_000));
        // NULL 永不覆盖非 NULL
        let mut nullish = record("claude-p", 100);
        nullish.ref_input_price = None;
        let merged = merge_entry(Some(&row), &nullish, &HashMap::new(), 200);
        assert_eq!(merged.ref_input_price, Some(3_000_000));
        // 人工覆盖恒胜(0 = 免费参考事实,合法值;负值 = 忽略覆盖保留事实)
        let mut ov = HashMap::new();
        ov.insert("ref_input_price".to_string(), serde_json::json!(0));
        let merged = merge_entry(Some(&row), &high, &ov, 300);
        assert_eq!(merged.ref_input_price, Some(0));
        let mut ov_bad = HashMap::new();
        ov_bad.insert("ref_input_price".to_string(), serde_json::json!(-5));
        let merged = merge_entry(Some(&row), &high, &ov_bad, 300);
        assert_eq!(merged.ref_input_price, Some(3_000_000));
    }
}
