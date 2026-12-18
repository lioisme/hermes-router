//! UNBIOCTIUM_V1 批5(令⑦⑧⑩)集成判据(真实库 + 真实路由装配)。
//! 令⑦:`GET /admin/model-sync/status` 统一形状(价格三源 + 目录源 models_dev +
//! 自动同步四键 + recent_runs)、未知任务 404、旧 price-sync 路由退役 404。
//! 令⑧:`GET /admin/usage/speed` 统计口径随筛选器(user_id/username/virtual_model
//! 维 + from/to 窗),未知模型 404。
//! 令⑩:实例凭据冷却人工解除端点(200/404)。
//! 另:settings auto_sync 四键 PUT 往返 + 间隔越界 400 `invalid_setting_range`。

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::{build_app, db, AppState};
use http_body_util::BodyExt;
use serde_json::Value;
use sqlx::SqlitePool;
use tower::ServiceExt;

/// 通用请求(可选 JSON 体;响应体解析为 Value,非 JSON 归 Null)。
async fn request_json(
    state: &AppState,
    method: &str,
    uri: &str,
    token: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    for (k, v) in bearer(token) {
        builder = builder.header(k.unwrap(), v);
    }
    if body.is_some() {
        builder = builder.header(axum::http::header::CONTENT_TYPE, "application/json");
    }
    let body = body
        .map(|v| Body::from(serde_json::to_vec(&v).unwrap()))
        .unwrap_or_else(Body::empty);
    let resp = build_app(state.clone())
        .oneshot(builder.body(body).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

/// 播种速度样本(经真实插入路径,rollup 触发器随行):
/// A1(合格)/ A2(无首字,不合格)/ B1(合格,他人)/ C1(合格,10 天前 = 缺省窗外)。
async fn seed_speed_rows(pool: &SqlitePool, user_a: &str, user_b: &str, vm1: i64, vm2: i64) {
    let now = db::now_epoch().epoch();
    let rows = [
        ("unb-speed-a1", user_a, vm1, Some(100), 1_000, 200, 0, 3_600),
        ("unb-speed-a2", user_a, vm2, None, 1_000, 200, 0, 3_600),
        ("unb-speed-b1", user_b, vm1, Some(200), 2_000, 300, 0, 7_200),
        (
            "unb-speed-c1",
            user_a,
            vm1,
            Some(150),
            1_500,
            250,
            0,
            10 * 86_400,
        ),
    ];
    for (rid, uid, vm, ttft, latency, completion, estimated, age) in rows {
        sqlx::query(
            "INSERT INTO call_logs (request_id, user_id, virtual_model_id, channel_id, \
             physical_model_id, prompt_tokens, completion_tokens, total_tokens, cached_tokens, \
             quote_micros, list_micros, status, created_at, record_type, attempt_no, started_at, \
             started_at_source, finished_at, settlement_ref, ttft_ms, latency_ms, usage_estimated) \
             VALUES (?, ?, ?, NULL, NULL, 10, ?, ?, 0, 1000, 1000, 1, ?, 'consumption', 0, ?, \
             'unknown', ?, NULL, ?, ?, ?)",
        )
        .bind(rid)
        .bind(uid)
        .bind(vm)
        .bind(completion)
        .bind(completion)
        .bind(now - age)
        .bind(now - age)
        .bind(now - age + 5)
        .bind(ttft)
        .bind(latency)
        .bind(estimated)
        .execute(pool)
        .await
        .unwrap();
    }
}

/// 令⑦:统一同步器状态形状 + 未知任务 404 + 旧 price-sync 路由退役。
#[tokio::test]
async fn model_sync_status_shape_and_retired_routes() {
    let (pool, dir) = setup_db().await;
    let seed = seed_full(&pool, "http://127.0.0.1:1", "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into()).await;
    // seed_full 的首用户 = 初始管理员
    let token = access_token(&state, &seed.user_id);

    let (status, body) = request_json(
        &state,
        "GET",
        "/api/v1/admin/model-sync/status",
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let ids: Vec<&str> = body["price"]["sources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["models_dev"], "价格单源 models.dev 在位:{ids:?}");
    assert!(
        body["catalog"]["sources"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["kind"] == "models_dev"),
        "目录源 models_dev 在位"
    );
    for key in [
        "price_enabled",
        "price_interval_hours",
        "catalog_enabled",
        "catalog_interval_hours",
    ] {
        assert!(!body["auto_sync"][key].is_null(), "auto_sync.{key} 在位");
    }
    assert!(body["recent_runs"].is_array());

    // 旧路由退役(令⑦:price-sync 专面并入统一同步器)
    let (status, _) = request_json(
        &state,
        "GET",
        "/api/v1/admin/price-sync/status",
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    // 未知任务 404
    let (status, _) = request_json(
        &state,
        "POST",
        "/api/v1/admin/model-sync/nope/run",
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// GET /admin/usage/speed 的 exact.samples 读数(断言 200)。
async fn speed_samples(state: &AppState, token: &str, uri: &str) -> i64 {
    let (status, body) = request_json(state, "GET", uri, token, None).await;
    assert_eq!(status, StatusCode::OK, "{uri}");
    body["exact"]["samples"].as_i64().unwrap()
}

/// 令⑧:速度口径随筛选器(用户/用户名/模型维 + 显式时间窗)。
#[tokio::test]
async fn usage_speed_follows_filters() {
    let (pool, dir) = setup_db().await;
    let seed = seed_full(&pool, "http://127.0.0.1:1", "priority_weight", 1).await;
    let bob = db::users::register_auto(&pool, "bob", None, "hash")
        .await
        .unwrap();
    let vm2 = db::virtual_models::create(&pool, "vm-b", "", 1_000, 2_000, 0, "normal", true)
        .await
        .unwrap();
    seed_speed_rows(&pool, &seed.user_id, &bob.id, seed.virtual_model_id, vm2.id).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into()).await;
    let token = access_token(&state, &seed.user_id);

    // 缺省(无筛选)= 近 7 天窗:A1 + B1 合格(C1 在 10 天前窗外;A2 无首字)
    assert_eq!(
        speed_samples(&state, &token, "/api/v1/admin/usage/speed").await,
        2
    );
    // 用户维:只算 A 的合格行(A1;C1 窗外)
    assert_eq!(
        speed_samples(
            &state,
            &token,
            &format!("/api/v1/admin/usage/speed?user_id={}", seed.user_id)
        )
        .await,
        1
    );
    // 用户名模糊维(与 summary 同尺):bob → B1
    assert_eq!(
        speed_samples(&state, &token, "/api/v1/admin/usage/speed?username=bob").await,
        1
    );
    // 模型维:vm1 → A1 + B1
    assert_eq!(
        speed_samples(
            &state,
            &token,
            "/api/v1/admin/usage/speed?virtual_model=my-gpt"
        )
        .await,
        2
    );
    // 显式时间窗覆盖缺省:C1(10 天前)入窗 → 3
    let now = db::now_epoch().epoch();
    let from = now - 11 * 86_400;
    let to = now + 3_600;
    assert_eq!(
        speed_samples(
            &state,
            &token,
            &format!("/api/v1/admin/usage/speed?from={from}&to={to}")
        )
        .await,
        3
    );
    // 未知模型名 404(管理端全局解析)
    let (status, _) = request_json(
        &state,
        "GET",
        "/api/v1/admin/usage/speed?virtual_model=nope",
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// 令⑩:实例凭据冷却人工解除端点(存在 200 / 未知 404)。
#[tokio::test]
async fn instance_cooldown_reset_endpoint() {
    let (pool, dir) = setup_db().await;
    let seed = seed_full(&pool, "http://127.0.0.1:1", "priority_weight", 1).await;
    ensure_instance(&pool, seed.channel_id).await;
    let uid: String =
        sqlx::query_scalar("SELECT instance_uid FROM provider_instances WHERE channel_id = ?")
            .bind(seed.channel_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into()).await;
    let token = access_token(&state, &seed.user_id);

    let (status, body) = request_json(
        &state,
        "POST",
        &format!("/api/v1/admin/provider-instances/{uid}/cooldowns/reset"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["reset"], true);

    let (status, _) = request_json(
        &state,
        "POST",
        "/api/v1/admin/provider-instances/pi_nope/cooldowns/reset",
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// 令⑦:settings auto_sync 四键 PUT 往返 + 间隔越界 400(域 = GATEWAY_NUMERIC_BOUNDS)。
#[tokio::test]
async fn settings_auto_sync_patch_roundtrip_and_bounds() {
    let (pool, dir) = setup_db().await;
    let seed = seed_full(&pool, "http://127.0.0.1:1", "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into()).await;
    let token = access_token(&state, &seed.user_id);

    // 往返:两轨开关 + 目录间隔落库
    let (status, _) = request_json(
        &state,
        "PATCH",
        "/api/v1/admin/settings",
        &token,
        Some(serde_json::json!({
            "price_auto_sync_enabled": true,
            "catalog_auto_sync_enabled": true,
            "catalog_sync_interval_hours": 12,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, body) = request_json(&state, "GET", "/api/v1/admin/settings", &token, None).await;
    assert_eq!(body["settings"]["price_auto_sync_enabled"], true);
    assert_eq!(body["settings"]["catalog_auto_sync_enabled"], true);
    assert_eq!(body["settings"]["catalog_sync_interval_hours"], 12);
    assert_eq!(
        body["settings"]["price_sync_interval_hours"], 6,
        "未改键保留缺省"
    );

    // 越界:价格间隔域 1..=168 / 目录间隔域 1..=720
    for (key, v) in [
        ("price_sync_interval_hours", 999),
        ("catalog_sync_interval_hours", 0),
    ] {
        let mut payload = serde_json::Map::new();
        payload.insert(key.to_string(), serde_json::json!(v));
        let (status, body) = request_json(
            &state,
            "PATCH",
            "/api/v1/admin/settings",
            &token,
            Some(Value::Object(payload)),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{key}={v} 应越界拒收");
        assert_eq!(body["error"]["code"], "invalid_setting_range");
    }
}
