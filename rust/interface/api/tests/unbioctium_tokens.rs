//! UNBIOCTIUM U3-4: real HTTP router token counts, native fidelity and zero inference writes.
mod common;

use axum::body::Body;
use axum::http::{HeaderMap, Method, Request, StatusCode};
use axum::response::IntoResponse;
use common::*;
use hermes_core_drivers::Protocol;
use hermes_router_gateway::{build_app, db, AppState};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use sqlx::SqlitePool;
use std::sync::{Arc, Mutex};
use tower::ServiceExt;

const UPSTREAM_KEY: &str = "mock-native-count-key";
const UPSTREAM_AGENT: &str = "native-count-fixture-agent";
const PROTOCOLS: [Protocol; 2] = [Protocol::AnthropicMessages, Protocol::Gemini];

struct CapturedRequest {
    method: Method,
    path: String,
    headers: HeaderMap,
    body: Value,
}

struct CountUpstream {
    base_url: String,
    requests: Arc<Mutex<Vec<CapturedRequest>>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for CountUpstream {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn count_upstream(status: StatusCode, response: Value) -> CountUpstream {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let captured = requests.clone();
    let app = axum::Router::new().fallback(move |request: axum::extract::Request| {
        let captured = captured.clone();
        let response = response.clone();
        async move {
            let (parts, body) = request.into_parts();
            let bytes = axum::body::to_bytes(body, 1_048_576).await.unwrap();
            captured.lock().unwrap().push(CapturedRequest {
                method: parts.method,
                path: parts.uri.to_string(),
                headers: parts.headers,
                body: serde_json::from_slice(&bytes).unwrap(),
            });
            (status, axum::Json(response)).into_response()
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base_url = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    CountUpstream {
        base_url,
        requests,
        task,
    }
}

async fn state_for(
    pool: &SqlitePool,
    dir: &tempfile::TempDir,
    seed: &Seed,
    protocols: &[&str],
) -> AppState {
    sqlx::query("UPDATE channels SET protocols = ?, user_agent = ?, user_agent_strategy = 'custom' WHERE id = ?")
        .bind(json!(protocols).to_string())
        .bind(UPSTREAM_AGENT)
        .bind(seed.channel_id)
        .execute(pool)
        .await
        .unwrap();
    let credential = db::channel_credentials::create(
        pool,
        seed.channel_id,
        "native count",
        b"placeholder",
        "count-key",
    )
    .await
    .unwrap();
    let cipher = hermes_router_platform::crypto::credential_secret::encrypt(
        TEST_CHANNEL_SECRET,
        credential.id,
        UPSTREAM_KEY,
    )
    .unwrap();
    sqlx::query("UPDATE channel_credentials SET key_cipher = ? WHERE id = ?")
        .bind(cipher)
        .bind(credential.id)
        .execute(pool)
        .await
        .unwrap();
    let state = build_state_with_drivers(
        pool.clone(),
        test_config(&pool_path(dir)),
        vec![driver_by_name("custom")],
    )
    .await;
    state.platform.reload_gateway_settings().await;
    state
}

fn count_path(protocol: Protocol, model: &str) -> String {
    if protocol == Protocol::Gemini {
        format!("/v1beta/models/{model}:countTokens")
    } else {
        "/v1/messages/count_tokens".into()
    }
}

fn prompt(protocol: Protocol, model: &str) -> Value {
    let text = "x".repeat(40);
    if protocol == Protocol::Gemini {
        json!({"contents":[{"role":"user","parts":[{"text":text}]}]})
    } else {
        json!({"model":model,"messages":[{"role":"user","content":text}]})
    }
}

fn count_response(protocol: Protocol, tokens: u32) -> Value {
    if protocol == Protocol::Gemini {
        json!({"totalTokens": tokens})
    } else {
        json!({"input_tokens": tokens})
    }
}

async fn post(
    state: &AppState,
    path: &str,
    auth: Option<(&str, &str)>,
    body: Value,
) -> (StatusCode, Value, Option<String>) {
    let mut builder = Request::builder()
        .method("POST")
        .uri(path)
        .header("content-type", "application/json")
        .header("user-agent", "client-count-agent");
    if let Some((header, value)) = auth {
        builder = builder.header(header, value);
    }
    let response = build_app(state.clone())
        .oneshot(builder.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let source = response
        .headers()
        .get("x-token-count-source")
        .map(|value| value.to_str().unwrap().to_string());
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap(), source)
}

async fn inference_state(pool: &SqlitePool) -> (i64, i64, i64) {
    sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM call_logs), \
         (SELECT COUNT(*) FROM wallet_transactions), \
         (SELECT COALESCE(SUM(balance_micros), 0) FROM wallets)",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn assert_no_inference_writes(state: &AppState, before: (i64, i64, i64)) {
    state.business.reporter.flush().await.unwrap();
    assert_eq!(
        inference_state(&state.business.pool).await,
        before,
        "counting must not create call records, wallet transactions or charges"
    );
}

#[tokio::test]
async fn native_count_exact_value_auth_model_and_unknown_fields_roundtrip() {
    for protocol in PROTOCOLS {
        let tokens = if protocol == Protocol::Gemini {
            731
        } else {
            947
        };
        let mock = count_upstream(StatusCode::OK, count_response(protocol, tokens)).await;
        let (pool, dir) = setup_db().await;
        let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
        let state = state_for(&pool, &dir, &seed, &[protocol.as_str()]).await;
        let token = access_token(&state, &seed.user_id);
        let header = if protocol == Protocol::Gemini {
            "x-goog-api-key"
        } else {
            "x-api-key"
        };
        let raw = if protocol == Protocol::Gemini {
            json!({
                "contents":[{"role":"user","parts":[
                    {"text":"hello", "native_part_extension":{"x":1}},
                    {"futurePart":{"payload":[1,2,3]}}
                ]}],
                "systemInstruction":{"parts":[{"text":"be exact"}]},
                "tools":[{"functionDeclarations":[{"name":"lookup",
                    "parameters":{"type":"object","properties":{}}}]}],
                "generationConfig":{"maxOutputTokens":64,"native_setting":17},
                "cachedContent":"cachedContents/test-cache",
                "native_extension":{"opaque":["keep",null,3]}
            })
        } else {
            json!({
                "model":"my-gpt",
                "messages":[{"role":"user","native_message_extension":true,"content":[
                    {"type":"text","text":"hello","cache_control":{"type":"ephemeral"}},
                    {"type":"future_native_blob","payload":[1,2,3]}
                ]}],
                "system":[{"type":"text","text":"be exact","cache_control":{"type":"ephemeral"}}],
                "tools":[{"name":"lookup","input_schema":{"type":"object","properties":{}},
                    "native_tool_extension":17}],
                "native_extension":{"opaque":["keep",null,3]}
            })
        };
        let before = inference_state(&pool).await;
        let (status, body, source) = post(
            &state,
            if protocol == Protocol::Gemini {
                "/v1beta/models/my-gpt:countTokens"
            } else {
                "/v1/messages/count_tokens"
            },
            Some((header, &token)),
            raw.clone(),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{protocol:?}: {body}");
        assert_eq!(body, count_response(protocol, tokens), "native exact value");
        assert_eq!(source.as_deref(), Some("upstream"));
        assert_no_inference_writes(&state, before).await;

        let requests = mock.requests.lock().unwrap();
        assert_eq!(requests.len(), 1, "one native count, no inference request");
        let captured = &requests[0];
        assert_eq!(captured.method, Method::POST);
        assert_eq!(captured.headers["user-agent"], UPSTREAM_AGENT);
        assert_eq!(captured.headers["content-type"], "application/json");
        assert!(
            !captured.headers.contains_key("authorization"),
            "client JWT must not leak"
        );
        let mut expected = raw;
        if protocol == Protocol::Gemini {
            assert_eq!(captured.path, "/v1beta/models/gpt-4o-0:countTokens");
            assert_eq!(captured.headers["x-goog-api-key"], UPSTREAM_KEY);
            assert!(!captured.headers.contains_key("x-api-key"));
            expected["model"] = json!("models/gpt-4o-0");
            assert_eq!(captured.body, json!({"generateContentRequest":expected}));
        } else {
            assert_eq!(captured.path, "/v1/messages/count_tokens");
            assert_eq!(captured.headers["x-api-key"], UPSTREAM_KEY);
            assert_eq!(captured.headers["anthropic-version"], "2023-06-01");
            assert!(!captured.headers.contains_key("x-goog-api-key"));
            expected["model"] = json!("gpt-4o-0");
            assert_eq!(
                captured.body, expected,
                "raw native count body except physical model"
            );
            assert!(
                captured.body.get("max_tokens").is_none(),
                "decode placeholder is not an upstream parameter"
            );
        }
    }
}

#[tokio::test]
async fn unsupported_native_protocol_falls_back_without_upstream_or_inference_writes() {
    for protocol in PROTOCOLS {
        let mock = count_upstream(StatusCode::OK, count_response(protocol, 999)).await;
        let (pool, dir) = setup_db().await;
        let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
        let state = state_for(&pool, &dir, &seed, &["openai-completions"]).await;
        let token = format!("Bearer {}", access_token(&state, &seed.user_id));
        let before = inference_state(&pool).await;
        let (status, body, source) = post(
            &state,
            &count_path(protocol, "my-gpt"),
            Some(("authorization", &token)),
            prompt(protocol, "my-gpt"),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(
            body,
            count_response(protocol, 10),
            "40 characters use estimated fallback"
        );
        assert_eq!(source.as_deref(), Some("estimated"));
        assert!(mock.requests.lock().unwrap().is_empty());
        assert_no_inference_writes(&state, before).await;
    }
}

#[tokio::test]
async fn unsupported_endpoint_and_upstream_500_fall_back_without_inference_writes() {
    for (protocol, upstream_status) in PROTOCOLS.into_iter().flat_map(|protocol| {
        [StatusCode::NOT_FOUND, StatusCode::INTERNAL_SERVER_ERROR].map(|status| (protocol, status))
    }) {
        let mock = count_upstream(
            upstream_status,
            json!({"error":{"message":"native count unavailable","type":"server_error"}}),
        )
        .await;
        let (pool, dir) = setup_db().await;
        let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
        let state = state_for(&pool, &dir, &seed, &[protocol.as_str()]).await;
        let token = format!("Bearer {}", access_token(&state, &seed.user_id));
        let before = inference_state(&pool).await;
        let (status, body, source) = post(
            &state,
            &count_path(protocol, "my-gpt"),
            Some(("authorization", &token)),
            prompt(protocol, "my-gpt"),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body, count_response(protocol, 10));
        assert_eq!(source.as_deref(), Some("estimated"));
        assert_eq!(
            mock.requests.lock().unwrap().len(),
            1,
            "native endpoint was actually tried"
        );
        assert_no_inference_writes(&state, before).await;
    }
}

#[tokio::test]
async fn gemini_count_wrapper_preserves_prompt_and_rejects_mutually_exclusive_contents() {
    let mock = count_upstream(StatusCode::OK, json!({"totalTokens": 613})).await;
    let (pool, dir) = setup_db().await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let state = state_for(&pool, &dir, &seed, &["gemini"]).await;
    let token = access_token(&state, &seed.user_id);
    let before = inference_state(&pool).await;
    let generate = json!({
        "contents":[{"role":"user","parts":[{"text":"count this prompt"}]}],
        "systemInstruction":{"parts":[{"text":"be precise"}]},
        "tools":[{"functionDeclarations":[{"name":"lookup", "parameters":{"type":"object"}}]}],
        "generationConfig":{"maxOutputTokens":64,"native_generation_extension":{"x":1}},
        "safetySettings":[{"category":"HARM_CATEGORY_HATE_SPEECH","threshold":"BLOCK_ONLY_HIGH"}],
        "cachedContent":"cachedContents/wrapper-cache",
        "native_extension":{"opaque":[null,17,"keep"]}
    });
    let (status, body, source) = post(
        &state,
        "/v1beta/models/my-gpt:countTokens",
        Some(("x-goog-api-key", &token)),
        json!({"generateContentRequest":generate.clone()}),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "URL supplies model even without a body model: {body}"
    );
    assert_eq!(body, json!({"totalTokens":613}));
    assert_eq!(source.as_deref(), Some("upstream"));
    assert_no_inference_writes(&state, before).await;
    {
        let requests = mock.requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].path, "/v1beta/models/gpt-4o-0:countTokens");
        assert_eq!(requests[0].headers["x-goog-api-key"], UPSTREAM_KEY);
        let mut expected = generate.clone();
        expected["model"] = json!("models/gpt-4o-0");
        assert_eq!(requests[0].body, json!({"generateContentRequest":expected}));
    }
    let (status, body, source) = post(
        &state,
        "/v1beta/models/my-gpt:countTokens",
        Some(("x-goog-api-key", &token)),
        json!({"contents":[{"role":"user","parts":[{"text":"conflicting prompt"}]}],
            "generateContentRequest":generate}),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "contents and generateContentRequest are mutually exclusive: {body}"
    );
    assert_eq!(source, None);
    assert_eq!(
        mock.requests.lock().unwrap().len(),
        1,
        "invalid count must not reach upstream"
    );
    assert_no_inference_writes(&state, before).await;
}

#[tokio::test]
async fn count_auth_unknown_withdrawn_and_test_tier_match_inference_gates() {
    for protocol in PROTOCOLS {
        let mock = count_upstream(StatusCode::OK, count_response(protocol, 777)).await;
        let (pool, dir) = setup_db().await;
        let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
        let state = state_for(&pool, &dir, &seed, &[protocol.as_str()]).await;
        let token = format!("Bearer {}", access_token(&state, &seed.user_id));
        let before = inference_state(&pool).await;
        let enabled_key = format!("protocol_enabled_{}", protocol.as_str());
        db::settings::set(&pool, &enabled_key, "false")
            .await
            .unwrap();
        state.platform.reload_gateway_settings().await;
        let (status, body, source) = post(
            &state,
            &count_path(protocol, "my-gpt"),
            Some(("authorization", &token)),
            prompt(protocol, "my-gpt"),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{protocol:?}: {body}");
        // 停用协议入口 = 404（结构性不存在；与 contract.rs
        // `protocol_disabled_ingress_returns_404_and_reenable_restores` 同契）。
        // error.code 是数字状态位，稳定词在 body 内，不再断言旧码位。
        assert!(
            body.to_string().contains("protocol_disabled"),
            "{protocol:?}: {body}"
        );
        assert_eq!(source, None);
        assert!(
            mock.requests.lock().unwrap().is_empty(),
            "disabled protocol must not reach upstream"
        );
        assert_no_inference_writes(&state, before).await;
        db::settings::set(&pool, &enabled_key, "true")
            .await
            .unwrap();
        state.platform.reload_gateway_settings().await;
        for auth in [None, Some(("authorization", "Bearer invalid-count-token"))] {
            let (status, body, source) = post(
                &state,
                &count_path(protocol, "my-gpt"),
                auth,
                prompt(protocol, "my-gpt"),
            )
            .await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{protocol:?}: {body}");
            assert_eq!(source, None);
        }
        let (status, body, source) = post(
            &state,
            &count_path(protocol, "missing-model"),
            Some(("authorization", &token)),
            prompt(protocol, "missing-model"),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
        // count 面与推理面同码:404 的稳定词在 body(message/type)内,error.code 为数字状态位。
        assert!(body.to_string().contains("model_not_found"), "{body}");
        assert_eq!(source, None);
        sqlx::query("UPDATE virtual_models SET is_active = 0 WHERE id = ?")
            .bind(seed.virtual_model_id)
            .execute(&pool)
            .await
            .unwrap();
        let (status, body, source) = post(
            &state,
            &count_path(protocol, "my-gpt"),
            Some(("authorization", &token)),
            prompt(protocol, "my-gpt"),
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
        assert!(body.to_string().contains("model_withdrawn"), "{body}");
        assert_eq!(source, None);
        sqlx::query("UPDATE virtual_models SET is_active = 1, model_tier = 'test', name = 'my-gpt:test' WHERE id = ?")
            .bind(seed.virtual_model_id)
            .execute(&pool)
            .await
            .unwrap();
        let (status, body, source) = post(
            &state,
            &count_path(protocol, "my-gpt:test"),
            Some(("authorization", &token)),
            prompt(protocol, "my-gpt:test"),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{protocol:?}: {body}");
        assert!(body.to_string().contains("model_test_only"), "{body}");
        assert_eq!(source, None);
        assert!(
            mock.requests.lock().unwrap().is_empty(),
            "authorization precedes any upstream call"
        );
        assert_no_inference_writes(&state, before).await;

        sqlx::query("UPDATE users SET is_tester = 1 WHERE id = ?")
            .bind(&seed.user_id)
            .execute(&pool)
            .await
            .unwrap();
        let (status, body, source) = post(
            &state,
            &count_path(protocol, "my-gpt:test"),
            Some(("authorization", &token)),
            prompt(protocol, "my-gpt:test"),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{protocol:?}: {body}");
        assert_eq!(body, count_response(protocol, 777));
        assert_eq!(source.as_deref(), Some("upstream"));
        assert_eq!(mock.requests.lock().unwrap().len(), 1);
        assert_no_inference_writes(&state, before).await;
    }
}

#[tokio::test]
async fn inactive_route_falls_back_without_calling_disabled_mapping() {
    for protocol in PROTOCOLS {
        let mock = count_upstream(StatusCode::OK, count_response(protocol, 999)).await;
        let (pool, dir) = setup_db().await;
        let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
        sqlx::query("UPDATE virtual_model_routes SET is_active = 0 WHERE virtual_model_id = ?")
            .bind(seed.virtual_model_id)
            .execute(&pool)
            .await
            .unwrap();
        let state = state_for(&pool, &dir, &seed, &[protocol.as_str()]).await;
        let token = format!("Bearer {}", access_token(&state, &seed.user_id));
        let before = inference_state(&pool).await;
        let (status, body, source) = post(
            &state,
            &count_path(protocol, "my-gpt"),
            Some(("authorization", &token)),
            prompt(protocol, "my-gpt"),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body, count_response(protocol, 10));
        assert_eq!(source.as_deref(), Some("estimated"));
        assert!(
            mock.requests.lock().unwrap().is_empty(),
            "disabled route must not receive traffic"
        );
        assert_no_inference_writes(&state, before).await;
    }
}
