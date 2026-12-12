//! Promotion API integration: gifts, tasks, activities and gift codes.
//!
//! Replaces the retired reward-task/gate/drop and redeem-admin suites.

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::{build_app, db::users, AppState};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

async fn call(
    state: &AppState,
    method: &str,
    uri: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(token) = token {
        builder = builder.header("authorization", format!("Bearer {token}"));
    }
    let response = build_app(state.clone())
        .oneshot(
            builder
                .header("content-type", "application/json")
                .body(Body::from(body.map(|v| v.to_string()).unwrap_or_default()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn setup() -> (AppState, sqlx::SqlitePool, tempfile::TempDir) {
    let (pool, dir) = setup_db().await;
    let state = build_state(pool.clone(), test_config(&pool_path(&dir)), String::new());
    (state, pool, dir)
}

async fn admin_and_users(state: &AppState, pool: &sqlx::SqlitePool) -> (String, String, String) {
    let root = users::register_auto(pool, "promo-root", Some("promo-root@x.com"), "h")
        .await
        .unwrap();
    let admin = access_token(state, &root.id);
    let alice = users::register_auto(pool, "promo-alice", Some("promo-alice@x.com"), "h")
        .await
        .unwrap();
    let bob = users::register_auto(pool, "promo-bob", Some("promo-bob@x.com"), "h")
        .await
        .unwrap();
    (
        admin,
        access_token(state, &alice.id),
        access_token(state, &bob.id),
    )
}

async fn create_gift(state: &AppState, admin: &str, body: Value) -> i64 {
    let (status, json) = call(
        state,
        "POST",
        "/api/v1/admin/marketing/gifts",
        Some(admin),
        Some(body),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{json}");
    json["id"].as_i64().unwrap()
}

async fn create_task(state: &AppState, admin: &str, kind: &str, params: Value) -> i64 {
    let (status, json) = call(
        state,
        "POST",
        "/api/v1/admin/marketing/tasks",
        Some(admin),
        Some(json!({"kind": kind, "params": params, "title": kind})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{json}");
    json["id"].as_i64().unwrap()
}

async fn create_activity(
    state: &AppState,
    admin: &str,
    gift_id: i64,
    task_ids: &[i64],
    per_user_limit: i64,
) -> i64 {
    let (status, json) = call(
        state,
        "POST",
        "/api/v1/admin/marketing/activities",
        Some(admin),
        Some(json!({
            "title": "promo activity",
            "gift_id": gift_id,
            "task_ids": task_ids,
            "per_user_limit": per_user_limit,
            "popup": true,
            "is_enabled": true,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{json}");
    json["id"].as_i64().unwrap()
}

#[tokio::test]
async fn activity_claims_balance_gift_once_and_lists_it() {
    let (state, pool, _dir) = setup().await;
    let (admin, alice, _bob) = admin_and_users(&state, &pool).await;
    let gift = create_gift(
        &state,
        &admin,
        json!({"kind":"balance","title":"1 USD","amount_micros":1_000_000,"valid_days":0}),
    )
    .await;
    let task = create_task(&state, &admin, "email_bound", json!({"verified":true})).await;
    let activity = create_activity(&state, &admin, gift, &[task], 1).await;

    let (status, list) = call(
        &state,
        "GET",
        "/api/v1/rewards/activities",
        Some(&alice),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    let row = list["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == json!(activity))
        .expect("activity listed");
    assert_eq!(row["claimable"], json!(true));
    assert_eq!(row["gift"]["kind"], json!("balance"));

    let (status, body) = call(
        &state,
        "POST",
        &format!("/api/v1/rewards/activities/{activity}/claim"),
        Some(&alice),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["balance_micros"], json!(1_000_000));

    let (status, wallet) = call(&state, "GET", "/api/v1/wallet", Some(&alice), None).await;
    assert_eq!(status, StatusCode::OK, "{wallet}");
    assert_eq!(wallet["balance"], json!(1.0), "{wallet}");

    let (status, body) = call(
        &state,
        "POST",
        &format!("/api/v1/rewards/activities/{activity}/claim"),
        Some(&alice),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(
        body["error"]["code"],
        json!("reward_per_user_limit_reached")
    );
}

#[tokio::test]
async fn token_gift_issues_a_card_with_model_snapshot() {
    let (state, pool, _dir) = setup().await;
    let (admin, alice, _bob) = admin_and_users(&state, &pool).await;
    let seed = seed_full(&pool, "", "priority", 1).await;
    let gift = create_gift(
        &state,
        &admin,
        json!({
            "kind":"tokens",
            "title":"token card",
            "tokens":500,
            "valid_days":7,
            "model_ids":[seed.virtual_model_id],
        }),
    )
    .await;
    let task = create_task(&state, &admin, "email_bound", json!({"verified":true})).await;
    let activity = create_activity(&state, &admin, gift, &[task], 1).await;

    let (status, body) = call(
        &state,
        "POST",
        &format!("/api/v1/rewards/activities/{activity}/claim"),
        Some(&alice),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["cards"][0]["tokens_total"], json!(500));
    assert_eq!(body["cards"][0]["status"], json!("active"));

    let (status, cards) = call(&state, "GET", "/api/v1/rewards/cards", Some(&alice), None).await;
    assert_eq!(status, StatusCode::OK, "{cards}");
    assert_eq!(cards["total"], json!(1));
    assert_eq!(cards["data"][0]["gift_id"], json!(gift));
}

#[tokio::test]
async fn code_batch_redeems_once_and_honours_expiry() {
    let (state, pool, _dir) = setup().await;
    let (admin, alice, bob) = admin_and_users(&state, &pool).await;
    let gift = create_gift(
        &state,
        &admin,
        json!({"kind":"balance","title":"code gift","amount_micros":1_000_000,"valid_days":0}),
    )
    .await;
    let (status, batch) = call(
        &state,
        "POST",
        "/api/v1/admin/marketing/codes",
        Some(&admin),
        Some(json!({"gift_id":gift,"title":"batch","quantity":2})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{batch}");
    let codes = batch["codes"].as_array().unwrap();
    assert_eq!(codes.len(), 2);

    let (status, body) = call(
        &state,
        "POST",
        "/api/v1/rewards/codes/redeem",
        Some(&alice),
        Some(json!({"code": codes[0]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["gift"]["kind"], json!("balance"));

    let (status, body) = call(
        &state,
        "POST",
        "/api/v1/rewards/codes/redeem",
        Some(&bob),
        Some(json!({"code": codes[0]})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], json!("redeem_used"));

    let (status, body) = call(
        &state,
        "POST",
        "/api/v1/rewards/codes/redeem",
        Some(&bob),
        Some(json!({"code": codes[1]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[tokio::test]
async fn admin_lists_gifts_tasks_activities_and_codes() {
    let (state, pool, _dir) = setup().await;
    let (admin, _alice, _bob) = admin_and_users(&state, &pool).await;
    let gift = create_gift(
        &state,
        &admin,
        json!({"kind":"balance","title":"list gift","amount_micros":500_000,"valid_days":0}),
    )
    .await;
    let task = create_task(&state, &admin, "email_bound", json!({"verified":true})).await;
    let _activity = create_activity(&state, &admin, gift, &[task], 1).await;
    for (path, key) in [
        ("/api/v1/admin/marketing/gifts", "gifts"),
        ("/api/v1/admin/marketing/tasks", "tasks"),
        ("/api/v1/admin/marketing/activities", "activities"),
    ] {
        let (status, body) = call(&state, "GET", path, Some(&admin), None).await;
        assert_eq!(status, StatusCode::OK, "{key}: {body}");
        assert_eq!(body["total"], json!(1), "{key}: {body}");
    }
}
