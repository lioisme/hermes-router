//! 安全护栏网关闸与四协议拒绝响应。
//!
//! 策略按提供商实例选择：平台模型可达实例所绑定的策略在输入阶段取并集评估，
//! 最严格动作生效；拒绝不调用上游，不记入计费。

use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use futures::StreamExt;
use hermes_core_drivers::wire::{StreamHandle, UnifiedRequest};
use hermes_core_drivers::Protocol;
use hermes_core_guardrail::{evaluate_policies, Action, CompiledPolicy, PolicySpec, Stage};
use serde_json::json;

use crate::BusinessState;

#[derive(Default)]
pub struct FenceRuntimeCache;

/// 请求输入阶段护栏。无实例选择策略时直接放行；策略无效或评估失败按拒绝处理。
pub(crate) async fn gate(
    app: &BusinessState,
    model: &str,
    unified: &UnifiedRequest,
    streaming: bool,
    ingress: Protocol,
    gemini_json_array: bool,
) -> Option<Response> {
    let rows = match crate::db::guardrail::selected_policies_for_model(&app.pool, model).await {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(%error, model, "guardrail policy lookup failed; failing closed");
            return Some(render(
                ingress,
                model,
                streaming,
                gemini_json_array,
                "Request blocked by guardrail.",
            ));
        }
    };
    if rows.is_empty() {
        return None;
    }
    let mut compiled = Vec::with_capacity(rows.len());
    for row in &rows {
        let spec: PolicySpec = match serde_json::from_str(&row.config_json) {
            Ok(spec) => spec,
            Err(_) => {
                tracing::error!(
                    policy_id = row.id,
                    "stored guardrail policy JSON invalid; failing closed"
                );
                return Some(render(
                    ingress,
                    model,
                    streaming,
                    gemini_json_array,
                    "Request blocked by guardrail.",
                ));
            }
        };
        match CompiledPolicy::compile(&spec) {
            Ok(policy) => compiled.push(policy),
            Err(_) => {
                tracing::error!(
                    policy_id = row.id,
                    "stored guardrail policy failed validation; failing closed"
                );
                return Some(render(
                    ingress,
                    model,
                    streaming,
                    gemini_json_array,
                    "Request blocked by guardrail.",
                ));
            }
        }
    }
    let text = serde_json::to_string(unified).unwrap_or_default();
    let evaluation = evaluate_policies(&compiled, &text, Stage::Input);
    if evaluation.action == Action::Block {
        tracing::warn!(
            model,
            policy_count = rows.len(),
            findings = evaluation.findings.len(),
            "guardrail blocked request before upstream"
        );
        return Some(render(
            ingress,
            model,
            streaming,
            gemini_json_array,
            "Request blocked by guardrail policy.",
        ));
    }
    None
}

/// 输出阶段护栏（当前用于非流式响应；不静默改写）。
pub(crate) async fn output_gate(
    app: &BusinessState,
    model: &str,
    text: &str,
    ingress: Protocol,
    streaming: bool,
) -> Option<Response> {
    let rows = match crate::db::guardrail::selected_policies_for_model(&app.pool, model).await {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(%error, model, "guardrail policy lookup failed; failing closed");
            return Some(render(
                ingress,
                model,
                streaming,
                false,
                "Response blocked by guardrail.",
            ));
        }
    };
    if rows.is_empty() {
        return None;
    }
    let mut compiled = Vec::with_capacity(rows.len());
    for row in &rows {
        let spec: PolicySpec = match serde_json::from_str(&row.config_json) {
            Ok(spec) => spec,
            Err(_) => {
                return Some(render(
                    ingress,
                    model,
                    streaming,
                    false,
                    "Response blocked by guardrail.",
                ))
            }
        };
        match CompiledPolicy::compile(&spec) {
            Ok(policy) => compiled.push(policy),
            Err(_) => {
                return Some(render(
                    ingress,
                    model,
                    streaming,
                    false,
                    "Response blocked by guardrail.",
                ))
            }
        }
    }
    if evaluate_policies(&compiled, text, Stage::Output).action == Action::Block {
        return Some(render(
            ingress,
            model,
            streaming,
            false,
            "Response blocked by guardrail.",
        ));
    }
    None
}

