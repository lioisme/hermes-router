//! HYDRARGYUM_V1 D5 验收(任务书 §3 D5 / AC-11 / AC-12):
//! 上游账号禁用窗**落库**(第七十次业主令①「禁止隐性限制」)。
//!
//! 病灶 = 进程内集合:重启即失效、界面不可见、无到期语义。判据因此三条:
//! * AC-11① 写入后**重建 AppState**(= 重启)仍能列出该窗 ⇒ 事实在库里;
//! * AC-11② `blocked_until` 到期自动解除(零人工);
//! * AC-12   管理端可见 + 可手动解除,解除人落 `resolved_by`。

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::{build_app, db::account_blocks, db::users, AppState};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use sqlx::Row;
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

/// AC-11① + AC-12:落库的窗在「重启」后仍可见(事实源在库,不在进程内集合)。
#[tokio::test]
async fn account_block_survives_restart_and_is_visible_to_admin() {
    let (state, pool, dir, token) = setup_admin().await;
    account_blocks::upsert(&pool, 7, "team-broke", Some(42), "account_blocked", None)
        .await
        .unwrap();

    // 重启模拟:同库、全新 AppState(全新 LegHealth 缓存)⇒ 必须靠 DB 装载
    let cfg = test_config(&pool_path(&dir));
    let restarted = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into());
    restarted.sync_account_blocks().await;

    let (status, body) = admin_req(
        &restarted,
        "GET",
        "/api/v1/admin/account-blocks",
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "list must be reachable: {body}");
    let blocks = body["blocks"].as_array().expect("blocks array");
    assert_eq!(blocks.len(), 1, "重启后仍须列出该窗: {body}");
    assert_eq!(blocks[0]["channel_id"], 7);
    assert_eq!(blocks[0]["account_key"], "team-broke");
    assert_eq!(blocks[0]["reason_code"], "account_blocked");
    assert_eq!(blocks[0]["blocked_until"], Value::Null, "NULL = 永久窗");
    // 瞬态窗视图与 DB 视图**分开**:本实例 TTL 窗为空,且口径已披露
    assert_eq!(body["cooling_scope"], "instance");
    assert_eq!(body["cooling"].as_array().unwrap().len(), 0);

    // 原 state(未重灌)也能列出 —— 列表读的是库,不是各自的内存
    let (status, body) =
        admin_req(&state, "GET", "/api/v1/admin/account-blocks", &token, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["blocks"].as_array().unwrap().len(), 1);
}

/// AC-12:管理端手动解除 ⇒ 库行标 resolved(解除人入 `resolved_by`),列表随空。
#[tokio::test]
async fn admin_resolve_clears_block_and_records_actor() {
    let (state, pool, _dir, token) = setup_admin().await;
    account_blocks::upsert(&pool, 9, "team-exhausted", None, "account_blocked", None)
        .await
        .unwrap();

    let (status, body) = admin_req(
        &state,
        "POST",
        "/api/v1/admin/channels/9/account-window/reset",
        &token,
        Some(json!({ "account_key": "team-exhausted" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "reset must succeed: {body}");
    assert_eq!(body["reset"], true);

    // 幂等:再解一次 = false(无生效行)
    let (status, body) = admin_req(
        &state,
        "POST",
        "/api/v1/admin/channels/9/account-window/reset",
        &token,
        Some(json!({ "account_key": "team-exhausted" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["reset"], false, "无生效行 ⇒ 幂等 false");

    // 列表随空(生效行判据 = resolved_at IS NULL)
    let (_, body) = admin_req(&state, "GET", "/api/v1/admin/account-blocks", &token, None).await;
    assert_eq!(body["blocks"].as_array().unwrap().len(), 0);

    // 审计痕迹:解除人(actor id)+ 解除时刻落库(行保留,不做物理删除)
    let actor: String = sqlx::query_scalar("SELECT id FROM users WHERE username = 'root'")
        .fetch_one(&pool)
        .await
        .unwrap();
    let row = sqlx::query(
        "SELECT resolved_by, resolved_at FROM upstream_account_blocks
          WHERE channel_id = 9 AND account_key = 'team-exhausted'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(row.get::<String, _>("resolved_by"), actor);
    assert!(row.get::<i64, _>("resolved_at") > 0);
}

/// AC-11②:`blocked_until` 到期自动成为恢复候选(零人工),永久窗不受影响。
#[tokio::test]
async fn expired_block_auto_resolves_but_permanent_one_stays() {
    let (_state, pool, _dir, _token) = setup_admin().await;
    let now = hermes_router_gateway::db::TimeStamp::now().epoch();
    account_blocks::upsert(&pool, 1, "stale", None, "account_blocked", Some(now - 1))
        .await
        .unwrap();
    account_blocks::upsert(&pool, 1, "forever", None, "account_blocked", None)
        .await
        .unwrap();
    account_blocks::upsert(&pool, 1, "later", None, "account_blocked", Some(now + 3600))
        .await
        .unwrap();

    // 维护闸:到期行标 resolved
    let resolved = account_blocks::resolve_expired(&pool).await.unwrap();
    assert_eq!(resolved, 1, "只有到期行被解除");

    let active = account_blocks::list_active(&pool).await.unwrap();
    let keys: Vec<&str> = active.iter().map(|b| b.account_key.as_str()).collect();
    assert_eq!(keys, vec!["forever", "later"], "永久窗与未到期窗仍在");
    // 缓存重灌面同判据(三处一个 SQL 条件)
    let tuples = account_blocks::active_tuples(&pool).await.unwrap();
    assert_eq!(tuples.len(), 2);
    assert!(tuples
        .iter()
        .any(|(_, k, until)| k == "forever" && until.is_none()));
    // 二次跑幂等:无到期行 ⇒ 0
    assert_eq!(account_blocks::resolve_expired(&pool).await.unwrap(), 0);
}
