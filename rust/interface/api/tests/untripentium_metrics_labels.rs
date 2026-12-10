//! UNTRIPENTIUM_V1 S2:`requests_by_endpoint` 标签必须用**路由模板**而非原始路径。
//!
//! 根因(生产审计 历史审计 RC-2):旧形态取 `req.uri().path()`,
//! 凡带 `{id}` 的路由每个不同 id 都会永久新增一个 Prometheus 计数子项 = 无界基数
//! 泄漏(内存随流量只增不降)。判据:同一模板的两个不同 id 请求必须收敛到**同一个**
//! 标签子项;不同模板各占一个;子项总数不随同模板重复请求增长。

mod common;

use axum::body::Body;
use axum::http::Request;
use common::*;
use hermes_router_gateway::{build_app, AppState};
use tower::ServiceExt;

async fn send(state: &AppState, uri: &str) {
    let _ = build_app(state.clone())
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(uri)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn endpoint_labels_collapse_to_route_template() {
    let (pool, _dir) = setup_db().await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into());

    // 同一模板、两个不同 id(无凭据 ⇒ 鉴权 401,但 route_layer 中间件仍记账)
    send(&state, "/api/v1/usage/logs/rid-1/matches").await;
    send(&state, "/api/v1/usage/logs/rid-2/matches").await;
    send(&state, "/api/v1/usage/logs/rid-2/matches").await;
    assert_eq!(
        state.business.metrics.endpoint_label_count(),
        1,
        "同模板不同 id 必须收敛到同一个路由模板标签(旧形态=3 个无界子项)"
    );

    // 另一模板各占一个子项
    send(&state, "/v1/models").await;
    assert_eq!(state.business.metrics.endpoint_label_count(), 2);
}
