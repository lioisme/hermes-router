//! COPERNICIUM S05/G6:容量配置闭集、跨映射并发闸与凭证冷却的受控集成测试。

mod common;

use axum::body::Body;
use axum::http::{HeaderMap, Request, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use common::*;
use hermes_router_gateway::{build_app, db, AppState};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Notify;
use tower::ServiceExt;

const CAPACITY_KEYS: [&str; 3] = [
    "max_concurrency",
    "max_concurrency_per_credential",
    "credential_cooldown_secs",
];
const MAX_SAFE_INTEGER: u64 = 9_007_199_254_740_991;
const WAIT: Duration = Duration::from_secs(10);

async fn call(
    state: &AppState,
    method: &str,
    uri: &str,
    token: &str,
    body: Option<Value>,
) -> (StatusCode, Value, HeaderMap) {
    let mut request = Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", format!("Bearer {token}"))
        .header("user-agent", "copernicium-capacity-test/1");
    let body = match body {
        Some(body) => {
            request = request.header("content-type", "application/json");
            Body::from(body.to_string())
        }
        None => Body::empty(),
    };
    tokio::time::timeout(WAIT, async {
        let response = build_app(state.clone())
            .oneshot(request.body(body).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&bytes).unwrap(), headers)
    })
    .await
    .unwrap_or_else(|error| {
        panic!("controlled {method} {uri} must finish within {WAIT:?}: {error}")
    })
}

async fn chat(state: &AppState, token: &str) -> (StatusCode, Value, HeaderMap) {
    call(
        state,
        "POST",
        "/v1/chat/completions",
        token,
        Some(json!({"model": "my-gpt", "messages": [{"role": "user", "content": "hi"}]})),
    )
    .await
}

