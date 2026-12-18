//! FERMIUM_V1(第九十七次业主八令)验收:目录韧性 + 上游模型管理对标 +
//! 凭证管理批量 + 凭证提交类型一等公民。
//!
//! 覆盖(对应任务书 FM/AC 编号):
//!  * D5 令⑥ —— 实例模型列表 `q` 模糊 + 服务端分页;批量 `delete`(被引用
//!    拒删逐项回报);`/references` 引用查看端点;
//!  * D3 令④ —— 目录腿回落与流型声明闸
//!    (权威源,`degraded=false`);
//!  * D2 令② —— 目录腿归因:无 openai 兼容腿 = 精确码 `catalog_no_endpoint`
//!    (不再折叠成 upstream_catalog_unavailable);
//!  * D6 令⑦ —— 用户凭证批量端点(enable/disable/delete;set-based 单事务,
//!    跨属主逐项 404 语义);
//!  * D7 令⑧ —— 凭证提交类型闭集:auth_method 越域 400;账密(custom 驱动)
//!    提交落 `account_key` 轨。

mod common;

use axum::body::Body;
use axum::http::{HeaderMap, Request, StatusCode};
use common::*;
use hermes_router_gateway::{build_app, db::users, AppState};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

async fn call(
    state: &AppState,
    method: &str,
    uri: &str,
    token: &str,
    body: Option<Value>,
) -> (StatusCode, Value, HeaderMap) {
    let mut req = Request::builder().method(method).uri(uri);
    for (k, v) in bearer(token) {
        req = req.header(k.unwrap(), v);
    }
    let body = match body {
        Some(v) => {
            req = req.header("content-type", "application/json");
            Body::from(v.to_string())
        }
        None => Body::empty(),
    };
    let resp = build_app(state.clone())
        .oneshot(req.body(body).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let headers = resp.headers().clone();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        headers,
    )
}

async fn setup() -> (
    AppState,
    sqlx::SqlitePool,
    tempfile::TempDir,
    MockUpstream,
    String,
    String,
) {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let cfg = test_config(&pool_path(&dir));
    // custom(委托脚手架,mock 上游)
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    let admin = users::register_auto(&pool, "fermium-admin", Some("fermium@x.com"), "h")
        .await
        .unwrap();
    let token = access_token(&state, &admin.id);
    (state, pool, dir, mock, admin.id, token)
}

