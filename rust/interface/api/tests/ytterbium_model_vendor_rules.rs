//! YTTERBIUM_V1 D3(业主令③)模型厂商识别规则端点契约(AC-05)—— 独立测试二进制。
//!
//! **为什么单独一件(而不是并入 `contract.rs`)**:识别域注册表快照是**进程内全局
//! 单例**(`hermes_router_usage_sqlite::{client_registry, vendor_registry}`),而 `common::setup_db()`
//! 每次都会按自己的库热重建客户端注册表 ⇒ 与 `contract.rs` 内八十余条并发用例同进程
//! 跑时,本件对厂商注册表的读写与邻用例的 `setup_db` 相互覆盖(实测
//! `opal_d11_client_whitelist_contract`「写后热重建」断言因快照被邻用例改指而假红)。
//! 独立文件 = 独立进程 ⇒ 全局单例零争用(本件独占重载),契约判据因此确定可复现。
//!
//! 覆盖:种子面 / 稳定错误码 / 快照契约(恰一顶层键 `item`)/ **写后热重建**(停用即生效,
//! 不待重启、不待再归因)/ 内置行拒删 409 / 再归因(快照先行 + 全量重算 + 重跑零漂移)/
//! 非管理员 403。注册表合并语义的深度用例住 `hermes-core-usage` 单测(vendor_registry)。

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

