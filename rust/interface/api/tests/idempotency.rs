//! STACK_V1 S1.3 集成测试:资金面写接口 Idempotency-Key(STACK_V1 §9 S1.3)
//! —— 同键同指纹回放零重复扣费、异指纹 409、缺头
//! 既有语义保持、管理员钱包调整同口径。

#![allow(unused_variables, dead_code, unused_imports)]

use axum::body::Body;
use axum::http::{HeaderMap, Request, StatusCode};
use hermes_core_data::TimeStamp;
use hermes_router_gateway::db::{users, wallet};
use hermes_router_gateway::{build_app, AppState};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use sqlx::SqlitePool;
use tower::ServiceExt;

mod common;
use common::{access_token, pool_path, setup_db, test_config};

async fn app() -> (AppState, SqlitePool, tempfile::TempDir) {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = AppState::new(pool.clone(), cfg, vec![]);
    let _ = build_app(state.clone());
    (state, pool, dir)
}

async fn req_raw(
    state: &AppState,
    method: &str,
    uri: &str,
    token: Option<&str>,
    idem_key: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, HeaderMap, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(t) = token {
        builder = builder.header("authorization", format!("Bearer {t}"));
    }
    if let Some(k) = idem_key {
        builder = builder.header("idempotency-key", k);
    }
    let resp = build_app(state.clone())
        .oneshot(
            builder
                .header("content-type", "application/json")
                .body(Body::from(body.map(|v| v.to_string()).unwrap_or_default()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = resp.status();
    let headers = resp.headers().clone();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let v = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, headers, v)
}

async fn req(
    state: &AppState,
    method: &str,
    uri: &str,
    token: Option<&str>,
    idem_key: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let (s, _, b) = req_raw(state, method, uri, token, idem_key, body).await;
    (s, b)
}

/// 管理员 + 普通用户种子(空库首注册即 admin)。
async fn seed_admin_and_user(state: &AppState, pool: &SqlitePool) -> (String, String, String) {
    let hash = "h".to_string();
    let admin = users::register_auto(pool, "root", Some("root@x.com"), &hash)
        .await
        .unwrap();
    sqlx::query("UPDATE users SET is_admin = 1, admin_role = 'super_admin' WHERE id = ?")
        .bind(&admin.id)
        .execute(pool)
        .await
        .unwrap();
    let user = users::register_auto(pool, "alice", Some("alice@x.com"), &hash)
        .await
        .unwrap();
    let admin_token = access_token(&state, &admin.id);
    let user_token = access_token(&state, &user.id);
    (admin_token, user_token, user.id)
}

/// 种一个月付 $9.9 的付费计划。
async fn balance_micros(pool: &SqlitePool, user_id: &str) -> i64 {
    wallet::balance(pool, user_id).await.unwrap()
}

/// 夹具注资:用户钱包 + 账本 USER_WALLET 腿(平台无独立钱包)。
async fn fund_ledger(pool: &SqlitePool, user_id: &str, micros: i64) {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
    wallet::adjust_with_ledger_tx(
        &mut tx,
        user_id,
        micros,
        "topup",
        "seed",
        None,
        wallet::LedgerTxnType::Adjustment,
        "wallet_adjust",
        "PLATFORM_EQUITY",
        TimeStamp::now(),
    )
    .await
    .unwrap()
    .unwrap();
    tx.commit().await.unwrap();
}

// ─── 自助订阅幂等 ────────────────────────────────────────────────────────────

#[tokio::test]
async fn wallet_adjust_same_key_replays_without_double_credit() {
    let (state, pool, _dir) = app().await;
    let (admin_token, _user_token, user_id) = seed_admin_and_user(&state, &pool).await;
    let uri = format!("/api/v1/admin/users/{user_id}/wallet/adjust");
    let (s1, _, b1) = req_raw(
        &state,
        "POST",
        &uri,
        Some(&admin_token),
        Some("idem-adj-1"),
        Some(json!({"amount": 5.0, "memo": "topup"})),
    )
    .await;
    assert_eq!(s1, StatusCode::OK, "{b1}");
    let after_first = balance_micros(&pool, &user_id).await;
    assert_eq!(after_first, 5_000_000);
    let (s2, headers, b2) = req_raw(
        &state,
        "POST",
        &uri,
        Some(&admin_token),
        Some("idem-adj-1"),
        Some(json!({"amount": 5.0, "memo": "topup"})),
    )
    .await;
    assert_eq!(s2, StatusCode::OK, "{b2}");
    assert_eq!(
        headers
            .get("idempotency-replayed")
            .map(|v| v.to_str().unwrap()),
        Some("true")
    );
    assert_eq!(
        b1["transaction"]["id"], b2["transaction"]["id"],
        "回放同一流水快照"
    );
    assert_eq!(
        balance_micros(&pool, &user_id).await,
        after_first,
        "回放零重复记账"
    );
    let ledger: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM wallet_transactions WHERE user_id = ?")
            .bind(&user_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(ledger, 1);
}

// ─── 礼品码核销幂等(2026-12-13 promotion merge)────────────────────────────

async fn create_balance_code(state: &AppState, admin_token: &str, amount_micros: i64) -> String {
    let (s, gift) = req(
        state,
        "POST",
        "/api/v1/admin/marketing/gifts",
        Some(admin_token),
        None,
        Some(json!({
            "kind": "balance",
            "title": "idempotency gift",
            "amount_micros": amount_micros,
            "valid_days": 0,
        })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{gift}");
    let gift_id = gift["id"].as_i64().unwrap();
    let (s, batch) = req(
        state,
        "POST",
        "/api/v1/admin/marketing/codes",
        Some(admin_token),
        None,
        Some(json!({"gift_id": gift_id, "title": "idem", "quantity": 1})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{batch}");
    batch["codes"][0].as_str().unwrap().to_string()
}

/// 同键重放 = 同一响应、零第二笔流水;换键重花同一码仍须 409。
#[tokio::test]
async fn redeem_same_key_replays_without_double_credit() {
    let (state, pool, _dir) = app().await;
    let (admin_token, user_token, user_id) = seed_admin_and_user(&state, &pool).await;
    let code = create_balance_code(&state, &admin_token, 5_000_000).await;

    let (s1, _, b1) = req_raw(
        &state,
        "POST",
        "/api/v1/rewards/codes/redeem",
        Some(&user_token),
        Some("idem-redeem-1"),
        Some(json!({"code": code})),
    )
    .await;
    assert_eq!(s1, StatusCode::OK, "{b1}");
    assert_eq!(b1["balance_micros"], 5_000_000, "{b1}");

    // 同键同体(大小写/分组差异归一后指纹相同 ⇒ 必须回放)
    let upper: String = code.chars().map(|c| c.to_ascii_uppercase()).collect();
    let (s2, headers, b2) = req_raw(
        &state,
        "POST",
        "/api/v1/rewards/codes/redeem",
        Some(&user_token),
        Some("idem-redeem-1"),
        Some(json!({"code": upper})),
    )
    .await;
    assert_eq!(s2, StatusCode::OK, "{b2}");
    assert_eq!(
        headers
            .get("idempotency-replayed")
            .map(|v| v.to_str().unwrap()),
        Some("true")
    );
    assert_eq!(b1, b2, "回放同一响应");
    let ledger: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM wallet_transactions WHERE user_id = ? AND kind = 'redeem'",
    )
    .bind(&user_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(ledger, 1, "重放零第二笔入账流水");
    assert_eq!(balance_micros(&pool, &user_id).await, 5_000_000);

    // 换键重花同一码:同一用户已领取 ⇒ 409;守卫不被缓存吞掉。
    let (s3, b3) = req(
        &state,
        "POST",
        "/api/v1/rewards/codes/redeem",
        Some(&user_token),
        Some("idem-redeem-2"),
        Some(json!({"code": code})),
    )
    .await;
    assert_eq!(s3, StatusCode::CONFLICT, "{b3}");
    assert_eq!(b3["error"]["code"], "reward_already_claimed", "{b3}");
}

/// 失败不入缓存:同键首次打到未知码(404)后,用同键换正确码必须能成功核销。
#[tokio::test]
async fn redeem_failure_is_not_cached_under_same_key() {
    let (state, _pool, _dir) = app().await;
    let (admin_token, user_token, _user_id) = seed_admin_and_user(&state, &_pool).await;
    let code = create_balance_code(&state, &admin_token, 3_000_000).await;

    let (s1, b1) = req(
        &state,
        "POST",
        "/api/v1/rewards/codes/redeem",
        Some(&user_token),
        Some("idem-redeem-3"),
        Some(json!({"code": "ZZZZZ-ZZZZZ-ZZZZZ-ZZZZZ"})),
    )
    .await;
    assert_eq!(s1, StatusCode::NOT_FOUND, "{b1}");
    assert_eq!(b1["error"]["code"], "redeem_invalid");

    let (s2, b2) = req(
        &state,
        "POST",
        "/api/v1/rewards/codes/redeem",
        Some(&user_token),
        Some("idem-redeem-3"),
        Some(json!({"code": code})),
    )
    .await;
    assert_eq!(s2, StatusCode::OK, "失败键必须可复用: {b2}");
    assert_eq!(b2["balance_micros"], 3_000_000, "{b2}");
}