async fn create_custom_instance(state: &AppState, token: &str, base_url: &str) -> (String, i64) {
    let (status, body, _) = call(
        state,
        "POST",
        "/api/v1/admin/provider-instances",
        token,
        Some(json!({
            "display_name": "Fermium Instance",
            "driver_name": "custom",
            "base_url": base_url,
            "protocols": ["openai-completions"]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let instance = &body["provider_instance"];
    // DUBNIUM_V1 D4:`id` 出参 = 专业 ID(TEXT);行内 int id / 执行腿由 uid 从库内解出。
    let instance_uid = instance["id"].as_str().unwrap().to_string();
    let channel_id: i64 =
        sqlx::query_scalar("SELECT channel_id FROM provider_instances WHERE instance_uid = ?")
            .bind(&instance_uid)
            .fetch_one(&state.business.pool)
            .await
            .unwrap();
    (instance_uid, channel_id)
}

async fn add_model(state: &AppState, token: &str, instance_id: &str, vendor_id: &str) -> String {
    let (status, body, _) = call(
        state,
        "POST",
        &format!("/api/v1/admin/provider-instances/{instance_id}/models"),
        token,
        Some(json!({
            "vendor_model_id": vendor_id,
            "input_price": 1.0,
            "output_price": 2.0,
            "display_name": format!("Display {vendor_id}"),
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    body["instance_model"]["id"].as_str().unwrap().to_string()
}

/// D5 令⑥:列表 = 平台模型同档 —— q 模糊(vendor_model_id / display_name 双列,
/// 通配符转义)+ 服务端分页(total 全集;page/page_size 回显)。
#[tokio::test]
async fn instance_models_search_and_pagination() {
    let (state, _pool, _dir, mock, _admin, token) = setup().await;
    let (instance_id, _ch) = create_custom_instance(&state, &token, &mock.base_url).await;
    for name in ["alpha", "beta", "gamma", "delta", "epsilon"] {
        add_model(&state, &token, &instance_id, name).await;
    }

    // 无参数 = 首页全量,page/page_size 回显
    let (status, body, _) = call(
        &state,
        "GET",
        &format!("/api/v1/admin/instance-models?instance_uid={instance_id}"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["total"], 5, "{body}");
    assert_eq!(body["page"], 1, "{body}");
    assert_eq!(
        body["instance_models"].as_array().unwrap().len(),
        5,
        "{body}"
    );

    // 分页窗口:page_size=2 → 2 行 + total 5(全集)
    let (status, body, _) = call(
        &state,
        "GET",
        &format!("/api/v1/admin/instance-models?instance_uid={instance_id}&page_size=2&page=2"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["total"], 5, "{body}");
    assert_eq!(body["page"], 2, "{body}");
    assert_eq!(body["page_size"], 2, "{body}");
    assert_eq!(
        body["instance_models"].as_array().unwrap().len(),
        2,
        "{body}"
    );

    // q 命中 wire 锚
    let (status, body, _) = call(
        &state,
        "GET",
        &format!("/api/v1/admin/instance-models?instance_uid={instance_id}&q=alp"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["total"], 1, "{body}");
    assert_eq!(
        body["instance_models"][0]["vendor_model_id"], "alpha",
        "{body}"
    );

    // NOBELIUM_V1 D3:展示名退役 —— 旧名搜索零命中(搜索键 = wire 锚单源)
    let (status, body, _) = call(
        &state,
        "GET",
        &format!("/api/v1/admin/instance-models?instance_uid={instance_id}&q=Display%20gam"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["total"], 0, "{body}");

    // q 里的通配符按字面量处理(LIKE 转义单源):`a%` 不等于 `a` + 任意后缀
    let (status, body, _) = call(
        &state,
        "GET",
        &format!("/api/v1/admin/instance-models?instance_uid={instance_id}&q=a%25"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["total"], 0, "{body}");

    // 单实例端点同档(GET /admin/provider-instances/{id}/models)
    let (status, body, _) = call(
        &state,
        "GET",
        &format!("/api/v1/admin/provider-instances/{instance_id}/models?q=delta&page_size=10"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["total"], 1, "{body}");
    assert_eq!(
        body["instance_models"][0]["vendor_model_id"], "delta",
        "{body}"
    );
}

/// D5 令⑥:批量 delete —— 被映射引用的行拒删并逐项回报;删除走级联单源。
#[tokio::test]
async fn instance_models_batch_delete_skips_referenced() {
    let (state, pool, _dir, mock, _admin, token) = setup().await;
    let (instance_id, _ch) = create_custom_instance(&state, &token, &mock.base_url).await;
    let free_a = add_model(&state, &token, &instance_id, "free-a").await;
    let free_b = add_model(&state, &token, &instance_id, "free-b").await;
    let routed = add_model(&state, &token, &instance_id, "routed").await;

    // 虚拟模型 + 路由腿(引用 routed)
    let (status, vm, _) = call(
        &state,
        "POST",
        "/api/v1/admin/virtual-models",
        &token,
        Some(json!({"name": "fm-vm", "input_price": 1.0})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{vm}");
    let vm_id = vm["virtual_model"]["id"].as_i64().unwrap();
    let (status, route, _) = call(
        &state,
        "POST",
        &format!("/api/v1/admin/virtual-models/{vm_id}/routes"),
        &token,
        Some(json!({"physical_model_uid": routed, "weight": 100, "priority": 0})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{route}");

    // 引用查看端点:routes 面(引用前 0,引用后 1)
    let (status, body, _) = call(
        &state,
        "GET",
        &format!("/api/v1/admin/instance-models/{routed}/references"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let refs = body["references"].as_array().unwrap();
    assert_eq!(refs.len(), 1, "{body}");
    assert_eq!(refs[0]["virtual_model_name"], "fm-vm", "{body}");
    let (status, body, _) = call(
        &state,
        "GET",
        &format!("/api/v1/admin/instance-models/{free_a}/references"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["references"].as_array().unwrap().len(), 0, "{body}");
    // 未知模型 = 404
    let (status, _, _) = call(
        &state,
        "GET",
        "/api/v1/admin/instance-models/999999/references",
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // 批量 delete 三枚(令⑩:级联删路由腿,不再按引用跳过;ids 载荷 = uid 集)
    let routes_before: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM virtual_model_routes WHERE physical_model_id = (SELECT id FROM physical_models WHERE model_uid = ?)")
            .bind(&routed)
            .fetch_one(&pool)
            .await
            .unwrap();
    let (status, body, _) = call(
        &state,
        "POST",
        "/api/v1/admin/instance-models/batch",
        &token,
        Some(json!({"action": "delete", "ids": [free_a, free_b, routed]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["deleted"], 3, "{body}");
    assert_eq!(body["requested"], 3, "{body}");
    assert_eq!(body["routes_removed"], routes_before, "{body}");
    let remaining: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM physical_models")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(remaining, 0, "被引用行同样删除(级联解绑)");
    let routed_left: Option<(i64,)> =
        sqlx::query_as("SELECT id FROM physical_models WHERE vendor_model_id = 'routed'")
            .fetch_optional(&pool)
            .await
            .unwrap();
    assert!(routed_left.is_none());
    // 未知 action 仍 400(闭集收口;ids 载荷随 D4 换 uid 串,int 形态在
    // extractor 即 422,到不了 handler 的闭集判定)
    let (status, body, _) = call(
        &state,
        "POST",
        "/api/v1/admin/instance-models/batch",
        &token,
        Some(json!({"action": "purge", "ids": ["mdl_00000000-0000-0000-0000-000000000000"]})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
}

/// D2 令②目录腿归因 → **UNQUADNILIUM_V1 令④改判**：自带目录腿的驱动
/// （custom 的 list_models = `GET {base}/v1/models`）在仅 anthropic 接入点时，
/// 目录腿**回落到该驱动自己声明 ∩ 接入点实服的协议** —— 目录照常 200 live。
/// （旧判 = 503 `catalog_no_endpoint`，对声明 `list_models` 能力位的驱动是
/// 误伤；真机实证后改判。无端点/无能力位的精确码判据不变。）
#[tokio::test]
async fn catalog_without_openai_leg_falls_back_to_driver_catalog() {
    let (state, _pool, _dir, mock, _admin, token) = setup().await;
    let (instance_id, _ch) = create_custom_instance(&state, &token, &mock.base_url).await;
    // 凭据在位(排他化:故障归接入点,非凭据)
    let (status, body, _) = call(
        &state,
        "POST",
        &format!("/api/v1/admin/provider-instances/{instance_id}/credentials"),
        &token,
        Some(json!({"api_key": "sk-fermium", "label": "k1"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    // 接入点改档为 anthropic 专用 ⇒ 无 openai 目录腿,回落驱动自有目录腿
    let (status, body, _) = call(
        &state,
        "PATCH",
        &format!("/api/v1/admin/provider-instances/{instance_id}"),
        &token,
        Some(json!({
            "endpoints": [{"base_url": mock.base_url, "protocols": ["anthropic-messages"]}]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body, _) = call(
        &state,
        "GET",
        &format!("/api/v1/admin/provider-instances/{instance_id}/catalog/preview"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["source"], "live", "{body}");
    let n = body["models"].as_array().map_or(0, |a| a.len());
    assert!(n >= 3, "mock 目录应整单返回: {body}");
}

/// UNBIQUADIUM_V1 D6(WO-122 令②):目录腿扩口正例 —— responses 腿接入点 =
/// 合法目录腿(OpenAI 家族两协议同享 `GET {base}/models`;responses-only 驱动
/// responses-only 驱动此前被硬编码 completions 判结构性 503 `catalog_no_endpoint`)。
#[tokio::test]
async fn catalog_serves_via_openai_responses_leg() {
    let (state, _pool, _dir, mock, _admin, token) = setup().await;
    let (status, body, _) = call(
        &state,
        "POST",
        "/api/v1/admin/provider-instances",
        &token,
        Some(json!({
            "display_name": "Responses Leg Instance",
            "driver_name": "custom",
            "base_url": mock.base_url,
            "protocols": ["openai-responses"]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let instance_id = body["provider_instance"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let (status, body, _) = call(
        &state,
        "GET",
        &format!("/api/v1/admin/provider-instances/{instance_id}/catalog/preview"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let ids: Vec<&str> = body["models"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|m| m["name"].as_str())
        .collect();
    assert!(ids.contains(&"mock-a"), "{body}");
}

/// D6 令⑦:用户凭证批量端点 —— enable/disable/delete 单事务 set-based;
/// 跨属主逐项 404 语义;他人 id 不被触碰。
#[tokio::test]
async fn user_credential_batch_enable_disable_delete() {
    let _ = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::ERROR)
        .try_init();
    let (state, pool, _dir, mock, _admin, token) = setup().await;
    let (instance_id, _ch) = create_custom_instance(&state, &token, &mock.base_url).await;
    // 两名用户各提交一条凭证
    let other = users::register_auto(&pool, "fermium-other", Some("o@x.com"), "h")
        .await
        .unwrap();
    let other_token = access_token(&state, &other.id);
    let mut mine_ids = Vec::new();
    for label in ["mine-a", "mine-b"] {
        let (status, body, _) = call(
            &state,
            "POST",
            &format!("/api/v1/provider-instances/{instance_id}/credentials"),
            &token,
            Some(json!({"api_key": format!("key-{label}"), "label": label})),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        mine_ids.push(
            body["provider_credential"]["id"]
                .as_str()
                .unwrap()
                .to_string(),
        );
    }
    let (status, other_body, _) = call(
        &state,
        "POST",
        &format!("/api/v1/provider-instances/{instance_id}/credentials"),
        &other_token,
        Some(json!({"api_key": "key-other", "label": "other"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{other_body}");
    let other_id = other_body["provider_credential"]["id"]
        .as_str()
        .unwrap()
        .to_string();

    // 批量停用(本人两枚)
    let (status, body, _) = call(
        &state,
        "POST",
        "/api/v1/provider-credentials/batch",
        &token,
        Some(json!({"action": "disable", "ids": mine_ids})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["updated"], 2, "{body}");
    let inactive: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM provider_credentials p \
         JOIN channel_credentials c ON c.id = p.channel_credential_id \
         WHERE p.submitter_user_id = (SELECT id FROM users WHERE username = 'fermium-admin') \
         AND c.is_active = 0",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(inactive, 2, "{body}");

    // 批量启用
    let (status, body, _) = call(
        &state,
        "POST",
        "/api/v1/provider-credentials/batch",
        &token,
        Some(json!({"action": "enable", "ids": mine_ids})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["updated"], 2, "{body}");

    // 跨属主:他人 id 混入 = 逐项 404 语义(updated 只含本人命中;他人行零触碰)
    let (status, body, _) = call(
        &state,
        "POST",
        "/api/v1/provider-credentials/batch",
        &token,
        Some(json!({"action": "delete", "ids": [mine_ids[0], other_id]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["deleted"], 1, "{body}");
    assert_eq!(body["skipped_not_owned"], 1, "{body}");
    let other_alive: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM provider_credentials WHERE credential_uid = ?")
            .bind(other_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(other_alive, 1, "他人凭证必须零触碰");

    // 空集 / 越限 400
    let (status, body, _) = call(
        &state,
        "POST",
        "/api/v1/provider-credentials/batch",
        &token,
        Some(json!({"action": "delete", "ids": []})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "invalid_credential_batch", "{body}");
}

/// D7 令⑧:凭证提交类型闭集 —— auth_method 越域 = 400
/// `credential_kind_not_allowed` / 未声明手贴的驱动拒手贴;custom 驱动账密
/// 轨落 account_key。
#[tokio::test]
async fn credential_submission_type_closed_set() {
    let (state, pool, _dir, mock, _admin, token) = setup().await;
    let (instance_id, _ch) = create_custom_instance(&state, &token, &mock.base_url).await;

    // COPERNICIUM S02(G1-T3)改判:custom 收口 = credential_acquisition 单值 ApiKey,
    // account_password 账密轨退役 —— 手贴即 422(闭集 = 驱动声明手贴集)
    let (status, body, _) = call(
        &state,
        "POST",
        &format!("/api/v1/provider-instances/{instance_id}/credentials"),
        &token,
        Some(json!({
            "auth_method": "account_password",
            "account_key": "user@example.com",
            "api_key": "passw0rd",
            "label": "acct"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(
        body["error"]["code"], "credential_auth_method_unsupported",
        "{body}"
    );
    let _ = pool;

    // 越域类型 = 422(闭集 = 驱动 credential_acquisition 手贴集;Protactinium D1 语义)
    let (status, body, _) = call(
        &state,
        "POST",
        &format!("/api/v1/provider-instances/{instance_id}/credentials"),
        &token,
        Some(json!({"auth_method": "carrier_pigeon", "api_key": "k"})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(
        body["error"]["code"], "credential_auth_method_unsupported",
        "{body}"
    );

    let _ = instance_id;
}
