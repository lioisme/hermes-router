//! TOPAZ_V1 D3 / COBALT_V1 D12:模型价格同步器集成判据(AC-06/07/08 + V352/V353)。
//!
//! **COBALT_V1 D12(第四十九次业主后令⑫)**:同步器**直写三价**(单一价格轨);
//! 旧「原价三列 + 原价锁定位」随计价单轨化退役 —— 锁定位改名 `price_sync_locked`。
//!
//! 判据用**纯核心** `run_sync_with_entries`(入参已是源记录)⇒ 零出网依赖;
//! 抓取侧形状与 fail-closed 由 `price_sync` 模块单测覆盖(解析失败 ⇒ Err ⇒ 不写库)。

mod common;

use common::*;
use hermes_router_gateway::price_sync::{run_sync_with_entries, PriceEntry};

fn entry(model_id: &str, i: i64, o: i64, c: i64) -> PriceEntry {
    PriceEntry {
        model_id: model_id.to_string(),
        input_micros: i,
        output_micros: o,
        cache_write_micros: 0,
        cache_micros: c,
        partial: false,
    }
}

/// YTTERBIUM_V1 D5(令⑤):部分价条目(缺 output)构造入口。
fn entry_partial(model_id: &str, i: i64, c: i64) -> PriceEntry {
    PriceEntry {
        model_id: model_id.to_string(),
        input_micros: i,
        output_micros: 0,
        cache_write_micros: 0,
        cache_micros: c,
        partial: true,
    }
}

/// 读三价 + 同步锁(单轨)。
async fn prices_and_lock(pool: &sqlx::SqlitePool, vm_id: i64) -> (i64, i64, i64, i64) {
    sqlx::query_as(
        "SELECT input_price, output_price, cache_price, price_sync_locked \
         FROM virtual_models WHERE id = ?",
    )
    .bind(vm_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// AC-06:源记录按**归一锚**匹配平台模型挂靠的上游模型 → **三价直写**(V352 单轨)。
#[tokio::test]
async fn sync_writes_single_price_track() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    // seed 的上游锚 = "gpt-4o-0";源用大写变体验归一匹配
    let out = run_sync_with_entries(
        &pool,
        &[entry("GPT-4O-0", 2_500_000, 10_000_000, 1_250_000)],
    )
    .await
    .unwrap();
    assert_eq!(out.updated, 1, "{out:?}");
    assert_eq!(out.fetched, 1);
    let (i, o, c, locked) = prices_and_lock(&pool, seed.virtual_model_id).await;
    assert_eq!((i, o, c), (2_500_000, 10_000_000, 1_250_000));
    assert_eq!(locked, 0, "默认不锁");
}

/// AC-08:锁定位(`price_sync_locked`)置位 ⇒ 同步不覆写三价(V352)。
#[tokio::test]
async fn sync_skips_locked_rows() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    // 手工锁 + 手工置一版三价
    sqlx::query(
        "UPDATE virtual_models SET input_price = 111, output_price = 222, \
         cache_price = 333, price_sync_locked = 1 WHERE id = ?",
    )
    .bind(seed.virtual_model_id)
    .execute(&pool)
    .await
    .unwrap();

    let out = run_sync_with_entries(&pool, &[entry("gpt-4o-0", 9_999, 9_999, 9_999)])
        .await
        .unwrap();
    assert_eq!(out.updated, 0);
    assert_eq!(out.skipped_locked, 1, "{out:?}");
    let (i, o, c, locked) = prices_and_lock(&pool, seed.virtual_model_id).await;
    assert_eq!(
        (i, o, c, locked),
        (111, 222, 333, 1),
        "锁定行三价不得被覆写"
    );
}

/// AC-07:源内未命中 ⇒ **保留原值**(不静默清零,fail-closed 语义的另一面)。
#[tokio::test]
async fn sync_never_zeroes_on_unmatched() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    sqlx::query("UPDATE virtual_models SET input_price = 777, output_price = 888 WHERE id = ?")
        .bind(seed.virtual_model_id)
        .execute(&pool)
        .await
        .unwrap();

    let out = run_sync_with_entries(&pool, &[entry("totally-unrelated-model", 1, 1, 1)])
        .await
        .unwrap();
    assert_eq!(out.updated, 0);
    assert_eq!(out.unmatched, 1, "{out:?}");
    let (i, o, _c, _l) = prices_and_lock(&pool, seed.virtual_model_id).await;
    assert_eq!((i, o), (777, 888), "未命中不得清零原值");
}

