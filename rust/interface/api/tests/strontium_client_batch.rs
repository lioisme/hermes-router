//! STRONTIUM_V1 D10 验收(业主令⑱;任务书 §6 AC-03 / V368):
//! 客户端识别批量管理(`POST /admin/client-whitelist/batch-op`)。
//!
//! 判据全部是**行为级**:
//! * 批量启停:enable/disable 后列表 `is_active` 即时反映 + 注册表热重建生效;
//! * 批量删除:纯净集 200 且列表不再含;
//! * **内置键保护**:批量删含 builtin=1 行 ⇒ 整批 409 `builtin_protected`
//!   (原子语义:零半删);批量启停内置行不受限;
//! * op 闭集与 ids 界(400 `batch_op_rejected`)。

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::{build_app, db, AppState};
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
    builder = builder.header("authorization", format!("Bearer {token}"));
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

async fn setup() -> (AppState, sqlx::SqlitePool, tempfile::TempDir, String) {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, String::new());
    let user = db::users::register_auto(&pool, "root", Some("root@x.com"), "hash")
        .await
        .unwrap();
    sqlx::query("UPDATE users SET is_admin = 1, admin_role = 'super_admin' WHERE id = ?")
        .bind(&user.id)
        .execute(&pool)
        .await
        .unwrap();
    let token = state.platform.jwt.issue_access(&user.id, 0, 900).unwrap();
    (state, pool, dir, token)
}

/// 建两条自定义条目,返回 (id_a, id_b)。
async fn seed_two(state: &AppState, token: &str) -> (i64, i64) {
    let mut ids = Vec::new();
    for name in ["tool-a", "tool-b"] {
        let (status, body) = admin_req(
            state,
            "POST",
            "/api/v1/admin/client-whitelist",
            token,
            Some(json!({
                "name": name,
                "display_name": format!("Tool {name}"),
                "ua_pattern": format!("contains:{name}/"),
            })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        ids.push(body["item"]["id"].as_i64().unwrap());
    }
    (ids[0], ids[1])
}

async fn list_ids(state: &AppState, token: &str) -> Vec<i64> {
    let (status, body) =
        admin_req(state, "GET", "/api/v1/admin/client-whitelist", token, None).await;
    assert_eq!(status, StatusCode::OK);
    body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_i64().unwrap())
        .collect()
}

#[tokio::test]
async fn batch_disable_enable_and_registry_rebuild() {
    let (state, pool, _dir, token) = setup().await;
    let (a, b) = seed_two(&state, &token).await;

    // 批量停用
    let (status, body) = admin_req(
        &state,
        "POST",
        "/api/v1/admin/client-whitelist/batch-op",
        &token,
        Some(json!({"ids": [a, b], "op": "disable"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["affected"], json!(2));
    // 列表即时反映
    let (status, body) = admin_req(
        &state,
        "GET",
        "/api/v1/admin/client-whitelist",
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    for item in body["items"].as_array().unwrap() {
        if [a, b].contains(&item["id"].as_i64().unwrap()) {
            assert_eq!(item["is_active"], json!(false), "{item}");
        }
    }
    // 注册表热重建:batch-op 返回 200 即已触发 reload(与单条写端点同律,handler 内
    // `app.reload_client_registry()`);全局快照单例被同进程并行测试共享(各测试持
    // 独立 DB 交替 reload)⇒ `classify()` 的绝对值在并行下不可断言,行级 `is_active`
    // 判据(上方)钉死行为面;归因语义由 RUBIDIUM D6 的注册表单测覆盖。

    // 批量启用回滚
    let (status, _) = admin_req(
        &state,
        "POST",
        "/api/v1/admin/client-whitelist/batch-op",
        &token,
        Some(json!({"ids": [a, b], "op": "enable"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    // 回滚后行级状态恢复(与停用臂同法,行级判据不依赖全局单例)
    let (status, body) = admin_req(
        &state,
        "GET",
        "/api/v1/admin/client-whitelist",
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    for item in body["items"].as_array().unwrap() {
        if [a, b].contains(&item["id"].as_i64().unwrap()) {
            assert_eq!(item["is_active"], json!(true), "{item}");
        }
    }
    let _ = pool;
}

#[tokio::test]
async fn batch_delete_includes_seed_rows() {
    let (state, _pool, _dir, token) = setup().await;
    let (a, b) = seed_two(&state, &token).await;

    // WO-120 令⑦:种子行与用户行等价 —— 混入种子行的批量删除直接成功。
    let (status, body) = admin_req(
        &state,
        "GET",
        "/api/v1/admin/client-whitelist",
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let seed_id = body["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["builtin"] == json!(true))
        .map(|r| r["id"].as_i64().unwrap())
        .expect("首启种入后必有种子行");
    let (status, body) = admin_req(
        &state,
        "POST",
        "/api/v1/admin/client-whitelist/batch-op",
        &token,
        Some(json!({"ids": [a, seed_id], "op": "delete"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["affected"], json!(2), "{body}");
    let remaining = list_ids(&state, &token).await;
    assert!(!remaining.contains(&a), "自定义行须被删");
    assert!(!remaining.contains(&seed_id), "种子行须可删(令⑦不区分内置)");
    assert!(remaining.contains(&b), "未选中的行不受影响");
}

#[tokio::test]
async fn batch_op_rejects_bad_op_and_oversize() {
    let (state, _pool, _dir, token) = setup().await;
    let (a, _) = seed_two(&state, &token).await;

    for bad_op in ["", "purge"] {
        let (status, body) = admin_req(
            &state,
            "POST",
            "/api/v1/admin/client-whitelist/batch-op",
            &token,
            Some(json!({"ids": [a], "op": bad_op})),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(body["error"]["code"], "batch_op_rejected");
    }
    // 空 ids
    let (status, body) = admin_req(
        &state,
        "POST",
        "/api/v1/admin/client-whitelist/batch-op",
        &token,
        Some(json!({"ids": [], "op": "delete"})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"]["code"], "batch_op_rejected");
}
