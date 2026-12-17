//! 邀请域契约测试(RUTHENIUM_V1 D11/V95/V96 + VANADIUM_V1 D4/V114):
//! - **码的唯一形态 = 用户个人码**(惰性铸造、幂等);管理端零铸码权、零码面;
//! - 注册腿消费:总闸开 → 关系落库(一人一邀请人);总闸关 → 忽略;
//!   坏码/自邀/存量系统码 → 400 稳定码且**用户行零残留**(同事务回滚);
//! - 管理端只剩只读关系台账 `/admin/invite-relations`。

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
    if let Some(token) = bearer {
        builder = builder.header("authorization", format!("Bearer {token}"));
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

async fn login(state: &hermes_router_gateway::AppState, username: &str) -> String {
    let (_, body) = req(
        state,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({"username": username, "password": "Passw0rd123"})),
    )
    .await;
    body["access_token"]
        .as_str()
        .unwrap_or_else(|| panic!("{username} 登录失败: {body}"))
        .to_string()
}

/// 引导:首用户 = 管理员;返回 (state, admin_token)。
async fn boot() -> (hermes_router_gateway::AppState, String, tempfile::TempDir) {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into()).await;
    let (_, body) = req(
        &state,
        "POST",
        "/api/v1/auth/register",
        None,
        Some(json!({"username":"owner1","email":"owner1@example.com","password":"Passw0rd123"})),
    )
    .await;
    assert_eq!(body["user"]["is_admin"], json!(true), "{body}");
    let token = login(&state, "owner1").await;
    (state, token, dir)
}

async fn register(
    state: &hermes_router_gateway::AppState,
    username: &str,
    invite: Option<&str>,
) -> (axum::http::StatusCode, Value) {
    let mut payload = json!({
        "username": username,
        "email": format!("{username}@example.com"),
        "password": "Passw0rd123",
    });
    if let Some(code) = invite {
        payload["invite"] = json!(code);
    }
    req(state, "POST", "/api/v1/auth/register", None, Some(payload)).await
}

/// 注册一名普通用户并取其个人码(V114:这是全系统唯一的码来源)。
async fn invitee_with_code(state: &hermes_router_gateway::AppState, username: &str) -> String {
    let (status, body) = register(state, username, None).await;
    assert_eq!(status, 201, "{body}");
    let token = login(state, username).await;
    let (status, mine) = req(state, "GET", "/api/v1/invites", Some(&token), None).await;
    assert_eq!(status, 200, "{mine}");
    mine["invite"]["code"]
        .as_str()
        .unwrap_or_else(|| panic!("个人码必须惰性铸造出来: {mine}"))
        .to_string()
}

/// V114:管理端码面整链 404(铸码/列表/启停/删除/reveal 一并退役)。
#[tokio::test]
async fn invite_admin_code_face_is_retired() {
    let (state, admin, _dir) = boot().await;
    for (method, uri) in [
        ("POST", "/api/v1/admin/invites"),
        ("GET", "/api/v1/admin/invites"),
        ("PATCH", "/api/v1/admin/invites/1"),
        ("DELETE", "/api/v1/admin/invites/1"),
        ("GET", "/api/v1/admin/invites/1/reveal"),
    ] {
        let (status, body) = req(
            &state,
            method,
            uri,
            Some(&admin),
            if method == "POST" {
                Some(json!({"count": 1}))
            } else {
                None
            },
        )
        .await;
        assert_eq!(status, 404, "{method} {uri} 必须已退役: {body}");
    }
    // 台账面在位且是列表信封形态(ATLAS D3 分页契约)
    let (status, ledger) = req(
        &state,
        "GET",
        "/api/v1/admin/invite-relations",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, 200, "{ledger}");
    assert!(ledger["relations"].is_array(), "{ledger}");
    assert_eq!(ledger["total"], json!(0));
    assert!(ledger["page"].is_number() && ledger["page_size"].is_number());
}

