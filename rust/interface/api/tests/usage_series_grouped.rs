//! T2 回归:用量趋势的「模型分组」出口契约。
//!
//! 钉四件事:
//! ① 空/NULL/`other`/`unknown` 模型名必须归入稳定哨兵(`__other_models__`),
//!   点位不得出现空 label;
//! ② 模型上限与「桶 × 模型」笛卡尔积有界(溢出模型并入哨兵,度量不蒸发);
//! ③ day/hour 时间列显式二选一(`date` / `datetime`),模型名恒为模型名;
//! ④ 管理端趋势与用户面同受桶数预算;非 model 的 `group_by` 显式 400。

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::api::reports::{
    series_payload_grouped, Range, GROUPED_MODEL_OTHER, MAX_GROUPED_MODELS, MAX_GROUPED_POINTS,
};
use hermes_router_gateway::{build_app, AppState};
use hermes_router_usage_sqlite::spec::{SeriesCell, TzRules};
use http_body_util::BodyExt;
use serde_json::Value;
use tower::ServiceExt;

const DAY: i64 = 86_400;
/// 固定基准日(2025-09-06T00:00:00Z;UTC 整日,桶对齐无歧义)
const DAY0: i64 = 1_757_116_800;

fn cell(bucket_idx: i64, name: Option<&str>, calls: i64, total_tokens: i64) -> SeriesCell {
    SeriesCell {
        bucket_idx,
        name: name.map(str::to_string),
        key: name.map(str::to_string),
        calls,
        total_tokens,
        users: 0,
    }
}

fn day_range(days_since_base: i64, buckets: i64) -> Range {
    Range {
        from: Some(DAY0 + days_since_base * DAY),
        to: Some(DAY0 + (days_since_base + buckets) * DAY),
        tz: TzRules::fixed(0),
    }
}

fn model_list(payload: &Value) -> Vec<String> {
    payload["models"]
        .as_array()
        .expect("models 必须是数组")
        .iter()
        .map(|v| v.as_str().expect("models 必须全为字符串").to_string())
        .collect()
}

#[test]
fn grouped_payload_folds_empty_and_sentinel_model_names() {
    let bucket = DAY0 / DAY;
    let cells = vec![
        cell(bucket, None, 1, 10),
        cell(bucket, Some(""), 1, 11),
        cell(bucket, Some("  "), 1, 12),
        cell(bucket, Some("other"), 1, 13),
        cell(bucket, Some("unknown"), 1, 14),
        cell(bucket, Some("gpt-x"), 1, 100),
    ];
    let payload = series_payload_grouped(cells, &day_range(0, 1), "day");
    let models = model_list(&payload);
    assert_eq!(
        models,
        vec!["gpt-x".to_string(), GROUPED_MODEL_OTHER.to_string()],
        "Top 模型 + 稳定哨兵;空/other/unknown 不得作为模型名出现"
    );
    assert!(
        models.iter().all(|m| !m.trim().is_empty()),
        "模型键恒非空: {models:?}"
    );
    let points = payload["points"].as_array().unwrap();
    assert_eq!(points.len(), 2, "1 桶 × 2 模型键");
    for p in points {
        let model = p["model"].as_str().unwrap();
        assert!(!model.trim().is_empty(), "点位 model 不得为空 label: {p}");
        assert!(p["calls"].is_number(), "calls 必须是数值: {p}");
        assert!(
            p["total_tokens"].is_number(),
            "total_tokens 必须是数值: {p}"
        );
    }
    let other = points
        .iter()
        .find(|p| p["model"] == GROUPED_MODEL_OTHER)
        .expect("哨兵点位必须在场");
    assert_eq!(
        other["calls"].as_i64(),
        Some(5),
        "五枚未归因/哨兵行并入其它"
    );
    assert_eq!(other["total_tokens"].as_i64(), Some(60));
    let named = points.iter().find(|p| p["model"] == "gpt-x").unwrap();
    assert_eq!(named["calls"].as_i64(), Some(1));
    assert_eq!(named["total_tokens"].as_i64(), Some(100));
}

