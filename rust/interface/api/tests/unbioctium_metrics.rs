//! U3-3: historical protection backfill, lifecycle triggers and directional metrics.
use hermes_router_usage_sqlite::UsageSpecExec;
mod common;

use common::{seed_full, setup_db, Seed};
use hermes_router_usage_sqlite::spec::{Direction, Grain, GroupDim, Track, UsageScope, UsageSpec};
use serde_json::Value;
use sqlx::SqlitePool;

const TS: i64 = 1_757_100_000;

async fn insert(
    pool: &SqlitePool,
    request: &str,
    record_type: &str,
    status: Option<i64>,
    source: Option<&str>,
    code: Option<&str>,
    seed: Option<&Seed>,
) {
    sqlx::query(
        "INSERT INTO call_logs (request_id, record_type, attempt_no, phase, status, \
         started_at, started_at_source, finished_at, created_at, user_id, api_key_id, \
         virtual_model_id, channel_id, physical_model_id, error_source, error_code, \
         prompt_tokens, completion_tokens, total_tokens, cached_tokens, list_micros, \
         quote_micros, latency_ms, settlement_status) \
         VALUES (?, ?, ?, ?, ?, ?, 'captured', ?, ?, ?, ?, ?, ?, ?, ?, ?, 100, 20, 120, 10, \
                 NULL, 0, 123, 'zero_value')",
    )
    .bind(request)
    .bind(record_type)
    .bind(if record_type == "production" { 1 } else { 0 })
    .bind(status.is_none().then_some("requesting"))
    .bind(status)
    .bind(TS - 1)
    .bind(status.map(|_| TS))
    .bind(TS)
    .bind(seed.map(|s| &s.user_id))
    .bind(None::<i64>)
    .bind(seed.map(|s| s.virtual_model_id))
    .bind(seed.map(|s| s.channel_id))
    .bind(seed.map(|s| s.physical_model_ids[0]))
    .bind(source)
    .bind(code)
    .execute(pool)
    .await
    .unwrap();
}

// Capture every column, so preserving terminal facts also covers prices and attribution.
async fn snapshot(pool: &SqlitePool, table: &str) -> Vec<Value> {
    let columns: Vec<String> = sqlx::query_scalar(&format!(
        "SELECT name FROM pragma_table_info('{table}') ORDER BY cid"
    ))
    .fetch_all(pool)
    .await
    .unwrap();
    // Keep each JSON function below SQLite's argument limit, preserving NULLs.
    let object = columns
        .chunks(32)
        .fold("'{}'".to_string(), |object, chunk| {
            let fields = chunk
                .iter()
                .map(|c| format!("'$.{c}', {c}"))
                .collect::<Vec<_>>()
                .join(", ");
            format!("json_set({object}, {fields})")
        });
    let rows: Vec<String> = sqlx::query_scalar(&format!(
        "SELECT {object} FROM {table} ORDER BY {}",
        columns.join(", ")
    ))
    .fetch_all(pool)
    .await
    .unwrap();
    rows.iter()
        .map(|s| serde_json::from_str(s).unwrap())
        .collect()
}

fn spec(direction: Direction) -> UsageSpec {
    UsageSpec::new(
        UsageScope::Admin,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        0,
    )
    .with_direction(direction)
}

