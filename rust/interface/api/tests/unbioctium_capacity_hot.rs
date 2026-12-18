//! WO127: admin PATCH changes live model queues and shared-instance admission.
mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::post;
use axum::{Json, Router};
use common::{access_token, build_state, pool_path, seed_full, setup_db, test_config};
use hermes_router_gateway::{build_app, db, AppState};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};
use tower::ServiceExt;

const WAIT: Duration = Duration::from_secs(10);

type ChatTask = tokio::task::JoinHandle<(StatusCode, Value)>;

async fn call(
    state: &AppState,
    token: &str,
    method: &str,
    path: &str,
    body: Value,
) -> (StatusCode, Value) {
    tokio::time::timeout(WAIT, async {
        let response = build_app(state.clone())
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(path)
                    .header("authorization", format!("Bearer {token}"))
                    .header("content-type", "application/json")
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&bytes).unwrap())
    })
    .await
    .expect("controlled gateway call must finish")
}

struct Upstream {
    base_url: String,
    hits: Arc<AtomicUsize>,
    entered: mpsc::UnboundedReceiver<oneshot::Sender<()>>,
    task: tokio::task::JoinHandle<()>,
}

impl Upstream {
    async fn spawn() -> Self {
        let hits = Arc::new(AtomicUsize::new(0));
        let (entered_tx, entered) = mpsc::unbounded_channel();
        let app = Router::new().route(
            "/{*path}",
            post({
                let hits = hits.clone();
                move |Json(body): Json<Value>| {
                    let hits = hits.clone();
                    let entered = entered_tx.clone();
                    async move {
                        let (release, released) = oneshot::channel();
                        hits.fetch_add(1, Ordering::SeqCst);
                        entered.send(release).unwrap();
                        released.await.unwrap();
                        Json(json!({
                            "id": "chatcmpl-hot-capacity", "object": "chat.completion",
                            "created": 1, "model": body["model"],
                            "choices": [{"index": 0, "message": {"role": "assistant", "content": "ok"}, "finish_reason": "stop"}],
                            "usage": {"prompt_tokens": 10, "completion_tokens": 8, "total_tokens": 18}
                        }))
                    }
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self {
            base_url,
            hits,
            entered,
            task,
        }
    }

    async fn next_hit(&mut self, expected: usize) -> oneshot::Sender<()> {
        let release = tokio::time::timeout(WAIT, self.entered.recv())
            .await
            .expect("upstream admission must wake without polling")
            .unwrap();
        assert_eq!(self.hits.load(Ordering::SeqCst), expected);
        release
    }
}

impl Drop for Upstream {
    fn drop(&mut self) {
        self.task.abort();
    }
}

struct Fixture {
    state: AppState,
    token: String,
    uid: String,
    _dir: tempfile::TempDir,
}

impl Fixture {
    async fn new(mock: &Upstream, shared_instance: bool) -> Self {
        let (pool, dir) = setup_db().await;
        let seed = seed_full(&pool, &mock.base_url, "priority_weight", 2).await;
        if shared_instance {
            let other = db::virtual_models::create(
                &pool,
                "other-hot-model",
                "virtual",
                0,
                0,
                0,
                "normal",
                true,
            )
            .await
            .unwrap();
            db::virtual_models::create_route(
                &pool,
                other.id,
                seed.physical_model_ids[0],
                100,
                0,
                true,
            )
            .await
            .unwrap();
        }
        let state = build_state(
            pool.clone(),
            test_config(&pool_path(&dir)),
            mock.base_url.clone(),
        )
        .await;
        let token = access_token(&state, &seed.user_id);
        let uid: String =
            sqlx::query_scalar("SELECT instance_uid FROM provider_instances WHERE channel_id = ?")
                .bind(seed.channel_id)
                .fetch_one(&pool)
                .await
                .unwrap();
        db::settings::set(&pool, db::settings::KEY_CAPACITY_QUEUE_WAIT_MS, "5000")
            .await
            .unwrap();
        db::settings::set(&pool, db::settings::KEY_CAPACITY_QUEUE_MAX_WAITERS, "8")
            .await
            .unwrap();
        state.platform.reload_gateway_settings().await;
        let fixture = Self {
            state,
            token,
            uid,
            _dir: dir,
        };
        fixture.patch_limit(2).await;
        fixture
    }

    async fn patch_limit(&self, limit: u64) {
        let (status, body) = call(
            &self.state,
            &self.token,
            "PATCH",
            &format!("/api/v1/admin/provider-instances/{}", self.uid),
            json!({"config": {"max_concurrency": limit}}),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(
            body["provider_instance"]["capacity"]["max_concurrency"],
            limit
        );
    }

    fn chat(&self, model: &str) -> ChatTask {
        let state = self.state.clone();
        let token = self.token.clone();
        let body = json!({"model": model, "messages": [{"role": "user", "content": "hi"}]});
        tokio::spawn(
            async move { call(&state, &token, "POST", "/v1/chat/completions", body).await },
        )
    }

    async fn assert_inflight(&self, expected: u64) {
        let (status, body) = call(
            &self.state,
            &self.token,
            "GET",
            &format!("/api/v1/admin/provider-instances/{}", self.uid),
            Value::Null,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["provider_instance"]["capacity"]["inflight"], expected);
    }
}

async fn assert_pending(mock: &Upstream, task: &mut ChatTask) {
    assert!(
        tokio::time::timeout(Duration::from_millis(100), task)
            .await
            .is_err(),
        "queued request must remain pending rather than return a rejection"
    );
    assert_eq!(
        mock.hits.load(Ordering::SeqCst),
        2,
        "waiting must not acquire an outbound instance/credential permit"
    );
}

async fn assert_ok(task: ChatTask) {
    let (status, body) = tokio::time::timeout(WAIT, task).await.unwrap().unwrap();
    assert_eq!(status, StatusCode::OK, "{body}");
}

async fn decrease_limit(shared_instance: bool) {
    let mut mock = Upstream::spawn().await;
    let fixture = Fixture::new(&mock, shared_instance).await;
    let first = fixture.chat("my-gpt");
    let release_first = mock.next_hit(1).await;
    let second = fixture.chat(if shared_instance {
        "other-hot-model"
    } else {
        "my-gpt"
    });
    let release_second = mock.next_hit(2).await;
    let mut queued = fixture.chat("my-gpt");
    assert_pending(&mock, &mut queued).await;
    fixture.assert_inflight(2).await;
    fixture.patch_limit(1).await;
    release_first.send(()).unwrap();
    assert_ok(first).await;
    assert_pending(&mock, &mut queued).await;
    fixture.assert_inflight(1).await;
    release_second.send(()).unwrap();
    assert_ok(second).await;
    mock.next_hit(3).await.send(()).unwrap();
    assert_ok(queued).await;
    fixture.assert_inflight(0).await;
}

async fn increase_limit(shared_instance: bool) {
    let mut mock = Upstream::spawn().await;
    let fixture = Fixture::new(&mock, shared_instance).await;
    let mut first = fixture.chat("my-gpt");
    let release_first = mock.next_hit(1).await;
    let mut second = fixture.chat(if shared_instance {
        "other-hot-model"
    } else {
        "my-gpt"
    });
    let release_second = mock.next_hit(2).await;
    let mut queued = fixture.chat("my-gpt");
    assert_pending(&mock, &mut queued).await;
    fixture.patch_limit(3).await;
    let release_queued = mock.next_hit(3).await;
    assert!(
        !first.is_finished() && !second.is_finished(),
        "PATCH increase must wake a queued request without an existing completion"
    );
    fixture.assert_inflight(3).await;
    release_queued.send(()).unwrap();
    assert_ok(queued).await;
    assert!(tokio::time::timeout(Duration::from_millis(10), &mut first)
        .await
        .is_err());
    assert!(tokio::time::timeout(Duration::from_millis(10), &mut second)
        .await
        .is_err());
    release_first.send(()).unwrap();
    release_second.send(()).unwrap();
    assert_ok(first).await;
    assert_ok(second).await;
    fixture.assert_inflight(0).await;
}

#[tokio::test]
async fn patch_decrease_rechecks_existing_model_fifo_queue() {
    decrease_limit(false).await;
}

#[tokio::test]
async fn patch_increase_wakes_existing_model_fifo_queue() {
    increase_limit(false).await;
}

#[tokio::test]
async fn patch_decrease_rechecks_latest_shared_instance_guard() {
    decrease_limit(true).await;
}

#[tokio::test]
async fn patch_increase_wakes_shared_instance_wait() {
    increase_limit(true).await;
}
