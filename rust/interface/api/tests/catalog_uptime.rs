//! BROMINE_V1 D3 → **BERKELIUM_V1 D7(第九十四次业主令⑥)改判** —— 日桶 Uptime
//! 随 `/v1/catalog/models` **行内嵌**出行,独立端点 `/v1/catalog/models/uptime` 退役。
//!
//! 判据:
//!  * 行内 `uptime.window_days` = 设置键(缺省 30),`buckets` 数 = 窗口,缺日 `unknown`;
//!  * 状态器阈值与分母扣除走真实 SQL 桶(防「纯函数绿、查询口径分叉」);
//!  * 窗口随设置热生效(`uptime_window_days` 7 → 7 根);
//!  * `view=selectable` 剥离 `uptime`(消费角色不可见可用性面);
//!  * 退役端点返回 404(负控:防旧客户端静默继续依赖第二请求)。

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::Value;
use tower::ServiceExt;

use common::*;
use hermes_router_gateway::build_app;

async fn get(
    state: &hermes_router_gateway::AppState,
    uri: &str,
    token: &str,
) -> (StatusCode, Value) {
    let mut req = Request::builder().method("GET").uri(uri);
    for (k, v) in bearer(token) {
        req = req.header(k.unwrap(), v);
    }
    let resp = build_app(state.clone())
        .oneshot(req.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, value)
}

// UNTRISEPTIUM_V1 令⑭(2026-11-19):短窗细分 —— ≤6h 走**一刻钟桶**(聚合 call_logs
// 明细,3h 缺省窗 = 12 根而非 3 根);小时/日桶判据保留(>6h)。插数据 = 明细行
// (逐行语义与 trg_call_logs_rollup 触发器同源,rollup 行由触发器自行维护)。
// (旧 insert_hour rollup 直插 helper 随本令退役 —— 状态面数据一律走 call_logs 明细。)
async fn insert_quarter(
    pool: &sqlx::SqlitePool,
    vm_id: i64,
    quarter: i64,
    calls: i64,
    success: i64,
) {
    for i in 0..calls {
        let status = if i < success { 1_i64 } else { 0_i64 };
        let ts = quarter * 900 + 30;
        sqlx::query(
            "INSERT INTO call_logs \
             (request_id, user_id, virtual_model_id, channel_id, physical_model_id, \
              quote_micros, list_micros, status, created_at, record_type, attempt_no, \
              started_at, started_at_source, finished_at, settlement_ref) \
             VALUES (?, NULL, ?, NULL, NULL, 0, 0, ?, ?, 'consumption', 0, ?, 'unknown', ?, NULL)",
        )
        .bind(format!("uptime-q{quarter}-{i}"))
        .bind(vm_id)
        .bind(status)
        .bind(ts)
        .bind(ts)
        .bind(ts)
        .execute(pool)
        .await
        .unwrap();
    }
}

fn row_of_catalog(body: &Value, vm_id: i64) -> &Value {
    body["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == vm_id)
        .expect("活跃平台模型必须出现在目录面")
}

#[tokio::test]
async fn catalog_embeds_uptime_series_and_retired_endpoint_404s() {
    let (pool, dir) = setup_db().await;
    let seed = seed_full(&pool, "http://127.0.0.1:1", "priority_weight", 1).await;
    let cur_quarter = hermes_core_data::TimeStamp::now().epoch().div_euclid(900);
    // 本刻钟 30 调用 30 成功 ⇒ healthy；上一刻钟 20 调用 18 成功 ⇒ 90% ⇒ flapping。
    insert_quarter(&pool, seed.virtual_model_id, cur_quarter, 30, 30).await;
    insert_quarter(&pool, seed.virtual_model_id, cur_quarter - 1, 20, 18).await;

    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into()).await;
    let token = access_token(&state, &seed.user_id);

    let (status, body) = get(&state, "/api/v1/catalog/models", &token).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let row = row_of_catalog(&body, seed.virtual_model_id);
    let uptime = &row["uptime"];
    // 令⑭:缺省窗 = catalog_window_hours 3h ⇒ grain=quarter_hour、12 桶、window_days = null
    assert_eq!(uptime["grain"], "quarter_hour", "{uptime}");
    assert_eq!(uptime["window_hours"], 3, "{uptime}");
    assert_eq!(uptime["window_days"], serde_json::Value::Null, "{uptime}");
    let buckets = uptime["buckets"].as_array().unwrap();
    assert_eq!(buckets.len(), 12, "缺省窗口 = 12 枚一刻钟桶");
    assert_eq!(
        buckets.last().unwrap()["state"],
        "healthy",
        "末桶 = 当前刻钟: {uptime}"
    );
    assert_eq!(buckets[buckets.len() - 2]["state"], "flapping");
    assert_eq!(buckets[0]["state"], "unknown", "缺桶必须 unknown");
    assert_eq!(uptime["summary"]["healthy"], 1);
    assert_eq!(uptime["summary"]["flapping"], 1);
    assert_eq!(uptime["summary"]["unknown"], 10);
    assert_eq!(uptime["summary"]["observed"], 2);

    // 退役端点 = 404(负控:客户端不得再依赖第二请求)。
    let (status, _) = get(&state, "/api/v1/catalog/models/uptime", &token).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "独立 uptime 端点应已退役");
}

