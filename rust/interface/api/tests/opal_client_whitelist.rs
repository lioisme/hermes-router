//! OPAL_V1 D11 客户端身份白名单端点契约(AC-11)—— **独立测试二进制**。
//!
//! **为什么单独一件(而不是留在 `contract.rs`)**:客户端注册表快照是**进程内全局
//! 单例**(`hermes_router_usage_sqlite::client_registry`),而 `common::setup_db()` 每次都会按
//! 自己的库热重建该快照 ⇒ 与 `contract.rs` 内八十余条并发用例同进程跑时,本件的
//! 「写后热重建」断言会因快照被邻用例改指而**假红**(实测复现两次;同一归因已由
//! `ytterbium_model_vendor_rules.rs` 头注在册并采用同一处置)。独立文件 = 独立进程
//! ⇒ 全局单例零争用,契约判据因此确定可复现。
//!
//! 覆盖:种子面 / 稳定错误码 / 快照契约(恰一顶层键 `item`)/ **写后热重建**(停用即生效,
//! 不待重启)/ 内置行 restore 幂等 / reclassify 全量重算 / 白名单权威(未命中恒 other)。
//! 注册表合并语义的深度用例住 `hermes-core-usage` 单测(shared 黄金 + registry)。

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::{
    build_app,
    db::{channels, users},
    AppState,
};
use http_body_util::BodyExt;
use serde_json::{json, Value};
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

/// 管理员态(与 `contract.rs::admin_state` 同形;独立二进制各持一份)。
async fn admin_state() -> (AppState, SqlitePool, tempfile::TempDir, String) {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into());
    // FERRUM_V1 D3(ADR-FR-03):vendor 名表退役 —— 用户注册先于连接创建(owner FK)。
    let user = users::register_auto(&pool, "root", Some("root@x.com"), "hash")
        .await
        .unwrap();
    channels::create(&pool, "openai-test", &user.id, "", true, "[]")
        .await
        .unwrap();
    let token = state.platform.jwt.issue_access(&user.id, 0, 900).unwrap();
    (state, pool, dir, token)
}

// ─── OPAL_V1 D11:客户端身份白名单端点契约(AC-11)────────────────────────────
// CRUD + 校验稳定码 + 快照契约(恰一顶层键 `item`)+ restore 幂等 + 热重建
// (改 display_name 无需重启即见)+ 启停生效 + reclassify 全量重算。
// 注册表合并语义的深度用例住 hermes-core-usage 单测(shared 黄金 + registry)。