#[test]
fn grouped_payload_caps_models_and_cartesian_points() {
    // 10 个真实模型 × 1500 桶:模型上限按预算反比收敛,点数 ≤ MAX_GROUPED_POINTS
    let cells: Vec<SeriesCell> = (0..10)
        .map(|i| cell(DAY0 / DAY, Some(&format!("m{i}")), 1, 1_000 - i as i64))
        .collect();
    let payload = series_payload_grouped(cells, &day_range(0, 1500), "day");
    let models = model_list(&payload);
    assert_eq!(
        models.len(),
        8,
        "1500 桶 → 7 个真实模型 + 其它哨兵(≤ MAX_GROUPED_POINTS)"
    );
    assert_eq!(models.last().map(String::as_str), Some(GROUPED_MODEL_OTHER));
    let points = payload["points"].as_array().unwrap().len();
    assert_eq!(points, MAX_GROUPED_POINTS, "桶×模型硬顶 12000 点");
    // 溢出模型并入「其它」,calls 不蒸发
    let other_calls: i64 = payload["points"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["model"] == GROUPED_MODEL_OTHER)
        .map(|p| p["calls"].as_i64().unwrap())
        .sum();
    assert_eq!(other_calls, 3, "第 8..10 名模型的调用量必须并入其它");

    // 常量上限本身也受控(防未来把 MAX_GROUPED_MODELS 调成无限)
    assert!(models.len() <= MAX_GROUPED_MODELS + 1);
}

#[test]
fn grouped_payload_uses_explicit_date_or_datetime() {
    let bucket = DAY0 / DAY;
    let cells = vec![cell(bucket, Some("gpt-x"), 2, 20)];
    let day = series_payload_grouped(cells.clone(), &day_range(0, 1), "day");
    let day_point = &day["points"][0];
    assert_eq!(day_point["date"].as_str(), Some("2025-09-06"));
    assert!(
        day_point.get("datetime").is_none(),
        "day 轨不得混入 datetime"
    );

    let hour = series_payload_grouped(
        cells,
        &Range {
            from: Some(DAY0),
            to: Some(DAY0 + 3_600),
            tz: TzRules::fixed(0),
        },
        "hour",
    );
    let hour_point = &hour["points"][0];
    assert_eq!(
        hour_point["datetime"].as_str(),
        Some("2025-09-06T00:00:00+00:00")
    );
    assert!(hour_point.get("date").is_none(), "hour 轨不得混入 date");
}

