//! HYDRARGYUM_V1 D6d 验收(任务书 §3 D6 / 审计 V-009/V-015):
//! 归因规则表三输出列 —— 上游原码**归一**、客户端文案覆盖、客户端可见性。
//!
//! 病灶:上游原码(`429003` / `1302` / `ModelAccountRpmRateLimitExceeded` …)在驱动
//! manifest 未声明时**原样落台账** ⇒ 稳定码集合是开放集,管理端既看不见也改不了。
//!
//! 判据(全部行为级):
//! * `stable_code` ⇒ 台账 `error_code` 变稳定码(上游原码不再落账);
//! * `message_override` + `client_visible=0` ⇒ 客户端只出通用文案、不见上游原文,
//!   而台账 `upstream_detail` 仍存完整原文(两分不变);
//! * 归一目标必须是**登记簿在册码**(闭集),否则 400 `invalid_stable_code`。

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::{build_app, AppState};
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

async fn chat(state: &AppState, token: &str) -> (StatusCode, Value) {
    req(
        state,
        "POST",
        "/v1/chat/completions",
        token,
        Some(json!({"model": "my-gpt", "messages": [{"role": "user", "content": "hi"}]})),
    )
    .await
}

/// D6d:三输出列在**同一个命中点**生效(归一 / 文案 / 可见性),台账事实位不受影响。
#[tokio::test]
async fn error_rule_outputs_normalize_code_and_control_client_face() {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::NonEnvelope).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone());
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let admin = state
        .platform
        .jwt
        .issue_access(&seed.user_id, 0, 900)
        .unwrap();

    // ① 基线:未配规则 ⇒ 上游原码落账;**客户端只见网关固定文案**
    // (第一百一十九次业主令⑨:上游 message/type/param/code 一律不出线,
    // 原文只入台账 upstream_detail —— 本断言随该令改判,原「出厂态原文可见」退役)。
    let (status, body) = chat(&state, &admin).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY, "{body}");
    assert!(
        !body.to_string().contains("upstream exploded via proxy"),
        "令⑨:客户端不得见上游原文: {body}"
    );
    state.business.reporter.flush().await.unwrap();
    let code: Option<String> = sqlx::query_scalar(
        "SELECT error_code FROM call_logs WHERE status = 0 ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(code.as_deref(), Some("upstream_envelope_unrecognized"));

    // ② 归一目标必须是登记簿在册码(闭集)
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/error-rules",
        &admin,
        Some(json!({
            "name": "bad-target",
            "match_code": "upstream_envelope_unrecognized",
            "failure_class": "parse",
            "stable_code": "not_a_registered_code",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], json!("invalid_stable_code"));

    // ③ 合法规则:归一 + 覆盖文案 + 客户端不可见
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/error-rules",
        &admin,
        Some(json!({
            "name": "normalize-envelope",
            "match_code": "upstream_envelope_unrecognized",
            "failure_class": "parse",
            "stable_code": "upstream_parse",
            "message_override": "上游返回了无法识别的响应(已归一)",
            "client_visible": false,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["error_rule"]["stable_code"], json!("upstream_parse"));
    assert_eq!(body["error_rule"]["client_visible"], json!(false));

    // ④ 命中后:客户端只出通用文案且不见上游原文;台账码已归一、原文仍完整
    let (status, body) = chat(&state, &admin).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY, "{body}");
    assert_eq!(
        body["error"]["message"],
        json!("The server had an error while processing your request."),
        "client_visible=0 ⇒ 只出通用文案(覆盖 message_override): {body}"
    );
    assert!(
        !body.to_string().contains("upstream exploded via proxy"),
        "client_visible=0 ⇒ 客户端不得见上游原文: {body}"
    );

    state.business.reporter.flush().await.unwrap();
    let (code, detail): (Option<String>, Option<String>) = sqlx::query_as(
        "SELECT error_code, upstream_detail FROM call_logs WHERE status = 0 \
         ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        code.as_deref(),
        Some("upstream_parse"),
        "台账码必须已归一为登记簿在册码(上游原码不再落账)"
    );
    assert!(
        detail
            .unwrap_or_default()
            .contains("upstream exploded via proxy"),
        "客户端不可见 ≠ 台账不记:upstream_detail 必须仍存完整原文"
    );

    // ⑤ 命中计数可见(治理面按命中排序的依据)。
    // NEPTUNIUM_V1 D10c(业主令⑧):命中在请求路径只入**进程内聚合**(写窗口数 =
    // f(时间),不是 f(请求数))⇒ 落库由维护闸按固定间隔合并写。此处显式驱动
    // **同一合并写入口**(与 60s 闸/退出收尾同一函数),再断言治理面可见 ——
    // 判据不降级:命中的出端到端仍必须落到 `error_rules.hit_count`。
    hermes_router_gateway::db::routing_policies::flush_error_rule_hits(&pool)
        .await
        .unwrap();
    let hit: i64 =
        sqlx::query_scalar("SELECT hit_count FROM error_rules WHERE name = 'normalize-envelope'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(hit >= 1, "命中计数必须递增(实得 {hit})");
}