/// 流式输出护栏：含输出策略时先缓冲上游流，评估通过再开始向下游转发；不向客户端泄漏半截内容。
pub(crate) async fn guard_stream(
    app: &BusinessState,
    model: &str,
    handle: StreamHandle,
    ingress: Protocol,
) -> Result<StreamHandle, Response> {
    let rows = match crate::db::guardrail::selected_policies_for_model(&app.pool, model).await {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(%error, model, "guardrail policy lookup failed; failing closed");
            return Err(render(
                ingress,
                model,
                true,
                false,
                "Response blocked by guardrail.",
            ));
        }
    };
    if rows.is_empty() {
        return Ok(handle);
    }
    let mut compiled = Vec::with_capacity(rows.len());
    for row in &rows {
        let spec: PolicySpec = match serde_json::from_str(&row.config_json) {
            Ok(spec) => spec,
            Err(_) => {
                return Err(render(
                    ingress,
                    model,
                    true,
                    false,
                    "Response blocked by guardrail.",
                ))
            }
        };
        match CompiledPolicy::compile(&spec) {
            Ok(policy) => compiled.push(policy),
            Err(_) => {
                return Err(render(
                    ingress,
                    model,
                    true,
                    false,
                    "Response blocked by guardrail.",
                ))
            }
        }
    }
    let StreamHandle {
        status,
        body,
        usage,
        upstream_request_id,
        first_content,
        passthrough,
    } = handle;
    let mut body = body;
    let mut items: Vec<Result<bytes::Bytes, hermes_core_drivers::wire::ApiError>> = Vec::new();
    let mut text = String::new();
    while let Some(item) = body.next().await {
        if let Ok(bytes) = &item {
            text.push_str(&String::from_utf8_lossy(bytes));
        }
        items.push(item);
    }
    if evaluate_policies(&compiled, &text, Stage::Output).action == Action::Block {
        return Err(render(
            ingress,
            model,
            true,
            false,
            "Response blocked by guardrail.",
        ));
    }
    Ok(StreamHandle {
        status,
        body: Box::pin(futures::stream::iter(items)),
        usage,
        upstream_request_id,
        first_content,
        passthrough,
    })
}

fn canonical_envelope(model: &str, text: &str) -> serde_json::Value {
    json!({
        "id": "hermes-guardrail-gateway",
        "object": "chat.completion",
        "created": hermes_core_primitives::time::now_epoch() as i64,
        "model": model,
        "choices": [{
            "index": 0,
            "message": {"role": "assistant", "content": text},
            "finish_reason": "stop"
        }],
        "usage": {"prompt_tokens": 0, "completion_tokens": 0, "total_tokens": 0}
    })
}

pub(crate) fn render(
    ingress: Protocol,
    model: &str,
    streaming: bool,
    gemini_json_array: bool,
    text: &str,
) -> Response {
    if streaming {
        return render_stream(ingress, model, text);
    }
    let envelope = canonical_envelope(model, text);
    let body = match ingress {
        Protocol::OpenAiCompletions => envelope,
        Protocol::OpenAiResponses => {
            hermes_core_protocol_openai_responses::ingress::encode_responses_response(
                &envelope, model,
            )
        }
        Protocol::AnthropicMessages => {
            hermes_core_protocol_anthropic_messages::ingress::encode_anthropic_response(
                &envelope, model,
            )
            .unwrap_or_else(|_| json!({"error": {"type": "api_error", "message": text}}))
        }
        Protocol::Gemini => {
            let body = hermes_core_protocol_gemini::encode_gemini_response(&envelope, model);
            if gemini_json_array {
                json!([body])
            } else {
                body
            }
        }
    };
    let mut resp = (StatusCode::OK, axum::Json(body)).into_response();
    resp.headers_mut().insert(
        "x-hermes-security-fence",
        header::HeaderValue::from_static("blocked"),
    );
    resp
}

fn canonical_sse_chunks(model: &str, text: &str) -> Vec<String> {
    let created = hermes_core_primitives::time::now_epoch() as i64;
    let first = json!({
        "id": "hermes-fence-gateway",
        "object": "chat.completion.chunk",
        "created": created,
        "model": model,
        "choices": [{
            "index": 0,
            "delta": {"role": "assistant", "content": text},
            "finish_reason": null
        }]
    });
    let last = json!({
        "id": "hermes-fence-gateway",
        "object": "chat.completion.chunk",
        "created": created,
        "model": model,
        "choices": [{
            "index": 0,
            "delta": {},
            "finish_reason": "stop"
        }],
        "usage": {"prompt_tokens": 0, "completion_tokens": 0, "total_tokens": 0}
    });
    vec![format!("data: {first}"), format!("data: {last}")]
}

