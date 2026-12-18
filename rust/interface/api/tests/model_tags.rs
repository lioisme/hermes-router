//! 公共模型标签库契约:库是唯一候选集;平台模型创建/更新必须写标签/模态/厂商;
//! 删除前引用保护;公开目录筛选候选集。
mod common;

use axum::body::Body;
use axum::http::Request;
use common::*;
use hermes_router_gateway::build_app;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

async fn req(
    state: &hermes_router_gateway::AppState,
    method: &str,
    uri: &str,
    bearer: Option<&str>,
    body: Option<Value>,
) -> (axum::http::StatusCode, Value) {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json");
    if let Some(token) = bearer {
        builder = builder.header("authorization", format!("Bearer {token}"));
    }
    let resp = build_app(state.clone())
        .oneshot(
            builder
                .body(Body::from(body.map(|b| b.to_string()).unwrap_or_default()))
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

async fn boot() -> (hermes_router_gateway::AppState, String, tempfile::TempDir) {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into()).await;
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/auth/register",
        None,
        Some(json!({
            "username": "tadmin",
            "email": "tadmin@example.com",
            "password": "Passw0rd123"
        })),
    )
    .await;
    assert!(status.is_success(), "{body}");
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({"username": "tadmin", "password": "Passw0rd123"})),
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK, "{body}");
    let token = body["access_token"].as_str().unwrap().to_string();
    (state, token, dir)
}

#[tokio::test]
async fn library_is_the_only_tag_source_and_references_are_protected() {
    let (state, token, _dir) = boot().await;

    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/model-tags",
        Some(&token),
        Some(json!({"name": "vision"})),
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::CREATED, "{body}");
    let vision_id = body["model_tag"]["id"].as_i64().unwrap();

    // 未登记标签 = 400,平台模型不落库
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/virtual-models",
        Some(&token),
        Some(json!({"name": "unknown-tag-model", "tags": ["nope"]})),
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::BAD_REQUEST, "{body}");

    // 创建路径消费 tags/vendor/modalities
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/virtual-models",
        Some(&token),
        Some(json!({
            "name": "tagged-model",
            "tags": ["vision"],
            "vendor_key": "openai",
            "input_modalities": ["text", "image"],
            "output_modalities": ["text"]
        })),
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::CREATED, "{body}");
    let vm = &body["virtual_model"];
    assert_eq!(vm["tags"], json!(["vision"]));
    assert_eq!(vm["vendor_key"], "openai");
    assert_eq!(vm["input_modalities"], json!(["text", "image"]));
    assert_eq!(vm["output_modalities"], json!(["text"]));
    let vm_id = vm["id"].as_i64().unwrap();

    // 更新路径同样落库(清空标签)
    let (status, body) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/virtual-models/{vm_id}"),
        Some(&token),
        Some(json!({"tags": []})),
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK, "{body}");
    assert_eq!(body["virtual_model"]["tags"], json!([]));

    // 重新挂上后删除 = 引用保护
    let (status, _) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/virtual-models/{vm_id}"),
        Some(&token),
        Some(json!({"tags": ["vision"]})),
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let (status, body) = req(
        &state,
        "DELETE",
        &format!("/api/v1/admin/model-tags/{vision_id}"),
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::BAD_REQUEST, "{body}");

    // 公共目录筛选候选集(启用项)
    let (status, body) = req(&state, "GET", "/api/v1/catalog/tags", None, None).await;
    assert_eq!(status, axum::http::StatusCode::OK, "{body}");
    let names: Vec<&str> = body["model_tags"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|tag| tag["name"].as_str())
        .collect();
    assert_eq!(names, vec!["vision"]);

    // 停用后从公开候选集消失(管理面仍在)
    let (status, _) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/model-tags/{vision_id}"),
        Some(&token),
        Some(json!({"is_active": false})),
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let (_, body) = req(&state, "GET", "/api/v1/catalog/tags", None, None).await;
    assert_eq!(body["model_tags"], json!([]));

    // 清理引用后可删除
    let (status, _) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/virtual-models/{vm_id}"),
        Some(&token),
        Some(json!({"tags": []})),
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let (status, _) = req(
        &state,
        "DELETE",
        &format!("/api/v1/admin/model-tags/{vision_id}"),
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::NO_CONTENT);
}
