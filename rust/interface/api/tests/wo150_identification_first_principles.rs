//! WO-150 T4(业主令①)识别管理第一性原理验收 —— **独立测试二进制**
//! (识别注册表 = 进程内全局单例,opal_client_whitelist 同律)。
//!
//! 判据:统计与展示的对象 = **识别条目**(邮箱域名规则 / 客户端规则 / 厂商规则),
//! 名称/图标 = 读取时经识别注册表投影的**壳**:
//! * 邮箱:qq.com 规则改名(Tencent → 腾讯)后,统计键(provider slug)与
//!   计数恒不分裂,仅 label 变;
//! * 客户端(WO-152 令① 改判):榜行键 = 规则 slug —— 同规则的多条 UA 合并,
//!   规则改名只换名称壳,历史统计不迁移;未命中 UA 归 `other`(入「其它」);
//!   图标键 = 条目键。

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::{build_app, db::users, AppState};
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

/// 管理员态(首注册用户 = 引导管理员;opal_client_whitelist 同形)。
async fn admin_state() -> (AppState, SqlitePool, tempfile::TempDir, String) {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into()).await;
    let user = users::register_auto(&pool, "root", Some("root@x.com"), "hash")
        .await
        .unwrap();
    let token = access_token(&state, &user.id);
    (state, pool, dir, token)
}

fn find_provider<'a>(body: &'a Value, key: &str) -> &'a Value {
    body["providers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["provider"] == key)
        .unwrap_or_else(|| panic!("provider {key} 应在册: {body}"))
}

fn find_rule<'a>(body: &'a Value, name: &str) -> &'a Value {
    let items = body["items"]
        .as_array()
        .unwrap_or_else(|| panic!("规则列表缺 items(状态/响应体异常): {body}"));
    items
        .iter()
        .find(|r| r["name"] == name)
        .unwrap_or_else(|| panic!("规则 {name} 应在册: {body}"))
}

fn client_board(body: &Value) -> &Value {
    body["boards"]
        .as_array()
        .unwrap_or_else(|| panic!("rankings 响应缺 boards: {body}"))
        .iter()
        .find(|b| b["dim"] == "client")
        .unwrap_or_else(|| panic!("client 榜应在册: {body}"))
}

/// 业主令①直观例:qq.com 的名称从「Tencent」改「腾讯」,应当始终统计为
/// 同一个邮箱(键 = 规则 slug + 域名事实),只有展示名(壳)变化。
#[tokio::test]
async fn email_stats_survive_rule_rename() {
    let (state, pool, _dir, token) = admin_state().await;
    users::register_auto(&pool, "u1", Some("u1@qq.com"), "hash")
        .await
        .unwrap();
    users::register_auto(&pool, "u2", Some("u2@qq.com"), "hash")
        .await
        .unwrap();
    users::register_auto(&pool, "u3", Some("u3@gmail.com"), "hash")
        .await
        .unwrap();

    let (status, body) = req(
        &state,
        "GET",
        "/api/v1/admin/mail/email-domain-stats",
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let tencent = find_provider(&body, "tencent");
    assert_eq!(tencent["count"], 2, "两个 qq.com 用户计一段: {body}");
    assert_eq!(tencent["label"], "Tencent");
    assert_eq!(tencent["provider"], "tencent");

    // 改名(QQ 时代的壳 → 腾讯)
    let (_, rules) = req(
        &state,
        "GET",
        "/api/v1/admin/email-domain-rules",
        &token,
        None,
    )
    .await;
    let id = find_rule(&rules, "tencent")["id"].as_i64().unwrap();
    let (status, _) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/email-domain-rules/{id}"),
        &token,
        Some(json!({"display_name": "腾讯"})),
    )
    .await;
    assert_eq!(status, 200);

    let (_, body2) = req(
        &state,
        "GET",
        "/api/v1/admin/mail/email-domain-stats",
        &token,
        None,
    )
    .await;
    let p2 = find_provider(&body2, "tencent");
    assert_eq!(p2["count"], 2, "改名不分裂统计: {body2}");
    assert_eq!(p2["provider"], "tencent", "统计键不变");
    assert_eq!(p2["label"], "腾讯", "只有展示名(壳)变");
}

/// 客户端统计键 = **识别条目键**(WO-152 令① 改判);规则改名只换名称/图标壳,
/// 键与历史统计不迁移、不分裂;同规则多 UA 合并。
#[tokio::test]
async fn client_stats_keyed_by_identity_and_rename_only_changes_shell() {
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let (pool, dir) = setup_db().await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into()).await;
    let token = access_token(&state, &seed.user_id);

    // 识别规则:命中自定义 UA 事实
    let (status, _) = req(
        &state,
        "POST",
        "/api/v1/admin/client-whitelist",
        &token,
        Some(json!({"name":"wo150client","display_name":"WO150 Client","ua_pattern":"contains:wo150agent"})),
    )
    .await;
    assert!(
        matches!(status, StatusCode::OK | StatusCode::CREATED),
        "创建识别规则 = 200/201: {status}"
    );

    // 以该 UA 发起一次真实调用
    let resp = build_app(state.clone())
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/chat/completions")
                .header("content-type", "application/json")
                .header("authorization", format!("Bearer {token}"))
                .header("user-agent", "wo150agent/1.0")
                .body(Body::from(
                    json!({"model":"my-gpt","messages":[{"role":"user","content":"hi"}]})
                        .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let _ = resp.into_body().collect().await.unwrap();
    state.business.reporter.flush().await.unwrap();

    let (_, boards) = req(
        &state,
        "GET",
        "/api/v1/analytics/rankings?granularity=day&metric=calls",
        &token,
        None,
    )
    .await;
    let board = client_board(&boards);
    let row = &board["rank"][0];
    assert_eq!(row["key"], "wo150client", "榜键 = 识别条目键: {board}");
    assert_eq!(row["name"], "WO150 Client", "名称 = 条目展示名(壳)");
    assert_eq!(row["icon_key"], "wo150client", "图标键 = 条目键");

    // 改名:只换壳;键(UA)与统计不分裂
    let (_, rules) = req(
        &state,
        "GET",
        "/api/v1/admin/client-whitelist",
        &token,
        None,
    )
    .await;
    let id = find_rule(&rules, "wo150client")["id"].as_i64().unwrap();
    let (status, _) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/client-whitelist/{id}"),
        &token,
        Some(json!({"display_name": "WO150 改名后"})),
    )
    .await;
    assert_eq!(status, 200);

    let (_, boards2) = req(
        &state,
        "GET",
        "/api/v1/analytics/rankings?granularity=day&metric=calls",
        &token,
        None,
    )
    .await;
    let row2 = &client_board(&boards2)["rank"][0];
    assert_eq!(row2["key"], "wo150client", "键恒为条目键");
    assert_eq!(row2["name"], "WO150 改名后", "只有名称壳变");
}