/// **YTTERBIUM_V1 D5(令⑤ AC-10)**:部分价条目命中 ⇒ **只写 input/cache,
/// output 保留原值**(禁把 0 或 input 价落成 output 伪值)。
#[tokio::test]
async fn sync_partial_entry_writes_only_available_columns() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    // 先落一版完整三价(随后 partial 命中不得动 output)
    sqlx::query(
        "UPDATE virtual_models SET input_price = 777, output_price = 888, \
         cache_price = 999 WHERE id = ?",
    )
    .bind(seed.virtual_model_id)
    .execute(&pool)
    .await
    .unwrap();

    let out = run_sync_with_entries(&pool, &[entry_partial("gpt-4o-0", 2_500_000, 1_250_000)])
        .await
        .unwrap();
    assert_eq!(out.updated, 1, "{out:?}");
    assert_eq!(out.partial_source, 1);
    assert_eq!(out.partial_hit, 1, "部分价命中数单独可核");
    let (i, o, c, _l) = prices_and_lock(&pool, seed.virtual_model_id).await;
    assert_eq!((i, c), (2_500_000, 1_250_000), "input/cache 按真价写");
    assert_eq!(o, 888, "output 保留原值(不落伪造价)");
}

/// YTTERBIUM_V1 D5(令⑤ AC-10):同键冲突时**完整价条目优先占索引** ——
/// partial 不得顶掉完整价(先给完整、后给部分,顺序无关)。
#[tokio::test]
async fn sync_index_prefers_full_entry_over_partial() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;

    let out = run_sync_with_entries(
        &pool,
        &[
            entry_partial("gpt-4o-0", 111, 0),
            entry("gpt-4o-0", 2_500_000, 10_000_000, 1_250_000),
        ],
    )
    .await
    .unwrap();
    assert_eq!(out.updated, 1, "{out:?}");
    assert_eq!(out.partial_hit, 0, "命中完整价 ⇒ 不算部分价命中");
    let (i, o, _c, _l) = prices_and_lock(&pool, seed.virtual_model_id).await;
    assert_eq!((i, o), (2_500_000, 10_000_000));
}

/// RUTHERFORDIUM D5(RT-E1,令⑥):同步改价**同事务写价格版本行**并更新
/// `price_version_id` —— 版本冻结引用在同步后仍可回放(负控 = 旧形绕过版本)。
#[tokio::test]
async fn sync_writes_price_version_and_pointer() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;

    let before: Option<i64> =
        sqlx::query_scalar("SELECT price_version_id FROM virtual_models WHERE id = ?")
            .bind(seed.virtual_model_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let out = run_sync_with_entries(
        &pool,
        &[entry("gpt-4o-0", 2_500_000, 10_000_000, 1_250_000)],
    )
    .await
    .unwrap();
    assert_eq!(out.updated, 1, "{out:?}");
    let (pointer, _version, price_json): (Option<i64>, i64, String) = sqlx::query_as(
        "SELECT vm.price_version_id, pv.version, pv.price_json \
         FROM virtual_models vm JOIN price_versions pv ON pv.id = vm.price_version_id \
         WHERE vm.id = ?",
    )
    .bind(seed.virtual_model_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_ne!(pointer, before, "同步后版本指针必须前移");
    assert!(price_json.contains("2500000"), "版本快照 = 同步后价格书");
    // 回放等值:版本行价格书 ⇄ 行内三价
    let j: serde_json::Value = serde_json::from_str(&price_json).unwrap();
    assert_eq!(j["input_price"], 2_500_000);
    assert_eq!(j["output_price"], 10_000_000);
    assert_eq!(j["cache_price"], 1_250_000);
}

/// UNTRISEPTIUM_V1 令⑪:目录规范 id 交叉对照 —— 本地锚与源条目隔一层目录别名
/// (`normalized_id ↔ canonical_id`)时经目录表扩键命中(旧形 = unmatched 漏配)。
#[tokio::test]
async fn sync_matches_through_catalog_canonical_crosswalk() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    // 目录登记:本地归一名 ↔ 源规范名(别名桥;源条目与本地锚无公共键)
    sqlx::query(
        "INSERT INTO model_catalog_entries \
         (normalized_id, canonical_id, vendor_key, display_name, source, fetched_at, updated_at) \
         VALUES ('gpt-4o-0', 'acme/alpha-model', 'test', 'GPT-4O-0', 'test', 0, 0)",
    )
    .execute(&pool)
    .await
    .unwrap();
    let out = run_sync_with_entries(
        &pool,
        &[entry("acme/alpha-model", 2_500_000, 10_000_000, 1_250_000)],
    )
    .await
    .unwrap();
    assert_eq!(out.updated, 1, "经目录规范名桥接命中: {out:?}");
    let (i, o, c, _locked) = prices_and_lock(&pool, seed.virtual_model_id).await;
    assert_eq!((i, o, c), (2_500_000, 10_000_000, 1_250_000));
}
