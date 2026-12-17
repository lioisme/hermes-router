//! U3-1/U3-2: aggregate model capacity and request-scoped routing reads.
mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::{build_app, db, AppState};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

async fn request(
    state: &AppState,
    token: &str,
    method: &str,
    path: &str,
    body: Value,
) -> (StatusCode, Value) {
    let response = build_app(state.clone())
        .oneshot(
            Request::builder()
                .method(method)
                .uri(path)
                .header("authorization", format!("Bearer {token}"))
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap())
}

async fn config(pool: &sqlx::SqlitePool, channel: i64, value: Value) {
    sqlx::query("UPDATE provider_instances SET config = ? WHERE channel_id = ?")
        .bind(value.to_string())
        .bind(channel)
        .execute(pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn aggregate_deduplicates_caps_and_distinguishes_empty_from_unusable_pools() {
    let (pool, dir) = setup_db().await;
    let seed = seed_full(&pool, "http://capacity.example", "priority_weight", 2).await;
    let vm = seed.virtual_model_id;
    let channel = seed.channel_id;
    config(&pool, channel, json!({"max_concurrency_per_credential": 3})).await;
    assert_eq!(
        db::route_targets::model_capacity_limit(&pool, vm)
            .await
            .unwrap(),
        0,
        "empty pool permits anonymous unlimited calls"
    );
    config(
        &pool,
        channel,
        json!({"max_concurrency": 5, "max_concurrency_per_credential": 3}),
    )
    .await;
    assert_eq!(
        db::route_targets::model_capacity_limit(&pool, vm)
            .await
            .unwrap(),
        5
    );
    let first = db::channel_credentials::create(&pool, channel, "first", b"unused", "0001")
        .await
        .unwrap();
    let second = db::channel_credentials::create(&pool, channel, "second", b"unused", "0002")
        .await
        .unwrap();
    assert_eq!(
        db::route_targets::model_capacity_limit(&pool, vm)
            .await
            .unwrap(),
        5,
        "instance caps six credential slots across duplicate channel mappings"
    );
    config(&pool, channel, json!({"max_concurrency_per_credential": 3})).await;
    assert_eq!(
        db::route_targets::model_capacity_limit(&pool, vm)
            .await
            .unwrap(),
        6,
        "two physical models must not double-count their shared credentials"
    );
    sqlx::query("UPDATE channel_credentials SET expires_at = ? WHERE id = ?")
        .bind(db::now_epoch().epoch())
        .bind(second.id)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        db::route_targets::model_capacity_limit(&pool, vm)
            .await
            .unwrap(),
        3
    );
    sqlx::query("UPDATE channel_credentials SET is_active = 0 WHERE id = ?")
        .bind(first.id)
        .execute(&pool)
        .await
        .unwrap();
    let other_pm = add_leg(&pool, vm, "http://other.example", 2).await;
    let other_channel = db::physical_models::find_by_id(&pool, other_pm)
        .await
        .unwrap()
        .unwrap()
        .channel_id;
    config(&pool, other_channel, json!({"max_concurrency": 7})).await;
    assert_eq!(
        db::route_targets::model_capacity_limit(&pool, vm)
            .await
            .unwrap(),
        7,
        "unusable pool contributes zero rather than making the aggregate unlimited"
    );
    sqlx::query("UPDATE channel_credentials SET is_active = 1 WHERE id = ?")
        .bind(first.id)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        db::route_targets::model_capacity_limit(&pool, vm)
            .await
            .unwrap(),
        10
    );
    for sql in [
        "UPDATE virtual_model_routes SET is_active = 0 WHERE physical_model_id = ?",
        "UPDATE physical_models SET is_active = 0 WHERE id = ?",
    ] {
        sqlx::query(sql)
            .bind(other_pm)
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(
            db::route_targets::model_capacity_limit(&pool, vm)
                .await
                .unwrap(),
            3
        );
        sqlx::query("UPDATE virtual_model_routes SET is_active = 1 WHERE physical_model_id = ?")
            .bind(other_pm)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("UPDATE physical_models SET is_active = 1 WHERE id = ?")
            .bind(other_pm)
            .execute(&pool)
            .await
            .unwrap();
    }
    sqlx::query("UPDATE channels SET is_active = 0 WHERE id = ?")
        .bind(other_channel)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        db::route_targets::model_capacity_limit(&pool, vm)
            .await
            .unwrap(),
        3
    );
    config(&pool, channel, json!({})).await;
    assert_eq!(
        db::route_targets::model_capacity_limit(&pool, vm)
            .await
            .unwrap(),
        0,
        "a live unlimited credential makes its uncapped instance unlimited"
    );
    config(&pool, channel, json!({"max_concurrency": "bad"})).await;
    assert!(db::route_targets::model_capacity_limit(&pool, vm)
        .await
        .is_err());
    config(&pool, channel, json!({"max_concurrency_per_credential": 3})).await;

    let state = build_state(pool.clone(), test_config(&pool_path(&dir)), String::new()).await;
    let token = access_token(&state, &seed.user_id);
    let (status, body) = request(
        &state,
        &token,
        "GET",
        &format!("/api/v1/admin/virtual-models/{vm}"),
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["virtual_model"]["capacity_limit"], 3);
    assert_eq!(
        db::route_targets::model_capacity_limit(&pool, -1)
            .await
            .unwrap(),
        0
    );
}

