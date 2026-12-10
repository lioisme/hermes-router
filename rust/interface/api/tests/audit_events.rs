//! TUNGSTEN_V1 D18:管理端审计事件端到端(单写点中间件)。
//!
//! 判据 = 真端到端:管理员写操作(GET 之外)一律落 `admin_events` 恰一行
//! (actor = 鉴权关节解析的管理员,method/path 原样,detail.status = 响应码);
//! 失败写同样留痕(被拒尝试也是安全事实);读面零记录。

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
    let user = users::register_auto(&pool, "root", Some("root@x.com"), "hash")
        .await
        .unwrap();
    let token = state.platform.jwt.issue_access(&user.id, 0, 900).unwrap();
    (state, pool, dir, token)
}

#[tokio::test]
async fn successful_admin_write_records_one_event() {
    let (state, pool, _dir, token) = setup_admin().await;
    let (status, body) = admin_req(
        &state,
        "POST",
        "/api/v1/admin/users",
        &token,
        Some(json!({"username": "audited", "email": "audited@x.com", "password": "Abcd1234"})),
    )
    .await;
    assert_eq!(status, 201, "{body}");

    let (n, actor, method, path): (i64, String, String, String) =
        sqlx::query_as("SELECT COUNT(*), MAX(actor_id), MAX(method), MAX(path) FROM admin_events")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(n, 1, "成功写恰记一行: {n}");
    assert_eq!(method, "POST");
    assert_eq!(path, "/api/v1/admin/users");
    // actor = 鉴权关节解析的管理员(ResolvedUser 扩展,零二次鉴权)
    let (root_id,): (String,) = sqlx::query_as("SELECT id FROM users WHERE username = 'root'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(actor, root_id);
}

#[tokio::test]
async fn failed_write_is_audited_reads_are_not() {
    let (state, pool, _dir, token) = setup_admin().await;
    // 失败写(重名冲突 409)
    users::register_auto(&pool, "dupone", None, "h")
        .await
        .unwrap();
    let (status, body) = admin_req(
        &state,
        "POST",
        "/api/v1/admin/users",
        &token,
        Some(json!({"username": "dupone", "email": "dup@x.com", "password": "Abcd1234"})),
    )
    .await;
    assert_eq!(status, 409, "dup create body: {body}");
    // 读面不记
    let (status, _) = admin_req(&state, "GET", "/api/v1/admin/users", &token, None).await;
    assert_eq!(status, 200);
    let (n, method, detail): (i64, String, String) =
        sqlx::query_as("SELECT COUNT(*), MAX(method), MAX(detail_json) FROM admin_events")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(n, 1, "失败写留痕、读面零记录: {n}");
    assert_eq!(method, "POST");
    assert!(detail.contains("\"status\":409"), "{detail}");
}

#[tokio::test]
async fn audit_events_endpoint_lists_with_actor_filter() {
    let (state, pool, _dir, token) = setup_admin().await;
    admin_req(
        &state,
        "POST",
        "/api/v1/admin/users",
        &token,
        Some(json!({"username": "aud1", "password": "Abcd1234"})),
    )
    .await;
    admin_req(
        &state,
        "PATCH",
        "/api/v1/admin/settings",
        &token,
        Some(json!({"brand_name": "Acme"})),
    )
    .await;
    let (status, body) = admin_req(&state, "GET", "/api/v1/admin/audit-events", &token, None).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["total"], json!(2));
    assert_eq!(
        body["events"][0]["path"],
        json!("/api/v1/admin/settings"),
        "时间倒序"
    );
    let (status, body) = admin_req(
        &state,
        "GET",
        "/api/v1/admin/audit-events?method=PATCH",
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["total"], json!(1));
    assert_eq!(body["events"][0]["path"], json!("/api/v1/admin/settings"));
    let _ = pool;
}
