//! 令②(第一百一十九次业主令):公告通知契约 —— 一套事实 / 浏览 ≠ 已读 / 版本重通知 /
//! 统计口径 / 越权与状态机。
//!
//! 覆盖:
//!  * 草稿不可见;发布后进列表且计入未读;
//!  * 浏览(`/view`)只记首次展示,**不**置已读(未读数不变);
//!  * 已读(`/read`)幂等置已读,未读数下降;`read-all` 单语句覆盖全部;
//!  * 撤回后再发布 = 版本 +1 ⇒ **重新计未读**(旧已读不抑制新版本);
//!  * 过期公告不进列表;管理端统计 = 浏览/已读计数(登录用户口径);
//!  * 非管理员访问管理面 403;未登录访问用户面 401。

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
    token: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut req = Request::builder().method(method).uri(uri);
    if let Some(t) = token {
        for (k, v) in bearer(t) {
            req = req.header(k.unwrap(), v);
        }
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
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, body)
}

async fn setup() -> (AppState, sqlx::SqlitePool, tempfile::TempDir) {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, String::new());
    (state, pool, dir)
}

/// 管理员(role 0)+ 普通用户(各自 JWT)。
async fn bearer_pair(state: &AppState, pool: &sqlx::SqlitePool) -> (String, String) {
    let root = users::register_auto(pool, "anc-admin", Some("anc-admin@x.com"), "h")
        .await
        .unwrap();
    let admin = state.platform.jwt.issue_access(&root.id, 0, 900).unwrap();
    let user = users::register_auto(pool, "anc-user", Some("anc@x.com"), "h")
        .await
        .unwrap();
    (admin, access_token(state, &user.id))
}