#[tokio::test]
async fn routing_snapshot_retains_order_inactive_rows_and_provider_owned_attribution() {
    let (pool, _dir) = setup_db().await;
    let seed = seed_full(&pool, "http://capacity.example", "priority_weight", 2).await;
    let channel = seed.channel_id;
    let late = db::channel_endpoints::create(&pool, channel, "http://late.example", 200, true)
        .await
        .unwrap();
    let early = db::channel_endpoints::create(&pool, channel, "http://early.example", 0, false)
        .await
        .unwrap();
    let instance: i64 =
        sqlx::query_scalar("SELECT id FROM provider_instances WHERE channel_id = ?")
            .bind(channel)
            .fetch_one(&pool)
            .await
            .unwrap();
    let mut ids = Vec::new();
    for index in 0..3 {
        let credential =
            db::channel_credentials::create(&pool, channel, "snapshot", b"unused", "1234")
                .await
                .unwrap();
        ids.push(credential.id);
        sqlx::query("UPDATE channel_credentials SET account_key = ?, is_active = 0 WHERE id = ?")
            .bind(format!("account-{index}"))
            .bind(credential.id)
            .execute(&pool)
            .await
            .unwrap();
        // UNQUADUNIUM_V1 令⑭:凭据一律归属真实用户(不再有 is_platform 维度)
        sqlx::query("INSERT INTO provider_credentials (credential_uid, instance_id, channel_credential_id, submitter_user_id, auth_method, created_at, updated_at) VALUES (?, ?, ?, ?, 'api_key', ?, ?)")
            .bind(format!("cred-snapshot-{index}")).bind(instance).bind(credential.id).bind(&seed.user_id).bind(db::now_epoch()).bind(db::now_epoch()).execute(&pool).await.unwrap();
    }
    let targets = db::route_targets::invocation_targets(&pool, seed.virtual_model_id)
        .await
        .unwrap();
    assert_eq!(targets.models.len(), 2);
    assert_eq!(targets.channels.len(), 1);
    assert_eq!(targets.instances[&channel].id, instance);
    let endpoints = &targets.endpoints[&channel];
    assert_eq!(endpoints.first().unwrap().id, early.id);
    assert_eq!(endpoints.last().unwrap().id, late.id);
    assert!(!endpoints[0].is_active());
    assert_eq!(
        targets.credentials[&channel]
            .iter()
            .map(|row| row.id)
            .collect::<Vec<_>>(),
        ids
    );
    assert_eq!(targets.submitters.get(&ids[0]), Some(&seed.user_id));
    assert_eq!(
        targets.submitters.len(),
        3,
        "every credential is owned by a real user and credits that user"
    );
    assert_eq!(
        targets.account_keys.len(),
        3,
        "account attribution follows the credential owner"
    );
    assert!(targets.account_keys.contains_key(&ids[2]));
    assert!(
        db::route_targets::invocation_targets_for_channels(&pool, &[])
            .await
            .unwrap()
            .channels
            .is_empty()
    );
}

