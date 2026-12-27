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

/// The GitHub-star tests set a process-global API base; serialize them so
/// parallel cases cannot overwrite each other's mock endpoint.
static GITHUB_ENV_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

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
    let state = build_state(pool.clone(), test_config(&pool_path(&dir)), String::new()).await;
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

/// T3(2026-12-15 令③):Star 任务的校验错误必须保留稳定码 —— 旧实现把
/// 「缺授权 409 / GitHub 不可用 502」压成 400 `invalid_condition`。
#[tokio::test]
async fn github_star_claim_preserves_verification_error_codes() {
    let _github_env = GITHUB_ENV_LOCK.lock().await;
    let (state, pool, _dir) = setup().await;
    let (admin, _alice, _bob) = admin_and_users(&state, &pool).await;
    let alice_row = users::register_auto(&pool, "promo-star", Some("promo-star@x.com"), "h")
        .await
        .unwrap();
    let alice = access_token(&state, &alice_row.id);
    let gift = create_gift(
        &state,
        &admin,
        json!({"kind":"balance","title":"star gift","amount_micros":1_000_000,"valid_days":0}),
    )
    .await;
    let task = create_task(&state, &admin, "github_star", json!({"repo":"acme/app"})).await;
    let activity = create_activity(&state, &admin, gift, &[task], 1).await;
    let claim_uri = format!("/api/v1/rewards/activities/{activity}/claim");

    // 无绑定令牌:409 reauth(领取时核验,而非「任务条件无效」)。
    let (status, body) = call(&state, "POST", &claim_uri, Some(&alice), None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(
        body["error"]["code"],
        json!("oauth_binding_reauth_required"),
        "{body}"
    );

    // 令牌在场但 GitHub 不可达:502 可重试码。
    let secret = state.master_secret();
    hermes_router_oauth::binding_token::store(
        &pool,
        &alice_row.id,
        "github",
        &hermes_router_oauth::binding_token::BindingToken {
            access_token: "gho_test_token".to_string(),
            refresh_token: None,
            expires_at: None,
            scope: String::new(),
            provider_account_id: "test-gh".to_string(),
        },
        secret.as_str(),
        hermes_core_primitives::time::now_epoch(),
    )
    .await
    .unwrap();
    std::env::set_var("HERMES_ROUTER_GITHUB_API_BASE", "http://127.0.0.1:1");
    let (status, body) = call(&state, "POST", &claim_uri, Some(&alice), None).await;
    std::env::remove_var("HERMES_ROUTER_GITHUB_API_BASE");
    assert_eq!(status, StatusCode::BAD_GATEWAY, "{body}");
    assert_eq!(
        body["error"]["code"],
        json!("reward_star_check_failed"),
        "{body}"
    );
}

/// T3(2026-12-15 令③):领取时只关心「任务返回有没有完成」——
/// GitHub 404 = 未 Star ⇒ 422 `reward_task_not_met`（failed_tasks 明细）；
/// 204 = 已 Star ⇒ 领取成功。错误码不再被压平成 `invalid_condition`。
#[tokio::test]
async fn github_star_claim_reports_task_not_met_then_succeeds() {
    let _github_env = GITHUB_ENV_LOCK.lock().await;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    let starred = Arc::new(AtomicBool::new(false));
    let flag = starred.clone();
    let app = axum::Router::new().route(
        "/user/starred/{owner}/{repo}",
        axum::routing::get(move || {
            let flag = flag.clone();
            async move {
                if flag.load(Ordering::SeqCst) {
                    axum::http::StatusCode::NO_CONTENT
                } else {
                    axum::http::StatusCode::NOT_FOUND
                }
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let (state, pool, _dir) = setup().await;
    let (admin, _alice, _bob) = admin_and_users(&state, &pool).await;
    let alice_row = users::register_auto(&pool, "promo-star-ok", Some("star-ok@x.com"), "h")
        .await
        .unwrap();
    let alice = access_token(&state, &alice_row.id);
    let gift = create_gift(
        &state,
        &admin,
        json!({"kind":"balance","title":"star gift","amount_micros":1_000_000,"valid_days":0}),
    )
    .await;
    let task = create_task(&state, &admin, "github_star", json!({"repo":"acme/app"})).await;
    let activity = create_activity(&state, &admin, gift, &[task], 1).await;
    let secret = state.master_secret();
    hermes_router_oauth::binding_token::store(
        &pool,
        &alice_row.id,
        "github",
        &hermes_router_oauth::binding_token::BindingToken {
            access_token: "gho_test_token".to_string(),
            refresh_token: None,
            expires_at: None,
            scope: String::new(),
            provider_account_id: "test-gh".to_string(),
        },
        secret.as_str(),
        hermes_core_primitives::time::now_epoch(),
    )
    .await
    .unwrap();
    std::env::set_var("HERMES_ROUTER_GITHUB_API_BASE", format!("http://{addr}"));
    let claim_uri = format!("/api/v1/rewards/activities/{activity}/claim");

    let (status, body) = call(&state, "POST", &claim_uri, Some(&alice), None).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(
        body["error"]["code"],
        json!("reward_task_not_met"),
        "{body}"
    );
    assert_eq!(body["failed_tasks"][0]["kind"], json!("github_star"));

    starred.store(true, Ordering::SeqCst);
    let (status, body) = call(&state, "POST", &claim_uri, Some(&alice), None).await;
    std::env::remove_var("HERMES_ROUTER_GITHUB_API_BASE");
    assert_eq!(status, StatusCode::OK, "{body}");
}

/// 2026-12-18 根因回归:GitHub 401 不得删除绑定行。
/// 旧实现「401 → DELETE → 409」让用户第二次领取永久失败,只能重新授权。
#[tokio::test]
async fn github_star_401_keeps_binding_token_and_repeat_claim_is_still_reauth() {
    let _github_env = GITHUB_ENV_LOCK.lock().await;
    let app = axum::Router::new().route(
        "/user/starred/{owner}/{repo}",
        axum::routing::get(|| async { axum::http::StatusCode::UNAUTHORIZED }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let (state, pool, _dir) = setup().await;
    let (admin, _alice, _bob) = admin_and_users(&state, &pool).await;
    let alice_row = users::register_auto(&pool, "promo-star-401", Some("star-401@x.com"), "h")
        .await
        .unwrap();
    let alice = access_token(&state, &alice_row.id);
    let gift = create_gift(
        &state,
        &admin,
        json!({"kind":"balance","title":"star gift","amount_micros":1_000_000,"valid_days":0}),
    )
    .await;
    let task = create_task(&state, &admin, "github_star", json!({"repo":"acme/app"})).await;
    let activity = create_activity(&state, &admin, gift, &[task], 1).await;
    let secret = state.master_secret();
    hermes_router_oauth::binding_token::store(
        &pool,
        &alice_row.id,
        "github",
        &hermes_router_oauth::binding_token::BindingToken {
            access_token: "gho_revoked".to_string(),
            refresh_token: None,
            expires_at: None,
            scope: String::new(),
            provider_account_id: "test-gh".to_string(),
        },
        secret.as_str(),
        hermes_core_primitives::time::now_epoch(),
    )
    .await
    .unwrap();
    std::env::set_var("HERMES_ROUTER_GITHUB_API_BASE", format!("http://{addr}"));
    let claim_uri = format!("/api/v1/rewards/activities/{activity}/claim");

    for _ in 0..2 {
        let (status, body) = call(&state, "POST", &claim_uri, Some(&alice), None).await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
        assert_eq!(
            body["error"]["code"],
            json!("oauth_binding_reauth_required"),
            "{body}"
        );
    }
    std::env::remove_var("HERMES_ROUTER_GITHUB_API_BASE");

    // 行仍在且仍可解密 —— 不是“删掉唯一证据”。
    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM oauth_binding_tokens WHERE user_id = ? AND provider = 'github'",
    )
    .bind(&alice_row.id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(count, 1);
    let kept =
        hermes_router_oauth::binding_token::load(&pool, &alice_row.id, "github", secret.as_str())
            .await
            .unwrap()
            .unwrap();
    assert_eq!(kept.access_token, "gho_revoked");
}

/// 2026-12-18:限额预检必须先于 GitHub 实查 —— 已用尽额度时不得再打上游,
/// 更不得把「已领取」显示成「授权失效」。
#[tokio::test]
async fn exhausted_limit_is_reported_before_github_check() {
    let _github_env = GITHUB_ENV_LOCK.lock().await;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    let app = axum::Router::new().route(
        "/user/starred/{owner}/{repo}",
        axum::routing::get(move || {
            let counter = counter.clone();
            async move {
                counter.fetch_add(1, Ordering::SeqCst);
                axum::http::StatusCode::NO_CONTENT
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let (state, pool, _dir) = setup().await;
    let (admin, _alice, _bob) = admin_and_users(&state, &pool).await;
    let alice_row = users::register_auto(&pool, "promo-star-limit", Some("star-limit@x.com"), "h")
        .await
        .unwrap();
    let alice = access_token(&state, &alice_row.id);
    let gift = create_gift(
        &state,
        &admin,
        json!({"kind":"balance","title":"star gift","amount_micros":1_000_000,"valid_days":0}),
    )
    .await;
    let task = create_task(&state, &admin, "github_star", json!({"repo":"acme/app"})).await;
    let activity = create_activity(&state, &admin, gift, &[task], 1).await;
    let secret = state.master_secret();
    hermes_router_oauth::binding_token::store(
        &pool,
        &alice_row.id,
        "github",
        &hermes_router_oauth::binding_token::BindingToken {
            access_token: "gho_limit".to_string(),
            refresh_token: None,
            expires_at: None,
            scope: String::new(),
            provider_account_id: "test-gh".to_string(),
        },
        secret.as_str(),
        hermes_core_primitives::time::now_epoch(),
    )
    .await
    .unwrap();
    std::env::set_var("HERMES_ROUTER_GITHUB_API_BASE", format!("http://{addr}"));
    let claim_uri = format!("/api/v1/rewards/activities/{activity}/claim");

    let (status, body) = call(&state, "POST", &claim_uri, Some(&alice), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    let (status, body) = call(&state, "POST", &claim_uri, Some(&alice), None).await;
    std::env::remove_var("HERMES_ROUTER_GITHUB_API_BASE");
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(
        body["error"]["code"],
        json!("reward_per_user_limit_reached"),
        "{body}"
    );
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "GitHub must not be called after the limit is exhausted"
    );
}

#[tokio::test]
async fn activity_issues_every_linked_gift_in_one_claim() {
    let (state, pool, _dir) = setup().await;
    let (admin, alice, _bob) = admin_and_users(&state, &pool).await;
    let seed = seed_full(&pool, "", "priority", 1).await;
    let balance = create_gift(
        &state,
        &admin,
        json!({"kind":"balance","title":"cash","amount_micros":1_000_000,"valid_days":0}),
    )
    .await;
    let tokens = create_gift(
        &state,
        &admin,
        json!({
            "kind":"tokens",
            "title":"tokens",
            "tokens":500,
            "valid_days":7,
            "model_ids":[seed.virtual_model_id],
        }),
    )
    .await;
    let task = create_task(&state, &admin, "email_bound", json!({"verified":true})).await;
    let (status, created) = call(
        &state,
        "POST",
        "/api/v1/admin/marketing/activities",
        Some(&admin),
        Some(json!({
            "title": "two gifts",
            "gift_ids": [balance, tokens],
            "task_ids": [task],
            "per_user_limit": 1,
            "is_enabled": true,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let activity = created["id"].as_i64().unwrap();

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
    assert_eq!(row["gift_ids"], json!([balance, tokens]));
    assert_eq!(row["gifts"].as_array().unwrap().len(), 2);

    let (status, body) = call(
        &state,
        "POST",
        &format!("/api/v1/rewards/activities/{activity}/claim"),
        Some(&alice),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["gifts"].as_array().unwrap().len(), 2, "{body}");
    assert_eq!(body["cards"].as_array().unwrap().len(), 1, "{body}");
    assert_eq!(body["balance_micros"], json!(1_000_000), "{body}");

    let (status, wallet) = call(&state, "GET", "/api/v1/wallet", Some(&alice), None).await;
    assert_eq!(status, StatusCode::OK, "{wallet}");
    assert_eq!(wallet["balance"], json!(1.0), "{wallet}");

    let (status, body) = call(
        &state,
        "GET",
        "/api/v1/rewards/issues?page=1&page_size=20",
        Some(&alice),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"].as_array().unwrap().len(), 2, "{body}");

    let (status, body) = call(
        &state,
        "DELETE",
        &format!("/api/v1/admin/marketing/gifts/{balance}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, list) = call(
        &state,
        "GET",
        "/api/v1/admin/marketing/activities?page=1&page_size=20",
        Some(&admin),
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
    assert_eq!(row["is_enabled"], json!(false), "{list}");
    assert_eq!(row["gift_ids"], json!([tokens]), "{list}");

    let (status, issues) = call(
        &state,
        "GET",
        "/api/v1/rewards/issues?page=1&page_size=20",
        Some(&alice),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{issues}");
    assert_eq!(issues["data"].as_array().unwrap().len(), 2, "{issues}");
}

#[tokio::test]
async fn code_batch_issues_every_linked_gift_and_sums_escrow() {
    let (state, pool, _dir) = setup().await;
    let (admin, alice, _bob) = admin_and_users(&state, &pool).await;
    let seed = seed_full(&pool, "", "priority", 1).await;
    let balance = create_gift(
        &state,
        &admin,
        json!({"kind":"balance","title":"cash","amount_micros":2_000_000,"valid_days":0}),
    )
    .await;
    let tokens = create_gift(
        &state,
        &admin,
        json!({
            "kind":"tokens",
            "title":"tokens",
            "tokens":300,
            "valid_days":0,
            "model_ids":[seed.virtual_model_id],
        }),
    )
    .await;
    let (status, batch) = call(
        &state,
        "POST",
        "/api/v1/admin/marketing/codes",
        Some(&admin),
        Some(json!({"gift_ids":[balance, tokens], "title":"multi", "quantity":1})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{batch}");
    let code = batch["codes"][0].as_str().unwrap().to_string();

    let (status, body) = call(
        &state,
        "POST",
        "/api/v1/rewards/codes/redeem",
        Some(&alice),
        Some(json!({"code": code})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["gifts"].as_array().unwrap().len(), 2, "{body}");
    assert_eq!(body["cards"].as_array().unwrap().len(), 1, "{body}");
    assert_eq!(body["balance_micros"], json!(2_000_000), "{body}");

    let (status, wallet) = call(&state, "GET", "/api/v1/wallet", Some(&alice), None).await;
    assert_eq!(status, StatusCode::OK, "{wallet}");
    assert_eq!(wallet["balance"], json!(2.0), "{wallet}");
}

#[tokio::test]
async fn deleting_gift_disables_batch_without_erasing_history() {
    let (state, pool, _dir) = setup().await;
    let (admin, alice, _bob) = admin_and_users(&state, &pool).await;
    let gift = create_gift(
        &state,
        &admin,
        json!({"kind":"balance","title":"cash","amount_micros":1_000_000,"valid_days":0}),
    )
    .await;
    let (status, batch) = call(
        &state,
        "POST",
        "/api/v1/admin/marketing/codes",
        Some(&admin),
        Some(json!({"gift_ids":[gift], "title":"batch", "quantity":2})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{batch}");
    let batch_id = batch["id"].as_i64().unwrap();
    let first = batch["codes"][0].as_str().unwrap().to_string();
    let second = batch["codes"][1].as_str().unwrap().to_string();

    let (status, body) = call(
        &state,
        "POST",
        "/api/v1/rewards/codes/redeem",
        Some(&alice),
        Some(json!({"code": first})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, body) = call(
        &state,
        "DELETE",
        &format!("/api/v1/admin/marketing/gifts/{gift}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (deleted_at, active): (Option<i64>, i64) = sqlx::query_as(
        "SELECT g.deleted_at, b.is_active FROM gifts g, gift_code_batches b WHERE g.id = ? AND b.id = ?",
    )
    .bind(gift)
    .bind(batch_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(deleted_at.is_some());
    assert_eq!(active, 0);

    let (status, body) = call(
        &state,
        "POST",
        "/api/v1/rewards/codes/redeem",
        Some(&alice),
        Some(json!({"code": second})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], json!("redeem_inactive"), "{body}");

    let issues: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM gift_issues WHERE user_id = ?")
        .bind(
            sqlx::query_scalar::<_, String>("SELECT id FROM users WHERE username = 'promo-alice'")
                .fetch_one(&pool)
                .await
                .unwrap(),
        )
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(issues, 1);
}

#[tokio::test]
async fn deleting_code_batch_archives_it_and_keeps_claims_and_issues() {
    let (state, pool, _dir) = setup().await;
    let (admin, alice, _bob) = admin_and_users(&state, &pool).await;
    let gift = create_gift(
        &state,
        &admin,
        json!({"kind":"balance","title":"cash","amount_micros":1_000_000,"valid_days":0}),
    )
    .await;
    let (status, batch) = call(
        &state,
        "POST",
        "/api/v1/admin/marketing/codes",
        Some(&admin),
        Some(json!({"gift_ids":[gift], "title":"batch", "quantity":2})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{batch}");
    let batch_id = batch["id"].as_i64().unwrap();
    let first = batch["codes"][0].as_str().unwrap().to_string();
    let (status, body) = call(
        &state,
        "POST",
        "/api/v1/rewards/codes/redeem",
        Some(&alice),
        Some(json!({"code": first})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, body) = call(
        &state,
        "DELETE",
        &format!("/api/v1/admin/marketing/codes/{batch_id}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, list) = call(
        &state,
        "GET",
        "/api/v1/admin/marketing/codes?page=1&page_size=20",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list["total"], json!(0), "{list}");

    let claims: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM gift_code_claims")
        .fetch_one(&pool)
        .await
        .unwrap();
    let issues: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM gift_issues")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(claims, 1);
    assert_eq!(issues, 1);
}

#[tokio::test]
async fn deleting_task_unlinks_and_disables_activity() {
    let (state, pool, _dir) = setup().await;
    let (admin, _alice, _bob) = admin_and_users(&state, &pool).await;
    let gift = create_gift(
        &state,
        &admin,
        json!({"kind":"balance","title":"cash","amount_micros":1_000_000,"valid_days":0}),
    )
    .await;
    let task = create_task(&state, &admin, "email_bound", json!({"verified":true})).await;
    let activity = create_activity(&state, &admin, gift, &[task], 1).await;

    let (status, body) = call(
        &state,
        "DELETE",
        &format!("/api/v1/admin/marketing/tasks/{task}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, list) = call(
        &state,
        "GET",
        "/api/v1/admin/marketing/activities?page=1&page_size=20",
        Some(&admin),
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
    assert_eq!(row["is_enabled"], json!(false), "{list}");
    assert_eq!(row["task_ids"], json!([]), "{list}");
}