#[tokio::test]
async fn announcement_lifecycle_respects_view_read_and_version() {
    let (state, pool, _dir) = setup().await;
    let (admin, user) = bearer_pair(&state, &pool).await;

    // ① 草稿:管理面可见,用户面不可见
    let (status, body) = call(
        &state,
        "POST",
        "/api/v1/admin/announcements",
        Some(&admin),
        Some(json!({"title": "维护窗口", "body": "今晚 23:00 起维护 30 分钟", "presentation": "popup"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let uid = body["announcement"]["id"].as_str().unwrap().to_string();
    assert_eq!(body["announcement"]["status"], "draft");

    let (status, feed) = call(&state, "GET", "/api/v1/announcements", Some(&user), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        feed["data"].as_array().unwrap().len(),
        0,
        "草稿不得可见: {feed}"
    );
    assert_eq!(feed["unread_count"], 0);

    // ② 发布 → 进列表 + 未读 +1
    let (status, body) = call(
        &state,
        "POST",
        &format!("/api/v1/admin/announcements/{uid}/publish"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["announcement"]["version"], 1);

    let (_, feed) = call(&state, "GET", "/api/v1/announcements", Some(&user), None).await;
    assert_eq!(feed["unread_count"], 1, "{feed}");
    assert_eq!(feed["data"][0]["read"], false);
    assert_eq!(feed["data"][0]["presentation"], "popup");

    // ③ 浏览只记首次展示:未读数不变(浏览 ≠ 已读)
    let (status, _) = call(
        &state,
        "POST",
        &format!("/api/v1/announcements/{uid}/view"),
        Some(&user),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, feed) = call(&state, "GET", "/api/v1/announcements", Some(&user), None).await;
    assert_eq!(feed["unread_count"], 1, "浏览不得置已读: {feed}");

    // ④ 已读幂等 → 未读数 0;重复已读仍 0
    for _ in 0..2 {
        let (status, _) = call(
            &state,
            "POST",
            &format!("/api/v1/announcements/{uid}/read"),
            Some(&user),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
    }
    let (_, feed) = call(&state, "GET", "/api/v1/announcements", Some(&user), None).await;
    assert_eq!(feed["unread_count"], 0, "{feed}");
    assert_eq!(feed["data"][0]["read"], true);

    // ⑤ 管理端统计:浏览 1 / 已读 1(登录用户口径)
    let (status, stats) = call(
        &state,
        "GET",
        &format!("/api/v1/admin/announcements/{uid}/stats"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{stats}");
    assert_eq!(stats["viewed_users"], 1);
    assert_eq!(stats["read_users"], 1);
    assert_eq!(stats["version"], 1);

    // ⑥ 撤回 → 用户面消失;再发布 = 版本 2 ⇒ 重新计未读
    let (status, _) = call(
        &state,
        "POST",
        &format!("/api/v1/admin/announcements/{uid}/withdraw"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, feed) = call(&state, "GET", "/api/v1/announcements", Some(&user), None).await;
    assert_eq!(
        feed["data"].as_array().unwrap().len(),
        0,
        "撤回后不可见: {feed}"
    );

    let (status, body) = call(
        &state,
        "POST",
        &format!("/api/v1/admin/announcements/{uid}/publish"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["announcement"]["version"], 2, "再发布 = 新版本");

    let (_, feed) = call(&state, "GET", "/api/v1/announcements", Some(&user), None).await;
    assert_eq!(feed["unread_count"], 1, "重发必须重新通知: {feed}");
    assert_eq!(feed["data"][0]["read"], false);

    // ⑦ read-all 单语句覆盖 → 未读清零
    let (status, body) = call(
        &state,
        "POST",
        "/api/v1/announcements/read-all",
        Some(&user),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["marked"], 1);
    let (_, feed) = call(&state, "GET", "/api/v1/announcements", Some(&user), None).await;
    assert_eq!(feed["unread_count"], 0);
}

#[tokio::test]
async fn announcement_admin_surface_is_admin_only() {
    let (state, pool, _dir) = setup().await;
    let (admin, user) = bearer_pair(&state, &pool).await;

    // 非管理员 → 403
    let (status, _) = call(
        &state,
        "GET",
        "/api/v1/admin/announcements",
        Some(&user),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // 未登录 → 401
    let (status, _) = call(&state, "GET", "/api/v1/announcements", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // 越域入参 → 400 invalid_announcement
    let (status, body) = call(
        &state,
        "POST",
        "/api/v1/admin/announcements",
        Some(&admin),
        Some(json!({"title": "x", "body": "y", "level": "bogus"})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "invalid_announcement");
}

#[tokio::test]
async fn announcement_batch_delete_is_native_and_partial() {
    let (state, pool, _dir) = setup().await;
    let (admin, _user) = bearer_pair(&state, &pool).await;

    let mut uids = Vec::new();
    for title in ["批量一", "批量二"] {
        let (status, body) = call(
            &state,
            "POST",
            "/api/v1/admin/announcements",
            Some(&admin),
            Some(json!({"title": title, "body": "batch", "presentation": "center"})),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        uids.push(body["announcement"]["id"].as_str().unwrap().to_string());
    }

    // 一项存在 + 一项不存在 ⇒ 部分成功;不因单项失败中断。
    let (status, body) = call(
        &state,
        "POST",
        "/api/v1/admin/announcements/batch",
        Some(&admin),
        Some(json!({"ids": [uids[0], "anc_missing"], "op": "delete"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["succeeded"], 1, "{body}");
    assert_eq!(body["failed"], 1, "{body}");
    let results = body["results"].as_array().unwrap();
    assert_eq!(results[0]["id"], uids[0]);
    assert_eq!(results[0]["ok"], true);
    assert_eq!(results[1]["ok"], false);
    assert_eq!(results[1]["error"], "not found");

    let (_, list) = call(
        &state,
        "GET",
        "/api/v1/admin/announcements",
        Some(&admin),
        None,
    )
    .await;
    let remaining: Vec<&str> = list["data"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v["id"].as_str())
        .collect();
    assert!(
        !remaining.contains(&uids[0].as_str()),
        "已删项不得残留: {list}"
    );
    assert!(
        remaining.contains(&uids[1].as_str()),
        "未选项必须保留: {list}"
    );

    // op 闭集:公告只支持 delete。
    let (status, body) = call(
        &state,
        "POST",
        "/api/v1/admin/announcements/batch",
        Some(&admin),
        Some(json!({"ids": [uids[1]], "op": "disable"})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "batch_op_rejected");
}

#[allow(dead_code)]
fn _unused(_h: HeaderMap) {}
