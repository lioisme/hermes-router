//! 管理端点端到端:CRUD + 订阅 + 权限(BP §9.1)。

#![allow(unused_imports, dead_code, unused_variables)]

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::{build_app, db::users, AppState};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

async fn admin_req(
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

async fn setup_admin() -> (AppState, sqlx::SqlitePool, tempfile::TempDir, String) {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into());
    // FERRUM_V1 D3(ADR-FR-03):vendor 名表退役 —— 夹具不再需要驱动目录同步。
    // 渠道默认无凭据(mock 走 base_url;is_active 由迁移播种保证)
    let user = users::register_auto(&pool, "root", Some("root@x.com"), "hash")
        .await
        .unwrap();
    let token = state.platform.jwt.issue_access(&user.id, 0, 900).unwrap();
    (state, pool, dir, token)
}

#[tokio::test]
async fn admin_requires_admin_role() {
    let (state, pool, _dir, _admin_token) = setup_admin().await;
    let plain = users::register_auto(&pool, "mallory", Some("m@x.com"), "hash")
        .await
        .unwrap();
    let token = state.platform.jwt.issue_access(&plain.id, 0, 900).unwrap();
    let (status, _) = admin_req(&state, "GET", "/api/v1/admin/users", &token, None).await;
    assert_eq!(status, 403);
    // 无 token
    let resp = build_app(state)
        .oneshot(
            Request::builder()
                .uri("/api/v1/admin/users")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), 401);
}