/// 个人码 = 唯一可消费形态;关系同时经本人面与管理台账可见。
#[tokio::test]
async fn invite_register_consumes_personal_code() {
    let (state, admin, _dir) = boot().await;
    let (status, _) = req(
        &state,
        "PATCH",
        "/api/v1/admin/settings",
        Some(&admin),
        Some(json!({"invite_enabled": true})),
    )
    .await;
    assert_eq!(status, 200);

    let code = invitee_with_code(&state, "carol").await;

    // ① 带码注册 → 201 且关系落库
    let (status, body) = register(&state, "inv1", Some(&code)).await;
    assert_eq!(status, 201, "{body}");

    // ② 邀请人本人面看到受邀名单(一人一邀请人)
    let carol = login(&state, "carol").await;
    let (_, mine) = req(&state, "GET", "/api/v1/invites", Some(&carol), None).await;
    let names = mine["relations"].as_array().unwrap();
    assert_eq!(names.len(), 1, "受邀名单必须有 inv1: {mine}");

    // ③ 管理台账同一事实(只读,零码面)
    let (status, ledger) = req(
        &state,
        "GET",
        "/api/v1/admin/invite-relations",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, 200, "{ledger}");
    assert_eq!(ledger["total"], json!(1));
    let row = &ledger["relations"][0];
    assert_eq!(row["inviter_username"], json!("carol"), "{row}");
    assert!(
        row.get("code").is_none() && row.get("code_masked").is_none(),
        "台账零码面(V114): {row}"
    );

    // ④ 第二人携同一码注册 = 合法(个人码名额无限;「一人一邀请人」由域内 UNIQUE 兜,
    //    该守卫的行为面在 `hermes-router-invite` 单测 personal_code_redeems_once_per_invitee)
    let (status, body) = register(&state, "inv2", Some(&code)).await;
    assert_eq!(status, 201, "{body}");

    // ⑤ 不存在的码 → 400 invite_invalid 零残留
    let (status, body) = register(&state, "inv4", Some("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAA")).await;
    assert_eq!(status, 400, "{body}");
    assert_eq!(body["error"]["code"], json!("invite_invalid"), "{body}");
    let (_, list) = req(
        &state,
        "GET",
        "/api/v1/admin/users?q=inv4",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(list["total"], json!(0), "被拒注册必须零用户残留");

    // ⑥ 未携带码 = 允许(邀请可选,不强制注册)
    assert_eq!(register(&state, "inv3", None).await.0, 201);
}

/// 存量「系统码」行(inviter IS NULL)必须不可消费 —— 只删端点 = 界面没了后门还在。
#[tokio::test]
async fn legacy_system_code_is_not_consumable() {
    let (state, admin, _dir) = boot().await;
    req(
        &state,
        "PATCH",
        "/api/v1/admin/settings",
        Some(&admin),
        Some(json!({"invite_enabled": true})),
    )
    .await;
    let code = "SYS-CODE-AAAA-BBBB";
    let normalized = code.replace('-', "").to_lowercase();
    sqlx::query(
        "INSERT INTO invite_codes (code, label, inviter_user_id, max_uses, created_at) \
         VALUES (?, 'legacy', NULL, 0, 100)",
    )
    .bind(&normalized)
    .execute(&state.platform.pool)
    .await
    .unwrap();

    let (status, body) = register(&state, "legacy1", Some(code)).await;
    assert_eq!(status, 400, "系统码不得再被消费: {body}");
    assert_eq!(body["error"]["code"], json!("invite_invalid"), "{body}");
}

/// 总闸关闭:携带码 = 忽略(与 email_enabled 关闭忽略邮箱同径),注册照常成功。
#[tokio::test]
async fn invite_gate_closed_ignores_code() {
    let (state, _admin, _dir) = boot().await;
    // 总闸保持出厂关闭
    let code = invitee_with_code(&state, "quiet").await;
    let (status, body) = register(&state, "quiet1", Some(&code)).await;
    assert_eq!(status, 201, "{body}");
    let quiet = login(&state, "quiet").await;
    let (_, mine) = req(&state, "GET", "/api/v1/invites", Some(&quiet), None).await;
    assert!(
        mine["relations"].as_array().unwrap().is_empty(),
        "闸关不得消费:不应落关系 {mine}"
    );
    assert_eq!(mine["invite"]["used_count"], json!(0), "{mine}");
}

/// 个人码惰性铸造幂等:重复访问本人面不产生第二枚码。
#[tokio::test]
async fn personal_code_minting_is_idempotent() {
    let (state, _admin, _dir) = boot().await;
    let (status, body) = register(&state, "dup1", None).await;
    assert_eq!(status, 201, "{body}");
    let token = login(&state, "dup1").await;
    let first = req(&state, "GET", "/api/v1/invites", Some(&token), None)
        .await
        .1;
    let second = req(&state, "GET", "/api/v1/invites", Some(&token), None)
        .await
        .1;
    assert_eq!(first["invite"]["code"], second["invite"]["code"]);
    let n: (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM invite_codes WHERE inviter_user_id IS NOT NULL")
            .fetch_one(&state.platform.pool)
            .await
            .unwrap();
    assert_eq!(
        n.0, 1,
        "每用户恰一枚个人码(owner1 未访问本人面 ⇒ 零枚): {n:?}"
    );
}

/// INVITE_REQUIRED_V1:必填开关与总闸分离 —— 无码即拒,有码即使总闸关闭也消费。
#[tokio::test]
async fn invite_required_blocks_registration_without_code() {
    let (state, admin, _dir) = boot().await;
    // 邀请人先按入场态建号(必填开关随后开启),再取个人码。
    let code = invitee_with_code(&state, "sponsor").await;
    // 只开必填,不开总闸:证明两个键语义独立。
    let (status, body) = req(
        &state,
        "PATCH",
        "/api/v1/admin/settings",
        Some(&admin),
        Some(json!({"invite_required": true})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let (_, cfg) = req(&state, "GET", "/api/v1/public/config", None, None).await;
    assert_eq!(cfg["invite_required"], json!(true), "{cfg}");
    assert_eq!(cfg["invite_enabled"], json!(false), "{cfg}");

    let (status, body) = register(&state, "ni12", None).await;
    assert_eq!(status, 400, "{body}");
    assert_eq!(body["error"]["code"], json!("invite_required"), "{body}");
    let (_, list) = req(
        &state,
        "GET",
        "/api/v1/admin/users?q=ni12",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(list["total"], json!(0), "被拒注册必须零用户残留");

    let (status, body) = register(&state, "wi12", Some(&code)).await;
    assert_eq!(status, 201, "{body}");
}
