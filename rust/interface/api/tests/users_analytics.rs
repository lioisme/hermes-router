//! MAGNESIUM_V1 D5(业主令⑤):用户域分析端点验收。
//!
//! 判据:四维并出 + 守恒 + 窗口补零 + 闭集守卫;邮箱分布含「未绑定」一类。
mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::{build_app, db::users, AppState};
use http_body_util::BodyExt;
use serde_json::Value;
use sqlx::SqlitePool;
use tower::ServiceExt;

async fn req(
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
    let body = match body {
        Some(v) => {
            builder = builder.header("content-type", "application/json");
            Body::from(v.to_string())
        }
        None => Body::empty(),
    };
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

fn now_ts() -> i64 {
    hermes_core_primitives::time::now_epoch()
}

async fn seed_call(pool: &SqlitePool, request_id: &str, user_id: &str, at: i64) {
    sqlx::query(
        "INSERT INTO call_logs (request_id, user_id, quote_micros, list_micros, created_at, \
         record_type, attempt_no, started_at, started_at_source, finished_at, status) \
         VALUES (?, ?, 0, 0, ?, 'consumption', 0, ?, 'unknown', ?, 1)",
    )
    .bind(request_id)
    .bind(user_id)
    .bind(at)
    .bind(at)
    .bind(at)
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn users_analytics_shape_conservation_and_guards() {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into()).await;

    let admin = users::register_auto(&pool, "root", Some("root@x.com"), "hash")
        .await
        .unwrap();
    let admin_token = access_token(&state, &admin.id);
    let alice = users::register_auto(&pool, "alice", Some("alice@x.com"), "hash")
        .await
        .unwrap();
    let alice_token = access_token(&state, &alice.id);
    let bob = users::register_auto(&pool, "bob", None, "hash")
        .await
        .unwrap();

    let now = now_ts();
    // bob 注册于两天前(增长序列跨日);alice 今天。
    sqlx::query("UPDATE users SET created_at = ? WHERE id = ?")
        .bind(now - 2 * 86_400)
        .bind(&bob.id)
        .execute(&pool)
        .await
        .unwrap();
    // 第三方绑定:alice → github。
    sqlx::query("INSERT INTO user_oauth_identities (user_id, provider, provider_account_id) VALUES (?, ?, ?)")
        .bind(&alice.id)
        .bind("github")
        .bind("gh-1")
        .execute(&pool)
        .await
        .unwrap();
    // 活跃:alice 今天一次、bob 昨天一次(窗口内去重 = 2)。
    seed_call(&pool, "req-today", &alice.id, now).await;
    seed_call(&pool, "req-yesterday", &bob.id, now - 86_400).await;

    let (status, body) = req(
        &state,
        "GET",
        "/api/v1/admin/users/analytics?days=7",
        &admin_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "体: {body}");
    assert_eq!(body["days"], 7);
    assert_eq!(body["new_users_total"], 3);
    assert_eq!(body["active_users_window"], 2);

    let growth = body["growth"].as_array().unwrap();
    let activity = body["activity"].as_array().unwrap();
    assert_eq!(growth.len(), 7, "增长序列必须补零到 7 天");
    assert_eq!(activity.len(), 7, "活跃序列必须补零到 7 天");
    assert_eq!(growth.last().unwrap()["total_users"], 3, "累计 = 全量用户");
    assert_eq!(
        growth.last().unwrap()["date"],
        body["to"],
        "末桶日期 = 窗口末日"
    );

    let email = &body["email"];
    let verified = email["with_email_verified"].as_i64().unwrap();
    let unverified = email["with_email_unverified"].as_i64().unwrap();
    let without = email["without_email"].as_i64().unwrap();
    assert_eq!(email["total"], 3);
    assert_eq!(verified + unverified + without, 3, "邮箱三分必须守恒");
    assert_eq!(without, 1, "无邮箱用户也必须入统计");

    let oauth = &body["oauth"];
    assert_eq!(oauth["bound_users"], 1);
    assert_eq!(oauth["unbound_users"], 2, "绑定 + 未绑定 = 全量");
    let providers = oauth["providers"].as_array().unwrap();
    assert_eq!(providers.len(), 1);
    assert_eq!(providers[0]["provider"], "github");
    assert_eq!(providers[0]["users"], 1);

    // 闭集守卫:非法窗口 400 + 稳定码。
    let (bad_status, bad_body) = req(
        &state,
        "GET",
        "/api/v1/admin/users/analytics?days=14",
        &admin_token,
        None,
    )
    .await;
    assert_eq!(bad_status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_body["error"]["code"], "invalid_analytics_days");

    // 权限:非管理员 403。
    let (forbidden, _) = req(
        &state,
        "GET",
        "/api/v1/admin/users/analytics?days=7",
        &alice_token,
        None,
    )
    .await;
    assert_eq!(forbidden, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn email_domain_stats_includes_no_email() {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into()).await;
    let admin = users::register_auto(&pool, "root", Some("root@x.com"), "hash")
        .await
        .unwrap();
    users::register_auto(&pool, "alice", Some("alice@x.com"), "hash")
        .await
        .unwrap();
    users::register_auto(&pool, "bob", None, "hash")
        .await
        .unwrap();
    let token = access_token(&state, &admin.id);

    let (status, body) = req(
        &state,
        "GET",
        "/api/v1/admin/mail/email-domain-stats",
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "体: {body}");
    assert_eq!(body["total"], 3, "分母 = 全量用户");
    assert_eq!(body["no_email"], 1, "未绑定邮箱入图");
    let with_email: i64 = body["domains"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["count"].as_i64().unwrap())
        .sum();
    assert_eq!(with_email + body["no_email"].as_i64().unwrap(), 3);
}
