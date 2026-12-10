//! HYDRARGYUM_V1 D6 验收(任务书 §3 D6 / AC-13 / AC-14 / AC-16):
//! 错误契约登记簿 —— 码字典落库、管理面可改、越界组合可观测。
//!
//! 判据三条(行为级,不量代码形状):
//! * AC-13 覆盖:代码面每个稳定码在登记簿必有行(由宪审臂 HG-08 在源码面把关,
//!   本件在**库面**复核同一事实 —— 迁移 088 真跑后表内行数与派生面一致);
//! * AC-14 台账实见码必须有登记行(含上游原码经归一后的稳定码);
//! * AC-16 违例组合:把某码的允许责任域收窄成只含 `client` 后,上游同码行入台账
//!   仍归 `upstream`(归域单源不被登记簿改写),且**该组合被运行期计数报出**。

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::{build_app, AppState};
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

async fn setup() -> (AppState, SqlitePool, tempfile::TempDir, String) {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into());
    let admin_row =
        hermes_router_gateway::db::users::register_auto(&pool, "root", Some("root@x.com"), "hash")
            .await
            .unwrap();
    let admin = state
        .platform
        .jwt
        .issue_access(&admin_row.id, 0, 900)
        .unwrap();
    // 与生产 bootstrap 同形:登记簿启动装载(测试直连 build_state 不走 bootstrap)
    (state, pool, dir, admin)
}

/// AC-13(库面)+ 登记簿读面:迁移 088 真跑后表内行数与派生面一致,且六值闭集随出参下发。
#[tokio::test]
async fn error_registry_is_seeded_and_listable() {
    let (state, pool, _dir, admin) = setup().await;
    let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM error_registry")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(total >= 200, "登记簿行数必须覆盖代码面全部码(实得 {total})");

    let (status, body) = req(&state, "GET", "/api/v1/admin/error-registry", &admin, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["total"], json!(total));
    assert_eq!(
        body["sources"],
        json!(["client", "offer", "routing", "driver", "upstream", "platform"]),
        "主责域闭集必须随出参下发(前端下拉与写侧校验同源): {body}"
    );
    let items = body["items"].as_array().unwrap();
    let found = items
        .iter()
        .find(|r| r["code"] == json!("model_not_found"))
        .expect("`model_not_found` 必须在册(生产台账实见码)");
    assert_eq!(found["http_status"], json!(404));
    assert_eq!(found["is_protection"], json!(0));
    // 保护性拒绝闭集必须在册且置位(单源 = error.rs 常量;BERKELIUM D5 起只剩
    // `rate_limit_exceeded` —— 另两枚构造器随令④退役且已从登记簿死行清算)
    {
        let code = "rate_limit_exceeded";
        let r = items.iter().find(|r| r["code"] == json!(code)).expect(code);
        assert_eq!(r["is_protection"], json!(1), "{code} 必须标保护性拒绝");
    }
    // 同码多状态(V-010 同族)必须如实登记,不隐藏
    let multi = items
        .iter()
        .find(|r| r["code"] == json!("insufficient_balance"))
        .expect("insufficient_balance");
    assert_eq!(multi["http_status"], json!(402));
    assert_eq!(multi["http_status_alts"], json!("400"));
    // 动态状态码(驱动侧 OAuth):状态 NULL + 派生来源含 dynamic
    let dyn_row = items
        .iter()
        .find(|r| r["code"] == json!("upstream_envelope_unrecognized"))
        .expect("upstream_envelope_unrecognized");
    assert!(
        dyn_row["http_status"].is_null(),
        "动态码状态必须为 NULL(不编造)"
    );
    assert!(dyn_row["derivation"].as_str().unwrap().contains("dynamic"));
}

/// AC-14:生产台账实见码全部有登记行(以本件构造的失败行为样本,含上游侧归域行)。
#[tokio::test]
async fn ledger_observed_codes_are_all_registered() {
    let (_state, pool, _dir, admin) = setup().await;
    let mock = spawn_mock_upstream(MockMode::NonEnvelope).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone());
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let user = access_token(&state, &seed.user_id);

    let (status, _) = req(
        &state,
        "POST",
        "/v1/chat/completions",
        &user,
        Some(json!({"model": "my-gpt", "messages": [{"role": "user", "content": "hi"}]})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_GATEWAY, "非信封体失败必须归上游");
    state.business.reporter.flush().await.unwrap();

    let seen: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT error_code FROM call_logs WHERE error_code IS NOT NULL AND error_code <> ''",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert!(!seen.is_empty(), "失败行必须带稳定码");
    for code in &seen {
        let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM error_registry WHERE code = ?")
            .bind(code)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(n, 1, "台账实见码 `{code}` 必须在登记簿在册(AC-14)");
    }
    let _ = admin;
}