#[tokio::test]
async fn aggregate_excludes_all_disabled_endpoint_pools_but_keeps_empty_pool_fallback() {
    let (pool, _dir) = setup_db().await;
    let seed = seed_full(&pool, "http://capacity.example", "priority_weight", 2).await;
    let vm = seed.virtual_model_id;
    let other_pm = add_leg(&pool, vm, "http://other.example", 2).await;
    let other_channel = db::physical_models::find_by_id(&pool, other_pm)
        .await
        .unwrap()
        .unwrap()
        .channel_id;
    config(&pool, other_channel, json!({"max_concurrency": 7})).await;
    sqlx::query("UPDATE channel_endpoints SET is_active = 0 WHERE channel_id = ?")
        .bind(seed.channel_id)
        .execute(&pool)
        .await
        .unwrap();
    let targets = db::route_targets::invocation_targets(&pool, vm)
        .await
        .unwrap();
    assert!(targets.endpoints[&seed.channel_id]
        .iter()
        .all(|endpoint| !endpoint.is_active()));
    assert_eq!(
        targets.capacity_limit().unwrap(),
        7,
        "disabled unlimited endpoint pool must not inflate the live finite capacity"
    );
    assert_eq!(
        db::route_targets::model_capacity_limit(&pool, vm)
            .await
            .unwrap(),
        7
    );
    db::channel_endpoints::create(&pool, seed.channel_id, "http://enabled.example", 0, true)
        .await
        .unwrap();
    assert_eq!(
        db::route_targets::model_capacity_limit(&pool, vm)
            .await
            .unwrap(),
        0,
        "one live endpoint restores the unlimited instance"
    );
    sqlx::query("DELETE FROM channel_endpoints WHERE channel_id = ?")
        .bind(seed.channel_id)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        db::route_targets::model_capacity_limit(&pool, vm)
            .await
            .unwrap(),
        0,
        "truly empty endpoint pool preserves driver fallback behavior"
    );
}

#[tokio::test]
async fn queue_settings_read_write_ranges_and_rejection_preserve_both_values() {
    let (pool, dir) = setup_db().await;
    let user = db::users::register_auto(&pool, "capacity-admin", None, "hash")
        .await
        .unwrap();
    let state = build_state(pool.clone(), test_config(&pool_path(&dir)), String::new()).await;
    let token = access_token(&state, &user.id);
    let (status, body) =
        request(&state, &token, "GET", "/api/v1/admin/settings", Value::Null).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["settings"]["capacity_queue_wait_ms"], 30000);
    assert_eq!(body["settings"]["capacity_queue_max_waiters"], 1024);
    for (wait, max) in [(0, 1), (600000, 100000)] {
        let (status, body) = request(
            &state,
            &token,
            "PATCH",
            "/api/v1/admin/settings",
            json!({"capacity_queue_wait_ms": wait, "capacity_queue_max_waiters": max}),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["settings"]["capacity_queue_wait_ms"], wait);
        assert_eq!(body["settings"]["capacity_queue_max_waiters"], max);
    }
    for patch in [
        json!({"capacity_queue_wait_ms": -1}),
        json!({"capacity_queue_wait_ms": 600001}),
        json!({"capacity_queue_wait_ms": 1, "capacity_queue_max_waiters": 0}),
        json!({"capacity_queue_wait_ms": 1, "capacity_queue_max_waiters": 100001}),
    ] {
        let (status, body) =
            request(&state, &token, "PATCH", "/api/v1/admin/settings", patch).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(body["error"]["code"], "invalid_setting_range");
        let (_, body) = request(&state, &token, "GET", "/api/v1/admin/settings", Value::Null).await;
        assert_eq!(body["settings"]["capacity_queue_wait_ms"], 600000);
        assert_eq!(body["settings"]["capacity_queue_max_waiters"], 100000);
    }
}