async fn patch_config(state: &AppState, token: &str, uid: &str, config: Value) {
    let (status, body, _) = call(
        state,
        "PATCH",
        &format!("/api/v1/admin/provider-instances/{uid}"),
        token,
        Some(json!({"config": config})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(unw(&body, "provider_instance")["config"], config);
}

#[tokio::test]
async fn capacity_config_post_patch_is_strict_atomic_and_preserves_website() {
    let (pool, dir) = setup_db().await;
    let state = build_state(pool.clone(), test_config(&pool_path(&dir)), String::new()).await;
    let admin = db::users::register_auto(&pool, "capacity-admin", None, "hash")
        .await
        .unwrap();
    let token = access_token(&state, &admin.id);
    let initial = json!({
        "website": "https://capacity.example/site",
        "max_concurrency": 3,
        "max_concurrency_per_credential": 1,
        "credential_cooldown_secs": 2
    });
    let create = json!({
        "display_name": "Capacity instance",
        "id": "capacity-config",
        "driver_name": "custom",
        "protocols": ["openai-completions"],
        "endpoints": [{"base_url": "https://capacity.example/v1"}],
        "config": initial
    });
    let (status, body, _) = call(
        &state,
        "POST",
        "/api/v1/admin/provider-instances",
        &token,
        Some(create.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let row = unw(&body, "provider_instance");
    assert_eq!(row["config"], initial);
    let uid = row["id"].as_str().unwrap();
    let uri = format!("/api/v1/admin/provider-instances/{uid}");
    let channel_id: i64 =
        sqlx::query_scalar("SELECT channel_id FROM provider_instances WHERE instance_uid = ?")
            .bind(uid)
            .fetch_one(&pool)
            .await
            .unwrap();
    let before_channel: (String, String, i64) =
        sqlx::query_as("SELECT slug, protocols, is_active FROM channels WHERE id = ?")
            .bind(channel_id)
            .fetch_one(&pool)
            .await
            .unwrap();

    for key in CAPACITY_KEYS {
        for invalid in [
            json!(-1),
            json!(0.5),
            json!("1"),
            Value::Null,
            json!(true),
            json!(MAX_SAFE_INTEGER + 1),
            json!(u64::MAX),
            json!([]),
            json!({}),
        ] {
            let mut config = initial.clone();
            config[key] = invalid.clone();
            let mut rejected_create = create.clone();
            rejected_create["id"] = json!("capacity-rejected");
            rejected_create["config"] = config.clone();
            let (status, error, _) = call(
                &state,
                "POST",
                "/api/v1/admin/provider-instances",
                &token,
                Some(rejected_create),
            )
            .await;
            assert_eq!(
                status,
                StatusCode::BAD_REQUEST,
                "POST {key}={invalid}: {error}"
            );
            assert_eq!(error["error"]["code"], "invalid_instance_config");
            let counts: (i64, i64, i64) = sqlx::query_as(
                "SELECT (SELECT COUNT(*) FROM provider_instances), \
                 (SELECT COUNT(*) FROM channels), (SELECT COUNT(*) FROM channel_endpoints)",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(
                counts,
                (1, 1, 1),
                "rejected create must leave no orphan rows"
            );

            let (status, error, _) = call(
                &state,
                "PATCH",
                &uri,
                &token,
                Some(json!({
                    "display_name": "must-not-write", "is_active": false,
                    "is_public": false, "protocols": ["anthropic-messages"],
                    "endpoints": [{"base_url": "https://changed.example/v1"}],
                    "config": config
                })),
            )
            .await;
            assert_eq!(
                status,
                StatusCode::BAD_REQUEST,
                "PATCH {key}={invalid}: {error}"
            );
            assert_eq!(error["error"]["code"], "invalid_instance_config");
            let (status, detail, _) = call(&state, "GET", &uri, &token, None).await;
            assert_eq!(status, StatusCode::OK, "{detail}");
            let mut after = unw(&detail, "provider_instance");
            let mut before = row.clone();
            let observed_before = before["capacity"]["observed_at"].as_i64().unwrap();
            let observed_after = after["capacity"]["observed_at"].as_i64().unwrap();
            assert!(
                observed_after >= observed_before,
                "read observation time cannot go backwards"
            );
            assert!(
                observed_after <= db::now_epoch().epoch(),
                "observation time cannot be in the future"
            );
            before["capacity"]
                .as_object_mut()
                .unwrap()
                .remove("observed_at");
            after["capacity"]
                .as_object_mut()
                .unwrap()
                .remove("observed_at");
            assert_eq!(
                after, before,
                "invalid PATCH must change no persistent or capacity field"
            );
            let after_channel: (String, String, i64) =
                sqlx::query_as("SELECT slug, protocols, is_active FROM channels WHERE id = ?")
                    .bind(channel_id)
                    .fetch_one(&pool)
                    .await
                    .unwrap();
            assert_eq!(
                after_channel, before_channel,
                "execution mirror must stay unchanged"
            );
        }
    }
    for value in [0, MAX_SAFE_INTEGER] {
        let config = json!({
            "website": initial["website"], "max_concurrency": value,
            "max_concurrency_per_credential": value, "credential_cooldown_secs": value
        });
        patch_config(&state, &token, uid, config.clone()).await;
        let mut accepted_create = create.clone();
        accepted_create["id"] = json!(format!("capacity-valid-{value}"));
        accepted_create["config"] = config.clone();
        let (status, body, _) = call(
            &state,
            "POST",
            "/api/v1/admin/provider-instances",
            &token,
            Some(accepted_create),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        assert_eq!(unw(&body, "provider_instance")["config"], config);
    }
    // JSON 没有 undefined;前端清空删键后提交的整份 config 正是此形态。
    patch_config(&state, &token, uid, json!({"website": initial["website"]})).await;
}

async fn controlled_models(headers: HeaderMap) -> Json<Value> {
    assert!(
        headers.get("authorization").is_some(),
        "catalog validation must carry the credential"
    );
    Json(json!({
        "object": "list",
        "data": [
            {"id": "gpt-4o-0", "object": "model", "owned_by": "controlled"},
            {"id": "gpt-4o-1", "object": "model", "owned_by": "controlled"}
        ]
    }))
}

struct ControlledUpstream {
    base_url: String,
    hits: Arc<AtomicUsize>,
    entered: Arc<Notify>,
    release: Arc<Notify>,
    keys: Arc<std::sync::Mutex<Vec<String>>>,
    task: tokio::task::JoinHandle<()>,
}

impl ControlledUpstream {
    async fn spawn(hold_first: usize, fail_first: bool) -> Self {
        let hits = Arc::new(AtomicUsize::new(0));
        let entered = Arc::new(Notify::new());
        let release = Arc::new(Notify::new());
        let keys = Arc::new(std::sync::Mutex::new(Vec::new()));
        let app = Router::new().route("/{*path}", post({
            let hits = hits.clone();
            let entered = entered.clone();
            let release = release.clone();
            let keys = keys.clone();
            move |headers: HeaderMap, Json(body): Json<Value>| {
                let hits = hits.clone();
                let entered = entered.clone();
                let release = release.clone();
                let keys = keys.clone();
                async move {
                    // 先注册唤醒再报告占槽,notify_waiters 不会在 await 前丢通知。
                    let mut released = Box::pin(release.clone().notified_owned());
                    released.as_mut().enable();
                    keys.lock().unwrap().push(
                        headers.get("authorization").unwrap().to_str().unwrap().to_string(),
                    );
                    let hit = hits.fetch_add(1, Ordering::SeqCst) + 1;
                    entered.notify_one();
                    if body["stream"] == true {
                        let head = format!("data: {}\n\n", json!({
                            "id": "chatcmpl-capacity", "object": "chat.completion.chunk", "created": 1,
                            "model": body["model"],
                            "choices": [{"index": 0, "delta": {"content": "controlled first frame"}, "finish_reason": null}]
                        }));
                        let tail = format!("data: {}\n\ndata: [DONE]\n\n", json!({
                            "id": "chatcmpl-capacity", "object": "chat.completion.chunk", "created": 1,
                            "model": body["model"], "choices": [],
                            "usage": {"prompt_tokens": 10, "completion_tokens": 8, "total_tokens": 18}
                        }));
                        let stream = async_stream::stream! {
                            yield Ok::<_, std::io::Error>(bytes::Bytes::from(head));
                            released.await;
                            yield Ok(bytes::Bytes::from(tail));
                        };
                        return (
                            [(axum::http::header::CONTENT_TYPE, "text/event-stream")],
                            Body::from_stream(stream),
                        ).into_response();
                    }
                    if hit <= hold_first {
                        released.await;
                    }
                    if fail_first && hit == 1 {
                        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({
                            "error": {"message": "controlled upstream server failure", "type": "server_error"}
                        }))).into_response();
                    }
                    if body.get("input").is_some() && body.get("messages").is_none() {
                        return Json(json!({
                            "object": "list", "model": body["model"],
                            "data": [{"object": "embedding", "index": 0, "embedding": [0.1, 0.2]}],
                            "usage": {"prompt_tokens": 7, "total_tokens": 7}
                        })).into_response();
                    }
                    if body.get("prompt").is_some() {
                        return Json(json!({
                            "created": 1, "data": [{"url": "https://controlled.example/image.png"}],
                            "usage": {"prompt_tokens": 4, "completion_tokens": 0, "total_tokens": 4}
                        })).into_response();
                    }
                    (StatusCode::OK, Json(json!({
                        "id": "chatcmpl-capacity", "object": "chat.completion", "created": 1,
                        "model": body["model"],
                        "choices": [{"index": 0, "message": {"role": "assistant", "content": "ok"}, "finish_reason": "stop"}],
                        "usage": {"prompt_tokens": 10, "completion_tokens": 8, "total_tokens": 18}
                    }))).into_response()
                }
            }
        }))
        // custom.validate 真走 GET 目录;目录命中不占推理槽或污染推理 hits。
        .route("/models", get(controlled_models))
        .route("/v1/models", get(controlled_models));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self {
            base_url,
            hits,
            entered,
            release,
            keys,
            task,
        }
    }

    async fn wait_hits(&self, expected: usize) {
        tokio::time::timeout(WAIT, async {
            loop {
                let entered = self.entered.notified();
                tokio::pin!(entered);
                entered.as_mut().enable();
                if self.hits.load(Ordering::SeqCst) >= expected {
                    return;
                }
                entered.await;
            }
        })
        .await
        .expect("upstream must explicitly signal that the request occupies its slot");
        assert_eq!(self.hits.load(Ordering::SeqCst), expected);
    }
}

impl Drop for ControlledUpstream {
    fn drop(&mut self) {
        self.release.notify_waiters();
        self.task.abort();
    }
}

struct RuntimeFixture {
    state: AppState,
    token: String,
    uid: String,
    user_id: String,
    model_id: i64,
    _dir: tempfile::TempDir,
}

async fn queue_settings(fixture: &RuntimeFixture, wait_ms: i64, max_waiters: i64) {
    let pool = &fixture.state.business.pool;
    for (key, value) in [
        (db::settings::KEY_CAPACITY_QUEUE_WAIT_MS, wait_ms),
        (db::settings::KEY_CAPACITY_QUEUE_MAX_WAITERS, max_waiters),
    ] {
        db::settings::set(pool, key, &value.to_string())
            .await
            .unwrap();
    }
    fixture.state.platform.reload_gateway_settings().await;
    let snapshot = fixture.state.business.gateway_settings.load();
    assert_eq!(snapshot.capacity_queue_wait_ms, wait_ms);
    assert_eq!(snapshot.capacity_queue_max_waiters, max_waiters);
}

async fn runtime_fixture(
    mock: &ControlledUpstream,
    config: Value,
    credentials: usize,
) -> RuntimeFixture {
    let (pool, dir) = setup_db().await;
    // 两个模型映射到同一实例,容量必须跨映射聚合,不能按 route_id 漏闸。
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 2).await;
    let state = build_state(
        pool.clone(),
        test_config(&pool_path(&dir)),
        mock.base_url.clone(),
    )
    .await;
    // 存量拒绝用例显式关闭排队；AppState 初始为 fallback，写库后必须装载快照。
    db::settings::set(&pool, db::settings::KEY_CAPACITY_QUEUE_WAIT_MS, "0")
        .await
        .unwrap();
    state.platform.reload_gateway_settings().await;
    assert_eq!(
        state
            .business
            .gateway_settings
            .load()
            .capacity_queue_wait_ms,
        0
    );
    let token = access_token(&state, &seed.user_id);
    let uid: String =
        sqlx::query_scalar("SELECT instance_uid FROM provider_instances WHERE channel_id = ?")
            .bind(seed.channel_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    patch_config(&state, &token, &uid, config).await;
    // 按次收费不是0价负控:真正出站失败可收费,平台闸拒绝必须0。
    let (status, body, _) = call(
        &state,
        "PATCH",
        &format!("/api/v1/admin/virtual-models/{}", seed.virtual_model_id),
        &token,
        Some(json!({"pricing_mode": "per_request", "price_per_request": 1.25})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let pricing = unw(&body, "virtual_model");
    assert_eq!(pricing["pricing_mode"], "per_request");
    assert_eq!(pricing["sale_price_per_request"], 1.25);
    for index in 0..credentials {
        let (status, body, _) = call(
            &state, "POST", &format!("/api/v1/admin/provider-instances/{uid}/credentials"), &token,
            Some(json!({"label": format!("controlled-{index}"), "api_key": format!("sk-controlled-{index}")})),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        // UNQUADUNIUM_V1 令⑭:管理员代提交的凭据归属管理员,不再有 is_platform 标记
        assert_eq!(unw(&body, "provider_credential")["auth_method"], "api_key");
    }
    RuntimeFixture {
        state,
        token,
        uid,
        user_id: seed.user_id,
        model_id: seed.virtual_model_id,
        _dir: dir,
    }
}

fn start_chat(fixture: &RuntimeFixture) -> tokio::task::JoinHandle<(StatusCode, Value, HeaderMap)> {
    let state = fixture.state.clone();
    let token = fixture.token.clone();
    tokio::spawn(async move { chat(&state, &token).await })
}

async fn assert_platform_rejection_is_free(fixture: &RuntimeFixture, code: &str) {
    fixture.state.business.reporter.flush().await.unwrap();
    let rows: Vec<(i64, i64, String, Option<i64>)> = sqlx::query_as(
        "SELECT quote_micros, list_micros, billing_mode, upstream_status FROM call_logs \
         WHERE user_id = ? AND record_type = 'consumption' AND error_code = ?",
    )
    .bind(&fixture.user_id)
    .bind(code)
    .fetch_all(&fixture.state.business.pool)
    .await
    .unwrap();
    assert!(
        !rows.is_empty(),
        "platform rejection must land a consumption record: {code}"
    );
    for row in rows {
        assert_eq!(
            row,
            (0, 0, "per_request".into(), None),
            "D04: rejected-before-egress is free"
        );
    }
}

#[tokio::test]
async fn four_credentials_of_five_queue_the_twenty_first_request_until_release() {
    let mock = ControlledUpstream::spawn(20, false).await;
    let fixture = runtime_fixture(&mock, json!({"max_concurrency_per_credential": 5}), 4).await;
    queue_settings(&fixture, 5_000, 1).await;
    assert_eq!(
        db::route_targets::model_capacity_limit(&fixture.state.business.pool, fixture.model_id)
            .await
            .unwrap(),
        20,
        "two mappings of one instance must not double its four credential slots"
    );
    let mut requests = Vec::new();
    for expected in 1..=20 {
        requests.push(start_chat(&fixture));
        mock.wait_hits(expected).await;
    }
    assert_eq!(instance_capacity(&fixture).await["inflight"], 20);
    {
        let keys = mock.keys.lock().unwrap();
        for index in 0..4 {
            assert_eq!(
                keys.iter()
                    .filter(|key| **key == format!("Bearer sk-controlled-{index}"))
                    .count(),
                5,
                "each credential must fill exactly five slots"
            );
        }
    }
    let mut queued = start_chat(&fixture);
    assert!(
        tokio::time::timeout(Duration::from_millis(100), &mut queued)
            .await
            .is_err(),
        "the twenty-first request must wait rather than immediately return 503"
    );
    assert_eq!(mock.hits.load(Ordering::SeqCst), 20);
    assert_eq!(instance_capacity(&fixture).await["inflight"], 20);
    mock.release.notify_waiters();
    requests.push(queued);
    for request in requests {
        let (status, body, _) = request.await.unwrap();
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    assert_eq!(mock.hits.load(Ordering::SeqCst), 21);
    assert_eq!(instance_capacity(&fixture).await["inflight"], 0);
}

#[tokio::test]
async fn cancelling_a_queued_request_frees_its_queue_position_without_leaking_permits() {
    let mock = ControlledUpstream::spawn(1, false).await;
    let fixture = runtime_fixture(
        &mock,
        json!({"max_concurrency": 1, "max_concurrency_per_credential": 1}),
        1,
    )
    .await;
    queue_settings(&fixture, 5_000, 1).await;
    let first = start_chat(&fixture);
    mock.wait_hits(1).await;
    let mut cancelled = start_chat(&fixture);
    assert!(
        tokio::time::timeout(Duration::from_millis(100), &mut cancelled)
            .await
            .is_err()
    );
    assert_eq!(mock.hits.load(Ordering::SeqCst), 1);
    cancelled.abort();
    assert!(cancelled.await.unwrap_err().is_cancelled());
    assert_eq!(instance_capacity(&fixture).await["inflight"], 1);

    // 队列只有一位；取消留下幽灵 waiter 时，替补请求会立即 QueueFull。
    let mut replacement = start_chat(&fixture);
    assert!(
        tokio::time::timeout(Duration::from_millis(100), &mut replacement)
            .await
            .is_err()
    );
    assert_eq!(mock.hits.load(Ordering::SeqCst), 1);
    mock.release.notify_waiters();
    for request in [first, replacement] {
        let (status, body, _) = request.await.unwrap();
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    assert_eq!(instance_capacity(&fixture).await["inflight"], 0);
    let (status, body, _) = chat(&fixture.state, &fixture.token).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(mock.hits.load(Ordering::SeqCst), 3);
    assert_eq!(instance_capacity(&fixture).await["inflight"], 0);
}

#[tokio::test]
async fn another_models_sse_drop_wakes_shared_instance_wait_without_spending_rematch_budget() {
    let mock = ControlledUpstream::spawn(0, false).await;
    let fixture = runtime_fixture(
        &mock,
        json!({"max_concurrency": 1, "max_concurrency_per_credential": 1}),
        1,
    )
    .await;
    let pool = &fixture.state.business.pool;
    let other =
        db::virtual_models::create(pool, "shared-capacity", "virtual", 0, 0, 0, "normal", true)
            .await
            .unwrap();
    for route in db::virtual_models::list_routes(pool, fixture.model_id)
        .await
        .unwrap()
    {
        db::virtual_models::create_route(pool, other.id, route.physical_model_id, 100, 0, true)
            .await
            .unwrap();
    }
    db::settings::set(pool, db::settings::KEY_REMATCH_MAX_ATTEMPTS, "1")
        .await
        .unwrap();
    queue_settings(&fixture, 5_000, 1).await;
    assert_eq!(
        fixture
            .state
            .business
            .gateway_settings
            .load()
            .rematch_max_attempts,
        1
    );
    let stream = stream_response(&fixture).await;
    assert_eq!(stream.status(), StatusCode::OK);
    mock.wait_hits(1).await;
    let state = fixture.state.clone();
    let token = fixture.token.clone();
    let mut queued = tokio::spawn(async move {
        call(
            &state,
            "POST",
            "/v1/chat/completions",
            &token,
            Some(json!({"model": "shared-capacity", "messages": [{"role": "user", "content": "hi"}]})),
        )
        .await
    });
    assert!(
        tokio::time::timeout(Duration::from_millis(100), &mut queued)
            .await
            .is_err()
    );
    assert_eq!(mock.hits.load(Ordering::SeqCst), 1);
    assert_eq!(instance_capacity(&fixture).await["inflight"], 1);
    drop(stream);
    let (status, body, _) = queued.await.unwrap();
    assert_eq!(
        status,
        StatusCode::OK,
        "capacity waits cannot consume the sole egress attempt: {body}"
    );
    assert_eq!(mock.hits.load(Ordering::SeqCst), 2);
    assert_eq!(instance_capacity(&fixture).await["inflight"], 0);
    assert_eq!(chat(&fixture.state, &fixture.token).await.0, StatusCode::OK);
    assert_eq!(mock.hits.load(Ordering::SeqCst), 3);
}

#[tokio::test]
async fn credential_limit_rejects_without_egress_or_d04_fee_and_release_restores_service() {
    let mock = ControlledUpstream::spawn(1, false).await;
    let fixture = runtime_fixture(&mock, json!({"max_concurrency_per_credential": 1}), 1).await;
    let first = start_chat(&fixture);
    mock.wait_hits(1).await;
    let balance = db::wallet::balance(&fixture.state.business.pool, &fixture.user_id)
        .await
        .unwrap();
    let (status, error, _) = chat(&fixture.state, &fixture.token).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{error}");
    assert_eq!(error["error"]["code"], "provider_capacity_exhausted");
    assert_eq!(
        mock.hits.load(Ordering::SeqCst),
        1,
        "second request must not reach upstream"
    );
    assert_platform_rejection_is_free(&fixture, "provider_capacity_exhausted").await;
    assert_eq!(
        db::wallet::balance(&fixture.state.business.pool, &fixture.user_id)
            .await
            .unwrap(),
        balance
    );
    mock.release.notify_waiters();
    assert_eq!(first.await.unwrap().0, StatusCode::OK);
    assert_eq!(chat(&fixture.state, &fixture.token).await.0, StatusCode::OK);
    assert_eq!(
        mock.hits.load(Ordering::SeqCst),
        2,
        "released credential can be selected again"
    );
}

#[tokio::test]
async fn instance_limit_is_shared_by_two_credentials_and_multiple_model_routes() {
    let mock = ControlledUpstream::spawn(2, false).await;
    let fixture = runtime_fixture(
        &mock,
        json!({"max_concurrency": 2, "max_concurrency_per_credential": 2}),
        2,
    )
    .await;
    let first = start_chat(&fixture);
    mock.wait_hits(1).await;
    let second = start_chat(&fixture);
    mock.wait_hits(2).await;
    let keys = mock.keys.lock().unwrap().clone();
    assert_eq!(keys.len(), 2);
    assert_ne!(
        keys[0], keys[1],
        "two occupied slots must belong to distinct credentials"
    );
    let (status, error, _) = chat(&fixture.state, &fixture.token).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{error}");
    assert_eq!(error["error"]["code"], "provider_capacity_exhausted");
    assert_eq!(
        mock.hits.load(Ordering::SeqCst),
        2,
        "instance total gate must precede all routes/keys"
    );
    assert_platform_rejection_is_free(&fixture, "provider_capacity_exhausted").await;
    mock.release.notify_waiters();
    assert_eq!(first.await.unwrap().0, StatusCode::OK);
    assert_eq!(second.await.unwrap().0, StatusCode::OK);
    assert_eq!(chat(&fixture.state, &fixture.token).await.0, StatusCode::OK);
    assert_eq!(mock.hits.load(Ordering::SeqCst), 3);
}

async fn stream_response(fixture: &RuntimeFixture) -> axum::response::Response {
    let request = Request::builder()
        .method("POST")
        .uri("/v1/chat/completions")
        .header("authorization", format!("Bearer {}", fixture.token))
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "model": "my-gpt", "stream": true,
                "messages": [{"role": "user", "content": "hi"}]
            })
            .to_string(),
        ))
        .unwrap();
    tokio::time::timeout(WAIT, build_app(fixture.state.clone()).oneshot(request))
        .await
        .expect("controlled stream must deliver its response head")
        .unwrap()
}

async fn instance_capacity(fixture: &RuntimeFixture) -> Value {
    let (status, body, _) = call(
        &fixture.state,
        "GET",
        &format!("/api/v1/admin/provider-instances/{}", fixture.uid),
        &fixture.token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["provider_instance"]["capacity"].clone()
}

#[tokio::test]
async fn sse_capacity_is_held_until_drop_after_first_frame_or_before_body_poll() {
    let mock = ControlledUpstream::spawn(0, false).await;
    let fixture = runtime_fixture(
        &mock,
        json!({"max_concurrency": 1, "max_concurrency_per_credential": 1}),
        1,
    )
    .await;
    for read_first_frame in [true, false] {
        let response = stream_response(&fixture).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers()["content-type"]
                .to_str()
                .unwrap()
                .split(';')
                .next()
                .unwrap()
                .trim(),
            "text/event-stream"
        );
        let mut body = response.into_body();
        if read_first_frame {
            let frame = tokio::time::timeout(WAIT, body.frame())
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            assert!(String::from_utf8_lossy(frame.data_ref().unwrap())
                .contains("controlled first frame"));
        }
        let occupied = instance_capacity(&fixture).await;
        assert_eq!(
            occupied["inflight"], 1,
            "SSE response body owns its permit even before first poll"
        );
        let hits = mock.hits.load(Ordering::SeqCst);
        let (status, error, _) = chat(&fixture.state, &fixture.token).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{error}");
        assert_eq!(error["error"]["code"], "provider_capacity_exhausted");
        assert_eq!(mock.hits.load(Ordering::SeqCst), hits);
        assert_platform_rejection_is_free(&fixture, "provider_capacity_exhausted").await;
        drop(body);
        assert_eq!(
            instance_capacity(&fixture).await["inflight"],
            0,
            "stream Drop must synchronously release capacity"
        );
        assert_eq!(chat(&fixture.state, &fixture.token).await.0, StatusCode::OK);
        assert_eq!(mock.hits.load(Ordering::SeqCst), hits + 1);
    }
}

#[tokio::test]
async fn images_embeddings_and_chat_share_the_same_instance_capacity() {
    let mock = ControlledUpstream::spawn(1, false).await;
    let fixture = runtime_fixture(&mock, json!({"max_concurrency": 1}), 1).await;
    let state = fixture.state.clone();
    let token = fixture.token.clone();
    let images = tokio::spawn(async move {
        call(
            &state,
            "POST",
            "/v1/images/generations",
            &token,
            Some(json!({"model": "my-gpt", "prompt": "controlled image", "n": 1})),
        )
        .await
    });
    mock.wait_hits(1).await;
    for (path, request) in [
        (
            "/v1/embeddings",
            json!({"model": "my-gpt", "input": "controlled embedding"}),
        ),
        (
            "/v1/chat/completions",
            json!({"model": "my-gpt", "messages": [{"role": "user", "content": "hi"}]}),
        ),
    ] {
        let (status, error, _) =
            call(&fixture.state, "POST", path, &fixture.token, Some(request)).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{path}: {error}");
        assert_eq!(error["error"]["code"], "provider_capacity_exhausted");
        assert_eq!(mock.hits.load(Ordering::SeqCst), 1);
    }
    mock.release.notify_waiters();
    let (status, body, _) = images.await.unwrap();
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["data"][0]["url"],
        "https://controlled.example/image.png"
    );
    let (status, body, _) = call(
        &fixture.state,
        "POST",
        "/v1/embeddings",
        &fixture.token,
        Some(json!({"model": "my-gpt", "input": "controlled embedding"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"][0]["object"], "embedding");
    assert_eq!(
        mock.hits.load(Ordering::SeqCst),
        2,
        "embeddings must execute after images releases its slot"
    );
    assert_platform_rejection_is_free(&fixture, "provider_capacity_exhausted").await;
}

#[tokio::test]
async fn credential_capacity_dto_is_owner_scoped_and_cooldown_zero_clears_live_state() {
    let mock = ControlledUpstream::spawn(1, true).await;
    let fixture = runtime_fixture(
        &mock,
        json!({
            "website": "https://private-config.example", "max_concurrency": 1,
            "max_concurrency_per_credential": 1, "credential_cooldown_secs": 60
        }),
        0,
    )
    .await;
    let owner =
        db::users::register_auto(&fixture.state.business.pool, "capacity-owner", None, "hash")
            .await
            .unwrap();
    let other =
        db::users::register_auto(&fixture.state.business.pool, "capacity-other", None, "hash")
            .await
            .unwrap();
    let owner_token = access_token(&fixture.state, &owner.id);
    let other_token = access_token(&fixture.state, &other.id);
    let (status, body, _) = call(
        &fixture.state,
        "POST",
        &format!("/api/v1/provider-instances/{}/credentials", fixture.uid),
        &owner_token,
        Some(json!({"label": "owned capacity", "api_key": "sk-owned-capacity"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let uid = body["provider_credential"]["id"].as_str().unwrap();
    let first = start_chat(&fixture);
    mock.wait_hits(1).await;
    let (status, body, _) = call(
        &fixture.state,
        "GET",
        &format!("/api/v1/provider-credentials/{uid}"),
        &owner_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let row = unw(&body, "provider_credential");
    assert_eq!(row["capacity"]["inflight"], 1);
    assert_eq!(row["capacity"]["credential_inflight"], 1);
    assert_eq!(row["capacity"]["max_concurrency_per_credential"], 1);
    assert_eq!(row["capacity"]["credential_cooldown_secs"], 60);
    for key in ["config", "base_url", "secret", "key_cipher"] {
        assert!(
            row.get(key).is_none(),
            "credential DTO must not expose {key}"
        );
    }
    assert!(!row.to_string().contains("private-config.example"));
    let (status, list, _) = call(
        &fixture.state,
        "GET",
        "/api/v1/admin/provider-credentials",
        &fixture.token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    let admin_row = list["provider_credentials"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == uid)
        .unwrap();
    assert_eq!(admin_row["capacity"]["credential_inflight"], 1);
    let (status, error, _) = call(
        &fixture.state,
        "GET",
        &format!("/api/v1/provider-credentials/{uid}"),
        &other_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{error}");
    assert!(error.get("capacity").is_none());
    let (status, list, _) = call(
        &fixture.state,
        "GET",
        "/api/v1/provider-credentials",
        &other_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert!(list["provider_credentials"].as_array().unwrap().is_empty());
    mock.release.notify_waiters();
    assert!(first.await.unwrap().0.is_server_error());
    let (status, error, _) = chat(&fixture.state, &fixture.token).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{error}");
    assert_eq!(error["error"]["code"], "provider_credential_cooling");
    assert_eq!(mock.hits.load(Ordering::SeqCst), 1);
    patch_config(
        &fixture.state,
        &fixture.token,
        &fixture.uid,
        json!({
            "website": "https://private-config.example", "max_concurrency": 1,
            "max_concurrency_per_credential": 1, "credential_cooldown_secs": 0
        }),
    )
    .await;
    let (status, body, _) = call(
        &fixture.state,
        "GET",
        &format!("/api/v1/provider-credentials/{uid}"),
        &owner_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["provider_credential"]["capacity"]["cooldown_until"],
        Value::Null
    );
    assert_eq!(
        body["provider_credential"]["capacity"]["credential_cooldown_secs"],
        0
    );
    assert_eq!(
        chat(&fixture.state, &fixture.token).await.0,
        StatusCode::OK,
        "CD=0 must restore service without waiting for old TTL"
    );
    assert_eq!(mock.hits.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn first_failure_cools_credential_across_endpoints_and_routes_until_ttl_expires() {
    let mock = ControlledUpstream::spawn(1, true).await;
    let fixture = runtime_fixture(&mock, json!({"credential_cooldown_secs": 2}), 1).await;
    let (status, body, _) = call(
        &fixture.state,
        "PATCH",
        &format!("/api/v1/admin/provider-instances/{}", fixture.uid),
        &fixture.token,
        Some(json!({"endpoints": [
            {"base_url": mock.base_url}, {"base_url": format!("{}/other", mock.base_url)}
        ]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let first = start_chat(&fixture);
    mock.wait_hits(1).await;
    mock.release.notify_waiters();
    let (status, error, _) = first.await.unwrap();
    assert!(
        status.is_server_error(),
        "first actual upstream failure must remain an error: {error}"
    );
    assert_eq!(
        mock.hits.load(Ordering::SeqCst),
        1,
        "first failure must not reselect the same credential at another endpoint/model"
    );
    let (status, error, _) = chat(&fixture.state, &fixture.token).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{error}");
    assert_eq!(error["error"]["code"], "provider_credential_cooling");
    assert_eq!(mock.hits.load(Ordering::SeqCst), 1);
    assert_platform_rejection_is_free(&fixture, "provider_credential_cooling").await;

    // 秒TTL只用有界观察,不拿固定sleep猜恢复;核心单调钟注入由容量单测覆盖。
    tokio::time::timeout(Duration::from_secs(8), async {
        loop {
            let (status, body, _) = chat(&fixture.state, &fixture.token).await;
            if status == StatusCode::OK {
                break;
            }
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
            assert_eq!(body["error"]["code"], "provider_credential_cooling");
            assert_eq!(
                mock.hits.load(Ordering::SeqCst),
                1,
                "unexpired cooldown cannot fail open"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("credential cooldown must expire and restore service within the bounded observation");
    assert_eq!(mock.hits.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn full_high_priority_leg_is_skipped_from_the_first_attempt() {
    // 两腿分属两个实例：pri0 高权实例被上游挡点占满，pri1 低权实例保持空闲。
    // 业主令 2026-12-11 第二批：已知容量必须在选路阶段生效——请求应直接命中
    // 空闲腿，不先收到 provider_capacity_exhausted 后再换腿。
    let busy = ControlledUpstream::spawn(3, false).await;
    let idle = ControlledUpstream::spawn(0, false).await;
    let (pool, dir) = setup_db().await;
    let seed = seed_full(&pool, &busy.base_url, "priority_weight", 1).await;
    let state = build_state(
        pool.clone(),
        test_config(&pool_path(&dir)),
        busy.base_url.clone(),
    )
    .await;
    let token = access_token(&state, &seed.user_id);
    let busy_uid: String =
        sqlx::query_scalar("SELECT instance_uid FROM provider_instances WHERE channel_id = ?")
            .bind(seed.channel_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    patch_config(
        &state,
        &token,
        &busy_uid,
        json!({"max_concurrency_per_credential": 1}),
    )
    .await;
    let (status, body, _) = call(
        &state,
        "POST",
        &format!("/api/v1/admin/provider-instances/{busy_uid}/credentials"),
        &token,
        Some(json!({"label": "busy-key", "api_key": "sk-busy-1"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");

    // 第二个空闲实例（同驱动 custom，另一渠道/端点）。
    let (status, body, _) = call(
        &state,
        "POST",
        "/api/v1/admin/provider-instances",
        &token,
        Some(json!({
            "display_name": "Idle instance",
            "driver_name": "custom",
            "base_url": idle.base_url,
            "protocols": ["openai-completions"],
            "config": json!({"max_concurrency_per_credential": 1})
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let idle_instance = unw(&body, "provider_instance");
    let idle_uid = idle_instance["id"].as_str().unwrap().to_string();
    let (status, body, _) = call(
        &state,
        "POST",
        &format!("/api/v1/admin/provider-instances/{idle_uid}/credentials"),
        &token,
        Some(json!({"label": "idle-key", "api_key": "sk-idle-1"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (status, body, _) = call(
        &state,
        "POST",
        &format!("/api/v1/admin/provider-instances/{idle_uid}/models"),
        &token,
        Some(json!({"vendor_model_id": "idle-model"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let idle_pm = body["instance_model"]["id"].as_str().unwrap().to_string();
    // pri1 低权腿指向空闲实例。
    let (status, body, _) = call(
        &state,
        "POST",
        &format!(
            "/api/v1/admin/virtual-models/{}/routes",
            seed.virtual_model_id
        ),
        &token,
        Some(json!({"physical_model_uid": idle_pm, "weight": 100, "priority": 1})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");

    // 第一请求占住高权忙腿（被挡点挂起）。
    let first = tokio::spawn({
        let state = state.clone();
        let token = token.clone();
        async move { chat(&state, &token).await }
    });
    busy.wait_hits(1).await;

    // 第二请求应直接命中空闲腿并成功返回（不先撞满、无容量拒绝账行）。
    let (status, body, _) = chat(&state, &token).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(idle.hits.load(Ordering::SeqCst), 1);
    assert_eq!(busy.hits.load(Ordering::SeqCst), 1);
    busy.release.notify_waiters();
    assert_eq!(first.await.unwrap().0, StatusCode::OK);
    state.business.reporter.flush().await.unwrap();
    let rejected: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM call_logs WHERE user_id = ? AND error_code = 'provider_capacity_exhausted'",
    )
    .bind(&seed.user_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        rejected, 0,
        "known-full leg must be skipped before admission"
    );
}