/// AC-15:文案模板**不发版即生效**(写后热重建);令⑨:客户端恒不见上游原文,
/// 上游事实位仍全量入台账(`upstream_detail`)。
#[tokio::test]
async fn message_template_is_effective_without_release_and_upstream_text_stays_internal() {
    let (_state, pool, dir, admin) = setup().await;
    let mock = spawn_mock_upstream(MockMode::NonEnvelope).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone());
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let user = access_token(&state, &seed.user_id);

    // 出厂:登记簿模板 NULL ⇒ 客户端文案 = 网关固定档(上游原文不出线)
    let (status, body) = req(
        &state,
        "POST",
        "/v1/chat/completions",
        &user,
        Some(json!({"model": "my-gpt", "messages": [{"role": "user", "content": "hi"}]})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert_eq!(
        body["error"]["message"],
        json!("The upstream service returned an unrecognized error."),
        "令⑨:上游原文永不出线: {body}"
    );
    assert_eq!(
        body["error"]["code"],
        json!("upstream_envelope_unrecognized")
    );
    assert!(
        !body.to_string().contains("upstream exploded via proxy"),
        "上游原文不得出现在客户端信封: {body}"
    );

    // 设模板(**不发版**)⇒ 新请求文案即时变化(写后热重建);`{message}` = 网关文案
    let (status, body) = req(
        &state,
        "PATCH",
        "/api/v1/admin/error-registry/upstream_envelope_unrecognized",
        &admin,
        Some(json!({
            "message_template": "上游服务返回错误:{message}",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, body) = req(
        &state,
        "POST",
        "/v1/chat/completions",
        &user,
        Some(json!({"model": "my-gpt", "messages": [{"role": "user", "content": "hi"}]})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert_eq!(
        body["error"]["message"],
        json!("上游服务返回错误:The upstream service returned an unrecognized error."),
        "模板必须即时生效(`{{message}}` = 网关自有文案,非上游原文): {body}"
    );
    assert!(
        !body.to_string().contains("upstream exploded via proxy"),
        "客户端不得见上游信封原文: {body}"
    );

    // 事实位不丢:台账仍存完整上游原文(客户端隔离只关出口,不动取证面)
    state.business.reporter.flush().await.unwrap();
    let detail: Option<String> = sqlx::query_scalar(
        "SELECT upstream_detail FROM call_logs WHERE status = 0 \
         AND record_type = 'consumption' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        detail
            .unwrap_or_default()
            .contains("upstream exploded via proxy"),
        "关透传不得影响台账 `upstream_detail`(两分不变)"
    );
}

/// AC-16:收窄允许责任域 ⇒ ① 配置能配得进(200);② 越出闭集/空集合 = 400;
/// ③ 实际归域**不被登记簿改写**(上游行仍归 `upstream`);④ 该组合被运行期计数报出。
#[tokio::test]
async fn narrowing_allowed_sources_is_validated_and_violations_are_counted() {
    let (state, pool, dir, admin) = setup().await;

    // ① 合法收窄:model_not_found 只允许 client
    let (status, body) = req(
        &state,
        "PATCH",
        "/api/v1/admin/error-registry/model_not_found",
        &admin,
        Some(json!({ "allowed_sources": ["client"] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "合法收窄必须配得进: {body}");
    let allowed: String = sqlx::query_scalar(
        "SELECT allowed_sources FROM error_registry WHERE code = 'model_not_found'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(allowed, "client");

    // ② 越出闭集 / 空集合 / 未知码
    let (status, body) = req(
        &state,
        "PATCH",
        "/api/v1/admin/error-registry/model_not_found",
        &admin,
        Some(json!({ "allowed_sources": ["client", "bogus"] })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], json!("invalid_allowed_source"));
    let (status, _) = req(
        &state,
        "PATCH",
        "/api/v1/admin/error-registry/model_not_found",
        &admin,
        Some(json!({ "allowed_sources": [] })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "空集合必须 400(禁隐性封禁)"
    );
    let (status, _) = req(
        &state,
        "PATCH",
        "/api/v1/admin/error-registry/no_such_code",
        &admin,
        Some(json!({ "is_active": false })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "未知码不许写进空气里");

    // ③④ 越界组合:把**将要失败的那个码**收窄成只含 `client`,再制造一次上游侧失败
    // ⇒ 归域仍 `upstream`(单源不被登记簿改写)而该组合越界 ⇒ 计数 +1。
    //
    // 任务书 AC-16 的举例是 `model_not_found`(现网实证:上游同码行归 upstream);
    // 本件取 `upstream_envelope_unrecognized` —— 同一机制、且可由 mock 稳定复现
    // (model_not_found 的上游形态需要上游返回带该码的信封,mock 无此档)。
    let (status, body) = req(
        &state,
        "PATCH",
        "/api/v1/admin/error-registry/upstream_envelope_unrecognized",
        &admin,
        Some(json!({ "allowed_sources": ["client"] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "收窄必须配得进: {body}");

    let mock = spawn_mock_upstream(MockMode::NonEnvelope).await;
    let cfg = test_config(&pool_path(&dir));
    let state2 = build_state(pool.clone(), cfg, mock.base_url.clone());
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let user = access_token(&state2, &seed.user_id);

    let (status, _) = req(
        &state2,
        "POST",
        "/v1/chat/completions",
        &user,
        Some(json!({"model": "my-gpt", "messages": [{"role": "user", "content": "hi"}]})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    state2.business.reporter.flush().await.unwrap();

    let (code, source): (String, String) = sqlx::query_as(
        "SELECT error_code, error_source FROM call_logs WHERE status = 0 \
         AND record_type = 'consumption' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(code, "upstream_envelope_unrecognized");
    assert_eq!(source, "upstream", "归域仍是单源(登记簿不改判)");

    let metrics = state2.business.metrics.render(0, 0, &[], (0, 0, 0));
    assert!(
        metrics.contains("hermes_router_error_registry_source_violations_total"),
        "越界计数指标必须在观测面"
    );
    assert!(
        metrics.contains("upstream_envelope_unrecognized"),
        "越界组合必须带码标签可见: {metrics}"
    );
}
