//! FERRUM_V1 D3 —— 渠道单条写面 = 审裁（启停 + 知情放行）。
//!
//! 供给语义写面（厂商/slug/owner/base_url）物理退役后，`PUT /admin/channels/{id}`
//! 只承载启停；停用「最后一条可服务腿」的渠道 = 409 `last_routable_leg`
//! （CADMIUM R9），`force=true` 显式知情放行 —— 批量面（部分成功契约）无法
//! 逐项表达知情，本端点即该码的唯一逃生口（RS-D3）。

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::{
    build_app,
    db::{channels, users},
    AppState,
};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

async fn call(
    state: &AppState,
    method: &str,
    uri: &str,
    token: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut req = Request::builder().method(method).uri(uri);
    for (k, v) in bearer(token) {
        req = req.header(k.unwrap(), v);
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
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn channel_disable_guards_last_routable_leg_with_force() {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone());
    let token = access_token(&state, &seed.user_id);
    let ch = channels::list(&pool)
        .await
        .unwrap()
        .into_iter()
        .find(|c| c.slug == "custom-test")
        .unwrap();

    // 停用 = 撤最后一条可服务腿（"my-gpt" 会立刻从 /v1/models 消失）⇒ 409
    let (status, body) = call(
        &state,
        "PATCH",
        &format!("/api/v1/admin/channels/{}", ch.id),
        &token,
        Some(json!({ "is_active": false })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], "last_routable_leg");

    // 未放行 ⇒ 渠道原状（零副作用）
    let still = channels::find_by_id(&pool, ch.id).await.unwrap().unwrap();
    assert_eq!(still.is_active, 1, "409 后渠道必须原状");

    // force=true = 显式知情放行
    let (status, body) = call(
        &state,
        "PATCH",
        &format!("/api/v1/admin/channels/{}", ch.id),
        &token,
        Some(json!({ "is_active": false, "force": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["channel"]["is_active"], false);
    let off = channels::find_by_id(&pool, ch.id).await.unwrap().unwrap();
    assert_eq!(off.is_active, 0);

    // 恢复启用 = 放行（启用方向无守卫）
    let (status, body) = call(
        &state,
        "PATCH",
        &format!("/api/v1/admin/channels/{}", ch.id),
        &token,
        Some(json!({ "is_active": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["channel"]["is_active"], true);

    // 负控:非管理员 = 403(审裁面收口在 AdminContext)
    let mallory = users::register_auto(&pool, "mallory", Some("m@x.com"), "hash")
        .await
        .unwrap();
    let mt = access_token(&state, &mallory.id);
    let (status, _) = call(
        &state,
        "PATCH",
        &format!("/api/v1/admin/channels/{}", ch.id),
        &mt,
        Some(json!({ "is_active": false, "force": true })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}