#[tokio::test]
async fn full_admin_crud_flow() {
    let (state, pool, _dir, token) = setup_admin().await;

    // RADON_V1 D3:平台实例 = 唯一供给聚合根(执行腿 + 唯一 endpoint 同事务)。
    let upstream = spawn_mock_upstream(MockMode::Ok).await;
    let (status, instance) = admin_req(
        &state,
        "POST",
        "/api/v1/admin/provider-instances",
        &token,
        Some(json!({
            "display_name": "agnes",
            "driver_name": "custom",
            "base_url": upstream.base_url,
            "protocols": ["openai-completions"]
        })),
    )
    .await;
    assert_eq!(status, 201, "{instance}");
    let instance = unw(&instance, "provider_instance");
    // LAWRENCIUM_V1 D1(令①):实例身份只有 id;执行腿 channel_id 不再出 DTO。
    // DUBNIUM_V1 D4:id 出参 = 专业 ID(TEXT)。
    let instance_id = instance["id"].as_str().unwrap().to_string();
    assert!(instance.get("channel_id").is_none());
    assert_eq!(instance["protocols"], json!(["openai-completions"]));

    // 物理模型(名称命中上游目录 mock-a/b/c):走实例模型面(不再需要 channel_id)
    let (status, pm) = admin_req(
        &state,
        "POST",
        &format!("/api/v1/admin/provider-instances/{instance_id}/models"),
        &token,
        Some(json!({"vendor_model_id":"mock-a"})),
    )
    .await;
    assert_eq!(status, 201, "{pm}");
    let pm = unw(&pm, "instance_model");
    // DUBNIUM_V1 D4:上游模型 id 出参 = 专业 ID(TEXT uid)。
    let pm_id = pm["id"].as_str().unwrap().to_string();

    // 虚拟模型(带策略)
    let (status, vm) = admin_req(
        &state,
        "POST",
        "/api/v1/admin/virtual-models",
        &token,
        Some(json!({"name":"my-gpt",
                    "input_price": 1.0, "output_price": 2.0})),
    )
    .await;
    assert_eq!(status, 201, "{vm}");
    let vm = unw(&vm, "virtual_model");
    let vm_id = vm["id"].as_i64().unwrap();

    // UNQUADPENTIUM_V1 令⑪:策略字段退役,请求体未知字段忽略 → 201
    let (status, _) = admin_req(
        &state,
        "POST",
        "/api/v1/admin/virtual-models",
        &token,
        Some(json!({"name":"bad","routing_strategy":"telepathy"})),
    )
    .await;
    assert_eq!(status, 201);

    // 路由
    let (status, route) = admin_req(
        &state,
        "POST",
        &format!("/api/v1/admin/virtual-models/{vm_id}/routes"),
        &token,
        Some(json!({"physical_model_uid": pm_id, "weight": 100, "priority": 0})),
    )
    .await;
    assert_eq!(status, 201, "{route}");
    let route = unw(&route, "route");
    let route_id = route["id"].as_i64().unwrap();

    // 删除路由(CADMIUM_V1 R9:这是该 Offer 的唯一可服务腿 ⇒ 需知情放行;
    // 守卫本身的三态判据在 tests/cadium_failure.rs::cadium_last_routable_leg_… 里钉)
    let (status, _) = admin_req(
        &state,
        "DELETE",
        &format!("/api/v1/admin/virtual-models/{vm_id}/routes/{route_id}?force=true"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200);
}

#[tokio::test]
async fn provider_surface_is_retired() {
    // FERRUM_V1 D3(ADR-FR-03;AC-10):平台创商面物理退役 —— 负控:
    // ① POST /admin/channels → 405(该路径只剩 GET);
    // ② PUT /admin/channels/{id} → 405;PUT .../owner → 404(路由不存在);
    // ③ /admin/vendors 整链 → 404。
    let (state, _pool, _dir, token) = setup_admin().await;
    let (status, body) = admin_req(
        &state,
        "POST",
        "/api/v1/admin/channels",
        &token,
        Some(json!({"name":"nonexistent"})),
    )
    .await;
    assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED, "{body}");
    // RS-D3 改判(与 D3 同批裁决):单条 PUT 保留为**审裁面**(`is_active` + `force`)。
    // 供给形态(此处 name)无载荷位 ⇒ 提取失败 422;审裁形态才进入资源存在性分支。
    let (status, _) = admin_req(
        &state,
        "PATCH",
        "/api/v1/admin/channels/1",
        &token,
        Some(json!({"name":"x"})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, _) = admin_req(
        &state,
        "PATCH",
        "/api/v1/admin/channels/1",
        &token,
        Some(json!({"is_active": false})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = admin_req(
        &state,
        "PATCH",
        "/api/v1/admin/channels/1/owner",
        &token,
        Some(json!({"owner_user_id":"x"})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = admin_req(&state, "GET", "/api/v1/admin/vendors", &token, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = admin_req(
        &state,
        "POST",
        "/api/v1/admin/vendors",
        &token,
        Some(json!({"name":"nonexistent"})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// RECTIFY_V2 T-P6:接入点单条编辑 —— base_url 可省(仅改 priority),显式回传
/// 则走校验;UNIQUE 冲突 409;未知接入点 404。
#[tokio::test]
async fn update_channel_endpoint_partial_priority() {
    let (state, pool, _dir, token) = setup_admin().await;
    let upstream = spawn_mock_upstream(MockMode::Ok).await;
    let (status, channel) = retired_channel_create(&pool, json!({"owner_username":"root","name":"agnes","vendor":"custom","user_agent":"test-runner/1.0","vendor_config":{"protocols":["openai-completions"]},"base_url":upstream.base_url})).await;
    assert_eq!(status, 201, "{channel}");
    let channel = unw(&channel, "channel");
    let channel_id = channel["id"].as_i64().unwrap();
    // 渠道创建已播种 1 个接入点(RECTIFY_V1 base_url 种子),直接取用
    let (status, list) = admin_req(
        &state,
        "GET",
        &format!("/api/v1/admin/channels/{channel_id}/endpoints"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200, "{list}");
    let ep = list["endpoints"].as_array().unwrap()[0].clone();
    let endpoint_id = ep["id"].as_i64().unwrap();

    // 仅改 priority:不带 base_url → base_url 保持原值
    let (status, body) = admin_req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/channels/{channel_id}/endpoints/{endpoint_id}"),
        &token,
        Some(json!({"priority": 5})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let body = unw(&body, "endpoint");
    assert_eq!(body["priority"], 5);
    assert_eq!(body["base_url"], ep["base_url"], "base_url 必须保持原值");

    // 显式改 base_url:回传新 URL 生效
    let other = spawn_mock_upstream(MockMode::Ok).await;
    let (status, body) = admin_req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/channels/{channel_id}/endpoints/{endpoint_id}"),
        &token,
        Some(json!({"base_url": other.base_url})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let body = unw(&body, "endpoint");
    assert_eq!(body["base_url"], other.base_url);

    // UNIQUE(channel_id, base_url):第二接入点改名为 ep1 现值 → 撞行 → 409
    // (ep1 现值 = other.base_url;ep2 取空闲的原 URL,再改名撞 ep1;
    //  同值回传自身不触发 UNIQUE,故必须跨行冲突)
    let (status, ep2) = admin_req(
        &state,
        "POST",
        &format!("/api/v1/admin/channels/{channel_id}/endpoints"),
        &token,
        Some(json!({"base_url": upstream.base_url, "priority": 200})),
    )
    .await;
    assert_eq!(status, 201, "{ep2}");
    let ep2 = unw(&ep2, "endpoint");
    let ep2_id = ep2["id"].as_i64().unwrap();
    let (status, body) = admin_req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/channels/{channel_id}/endpoints/{ep2_id}"),
        &token,
        Some(json!({"base_url": other.base_url})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");

    // 未知接入点 → 404
    let (status, _) = admin_req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/channels/{channel_id}/endpoints/99999"),
        &token,
        Some(json!({"priority": 1})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn reset_password_revokes_sessions() {
    let (state, pool, _dir, token) = setup_admin().await;
    let user = users::register_auto(&pool, "eve", Some("eve@x.com"), "hash")
        .await
        .unwrap();
    let refresh = state
        .platform
        .jwt
        .issue_refresh(&user.id, user.token_version, 604_800)
        .unwrap();
    let (status, _) = admin_req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/users/{}/password", user.id),
        &token,
        Some(json!({"password":"NewPass123"})),
    )
    .await;
    assert_eq!(status, 200);
    // 旧 refresh 失效
    let (status, _) = admin_req(
        &state,
        "POST",
        "/api/v1/auth/refresh",
        "",
        Some(json!({"refresh_token": refresh})),
    )
    .await;
    assert_eq!(status, 401);
}

// ─── FERRUM_V1 D3/D4:协议白名单面(用户面接入端点)+ 管理端退役负控 ──────────

#[tokio::test]
async fn producer_surface_is_retired_404() {
    // RADON_V1 D10(AC-31):旧用户供给面整链 404 —— 实例由平台创建,
    // 用户只在实例下提交凭据;禁双轨。
    let (state, _pool, _dir, token) = setup_admin().await;
    for (method, path) in [
        ("GET", "/api/v1/producer/protocols"),
        ("GET", "/api/v1/producer/connections"),
        ("POST", "/api/v1/producer/connections"),
        ("GET", "/api/v1/producer/models"),
        ("POST", "/api/v1/producer/models/1/bind"),
    ] {
        let (status, body) = admin_req(&state, method, path, &token, Some(json!({}))).await;
        assert_eq!(status, 404, "{method} {path}: {body}");
    }
}

#[tokio::test]
async fn admin_create_user_happy_path_and_conflicts() {
    let (state, _pool, _dir, token) = setup_admin().await;
    // happy path:含邮箱 + 默认 email_verified=true + 非管理员
    let (status, body) = admin_req(
        &state,
        "POST",
        "/api/v1/admin/users",
        &token,
        Some(json!({"username": "newbie", "password": "Abcd1234", "email": "Newbie@X.com"})),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    assert_eq!(body["user"]["username"], "newbie");
    assert_eq!(body["user"]["email"], "newbie@x.com");
    assert_eq!(body["user"]["email_verified"], true);
    assert_eq!(body["user"]["is_admin"], false);
    // 密码强度不足 → 400
    let (status, body) = admin_req(
        &state,
        "POST",
        "/api/v1/admin/users",
        &token,
        Some(json!({"username": "weak", "password": "short"})),
    )
    .await;
    assert_eq!(status, 400, "{body}");
    // username_taken 409(与注册同码)
    let (status, body) = admin_req(
        &state,
        "POST",
        "/api/v1/admin/users",
        &token,
        Some(json!({"username": "newbie", "password": "Abcd1234"})),
    )
    .await;
    assert_eq!(status, 409);
    assert_eq!(body["error"]["code"], "username_taken");
    // email_taken 409
    let (status, body) = admin_req(
        &state,
        "POST",
        "/api/v1/admin/users",
        &token,
        Some(json!({"username": "another", "password": "Abcd1234", "email": "NEWBIE@x.com"})),
    )
    .await;
    assert_eq!(status, 409);
    assert_eq!(body["error"]["code"], "email_taken");
    // 保留用户名豁免(管理员面;abuse 已由内置目录迁移种子覆盖;GRANITE_V1 D12 策略面 4..=7)
    let (status, body) = admin_req(
        &state,
        "POST",
        "/api/v1/admin/users",
        &token,
        Some(json!({"username": "abuse", "password": "Abcd1234"})),
    )
    .await;
    assert_eq!(status, 201, "admin exemption from reserved names: {body}");
}

// ─── NOVA_V1 D3:GET /admin/users/{id} 单用户详情快照 ─────────────────────────

#[tokio::test]
async fn admin_get_user_detail_snapshot() {
    let (state, _pool, _dir, token) = setup_admin().await;
    let (status, body) = admin_req(
        &state,
        "POST",
        "/api/v1/admin/users",
        &token,
        Some(json!({"username": "detailu", "password": "Abcd1234"})),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    let uid = body["user"]["id"].as_str().unwrap().to_string();

    // 详情快照:user 全字段 + token_version + wallet.balance + subscription(无订阅 = null)
    let (status, body) = admin_req(
        &state,
        "GET",
        &format!("/api/v1/admin/users/{uid}"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["user"]["username"], "detailu");
    assert_eq!(body["user"]["id"], uid);
    assert!(body["token_version"].is_i64() || body["token_version"].is_u64());
    assert_eq!(body["wallet"]["balance"], 0.0);
    assert!(body["subscription"].is_null());
    // APEX_V1 D2(要求②)聚合扩列:密码位 / 第三方绑定 / 密钥数 / 注册 IP 键在位
    // (管理员建户无 register 事件 → register_ip null;oauth 空数组;密码已设 = true)
    assert_eq!(body["password_set"], true);
    assert!(body["oauth_identities"].is_array(), "{body}");
    assert_eq!(body["oauth_identities"].as_array().unwrap().len(), 0);
    assert_eq!(body["key_count"], 0);
    assert!(body.get("register_ip").is_some(), "register_ip 键必须在位");
    // APEX_V1 D2:订阅快照 cycle/price 键形(NOVA 契约欠账;null 订阅下不可见,
    // 由 subscribe 流程测试覆盖值语义,此处锁键集)
    // (无订阅 = null,键随快照存在性在上方断言链)

    // 缺失 → 404
    let (status, body) = admin_req(
        &state,
        "GET",
        "/api/v1/admin/users/00000000-0000-0000-0000-000000000000",
        &token,
        None,
    )
    .await;
    assert_eq!(status, 404, "{body}");
}

#[tokio::test]
async fn admin_create_user_email_semantics() {
    let (state, pool, _dir, token) = setup_admin().await;
    // email_enabled=false → 邮箱被忽略(存 NULL)
    sqlx::query("UPDATE system_settings SET value='false' WHERE key='email_enabled'")
        .execute(&pool)
        .await
        .unwrap();
    let (status, body) = admin_req(
        &state,
        "POST",
        "/api/v1/admin/users",
        &token,
        Some(json!({"username": "nomail", "password": "Abcd1234", "email": "x@y.com"})),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    assert_eq!(
        body["user"]["email"],
        Value::Null,
        "email ignored when disabled"
    );
    // email_verified=false 显式传入(邮箱落库时生效)
    sqlx::query("UPDATE system_settings SET value='true' WHERE key='email_enabled'")
        .execute(&pool)
        .await
        .unwrap();
    let (status, body) = admin_req(
        &state,
        "POST",
        "/api/v1/admin/users",
        &token,
        Some(json!({"username": "unverif", "password": "Abcd1234", "email": "u@x.com", "email_verified": false})),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    assert_eq!(body["user"]["email_verified"], false);
    // **YTTERBIUM_V1 D2(业主令②):建户恒普通用户** —— `is_admin:true` 被 serde
    // 忽略(字段已删),落库 is_admin=false。旧断言(建出 deputy 管理员)已改判。
    let (status, body) = admin_req(
        &state,
        "POST",
        "/api/v1/admin/users",
        &token,
        Some(json!({"username": "deputy", "password": "Abcd1234", "is_admin": true})),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    assert_eq!(body["user"]["is_admin"], false, "令②:建户不可能是管理员");
    // email_verified 缺省 true(管理员背书)
    let (status, body) = admin_req(
        &state,
        "POST",
        "/api/v1/admin/users",
        &token,
        Some(json!({"username": "endorse", "password": "Abcd1234", "email": "e@x.com"})),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    assert_eq!(body["user"]["email_verified"], true);
}

/// ATLAS_V1 D4:管理端资料编辑 email 双 Option —— 显式 null 解绑。
#[tokio::test]
async fn admin_user_email_unbind_semantics() {
    let (state, pool, _dir, token) = setup_admin().await;
    let user = users::register_auto(&pool, "bound", Some("b@x.com"), "hash")
        .await
        .unwrap();
    // 显式 null → email = NULL,其余不动
    let (status, body) = admin_req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/users/{}", user.id),
        &token,
        Some(json!({"email": null})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["user"]["email"], Value::Null);
    // 再次改绑
    let (status, body) = admin_req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/users/{}", user.id),
        &token,
        Some(json!({"email": "rebound@X.com"})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["user"]["email"], "rebound@x.com");
    // email 字段缺席 → 不动
    let (status, body) = admin_req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/users/{}", user.id),
        &token,
        Some(json!({"username": "bound2"})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["user"]["email"], "rebound@x.com");
    assert_eq!(body["user"]["username"], "bound2");
}

// ─── AURUM_V1 D9/D10:列表分页 · 渠道筛选下推 · plans batch · 启停补丁回归 ──

#[tokio::test]
async fn admin_lists_paginated_with_named_order_and_channel_filter() {
    let (state, pool, _dir, token) = setup_admin().await;
    for name in ["b-ch", "a-ch", "c-ch"] {
        let (status, body) = retired_channel_create(&pool, json!({"owner_username":"root", "slug": name, "vendor": "custom", "user_agent": "test-runner/1.0", "vendor_config": {"protocols": ["openai-completions"]}})).await;
        assert_eq!(status, 201, "{body}");
        assert_envelope(&body, "channel");
    }
    // 渠道分页:R8 名称序(MERIDIAN_V1 D2:序键 = slug,NOCASE)在窗口内保持
    let (status, body) = admin_req(
        &state,
        "GET",
        "/api/v1/admin/channels?page=1&page_size=2",
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["total"], 3);
    assert_eq!(body["page"], 1);
    assert_eq!(body["page_size"], 2);
    let rows = body["channels"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["slug"], "a-ch");
    assert_eq!(rows[1]["slug"], "b-ch");
    let (_status, body) = admin_req(
        &state,
        "GET",
        "/api/v1/admin/channels?page=2&page_size=2",
        &token,
        None,
    )
    .await;
    let rows = body["channels"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["slug"], "c-ch");
    // 上游模型:2 挂 a-ch、1 挂 b-ch;channel_id 筛选下推
    let a_id: i64 = sqlx::query_scalar("SELECT id FROM channels WHERE slug = 'a-ch'")
        .fetch_one(&pool)
        .await
        .unwrap();
    for vm in ["m-a1", "m-a2"] {
        let (status, body) = admin_req(
            &state,
            "POST",
            "/api/v1/admin/physical-models",
            &token,
            Some(json!({"channel_id": a_id, "vendor_model_id": vm})),
        )
        .await;
        assert_eq!(status, 201, "{body}");
        assert_envelope(&body, "physical_model");
    }
    let b_id: i64 = sqlx::query_scalar("SELECT id FROM channels WHERE slug = 'b-ch'")
        .fetch_one(&pool)
        .await
        .unwrap();
    let (status, _) = admin_req(
        &state,
        "POST",
        "/api/v1/admin/physical-models",
        &token,
        Some(json!({"channel_id": b_id, "vendor_model_id": "m-b1"})),
    )
    .await;
    assert_eq!(status, 201);
    let (status, body) = admin_req(
        &state,
        "GET",
        &format!("/api/v1/admin/physical-models?channel_id={a_id}"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["total"], 2, "channel_id 筛选下推服务端");
    assert_eq!(body["physical_models"].as_array().unwrap().len(), 2);
    // AURUM_V1 D11:create 缺 channel_id → 400 channel_id_required
    let (status, body) = admin_req(
        &state,
        "POST",
        "/api/v1/admin/physical-models",
        &token,
        Some(json!({"vendor_model_id": "m-x"})),
    )
    .await;
    assert_eq!(status, 400);
    assert_eq!(body["error"]["code"], "channel_id_required");
}

#[tokio::test]
async fn physical_model_toggle_without_channel_id_succeeds() {
    let (state, pool, _dir, token) = setup_admin().await;
    let (status, body) = retired_channel_create(&pool, json!({"owner_username":"root","name":"t-ch", "vendor": "custom", "user_agent": "test-runner/1.0", "vendor_config": {"protocols": ["openai-completions"]}})).await;
    assert_eq!(status, 201, "{body}");
    let body = unw(&body, "channel");
    let ch = body["id"].as_i64().unwrap();
    let (status, body) = admin_req(
        &state,
        "POST",
        "/api/v1/admin/physical-models",
        &token,
        Some(json!({"channel_id": ch, "vendor_model_id": "m-1"})),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    let body = unw(&body, "physical_model");
    // DUBNIUM D4:`id` 出参 = 专业 ID(TEXT)。
    let pm_id = body["id"].as_str().unwrap().to_string();
    // 行内启停 = {is_active} 单字段补丁(AURUM_V1 D11:缺省保留原挂靠渠道)
    let (status, body) = admin_req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/physical-models/{pm_id}"),
        &token,
        Some(json!({"is_active": false, "force": true})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let body = unw(&body, "physical_model");
    assert_eq!(body["is_active"], false);
    // DUBNIUM D4:uid → 行 id 解行(库内 int 行)。
    let active: i64 =
        sqlx::query_scalar("SELECT is_active FROM physical_models WHERE model_uid = ?")
            .bind(&pm_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(active, 0);
    // 换挂渠道仍可显式传入
    let (status, _) = admin_req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/physical-models/{pm_id}"),
        &token,
        Some(json!({"is_active": true, "channel_id": ch})),
    )
    .await;
    assert_eq!(status, 200);
}