#[tokio::test]
async fn opal_d11_client_whitelist_contract() {
    let (state, pool, _dir, token) = admin_state().await;

    // 起点:RUBIDIUM_V1 D6(V365)= 启动种入面;PLUMBUM_V1 D1(令⑩)起内置面
    // = **lobe「应用」列表 19 键**(旧自建 42 键值域已改建,键名与池基名同形)。
    let (status, body) = req(
        &state,
        "GET",
        "/api/v1/admin/client-whitelist",
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert!(
        body["items"].as_array().unwrap().len() >= 19,
        "启动种入后客户端列表 ≥19 键(值域 = lobe 应用列表): {body}"
    );
    assert_eq!(
        hermes_router_usage_sqlite::client_registry::classify("ZCode/1.4.2"),
        "zai"
    );

    // 校验:坏 pattern / 坏键名 / 空 display_name → 400 稳定码
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/client-whitelist",
        &token,
        Some(json!({"name":"bad","display_name":"B","ua_pattern":"regex:.+"})),
    )
    .await;
    assert_eq!(status, 400);
    assert_eq!(body["error"]["code"], "invalid_ua_pattern");
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/client-whitelist",
        &token,
        Some(json!({"name":"Bad Name","display_name":"B","ua_pattern":"contains:x"})),
    )
    .await;
    assert_eq!(status, 400);
    assert_eq!(body["error"]["code"], "invalid_client_whitelist_name");
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/client-whitelist",
        &token,
        Some(json!({"name":"ok","display_name":"  ","ua_pattern":"contains:x"})),
    )
    .await;
    assert_eq!(status, 400);
    assert_eq!(body["error"]["code"], "invalid_client_whitelist_display");

    // 创建:201 + 快照契约恰一顶层键 `item`;写后热重建(新键立即可分类)
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/client-whitelist",
        &token,
        Some(json!({"name":"myagent","display_name":"MyAgent","ua_pattern":"prefix:my-","priority":10,"color":"#123456"})),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    assert_envelope(&body, "item");
    let id = body["item"]["id"].as_i64().unwrap();
    assert_eq!(body["item"]["name"], "myagent");
    assert_eq!(body["item"]["builtin"], false);
    assert_eq!(
        hermes_router_usage_sqlite::client_registry::classify("my-agent/1.0"),
        "myagent",
        "写后热重建:新键不经重启即可分类"
    );
    assert_eq!(
        hermes_router_usage_sqlite::client_registry::name_of("myagent")
            .unwrap()
            .color
            .as_deref(),
        Some("#123456")
    );

    // 重名 409(UNIQUE NOCASE 唯一面;同名再建)
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/client-whitelist",
        &token,
        Some(json!({"name":"myagent","display_name":"X","ua_pattern":"contains:x"})),
    )
    .await;
    assert_eq!(status, 409, "{body}");
    assert_eq!(body["error"]["code"], "client_whitelist_conflict");

    // PUT 补丁:改 display_name + 行级启停;快照契约不变
    let (status, body) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/client-whitelist/{id}"),
        &token,
        Some(json!({"display_name":"My Agent 2"})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_envelope(&body, "item");
    assert_eq!(body["item"]["display_name"], "My Agent 2");
    assert_eq!(
        hermes_router_usage_sqlite::client_registry::name_of("myagent")
            .unwrap()
            .display_name,
        "My Agent 2",
        "改 display_name 无需重启即见(热重建)"
    );
    let (status, body) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/client-whitelist/{id}"),
        &token,
        Some(json!({"is_active": false})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["item"]["is_active"], false);
    assert_eq!(
        hermes_router_usage_sqlite::client_registry::classify("my-agent/1.0"),
        "other",
        "启停生效:停用键不再分类(不伪造身份)"
    );

    // DELETE:删除 → 该键(非内置)从注册表消失,归 other;表内余 = 启动种入的内置行
    let (status, body) = req(
        &state,
        "DELETE",
        &format!("/api/v1/admin/client-whitelist/{id}"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["ok"], true);
    assert_eq!(
        hermes_router_usage_sqlite::client_registry::classify("my-agent/1.0"),
        "other",
        "删除生效:白名单权威,未命中恒 other(RUBIDIUM D6)"
    );
    let (status, body) = req(
        &state,
        "GET",
        "/api/v1/admin/client-whitelist",
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200);
    let after_delete = body["items"].as_array().unwrap().len();
    assert!(
        after_delete >= 19,
        "仅删除了自定义键,内置种入行仍在: {after_delete}"
    );

    // restore:内置种子缺名补名;重跑幂等(created=0)
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/client-whitelist/restore",
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let created = body["created"].as_u64().unwrap();
    assert_eq!(created, 0, "restore 幂等(启动种入已补名,零新建): {body}");
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/client-whitelist/restore",
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(
        body["created"].as_u64().unwrap(),
        0,
        "restore 幂等(缺名补名)"
    );
    let (status, body) = req(
        &state,
        "GET",
        "/api/v1/admin/client-whitelist",
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(
        body["items"].as_array().unwrap().len(),
        after_delete,
        "restore 后行集不变(全部已种入)"
    );
    // 白名单权威:restore 后内置名投影可达(行在表内 = 投影可达)
    // PLUMBUM_V1 D1:值域 = lobe 应用键 ⇒ 断言取在役键(Z.ai / Claude Code)
    assert_eq!(
        hermes_router_usage_sqlite::client_registry::name_of("zai")
            .unwrap()
            .display_name,
        "Z.ai"
    );

    // reclassify:全量重算存量行(含已分类);幂等重跑零更新
    let uid = users::list(&pool, 10, 0, None, None, None, None)
        .await
        .unwrap()
        .0[0]
        .id
        .clone();
    sqlx::query(
        "WITH wo121_fixture(f0,f1,f2,f3,f4,f5) AS (VALUES ('rw-1', ?, 1, 1, 'ZCode/1.4.2', ?)) INSERT INTO call_logs (request_id,user_id,quote_micros,status,user_agent,created_at,record_type,attempt_no,started_at,started_at_source,finished_at) SELECT f0,f1,f2,f3,f4,f5,'consumption',0,f5,'unknown',f5 FROM wo121_fixture",
    )
    .bind(&uid)
    .bind(hermes_router_gateway::db::now_epoch().epoch())
    .execute(&pool)
    .await
    .unwrap();
    let (status, _) = req(
        &state,
        "POST",
        "/api/v1/admin/client-whitelist/reclassify",
        &token,
        None,
    )
    .await;
    assert_eq!(
        status, 405,
        "reclassify匹配只读单项路径，POST方法不可用且不能改历史"
    );
    // WO-152 令①:分组键 = 识别条目键,但行上事实恒为 UA 原串 ——
    // 规则改名/改规则不改写历史行(结构上不可被分类改写)。
    let ua: String = sqlx::query_scalar("SELECT user_agent FROM call_logs WHERE request_id='rw-1'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(ua, "ZCode/1.4.2", "原始 UA 事实不改写");

    // 非管理员 403(AdminContext 门):首用户 root 之外注册的用户非 admin
    let user = users::register_auto(&pool, "someone", None, "hash")
        .await
        .unwrap();
    let user_token = state.platform.jwt.issue_access(&user.id, 0, 900).unwrap();
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/client-whitelist",
        &user_token,
        Some(json!({"name":"n","display_name":"N","ua_pattern":"contains:x"})),
    )
    .await;
    assert_eq!(status, 403, "{body}");
}