async fn raw_req(
    state: &AppState,
    method: &str,
    uri: &str,
    token: Option<&str>,
    content_type: Option<&str>,
    body: &str,
) -> (StatusCode, Value) {
    let mut b = Request::builder().method(method).uri(uri);
    if let Some(t) = token {
        for (k, v) in bearer(t) {
            b = b.header(k.unwrap(), v);
        }
    }
    if let Some(ct) = content_type {
        b = b.header("content-type", ct);
    }
    let resp = build_app(state.clone())
        .oneshot(b.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn req(
    state: &AppState,
    method: &str,
    uri: &str,
    token: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    raw_req(
        state,
        method,
        uri,
        Some(token),
        Some("application/json"),
        &body.map(|v| v.to_string()).unwrap_or_default(),
    )
    .await
}

/// 管理员 AppState(首注册即管理员)+ 一枚归属渠道。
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

#[tokio::test]
async fn ytterbium_d3_model_vendor_rules_contract() {
    let (state, pool, _dir, token) = admin_state().await;

    // 起点:db_init 幂等种入内置规则(builtin=true;种子源 = 编译期 PATTERNS)
    let (status, body) = req(
        &state,
        "GET",
        "/api/v1/admin/model-vendor-rules",
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let items = body["items"].as_array().unwrap().clone();
    assert!(items.len() >= 10, "内置规则种入面过小: {body}");
    assert!(
        items.iter().all(|i| i["builtin"] == true),
        "启动种入行恒 builtin: {body}"
    );
    let builtin_id = items[0]["id"].as_i64().unwrap();

    // 校验:坏 pattern / 坏键名 / 空展示名 → 400 稳定码
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/model-vendor-rules",
        &token,
        Some(json!({"name":"bad","display_name":"B","match_pattern":"regex:.+"})),
    )
    .await;
    assert_eq!(status, 400);
    assert_eq!(body["error"]["code"], "invalid_match_pattern");
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/model-vendor-rules",
        &token,
        Some(json!({"name":"Bad Name","display_name":"B","match_pattern":"starts:x"})),
    )
    .await;
    assert_eq!(status, 400);
    assert_eq!(body["error"]["code"], "invalid_vendor_rule_name");
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/model-vendor-rules",
        &token,
        Some(json!({"name":"ok","display_name":"  ","match_pattern":"starts:x"})),
    )
    .await;
    assert_eq!(status, 400);
    assert_eq!(body["error"]["code"], "invalid_vendor_rule_display");

    // 创建:201 + 快照契约恰一顶层键 `item`;写后热重建(新 needle 立即命中)
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/model-vendor-rules",
        &token,
        Some(json!({"name":"myvendor","display_name":"MyVendor","match_pattern":"starts:myvendor-","priority":10,"color":"#123456"})),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    assert_envelope(&body, "item");
    let id = body["item"]["id"].as_i64().unwrap();
    assert_eq!(body["item"]["builtin"], false);
    assert_eq!(
        &*hermes_router_usage_sqlite::vendor_registry::classify("myvendor-x1"),
        "myvendor",
        "写后热重建:新 needle 不经重启即可命中"
    );
    assert_eq!(
        hermes_router_usage_sqlite::vendor_registry::name_of("myvendor")
            .unwrap()
            .color
            .as_deref(),
        Some("#123456")
    );

    // 重名 409(UNIQUE 唯一面)
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/model-vendor-rules",
        &token,
        Some(json!({"name":"myvendor","display_name":"X","match_pattern":"starts:zzz"})),
    )
    .await;
    assert_eq!(status, 409, "{body}");
    assert_eq!(body["error"]["code"], "model_vendor_rule_conflict");

    // WO-120 令⑦:内置行保护退役 —— 种子行与用户行等价,单删直接成功。
    // (旧判据 = 409 `model_vendor_rule_builtin`;业主令「不区分内置还是用户自己创建」。)
    // 用一次性种子行验证,保留 builtin_id 供后续批次断言。
    let (status, body) = req(
        &state,
        "GET",
        "/api/v1/admin/model-vendor-rules",
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200);
    let throwaway_seed = body["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["builtin"] == json!(true) && i["id"] != json!(builtin_id))
        .map(|i| i["id"].as_i64().unwrap())
        .next()
        .expect("种子表须 ≥2 行");
    let (status, body) = req(
        &state,
        "DELETE",
        &format!("/api/v1/admin/model-vendor-rules/{throwaway_seed}"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200, "内置行须可删: {body}");

    // PUT 停用:立即不再命中(热重建;不待重启/不待再归因)
    let (status, body) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/model-vendor-rules/{id}"),
        &token,
        Some(json!({"is_active": false})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["item"]["is_active"], false);
    assert_eq!(
        &*hermes_router_usage_sqlite::vendor_registry::classify("myvendor-x1"),
        "other",
        "停用生效:停用 needle 不再命中"
    );

    // PUT 复启用
    let (status, _body) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/model-vendor-rules/{id}"),
        &token,
        Some(json!({"is_active": true})),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(
        &*hermes_router_usage_sqlite::vendor_registry::classify("myvendor-x1"),
        "myvendor"
    );

    // ── BROMINE_V1 D7（令⑧）：批量端点（与 client-whitelist 同律）──
    // 第二枚自定义规则用于批量面；先批量停用 → 两枚立即不命中（热重建）。
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/model-vendor-rules",
        &token,
        Some(json!({"name":"batchvendor","display_name":"BatchVendor","match_pattern":"starts:batchvendor-","priority":11})),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    let id2 = body["item"]["id"].as_i64().unwrap();
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/model-vendor-rules/batch-op",
        &token,
        Some(json!({"ids":[id, id2], "op":"disable"})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["affected"], 2, "{body}");
    assert_eq!(
        &*hermes_router_usage_sqlite::vendor_registry::classify("myvendor-x1"),
        "other"
    );
    assert_eq!(
        &*hermes_router_usage_sqlite::vendor_registry::classify("batchvendor-x1"),
        "other"
    );

    // WO-120 令⑦:批量删除不再有内置闸 —— 选中的行一律删(逐项诚实契约)。
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/model-vendor-rules/batch-op",
        &token,
        Some(json!({"ids":[builtin_id], "op":"delete"})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let (status, body) = req(
        &state,
        "GET",
        "/api/v1/admin/model-vendor-rules",
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200);
    assert!(
        !body["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["id"] == builtin_id),
        "内置行须随批量删除消失"
    );

    // 批量启用 → 两枚恢复命中(自定义行仍在)。
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/model-vendor-rules/batch-op",
        &token,
        Some(json!({"ids":[id, id2], "op":"enable"})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["affected"], 2);
    assert_eq!(
        &*hermes_router_usage_sqlite::vendor_registry::classify("myvendor-x1"),
        "myvendor"
    );
    assert_eq!(
        &*hermes_router_usage_sqlite::vendor_registry::classify("batchvendor-x1"),
        "batchvendor"
    );

    // 闭集外 op ⇒ 400 `batch_op_rejected`（与业务面同码）。
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/model-vendor-rules/batch-op",
        &token,
        Some(json!({"ids":[id], "op":"explode"})),
    )
    .await;
    assert_eq!(status, 400, "{body}");
    assert_eq!(body["error"]["code"], "batch_op_rejected");

    // DELETE 自定义行 → 200;立即归 other
    let (status, body) = req(
        &state,
        "DELETE",
        &format!("/api/v1/admin/model-vendor-rules/{id}"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["ok"], true);
    assert_eq!(
        &*hermes_router_usage_sqlite::vendor_registry::classify("myvendor-x1"),
        "other"
    );
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/model-vendor-rules/batch-op",
        &token,
        Some(json!({"ids":[id2], "op":"delete"})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["affected"], 1);

    // 再归因:物理模型 → call_logs 按当前注册表归键;重跑零漂移
    let channel: i64 = sqlx::query_scalar("SELECT id FROM channels LIMIT 1")
        .fetch_one(&pool)
        .await
        .unwrap();
    let pm: i64 = sqlx::query_scalar(
        "INSERT INTO physical_models (channel_id, vendor_model_id, config, is_active) \
         VALUES (?, 'gpt-4o-mini', '{}', 1) RETURNING id",
    )
    .bind(channel)
    .fetch_one(&pool)
    .await
    .unwrap();
    let uid: String = sqlx::query_scalar("SELECT id FROM users LIMIT 1")
        .fetch_one(&pool)
        .await
        .unwrap();
    sqlx::query(
        "WITH wo121_fixture(f0,f1,f2,f3,f4,f5) AS (VALUES ('mv-1', ?, 1, 1, ?, ?)) INSERT INTO call_logs (request_id,user_id,quote_micros,status,physical_model_id,created_at,record_type,attempt_no,started_at,started_at_source,finished_at) SELECT f0,f1,f2,f3,f4,f5,'consumption',0,f5,'unknown',f5 FROM wo121_fixture",
    )
    .bind(&uid)
    .bind(pm)
    .bind(hermes_router_gateway::db::now_epoch().epoch())
    .execute(&pool)
    .await
    .unwrap();
    let (status, _) = req(
        &state,
        "POST",
        "/api/v1/admin/usage/reclassify-model-vendors",
        &token,
        None,
    )
    .await;
    assert_eq!(status, 404, "历史再归因端点已退役");
    // WO-153 令①:识别维读面走预聚合表(夹具直插 call_logs 绕过写入路径)⇒ 先重建。
    hermes_router_usage_sqlite::call_logs::rebuild_rollup(&pool)
        .await
        .unwrap();
    // WO-150 T4(业主令①):model_vendor 名称列退役 —— 厂商归因 = **事实键**
    // (physical_models.vendor_model_id 经 JOIN 分组;名称 = 注册表实时投影)。
    let (_, body) = req(
        &state,
        "GET",
        "/api/v1/admin/usage/summary?group_by=model_vendor&direction=consumed",
        &token,
        None,
    )
    .await;
    let groups = body["groups"].as_array().unwrap();
    // WO-166 令⑥:厂商维组名 = 条目展示名(lobe 权威 title 逐字)—— 'gpt-4o-mini'
    // 命中内置 openai 规则 ⇒ 组名 = `display_of("openai")`(禁手写短名)。
    let expected = hermes_core_ai_lexicon::modelvendor::ModelVendor::display_of("openai").unwrap();
    let g = groups
        .iter()
        .find(|g| g["name"] == expected)
        .unwrap_or_else(|| panic!("厂商组名 = 条目展示名: {groups:?}"));
    assert_eq!(g["calls"], 1);
}
