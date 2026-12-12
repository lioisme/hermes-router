//! WO-165(令②③⑤⑥⑦⑨⑩):营销域端到端 —— 原子条件 / 多仓库多模型 / 提交凭证 uid /
//! 时间窗 / 门槛投放 / 库存与日限 / 台账。
//!
//! 夹具 = 真实基线库(`common::setup_db`)；请求走真 `build_app`(鉴权/审计中间件全在)。

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::db;
use hermes_router_gateway::{build_app, AppState};
use serde_json::{json, Value};
use tower::ServiceExt;

/// GitHub API base 是进程级 env；所有 star mock 测试必须串行，避免互相指向
/// 对方端口。
static GITHUB_ENV_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn send(
    state: &AppState,
    method: &str,
    uri: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(t) = token {
        builder = builder.header("authorization", format!("Bearer {t}"));
    }
    if body.is_some() {
        builder = builder.header("content-type", "application/json");
    }
    let req = builder
        .body(
            body.map(|b| Body::from(b.to_string()))
                .unwrap_or_else(Body::empty),
        )
        .unwrap();
    let resp = build_app(state.clone()).oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn seed_users(pool: &sqlx::SqlitePool) -> (String, String) {
    let admin = db::users::register_auto(pool, "root", Some("root@x.com"), "hash")
        .await
        .unwrap();
    sqlx::query("UPDATE users SET is_admin = 1, admin_role = 'super_admin' WHERE id = ?")
        .bind(&admin.id)
        .execute(pool)
        .await
        .unwrap();
    let user = db::users::register_auto(pool, "alice", Some("alice@x.com"), "hash")
        .await
        .unwrap();
    (admin.id, user.id)
}

async fn seed_model(pool: &sqlx::SqlitePool, name: &str) -> i64 {
    db::virtual_models::create(pool, name, "v", 1_000_000, 2_000_000, 0, "normal", true)
        .await
        .unwrap()
        .id
}

async fn create_item(state: &AppState, token: &str, title: &str, model_id: i64) -> i64 {
    let (st, body) = send(
        state,
        "POST",
        "/api/v1/admin/marketing/items",
        Some(token),
        Some(json!({
            "title": title,
            "tokens": 1000,
            "valid_days": 30,
            "model_ids": [model_id],
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "create item: {body}");
    body["item"]["id"].as_i64().unwrap()
}

async fn create_gate_res(
    state: &AppState,
    token: &str,
    kind: &str,
    params: Value,
) -> (StatusCode, Value) {
    send(
        state,
        "POST",
        "/api/v1/admin/marketing/gates",
        Some(token),
        Some(json!({
            "title": kind,
            "description": format!("{kind} gate"),
            "kind": kind,
            "params": params
        })),
    )
    .await
}

async fn create_gate(state: &AppState, token: &str, kind: &str, params: Value) -> i64 {
    let (st, body) = create_gate_res(state, token, kind, params).await;
    assert_eq!(st, StatusCode::OK, "create gate: {body}");
    body["gate"]["id"].as_i64().unwrap()
}

async fn create_task(
    state: &AppState,
    token: &str,
    conditions: Value,
    item_id: i64,
    extra: Value,
) -> (StatusCode, Value) {
    // WO-166 令③:条件统一归门槛;测试沿用旧 conditions 形状,helper 逐条建门槛后引用。
    let mut gate_ids = Vec::new();
    for c in conditions.as_array().cloned().unwrap_or_default() {
        let mut kind = c["driver"].as_str().unwrap_or("").to_string();
        if kind == "bind_provider" {
            kind = "provider_bound".into();
        }
        let params = c.get("params").cloned().unwrap_or(json!({}));
        gate_ids.push(create_gate(state, token, &kind, params).await);
    }
    let mut body = json!({
        "title": "测试任务",
        "gate_ids": gate_ids,
        "item_ids": [item_id],
    });
    if let (Some(obj), Some(extra)) = (body.as_object_mut(), extra.as_object()) {
        for (k, v) in extra {
            obj.insert(k.clone(), v.clone());
        }
    }
    send(
        state,
        "POST",
        "/api/v1/admin/marketing/tasks",
        Some(token),
        Some(body),
    )
    .await
}

async fn claim(state: &AppState, token: &str, task_id: i64) -> (StatusCode, Value) {
    send(
        state,
        "POST",
        &format!("/api/v1/rewards/tasks/{task_id}/claim"),
        Some(token),
        None,
    )
    .await
}

async fn seed_credential_instance(pool: &sqlx::SqlitePool, user_id: &str) -> String {
    let channel_id: i64 =
        sqlx::query_scalar("INSERT INTO channels (slug) VALUES ('test-cred') RETURNING id")
            .fetch_one(pool)
            .await
            .unwrap();
    let cc_id: i64 = sqlx::query_scalar(
        "INSERT INTO channel_credentials (channel_id, label, key_cipher, key_hint) \
         VALUES (?, 'test', X'00', '') RETURNING id",
    )
    .bind(channel_id)
    .fetch_one(pool)
    .await
    .unwrap();
    let instance_uid = "pi_test_credential_task";
    let instance_id: i64 = sqlx::query_scalar(
        "INSERT INTO provider_instances \
         (instance_uid, slug, display_name, driver_name, channel_id, config, created_at, updated_at) \
         VALUES (?, 'test-cred', 'Test Credential', 'custom', ?, '{}', 0, 0) RETURNING id",
    )
    .bind(instance_uid)
    .bind(channel_id)
    .fetch_one(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO provider_credentials \
         (credential_uid, instance_id, channel_credential_id, submitter_user_id, auth_method, \
          validated_at, visibility, created_at, updated_at) \
         VALUES ('crd_test', ?, ?, ?, 'api_key', 1, 'public', 0, 0)",
    )
    .bind(instance_id)
    .bind(cc_id)
    .bind(user_id)
    .execute(pool)
    .await
    .unwrap();
    instance_uid.to_string()
}

#[tokio::test]
async fn admin_crud_and_bind_task_claim_issues_card_once() {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, String::new());
    let (admin_id, user_id) = seed_users(&pool).await;
    let admin = access_token(&state, &admin_id);
    let user = access_token(&state, &user_id);
    let vm = seed_model(&pool, "rm").await;

    sqlx::query("INSERT OR IGNORE INTO oauth_providers (provider, is_enabled, updated_at) VALUES ('github', 1, 1)")
        .execute(&pool)
        .await
        .unwrap();
    let item = create_item(&state, &admin, "测试额度卡", vm).await;
    let (st, body) = create_task(
        &state,
        &admin,
        json!([{ "driver": "bind_provider", "params": { "provider": "github" } }]),
        item,
        json!({}),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "create task: {body}");
    let task = body["task"]["id"].as_i64().unwrap();

    // 未绑定 ⇒ 422(且零领取行)
    let (st, body) = claim(&state, &user, task).await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"]["code"], "reward_not_achieved");
    let claims: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM reward_claims")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(claims, 0);

    // 绑定后领取 ⇒ 发卡
    sqlx::query(
        "INSERT INTO user_oauth_identities (user_id, provider, provider_account_id, provider_username, created_at) \
         VALUES (?, 'github', '42', 'alice', 1)",
    )
    .bind(&user_id)
    .execute(&pool)
    .await
    .unwrap();
    let (st, body) = claim(&state, &user, task).await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let card_uid = body["cards"][0]["card_uid"].as_str().unwrap().to_string();
    assert_eq!(body["cards"][0]["tokens_total"], 1000);

    // 重复领取 ⇒ 409;任务列表 claimed=true 且条件已通过
    let (st, body) = claim(&state, &user, task).await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(body["error"]["code"], "reward_already_claimed");
    let (st, list) = send(&state, "GET", "/api/v1/rewards/tasks", Some(&user), None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(list["data"][0]["claimed"], true);
    assert_eq!(list["data"][0]["gates"][0]["passed"], true);
    assert_eq!(list["data"][0]["rewards"][0]["title"], "测试额度卡");

    // 卡列表 + 详情
    let (st, cards) = send(&state, "GET", "/api/v1/rewards/cards", Some(&user), None).await;
    assert_eq!(st, StatusCode::OK, "{cards}");
    assert_eq!(cards["total"], 1);
    assert_eq!(cards["data"][0]["status"], "active");
    assert_eq!(cards["data"][0]["models"][0]["id"], vm);
    assert_eq!(cards["data"][0]["card_uid"], card_uid);
    let card_id = cards["data"][0]["id"].as_i64().unwrap();

    // 消费审计轨
    sqlx::query(
        "INSERT INTO quota_card_usage (card_id, request_id, virtual_model_id, tokens, covered_micros, created_at) \
         VALUES (?, 'req-x', ?, 10, 500, 100)",
    )
    .bind(card_id)
    .bind(vm)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("UPDATE quota_cards SET tokens_used = 10 WHERE id = ?")
        .bind(card_id)
        .execute(&pool)
        .await
        .unwrap();
    let (st, detail) = send(
        &state,
        "GET",
        &format!("/api/v1/rewards/cards/{card_id}"),
        Some(&user),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{detail}");
    assert_eq!(detail["card"]["tokens_used"], 10);
    assert_eq!(detail["card"]["tokens_remaining"], 990);
    assert_eq!(detail["usage_total"], 1);
    assert_eq!(detail["usage"][0]["covered_micros"], 500);

    // 管理台账
    let (st, claims) = send(
        &state,
        "GET",
        "/api/v1/admin/marketing/claims",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(claims["total"], 1);
    assert!(claims["data"][0]["source_code"]
        .as_str()
        .unwrap()
        .starts_with("tk_"));
    assert_eq!(claims["data"][0]["source_kind"], "task");
    let (st, cards) = send(
        &state,
        "GET",
        "/api/v1/admin/marketing/cards",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(cards["total"], 1);
    assert_eq!(cards["data"][0]["username"], "alice");

    // 非管理员访问管理面 ⇒ 403
    let (st, _) = send(
        &state,
        "GET",
        "/api/v1/admin/marketing/tasks",
        Some(&user),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn multi_repo_multi_model_conditions_stay_atomic() {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, String::new());
    let (admin_id, _) = seed_users(&pool).await;
    let admin = access_token(&state, &admin_id);
    let vm1 = seed_model(&pool, "multi-a").await;
    let vm2 = seed_model(&pool, "multi-b").await;
    let item = create_item(&state, &admin, "多条件卡", vm1).await;
    let (st, body) = create_task(
        &state,
        &admin,
        json!([
            { "driver": "github_star", "params": { "repo": "lioisme/hermes-router" } },
            { "driver": "github_star", "params": { "repo": "lioisme/hermes-core" } },
            { "driver": "token_usage", "params": { "tokens": 5000, "model_id": vm1 } },
            { "driver": "token_usage", "params": { "tokens": 5000, "model_id": vm2 } }
        ]),
        item,
        json!({}),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let task = body["task"]["id"].as_i64().unwrap();
    let (st, list) = send(
        &state,
        "GET",
        "/api/v1/admin/marketing/tasks",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let row = list["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == task)
        .unwrap();
    assert_eq!(row["gates"].as_array().unwrap().len(), 4);
    // 条件内无数组(原子性)
    for c in row["gates"].as_array().unwrap() {
        for (_, v) in c["params"].as_object().unwrap() {
            assert!(!v.is_array(), "gate params must stay atomic: {c}");
        }
    }
}

#[tokio::test]
async fn token_client_and_invite_conditions_use_identification_facts() {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, String::new());
    let (admin_id, user_id) = seed_users(&pool).await;
    let admin = access_token(&state, &admin_id);
    let user = access_token(&state, &user_id);
    let vm = seed_model(&pool, "rm2").await;
    let item = create_item(&state, &admin, "事实卡", vm).await;

    // 累计 token(调用轨成功行,终身口径)
    sqlx::query(
        "INSERT INTO usage_call_rollup_hourly \
         (hour_ts, user_id, virtual_model_id, status, total_tokens, calls) VALUES (100, ?, ?, 1, 5000, 2)",
    )
    .bind(&user_id)
    .bind(vm)
    .execute(&pool)
    .await
    .unwrap();
    let (st, body) = create_task(
        &state,
        &admin,
        json!([{ "driver": "token_usage", "params": { "tokens": 5000, "model_id": vm } }]),
        item,
        json!({}),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let token_task = body["task"]["id"].as_i64().unwrap();
    let (st, body) = claim(&state, &user, token_task).await;
    assert_eq!(st, StatusCode::OK, "{body}");

    // 客户端识别键(非 UA 原文)
    sqlx::query(
        "INSERT INTO usage_call_rollup_dim_user_hourly \
         (dim, dim_key, user_id, hour_ts, credential_ownership, calls, total_tokens) \
         VALUES ('client', 'claudecode', ?, 100, 'other', 1, 10)",
    )
    .bind(&user_id)
    .execute(&pool)
    .await
    .unwrap();
    let (st, body) = create_task(
        &state,
        &admin,
        json!([{ "driver": "client_call", "params": { "client": "claudecode" } }]),
        item,
        json!({}),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let client_task = body["task"]["id"].as_i64().unwrap();
    let (st, body) = claim(&state, &user, client_task).await;
    assert_eq!(st, StatusCode::OK, "{body}");

    // 邀请 1 人且被邀人绑定 GitHub
    sqlx::query("INSERT OR IGNORE INTO oauth_providers (provider, is_enabled, updated_at) VALUES ('github', 1, 1)")
        .execute(&pool)
        .await
        .unwrap();
    let invitee = db::users::register_auto(&pool, "bob", Some("bob@x.com"), "hash")
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO invite_relations (inviter_user_id, invitee_user_id, created_at) VALUES (?, ?, 1)",
    )
    .bind(&user_id)
    .bind(&invitee.id)
    .execute(&pool)
    .await
    .unwrap();
    let (st, body) = create_task(
        &state,
        &admin,
        json!([{ "driver": "invite_count", "params": { "count": 1, "provider": "github" } }]),
        item,
        json!({}),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let invite_task = body["task"]["id"].as_i64().unwrap();
    let (st, body) = claim(&state, &user, invite_task).await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    sqlx::query(
        "INSERT INTO user_oauth_identities (user_id, provider, provider_account_id, provider_username, created_at) \
         VALUES (?, 'github', '77', 'bob', 1)",
    )
    .bind(&invitee.id)
    .execute(&pool)
    .await
    .unwrap();
    let (st, body) = claim(&state, &user, invite_task).await;
    assert_eq!(st, StatusCode::OK, "{body}");
}

#[tokio::test]
async fn credential_task_uses_instance_uid_not_numeric_id() {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, String::new());
    let (admin_id, user_id) = seed_users(&pool).await;
    let admin = access_token(&state, &admin_id);
    let user = access_token(&state, &user_id);
    let vm = seed_model(&pool, "rm3").await;
    let item = create_item(&state, &admin, "凭证卡", vm).await;
    let instance_uid = seed_credential_instance(&pool, &user_id).await;
    assert!(instance_uid.starts_with("pi_"));

    let (st, body) = create_task(
        &state,
        &admin,
        json!([{
            "driver": "credential_verified",
            "params": { "instance_uid": instance_uid, "visibility": "public" }
        }]),
        item,
        json!({}),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "credential task create: {body}");
    let task = body["task"]["id"].as_i64().unwrap();
    let (st, body) = claim(&state, &user, task).await;
    assert_eq!(st, StatusCode::OK, "credential task claim: {body}");
}

#[tokio::test]
async fn task_window_and_drop_gates_end_to_end() {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, String::new());
    let (admin_id, user_id) = seed_users(&pool).await;
    let admin = access_token(&state, &admin_id);
    let user = access_token(&state, &user_id);
    let vm = seed_model(&pool, "rm4").await;
    let item = create_item(&state, &admin, "窗口卡", vm).await;

    sqlx::query("INSERT OR IGNORE INTO oauth_providers (provider, is_enabled, updated_at) VALUES ('github', 1, 1)")
        .execute(&pool)
        .await
        .unwrap();
    // 未开始任务:用户列表隐藏 + 领取 422
    let (st, body) = create_task(
        &state,
        &admin,
        json!([{ "driver": "bind_provider", "params": { "provider": "github" } }]),
        item,
        json!({ "starts_at": 4_000_000_000i64, "ends_at": 4_000_100_000i64 }),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let future_task = body["task"]["id"].as_i64().unwrap();
    let (_, list) = send(&state, "GET", "/api/v1/rewards/tasks", Some(&user), None).await;
    assert!(list["data"]
        .as_array()
        .unwrap()
        .iter()
        .all(|r| r["id"] != future_task));
    let (st, body) = claim(&state, &user, future_task).await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"]["code"], "reward_task_not_started");

    // 已结束任务:领取 422
    let (st, body) = create_task(
        &state,
        &admin,
        json!([{ "driver": "bind_provider", "params": { "provider": "github" } }]),
        item,
        json!({ "starts_at": 1, "ends_at": 2 }),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let ended_task = body["task"]["id"].as_i64().unwrap();
    let (st, body) = claim(&state, &user, ended_task).await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"]["code"], "reward_task_ended");

    // 门槛:邮箱门槛通过;平台门槛未过 → 422 reward_gate_not_met;绑定后领取
    let (st, body) = send(
        &state,
        "POST",
        "/api/v1/admin/marketing/gates",
        Some(&admin),
        Some(json!({ "title": "邮箱", "description": "邮箱已验证", "kind": "email_bound", "params": { "verified": true } })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let email_gate = body["gate"]["id"].as_i64().unwrap();
    let (st, body) = send(
        &state,
        "POST",
        "/api/v1/admin/marketing/gates",
        Some(&admin),
        Some(json!({ "title": "GitHub", "description": "已绑定 GitHub", "kind": "provider_bound", "params": { "provider": "github" } })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let provider_gate = body["gate"]["id"].as_i64().unwrap();
    let (st, body) = send(
        &state,
        "POST",
        "/api/v1/admin/marketing/drops",
        Some(&admin),
        Some(json!({
            "title": "投放卡",
            "item_ids": [item],
            "gate_ids": [email_gate, provider_gate],
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let drop = body["drop"]["id"].as_i64().unwrap();
    let (st, body) = send(
        &state,
        "POST",
        &format!("/api/v1/rewards/drops/{drop}/claim"),
        Some(&user),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"]["code"], "reward_gate_not_met");
    let failed = body["failed_gates"].as_array().unwrap();
    assert_eq!(failed.len(), 1, "{body}");
    assert_eq!(failed[0]["kind"], "provider_bound");
    assert!(failed[0]["id"].as_i64().is_some());
    assert!(failed[0]["code"].as_str().unwrap().starts_with("gt_"));
    assert_eq!(failed[0]["title"], "GitHub");
    assert_eq!(failed[0]["progress"]["known"], true);
    assert_eq!(failed[0]["known"], true);
    sqlx::query(
        "INSERT INTO user_oauth_identities (user_id, provider, provider_account_id, provider_username, created_at) \
         VALUES (?, 'github', '88', 'alice', 1)",
    )
    .bind(&user_id)
    .execute(&pool)
    .await
    .unwrap();
    let (st, body) = send(
        &state,
        "POST",
        &format!("/api/v1/rewards/drops/{drop}/claim"),
        Some(&user),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(body["cards"].as_array().unwrap().len(), 1);
    let (_, claims) = send(
        &state,
        "GET",
        "/api/v1/admin/marketing/claims",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(claims["data"][0]["source_kind"], "drop");
}

#[tokio::test]
async fn github_task_without_bound_token_fails_closed() {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, String::new());
    let (admin_id, user_id) = seed_users(&pool).await;
    let admin = access_token(&state, &admin_id);
    let user = access_token(&state, &user_id);
    let vm = seed_model(&pool, "rm5").await;
    let item = create_item(&state, &admin, "Star 卡", vm).await;
    let (st, body) = create_task(
        &state,
        &admin,
        json!([{ "driver": "github_star", "params": { "repo": "lioisme/hermes-router" } }]),
        item,
        json!({}),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let task = body["task"]["id"].as_i64().unwrap();
    let (st, body) = claim(&state, &user, task).await;
    assert_eq!(st, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], "oauth_binding_reauth_required");

    // 令牌回显同样 fail-closed(零行)
    let (st, body) = send(
        &state,
        "POST",
        "/api/v1/rewards/binding-token/reveal",
        Some(&user),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], "oauth_binding_token_missing");

    // 任务页:领取时校验门槛一律可点(claim 端点做权威校验),按钮不再置灰
    let (_, list) = send(&state, "GET", "/api/v1/rewards/tasks", Some(&user), None).await;
    assert_eq!(list["data"][0]["gates"][0]["progress"]["known"], false);
    assert_eq!(list["data"][0]["claimable"], true);
    assert_eq!(list["data"][0]["verification_required"], true);
}

/// 有绑定令牌时:视图模式不阻塞领取,claim 模式用 mock GitHub 做最终校验。
#[tokio::test]
async fn github_task_with_bound_token_verifies_at_claim() {
    use axum::routing::get;
    use tokio::net::TcpListener;

    let _env = GITHUB_ENV_LOCK.lock().await;
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, String::new());
    let (admin_id, user_id) = seed_users(&pool).await;
    let admin = access_token(&state, &admin_id);
    let user = access_token(&state, &user_id);
    let vm = seed_model(&pool, "rm-star-ok").await;
    let item = create_item(&state, &admin, "Star 卡", vm).await;

    let app = axum::Router::new().route(
        "/user/starred/{*repo}",
        get(|| async { StatusCode::NO_CONTENT }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    std::env::set_var("HERMES_ROUTER_GITHUB_API_BASE", format!("http://{addr}"));

    let secret = state.master_secret();
    hermes_router_oauth::binding_token::store(
        &pool,
        &user_id,
        "github",
        "test-token",
        &secret,
        hermes_core_data::epoch::TimeStamp::now().epoch(),
    )
    .await
    .unwrap();

    let (st, body) = create_task(
        &state,
        &admin,
        json!([{ "driver": "github_star", "params": { "repo": "lioisme/hermes-router" } }]),
        item,
        json!({}),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let task = body["task"]["id"].as_i64().unwrap();

    let (_, list) = send(&state, "GET", "/api/v1/rewards/tasks", Some(&user), None).await;
    let row = &list["data"][0];
    assert_eq!(row["claimable"], json!(true), "{list}");
    assert_eq!(row["verification_required"], json!(true), "{list}");
    assert_eq!(row["gates"][0]["progress"]["known"], json!(false), "{list}");

    let (st, body) = claim(&state, &user, task).await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert!(body["cards"].as_array().is_some_and(|a| !a.is_empty()));

    std::env::remove_var("HERMES_ROUTER_GITHUB_API_BASE");
    handle.abort();
}

/// 403（限流/风控/权限不足）不得销毁绑定令牌；领取返回 502 可重试。
#[tokio::test]
async fn github_star_rate_limit_keeps_binding_token() {
    use axum::routing::get;
    use tokio::net::TcpListener;

    let _env = GITHUB_ENV_LOCK.lock().await;
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, String::new());
    let (admin_id, user_id) = seed_users(&pool).await;
    let admin = access_token(&state, &admin_id);
    let user = access_token(&state, &user_id);
    let vm = seed_model(&pool, "rm-star-403").await;
    let item = create_item(&state, &admin, "Star 卡", vm).await;
    let app = axum::Router::new().route(
        "/user/starred/{*repo}",
        get(|| async { StatusCode::FORBIDDEN }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    std::env::set_var("HERMES_ROUTER_GITHUB_API_BASE", format!("http://{addr}"));

    let secret = state.master_secret();
    hermes_router_oauth::binding_token::store(
        &pool,
        &user_id,
        "github",
        "still-valid-token",
        &secret,
        hermes_core_data::epoch::TimeStamp::now().epoch(),
    )
    .await
    .unwrap();
    let (st, body) = create_task(
        &state,
        &admin,
        json!([{ "driver": "github_star", "params": { "repo": "lioisme/hermes-router" } }]),
        item,
        json!({}),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let task = body["task"]["id"].as_i64().unwrap();
    let (st, body) = claim(&state, &user, task).await;
    assert_eq!(st, StatusCode::BAD_GATEWAY, "{body}");
    assert_eq!(body["error"]["code"], "reward_star_check_failed");
    let kept = hermes_router_oauth::binding_token::load(&pool, &user_id, "github", &secret)
        .await
        .unwrap();
    assert_eq!(kept.as_deref(), Some("still-valid-token"));

    std::env::remove_var("HERMES_ROUTER_GITHUB_API_BASE");
    handle.abort();
}

/// 401 才是令牌失效：删除坏行并引导重新授权。
#[tokio::test]
async fn github_star_401_requires_reauth_and_clears_token() {
    use axum::routing::get;
    use tokio::net::TcpListener;

    let _env = GITHUB_ENV_LOCK.lock().await;
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, String::new());
    let (admin_id, user_id) = seed_users(&pool).await;
    let admin = access_token(&state, &admin_id);
    let user = access_token(&state, &user_id);
    let vm = seed_model(&pool, "rm-star-401").await;
    let item = create_item(&state, &admin, "Star 卡", vm).await;
    let app = axum::Router::new().route(
        "/user/starred/{*repo}",
        get(|| async { StatusCode::UNAUTHORIZED }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    std::env::set_var("HERMES_ROUTER_GITHUB_API_BASE", format!("http://{addr}"));

    let secret = state.master_secret();
    hermes_router_oauth::binding_token::store(
        &pool,
        &user_id,
        "github",
        "revoked-token",
        &secret,
        hermes_core_data::epoch::TimeStamp::now().epoch(),
    )
    .await
    .unwrap();
    let (st, body) = create_task(
        &state,
        &admin,
        json!([{ "driver": "github_star", "params": { "repo": "lioisme/hermes-router" } }]),
        item,
        json!({}),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let task = body["task"]["id"].as_i64().unwrap();
    let (st, body) = claim(&state, &user, task).await;
    assert_eq!(st, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], "oauth_binding_reauth_required");
    let cleared = hermes_router_oauth::binding_token::load(&pool, &user_id, "github", &secret)
        .await
        .unwrap();
    assert_eq!(cleared, None);

    std::env::remove_var("HERMES_ROUTER_GITHUB_API_BASE");
    handle.abort();
}

#[tokio::test]
async fn hot_path_queries_are_indexed() {
    let (pool, _dir) = setup_db().await;
    let plan_text = |rows: Vec<(i64, i64, i64, String)>| {
        rows.into_iter()
            .map(|r| r.3)
            .collect::<Vec<_>>()
            .join(" | ")
    };
    // ① 额度卡命中(准入两次点查 + 结算同事务一次)
    let plan = sqlx::query_as::<_, (i64, i64, i64, String)>(
        "EXPLAIN QUERY PLAN SELECT c.id, c.tokens_total - c.tokens_used AS remaining \
         FROM quota_cards c JOIN quota_card_models m ON m.card_id = c.id \
         WHERE c.user_id = ?1 AND m.virtual_model_id = ?2 \
           AND c.revoked_at IS NULL AND c.tokens_used < c.tokens_total \
           AND c.valid_from <= ?3 AND (c.expires_at IS NULL OR c.expires_at > ?3) \
         ORDER BY COALESCE(c.expires_at, 9223372036854775807) ASC, c.id ASC LIMIT 1",
    )
    .bind("u1")
    .bind(1)
    .bind(0)
    .fetch_all(&pool)
    .await
    .unwrap();
    let text = plan_text(plan);
    assert!(text.contains("USING INDEX"), "expected index use: {text}");
    assert!(
        !text.contains("SCAN quota_cards"),
        "table scan on quota_cards: {text}"
    );

    // ② 累计 Token(调用轨,索引 (user_id,hour_ts))
    let plan = sqlx::query_as::<_, (i64, i64, i64, String)>(
        "EXPLAIN QUERY PLAN SELECT COALESCE(SUM(total_tokens), 0) \
         FROM usage_call_rollup_hourly WHERE user_id = ? AND status = 1",
    )
    .bind("u1")
    .fetch_all(&pool)
    .await
    .unwrap();
    let text = plan_text(plan);
    assert!(
        text.contains("idx_call_rollup_user") || text.contains("USING INDEX"),
        "expected index use: {text}"
    );

    // ③ 客户端识别键存在性(gen 12 新索引 (dim,user,key))
    let plan = sqlx::query_as::<_, (i64, i64, i64, String)>(
        "EXPLAIN QUERY PLAN SELECT EXISTS(SELECT 1 FROM usage_call_rollup_dim_user_hourly \
         WHERE dim = 'client' AND user_id = ? AND dim_key = ? AND calls > 0)",
    )
    .bind("u1")
    .bind("claudecode")
    .fetch_all(&pool)
    .await
    .unwrap();
    let text = plan_text(plan);
    assert!(
        text.contains("USING INDEX") || text.contains("USING PRIMARY KEY"),
        "expected index use: {text}"
    );
}

#[tokio::test]
async fn reward_config_validation_rejects_bad_shapes() {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, String::new());
    let (admin_id, _) = seed_users(&pool).await;
    let admin = access_token(&state, &admin_id);
    let vm = seed_model(&pool, "rm6").await;

    for conditions in [
        json!([]),
        json!([{ "driver": "unknown_kind", "params": {} }]),
        json!([{ "driver": "bind_provider", "params": { "provider": "" } }]),
        json!([{ "driver": "github_star", "params": { "repo": "no-slash" } }]),
        json!([{ "driver": "token_usage", "params": { "tokens": 0 } }]),
        json!([{ "driver": "invite_count", "params": { "count": 0 } }]),
        // 旧数值实例 id 形态 = 未知字段,必须被拒
        json!([{ "driver": "credential_verified", "params": { "instance_ids": [1] } }]),
        json!([{ "driver": "bind_provider", "params": { "provider": "github", "extra": 1 } }]),
    ] {
        // 空条件 = 任务零门槛 ⇒ 422;其余 = 门槛创建即 422(条件域唯一入口)。
        if conditions.as_array().is_some_and(|a| a.is_empty()) {
            let (st, body) = create_task(&state, &admin, conditions, 0, json!({})).await;
            assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
            continue;
        }
        let c = &conditions[0];
        let mut kind = c["driver"].as_str().unwrap().to_string();
        if kind == "bind_provider" {
            kind = "provider_bound".into();
        }
        let (st, body) = create_gate_res(&state, &admin, &kind, c["params"].clone()).await;
        assert_eq!(
            st,
            StatusCode::UNPROCESSABLE_ENTITY,
            "conditions should be rejected: {body}"
        );
    }

    // 模型不存在
    let (st, body) = send(
        &state,
        "POST",
        "/api/v1/admin/marketing/items",
        Some(&admin),
        Some(json!({ "title": "bad", "tokens": 10, "valid_days": 1, "model_ids": [999999] })),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"]["code"], "invalid_reward_model");
    // 奖励项名称必填
    let (st, body) = send(
        &state,
        "POST",
        "/api/v1/admin/marketing/items",
        Some(&admin),
        Some(json!({ "title": " ", "tokens": 10, "valid_days": 1, "model_ids": [vm] })),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"]["code"], "invalid_reward_config");
    // 同参创建各自获得新 id
    let a = create_item(&state, &admin, "ok", vm).await;
    let b = create_item(&state, &admin, "ok", vm).await;
    assert_ne!(a, b, "同参创建应各自获得新 id");
}

/// v25 三类限额端到端:global → per-user → daily;NULL = 不限。
#[tokio::test]
async fn reward_limits_total_per_user_daily_end_to_end() {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, String::new());
    let (admin_id, user_id) = seed_users(&pool).await;
    let admin = access_token(&state, &admin_id);
    let alice = access_token(&state, &user_id);
    let bob = db::users::register_auto(&pool, "bob", Some("bob@x.com"), "hash")
        .await
        .unwrap();
    let bob_token = access_token(&state, &bob.id);
    let carol = db::users::register_auto(&pool, "carol", Some("carol@x.com"), "hash")
        .await
        .unwrap();
    let carol_token = access_token(&state, &carol.id);
    let vm = seed_model(&pool, "rm-limits").await;
    let item = create_item(&state, &admin, "限额卡", vm).await;

    // daily 单限:同日第二次 409。
    let (st, body) = create_task(
        &state,
        &admin,
        json!([{ "driver": "email_bound", "params": {} }]),
        item,
        json!({ "daily_limit": 1, "title": "每日任务" }),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let daily_task = body["task"]["id"].as_i64().unwrap();
    let (st, body) = claim(&state, &alice, daily_task).await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let (st, body) = claim(&state, &alice, daily_task).await;
    assert_eq!(st, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], "reward_daily_limit_reached");

    // total + per-user + daily 叠加。
    let (st, body) = create_task(
        &state,
        &admin,
        json!([{ "driver": "email_bound", "params": {} }]),
        item,
        json!({
            "title": "双限任务",
            "total_limit": 2,
            "per_user_limit": 1,
            "daily_limit": 1,
        }),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let limited_task = body["task"]["id"].as_i64().unwrap();
    let (st, body) = claim(&state, &alice, limited_task).await;
    assert_eq!(st, StatusCode::OK, "{body}");
    // per-user 先于 daily:同一用户第二次 = per-user。
    let (st, body) = claim(&state, &alice, limited_task).await;
    assert_eq!(st, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], "reward_per_user_limit_reached");
    let (st, body) = claim(&state, &bob_token, limited_task).await;
    assert_eq!(st, StatusCode::OK, "global 上限 2 内第二人可领: {body}");
    // global 先于 per-user/daily:第三人 = total。
    let (st, body) = claim(&state, &carol_token, limited_task).await;
    assert_eq!(st, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], "reward_total_limit_reached");

    // 用户面限额展示;carol 无领取但全局已满 ⇒ claimed。
    let (_, list) = send(&state, "GET", "/api/v1/rewards/tasks", Some(&alice), None).await;
    let row = list["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == limited_task)
        .unwrap();
    assert_eq!(row["total_limit"], 2);
    assert_eq!(row["per_user_limit"], 1);
    assert_eq!(row["claimed_total"], 2);
    assert_eq!(row["per_user_claimed"], 1);
    assert_eq!(row["total_remaining"], 0);
    assert_eq!(row["per_user_remaining"], 0);
    assert_eq!(row["claimed"], true);
    assert_eq!(row["claimable"], false);
    let (_, list) = send(
        &state,
        "GET",
        "/api/v1/rewards/tasks",
        Some(&carol_token),
        None,
    )
    .await;
    let row = list["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == limited_task)
        .unwrap();
    assert_eq!(row["per_user_claimed"], 0);
    assert_eq!(row["per_user_remaining"], 1);
    assert_eq!(row["total_remaining"], 0);
    assert_eq!(row["claimed"], true);

    // 管理面限额 + 累计领取。
    let (_, list) = send(
        &state,
        "GET",
        "/api/v1/admin/marketing/tasks",
        Some(&admin),
        None,
    )
    .await;
    let row = list["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == limited_task)
        .unwrap();
    assert_eq!(row["total_limit"], 2);
    assert_eq!(row["per_user_limit"], 1);
    assert_eq!(row["claimed_total"], 2);

    // 投放同类限额。
    let (st, body) = send(
        &state,
        "POST",
        "/api/v1/admin/marketing/drops",
        Some(&admin),
        Some(json!({
            "title": "限额投放",
            "item_ids": [item],
            "total_limit": 1,
            "per_user_limit": 1,
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let drop = body["drop"]["id"].as_i64().unwrap();
    let (st, body) = send(
        &state,
        "POST",
        &format!("/api/v1/rewards/drops/{drop}/claim"),
        Some(&alice),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let (st, body) = send(
        &state,
        "POST",
        &format!("/api/v1/rewards/drops/{drop}/claim"),
        Some(&bob_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], "reward_total_limit_reached");
    let (_, list) = send(&state, "GET", "/api/v1/rewards/drops", Some(&alice), None).await;
    let row = list["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == drop)
        .unwrap();
    assert_eq!(row["total_limit"], 1);
    assert_eq!(row["per_user_limit"], 1);
    assert_eq!(row["claimed_total"], 1);
    assert_eq!(row["per_user_claimed"], 1);
    assert_eq!(row["total_remaining"], 0);
    assert_eq!(row["per_user_remaining"], 0);
    let (_, list) = send(
        &state,
        "GET",
        "/api/v1/admin/marketing/drops",
        Some(&admin),
        None,
    )
    .await;
    let row = list["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == drop)
        .unwrap();
    assert_eq!(row["total_limit"], 1);
    assert_eq!(row["per_user_limit"], 1);
    assert_eq!(row["claimed_total"], 1);
}

/// v25 `invited` 门槛:被邀请注册的用户通过;未受邀返回结构化 failed_gates。
#[tokio::test]
async fn invited_gate_checks_invite_relation() {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, String::new());
    let (admin_id, user_id) = seed_users(&pool).await;
    let admin = access_token(&state, &admin_id);
    let alice = access_token(&state, &user_id);
    let vm = seed_model(&pool, "rm-invited").await;
    let item = create_item(&state, &admin, "受邀卡", vm).await;
    let (st, body) = create_gate_res(&state, &admin, "invited", json!({})).await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let gate = body["gate"]["id"].as_i64().unwrap();
    let (st, body) = send(
        &state,
        "POST",
        "/api/v1/admin/marketing/tasks",
        Some(&admin),
        Some(json!({ "title": "受邀任务", "gate_ids": [gate], "item_ids": [item] })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let task = body["task"]["id"].as_i64().unwrap();

    let (st, body) = claim(&state, &alice, task).await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"]["code"], "reward_not_achieved");
    let failed = body["failed_gates"].as_array().unwrap();
    assert_eq!(failed.len(), 1, "{body}");
    assert_eq!(failed[0]["id"], gate);
    assert_eq!(failed[0]["kind"], "invited");
    assert_eq!(failed[0]["title"], "invited");
    assert_eq!(failed[0]["params"], json!({}));
    assert_eq!(failed[0]["progress"]["current"], 0);
    assert_eq!(failed[0]["progress"]["target"], 1);
    assert_eq!(failed[0]["progress"]["known"], true);
    assert_eq!(failed[0]["known"], true);

    sqlx::query(
        "INSERT INTO invite_relations (inviter_user_id, invitee_user_id, created_at) VALUES (?, ?, 1)",
    )
    .bind(&admin_id)
    .bind(&user_id)
    .execute(&pool)
    .await
    .unwrap();
    let (st, body) = claim(&state, &alice, task).await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(body["cards"].as_array().unwrap().len(), 1);

    // 门槛说明全链路(用户行)。
    let (_, list) = send(&state, "GET", "/api/v1/rewards/tasks", Some(&alice), None).await;
    let row = list["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == task)
        .unwrap();
    assert_eq!(row["gates"][0]["description"], "invited gate");
}

/// v25 门槛说明:新建/更新必填;存量空说明读取允许。
#[tokio::test]
async fn gate_description_is_required_on_write() {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, String::new());
    let (admin_id, _) = seed_users(&pool).await;
    let admin = access_token(&state, &admin_id);

    for body in [
        json!({ "title": "无说明", "kind": "email_bound", "params": {} }),
        json!({ "title": "空说明", "description": "   ", "kind": "email_bound", "params": {} }),
    ] {
        let (st, resp) = send(
            &state,
            "POST",
            "/api/v1/admin/marketing/gates",
            Some(&admin),
            Some(body),
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{resp}");
        assert_eq!(resp["error"]["code"], "invalid_reward_config");
        assert_eq!(resp["error"]["param"], "description");
    }

    let (st, body) = create_gate_res(&state, &admin, "email_bound", json!({})).await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let gate = body["gate"]["id"].as_i64().unwrap();
    let (_, list) = send(
        &state,
        "GET",
        "/api/v1/admin/marketing/gates",
        Some(&admin),
        None,
    )
    .await;
    let row = list["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == gate)
        .unwrap();
    assert_eq!(row["description"], "email_bound gate");

    // 更新缺说明 ⇒ 422;带说明 ⇒ 200。
    let (st, resp) = send(
        &state,
        "PATCH",
        &format!("/api/v1/admin/marketing/gates/{gate}"),
        Some(&admin),
        Some(json!({ "title": "更新", "kind": "email_bound", "params": {} })),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{resp}");
    assert_eq!(resp["error"]["param"], "description");
    let (st, resp) = send(
        &state,
        "PATCH",
        &format!("/api/v1/admin/marketing/gates/{gate}"),
        Some(&admin),
        Some(json!({
            "title": "更新",
            "description": "更新后的说明",
            "kind": "email_bound",
            "params": {},
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{resp}");

    // 存量空说明行:读取不校验,原样返回。
    sqlx::query("UPDATE reward_gates SET description = '' WHERE id = ?")
        .bind(gate)
        .execute(&pool)
        .await
        .unwrap();
    let (st, list) = send(
        &state,
        "GET",
        "/api/v1/admin/marketing/gates",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let row = list["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == gate)
        .unwrap();
    assert_eq!(row["description"], "");
}

/// v25 创建/更新校验:任务门槛+奖励+标题;投放奖励;停用/软删引用;0 限额。
#[tokio::test]
async fn reward_config_requires_enabled_references() {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, String::new());
    let (admin_id, _) = seed_users(&pool).await;
    let admin = access_token(&state, &admin_id);
    let vm = seed_model(&pool, "rm-config").await;
    let gate = create_gate(&state, &admin, "email_bound", json!({})).await;
    let item = create_item(&state, &admin, "配置卡", vm).await;

    let task_body = |gate_ids: Value, item_ids: Value, extra: Value| {
        let mut body = json!({
            "title": "配置任务",
            "gate_ids": gate_ids,
            "item_ids": item_ids,
        });
        if let (Some(obj), Some(extra)) = (body.as_object_mut(), extra.as_object()) {
            for (k, v) in extra {
                obj.insert(k.clone(), v.clone());
            }
        }
        body
    };
    for (body, param) in [
        (task_body(json!([]), json!([item]), json!({})), "gate_ids"),
        (task_body(json!([gate]), json!([]), json!({})), "item_ids"),
        (
            task_body(json!([gate]), json!([item]), json!({ "title": "  " })),
            "title",
        ),
        (
            task_body(json!([gate]), json!([item]), json!({ "total_limit": 0 })),
            "total_limit",
        ),
        (
            task_body(json!([gate]), json!([item]), json!({ "per_user_limit": 0 })),
            "per_user_limit",
        ),
    ] {
        let (st, resp) = send(
            &state,
            "POST",
            "/api/v1/admin/marketing/tasks",
            Some(&admin),
            Some(body),
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{resp}");
        assert_eq!(resp["error"]["code"], "invalid_reward_config");
        assert_eq!(resp["error"]["param"], param);
    }

    // 投放:奖励必填,门槛可为空。
    let (st, resp) = send(
        &state,
        "POST",
        "/api/v1/admin/marketing/drops",
        Some(&admin),
        Some(json!({ "title": "空投放", "item_ids": [] })),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{resp}");
    assert_eq!(resp["error"]["param"], "item_ids");
    let (st, resp) = send(
        &state,
        "POST",
        "/api/v1/admin/marketing/drops",
        Some(&admin),
        Some(json!({ "title": "无门槛投放", "item_ids": [item], "total_limit": 0 })),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{resp}");
    assert_eq!(resp["error"]["param"], "total_limit");
    let (st, resp) = send(
        &state,
        "POST",
        "/api/v1/admin/marketing/drops",
        Some(&admin),
        Some(json!({ "title": "无门槛投放", "item_ids": [item] })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{resp}");

    // 停用引用 ⇒ 422(param 指向引用字段,message 可读)。
    let disabled_item = create_item(&state, &admin, "停用卡", vm).await;
    let (st, _) = send(
        &state,
        "POST",
        "/api/v1/admin/marketing/items/batch",
        Some(&admin),
        Some(json!({ "ids": [disabled_item], "op": "disable" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let (st, resp) = send(
        &state,
        "POST",
        "/api/v1/admin/marketing/tasks",
        Some(&admin),
        Some(task_body(json!([gate]), json!([disabled_item]), json!({}))),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{resp}");
    assert_eq!(resp["error"]["param"], "item_ids");
    assert!(
        resp["error"]["message"]
            .as_str()
            .unwrap()
            .contains("disabled"),
        "{resp}"
    );

    let disabled_gate = create_gate(&state, &admin, "email_bound", json!({})).await;
    let (st, _) = send(
        &state,
        "POST",
        "/api/v1/admin/marketing/gates/batch",
        Some(&admin),
        Some(json!({ "ids": [disabled_gate], "op": "disable" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let (st, resp) = send(
        &state,
        "POST",
        "/api/v1/admin/marketing/tasks",
        Some(&admin),
        Some(task_body(json!([disabled_gate]), json!([item]), json!({}))),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{resp}");
    assert_eq!(resp["error"]["param"], "gate_ids");
    assert!(
        resp["error"]["message"]
            .as_str()
            .unwrap()
            .contains("disabled"),
        "{resp}"
    );

    // 软删引用同样拒绝。
    let deleted_item = create_item(&state, &admin, "已删卡", vm).await;
    let (st, _) = send(
        &state,
        "DELETE",
        &format!("/api/v1/admin/marketing/items/{deleted_item}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let (st, resp) = send(
        &state,
        "POST",
        "/api/v1/admin/marketing/tasks",
        Some(&admin),
        Some(task_body(json!([gate]), json!([deleted_item]), json!({}))),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{resp}");
    assert_eq!(resp["error"]["param"], "item_ids");
}

/// 十种条件驱动均可创建(含 v25 `invited` 无参数门槛)。
#[tokio::test]
async fn all_ten_gate_kinds_are_creatable() {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, String::new());
    let (admin_id, user_id) = seed_users(&pool).await;
    let admin = access_token(&state, &admin_id);

    sqlx::query("INSERT OR IGNORE INTO oauth_providers (provider, is_enabled, updated_at) VALUES ('github', 1, 1)")
        .execute(&pool)
        .await
        .unwrap();
    let instance_uid = seed_credential_instance(&pool, &user_id).await;

    let kinds = [
        ("provider_bound", json!({ "provider": "github" })),
        ("github_star", json!({ "repo": "lioisme/hermes-router" })),
        ("client_call", json!({ "client": "claudecode" })),
        (
            "credential_verified",
            json!({ "instance_uid": instance_uid }),
        ),
        ("token_usage", json!({ "tokens": 1000 })),
        ("invite_count", json!({ "count": 1 })),
        ("email_bound", json!({})),
        ("account_age", json!({ "days": 7 })),
        ("activity", json!({ "calls": 1, "window_days": 30 })),
        ("invited", json!({})),
    ];
    for (kind, params) in kinds {
        let (st, body) = create_gate_res(&state, &admin, kind, params).await;
        assert_eq!(st, StatusCode::OK, "{kind}: {body}");
    }

    let (st, body) = send(
        &state,
        "GET",
        "/api/v1/admin/marketing/condition-drivers",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(body["total"], 10);
    let registered: Vec<&str> = body["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["kind"].as_str().unwrap())
        .collect();
    for kind in [
        "provider_bound",
        "github_star",
        "client_call",
        "credential_verified",
        "token_usage",
        "invite_count",
        "email_bound",
        "account_age",
        "activity",
        "invited",
    ] {
        assert!(registered.contains(&kind), "缺 {kind}: {body}");
    }
}

/// 门槛参数必须保持原子标量：数组载荷（旧前端形态）一律 422。
#[tokio::test]
async fn scalar_gate_rejects_array_params() {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, String::new());
    let (admin_id, _) = seed_users(&pool).await;
    let admin = access_token(&state, &admin_id);
    for (kind, params) in [
        ("github_star", json!({ "repo": ["a/b"] })),
        ("provider_bound", json!({ "provider": ["github"] })),
        ("client_call", json!({ "client": ["claudecode"] })),
        ("token_usage", json!({ "tokens": 1000, "model_id": [1] })),
    ] {
        let (st, body) = create_gate_res(&state, &admin, kind, params).await;
        assert_eq!(
            st,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{kind} 数组载荷必须拒绝: {body}"
        );
    }
}

/// 多奖励:任务/投放返回全部奖励,领取一次发多张卡;管理摘要字段完整。
#[tokio::test]
async fn multi_rewards_are_all_listed_and_issued() {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, String::new());
    let (admin_id, user_id) = seed_users(&pool).await;
    let admin = access_token(&state, &admin_id);
    let alice = access_token(&state, &user_id);
    let bob = db::users::register_auto(&pool, "bob", Some("bob@x.com"), "hash")
        .await
        .unwrap();
    let bob_token = access_token(&state, &bob.id);
    let vm = seed_model(&pool, "rm-multi").await;
    let item_a = create_item(&state, &admin, "奖励 A", vm).await;
    let item_b = create_item(&state, &admin, "奖励 B", vm).await;
    let gate = create_gate(&state, &admin, "email_bound", json!({})).await;

    let (st, body) = send(
        &state,
        "POST",
        "/api/v1/admin/marketing/tasks",
        Some(&admin),
        Some(json!({
            "title": "双奖励任务",
            "gate_ids": [gate],
            "item_ids": [item_a, item_b],
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let task = body["task"]["id"].as_i64().unwrap();
    let (st, body) = claim(&state, &alice, task).await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let titles: Vec<&str> = body["cards"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["title"].as_str().unwrap())
        .collect();
    assert_eq!(titles.len(), 2, "{body}");
    assert!(titles.contains(&"奖励 A") && titles.contains(&"奖励 B"));

    let (_, list) = send(&state, "GET", "/api/v1/rewards/tasks", Some(&alice), None).await;
    let row = list["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == task)
        .unwrap();
    let rewards = row["rewards"].as_array().unwrap();
    assert_eq!(rewards.len(), 2);
    for reward in rewards {
        assert!(reward["stock_used"].as_i64().is_some(), "{reward}");
        assert!(reward["is_enabled"].as_bool().is_some(), "{reward}");
        assert_eq!(reward["models"].as_array().unwrap().len(), 1);
    }

    // 管理摘要:同样两条奖励且字段完整。
    let (_, list) = send(
        &state,
        "GET",
        "/api/v1/admin/marketing/tasks",
        Some(&admin),
        None,
    )
    .await;
    let row = list["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == task)
        .unwrap();
    let items = row["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    for item in items {
        assert!(item["stock_used"].as_i64().is_some(), "{item}");
        assert!(item["is_enabled"].as_bool().is_some(), "{item}");
        assert_eq!(item["models"].as_array().unwrap().len(), 1);
    }

    // 投放多奖励:一次领取两张卡,列表返回两条。
    let (st, body) = send(
        &state,
        "POST",
        "/api/v1/admin/marketing/drops",
        Some(&admin),
        Some(json!({ "title": "双奖励投放", "item_ids": [item_a, item_b] })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let drop = body["drop"]["id"].as_i64().unwrap();
    let (st, body) = send(
        &state,
        "POST",
        &format!("/api/v1/rewards/drops/{drop}/claim"),
        Some(&bob_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(body["cards"].as_array().unwrap().len(), 2);
    let (_, list) = send(
        &state,
        "GET",
        "/api/v1/rewards/drops",
        Some(&bob_token),
        None,
    )
    .await;
    let row = list["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == drop)
        .unwrap();
    assert_eq!(row["rewards"].as_array().unwrap().len(), 2);
}