async fn get(state: &AppState, token: &str, uri: &str) -> (StatusCode, Value) {
    let mut req = Request::builder().method("GET").uri(uri);
    for (k, v) in bearer(token) {
        req = req.header(k.unwrap(), v);
    }
    let resp = build_app(state.clone())
        .oneshot(req.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

/// 播种两条调用事实:一条挂真实模型,一条 `virtual_model_id=NULL`(rollup 0 哨兵)。
async fn seed_grouped_rows(pool: &sqlx::SqlitePool, seed: &Seed) {
    for (rid, vmid, total_tokens) in [
        ("t2-model", Some(seed.virtual_model_id), 24),
        ("t2-other", None, 12),
    ] {
        sqlx::query(
            "INSERT INTO call_logs (request_id,user_id,virtual_model_id,prompt_tokens, \
                 completion_tokens,total_tokens,cached_tokens,quote_micros,list_micros,status, \
                 created_at,record_type,attempt_no,started_at,started_at_source,finished_at) \
             VALUES (?,?,?,?,?,?,?,?,?,?,?,'consumption',0,?,'unknown',?)",
        )
        .bind(rid)
        .bind(&seed.user_id)
        .bind(vmid)
        .bind(total_tokens)
        .bind(0)
        .bind(total_tokens)
        .bind(0)
        .bind(total_tokens)
        .bind(total_tokens)
        .bind(1)
        .bind(DAY0)
        .bind(DAY0)
        .bind(DAY0)
        .execute(pool)
        .await
        .unwrap();
    }
}

async fn grouped_state() -> (AppState, sqlx::SqlitePool, tempfile::TempDir, String, Seed) {
    let (pool, dir) = setup_db().await;
    let seed = seed_full(&pool, "http://127.0.0.1:1", "priority_weight", 1).await;
    seed_grouped_rows(&pool, &seed).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into()).await;
    let token = access_token(&state, &seed.user_id);
    (state, pool, dir, token, seed)
}

#[tokio::test]
async fn http_grouped_series_envelope_is_model_named_and_numeric() {
    let (state, _pool, _dir, token, _seed) = grouped_state().await;
    let uri = format!(
        "/api/v1/usage/timeseries?from={DAY0}&to={}&granularity=day&tz_offset_minutes=0&group_by=model",
        DAY0 + DAY
    );
    let (status, body) = get(&state, &token, &uri).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["object"], "list");
    assert_eq!(body["group_by"], "model");
    assert_eq!(body["granularity"], "day");
    assert_eq!(body["total"].as_i64(), Some(2), "total = 点位行数");

    let models = model_list(&body);
    assert!(
        models.contains(&"my-gpt".to_string()),
        "真实模型名必须在册: {models:?}"
    );
    assert!(
        models.contains(&GROUPED_MODEL_OTHER.to_string()),
        "NULL 归因必须落稳定哨兵: {models:?}"
    );
    for p in body["points"].as_array().unwrap() {
        let model = p["model"].as_str().expect("model 必须是字符串");
        assert!(!model.trim().is_empty(), "不得有空模型名: {p}");
        assert!(p["calls"].is_number(), "calls 必须是数值: {p}");
        assert!(
            p["total_tokens"].is_number(),
            "total_tokens 必须是数值: {p}"
        );
        assert!(p["date"].is_string(), "day 轨必须有 date: {p}");
        assert!(p.get("datetime").is_none(), "day 轨不得混入 datetime: {p}");
    }
    let other = body["points"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["model"] == GROUPED_MODEL_OTHER)
        .expect("哨兵点位必须在场");
    assert_eq!(other["calls"].as_i64(), Some(1));
    assert_eq!(other["total_tokens"].as_i64(), Some(12));

    // hour 粒度:同一出口必须切到 datetime(显式列面)
    let hour_uri = format!(
        "/api/v1/usage/timeseries?from={DAY0}&to={}&granularity=hour&tz_offset_minutes=0&group_by=model",
        DAY0 + 3_600
    );
    let (status, hour) = get(&state, &token, &hour_uri).await;
    assert_eq!(status, StatusCode::OK, "{hour}");
    for p in hour["points"].as_array().unwrap() {
        assert!(p["datetime"].is_string(), "hour 轨必须有 datetime: {p}");
        assert!(p.get("date").is_none(), "hour 轨不得混入 date: {p}");
    }
}

#[tokio::test]
async fn http_grouped_series_rejects_non_model_group_by() {
    let (state, _pool, _dir, token, _seed) = grouped_state().await;
    for uri in [
        "/api/v1/usage/timeseries?group_by=channel&granularity=day",
        "/api/v1/admin/usage/timeseries?group_by=channel&granularity=day",
    ] {
        let (status, body) = get(&state, &token, uri).await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "越集分组不得静默忽略: {uri} {body}"
        );
        assert_eq!(body["error"]["code"], "invalid_usage_group_by", "{body}");
    }
}

#[tokio::test]
async fn admin_timeseries_enforces_bucket_budget() {
    let (state, _pool, _dir, token, _seed) = grouped_state().await;
    // 1501 个 hour 桶 > MAX_SERIES_BUCKETS(1500) ⇒ fail-closed(与用户面同尺)
    let from = 1_700_000_000i64;
    let to = from + 1501 * 3_600;
    let (status, body) = get(
        &state,
        &token,
        &format!("/api/v1/admin/usage/timeseries?from={from}&to={to}&granularity=hour"),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "invalid_usage_range", "{body}");
}
