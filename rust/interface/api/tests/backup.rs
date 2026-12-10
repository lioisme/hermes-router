//! 备份/恢复端到端(CRAFT_V1 D15/P8):
//! 备份下载 = 合法 SQLite 快照;恢复上传 = 校验通过后落 pending;
//! 损坏文件与超版本库被拒绝且零触碰现库。

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::{build_app, db::users, AppState};
use http_body_util::BodyExt;
use serde_json::Value;
use tower::ServiceExt;

#[allow(dead_code)]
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

async fn raw_req(
    state: &AppState,
    method: &str,
    uri: &str,
    token: &str,
    body: Vec<u8>,
    content_type: &str,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    for (k, v) in bearer(token) {
        builder = builder.header(k.unwrap(), v);
    }
    let resp = build_app(state.clone())
        .oneshot(
            builder
                .header("content-type", content_type)
                .body(Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn setup() -> (AppState, tempfile::TempDir, String) {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, String::new());
    let user = users::register_auto(&pool, "root", Some("root@x.com"), "hash")
        .await
        .unwrap();
    let token = state.platform.jwt.issue_access(&user.id, 0, 900).unwrap();
    (state, dir, token)
}

#[tokio::test]
async fn backup_downloads_valid_sqlite_snapshot() {
    let (state, _dir, token) = setup().await;
    let mut builder = Request::builder()
        .method("POST")
        .uri("/api/v1/admin/backup");
    for (k, v) in bearer(&token) {
        builder = builder.header(k.unwrap(), v);
    }
    let resp = build_app(state.clone())
        .oneshot(builder.body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert!(resp
        .headers()
        .get("content-disposition")
        .unwrap()
        .to_str()
        .unwrap()
        .starts_with("attachment; filename=\"hermes-router-backup-"));
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    // SQLite 魔数头部 + 可被独立连接打开
    assert!(bytes.starts_with(b"SQLite format 3\0"));
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("snapshot.db");
    std::fs::write(&path, &bytes).unwrap();
    hermes_router_gateway::api::platform::ops::validate_candidate_db(
        &path,
        hermes_router_gateway::db_init::SCHEMA_GENERATION,
    )
    .await
    .expect("downloaded snapshot must pass restore-side validation");
}

/// UNBIOCTIUM 批2(令⑰):碰撞回归 —— VACUUM INTO 目标已存在即失败,修复前
/// 临时名 = 秒级戳,崩溃残留/同秒连发即撞;修复后 uuid 后缀使既有文件不挡道。
/// 判据 = 预置与处理器同戳孤儿文件后连发两次备份均 200(跨秒界时孤儿不再
/// 同名,判据自动退化为纯连发,不致假红)。
#[tokio::test]
async fn backup_survives_preexisting_temp_file_and_burst() {
    let (state, _dir, token) = setup().await;
    let stamp =
        hermes_core_primitives::time::format_compact_utc(hermes_core_primitives::time::now_epoch());
    let orphan = std::env::temp_dir().join(format!("hermes-router-backup-{stamp}.db"));
    tokio::fs::write(&orphan, b"stale").await.unwrap();
    for i in 0..2 {
        let mut builder = Request::builder()
            .method("POST")
            .uri("/api/v1/admin/backup");
        for (k, v) in bearer(&token) {
            builder = builder.header(k.unwrap(), v);
        }
        let resp = build_app(state.clone())
            .oneshot(builder.body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK, "第 {} 次连发备份", i + 1);
    }
    let _ = tokio::fs::remove_file(&orphan).await;
}

#[tokio::test]
async fn restore_rejects_garbage_and_accepts_valid_snapshot() {
    let (state, dir, token) = setup().await;
    let db_path = pool_path(&dir);
    // 1) 垃圾字节 → 400 restore_invalid_db
    let (status, err) = raw_req(
        &state,
        "POST",
        "/api/v1/admin/restore",
        &token,
        b"garbage".to_vec(),
        "application/octet-stream",
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(err["error"]["code"], "restore_invalid_db");
    // 2) 备份现库 → 上传同一快照 → pending_restart + pending 文件就位
    let mut builder = Request::builder()
        .method("POST")
        .uri("/api/v1/admin/backup");
    for (k, v) in bearer(&token) {
        builder = builder.header(k.unwrap(), v);
    }
    let resp = build_app(state.clone())
        .oneshot(builder.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let snapshot = resp
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .to_vec();
    let (status, body) = raw_req(
        &state,
        "POST",
        "/api/v1/admin/restore",
        &token,
        snapshot,
        "application/octet-stream",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["status"], "pending_restart");
    assert!(std::path::Path::new(&format!("{db_path}.pending-restore")).exists());
    // 3) 非管理员拒绝(权限面回归)
    let plain = users::register_auto(&state.platform.pool, "mallory", Some("m@x.com"), "hash")
        .await
        .unwrap();
    let plain_token = state.platform.jwt.issue_access(&plain.id, 0, 900).unwrap();
    let (status, _) = raw_req(
        &state,
        "POST",
        "/api/v1/admin/restore",
        &plain_token,
        b"garbage".to_vec(),
        "application/octet-stream",
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}
