//! ORION_V1 专项验收(任务书 历史任务书 §D15):
//! D2 目录通道 fail-closed · D4 发现模型批量导入(原子/幂等)·
//! D6 平台模型 q 搜索。零迁移;D2 存量对齐由 db 层单测覆盖
//! (`align_builtin_template_oracle` / `align_rolls_back_when_would_leave_zero_active`)。

#![allow(unused_imports, dead_code, unused_variables)]

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::{build_app, db::users, AppState};
use http_body_util::BodyExt;
use serde_json::{json, Value};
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

struct OrionSeed {
    state: AppState,
    _pool: sqlx::SqlitePool,
    _dir: tempfile::TempDir,
    admin: String,
    /// 订阅了种子计划的普通用户(seed_full 附带订阅)
    user: String,
    channel_id: i64,
}

/// custom 渠道 + 1 条种子物理模型;驱动 = 生产同源 custom(三协议)。
async fn seed_orion() -> OrionSeed {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into());
    let root = users::register_auto(&pool, "root", Some("root@x.com"), "hash")
        .await
        .unwrap();
    let admin = state.platform.jwt.issue_access(&root.id, 0, 900).unwrap();
    let seed = seed_full(&pool, "http://127.0.0.1:1", "priority_weight", 1).await;
    let user = access_token(&state, &seed.user_id);
    OrionSeed {
        state,
        _pool: pool,
        _dir: dir,
        admin,
        user,
        channel_id: seed.channel_id,
    }
}

// ─── D4:发现模型批量导入(op=create)────────────────────────────────────────