fn sse_response(body: String) -> Response {
    let mut resp = Response::new(axum::body::Body::from(body));
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        header::HeaderValue::from_static("text/event-stream; charset=utf-8"),
    );
    resp.headers_mut().insert(
        "x-hermes-security-fence",
        header::HeaderValue::from_static("blocked"),
    );
    resp
}

fn render_stream(ingress: Protocol, model: &str, text: &str) -> Response {
    let lines = canonical_sse_chunks(model, text);
    match ingress {
        Protocol::OpenAiCompletions => {
            let mut body = String::new();
            for line in &lines {
                body.push_str(line);
                body.push_str("\n\n");
            }
            body.push_str("data: [DONE]\n\n");
            sse_response(body)
        }
        Protocol::OpenAiResponses => {
            let mut tr =
                hermes_core_protocol_openai_responses::ingress::ResponsesEgressTranslator::new(
                    model,
                    hermes_core_primitives::time::now_epoch() as u64,
                );
            let mut body = String::new();
            for line in &lines {
                for frame in tr.feed_line(line) {
                    body.push_str(&frame);
                }
            }
            for frame in tr.feed_line("data: [DONE]") {
                body.push_str(&frame);
            }
            sse_response(body)
        }
        Protocol::AnthropicMessages => {
            let mut tr =
                hermes_core_protocol_anthropic_messages::ingress::AnthropicEgressTranslator::new(
                    model,
                );
            let mut body = String::new();
            for line in &lines {
                for frame in tr.feed_line(line) {
                    body.push_str(&frame);
                }
            }
            for frame in tr.feed_line("data: [DONE]") {
                body.push_str(&frame);
            }
            sse_response(body)
        }
        Protocol::Gemini => {
            let mut tr = hermes_core_protocol_gemini::GeminiEgressTranslator::new(model);
            let mut body = String::new();
            for line in &lines {
                for frame in tr.feed_line(line) {
                    body.push_str(&frame);
                }
            }
            for frame in tr.feed_line("data: [DONE]") {
                body.push_str(&frame);
            }
            sse_response(body)
        }
    }
}

/// 供测试直接验证四协议合成响应形态。
#[cfg(test)]
mod tests {
    use super::*;

    async fn body_text(resp: Response) -> String {
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .expect("body");
        String::from_utf8_lossy(&bytes).to_string()
    }

    #[tokio::test]
    async fn non_stream_renders_all_protocols_with_marker() {
        for ingress in [
            Protocol::OpenAiCompletions,
            Protocol::OpenAiResponses,
            Protocol::AnthropicMessages,
            Protocol::Gemini,
        ] {
            let resp = render(ingress, "m", false, false, "blocked by fence");
            assert_eq!(resp.status(), StatusCode::OK);
            assert_eq!(
                resp.headers()
                    .get("x-hermes-security-fence")
                    .and_then(|v| v.to_str().ok()),
                Some("blocked")
            );
            let text = body_text(resp).await;
            assert!(text.contains("blocked by fence"), "{ingress:?}: {text}");
        }
    }

    #[tokio::test]
    async fn stream_renders_non_empty_sse_all_protocols() {
        for ingress in [
            Protocol::OpenAiCompletions,
            Protocol::OpenAiResponses,
            Protocol::AnthropicMessages,
            Protocol::Gemini,
        ] {
            let resp = render(ingress, "m", true, false, "blocked by fence");
            assert_eq!(resp.status(), StatusCode::OK);
            assert_eq!(
                resp.headers()
                    .get(header::CONTENT_TYPE)
                    .and_then(|v| v.to_str().ok()),
                Some("text/event-stream; charset=utf-8")
            );
            let text = body_text(resp).await;
            assert!(text.contains("blocked by fence"), "{ingress:?}: {text}");
            assert!(
                text.contains("completed")
                    || text.contains("message_stop")
                    || text.contains("STOP")
                    || text.contains("[DONE]"),
                "{ingress:?}: {text}"
            );
        }
    }
}
