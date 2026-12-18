//! RADON_V1 D3–D8 验收(RADON_V1 §5 AC-03…AC-26)。
//!
//! 覆盖:实例管理面唯一写入口、编辑同事务镜像、删除守卫、用户 N 凭证、
//! 跨属主 404、reveal no-store、停用即时生效、目录幂等、映射实例守卫、
//! 逐凭证指标与提交者筛选。

mod common;

use axum::body::Body;
use axum::http::{HeaderMap, Request, StatusCode};
use common::*;
use hermes_router_gateway::{build_app, db::users, AppState};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

async fn call(
    state: &AppState,
    method: &str,
    uri: &str,
    token: &str,
    body: Option<Value>,
) -> (StatusCode, Value, HeaderMap) {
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
    let headers = resp.headers().clone();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        headers,
    )
}

async fn setup() -> (
    AppState,
    sqlx::SqlitePool,
    tempfile::TempDir,
    MockUpstream,
    String,
    String,
) {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    let admin = users::register_auto(&pool, "radon-admin", Some("radon@x.com"), "h")
        .await
        .unwrap();
    let token = access_token(&state, &admin.id);
    (state, pool, dir, mock, admin.id, token)
}

async fn create_instance(state: &AppState, token: &str, base_url: &str) -> (String, i64, i64) {
    let (status, body, _) = call(
        state,
        "POST",
        "/api/v1/admin/provider-instances",
        token,
        Some(json!({
            "display_name": "Radon Instance",
            "driver_name": "custom",
            "base_url": base_url,
            "protocols": ["openai-completions"]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let row = &body["provider_instance"];
    // DUBNIUM_V1 D4:`id` 出参 = 专业 ID(TEXT);行内 int id 由 uid 从库内解出
    // (执行腿仍按 int 行取,内部身份)。
    let instance_uid = row["id"]
        .as_str()
        .expect("instance id is a uid string")
        .to_string();
    let (instance_row_id, channel_id): (i64, i64) =
        sqlx::query_as("SELECT id, channel_id FROM provider_instances WHERE instance_uid = ?")
            .bind(&instance_uid)
            .fetch_one(&state.business.pool)
            .await
            .unwrap();
    (instance_uid, instance_row_id, channel_id)
}

async fn submit(
    state: &AppState,
    token: &str,
    instance_id: &str,
    key: &str,
    label: &str,
    idem: Option<&str>,
) -> (StatusCode, Value) {
    let mut req = Request::builder()
        .method("POST")
        .uri(format!(
            "/api/v1/provider-instances/{instance_id}/credentials"
        ))
        .header("content-type", "application/json");
    if let Some(k) = idem {
        req = req.header("idempotency-key", k);
    }
    for (k, v) in bearer(token) {
        req = req.header(k.unwrap(), v);
    }
    let resp = build_app(state.clone())
        .oneshot(
            req.body(Body::from(
                json!({"label": label, "api_key": key}).to_string(),
            ))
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
async fn instance_management_mirrors_execution_leg_and_delete_guard() {
    let (state, pool, _dir, mock, _admin_id, token) = setup().await;
    let (instance_id, instance_row_id, channel_id) =
        create_instance(&state, &token, &mock.base_url).await;

    // AC-03:实例 + channel + 唯一 endpoint 同事务落库。
    let endpoint_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM channel_endpoints WHERE channel_id = ?")
            .bind(channel_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(endpoint_count, 1);
    let driver: String =
        sqlx::query_scalar("SELECT driver_name FROM provider_instances WHERE id = ?")
            .bind(instance_row_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(driver, "custom");

    // AC-04:普通用户不能创建实例。
    let plain = users::register_auto(&pool, "radon-plain", Some("plain@x.com"), "h")
        .await
        .unwrap();
    let plain_token = access_token(&state, &plain.id);
    let (status, body, _) = call(
        &state,
        "POST",
        "/api/v1/admin/provider-instances",
        &plain_token,
        Some(json!({"display_name":"x","driver_name":"custom","base_url":mock.base_url})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    // AC-05(ACTINIUM_V1 D3 改判):接入地址唯一写路径 = `endpoints` 整表替换;
    // 旧单值 `base_url` 显式 400(禁静默 no-op = 假写面)。
    let new_base = format!("{}/v2", mock.base_url);
    let (status, body, _) = call(
        &state,
        "PATCH",
        &format!("/api/v1/admin/provider-instances/{instance_id}"),
        &token,
        Some(json!({"base_url": new_base, "protocols": ["openai-completions"]})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "endpoints_update_unsupported");
    let (status, body, _) = call(
        &state,
        "PATCH",
        &format!("/api/v1/admin/provider-instances/{instance_id}"),
        &token,
        Some(json!({
            "protocols": ["openai-completions"],
            "endpoints": [{ "base_url": new_base, "is_active": true }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let endpoint_url: String = sqlx::query_scalar(
        "SELECT base_url FROM channel_endpoints WHERE channel_id = ? AND is_active = 1",
    )
    .bind(channel_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(endpoint_url, new_base);
    let protocols: String = sqlx::query_scalar("SELECT protocols FROM channels WHERE id = ?")
        .bind(channel_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(protocols, r#"["openai-completions"]"#);

    // FRANCIUM_V1 D8:实例驱动创建后不可变(422 instance_driver_immutable)。
    let (status, body, _) = call(
        &state,
        "PATCH",
        &format!("/api/v1/admin/provider-instances/{instance_id}"),
        &token,
        Some(json!({"driver_name": "deepseek"})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"]["code"], "instance_driver_immutable");

    // AC-06:有映射默认 409;force 才级联;call_logs 零丢失。
    let (status, body, _) = call(
        &state,
        "POST",
        &format!("/api/v1/admin/provider-instances/{instance_id}/models"),
        &token,
        Some(json!({"vendor_model_id": "mock-a"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let pm_id = body["instance_model"]["id"].as_str().unwrap().to_string();
    let (status, body, _) = call(
        &state,
        "POST",
        "/api/v1/admin/virtual-models",
        &token,
        Some(json!({"name": "radon-vm", "input_price": 1.0})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let vm_id = body["virtual_model"]["id"].as_i64().unwrap();
    let (status, body, _) = call(
        &state,
        "POST",
        &format!("/api/v1/admin/virtual-models/{vm_id}/routes"),
        &token,
        Some(json!({"physical_model_uid": pm_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");

    // 历史调用行:删除实例后必须仍在(credential_id SET NULL)。
    let credential_id: i64 = sqlx::query_scalar(
        "INSERT INTO channel_credentials (channel_id, label, key_cipher, key_hint) \
         VALUES (?, 'history', x'00', 'hint') RETURNING id",
    )
    .bind(channel_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "WITH wo121_fixture(f0,f1,f2,f3,f4,f5) AS (VALUES ('radon-history', NULL, ?, ?, 1, ?)) INSERT INTO call_logs (request_id,user_id,channel_id,credential_id,status,created_at,record_type,attempt_no,started_at,started_at_source,finished_at) SELECT f0,f1,f2,f3,f4,f5,'consumption',0,f5,'unknown',f5 FROM wo121_fixture",
    )
    .bind(channel_id)
    .bind(credential_id)
    .bind(hermes_router_gateway::db::now_epoch())
    .execute(&pool)
    .await
    .unwrap();

    // 令⑩(第一百一十九次):归属数据随实例一并删除,**不再 409 要人工解绑**;
    // 单删与 `force` 等价(force 保留为兼容入参)。
    let (pm_row, routes_before): (i64, i64) = (
        sqlx::query_scalar("SELECT id FROM physical_models WHERE model_uid = ?")
            .bind(&pm_id)
            .fetch_one(&pool)
            .await
            .unwrap(),
        sqlx::query_scalar("SELECT COUNT(*) FROM virtual_model_routes WHERE physical_model_id = (SELECT id FROM physical_models WHERE model_uid = ?)")
            .bind(&pm_id)
            .fetch_one(&pool)
            .await
            .unwrap(),
    );
    assert!(routes_before > 0, "前置:模型确有映射腿");
    let (status, body, _) = call(
        &state,
        "DELETE",
        &format!("/api/v1/admin/provider-instances/{instance_id}?force=true"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["routes_removed"], routes_before);
    assert_eq!(body["deleted"], true, "{body}");
    // 归属面全清:模型 / 凭据 / 接入点 / 执行腿
    for (table, col, val) in [
        ("physical_models", "id", pm_row),
        ("channel_endpoints", "channel_id", channel_id),
        ("channel_credentials", "channel_id", channel_id),
    ] {
        let n: i64 = sqlx::query_scalar(&format!("SELECT COUNT(*) FROM {table} WHERE {col} = ?"))
            .bind(val)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(n, 0, "{table} 必须随实例删除");
    }
    let inst: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM provider_instances WHERE id = (SELECT id FROM channels WHERE id = ?)",
    )
    .bind(channel_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(inst, 0, "实例行随执行腿删除");
    let logs: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM call_logs WHERE request_id = 'radon-history'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(logs, 1, "历史账必须零丢失");
    let credential_ref: Option<i64> = sqlx::query_scalar(
        "SELECT credential_id FROM call_logs WHERE request_id = 'radon-history'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(credential_ref, None, "凭据删除后历史归因 SET NULL");
}

#[tokio::test]
async fn credentials_n_isolation_reveal_idempotency_and_disable() {
    let (state, pool, _dir, mock, _admin_id, admin_token) = setup().await;
    let (instance_id, _instance_row_id, channel_id) =
        create_instance(&state, &admin_token, &mock.base_url).await;
    let alice = users::register_auto(&pool, "radon-alice", Some("a@x.com"), "h")
        .await
        .unwrap();
    let bob = users::register_auto(&pool, "radon-bob", Some("b@x.com"), "h")
        .await
        .unwrap();
    let alice_token = access_token(&state, &alice.id);
    let bob_token = access_token(&state, &bob.id);

    // AC-17:同一用户同一实例 3 条活跃凭据。
    let mut ids = Vec::new();
    for i in 0..3 {
        let (status, body) = submit(
            &state,
            &alice_token,
            &instance_id,
            &format!("sk-alice-{i}"),
            &format!("alice-{i}"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        ids.push(
            body["provider_credential"]["id"]
                .as_str()
                .unwrap()
                .to_string(),
        );
    }
    let (status, body, _) = call(
        &state,
        "GET",
        &format!("/api/v1/provider-instances/{instance_id}/credentials"),
        &alice_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["provider_credentials"].as_array().unwrap().len(), 3);

    // 用户全局「我的凭证」列表 = 本人全部实例凭据。
    let (status, body, _) = call(
        &state,
        "GET",
        "/api/v1/provider-credentials",
        &alice_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let mine = body["provider_credentials"].as_array().unwrap();
    assert_eq!(mine.len(), 3);
    assert!(mine.iter().all(|c| c["submitter_user_id"] == alice.id));

    // AC-18:跨属主隔离。
    let (status, body) = submit(&state, &bob_token, &instance_id, "sk-bob", "bob", None).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let bob_id = body["provider_credential"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    for path in [
        format!("/api/v1/provider-credentials/{}", ids[0]),
        format!("/api/v1/provider-credentials/{}/metrics", ids[0]),
    ] {
        let (status, body, _) = call(&state, "GET", &path, &bob_token, None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path}: {body}");
    }
    let (status, body) = submit(&state, &bob_token, &instance_id, "sk-bob-2", "bob-2", None).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let bob_second = body["provider_credential"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let (status, body, _) = call(
        &state,
        "DELETE",
        &format!("/api/v1/provider-credentials/{}", ids[0]),
        &bob_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    let _ = bob_second;

    // AC-19:本人 reveal + no-store;他人 404。
    let (status, body, headers) = call(
        &state,
        "POST",
        &format!("/api/v1/provider-credentials/{}/reveal", ids[0]),
        &alice_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["provider_credential"]["secret"], "sk-alice-0");
    assert!(headers
        .get("cache-control")
        .unwrap()
        .to_str()
        .unwrap()
        .contains("no-store"));
    let (status, _, _) = call(
        &state,
        "POST",
        &format!("/api/v1/provider-credentials/{}/reveal", ids[0]),
        &bob_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // AC-22:停用即时生效(侧表 + 密文执行腿同步)。
    let (status, body, _) = call(
        &state,
        "PATCH",
        &format!("/api/v1/provider-credentials/{}", ids[1]),
        &alice_token,
        Some(json!({"is_active": false})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // DUBNIUM_V1 D4:ids = uid 集,库内行按 credential_uid 解。
    let cc_id: i64 = sqlx::query_scalar(
        "SELECT channel_credential_id FROM provider_credentials WHERE credential_uid = ?",
    )
    .bind(&ids[1])
    .fetch_one(&pool)
    .await
    .unwrap();
    let active: i64 = sqlx::query_scalar("SELECT is_active FROM channel_credentials WHERE id = ?")
        .bind(cc_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(active, 0, "停用必须同步执行腿凭据池");

    // 幂等键:重复提交返回同一 id,且不新增行。
    let (status, first) = submit(
        &state,
        &alice_token,
        &instance_id,
        "sk-idem",
        "idem",
        Some("radon-idem-1"),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{first}");
    let first_id = first["provider_credential"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let (status, replay) = submit(
        &state,
        &alice_token,
        &instance_id,
        "sk-idem",
        "idem",
        Some("radon-idem-1"),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{replay}");
    assert_eq!(replay["provider_credential"]["id"], first_id);
    let idem_rows: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM provider_credentials pc JOIN channel_credentials cc ON cc.id=pc.channel_credential_id WHERE cc.label = 'idem'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(idem_rows, 1);

    // AC-20:无效凭据 422 且不落行。
    let before: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM provider_credentials")
        .fetch_one(&pool)
        .await
        .unwrap();
    let (bad_instance, _, _) = create_instance(&state, &admin_token, "http://127.0.0.1:9").await;
    let (status, body) = submit(&state, &alice_token, &bad_instance, "sk-bad", "bad", None).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"]["code"], "credential_validation_failed");
    let after: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM provider_credentials")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(after, before, "校验失败不得落行");
    let _ = channel_id;
    let _ = bob_id;
}

#[tokio::test]
async fn catalog_import_is_idempotent_and_routes_ignore_instance_activation() {
    let (state, pool, _dir, mock, _admin_id, token) = setup().await;
    let (instance_id, instance_row_id, channel_id) =
        create_instance(&state, &token, &mock.base_url).await;

    let (status, body, _) = call(
        &state,
        "POST",
        &format!("/api/v1/admin/provider-instances/{instance_id}/catalog"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["created"], 3, "{body}");
    let (status, body, _) = call(
        &state,
        "POST",
        &format!("/api/v1/admin/provider-instances/{instance_id}/catalog"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["created"], 0, "{body}");
    assert_eq!(body["updated"], 3, "{body}");
    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM physical_models WHERE channel_id = ?")
        .bind(channel_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, 3);

    let (status, body, _) = call(
        &state,
        "GET",
        &format!("/api/v1/admin/provider-instances/{instance_id}/models"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let models = body["instance_models"].as_array().unwrap();
    assert_eq!(models.len(), 3);

    // D9 管理端全局实例模型页数据源(按实例筛选)。
    let (status, body, _) = call(
        &state,
        "GET",
        &format!("/api/v1/admin/instance-models?instance_uid={instance_id}"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["instance_models"].as_array().unwrap().len(), 3);
    assert_eq!(body["instance_models"][0]["instance_id"], instance_id);
    let pm_id = models[0]["id"].as_str().unwrap().to_string();

    let (status, body, _) = call(
        &state,
        "POST",
        "/api/v1/admin/virtual-models",
        &token,
        Some(json!({"name": "scope-vm", "input_price": 1.0})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let vm_id = body["virtual_model"]["id"].as_i64().unwrap();
    let (status, body, _) = call(
        &state,
        "POST",
        &format!("/api/v1/admin/virtual-models/{vm_id}/routes"),
        &token,
        Some(json!({"physical_model_uid": pm_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");

    // 实例停用（执行腿保持活跃）后仍可建立关联；启停只在选路期生效。
    sqlx::query("UPDATE channels SET is_active = 0 WHERE id = ?")
        .bind(instance_row_id)
        .execute(&pool)
        .await
        .unwrap();
    let (status, body, _) = call(
        &state,
        "POST",
        &format!("/api/v1/admin/virtual-models/{vm_id}/routes"),
        &token,
        Some(json!({"channel_id": channel_id, "vendor_model_id": "mock-free"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
}

/// BERKELIUM_V1 D10(第九十四次业主令⑩):恢复「获取列表 → 勾选添加 →
/// 清理不存在」三件套 —— 预览不落库、勾选只建所选且已存在零改写、
/// 差集清理预检 + apply、被映射引用者拒删、空勾选 400。
#[tokio::test]
async fn catalog_preview_bind_cleanup_flow() {
    let (state, pool, _dir, mock, _admin_id, token) = setup().await;
    let (instance_id, _instance_row_id, channel_id) =
        create_instance(&state, &token, &mock.base_url).await;

    // ① 预览:3 个上游模型、零已添加、零落库(不写 physical_models)。
    let (status, body, _) = call(
        &state,
        "GET",
        &format!("/api/v1/admin/provider-instances/{instance_id}/catalog/preview"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["models"].as_array().unwrap().len(), 3, "{body}");
    assert_eq!(body["existing"].as_array().unwrap().len(), 0, "{body}");
    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM physical_models WHERE channel_id = ?")
        .bind(channel_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, 0, "预览不得落库");

    // ② 勾选添加 2 个 → created=2;重复添加同 2 个 → created=0 / skipped_existing=2。
    let (status, body, _) = call(
        &state,
        "POST",
        &format!("/api/v1/admin/provider-instances/{instance_id}/catalog/bind"),
        &token,
        Some(json!({"vendor_model_ids": ["mock-a", "mock-b"]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["created"], 2, "{body}");
    let (status, body, _) = call(
        &state,
        "POST",
        &format!("/api/v1/admin/provider-instances/{instance_id}/catalog/bind"),
        &token,
        Some(json!({"vendor_model_ids": ["mock-a", "mock-b"]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["created"], 0, "{body}");
    assert_eq!(body["skipped_existing"], 2, "{body}");

    // ③ 空勾选 = 400 invalid_catalog_bind。
    let (status, body, _) = call(
        &state,
        "POST",
        &format!("/api/v1/admin/provider-instances/{instance_id}/catalog/bind"),
        &token,
        Some(json!({"vendor_model_ids": []})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "invalid_catalog_bind", "{body}");

    // ④ 造一条上游已不存在的本地行 → 预检清单含它,apply=false 不删。
    let (status, body, _) = call(
        &state,
        "POST",
        &format!("/api/v1/admin/provider-instances/{instance_id}/models"),
        &token,
        Some(json!({"vendor_model_id": "legacy-gone"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let legacy_uid = body["instance_model"]["id"].as_str().unwrap().to_string();
    // 业主令 2026-12-11 第二批：被路由引用的 stale 行同样由 cleanup 删除。
    let (status, body, _) = call(
        &state,
        "POST",
        "/api/v1/admin/virtual-models",
        &token,
        Some(json!({"name": "cleanup-vm", "input_price": 1.0})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let cleanup_vm = body["virtual_model"]["id"].as_i64().unwrap();
    let (status, body, _) = call(
        &state,
        "POST",
        &format!("/api/v1/admin/virtual-models/{cleanup_vm}/routes"),
        &token,
        Some(json!({"physical_model_uid": legacy_uid})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (status, body, _) = call(
        &state,
        "POST",
        &format!("/api/v1/admin/provider-instances/{instance_id}/catalog/cleanup"),
        &token,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["stale"], json!(["legacy-gone"]), "{body}");
    assert_eq!(body["deleted"], 0, "预检不得删除");
    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM physical_models WHERE channel_id = ?")
        .bind(channel_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, 3, "{body}");

    // ⑤ apply=true → 删除（含被引用行）；路由腿级联删除，平台模型保留。
    let (status, body, _) = call(
        &state,
        "POST",
        &format!("/api/v1/admin/provider-instances/{instance_id}/catalog/cleanup"),
        &token,
        Some(json!({"apply": true})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["deleted"], 1, "{body}");
    let routes: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM virtual_model_routes")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(routes, 0, "stale 模型的路由腿应级联删除: {body}");
    let vm_rows: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM virtual_models WHERE name = 'cleanup-vm'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(vm_rows, 1, "平台模型必须保留: {body}");
    let (status, body, _) = call(
        &state,
        "POST",
        &format!("/api/v1/admin/provider-instances/{instance_id}/catalog/cleanup"),
        &token,
        Some(json!({"apply": true})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["stale"].as_array().unwrap().len(), 0, "{body}");
}

#[tokio::test]
async fn per_credential_metrics_are_owner_scoped_and_admin_filterable() {
    let (state, pool, _dir, mock, _admin_id, admin_token) = setup().await;
    let (instance_id, _, _) = create_instance(&state, &admin_token, &mock.base_url).await;
    let alice = users::register_auto(&pool, "metric-alice", Some("ma@x.com"), "h")
        .await
        .unwrap();
    let bob = users::register_auto(&pool, "metric-bob", Some("mb@x.com"), "h")
        .await
        .unwrap();
    let alice_token = access_token(&state, &alice.id);
    let bob_token = access_token(&state, &bob.id);

    let (_, a_body) = submit(&state, &alice_token, &instance_id, "sk-a", "a", None).await;
    let a_id = a_body["provider_credential"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let (_, b_body) = submit(&state, &bob_token, &instance_id, "sk-b", "b", None).await;
    let b_id = b_body["provider_credential"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let a_cc: i64 = sqlx::query_scalar(
        "SELECT channel_credential_id FROM provider_credentials WHERE credential_uid = ?",
    )
    .bind(&a_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let b_cc: i64 = sqlx::query_scalar(
        "SELECT channel_credential_id FROM provider_credentials WHERE credential_uid = ?",
    )
    .bind(&b_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let now = hermes_router_gateway::db::now_epoch().epoch();
    for i in 0..10i64 {
        let status = if i < 8 { 1 } else { 0 };
        sqlx::query(
            "WITH wo121_fixture(f0,f1,f2,f3,f4,f5,f6,f7,f8,f9,f10,f11,f12,f13) AS (VALUES (?, ?, 1, ?, 100, 50, 150, 10, 7, ?, ?, ?, ?, ?)) INSERT INTO call_logs (request_id,user_id,channel_id,credential_id,prompt_tokens,completion_tokens,total_tokens,cached_tokens,quote_micros,latency_ms,ttft_ms,status,error_code,created_at,record_type,attempt_no,started_at,started_at_source,finished_at) SELECT f0,f1,f2,f3,f4,f5,f6,f7,f8,f9,f10,f11,f12,f13,'consumption',0,f13,'unknown',f13 FROM wo121_fixture",
        )
        .bind(format!("metric-a-{i}"))
        .bind(&alice.id)
        .bind(a_cc)
        .bind(100 + i * 10)
        .bind(20 + i * 5)
        .bind(status)
        .bind(if status == 1 {
            None
        } else {
            Some("upstream_error")
        })
        .bind(now - 60)
        .execute(&pool)
        .await
        .unwrap();
    }
    for i in 0..3i64 {
        sqlx::query(
            "WITH wo121_fixture(f0,f1,f2,f3,f4,f5,f6,f7,f8,f9,f10,f11,f12) AS (VALUES (?, ?, 1, ?, 1, 1, 2, 0, 1, 1, 1, 1, ?)) INSERT INTO call_logs (request_id,user_id,channel_id,credential_id,prompt_tokens,completion_tokens,total_tokens,cached_tokens,quote_micros,latency_ms,ttft_ms,status,created_at,record_type,attempt_no,started_at,started_at_source,finished_at) SELECT f0,f1,f2,f3,f4,f5,f6,f7,f8,f9,f10,f11,f12,'consumption',0,f12,'unknown',f12 FROM wo121_fixture",
        )
        .bind(format!("metric-b-{i}"))
        .bind(&bob.id)
        .bind(b_cc)
        .bind(now - 60)
        .execute(&pool)
        .await
        .unwrap();
    }

    let since = now - 3600;
    let until = now + 3600;
    let (status, body, _) = call(
        &state,
        "GET",
        &format!("/api/v1/provider-credentials/{a_id}/metrics?since={since}&until={until}"),
        &alice_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let m = &body["metrics"];
    assert_eq!(m["calls"], 10);
    assert_eq!(m["success_count"], 8);
    assert_eq!(m["error_count"], 2);
    // UNHEXHEXIUM_V1 W7:Token/cost 只计成功行(2 条上游失败行不计入)。
    assert_eq!(m["prompt_tokens"], 800);
    assert_eq!(m["completion_tokens"], 400);
    assert_eq!(m["total_tokens"], 1200);
    assert_eq!(m["cached_tokens"], 80);
    assert_eq!(m["cost_micros"], 56);
    assert_eq!(m["last_error_code"], "upstream_error");
    assert!(m["latency_p50_ms"].is_i64());
    assert!(m["ttft_p95_ms"].is_i64());

    // 聚合 = 单凭证之和(当前 A 仅一条)。
    let (status, body, _) = call(
        &state,
        "GET",
        &format!("/api/v1/provider-credentials/metrics?since={since}&until={until}"),
        &alice_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["metrics"]["calls"], 10);

    // AC-26:管理端 group_by=credential 可按提交者筛选,且零 B 泄漏。
    let (status, body, _) = call(
        &state,
        "GET",
        &format!(
            "/api/v1/admin/usage/summary?group_by=credential&submitter_user_id={}&direction=consumed",
            alice.id
        ),
        &admin_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let groups = body["groups"].as_array().unwrap();
    assert!(!groups.is_empty(), "{body}");
    let text = body.to_string();
    assert!(
        !text.contains(&format!("\"id\":{b_cc}")),
        "A 的响应泄漏 B 的凭证: {body}"
    );
    assert!(!text.contains("metric-bob"), "{body}");
}

/// AMERICIUM_V1 D8(第九十二次业主令⑧):实例级「接收凭证」开关。
///
/// 判据:
///  * 默认 true;关后新提交 403 `instance_private`;
///  * 已有凭证仍可读(不是实例整停,也不是单凭证停用);
///  * 重新开启后新提交恢复 201。
#[tokio::test]
async fn private_instance_rejects_new_user_submissions_without_deleting_existing_credentials() {
    let (state, pool, _dir, mock, _admin_id, token) = setup().await;
    let (instance_id, _row_id, _channel_id) = create_instance(&state, &token, &mock.base_url).await;
    let alice = users::register_auto(&pool, "americium-alice", Some("am@x.com"), "h")
        .await
        .unwrap();
    let alice_token = access_token(&state, &alice.id);

    // 默认 = 接收;先落一条已有凭证。
    let (status, body, _) = call(
        &state,
        "GET",
        &format!("/api/v1/admin/provider-instances/{instance_id}"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["provider_instance"]["is_public"], json!(true));
    let (status, body) = submit(&state, &alice_token, &instance_id, "sk-am-1", "am-1", None).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");

    // 关:新提交 403 稳定码;已有凭证仍可读。
    let (status, body, _) = call(
        &state,
        "PATCH",
        &format!("/api/v1/admin/provider-instances/{instance_id}"),
        &token,
        Some(json!({ "is_public": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["provider_instance"]["is_public"], json!(false));

    let (status, body) = submit(&state, &alice_token, &instance_id, "sk-am-2", "am-2", None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"]["code"], "instance_private");

    let (status, body, _) = call(
        &state,
        "GET",
        &format!("/api/v1/provider-instances/{instance_id}/credentials"),
        &alice_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["provider_credentials"].as_array().unwrap().len(), 1);

    // 开:新提交恢复。
    let (status, body, _) = call(
        &state,
        "PATCH",
        &format!("/api/v1/admin/provider-instances/{instance_id}"),
        &token,
        Some(json!({ "is_public": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = submit(&state, &alice_token, &instance_id, "sk-am-3", "am-3", None).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
}

// ── CALIFORNIUM_V1 D2(CF-05):实例模型元数据编辑 + 批量 set-based + 单事务清理 ──
#[tokio::test]
async fn californium_instance_model_metadata_batch_and_cleanup_single_tx() {
    let (state, _pool, _dir, mock, _admin_id, token) = setup().await;
    let (instance_id, _row_id, _channel_id) = create_instance(&state, &token, &mock.base_url).await;

    // NOBELIUM_V1 D3:上游模型零参数 —— 创建只收 wire 锚 + 启停,出参零展示/价格键
    let (status, body, _) = call(
        &state,
        "POST",
        &format!("/api/v1/admin/provider-instances/{instance_id}/models"),
        &token,
        Some(json!({ "vendor_model_id": "meta-model" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let mid = body["instance_model"]["id"].as_str().unwrap().to_string();
    assert_eq!(body["instance_model"]["vendor_model_id"], "meta-model");
    for key in [
        "display_name",
        "context_window",
        "max_output_tokens",
        "input_price",
        "output_price",
        "cache_price",
    ] {
        assert!(
            body["instance_model"].get(key).is_none(),
            "上游模型出参不得含参数键:{key}"
        );
    }
    assert!(body["instance_model"]["model_vendor"].is_string());

    // 启停仍可写(唯一可写位)
    let (status, body, _) = call(
        &state,
        "PATCH",
        &format!("/api/v1/admin/instance-models/{mid}"),
        &token,
        Some(json!({ "is_active": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["instance_model"]["is_active"], false);

    // 展示名/上下文携带 = 未知键(不落库、不回显)
    let (status, body, _) = call(
        &state,
        "PATCH",
        &format!("/api/v1/admin/instance-models/{mid}"),
        &token,
        Some(json!({ "display_name": "Renamed", "context_window": 128000 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body["instance_model"].get("display_name").is_none());

    // MENDELEVIUM_V1 D2(令⑨):批量改价 action 退役 —— 上游模型零可设价格。
    // 闭集外 action 显式 400(稳定码 invalid_instance_model_batch),零写。
    let (status, body, _) = call(
        &state,
        "POST",
        "/api/v1/admin/instance-models/batch",
        &token,
        Some(json!({ "action": "set_prices", "ids": [mid], "input_price": 2.5 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "invalid_instance_model_batch");
    let (_, body, _) = call(
        &state,
        "GET",
        &format!("/api/v1/admin/provider-instances/{instance_id}/models"),
        &token,
        None,
    )
    .await;
    let row = body["instance_models"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == mid)
        .unwrap()
        .clone();
    // NOBELIUM_V1 D3:上游零参数 —— 列表出参零价格键
    for key in ["input_price", "output_price", "cache_price"] {
        assert!(
            row.get(key).is_none(),
            "上游模型出参不得含价格键:{key} {row}"
        );
    }

    // 批量启停 + 读面回验
    let (status, body, _) = call(
        &state,
        "POST",
        "/api/v1/admin/instance-models/batch",
        &token,
        Some(json!({ "action": "set_active", "ids": [mid], "is_active": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["updated"], 1);

    // 批量闭集负控:空集 / 越限 / 未知动作
    let (status, ..) = call(
        &state,
        "POST",
        "/api/v1/admin/instance-models/batch",
        &token,
        Some(json!({ "action": "set_active", "ids": [], "is_active": true })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, body, _) = call(
        &state,
        "POST",
        "/api/v1/admin/instance-models/batch",
        &token,
        Some(json!({ "action": "set_active", "ids": (0..501).map(|i| format!("mdl_{i}")).collect::<Vec<String>>(), "is_active": true })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "invalid_instance_model_batch");
    let (status, ..) = call(
        &state,
        "POST",
        "/api/v1/admin/instance-models/batch",
        &token,
        Some(json!({ "action": "nope", "ids": [mid] })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // 清理不存在(单事务):本地有、上游无 ⇒ apply 删除;被上游目录含有的保留
    let (status, body, _) = call(
        &state,
        "POST",
        &format!("/api/v1/admin/provider-instances/{instance_id}/models"),
        &token,
        Some(json!({ "vendor_model_id": "local-only-x" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (status, body, _) = call(
        &state,
        "POST",
        &format!("/api/v1/admin/provider-instances/{instance_id}/catalog/cleanup"),
        &token,
        Some(json!({ "apply": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let stale = body["stale"].as_array().unwrap();
    assert!(stale.contains(&json!("local-only-x")));
    // 业主令 2026-12-11 第二批：stale 全删（含被路由引用者）。
    assert_eq!(
        body["deleted"].as_i64().unwrap(),
        stale.len() as i64,
        "{body}"
    );
    assert!(body["deleted"].as_i64().unwrap() >= 1);
}

// ── CALIFORNIUM_V1 D2(CF-06):admin 凭证面 —— 代提交 / 验证 / 轮换 / 指标 ──
#[tokio::test]
async fn californium_credential_admin_validate_rotate_and_platform_create() {
    let (state, pool, _dir, mock, _admin_id, token) = setup().await;
    let (instance_id, _row_id, _channel_id) = create_instance(&state, &token, &mock.base_url).await;

    // 管理员代提交凭据(UNQUADUNIUM_V1 令⑭:归属 = 操作管理员,无平台所有权形态)
    let (status, body, _) = call(
        &state,
        "POST",
        &format!("/api/v1/admin/provider-instances/{instance_id}/credentials"),
        &token,
        Some(json!({ "label": "platform", "api_key": "sk-test-1" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let cred_id = body["provider_credential"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(body["provider_credential"]["auth_method"], "api_key");

    // admin validate(无归属限制;通过后 validated_at 落值)
    let (status, body, _) = call(
        &state,
        "POST",
        &format!("/api/v1/admin/provider-credentials/{cred_id}/validate"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["valid"], true);
    // validated_at 序列化形态随 TimeStamp 轨道(i64 epoch);此处判在位即可
    assert!(!body["validated_at"].is_null());

    // 轮换:validated_at 清零(fail-closed:旧验证对新密钥失效)+ 改名并轨
    let (status, body, _) = call(
        &state,
        "PATCH",
        &format!("/api/v1/admin/provider-credentials/{cred_id}"),
        &token,
        Some(json!({ "secret": "sk-test-2", "label": "rotated" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["provider_credential"]["label"], "rotated");
    assert!(body["provider_credential"]["validated_at"].is_null());

    // 轮换后重验 → 恢复 validated_at
    let (status, ..) = call(
        &state,
        "POST",
        &format!("/api/v1/admin/provider-credentials/{cred_id}/validate"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // admin 指标(复用既有引擎)
    let (status, body, _) = call(
        &state,
        "GET",
        &format!("/api/v1/admin/provider-credentials/{cred_id}/metrics"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["credential_id"], cred_id);

    // 负控:未知凭据 404 / 空 PATCH 400
    let (status, ..) = call(
        &state,
        "POST",
        "/api/v1/admin/provider-credentials/999999/validate",
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, ..) = call(
        &state,
        "PATCH",
        &format!("/api/v1/admin/provider-credentials/{cred_id}"),
        &token,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // 业主令 2026-12-11 第二批：管理端单条凭证 DELETE。
    let (status, body, _) = call(
        &state,
        "DELETE",
        &format!("/api/v1/admin/provider-credentials/{cred_id}"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["deleted"], true);
    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM provider_credentials WHERE credential_uid = ?")
            .bind(&cred_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(count, 0, "单条删除必须级联清归属行");
}

// ── CALIFORNIUM_V1 D3(令③ / CF-10):创建即种子化(内置清单 = 数据,非获取路径)──
// 无内置快照的驱动创建实例时不得种子化任何模型。
#[tokio::test]
async fn nobelium_instance_creation_does_not_seed_without_snapshot() {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let cfg = test_config(&pool_path(&dir));
    // custom 驱动 = 用户自带上游,零内置(如实空集)
    let state = build_state(pool.clone(), cfg, mock.base_url.clone()).await;
    let admin = users::register_auto(&pool, "californium-admin", Some("californium@x.com"), "h")
        .await
        .unwrap();
    let token = access_token(&state, &admin.id);
    let (status, body, _) = call(
        &state,
        "POST",
        "/api/v1/admin/provider-instances",
        &token,
        Some(json!({
            "display_name": "Custom None",
            "driver_name": "custom",
            "base_url": &mock.base_url,
            "protocols": ["openai-completions"],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    // 信封律(TY-03):恰一顶层键;种子计数由 DTO model_count 承载
    assert_eq!(body.as_object().unwrap().len(), 1);
    assert_eq!(body["provider_instance"]["model_count"], 0);
    let instance_id = body["provider_instance"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let (_, body, _) = call(
        &state,
        "GET",
        &format!("/api/v1/admin/provider-instances/{instance_id}/models"),
        &token,
        None,
    )
    .await;
    let rows = body["instance_models"].as_array().unwrap();
    assert!(rows.is_empty(), "创建后模型集必须为空,等目录获取");
}

// ── CALIFORNIUM_V1 D7(CF-18①):base_url 列退役 + config CHECK + 读面派生 ──
#[tokio::test]
async fn californium_base_url_column_retired_and_derived_read() {
    let (state, pool, _dir, mock, _admin_id, token) = setup().await;
    // schema 退役面:列不在、CHECK(json_valid) 在
    let has_base_url: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM pragma_table_info('provider_instances') WHERE name = 'base_url'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(has_base_url, 0, "base_url 列应已随迁移 126 退役");
    let has_check: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM pragma_table_info('provider_instances') \
         WHERE name = 'config' AND \"notnull\" = 0", // 形状占位;CHECK 面用负控实证
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let _ = has_check; // 列面探针;CHECK 用下方负控实证
    let check_violation = sqlx::query(
        "INSERT INTO provider_instances \
         (slug, display_name, driver_name, channel_id, protocols, config, created_at, updated_at) \
         VALUES ('cf-check-probe', 'x', 'custom', 999999, '[]', 'not-json', 0, 0)",
    )
    .execute(&pool)
    .await;
    assert!(
        check_violation.is_err(),
        "config CHECK(json_valid) 应拒绝非法 JSON"
    );

    // 读面派生:创建(接入点首启用行)→ DTO base_url = 该行(派生,wire 兼容)
    let (instance_id, _row_id, _channel_id) = create_instance(&state, &token, &mock.base_url).await;
    let (_, body, _) = call(
        &state,
        "GET",
        &format!("/api/v1/admin/provider-instances/{instance_id}"),
        &token,
        None,
    )
    .await;
    assert_eq!(body["provider_instance"]["base_url"], mock.base_url);
    // 接入点整表替换后派生随动(双写退役后零漂移面)
    let (status, body, _) = call(
        &state,
        "PATCH",
        &format!("/api/v1/admin/provider-instances/{instance_id}"),
        &token,
        Some(json!({
            "endpoints": [
                { "base_url": "https://swapped.example/v1", "is_active": true }
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["provider_instance"]["base_url"],
        "https://swapped.example/v1"
    );
}

// ── 业主令 2026-12-11 第二批：实例面停用最后可服务腿自由 ──
#[tokio::test]
async fn instance_model_last_leg_disable_is_free() {
    let (state, _pool, _dir, mock, _admin_id, token) = setup().await;
    let (instance_id, _row_id, _channel_id) = create_instance(&state, &token, &mock.base_url).await;
    let (status, body, _) = call(
        &state,
        "POST",
        &format!("/api/v1/admin/provider-instances/{instance_id}/models"),
        &token,
        Some(json!({ "vendor_model_id": "guard-a" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let pm_id = body["instance_model"]["id"].as_str().unwrap().to_string();

    let (status, body, _) = call(
        &state,
        "POST",
        "/api/v1/admin/virtual-models",
        &token,
        Some(json!({ "name": "guard-vm", "input_price": 1.0 })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let vm_id = body["virtual_model"]["id"].as_i64().unwrap();
    let (status, body, _) = call(
        &state,
        "POST",
        &format!("/api/v1/admin/virtual-models/{vm_id}/routes"),
        &token,
        Some(json!({ "physical_model_uid": pm_id })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");

    // 单实体 PATCH：唯一腿停用直接 200
    let (status, body, _) = call(
        &state,
        "PATCH",
        &format!("/api/v1/admin/instance-models/{pm_id}"),
        &token,
        Some(json!({ "is_active": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // 批量先启用再停用：均如实生效，无 skipped_last_leg
    let (status, body, _) = call(
        &state,
        "POST",
        "/api/v1/admin/instance-models/batch",
        &token,
        Some(json!({ "action": "set_active", "ids": [pm_id], "is_active": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["updated"], 1, "{body}");
    let (status, body, _) = call(
        &state,
        "POST",
        "/api/v1/admin/instance-models/batch",
        &token,
        Some(json!({ "action": "set_active", "ids": [pm_id], "is_active": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["updated"], 1, "{body}");
    assert!(body.get("skipped_last_leg").is_none(), "{body}");

    // 行已停用
    let (status, body, _) = call(
        &state,
        "GET",
        &format!("/api/v1/admin/instance-models?instance_uid={instance_id}"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let row = body["instance_models"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == pm_id)
        .cloned()
        .unwrap();
    assert_eq!(row["is_active"], false, "{body}");
}

// ── WO-111 G9-T2(令㉑) · WO-123 令④改判:用户实例目录可见性 ──
// 非开放实例对用户侧**完全不可见**(列表+单查+,含 admin 走用户页;管理面走
// /admin/provider-instances)。is_active 整停的**开放**实例如实列出(仅提交 404)。
#[tokio::test]
async fn user_instance_directory_respects_public_access_independently_of_activation() {
    let (state, pool, _dir, mock, _admin_id, token) = setup().await;
    let (instance_id, _row_id, _channel_id) = create_instance(&state, &token, &mock.base_url).await;
    let alice = users::register_auto(&pool, "copernicium-alice", Some("cp@x.com"), "h")
        .await
        .unwrap();
    let alice_token = access_token(&state, &alice.id);

    // 基线:默认实例(启用 + 接收)在用户目录。
    let (status, body, _) = call(
        &state,
        "GET",
        "/api/v1/provider-instances",
        &alice_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(
        body["provider_instances"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["id"] == instance_id),
        "{body}"
    );

    // 私有：用户目录与详情隐藏，提交拒绝；管理员仍可读。
    let (status, _, _) = call(
        &state,
        "PATCH",
        &format!("/api/v1/admin/provider-instances/{instance_id}"),
        &token,
        Some(json!({ "is_public": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, body, _) = call(
        &state,
        "GET",
        "/api/v1/provider-instances",
        &alice_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(!body["provider_instances"]
        .as_array()
        .unwrap()
        .iter()
        .any(|i| i["id"] == instance_id));
    let (status, _, _) = call(
        &state,
        "GET",
        &format!("/api/v1/provider-instances/{instance_id}"),
        &alice_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    // WO-123 令④改判:用户侧端点对一切登录用户(含 admin)严格 is_public 闸 ——
    // 私有实例单查恒 404;管理/排障走管理面目录(下方断言之)。
    let (status, _, _) = call(
        &state,
        "GET",
        &format!("/api/v1/provider-instances/{instance_id}"),
        &token,
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "私有实例对用户侧端点一律不可见(含 admin,令④)"
    );
    let (status, body, _) = call(
        &state,
        "GET",
        "/api/v1/admin/provider-instances",
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(
        body["provider_instances"]
            .as_array()
            .map(|rows| rows.iter().any(|i| i["id"] == instance_id))
            .unwrap_or(false),
        "管理面目录必须仍可见私有实例(管理/排障单源): {body}"
    );
    let (status, body) = submit(&state, &alice_token, &instance_id, "sk-cp-1", "cp-1", None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"]["code"], "instance_private");

    // 停收恢复。
    let (status, _, _) = call(
        &state,
        "PATCH",
        &format!("/api/v1/admin/provider-instances/{instance_id}"),
        &token,
        Some(json!({ "is_public": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // 整停:仍列出(is_active=false 如实),单查同形;提交仍被 is_active 闸拒
    // (停用 = 不可服务,404 credential_not_found)。
    let (status, _, _) = call(
        &state,
        "PATCH",
        &format!("/api/v1/admin/provider-instances/{instance_id}"),
        &token,
        Some(json!({ "is_active": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, body, _) = call(
        &state,
        "GET",
        "/api/v1/provider-instances",
        &alice_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let row = body["provider_instances"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == instance_id)
        .expect("整停实例必须仍在用户目录(如实呈现而非隐藏)");
    assert_eq!(row["is_active"], json!(false));
    assert_eq!(row["is_public"], json!(true));
    let (status, body, _) = call(
        &state,
        "GET",
        &format!("/api/v1/provider-instances/{instance_id}"),
        &alice_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["provider_instance"]["is_active"], json!(false));
    let (status, body) = submit(&state, &alice_token, &instance_id, "sk-cp-2", "cp-2", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");

    // 重启:目录恒可见(零变化),提交恢复。
    let (status, _, _) = call(
        &state,
        "PATCH",
        &format!("/api/v1/admin/provider-instances/{instance_id}"),
        &token,
        Some(json!({ "is_active": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = submit(&state, &alice_token, &instance_id, "sk-cp-3", "cp-3", None).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
}

/// WO-152 令⑤:实例业务 ID(slug)可改且真实落库 —— 更新契约键 = `slug`
/// (旧前端发 `id` 被 serde 静默丢弃 ⇒ 保存无声 no-op);`id` 仍作兼容别名。
#[tokio::test]
async fn instance_slug_rename_applies_and_conflicts() {
    let (state, pool, _dir, mock, _admin_id, token) = setup().await;
    let (uid, row_id, _channel_id) = create_instance(&state, &token, &mock.base_url).await;
    let patch = |body: Value| {
        let state = state.clone();
        let token = token.clone();
        let uid = uid.clone();
        async move {
            call(
                &state,
                "PATCH",
                &format!("/api/v1/admin/provider-instances/{uid}"),
                &token,
                Some(body),
            )
            .await
        }
    };

    // 契约键 `slug`(含大小写/空格归一)
    let (status, body, _) = patch(json!({ "slug": "Radon Renamed" })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["provider_instance"]["slug"], "radon-renamed", "{body}");
    let (pi_slug, channel_slug): (String, String) = sqlx::query_as(
        "SELECT pi.slug, c.slug FROM provider_instances pi \
         JOIN channels c ON c.id = pi.channel_id WHERE pi.id = ?",
    )
    .bind(row_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(pi_slug, "radon-renamed", "provider_instances.slug 必同写");
    assert_eq!(channel_slug, "radon-renamed", "channels.slug 必同写");

    // 兼容旧客户端:更新时以创建字段名 `id` 提交同样生效(serde alias)
    let (status, body, _) = patch(json!({ "id": "legacy-alias" })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["provider_instance"]["slug"], "legacy-alias", "{body}");

    // 旧 URL(instance_uid)不受 slug 变更影响
    let (status, body, _) = call(
        &state,
        "GET",
        &format!("/api/v1/admin/provider-instances/{uid}"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["provider_instance"]["slug"], "legacy-alias");

    // 占用他人 slug ⇒ 409 instance_id_conflict(改名不静默覆盖)
    let (uid2, _row2, _ch2) = create_instance(&state, &token, &mock.base_url).await;
    let other_slug: String =
        sqlx::query_scalar("SELECT slug FROM provider_instances WHERE instance_uid = ?")
            .bind(&uid2)
            .fetch_one(&pool)
            .await
            .unwrap();
    let (status, body, _) = patch(json!({ "slug": other_slug })).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], "instance_id_conflict");
}

/// 2026-12-12 / GitHub issue #15:凭据校验链必须应用实例自定义 UA，不能只让
/// 调用链生效。mock `/models` 记录出站 UA，提交凭据后断言 UA 已到达。
#[tokio::test]
async fn credential_validation_applies_instance_custom_user_agent() {
    let (state, _pool, _dir, mock, _admin, token) = setup().await;
    let (status, body, _) = call(
        &state,
        "POST",
        "/api/v1/admin/provider-instances",
        &token,
        Some(json!({
            "display_name": "UA Instance",
            "driver_name": "custom",
            "base_url": mock.base_url,
            "protocols": ["openai-completions"],
            "user_agent_strategy": "custom",
            "user_agent": "hermes-test-client/1.0"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let instance_id = body["provider_instance"]["id"]
        .as_str()
        .expect("instance uid")
        .to_string();

    let (status, body, _) = call(
        &state,
        "POST",
        &format!("/api/v1/admin/provider-instances/{instance_id}/credentials"),
        &token,
        Some(json!({ "label": "ua", "api_key": "sk-ua" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let ua = mock.last_user_agent.lock().unwrap().clone();
    assert_eq!(
        ua.as_deref(),
        Some("hermes-test-client/1.0"),
        "credential validation must use the instance custom UA (issue #15)"
    );
}

/// 2026-12-12 业主令⑦:管理端凭证按提交者筛选支持用户名 / 邮箱 / UUID，
/// 与用户管理搜索同语义；未知标识 = 空集，不退化为不筛选。
#[tokio::test]
async fn admin_credential_submitter_filter_accepts_username_email_and_uuid() {
    let (state, pool, _dir, mock, _admin, token) = setup().await;
    let (instance_id, _row, _channel) = create_instance(&state, &token, &mock.base_url).await;
    // 以 Bob 身份提交：submitter_user_id 是提交时定型的不可变事实。
    let bob = users::register_auto(&pool, "bob-filter", Some("bob-filter@example.com"), "h")
        .await
        .unwrap();
    let bob_token = access_token(&state, &bob.id);
    let (status, body, _) = call(
        &state,
        "POST",
        &format!("/api/v1/provider-instances/{instance_id}/credentials"),
        &bob_token,
        Some(json!({ "label": "filter-me", "api_key": "sk-filter" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");

    for raw in ["bob-filter", "bob-filter@example.com", bob.id.as_str()] {
        let (status, body, _) = call(
            &state,
            "GET",
            &format!("/api/v1/admin/provider-credentials?submitter={raw}"),
            &token,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["total"], 1, "submitter={raw}: {body}");
        assert_eq!(body["provider_credentials"][0]["submitter_user_id"], bob.id);
    }

    let (status, body, _) = call(
        &state,
        "GET",
        "/api/v1/admin/provider-credentials?submitter=no-such-user",
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["total"], 0);
}