#[tokio::test]
async fn batch_create_imports_models_and_is_idempotent() {
    let s = seed_orion().await;
    // 首次导入:两锚点(PINNACLE_V1 D4:显示名退役,批量项零 name)
    let (status, body) = req(
        &s.state,
        "POST",
        "/api/v1/admin/physical-models/batch",
        &s.admin,
        Some(json!({
            "op": "create",
            "items": [
                {"channel_id": s.channel_id, "vendor_model_id": "model-a"},
                {"channel_id": s.channel_id, "vendor_model_id": "model-b"}
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let models = body["models"].as_array().unwrap();
    assert_eq!(models.len(), 2);
    assert_eq!(models[0]["vendor_model_id"], "model-a");
    // PINNACLE_V1 D4:出参零 name 键(锚即身份)
    assert!(models[1].get("name").is_none(), "批量快照零 name 键");
    // NOVA_V1 D4 + FERRUM_V1 D3:协议集 = 连接有效集(未收窄 = 通用驱动四腿,声明序)
    assert_eq!(
        models[0]["protocols"],
        json!([
            "openai-completions",
            "openai-responses",
            "anthropic-messages",
            "gemini"
        ])
    );
    // VERTEX_V1 D1:模态缺省声明随能力感知退役(出参零模态键)

    // 重复导入:已有锚点静默过滤,仅新增 model-c(导入幂等)
    let (status, body) = req(
        &s.state,
        "POST",
        "/api/v1/admin/physical-models/batch",
        &s.admin,
        Some(json!({
            "op": "create",
            "items": [
                {"channel_id": s.channel_id, "vendor_model_id": "model-a"},
                {"channel_id": s.channel_id, "vendor_model_id": "model-c"}
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["models"].as_array().unwrap().len(), 1);
    // 批内重复锚点去重保首项
    let (status, body) = req(
        &s.state,
        "POST",
        "/api/v1/admin/physical-models/batch",
        &s.admin,
        Some(json!({
            "op": "create",
            "items": [
                {"channel_id": s.channel_id, "vendor_model_id": "model-d"},
                {"channel_id": s.channel_id, "vendor_model_id": "model-d"}
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["models"].as_array().unwrap().len(), 1);
    // 汇总:种子 1 + a + b + c + d = 5
    let (_, list) = req(
        &s.state,
        "GET",
        &format!("/api/v1/admin/physical-models?channel_id={}", s.channel_id),
        &s.admin,
        None,
    )
    .await;
    assert_eq!(list["total"], 5, "{list}");
}

#[tokio::test]
async fn batch_create_rejects_retired_name_and_filters_existing_anchor() {
    let s = seed_orion().await;
    // PINNACLE_V1 D4(业主要求④):显示名退役 —— 批量项携带 name 即 400,
    // 且校验阶段整批拒绝零残留(对仗旧「撞显示名 409 整批回滚」用例退役)。
    let (status, body) = req(
        &s.state,
        "POST",
        "/api/v1/admin/physical-models/batch",
        &s.admin,
        Some(json!({
            "op": "create",
            "items": [
                {"channel_id": s.channel_id, "vendor_model_id": "fresh-anchor"},
                {"channel_id": s.channel_id, "vendor_model_id": "model-b", "name": "撞名臂退役"}
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "physical_model_name_readonly");
    // 零残留:两项都不得入库(校验先于事务)
    let (_, list) = req(
        &s.state,
        "GET",
        &format!("/api/v1/admin/physical-models?channel_id={}", s.channel_id),
        &s.admin,
        None,
    )
    .await;
    assert_eq!(list["total"], 1, "校验阶段拒绝必须零写入: {list}");

    // 池内已有锚点 → 幂等静默过滤(ORION D4 语义维持);新锚点正常入列
    let seeded_anchor = list["physical_models"][0]["vendor_model_id"]
        .as_str()
        .unwrap()
        .to_string();
    let (status, body) = req(
        &s.state,
        "POST",
        "/api/v1/admin/physical-models/batch",
        &s.admin,
        Some(json!({
            "op": "create",
            "items": [
                {"channel_id": s.channel_id, "vendor_model_id": seeded_anchor},
                {"channel_id": s.channel_id, "vendor_model_id": "fresh-anchor"}
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["models"].as_array().unwrap().len(),
        1,
        "已有锚点应被幂等过滤,仅新锚点创建: {body}"
    );
    assert_eq!(body["models"][0]["vendor_model_id"], "fresh-anchor");
    assert!(
        body["models"][0].get("name").is_none(),
        "PINNACLE D4:批量快照出参零 name 键"
    );
}

#[tokio::test]
async fn batch_create_validates_anchor_and_protocol() {
    let s = seed_orion().await;
    // 空锚点 400
    let (status, _) = req(
        &s.state,
        "POST",
        "/api/v1/admin/physical-models/batch",
        &s.admin,
        Some(json!({
            "op": "create",
            "items": [{"channel_id": s.channel_id, "vendor_model_id": "  "}]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    // NOVA_V1 D4:协议字段退役 —— 批量项携带即 400 physical_model_protocol_readonly
    let (status, body) = req(
        &s.state,
        "POST",
        "/api/v1/admin/physical-models/batch",
        &s.admin,
        Some(json!({
            "op": "create",
            "items": [
                {"channel_id": s.channel_id, "vendor_model_id": "m1", "protocol": "bogus"}
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "physical_model_protocol_readonly");
    // 上限 501 → 400 batch_limit_exceeded
    let items: Vec<Value> = (0..501)
        .map(|i| json!({"channel_id": s.channel_id, "vendor_model_id": format!("m{i}")}))
        .collect();
    let (status, body) = req(
        &s.state,
        "POST",
        "/api/v1/admin/physical-models/batch",
        &s.admin,
        Some(json!({"op": "create", "items": items})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "batch_limit_exceeded");
}

// ─── D6:平台模型 q 搜索 ──────────────────────────────────────────────────────

#[tokio::test]
async fn virtual_models_q_search_filters_and_escapes() {
    let s = seed_orion().await;
    // 种子平台模型 my-gpt;补一个带 `_` 名与另一个普通名
    for name in ["x_y", "other-model"] {
        let (status, body) = req(
            &s.state,
            "POST",
            "/api/v1/admin/virtual-models",
            &s.admin,
            Some(json!({"name": name})),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        assert_envelope(&body, "virtual_model");
    }
    // 无 q = 全量 3
    let (_, list) = req(
        &s.state,
        "GET",
        "/api/v1/admin/virtual-models",
        &s.admin,
        None,
    )
    .await;
    assert_eq!(list["total"], 3, "{list}");
    // 命中(大小写不敏感 LIKE)
    let (_, list) = req(
        &s.state,
        "GET",
        "/api/v1/admin/virtual-models?q=GPT",
        &s.admin,
        None,
    )
    .await;
    assert_eq!(list["total"], 1, "{list}");
    assert_eq!(list["virtual_models"][0]["name"], "my-gpt");
    // `_` 字面匹配(like_escape 转义),不当单字符通配符
    let (_, list) = req(
        &s.state,
        "GET",
        "/api/v1/admin/virtual-models?q=x_y",
        &s.admin,
        None,
    )
    .await;
    assert_eq!(list["total"], 1, "{list}");
    let (_, list) = req(
        &s.state,
        "GET",
        "/api/v1/admin/virtual-models?q=xzy",
        &s.admin,
        None,
    )
    .await;
    assert_eq!(list["total"], 0, "{list}");
}

// ─── D2:目录通道 fail-closed(无 openai 腿接入点 = 不可达)───────────────────

#[tokio::test]
async fn catalog_fails_closed_without_openai_leg_endpoint() {
    let s = seed_orion().await;
    // 停用渠道唯一接入点(custom 渠道 base_url 糖 = 单接入点行)。
    // PROTACTINIUM D2(令②):渠道级「≥1 启用」守卫对全部驱动生效 ⇒ 停最后一条
    // 活跃接入点 = 409(守卫语义自「内置渠道」改判为「渠道级」);零接入点的
    // fail-closed 形态改由**删除**行构造(删除 = 管理员持久意图,不设行数守卫)。
    let (_, eps) = req(
        &s.state,
        "GET",
        &format!("/api/v1/admin/channels/{}/endpoints", s.channel_id),
        &s.admin,
        None,
    )
    .await;
    let ep_id = eps["endpoints"][0]["id"].as_i64().unwrap();
    let (status, body) = req(
        &s.state,
        "PATCH",
        &format!(
            "/api/v1/admin/channels/{}/endpoints/{}",
            s.channel_id, ep_id
        ),
        &s.admin,
        Some(json!({"is_active": false, "force": true})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], "builtin_endpoint_last_active");
    // 删除唯一行 → 目录 → 503 `catalog_no_endpoint`(禁止空 base_url 兜底外发;
    // FERMIUM_V1 D2 改判:配置缺陷归因精确化,退役「暂不可用」误词)
    let (status, body) = req(
        &s.state,
        "DELETE",
        &format!(
            "/api/v1/admin/channels/{}/endpoints/{}",
            s.channel_id, ep_id
        ),
        &s.admin,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = req(
        &s.state,
        "GET",
        &format!("/api/v1/admin/channels/{}/models", s.channel_id),
        &s.admin,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert_eq!(body["error"]["code"], "catalog_no_endpoint");
}

// ─── D14:推理响应文案治理(管理员可定制 + 内置标准)─────────────────────────

#[tokio::test]
async fn error_messages_custom_copy_and_reset() {
    let s = seed_orion().await;
    // PUT 自定义文案 → GET 回读生效值
    let (status, body) = req(
        &s.state,
        "PATCH",
        "/api/v1/admin/settings",
        &s.admin,
        Some(json!({
            "error_messages": {"model_not_found": "模型 {model} 不存在,请联系管理员。"}
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["settings"]["error_messages"]["model_not_found"],
        "模型 {model} 不存在,请联系管理员。"
    );
    // /v1/chat 对不存在模型 → 404 自定义 message + code 保持 model_not_found
    let (status, body) = req(
        &s.state,
        "POST",
        "/v1/chat/completions",
        &s.user,
        Some(json!({"model": "nope", "messages": [{"role": "user", "content": "hi"}]})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["error"]["message"], "模型 nope 不存在,请联系管理员。");
    assert_eq!(body["error"]["code"], "model_not_found");
    assert_eq!(body["error"]["param"], "model");
    // 空串 = 恢复内置默认
    let (status, _) = req(
        &s.state,
        "PATCH",
        "/api/v1/admin/settings",
        &s.admin,
        Some(json!({"error_messages": {"model_not_found": "  "}})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = req(
        &s.state,
        "POST",
        "/v1/chat/completions",
        &s.user,
        Some(json!({"model": "nope", "messages": [{"role": "user", "content": "hi"}]})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(
        body["error"]["message"],
        "The model `nope` does not exist or you do not have access to it."
    );
    // 校验:超长文案 → 400 invalid_error_message
    let long = "x".repeat(513);
    let (status, body) = req(
        &s.state,
        "PATCH",
        "/api/v1/admin/settings",
        &s.admin,
        Some(json!({"error_messages": {"model_not_found": long}})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "invalid_error_message");
}

#[tokio::test]
async fn model_inactive_has_stable_code_and_custom_copy() {
    let s = seed_orion().await;
    // 自定义「候选全停用」文案
    let (status, _) = req(
        &s.state,
        "PATCH",
        "/api/v1/admin/settings",
        &s.admin,
        Some(json!({
            "error_messages": {"model_inactive": "模型已停用,请稍后再试。"}
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    // 停用全部路由候选(种子唯一物理模型)
    let (_, list) = req(
        &s.state,
        "GET",
        &format!("/api/v1/admin/physical-models?channel_id={}", s.channel_id),
        &s.admin,
        None,
    )
    .await;
    let pm_id = list["physical_models"][0]["id"]
        .as_str()
        .unwrap()
        .to_string(); // DUBNIUM D4:id = 专业 ID
    let (status, body) = req(
        &s.state,
        "PATCH",
        &format!("/api/v1/admin/physical-models/{pm_id}"),
        &s.admin,
        Some(json!({"is_active": false, "force": true})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_envelope(&body, "physical_model");
    // 调用 → 503 model_inactive + 自定义文案
    let (status, body) = req(
        &s.state,
        "POST",
        "/v1/chat/completions",
        &s.user,
        Some(json!({"model": "my-gpt", "messages": [{"role": "user", "content": "hi"}]})),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert_eq!(body["error"]["code"], "model_inactive");
    assert_eq!(body["error"]["message"], "模型已停用,请稍后再试。");
}

// ── ORION 收口:用户级并发上限饱和 → 立即 429(可配文案;渠道/模型闸仍排队)──

#[tokio::test]
async fn apogee_jwt_ttl_settings_parity_and_bounds() {
    let s = seed_orion().await;
    // 缺省回显(1007 播种 = 行业缺省)
    let (status, body) = req(&s.state, "GET", "/api/v1/admin/settings", &s.admin, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["settings"]["jwt_access_ttl_secs"], json!(900));
    assert_eq!(body["settings"]["jwt_refresh_ttl_secs"], json!(604_800));
    // PUT 写入 → GET 回读新值
    let (status, body) = req(
        &s.state,
        "PATCH",
        "/api/v1/admin/settings",
        &s.admin,
        Some(json!({"jwt_access_ttl_secs": 1800, "jwt_refresh_ttl_secs": 7200})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = req(&s.state, "GET", "/api/v1/admin/settings", &s.admin, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["settings"]["jwt_access_ttl_secs"], json!(1800));
    assert_eq!(body["settings"]["jwt_refresh_ttl_secs"], json!(7200));
    // 越界 → 400 invalid_jwt_ttl(PATCH 缺省 = 保留,不联动清除)
    let (status, body) = req(
        &s.state,
        "PATCH",
        "/api/v1/admin/settings",
        &s.admin,
        Some(json!({"jwt_access_ttl_secs": 30})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], json!("invalid_jwt_ttl"));
    let (_, body) = req(&s.state, "GET", "/api/v1/admin/settings", &s.admin, None).await;
    assert_eq!(
        body["settings"]["jwt_access_ttl_secs"],
        json!(1800),
        "越界请求不得落库(先校验后写入)"
    );
    let (status, body) = req(
        &s.state,
        "PATCH",
        "/api/v1/admin/settings",
        &s.admin,
        Some(json!({"jwt_refresh_ttl_secs": 2_592_001})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], json!("invalid_jwt_ttl"));
}

// ─── APOGEE D6.1/D6.2:容量 / 查询 / 计划 / 上游超时键四端对等(AP12)──────────
//
// 覆盖:①缺省回显 = 迁移 030 播种值(四端对等基线);②PUT 写入 → GET 回读;
// ③越界 400 且**整请求零副作用**(先校验后写入);④启动生效档键写中附
// `restart_required`,非启动生效键不附(防管理台虚报重启)。
#[tokio::test]
async fn apogee_capacity_and_timeout_settings_parity_and_bounds() {
    let s = seed_orion().await;
    let (status, body) = req(&s.state, "GET", "/api/v1/admin/settings", &s.admin, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // ① 缺省回显 = **有效值**(与 db::settings 常量族同源)。
    // POLONIUM_V1 D6a(第七十二次业主令⑤ / 审计 CR-04)改判:030 播种行仍是 64
    // (改已应用迁移违校验和),但读取处新增硬界 `BODY_LIMIT_MB_GATEWAY_HARD_MAX = 16`
    // ⇒ 管理面回显与 axum `DefaultBodyLimit` 取的都是**夹紧后的有效值**(单一事实,
    // 避免「回显 64 而实际 16」的假象)。
    assert_eq!(body["settings"]["body_limit_mb_gateway"], json!(8));
    assert_eq!(body["settings"]["body_limit_mb_api"], json!(8));
    assert_eq!(body["settings"]["batch_limit"], json!(500));
    assert_eq!(body["settings"]["page_size_max"], json!(100));
    assert_eq!(body["settings"]["group_summary_limit"], json!(200));
    assert_eq!(body["settings"]["by_model_limit"], json!(50));
    assert_eq!(body["settings"]["usage_max_range_days"], json!(366));
    assert_eq!(
        body["settings"]["upstream_request_timeout_secs"],
        json!(600)
    );
    assert_eq!(body["settings"]["upstream_list_timeout_secs"], json!(30));
    assert_eq!(body["settings"]["stream_idle_timeout_secs"], json!(120));
    assert_eq!(body["settings"]["upstream_connect_timeout_secs"], json!(10));
    assert_eq!(body["settings"]["oauth_state_ttl_secs"], json!(600));

    // ② PUT → GET 往返(含 G4 oauth_state_ttl_secs 消孤儿写面)
    let (status, body) = req(
        &s.state,
        "PATCH",
        "/api/v1/admin/settings",
        &s.admin,
        Some(json!({
            "batch_limit": 1000,
            "page_size_max": 500,
            "group_summary_limit": 500,
            "by_model_limit": 100,
            "usage_max_range_days": 30,
            "upstream_request_timeout_secs": 1200,
            "upstream_list_timeout_secs": 60,
            "stream_idle_timeout_secs": 300,
            "oauth_state_ttl_secs": 900,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // 非启动生效键 → 不得附 restart_required(防幽灵提示)
    assert!(body.get("restart_required").is_none(), "{body}");
    let (_, body) = req(&s.state, "GET", "/api/v1/admin/settings", &s.admin, None).await;
    assert_eq!(body["settings"]["batch_limit"], json!(1000));
    assert_eq!(body["settings"]["page_size_max"], json!(500));
    assert_eq!(body["settings"]["group_summary_limit"], json!(500));
    assert_eq!(body["settings"]["by_model_limit"], json!(100));
    assert_eq!(body["settings"]["usage_max_range_days"], json!(30));
    assert_eq!(
        body["settings"]["upstream_request_timeout_secs"],
        json!(1200)
    );
    assert_eq!(body["settings"]["upstream_list_timeout_secs"], json!(60));
    assert_eq!(body["settings"]["stream_idle_timeout_secs"], json!(300));
    assert_eq!(body["settings"]["oauth_state_ttl_secs"], json!(900));

    // ③ 越界 400 invalid_setting_range 且整请求零副作用(先校验后写入):
    //    batch_limit 合法 + page_size_max 越界 → batch_limit 不得落库
    let (status, body) = req(
        &s.state,
        "PATCH",
        "/api/v1/admin/settings",
        &s.admin,
        Some(json!({"batch_limit": 1500, "page_size_max": 99999})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], json!("invalid_setting_range"));
    let (_, body) = req(&s.state, "GET", "/api/v1/admin/settings", &s.admin, None).await;
    assert_eq!(
        body["settings"]["batch_limit"],
        json!(1000),
        "同请求内合法键不得因后位越界而落库"
    );
    // oauth_state_ttl_secs 越界(域 120..=1800 同读取器)
    let (status, body) = req(
        &s.state,
        "PATCH",
        "/api/v1/admin/settings",
        &s.admin,
        Some(json!({"oauth_state_ttl_secs": 60})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], json!("invalid_setting_range"));
    // 上游超时越界 → invalid_timeout_setting
    let (status, body) = req(
        &s.state,
        "PATCH",
        "/api/v1/admin/settings",
        &s.admin,
        Some(json!({"upstream_list_timeout_secs": 9999})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], json!("invalid_timeout_setting"));

    // ④ 启动生效档:body_limit_* / upstream_connect_timeout_secs → restart_required
    let (status, body) = req(
        &s.state,
        "PATCH",
        "/api/v1/admin/settings",
        &s.admin,
        Some(json!({"body_limit_mb_api": 16, "upstream_connect_timeout_secs": 20})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["restart_required"], json!(true), "{body}");
    assert_eq!(body["settings"]["body_limit_mb_api"], json!(16));
    assert_eq!(body["settings"]["upstream_connect_timeout_secs"], json!(20));
}

// ─── CADMIUM_V1 R1/R2:Offer 状态分列 + 目录与调用同判据 ─────────────────────
// 病灶(生产取证 192.0.2.10 @28555c4):`authorize` 把「名字不存在 / 管理员已停
// 这个平台模型 / 无权限」三态压成一枚 404 `model_not_found`,出参句子对第二种
// 情形**在事实上为假**,客户端因此持续重试(同一被停模型 3 天 3 866 条失败,
// 占当时窗口失败的 74.6%)。同时 `/v1/models` 只过 `is_active`、不看候选是否
// 还有活跃腿 ⇒ 「活跃但零腿」的广告出去必 503,正面撞自订不变量 V16。

/// R1:被管理员停用的平台模型 = `503 model_withdrawn`,不再是那句为假的 404;
/// R2:它同时从目录里消失(目录判据 == 调用判据)。
#[tokio::test]
async fn cadium_withdrawn_offer_is_503_model_withdrawn() {
    let s = seed_orion().await;
    sqlx::query("UPDATE virtual_models SET is_active = 0 WHERE name = 'my-gpt'")
        .execute(&s.state.platform.pool)
        .await
        .unwrap();

    let (status, body) = req(
        &s.state,
        "POST",
        "/v1/chat/completions",
        &s.user,
        Some(json!({"model": "my-gpt", "messages": [{"role": "user", "content": "hi"}]})),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert_eq!(body["error"]["code"], "model_withdrawn", "{body}");
    // 不是客户端的错 ⇒ 服务端档 type(与 `model_inactive`/`no_physical_models_routed`
    // 同用 openai::ERROR_TYPE_SERVER = "server_error");占位符 {model} 仍渲染出请求名
    assert_eq!(body["error"]["type"], "server_error", "{body}");
    assert_eq!(body["error"]["param"], "model", "{body}");
    assert!(
        body["error"]["message"]
            .as_str()
            .is_some_and(|m| m.contains("my-gpt")),
        "下架文案须点名模型: {body}"
    );

    // 同名不存在与已下架必须分码:目录里根本没有的名字仍走防枚举 404
    let (status, body) = req(
        &s.state,
        "POST",
        "/v1/chat/completions",
        &s.user,
        Some(json!({"model": "nope", "messages": [{"role": "user", "content": "hi"}]})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["error"]["code"], "model_not_found", "{body}");

    // INDIUM_V1 D2(V211/AC-06):authorize 已解析出行 ⇒ 失败行必带
    // virtual_model_id;防枚举 not_found(无行可指)保持 NULL,不得伪造。
    s.state.business.reporter.flush().await.unwrap();
    let withdrawn_vm: (Option<i64>,) = sqlx::query_as(
        "SELECT virtual_model_id FROM call_logs \
         WHERE error_code = 'model_withdrawn' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&s.state.platform.pool)
    .await
    .unwrap();
    assert!(
        withdrawn_vm.0.is_some(),
        "INDIUM D2:已解析出行的失败必须落 virtual_model_id(现网 320 条全 NULL 的根因)"
    );
    let notfound_vm: (Option<i64>,) = sqlx::query_as(
        "SELECT virtual_model_id FROM call_logs \
         WHERE error_code = 'model_not_found' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&s.state.platform.pool)
    .await
    .unwrap();
    assert!(
        notfound_vm.0.is_none(),
        "防枚举 not_found 无行可指 ⇒ 必须 NULL"
    );

    // R2 目录侧:已下架的名字不得再被 advertise
    let (status, body) = req(&s.state, "GET", "/v1/models", &s.user, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let ids: Vec<&str> = body["data"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|m| m["id"].as_str())
        .collect();
    assert!(!ids.contains(&"my-gpt"), "下架模型仍在目录: {ids:?}");
}

/// R2:活跃但**零活跃腿**的平台模型 —— 目录不列(V140/V16),调用期 503 归位。
#[tokio::test]
async fn cadium_unroutable_offer_is_neither_advertised_nor_callable() {
    let s = seed_orion().await;
    sqlx::query("UPDATE virtual_model_routes SET is_active = 0")
        .execute(&s.state.platform.pool)
        .await
        .unwrap();

    let (status, body) = req(&s.state, "GET", "/v1/models", &s.user, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let ids: Vec<&str> = body["data"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|m| m["id"].as_str())
        .collect();
    assert!(!ids.contains(&"my-gpt"), "无腿模型仍在目录: {ids:?}");

    let (status, body) = req(
        &s.state,
        "POST",
        "/v1/chat/completions",
        &s.user,
        Some(json!({"model": "my-gpt", "messages": [{"role": "user", "content": "hi"}]})),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert_eq!(body["error"]["code"], "no_physical_models_routed", "{body}");

    // 另一半区:路由行在位、但承载它的上游模型被停用 ⇒ 目录同样剔除,
    // 而调用期给出**更精确**的 `model_inactive`(候选循环的既有归因精度)。
    // 这条断言之所以要立,是因为 CADMIUM 设计期一度想在 authorize 里也查
    // 同一判据 —— 那会把两个不同事实压成同一码,反而倒退(实施修正见任务书 §9)。
    sqlx::query("UPDATE virtual_model_routes SET is_active = 1")
        .execute(&s.state.platform.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE physical_models SET is_active = 0")
        .execute(&s.state.platform.pool)
        .await
        .unwrap();
    let (_, body) = req(&s.state, "GET", "/v1/models", &s.user, None).await;
    let ids: Vec<&str> = body["data"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|m| m["id"].as_str())
        .collect();
    assert!(
        !ids.contains(&"my-gpt"),
        "承载模型已停用的条目仍在目录: {ids:?}"
    );
    let (status, body) = req(
        &s.state,
        "POST",
        "/v1/chat/completions",
        &s.user,
        Some(json!({"model": "my-gpt", "messages": [{"role": "user", "content": "hi"}]})),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert_eq!(body["error"]["code"], "model_inactive", "{body}");
}

/// R1 四端对等:新文案键可定制、空串恢复内置默认(与既有 13 键同规)。
#[tokio::test]
async fn cadium_model_withdrawn_copy_admin_configurable_and_resettable() {
    let s = seed_orion().await;
    let (status, body) = req(
        &s.state,
        "PATCH",
        "/api/v1/admin/settings",
        &s.admin,
        Some(json!({
            "error_messages": {"model_withdrawn": "模型 {model} 已下架，请换一个。"}
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["settings"]["error_messages"]["model_withdrawn"],
        "模型 {model} 已下架，请换一个。"
    );

    sqlx::query("UPDATE virtual_models SET is_active = 0 WHERE name = 'my-gpt'")
        .execute(&s.state.platform.pool)
        .await
        .unwrap();
    let (_, body) = req(
        &s.state,
        "POST",
        "/v1/chat/completions",
        &s.user,
        Some(json!({"model": "my-gpt", "messages": [{"role": "user", "content": "hi"}]})),
    )
    .await;
    assert_eq!(body["error"]["message"], "模型 my-gpt 已下架，请换一个。");

    // 空串 = 删键回落内置默认(单源 ERROR_MESSAGE_DEFAULTS)
    let (status, _) = req(
        &s.state,
        "PATCH",
        "/api/v1/admin/settings",
        &s.admin,
        Some(json!({"error_messages": {"model_withdrawn": ""}})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, body) = req(
        &s.state,
        "POST",
        "/v1/chat/completions",
        &s.user,
        Some(json!({"model": "my-gpt", "messages": [{"role": "user", "content": "hi"}]})),
    )
    .await;
    assert_eq!(body["error"]["code"], "model_withdrawn", "{body}");
    assert!(
        !body["error"]["message"]
            .as_str()
            .unwrap_or_default()
            .contains("请换一个"),
        "恢复默认后仍吐自定义文案: {body}"
    );
}

/// UNBIOCTIUM 令⑨⑫⑬(改判,推翻 UNBISEPTIUM D2-3 / WO-126 令①「目录不说谎」
/// 的实例可见性传播):实例开放性(is_public)与平台模型可见性/可调性**解耦**
/// —— 平台模型对用户负责,上游/实例层对平台模型负责,禁止跨层感知。
///
/// 基座:非公开实例(is_public=0)承载平台模型唯一活跃腿。断言三面:
/// ① 模型照常在 /v1/models 与 /v1/catalog/models 宣告,普通用户调用真通;
/// ② 管理员与普通用户两面集合逐项相等(除管理面外零旁路);
/// ③ 实例开放性语义不变(令⑭):用户实例目录隐藏非公开实例
///    (提交闸 instance_private 由 radon 复归测试在案)。
#[tokio::test]
async fn unbioctium_instance_openness_does_not_leak_into_model_visibility() {
    let upstream = spawn_mock_upstream(MockMode::Ok).await;
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, upstream.base_url.clone());
    let root = users::register_auto(&pool, "root", Some("root@x.com"), "hash")
        .await
        .unwrap();
    let admin = access_token(&state, &root.id);
    let seed = seed_full(&pool, &upstream.base_url, "priority_weight", 1).await;
    let user = access_token(&state, &seed.user_id);
    // 实例转非公开(令⑭:开放性只影响实例发现与凭证提交,不影响模型)
    sqlx::query("UPDATE provider_instances SET is_public = 0 WHERE channel_id = ?1")
        .bind(seed.channel_id)
        .execute(&pool)
        .await
        .unwrap();

    // ① 模型照常宣告(两面)+ 调用真通 —— 开放性不跨层
    let (_, body_models) = req(&state, "GET", "/v1/models", &user, None).await;
    let ids: Vec<&str> = body_models["data"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|m| m["id"].as_str())
        .collect();
    assert!(
        ids.contains(&"my-gpt"),
        "非公开实例承载的模型被 /v1/models 跨层隐藏(令⑨违规): {ids:?}"
    );
    let (_, body) = req(&state, "GET", "/api/v1/catalog/models", &user, None).await;
    let names: Vec<&str> = body["data"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|m| m["name"].as_str())
        .collect();
    assert!(
        names.contains(&"my-gpt"),
        "非公开实例承载的模型被目录面跨层隐藏(令⑨违规): {names:?}"
    );
    let (status, body) = req(
        &state,
        "POST",
        "/v1/chat/completions",
        &user,
        Some(json!({"model": "my-gpt", "messages": [{"role": "user", "content": "hi"}]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "非公开实例腿调用被拦截: {body}");

    // ② 管理员与普通用户同尺:两面集合逐项相等(令⑬)
    let (_, body_admin) = req(&state, "GET", "/v1/models", &admin, None).await;
    let mut admin_ids: Vec<&str> = body_admin["data"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|m| m["id"].as_str())
        .collect();
    admin_ids.sort_unstable();
    let mut user_ids: Vec<&str> = body_models["data"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|m| m["id"].as_str())
        .collect();
    user_ids.sort_unstable();
    assert_eq!(
        admin_ids, user_ids,
        "管理员/普通用户模型集不等(管理员仅应多管理权限)"
    );

    // ③ 实例开放性语义仍在:用户实例目录隐藏非公开实例(令⑭)
    let instance_id: i64 =
        sqlx::query_scalar("SELECT id FROM provider_instances WHERE channel_id = ?1")
            .bind(seed.channel_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let (_, body) = req(&state, "GET", "/api/v1/provider-instances", &user, None).await;
    assert!(
        !body["provider_instances"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["id"] == instance_id),
        "非公开实例泄漏进用户实例目录: {body}"
    );
}

/// C5 ghost-audit 收口(WO-111 G14,令㉒):调用环服役闸与目录同尺(实例行存在性)。
///
/// agnes 幽灵应答形态复现基座(2026-11-06 取证):渠道/pm/路由全活跃但实例行缺位
/// —— 目录侧 `ROUTABLE_WHERE` 的 `JOIN provider_instances` 早已剔除,调用侧可见性
/// 闸有意放行管理员 ⇒ 缺行幽灵腿此前对管理员照常应答(「看不见但照常路由」,
/// 2026-11-05 业主实测一次成功应答)。迁移 153 起实例启停态住渠道镜像
/// (`channels.is_active`),pi 行无启停位 ⇒ 本闸判「行存在性」。断言:
/// ① 实例行删除(agnes 原始形态:agens1 无实例行)—— 目录剔除 + 管理员调用
///    503 `no_available_upstream`(fail-closed,非 500);
/// ② 行恢复(同夹具形态 INSERT)—— 目录恢复 + 调用真通(闸不误伤)。
#[tokio::test]
async fn copernicium_ghost_leg_instance_serving_gate() {
    let upstream = spawn_mock_upstream(MockMode::Ok).await;
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, upstream.base_url.clone());
    let root = users::register_auto(&pool, "root", Some("root@x.com"), "hash")
        .await
        .unwrap();
    // 管理员钱包注资:预授权冻结(402)先于候选解析,无余额的管理员到不了服役闸
    fund_wallet(&pool, &root.id, FIXTURE_FUNDING_MICROS).await;
    let admin = access_token(&state, &root.id);
    let seed = seed_full(&pool, &upstream.base_url, "priority_weight", 1).await;
    let instance_uid: String =
        sqlx::query_scalar("SELECT instance_uid FROM provider_instances WHERE channel_id = ?1")
            .bind(seed.channel_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let slug: String = sqlx::query_scalar("SELECT slug FROM channels WHERE id = ?1")
        .bind(seed.channel_id)
        .fetch_one(&pool)
        .await
        .unwrap();

    // ① 实例行删除(agnes 原始形态):渠道活跃但无实例行 ⇒ 同尺 fail-closed
    sqlx::query("DELETE FROM provider_instances WHERE channel_id = ?1")
        .bind(seed.channel_id)
        .execute(&pool)
        .await
        .unwrap();
    let (_, body) = req(&state, "GET", "/v1/models", &admin, None).await;
    let ids: Vec<&str> = body["data"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|m| m["id"].as_str())
        .collect();
    assert!(
        !ids.contains(&"my-gpt"),
        "缺实例行幽灵腿仍被目录宣告(同尺缺口): {ids:?}"
    );
    let (status, body) = req(
        &state,
        "POST",
        "/v1/chat/completions",
        &admin,
        Some(json!({"model": "my-gpt", "messages": [{"role": "user", "content": "hi"}]})),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert_eq!(
        body["error"]["code"], "model_inactive",
        "缺实例行幽灵腿对管理员应答(agnes 形态;服役闸计数 = inactive 类 ⇒ 精确归因): {body}"
    );

    // ② 行恢复(同夹具形态):闸不误伤,目录恢复 + 调用真通
    sqlx::query(
        "INSERT INTO provider_instances \
         (instance_uid, slug, display_name, driver_name, channel_id, config, created_at, updated_at) \
         VALUES (?, ?, ?, 'custom', ?, '{}', ?, ?)",
    )
    .bind(&instance_uid)
    .bind(&slug)
    .bind(&slug)
    .bind(seed.channel_id)
    .bind(hermes_router_gateway::db::now_epoch().epoch())
    .bind(hermes_router_gateway::db::now_epoch().epoch())
    .execute(&pool)
    .await
    .unwrap();
    let (_, body) = req(&state, "GET", "/v1/models", &admin, None).await;
    let ids: Vec<&str> = body["data"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|m| m["id"].as_str())
        .collect();
    assert!(ids.contains(&"my-gpt"), "服役闸误伤在役腿: {ids:?}");
    let (status, body) = req(
        &state,
        "POST",
        "/v1/chat/completions",
        &admin,
        Some(json!({"model": "my-gpt", "messages": [{"role": "user", "content": "hi"}]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "恢复后调用失败: {body}");
}
