//! CURIUM_V1 D6(第九十三次业主令⑤ / CU-14):鉴权缓存的语义保持锁定。
//!
//! 判据:
//!   * ① 命中:同 token 第二次请求走缓存(`auth_cache_hits` 递增,零点查);
//!   * ② **即时吊销**:`store::set_active(false)` 推高纪元 ⇒ 下一请求立刻 401
//!     (缓存条目整代失效;旧形态 = 继续放行至进程重启);
//!   * ③ 重新启用 ⇒ 立刻恢复(纪元再次推高,负向判定同样即时)。
//!
//! TTL 30s 兜底为挂钟语义,由纪元闸测试覆盖即时性(挂钟等待不入 CI)。

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_account::store;
use hermes_router_gateway::db::users;
use hermes_router_gateway::{build_app, AppState};
use http_body_util::BodyExt;
use serde_json::Value;
use tower::ServiceExt;

async fn get_me(state: &AppState, token: &str) -> (StatusCode, Value) {
    let resp = build_app(state.clone())
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/auth/me")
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

#[tokio::test]
async fn cache_hit_then_instant_revocation() {
    let (pool, _dir) = setup_db().await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into());
    let row = users::register_auto(&pool, "curium-auth", Some("curium-auth@x.com"), "hash")
        .await
        .unwrap();
    let token = state.platform.jwt.issue_access(&row.id, 0, 900).unwrap();

    // ① 冷(miss)→ 热(hit):同 token 第二次请求走缓存
    let (s1, _) = get_me(&state, &token).await;
    assert_eq!(s1, StatusCode::OK, "首次请求应成功(装缓存)");
    let (s2, _) = get_me(&state, &token).await;
    assert_eq!(s2, StatusCode::OK);
    let (h0, m0) = (
        state.business.auth.auth_cache_hits(),
        state.business.auth.auth_cache_misses(),
    );
    assert!(h0 >= 1, "第二次请求必须命中缓存(hits={h0}, misses={m0})");

    // ② 即时吊销:停用推高纪元 ⇒ 下一请求立刻 401(不再命中旧缓存行)
    store::set_active(&pool, &row.id, false).await.unwrap();
    let (s3, _) = get_me(&state, &token).await;
    assert_eq!(
        s3,
        StatusCode::UNAUTHORIZED,
        "停用后下一请求必须 401(纪元整代失效)"
    );

    // ③ 重新启用 ⇒ 立刻恢复(纪元再次推高)
    store::set_active(&pool, &row.id, true).await.unwrap();
    let (s4, _) = get_me(&state, &token).await;
    assert_eq!(s4, StatusCode::OK, "重新启用后下一请求必须恢复");
}