#[tokio::test]
async fn finalize_trigger_counts_protection_once_and_ignores_production() {
    let (pool, _dir) = setup_db().await;
    for (index, (name, kind, code)) in [
        ("capacity", "consumption", "provider_capacity_exhausted"),
        ("cooling", "consumption", "provider_credential_cooling"),
        ("internal", "consumption", "internal_error"),
        ("production", "production", "provider_capacity_exhausted"),
    ]
    .into_iter()
    .enumerate()
    {
        insert(&pool, name, kind, None, None, None, None).await;
        let n: i64 =
            sqlx::query_scalar("SELECT COALESCE(SUM(calls), 0) FROM usage_call_rollup_hourly")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(n, index as i64, "pending rows must not enter rollup");
        sqlx::query("UPDATE call_logs SET phase = NULL, status = 0, finished_at = ?, error_source = 'platform', error_code = ? WHERE request_id = ?")
            .bind(TS).bind(code).bind(name).execute(&pool).await.unwrap();
        // A no-op terminal update cannot increment finalize twice.
        sqlx::query("UPDATE call_logs SET status = status WHERE request_id = ?")
            .bind(name)
            .execute(&pool)
            .await
            .unwrap();
    }
    // WO-155 T3:调用度量轨只含事实行 ⇒ 不再需要类型谓词。
    let measures: (i64, i64, i64, i64, i64) = sqlx::query_as(
        "SELECT SUM(calls), SUM(protection_rejected_calls), SUM(billing_error_calls), \
         SUM(latency_ms_total), SUM(payable_micros) FROM usage_call_rollup_hourly",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(measures, (3, 2, 0, 369, 0));
    let summary = spec(Direction::Consumed).summary(&pool).await.unwrap();
    // UNHEXHEXIUM_V1 W7:有效调用口径(请求侧预期失败不入 calls)。
    assert_eq!((summary.calls, summary.error_count), (1, 1));
    // UNTRITRIUM 批4:internal_error 不在保护闭集 ⇒ 分母 = 3−2 = 1,0/1 = Some(0.0)
    // (真零率 ≠ 分母 0,null 只给「没量」)
    assert_eq!(summary.success_rate, Some(0.0));
    // Immediate terminal inserts must agree with the finalize writer and use its conflict branch.
    insert(
        &pool,
        "inserted-capacity",
        "consumption",
        Some(0),
        Some("platform"),
        Some("provider_capacity_exhausted"),
        None,
    )
    .await;
    let before = snapshot(&pool, "usage_call_rollup_hourly").await;
    assert_eq!(before[0]["protection_rejected_calls"], 3);
    hermes_router_usage_sqlite::call_logs::rebuild_rollup(&pool)
        .await
        .unwrap();
    assert_eq!(snapshot(&pool, "usage_call_rollup_hourly").await, before);
}

#[tokio::test]
async fn real_schema_produced_and_consumed_metrics_agree() {
    let (pool, _dir) = setup_db().await;
    let seed = seed_full(&pool, "http://metrics.example", "priority_weight", 1).await;
    for (index, (status, source, code)) in [
        (1, None, None),
        (0, Some("platform"), Some("provider_capacity_exhausted")),
        (0, Some("platform"), Some("provider_credential_cooling")),
        (0, Some("upstream"), Some("upstream_billing")),
        (0, Some("client"), Some("client_disconnected")),
        (0, Some("platform"), Some("internal_error")),
    ]
    .into_iter()
    .enumerate()
    {
        for kind in ["consumption", "production"] {
            insert(
                &pool,
                &format!("paired-{index}"),
                kind,
                Some(status),
                source,
                code,
                Some(&seed),
            )
            .await;
        }
    }
    let consumed = spec(Direction::Consumed);
    let produced = spec(Direction::Produced);
    for query in [&consumed, &produced] {
        let summary = query.summary(&pool).await.unwrap();
        assert_eq!(
            (
                summary.calls,
                summary.success_count,
                summary.error_count,
                summary.client_failure_count
            ),
            (2, 1, 1, 1)
        );
        assert_eq!(summary.success_rate, Some(0.5));
        assert_eq!(
            (
                summary.by_model[0].error_count,
                summary.by_model[0].success_rate
            ),
            (1, Some(0.5))
        );
    }
    for grain in [Grain::Hour, Grain::Day] {
        let expected = consumed.series(&pool, grain).await.unwrap();
        let actual = produced.series(&pool, grain).await.unwrap();
        assert_eq!(
            serde_json::to_value(actual).unwrap(),
            serde_json::to_value(expected).unwrap()
        );
    }
    for dim in [GroupDim::Model, GroupDim::Client] {
        let mut expected = consumed.grouped(&pool, dim).await.unwrap();
        let mut actual = produced.grouped(&pool, dim).await.unwrap();
        // WO-153 令①改判:报表轨分组带实体 id;明细轨分组只出文本身份(id 恒 NULL)。
        // 两向必须**同轨**(同 id 语义) —— 明细轨维才归一化 id,识别维逐字段全等。
        if dim.track() == Track::Detail {
            for group in expected.iter_mut().chain(actual.iter_mut()) {
                group.id = None;
            }
        }
        assert_eq!(
            serde_json::to_value(actual).unwrap(),
            serde_json::to_value(expected).unwrap()
        );
    }
}