/// IODINE_V1 D1（令①）续用：窗口可在设置中管理；BERKELIUM D7 起窗口只吃设置键
/// （无逐请求参数），`view=selectable` 剥离 `uptime`。
#[tokio::test]
async fn uptime_window_follows_setting_and_selectable_strips_it() {
    let (pool, dir) = setup_db().await;
    let seed = seed_full(&pool, "http://127.0.0.1:1", "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into()).await;
    let token = access_token(&state, &seed.user_id);

    // 令⑨:目录状态窗管理面 = catalog_window_hours(热生效;uptime_window_days
    // 退役出目录面,模型详情长窗可用性面保留该键)。
    sqlx::query("UPDATE system_settings SET value = '7' WHERE key = 'catalog_window_hours'")
        .execute(&pool)
        .await
        .unwrap();
    // CURIUM D6(CU-13):请求路径吃热路径设置快照(零回源)—— 生产写面 = admin PUT
    // 即时热交换,直改库 = 60s 维护兜底收敛;本测试直改库,须显式触发热交换。
    state.platform.reload_gateway_settings().await;

    let (status, body) = get(&state, "/api/v1/catalog/models", &token).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let row = row_of_catalog(&body, seed.virtual_model_id);
    assert_eq!(row["uptime"]["window_hours"], 7, "{body}");
    assert_eq!(row["uptime"]["grain"], "hour", "{body}");
    assert_eq!(row["uptime"]["buckets"].as_array().unwrap().len(), 7);

    // 消费角色(selectable)= 不感知可用性面:uptime / availability / status 三剥。
    let (status, body) = get(&state, "/api/v1/catalog/models?view=selectable", &token).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let row = row_of_catalog(&body, seed.virtual_model_id);
    assert!(
        row.get("uptime").is_none(),
        "selectable 不应出 uptime: {row}"
    );
    assert!(
        row.get("availability").is_none(),
        "selectable 不应出 availability: {row}"
    );
    assert!(
        row.get("status").is_none(),
        "selectable 不应出 status: {row}"
    );
}

/// WO-154 令①（U1-04）:可用性/延迟口径 = **调用事实**，与记录类型无关。
/// 自有凭证直呼（`record_type='own'`）也是模型调用 ⇒ 必须进目录可用性；
/// 旧形只认 `consumption`，own 调用在目录面结构性不可见（与 summary 口径分裂）。
#[tokio::test]
async fn wo154_uptime_counts_own_calls_as_model_calls() {
    let (pool, _dir) = setup_db().await;
    let vm_id: i64 = sqlx::query_scalar(
        "INSERT INTO virtual_models(name, created_at) VALUES ('wo154-uptime-vm', 1757100000) RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let ts = 1_757_100_000_i64; // 固定时刻（与其它用例同象限）
    for (i, own) in ["other", "own"].iter().enumerate() {
        sqlx::query(
            "INSERT INTO call_logs \
             (request_id, user_id, virtual_model_id, status, created_at, record_type, \
              credential_ownership, attempt_no, started_at, started_at_source, finished_at) \
             VALUES (?, NULL, ?, 1, ?, 'consumption', ?, 0, ?, 'unknown', ?)",
        )
        .bind(format!("wo154-uptime-own-{i}"))
        .bind(vm_id)
        .bind(ts)
        .bind(own)
        .bind(ts)
        .bind(ts)
        .execute(&pool)
        .await
        .unwrap();
    }
    let rows = hermes_router_gateway::db::catalog::uptime_days(&pool, ts - 86_400, ts + 86_400)
        .await
        .unwrap();
    let calls: i64 = rows.iter().map(|r| r.calls).sum();
    assert_eq!(
        calls, 2,
        "own 调用必须计入目录可用性（旧形只认 consumption 会得 1）: {rows:?}"
    );
}
