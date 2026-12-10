//! CURIUM_V1 D6(第九十三次业主令⑤ / CU-13):设置快照**写后读一致性**锁定。
//!
//! 判据:① 装载后快照 = 出厂语义;② admin PUT /admin/settings 落库后,
//! **下一请求前**快照已热交换(零重启、零 TTL 等待);③ 快照消费面
//! (clamp_page_size)吃新值 —— 请求路径零回源的前提下即时生效。

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::db::users;
use hermes_router_gateway::{build_app, AppState};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

async fn setup() -> (AppState, tempfile::TempDir, String) {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool, cfg, "http://127.0.0.1:1".into());
    let admin_row = users::register_auto(&state.platform.pool, "root", Some("root@x.com"), "hash")
        .await
        .unwrap();
    let admin = state
        .platform
        .jwt
        .issue_access(&admin_row.id, 0, 900)
        .unwrap();
    (state, dir, admin)
}

#[tokio::test]
async fn admin_put_hot_swaps_snapshot() {
    let (state, _dir, admin) = setup().await;
    // ① 装载后 = 出厂语义(leg_cooldown 缺省 60)
    assert_eq!(state.business.gateway_settings.load().leg_cooldown_secs, 60);
    // ② admin 写 ⇒ 快照热交换(写后读一致性;写路径即时,非 TTL)
    let resp = build_app(state.clone())
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri("/api/v1/admin/settings")
                .header("authorization", format!("Bearer {admin}"))
                .header("content-type", "application/json")
                .body(Body::from(json!({"leg_cooldown_secs": 5, "resilience_backoff_multiplier_permille": 3000, "retry_same_leg_max": 2, "attribution_rules_enabled": 0, "capacity_queue_wait_ms": 900, "capacity_queue_max_waiters": 4}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let _: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    assert_eq!(
        state.business.gateway_settings.load().leg_cooldown_secs,
        5,
        "PUT 落库后快照必须已热交换(下一请求前生效)"
    );
    let snapshot = state.business.gateway_settings.load();
    assert_eq!(snapshot.resilience_backoff_multiplier_permille, 3000);
    assert_eq!(snapshot.retry_same_leg_max, 2);
    assert_eq!(snapshot.attribution_rules_enabled, 0);
    assert_eq!(snapshot.capacity_queue_wait_ms, 900);
    assert_eq!(snapshot.capacity_queue_max_waiters, 4);
    // ③ 消费面吃新值(clamp/使用语义单源快照)
    assert_eq!(
        state.business.gateway_settings.load().clamp_page_size(None),
        20
    );
}
