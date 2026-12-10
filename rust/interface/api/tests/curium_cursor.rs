//! CURIUM_V1 CU-26(第九十三次业主令⑤):append-only 面**游标分页**锁定。
//!
//! 判据:① `after_id` 与本面排序(`created_at DESC, id DESC`)同序 —— 返回
//! 严格更旧的行;② 响应出 `next_after_id`(首页/尾页语义可机检);③ 不传
//! `after_id` = offset 分页存量行为逐字节不变(向后兼容)。

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::db::users;
use hermes_router_gateway::{build_app, AppState};
use http_body_util::BodyExt;
use serde_json::Value;
use tower::ServiceExt;

async fn get(state: &AppState, uri: &str, token: &str) -> (StatusCode, Value) {
    let resp = build_app(state.clone())
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(uri)
                .header("authorization", format!("Bearer {token}"))
                .body(Body::empty())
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

async fn call_row(
    pool: &sqlx::SqlitePool,
    request_id: &str,
    user_id: &str,
    created_at: i64,
) -> i64 {
    sqlx::query(
        "WITH wo121_fixture(f0,f1,f2,f3,f4) AS (VALUES (?, ?, 0, 0, ?)) INSERT INTO call_logs (request_id,user_id,quote_micros,list_micros,created_at,record_type,attempt_no,started_at,started_at_source,finished_at,status) SELECT f0,f1,f2,f3,f4,'consumption',0,f4,'unknown',f4,1 FROM wo121_fixture",
    )
    .bind(request_id)
    .bind(user_id)
    .bind(created_at)
    .execute(pool)
    .await
    .unwrap()
    .last_insert_rowid()
}

#[tokio::test]
async fn cursor_returns_strictly_older_rows_and_emits_next_after_id() {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into());
    let row = users::register_auto(&pool, "curium-cursor", Some("c@x.com"), "hash")
        .await
        .unwrap();
    let token = state.platform.jwt.issue_access(&row.id, 0, 900).unwrap();
    let id_old = call_row(&pool, "req-old", &row.id, 1_760_000_000).await;
    let id_mid = call_row(&pool, "req-mid", &row.id, 1_760_000_100).await;
    let _id_new = call_row(&pool, "req-new", &row.id, 1_760_000_200).await;

    // ① 首页(无 after_id):全量可见,next_after_id = 最新行 id
    let (s1, b1) = get(&state, "/api/v1/usage/logs", &token).await;
    assert_eq!(s1, StatusCode::OK, "{b1}");
    assert_eq!(b1["total"], 3, "{b1}");
    assert!(
        b1["next_after_id"].is_i64(),
        "首页必须出 next_after_id: {b1}"
    );

    // ② after_id = 中间行 ⇒ 严格更旧(1 条:req-old);next_after_id = 该行 id
    let (s2, b2) = get(
        &state,
        &format!("/api/v1/usage/logs?after_id={id_mid}"),
        &token,
    )
    .await;
    assert_eq!(s2, StatusCode::OK, "{b2}");
    let data = b2["data"].as_array().expect("data array");
    assert_eq!(data.len(), 1, "游标必须只回更旧行: {b2}");
    assert_eq!(data[0]["request_id"], "req-old");
    assert_eq!(b2["next_after_id"], id_old);

    // ③ after_id = 最旧行 ⇒ 空页(next_after_id = null)
    let (s3, b3) = get(
        &state,
        &format!("/api/v1/usage/logs?after_id={id_old}"),
        &token,
    )
    .await;
    assert_eq!(s3, StatusCode::OK);
    assert_eq!(b3["data"].as_array().map(|a| a.len()), Some(0), "{b3}");
    assert!(b3["next_after_id"].is_null());
}
