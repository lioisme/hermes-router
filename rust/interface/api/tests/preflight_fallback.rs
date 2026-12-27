//! PIRTEN_V2 通用路由语义：驱动预检拒绝/跳过时无副作用换腿，全部候选均拒时保留语义。
mod common;

use async_trait::async_trait;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_core_drivers::wire::{PhysicalModel, StreamHandle, UnifiedRequest, UnifiedResponse};
use hermes_core_drivers::{
    AccountKind, ChannelCredential, CredentialAcquisition, Driver, DriverCapabilities, DriverError,
    DriverManifest, DriverTag, OutboundPolicy, PreflightOutcome, Protocol, UpstreamModel,
    UserAgentPolicy,
};
use hermes_router_gateway::{build_app, AppState};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use tower::ServiceExt;

static MANIFEST: DriverManifest = DriverManifest {
    driver_type: hermes_core_drivers::DriverType::AgentReverse,
    error_signals: None,
    name: "preflight-test",
    display_name: "Preflight Test",
    description: "router preflight fallback test driver",
    tags: &[DriverTag::Private],
    website: None,
    account_kinds: &[AccountKind::Key],
    credential_acquisition: &[CredentialAcquisition::ApiKey],
    protocols: &[Protocol::OpenAiCompletions],
    form_schema: &[],
    ignored_config_keys: &[],
    credential_schema: &[],
    built_in: None,
    default_account_kind: None,
    default_config: &[],
    egress_proxy_allowed: true,
    user_agent_policy: UserAgentPolicy::Driver,
    icon_key: None,
    client_envelope: None,
    response_envelope: None,
    transport: None,
};

#[derive(Clone, Copy)]
enum Mode {
    SkipFirst,
    RefuseFirst,
    SkipAll,
    RefuseAll,
}

struct TestDriver {
    mode: Mode,
    calls: Arc<AtomicUsize>,
}

impl std::fmt::Debug for TestDriver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PreflightTestDriver")
    }
}

#[async_trait]
impl Driver for TestDriver {
    fn name(&self) -> &str {
        MANIFEST.name
    }
    fn manifest(&self) -> &'static DriverManifest {
        &MANIFEST
    }
    fn capabilities(&self) -> DriverCapabilities {
        DriverCapabilities {
            list_models: false,
            query_balance: false,
        }
    }
    fn preflight(
        &self,
        _credential: &ChannelCredential,
        physical_model: &PhysicalModel,
        _request: &UnifiedRequest,
        _egress: Protocol,
    ) -> PreflightOutcome {
        let first = physical_model.name.ends_with("-0");
        match self.mode {
            Mode::SkipAll => PreflightOutcome::SkipCandidate { code: "test_skip" },
            Mode::RefuseAll => PreflightOutcome::RefuseCandidate {
                code: "test_refuse",
            },
            Mode::SkipFirst if first => PreflightOutcome::SkipCandidate { code: "test_skip" },
            Mode::RefuseFirst if first => PreflightOutcome::RefuseCandidate {
                code: "test_refuse",
            },
            _ => PreflightOutcome::Proceed,
        }
    }
    async fn invoke(
        &self,
        _credential: &ChannelCredential,
        physical_model: &PhysicalModel,
        _request: &UnifiedRequest,
        _egress: Protocol,
        _policy: &OutboundPolicy,
    ) -> Result<UnifiedResponse, DriverError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(UnifiedResponse {
            usage_estimated: false,
            upstream_status: None,
            content: format!("served-by-{}", physical_model.name),
            prompt_tokens: 1,
            completion_tokens: 1,
            cached_tokens: 0,
            cache_write_tokens: 0,
            cache_write_1h_tokens: 0,
            reasoning_tokens: 0,
            finish_reason: Some("stop".into()),
            tool_calls: None,
            envelope: None,
            raw_envelope: None,
            native_protocol: None,
            upstream_request_id: None,
        })
    }
    async fn invoke_stream(
        &self,
        _credential: &ChannelCredential,
        _physical_model: &PhysicalModel,
        _request: &UnifiedRequest,
        _egress: Protocol,
        _policy: &OutboundPolicy,
    ) -> Result<StreamHandle, DriverError> {
        Err(DriverError::Unsupported("stream".into()))
    }
    async fn list_models(
        &self,
        _credential: &ChannelCredential,
        _policy: &OutboundPolicy,
    ) -> Result<Vec<UpstreamModel>, DriverError> {
        Ok(Vec::new())
    }
}

async fn post_chat(state: &AppState, token: &str) -> (StatusCode, Value) {
    let body = json!({
        "model": "my-gpt",
        "messages": [{"role": "user", "content": "hello"}]
    });
    let mut builder = Request::builder()
        .method("POST")
        .uri("/v1/chat/completions")
        .header("user-agent", "preflight-test-client/1")
        .header("content-type", "application/json");
    for (k, v) in bearer(token) {
        builder = builder.header(k.unwrap(), v);
    }
    let resp = build_app(state.clone())
        .oneshot(builder.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn run(mode: Mode, physical: usize) -> (StatusCode, Value, usize) {
    let (pool, dir) = setup_db().await;
    let calls = Arc::new(AtomicUsize::new(0));
    let driver = Arc::new(TestDriver {
        mode,
        calls: calls.clone(),
    });
    let cfg = test_config(&pool_path(&dir));
    let state = build_state_with_drivers(pool.clone(), cfg, vec![driver]).await;
    let seed = seed_full_with_channel(
        &pool,
        "preflight-test",
        "http://127.0.0.1:9",
        "priority_weight",
        physical,
    )
    .await;
    let token = access_token(&state, &seed.user_id);
    let (status, value) = post_chat(&state, &token).await;
    (status, value, calls.load(Ordering::SeqCst))
}

#[tokio::test]
async fn skip_and_refuse_fall_back_to_next_candidate_without_invoking_first() {
    for mode in [Mode::SkipFirst, Mode::RefuseFirst] {
        let (status, value, calls) = run(mode, 2).await;
        assert_eq!(status, StatusCode::OK, "{value}");
        assert_eq!(
            value["choices"][0]["message"]["content"],
            "served-by-gpt-4o-1"
        );
        assert_eq!(calls, 1, "only the second candidate may be invoked");
    }
}

#[tokio::test]
async fn all_skipped_returns_422_route_ineligible_without_upstream() {
    let (status, value, calls) = run(Mode::SkipAll, 1).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{value}");
    assert_eq!(value["error"]["code"], "route_ineligible");
    assert_eq!(calls, 0);
}

#[tokio::test]
async fn all_refused_returns_400_content_policy_without_upstream() {
    let (status, value, calls) = run(Mode::RefuseAll, 1).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{value}");
    assert_eq!(value["error"]["code"], "content_policy_violation");
    assert_eq!(calls, 0);
}
