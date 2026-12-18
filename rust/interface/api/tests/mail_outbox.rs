//! 邮件 outbox 管理面契约(TERRA_V1 D3/VM-04)。
//!
//! 兑现两处在册承诺:① `mail_outbox.rs` 注释的「死信管理面可见」;
//! ② TUNGSTEN D17 DoD 的 `GET /admin/mail-outbox` + purge。
//! 核心判据 = **零载荷**(投递载荷是含验证码明文的密文,本面既不解密也不下发),
//! 以及三态闭集与保留窗常量单源。

mod common;

use axum::body::Body;
use axum::http::Request;
use common::*;
use hermes_router_gateway::build_app;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

async fn req(
    state: &hermes_router_gateway::AppState,
    method: &str,
    uri: &str,
    bearer: Option<&str>,
    body: Option<Value>,
) -> (axum::http::StatusCode, Value) {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json");
    if let Some(t) = bearer {
        builder = builder.header("authorization", format!("Bearer {t}"));
    }
    let resp = build_app(state.clone())
        .oneshot(
            builder
                .body(Body::from(body.map(|b| b.to_string()).unwrap_or_default()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

/// 直插一行 outbox(密文列不可解 = 本用例刻意给废字节,证明管理面不读它)。
async fn seed_row(
    pool: &sqlx::SqlitePool,
    id: &str,
    status: &str,
    attempts: i64,
    created_at: i64,
    last_error: Option<&str>,
) {
    sqlx::query(
        "INSERT INTO mail_outbox \
         (id, payload, status, attempts, next_attempt_at, last_error, created_at, sent_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(id)
    .bind(vec![0u8; 12])
    .bind(status)
    .bind(attempts)
    .bind(created_at)
    .bind(last_error)
    .bind(created_at)
    .bind(if status == "sent" {
        Some(created_at)
    } else {
        None
    })
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn outbox_admin_surface_lists_filters_and_never_leaks_payload() {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into()).await;
    let (_, body) = req(
        &state,
        "POST",
        "/api/v1/auth/register",
        None,
        Some(json!({"username":"mailops","email":"mailops@example.com","password":"Passw0rd123"})),
    )
    .await;
    let (_, login) = req(
        &state,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({"username":"mailops","email":"mailops@example.com","password":"Passw0rd123"})),
    )
    .await;
    assert_eq!(body["user"]["is_admin"], json!(true), "{body}");
    let token = login["access_token"].as_str().unwrap().to_string();

    seed_row(
        &pool,
        "b0000000000000000000000000000002",
        "dead",
        5,
        100,
        Some("smtp down"),
    )
    .await;
    seed_row(
        &pool,
        "b0000000000000000000000000000001",
        "queued",
        1,
        200,
        Some("timeout"),
    )
    .await;
    seed_row(
        &pool,
        "b0000000000000000000000000000000",
        "sent",
        0,
        300,
        None,
    )
    .await;

    // ① 全量:三态计数 + 倒序(新问题先行)
    let (status, list) = req(
        &state,
        "GET",
        "/api/v1/admin/mail-outbox",
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, 200, "{list}");
    assert_eq!(list["total"], json!(3));
    let rows = list["outbox"].as_array().unwrap();
    assert_eq!(
        rows[0]["status"],
        json!("sent"),
        "id 倒序 = 最新在前: {list}"
    );
    let counts: Vec<&str> = list["counts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["status"].as_str().unwrap())
        .collect();
    assert_eq!(counts, vec!["dead", "queued", "sent"], "{list}");
    // ② 零载荷外泄面:响应里既无密文字段也没有解密后的验证码
    let raw = list.to_string();
    for forbidden in ["payload", "123456", "to\":"] {
        assert!(
            !raw.contains(forbidden),
            "管理面出参不得含 `{forbidden}`: {raw}"
        );
    }
    // ③ 死信因由可读(运维要看得懂为什么死)
    let dead = rows
        .iter()
        .find(|r| r["status"] == json!("dead"))
        .expect("dead 行可见");
    assert_eq!(dead["last_error"], json!("smtp down"));
    assert_eq!(dead["attempts"], json!(5));
    // V2 时间单源:行内时间是 epoch 列,出参必须是 RFC3339 派生(禁裸整数出网关)
    let created = dead["created_at"].as_str().unwrap_or_default();
    assert!(
        created.ends_with('Z') && created.contains('T'),
        "出参时间应派生 RFC3339: {dead}"
    );
    assert!(
        chrono::DateTime::parse_from_rfc3339(created).is_ok(),
        "{created}"
    );

    // ④ 状态筛选(闭集内)
    let (_, only) = req(
        &state,
        "GET",
        "/api/v1/admin/mail-outbox?status=dead",
        Some(&token),
        None,
    )
    .await;
    assert_eq!(only["total"], json!(1), "{only}");
    assert_eq!(
        only["outbox"][0]["id"],
        json!("b0000000000000000000000000000002")
    );

    // ⑤ 越集状态 = 400 稳定码(禁把用户串拼进 SQL)
    let (status, bad) = req(
        &state,
        "GET",
        "/api/v1/admin/mail-outbox?status=bogus",
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, 400, "{bad}");
    assert_eq!(bad["error"]["code"], json!("invalid_mail_outbox_status"));

    // ⑥ 非管理员 403(管理面口径与其余 /admin/* 同闸)
    req(
        &state,
        "POST",
        "/api/v1/auth/register",
        None,
        Some(json!({"username":"mailpr","email":"mailpr@example.com","password":"Passw0rd123"})),
    )
    .await;
    let (_, peerlogin) = req(
        &state,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({"username":"mailpr","email":"mailpr@example.com","password":"Passw0rd123"})),
    )
    .await;
    let peer = peerlogin["access_token"]
        .as_str()
        .unwrap_or_else(|| panic!("peer 登录失败: {peerlogin}"))
        .to_string();
    let (status, _) = req(
        &state,
        "GET",
        "/api/v1/admin/mail-outbox",
        Some(&peer),
        None,
    )
    .await;
    assert_eq!(status, 403, "非管理员不得读投递记录");
}

#[tokio::test]
async fn purge_removes_only_terminal_rows_outside_the_retention_window() {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into()).await;
    let (_, reg) = req(
        &state,
        "POST",
        "/api/v1/auth/register",
        None,
        Some(json!({"username":"purger","email":"purger@example.com","password":"Passw0rd123"})),
    )
    .await;
    assert_eq!(reg["user"]["is_admin"], json!(true), "{reg}");
    let (_, login) = req(
        &state,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({"username":"purger","email":"purger@example.com","password":"Passw0rd123"})),
    )
    .await;
    let token = login["access_token"].as_str().unwrap().to_string();
    let now = hermes_core_primitives::time::now_epoch();
    let old = now - hermes_router_account::mail_outbox::TERMINAL_RETAIN_SECS - 10;
    seed_row(
        &pool,
        "a0000000000000000000000000000001",
        "sent",
        0,
        old,
        None,
    )
    .await;
    seed_row(
        &pool,
        "a0000000000000000000000000000002",
        "dead",
        5,
        old,
        Some("x"),
    )
    .await;
    seed_row(
        &pool,
        "a0000000000000000000000000000003",
        "sent",
        0,
        now,
        None,
    )
    .await;
    seed_row(
        &pool,
        "a0000000000000000000000000000004",
        "queued",
        2,
        now,
        None,
    )
    .await;

    let (status, body) = req(
        &state,
        "DELETE",
        "/api/v1/admin/mail-outbox/purge",
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["purged"], json!(2), "仅窗内终态行保留: {body}");
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM mail_outbox")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(left, 2, "在窗终态行 + queued 行都必须留下");
    let q: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM mail_outbox WHERE status = 'queued'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(q, 1, "未投递行绝不被清理(清理只作用 sent|dead)");
}
