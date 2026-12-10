//! WO-164 令④:模型元数据同步(目录事实 → 平台模型)。
//!
//! **匹配纪律(不误配 / 不漏配)**:
//!  * 唯一匹配才写:锚 = 活跃路由腿的 `physical_models.vendor_model_id`;
//!    候选键 = `normalize_model_id` + `match_keys_of`(K1 全串/K2 剥前缀),
//!    目录侧同时索引 `normalized_id` 与 `canonical_id`;
//!  * 多候选 = 歧义,零写入并逐条上报;
//!  * 零候选/无路由 = 未匹配,逐条上报(不静默漏);
//!  * `metadata_sync_locked=1` 的行跳过(管理员手工锁恒胜)。
//!
//! 写入字段 = 上下文/最大输出/输入模态/输出模态;源字段缺失(NULL)保留现值。

use std::collections::{HashMap, HashSet};

use serde_json::{json, Value};
use sqlx::SqlitePool;

use crate::db::catalog::{list_all_entries, CatalogEntryRow};
use crate::price_sync::{match_keys_of, normalize_model_id};

#[derive(Default)]
struct Report {
    total: i64,
    matched: i64,
    applied: i64,
    skipped_locked: i64,
    ambiguous: i64,
    unmatched: i64,
    samples: Vec<Value>,
}

fn note(r: &mut Report, model: &str, anchor: Option<&str>, status: &str, ids: &[String]) {
    if r.samples.len() < 40 {
        r.samples.push(json!({
            "model": model,
            "anchor": anchor,
            "status": status,
            "catalog_ids": ids,
        }));
    }
}

pub async fn run(pool: &SqlitePool) -> Result<Value, sqlx::Error> {
    let entries = list_all_entries(pool).await?;
    let mut by_key: HashMap<String, &CatalogEntryRow> = HashMap::new();
    for e in &entries {
        by_key.entry(e.normalized_id.clone()).or_insert(e);
        if let Some(c) = e.canonical_id.as_deref().filter(|c| !c.is_empty()) {
            by_key.entry(c.to_string()).or_insert(e);
        }
    }
    let rows: Vec<(i64, String, i64, Option<String>)> = sqlx::query_as(
        "SELECT vm.id, vm.name, vm.metadata_sync_locked, \
            (SELECT pm.vendor_model_id FROM virtual_model_routes r \
             JOIN physical_models pm ON pm.id = r.physical_model_id \
             WHERE r.virtual_model_id = vm.id AND r.is_active = 1 \
             ORDER BY r.priority DESC, r.id LIMIT 1) \
         FROM virtual_models vm ORDER BY vm.id",
    )
    .fetch_all(pool)
    .await?;
    let mut r = Report::default();
    for (id, name, locked, anchor) in rows {
        r.total += 1;
        let Some(anchor) = anchor.filter(|a| !a.trim().is_empty()) else {
            r.unmatched += 1;
            note(&mut r, &name, None, "no_route", &[]);
            continue;
        };
        let keys = match_keys_of(&normalize_model_id(&anchor));
        let mut hits: Vec<&CatalogEntryRow> = Vec::new();
        let mut seen: HashSet<&str> = HashSet::new();
        for k in &keys {
            if let Some(e) = by_key.get(k) {
                if seen.insert(e.normalized_id.as_str()) {
                    hits.push(*e);
                }
            }
        }
        if hits.len() > 1 {
            r.ambiguous += 1;
            let ids: Vec<String> = hits.iter().map(|e| e.normalized_id.clone()).collect();
            note(&mut r, &name, Some(&anchor), "ambiguous", &ids);
            continue;
        }
        let Some(e) = hits.first().copied() else {
            r.unmatched += 1;
            note(&mut r, &name, Some(&anchor), "unmatched", &[]);
            continue;
        };
        r.matched += 1;
        if locked != 0 {
            r.skipped_locked += 1;
            note(
                &mut r,
                &name,
                Some(&anchor),
                "skipped_locked",
                std::slice::from_ref(&e.normalized_id),
            );
            continue;
        }
        crate::db::virtual_models::apply_metadata(
            pool,
            id,
            e.context_window,
            e.max_output_tokens,
            e.input_modalities.as_deref(),
            e.output_modalities.as_deref(),
            Some(e.vendor_key.as_str()),
            hermes_core_primitives::time::now_epoch(),
        )
        .await?;
        r.applied += 1;
        note(
            &mut r,
            &name,
            Some(&anchor),
            "matched",
            std::slice::from_ref(&e.normalized_id),
        );
    }
    Ok(json!({
        "total": r.total,
        "matched": r.matched,
        "applied": r.applied,
        "skipped_locked": r.skipped_locked,
        "ambiguous": r.ambiguous,
        "unmatched": r.unmatched,
        "samples": r.samples,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn match_keys_cover_normalization() {
        let keys = match_keys_of(&normalize_model_id("openai/gpt-4o"));
        assert!(keys.iter().any(|k| k == "gpt-4o"));
    }
}
