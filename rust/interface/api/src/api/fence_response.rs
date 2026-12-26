//! 安全围栏网关闸与四协议合成响应（FENCE_V1）。
//!
//! 请求在任何上游调用前检查；命中直接返回协议原生模板响应（200），不进入
//! 计费/上游尝试，不记录命中原文。拒绝与提示共用模板回复机制，文案由
//! `hermes_core_drivers::fence` 决定。

use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use hermes_core_drivers::fence::{self, FenceGroups, FencePolicy, FenceRuleSpec, FenceRuntime};
use hermes_core_drivers::wire::UnifiedRequest;
use hermes_core_drivers::Protocol;
use serde_json::{json, Value};

use crate::BusinessState;
#[derive(Default)]
pub struct FenceRuntimeCache {
    inner: std::sync::RwLock<Option<CachedFenceRuntime>>,
}

struct CachedFenceRuntime {
    key: String,
    runtime: Result<std::sync::Arc<FenceRuntime>, String>,
}

impl FenceRuntimeCache {
    fn runtime_for(
        &self,
        snapshot: &hermes_router_platform::db::settings::GatewaySnapshot,
    ) -> Result<std::sync::Arc<FenceRuntime>, String> {
        let rules_raw = snapshot.security_fence_rules.trim();
        let rules_json = if rules_raw.is_empty() {
            serde_json::to_string(&fence::default_rules())
                .map_err(|e| format!("default fence rules: {e}"))?
        } else {
            rules_raw.to_string()
        };
        let template_zh = if snapshot.security_fence_template_zh.trim().is_empty() {
            fence::DEFAULT_TEMPLATE_ZH.to_string()
        } else {
            snapshot.security_fence_template_zh.trim().to_string()
        };
        let template_en = if snapshot.security_fence_template_en.trim().is_empty() {
            fence::DEFAULT_TEMPLATE_EN.to_string()
        } else {
            snapshot.security_fence_template_en.trim().to_string()
        };
        let key = format!(
            "{}\u{1f}{}\u{1f}{}\u{1f}{}",
            rules_json, template_zh, template_en, snapshot.security_fence_defensive_exempt
        );
        {
            let guard = self
                .inner
                .read()
                .unwrap_or_else(|poison| poison.into_inner());
            if let Some(cached) = guard.as_ref() {
                if cached.key == key {
                    return cached.runtime.clone();
                }
            }
        }
        let runtime = serde_json::from_str::<Vec<FenceRuleSpec>>(&rules_json)
            .map_err(|e| format!("fence rules JSON invalid: {e}"))
            .and_then(|rules| {
                FenceRuntime::compile(
                    &rules,
                    &template_zh,
                    &template_en,
                    snapshot.security_fence_defensive_exempt,
                )
                .map_err(|e| e.to_string())
            })
            .map(std::sync::Arc::new);
        let mut guard = self
            .inner
            .write()
            .unwrap_or_else(|poison| poison.into_inner());
        *guard = Some(CachedFenceRuntime {
            key,
            runtime: runtime.clone(),
        });
        runtime
    }
}

/// 阈值常量：模板响应零用量，避免估算计费。
fn canonical_envelope(model: &str, text: &str) -> Value {
    json!({
        "id": "hermes-fence-gateway",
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

/// 请求是否应按围栏拒绝并返回合成响应。
///
/// 默认关闭：全局 `security_fence_enabled=false` 时直接放行（不查库、不扫描）。
/// 开启后按管理员勾选的三个违法违规规则组扫描；平台模型的候选 provider
/// instance 必须显式设置 `config.security_fence=true`（缺省/`false` 不启用）。
/// 查询失败时保守扫描（fail-closed）。模型不存在时由正常路由返回模型错误。
pub(crate) async fn gate(
    app: &BusinessState,
    model: &str,
    unified: &UnifiedRequest,
    streaming: bool,
    ingress: Protocol,
    gemini_json_array: bool,
) -> Option<Response> {
    let snapshot = app.gateway_settings.load();
    if !snapshot.security_fence_enabled {
        return None;
    }
    let policy = FencePolicy::new(
        true,
        FenceGroups {
            malware_creation: snapshot.security_fence_malware,
            fraud_abuse: snapshot.security_fence_fraud_abuse,
            prohibited_material: snapshot.security_fence_prohibited_material,
        },
    );
    if !policy.is_active() {
        return None;
    }
    let runtime = match app.fence_runtime.runtime_for(&snapshot) {
        Ok(runtime) => runtime,
        Err(error) => {
            tracing::error!(%error, model, "security fence runtime config invalid; refusing fail-closed");
            let template = if snapshot.security_fence_template_zh.trim().is_empty() {
                fence::DEFAULT_TEMPLATE_ZH
            } else {
                snapshot.security_fence_template_zh.trim()
            };
            return Some(render(
                ingress,
                model,
                streaming,
                gemini_json_array,
                template,
            ));
        }
    };
    drop(snapshot);
    let enabled = match crate::db::provider_instances::fence_enabled_for_model(&app.pool, model)
        .await
    {
        Ok(enabled) => enabled,
        Err(error) => {
            tracing::warn!(%error, model, "security fence eligibility query failed; scanning fail-closed");
            true
        }
    };
    if !enabled {
        return None;
    }
    let block = runtime.scan_request(unified, policy)?;
    tracing::warn!(
        group = block.group.as_str(),
        rule_id = %block.rule_id,
        model,
        "security fence refused request before upstream"
    );
    Some(render(
        ingress,
        model,
        streaming,
        gemini_json_array,
        &block.template,
    ))
}

/// 按入口方言生成模板响应（非流式 JSON / 流式 SSE）。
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
