//! UNQUADTRIENNIUM_V1(WO-151 业主令①②):调用记录**全量统计**口径钉。
//!
//! 令②第一性:只要是调用了模型就算一次调用记录,「调用模型(own)/消费模型/
//! 生产模型」只是性质标注 —— 统计面(缺省方向/趋势/分组/分诊)不得漏 own。
//! 本文件钉四件事:
//! ①用户面统计端点**缺省方向 = all**(summary 三向信封/logs 含 own/daily·
//!   timeseries 明细轨含 own);
//! ②管理端 summary(all) 三向分解补 `called` 腿(对齐用户面 WO-150 T2);
//! ③grouped/grouped_series 的 all 走明细轨全量(不再折算消费、不再漏 own);
//! ④own 调用计入趋势桶(calls/tokens),费用恒零(免费语义不破)。

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::{build_app, db::virtual_models, AppState};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

async fn post(state: &AppState, token: &str, uri: &str, body: Value) -> (StatusCode, Value) {
    let mut req = Request::builder()
        .method("POST")
        .uri(uri)
        .header("content-type", "application/json");
    for (k, v) in bearer(token) {
        req = req.header(k.unwrap(), v);
    }
    let resp = build_app(state.clone())
        .oneshot(req.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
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

fn chat_body(stream: bool) -> Value {
    json!({"model": "my-gpt", "stream": stream,
           "messages": [{"role": "user", "content": "hi"}]})
}

/// 夹具:凭证提交者 = 调用者本人(own 场景;与 mendelevium 同形)。
async fn seed_own_credential(pool: &sqlx::SqlitePool, seed: &Seed) {
    let vm = virtual_models::find_by_name(pool, "my-gpt")
        .await
        .unwrap()
        .unwrap();
    virtual_models::set_multipliers(pool, vm.id, 1_000_000, 500_000)
        .await
        .unwrap();
    let credential_id = hermes_router_gateway::db::channel_credentials::create(
        pool,
        seed.channel_id,
        "own-cred",
        b"placeholder",
        "••••",
    )
    .await
    .unwrap()
    .id;
    let cipher = hermes_router_platform::crypto::credential_secret::encrypt(
        TEST_CHANNEL_SECRET,
        credential_id,
        "mock-key",
    )
    .unwrap();
    let hint = hermes_router_platform::crypto::channel_secret::key_hint("mock-key");
    sqlx::query("UPDATE channel_credentials SET key_cipher = ?, key_hint = ? WHERE id = ?")
        .bind(&cipher)
        .bind(&hint)
        .bind(credential_id)
        .execute(pool)
        .await
        .unwrap();
    ensure_instance(pool, seed.channel_id).await;
    let instance_id: i64 =
        sqlx::query_scalar("SELECT id FROM provider_instances WHERE channel_id = ?")
            .bind(seed.channel_id)
            .fetch_one(pool)
            .await
            .unwrap();
    sqlx::query(
        "INSERT INTO provider_credentials \
         (credential_uid, instance_id, channel_credential_id, submitter_user_id, auth_method, created_at, updated_at) \
         VALUES (?, ?, ?, ?, 'api_key', 0, 0)",
    )
    .bind(hermes_router_gateway::db::provider_credentials::new_credential_uid())
    .bind(instance_id).bind(credential_id).bind(&seed.user_id)
    .execute(pool).await.unwrap();
}

/// own 调用一次(非流式)并等 reporter 落账(腿 = seed 已接的 mock 上游)。
async fn call_once_own(state: &AppState, pool: &sqlx::SqlitePool, seed: &Seed) {
    let token = access_token(state, &seed.user_id);
    seed_own_credential(pool, seed).await;
    let (status, body) = post(state, &token, "/v1/chat/completions", chat_body(false)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    state.business.reporter.flush().await.unwrap();
}

fn sum_calls(body: &Value) -> i64 {
    body["points"]
        .as_array()
        .map(|rows| rows.iter().filter_map(|r| r["calls"].as_i64()).sum())
        .unwrap_or(0)
}

/// 令②①:用户面统计端点缺省方向 = all,own 调用进 summary 三向/明细/趋势/分组。
#[tokio::test]
async fn usage_default_direction_is_all_includes_own() {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let state = build_state(
        pool.clone(),
        test_config(&pool_path(&dir)),
        mock.base_url.clone(),
    )
    .await;
    let token = access_token(&state, &seed.user_id);
    seed_own_credential(&pool, &seed).await;
    let (status, body) = post(&state, &token, "/v1/chat/completions", chat_body(false)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    state.business.reporter.flush().await.unwrap();

    // summary 缺省(不传 direction)= all 三向 + total 信封:own 只进 called/total。
    let (_, summary) = get(&state, &token, "/api/v1/usage/summary").await;
    assert_eq!(
        summary["called"]["calls"], 1,
        "缺省口径必须统计到调用模型(own): {summary}"
    );
    assert_eq!(summary["consumed"]["calls"], 0, "own 不进消费: {summary}");
    assert_eq!(summary["produced"]["calls"], 0, "own 不进生产: {summary}");
    assert_eq!(
        summary["total"]["calls"], 1,
        "total = 调用侧全量(消费+own): {summary}"
    );
    assert_eq!(
        summary["total"]["total_tokens"], summary["called"]["total_tokens"],
        "total 与 called 同值(仅 own 调用): {summary}"
    );

    // 明细缺省 = 全量(own 行在册)。
    let (_, logs) = get(&state, &token, "/api/v1/usage/logs").await;
    assert_eq!(logs["total"], 1, "缺省明细须含 own 调用: {logs}");
    // WO-155 T3:own 行 = consumption + 归属 own(行方向标注 = called)。
    assert_eq!(logs["data"][0]["record_type"], "consumption", "{logs}");
    assert_eq!(logs["data"][0]["direction"], "called", "{logs}");

    // 趋势(日/时)缺省 = 明细轨全量:own 调用进桶。
    let (_, daily) = get(&state, &token, "/api/v1/usage/daily").await;
    assert_eq!(sum_calls(&daily), 1, "daily 缺省须含 own 调用: {daily}");
    let (_, ts) = get(&state, &token, "/api/v1/usage/timeseries?granularity=hour").await;
    assert_eq!(sum_calls(&ts), 1, "timeseries 缺省须含 own 调用: {ts}");

    // 分组(group_by=model,缺省方向)= 明细轨全量:own 计入模型分布。
    let (_, grouped) = get(&state, &token, "/api/v1/usage/summary?group_by=model").await;
    let grouped_calls: i64 = grouped["groups"]
        .as_array()
        .map(|g| g.iter().filter_map(|r| r["calls"].as_i64()).sum())
        .unwrap_or(0);
    assert_eq!(grouped_calls, 1, "group_by 缺省须含 own 调用: {grouped}");
}

/// 令②②:管理端 summary(all) 三向分解含 called(WO-150 只修了用户面)。
#[tokio::test]
async fn admin_usage_summary_all_covers_called() {
    let (pool, dir) = setup_db().await;
    let state = build_state(
        pool.clone(),
        test_config(&pool_path(&dir)),
        "http://127.0.0.1:1".into(),
    )
    .await;
    // 空库首用户 = super_admin(「首用户成管」内置判定);须先于 seed_full。
    let admin = users_seed_admin(&state, &pool).await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    call_once_own(&state, &pool, &seed).await;

    // 显式 all 与缺省(同为 all)都须出三向 + total 信封。
    for qs in ["?direction=all", ""] {
        let (_, summary) = get(&state, &admin, &format!("/api/v1/admin/usage/summary{qs}")).await;
        assert_eq!(
            summary["called"]["calls"], 1,
            "管理端 all 分解须含 called 腿({qs}): {summary}"
        );
        assert_eq!(summary["consumed"]["calls"], 0, "{qs}: {summary}");
        assert_eq!(summary["produced"]["calls"], 0, "{qs}: {summary}");
        assert_eq!(
            summary["total"]["calls"], 1,
            "管理端 total = 调用侧全量({qs}): {summary}"
        );
    }
}

/// 令②③:timeseries group_by=model 的 all 走明细轨(桶×模型含 own)。
#[tokio::test]
async fn timeseries_grouped_by_model_includes_own() {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let state = build_state(
        pool.clone(),
        test_config(&pool_path(&dir)),
        mock.base_url.clone(),
    )
    .await;
    let token = access_token(&state, &seed.user_id);
    seed_own_credential(&pool, &seed).await;
    let (status, body) = post(&state, &token, "/v1/chat/completions", chat_body(false)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    state.business.reporter.flush().await.unwrap();

    let (_, ts) = get(
        &state,
        &token,
        "/api/v1/usage/timeseries?group_by=model&granularity=day",
    )
    .await;
    let cell_calls = sum_calls(&ts);
    assert!(cell_calls >= 1, "分组趋势须含 own 调用桶: {ts}");
}

/// 管理端管理员夹具(与 tests/admin.rs setup_admin 同形:首个注册用户持 JWT)。
async fn users_seed_admin(state: &AppState, pool: &sqlx::SqlitePool) -> String {
    let user =
        hermes_router_gateway::db::users::register_auto(pool, "root", Some("root@x.com"), "hash")
            .await
            .unwrap();
    access_token(state, &user.id)
}
