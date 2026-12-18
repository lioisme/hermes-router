//! ASTATINE_V1 D9（第八十四次业主令⑨）—— 调试台目录视图。
//!
//! 消费角色只应看到「现在能调用哪些」；`view=selectable` 必须同时满足两件事：
//!  ① 零可路由腿的模型被剔除；
//!  ② 出参不含 `availability` / `status`（平台是否已映射上游 = 经营信息）。

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::{build_app, db::virtual_models, AppState};
use http_body_util::BodyExt;
use serde_json::Value;
use tower::ServiceExt;

async fn get(state: &AppState, uri: &str, token: &str) -> (StatusCode, Value) {
    let mut req = Request::builder().method("GET").uri(uri);
    for (k, v) in bearer(token) {
        req = req.header(k.unwrap(), v);
    }
    let resp = build_app(state.clone())
        .oneshot(req.body(Body::empty()).unwrap())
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
async fn selectable_catalog_hides_zero_leg_models_and_mapping_state() {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    let token = access_token(&state, &seed.user_id);

    // 零腿模型：活跃但没有任何路由腿。
    let orphan = virtual_models::create(
        &pool,
        "vm-no-leg",
        "no route yet",
        1_000_000,
        1_000_000,
        0,
        "normal",
        true,
    )
    .await
    .unwrap();

    let (status, all) = get(&state, "/api/v1/catalog/models", &token).await;
    assert_eq!(status, StatusCode::OK, "{all}");
    assert_eq!(all["scope"], "platform");
    assert!(
        all["data"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["id"] == orphan.id),
        "目录面必须包含零腿模型: {all}"
    );

    let (status, selectable) = get(&state, "/api/v1/catalog/models?view=selectable", &token).await;
    assert_eq!(status, StatusCode::OK, "{selectable}");
    assert_eq!(selectable["scope"], "selectable");
    let rows = selectable["data"].as_array().unwrap();
    assert!(!rows.is_empty(), "可服务集不能为空(seed_full 有一条腿)");
    assert!(
        rows.iter().all(|m| m["id"] != orphan.id),
        "零腿模型不得进入调试台候选: {selectable}"
    );
    for row in rows {
        assert!(
            row.get("availability").is_none() && row.get("status").is_none(),
            "消费角色不得感知映射状态: {row}"
        );
    }

    let (status, body) = get(&state, "/api/v1/catalog/models?view=bogus", &token).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"]["code"], "invalid_catalog_view");
}

/// UNTRIPENTIUM_V1(133次令⑤):目录指标窗支持**按请求设置** ——
/// 缺省 = 设置键 `catalog_window_hours`(出厂 3 = 近 3 小时);
/// 显式 `window_hours` 入参生效(出参 `window_hours` 回显);越界 400 `invalid_catalog_window`。
#[tokio::test]
async fn catalog_window_hours_request_param() {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let _seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    let token = access_token(&state, &_seed.user_id);

    // 缺省 = 设置键出厂 3h
    let (status, body) = get(&state, "/api/v1/catalog/models", &token).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["window_hours"], 3);

    // 显式入参生效
    let (status, body) = get(&state, "/api/v1/catalog/models?window_hours=24", &token).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["window_hours"], 24);

    // 域边界:1 与 2160 合法
    for ok in ["1", "2160"] {
        let (status, body) = get(
            &state,
            &format!("/api/v1/catalog/models?window_hours={ok}"),
            &token,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "window_hours={ok}: {body}");
        assert_eq!(
            body["window_hours"],
            serde_json::json!(ok.parse::<i64>().unwrap())
        );
    }

    // 越界 400 invalid_catalog_window(0 / 负数 / 超 2160)
    for bad in ["0", "-3", "2161"] {
        let (status, body) = get(
            &state,
            &format!("/api/v1/catalog/models?window_hours={bad}"),
            &token,
        )
        .await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "window_hours={bad}: {body}"
        );
        assert_eq!(body["error"]["code"], "invalid_catalog_window");
    }
}
