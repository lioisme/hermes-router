//! PLATINUM_V2 D5 / AC-06:12 向非流式转换黄金矩阵。
//!
//! 四入口(Chat / Responses / Anthropic / Gemini)× 四出口同集合,去掉同协议
//! 四向 = **12 向**。每向断言五类事实不静默丢失:
//! 文本、工具定义、工具调用、工具结果、图片;以及响应侧 usage / stop reason /
//! 工具调用的方言映射(AC-06 的「工具/图片/思考/usage/stop reason」面)。
//!
//! 同协议字节透传(V10)另由 openai-completions 的 raw_body 单测守,本矩阵只测
//! **跨协议结构化转换**。

mod common;
use common::*;
use hermes_core_drivers::wire::openai::ChatCompletionRequest;
use hermes_core_drivers::wire::UnifiedRequest;
use serde_json::{json, Value};

const TEXT: &str = "matrix-hello-42";
const TOOL: &str = "matrix_tool";
const TOOL_OUT: &str = "tool-output-77";
const IMAGE: &str = "data:image/png;base64,bWF0cml4";

fn chat_ingress() -> UnifiedRequest {
    let raw = json!({
        "model": "platform-model",
        "max_tokens": 256,
        "messages": [
            {"role": "system", "content": "be terse"},
            {"role": "user", "content": [
                {"type": "text", "text": TEXT},
                {"type": "image_url", "image_url": {"url": IMAGE}}
            ]},
            {"role": "assistant", "content": null, "tool_calls": [{
                "id": "call_1", "type": "function",
                "function": {"name": TOOL, "arguments": "{\"x\":1}"}
            }]},
            {"role": "tool", "tool_call_id": "call_1", "content": TOOL_OUT}
        ],
        "tools": [{"type": "function", "function": {
            "name": TOOL, "description": "matrix tool",
            "parameters": {"type": "object", "properties": {"x": {"type": "integer"}}}
        }}]
    });
    let req: ChatCompletionRequest = serde_json::from_value(raw).expect("chat fixture");
    UnifiedRequest::from_chat_request(&req).expect("chat decode")
}

fn responses_ingress() -> UnifiedRequest {
    let raw = json!({
        "model": "platform-model",
        "instructions": "be terse",
        "max_output_tokens": 256,
        "input": [
            {"type": "message", "role": "user", "content": [
                {"type": "input_text", "text": TEXT},
                {"type": "input_image", "image_url": IMAGE}
            ]},
            {"type": "function_call", "call_id": "call_1", "name": TOOL, "arguments": "{\"x\":1}"},
            {"type": "function_call_output", "call_id": "call_1", "output": TOOL_OUT}
        ],
        "tools": [{"type": "function", "name": TOOL, "description": "matrix tool",
            "parameters": {"type": "object", "properties": {"x": {"type": "integer"}}}}]
    });
    hermes_core_protocol_openai_responses::ingress::decode_responses_request(&raw)
        .expect("responses decode")
}

fn anthropic_ingress() -> UnifiedRequest {
    let raw = json!({
        "model": "platform-model",
        "max_tokens": 256,
        "system": "be terse",
        "messages": [
            {"role": "user", "content": [
                {"type": "text", "text": TEXT},
                {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "bWF0cml4"}}
            ]},
            {"role": "assistant", "content": [
                {"type": "thinking", "thinking": "plan", "signature": "sig"},
                {"type": "tool_use", "id": "call_1", "name": TOOL, "input": {"x": 1}}
            ]},
            {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "call_1", "content": TOOL_OUT}
            ]}
        ],
        "tools": [{"name": TOOL, "description": "matrix tool",
            "input_schema": {"type": "object", "properties": {"x": {"type": "integer"}}}}]
    });
    hermes_core_protocol_anthropic_messages::ingress::decode_anthropic_request(&raw)
        .expect("anthropic decode")
}

fn gemini_ingress() -> UnifiedRequest {
    let raw = json!({
        "systemInstruction": {"parts": [{"text": "be terse"}]},
        "contents": [
            {"role": "user", "parts": [
                {"text": TEXT},
                {"inlineData": {"mimeType": "image/png", "data": "bWF0cml4"}}
            ]},
            {"role": "model", "parts": [
                {"functionCall": {"name": TOOL, "args": {"x": 1}}}
            ]},
            {"role": "user", "parts": [
                {"functionResponse": {"name": TOOL, "response": {"result": TOOL_OUT}}}
            ]}
        ],
        "tools": [{"functionDeclarations": [{"name": TOOL, "description": "matrix tool",
            "parameters": {"type": "object", "properties": {"x": {"type": "integer"}}}}]}],
        "generationConfig": {"maxOutputTokens": 256, "temperature": 0.2}
    });
    hermes_core_protocol_gemini::ingress::decode_gemini_request(&raw, "platform-model", false)
        .expect("gemini decode")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Dialect {
    Chat,
    Responses,
    Anthropic,
    Gemini,
}

fn ingress(d: Dialect) -> UnifiedRequest {
    match d {
        Dialect::Chat => chat_ingress(),
        Dialect::Responses => responses_ingress(),
        Dialect::Anthropic => anthropic_ingress(),
        Dialect::Gemini => gemini_ingress(),
    }
}

fn egress(d: Dialect, req: &UnifiedRequest) -> Value {
    match d {
        Dialect::Chat => hermes_core_protocol_openai_completions::build_chat_body(req, false)
            .expect("chat build"),
        Dialect::Responses => {
            hermes_core_protocol_openai_responses::build_responses_body(req, false)
                .expect("responses build")
        }
        Dialect::Anthropic => {
            hermes_core_protocol_anthropic_messages::build_anthropic_body(req, false)
                .expect("anthropic build")
        }
        Dialect::Gemini => {
            hermes_core_protocol_gemini::ingress::build_gemini_body(req).expect("gemini build")
        }
    }
}

/// 任意深度的字符串包含(方言字段名不同,统一按「事实是否还在」判)。
fn contains_str(v: &Value, needle: &str) -> bool {
    match v {
        Value::String(s) => s.contains(needle),
        Value::Array(a) => a.iter().any(|x| contains_str(x, needle)),
        Value::Object(m) => m.values().any(|x| contains_str(x, needle)),
        _ => false,
    }
}

fn assert_feature(body: &Value, feature: &str, from: Dialect, to: Dialect) {
    assert!(
        contains_str(body, feature),
        "{from:?} → {to:?}: feature `{feature}` lost; body={body}"
    );
}

#[test]
fn twelve_way_non_stream_matrix_preserves_core_facts() {
    let all = [
        Dialect::Chat,
        Dialect::Responses,
        Dialect::Anthropic,
        Dialect::Gemini,
    ];
    let mut directions = 0;
    for from in all {
        let req = ingress(from);
        for to in all {
            if from == to {
                continue;
            }
            directions += 1;
            let body = egress(to, &req);
            assert_feature(&body, TEXT, from, to);
            assert_feature(&body, TOOL, from, to);
            assert_feature(&body, TOOL_OUT, from, to);
            // 图片:Anthropic/Gemini 用 base64 body,chat/responses 用 data URL。
            assert!(
                contains_str(&body, "bWF0cml4") || contains_str(&body, IMAGE),
                "{from:?} → {to:?}: image lost; body={body}"
            );
            if to != Dialect::Gemini {
                assert!(
                    body.get("model").and_then(Value::as_str) == Some("platform-model"),
                    "{from:?} → {to:?}: model anchor lost; body={body}"
                );
            }
        }
    }
    assert_eq!(directions, 12, "四入口 × 四出口 − 同协议四向 = 12 向");
}

#[test]
fn responses_tool_output_parts_convert_to_anthropic_blocks() {
    let raw = json!({
        "model": "platform-model",
        "input": [
            {"type": "function_call", "call_id": "call_image", "name": TOOL, "arguments": "{\"x\":1}"},
            {"type": "function_call_output", "call_id": "call_image", "output": [
                {"type": "input_text", "text": TOOL_OUT},
                {"type": "input_image", "image_url": IMAGE}
            ]}
        ]
    });
    let mut req = hermes_core_protocol_openai_responses::ingress::decode_responses_request(&raw)
        .expect("Responses tool history decode");
    let body = egress(Dialect::Anthropic, &req);
    assert_eq!(body["messages"][0]["role"], "assistant");
    assert_eq!(body["messages"][0]["content"][0]["type"], "tool_use");
    assert_eq!(body["messages"][0]["content"][0]["id"], "call_image");
    assert_eq!(body["messages"][0]["content"][0]["input"], json!({"x": 1}));
    let result = &body["messages"][1]["content"][0];
    assert_eq!(body["messages"][1]["role"], "user");
    assert_eq!(result["type"], "tool_result");
    assert_eq!(result["tool_use_id"], "call_image");
    assert_eq!(
        result["content"],
        json!([
            {"type": "text", "text": TOOL_OUT},
            {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "bWF0cml4"}}
        ])
    );

    req.messages[1].content = Some(json!(TOOL_OUT));
    assert_eq!(
        egress(Dialect::Anthropic, &req)["messages"][1]["content"][0]["content"],
        TOOL_OUT
    );
}

#[test]
fn response_encoders_map_usage_stop_and_tool_calls() {
    let envelope = json!({
        "id": "cmpl_1",
        "object": "chat.completion",
        "created": 1,
        "model": "platform-model",
        "choices": [{
            "index": 0,
            "message": {
                "role": "assistant",
                "content": TEXT,
                "reasoning_content": "thought",
                "tool_calls": [{
                    "id": "call_1", "type": "function",
                    "function": {"name": TOOL, "arguments": "{\"x\":1}"}
                }]
            },
            "finish_reason": "tool_calls"
        }],
        "usage": {
            "prompt_tokens": 11,
            "completion_tokens": 7,
            "total_tokens": 18,
            "prompt_tokens_details": {"cached_tokens": 3, "cache_write_tokens": 2},
            "completion_tokens_details": {"reasoning_tokens": 2}
        }
    });

    // T11:Egress encode 改 Result(多 choice 显式拒绝);单 choice 用例照常成功。
    let anthropic =
        hermes_core_protocol_anthropic_messages::ingress::encode_anthropic_response(&envelope, "m")
            .expect("single-choice anthropic encode");
    // Anthropic 口径 = 新鲜输入(prompt − cache_read − cache_write)
    assert_eq!(anthropic["usage"]["input_tokens"], 6);
    assert_eq!(anthropic["usage"]["output_tokens"], 7);
    assert_eq!(anthropic["usage"]["cache_read_input_tokens"], 3);
    assert_eq!(anthropic["usage"]["cache_creation_input_tokens"], 2);
    assert_eq!(anthropic["content"][2]["name"], TOOL);
    assert_eq!(anthropic["stop_reason"], "tool_use");

    let responses =
        hermes_core_protocol_openai_responses::ingress::encode_responses_response(&envelope, "m");
    assert_eq!(responses["usage"]["input_tokens"], 11);
    assert_eq!(responses["usage"]["output_tokens"], 7);
    assert_eq!(
        responses["usage"]["output_tokens_details"]["reasoning_tokens"],
        2
    );
    assert_eq!(responses["status"], "completed");
    assert!(contains_str(&responses, TOOL));

    let gemini = hermes_core_protocol_gemini::ingress::encode_gemini_response(&envelope, "m");
    assert_eq!(gemini["usageMetadata"]["promptTokenCount"], 11);
    assert_eq!(gemini["usageMetadata"]["candidatesTokenCount"], 7);
    assert_eq!(gemini["usageMetadata"]["cachedContentTokenCount"], 3);
    assert_eq!(gemini["candidates"][0]["finishReason"], "STOP");
    assert!(contains_str(&gemini, TOOL));
}

fn try_egress(
    d: Dialect,
    request: &UnifiedRequest,
) -> Result<Value, hermes_core_drivers::DriverError> {
    match d {
        Dialect::Chat => hermes_core_protocol_openai_completions::build_chat_body(request, false),
        Dialect::Responses => {
            hermes_core_protocol_openai_responses::build_responses_body(request, false)
        }
        Dialect::Anthropic => {
            hermes_core_protocol_anthropic_messages::build_anthropic_body(request, false)
        }
        Dialect::Gemini => hermes_core_protocol_gemini::build_gemini_body(request),
    }
}

const DIALECTS: [Dialect; 4] = [
    Dialect::Chat,
    Dialect::Responses,
    Dialect::Anthropic,
    Dialect::Gemini,
];

#[test]
fn compatible_extensions_survive_without_foreign_field_leakage() {
    let mut req = responses_ingress();
    req.extra = json!({
        "prompt_cache_key":"explicit-cache", "safety_identifier":"safe-user",
        "foreign_private_extension":{"secret":"not-for-other-wires"},
        "previous_response_id":"resp-foreign", "include":["reasoning.encrypted_content"]
    });
    req.store = Some(true);
    req.metadata = Some(json!({"project":"matrix"}));
    req.session_id = Some("fallback-cache".into());
    for d in DIALECTS {
        let body = egress(d, &req);
        assert!(body.get("foreign_private_extension").is_none());
        assert!(body.get("previous_response_id").is_none());
        assert!(body.get("include").is_none());
        if matches!(d, Dialect::Chat | Dialect::Responses) {
            assert_eq!(body["prompt_cache_key"], "explicit-cache");
            assert_eq!(body["safety_identifier"], "safe-user");
            assert_eq!(body["store"], true);
            assert_eq!(body["metadata"]["project"], "matrix");
        }
        if d == Dialect::Anthropic {
            assert!(body["metadata"].get("project").is_none());
        }
    }
}

#[test]
fn unknown_content_is_never_invented_text_or_silently_dropped() {
    for from in DIALECTS {
        let mut req = ingress(from);
        req.messages[1].content = Some(json!([{"type":"future_native_blob", "payload":{"x":42}}]));
        for to in DIALECTS {
            let error = try_egress(to, &req).unwrap_err();
            assert!(matches!(
                error,
                hermes_core_drivers::DriverError::Unsupported(_)
            ));
            assert!(error.to_string().contains("future_native_blob"));
        }
    }
    // Gemini ingress must retain unknown parts, including a turn that also has text/calls.
    let raw = json!({"contents":[{"role":"model","parts":[
        {"text":"hello"}, {"functionCall":{"name":"f","args":{}}}, {"executableCode":{"code":"1+1"}}
    ]}]});
    let req = hermes_core_protocol_gemini::decode_gemini_request(&raw, "m", false).unwrap();
    for to in DIALECTS {
        if to == Dialect::Gemini {
            assert!(contains_str(&try_egress(to, &req).unwrap(), "1+1"));
        } else {
            assert!(try_egress(to, &req).is_err(), "{to:?}");
        }
    }
    let raw = json!({"model":"m","input":[{"type":"computer_call","call_id":"c","action":{"type":"click"}}]});
    let req =
        hermes_core_protocol_openai_responses::ingress::decode_responses_request(&raw).unwrap();
    for to in DIALECTS {
        if to == Dialect::Responses {
            assert_eq!(try_egress(to, &req).unwrap()["input"][0], raw["input"][0]);
        } else {
            assert!(try_egress(to, &req).is_err(), "{to:?}");
        }
    }
}

#[test]
fn server_tools_are_mapped_only_when_semantics_are_supported() {
    let mut req = chat_ingress();
    req.tools = Some(vec![json!({"type":"web_search"})]);
    assert_eq!(egress(Dialect::Chat, &req)["web_search_options"], json!({}));
    assert_eq!(
        egress(Dialect::Responses, &req)["tools"][0]["type"],
        "web_search"
    );
    assert_eq!(
        egress(Dialect::Anthropic, &req)["tools"][0]["type"],
        "web_search_20250305"
    );
    assert_eq!(
        egress(Dialect::Gemini, &req)["tools"][0]["googleSearch"],
        json!({})
    );
    for tool in [
        json!({"type":"file_search","vector_store_ids":["vs_1"]}),
        json!({"type":"web_search", "allowed_domains":["example.com"]}),
    ] {
        req.tools = Some(vec![tool]);
        for to in DIALECTS {
            assert!(try_egress(to, &req).is_err(), "{to:?}");
        }
    }
    // Anthropic search options and Gemini server tools must survive ingress until rejection.
    let req = hermes_core_protocol_anthropic_messages::ingress::decode_anthropic_request(&json!({
        "model":"m", "max_tokens":20, "messages":[{"role":"user","content":"hi"}],
        "tools":[{"type":"web_search_20250305", "name":"web_search", "blocked_domains":["example.com"]}]
    })).unwrap();
    for to in DIALECTS {
        assert!(try_egress(to, &req).is_err());
    }
    // UNQUADSEPTIUM_V1 B-T3 改判:code-execution 族按方言映射(不再一律拒)——
    // Gemini codeExecution 入站 → 四出口各自原生成形(映射或精确 422 的映射臂)。
    let req = hermes_core_protocol_gemini::decode_gemini_request(
        &json!({
            "contents":[{"role":"user","parts":[{"text":"hi"}]}], "tools":[{"codeExecution":{}}]
        }),
        "m",
        false,
    )
    .unwrap();
    assert_eq!(
        egress(Dialect::Gemini, &req)["tools"][0]["codeExecution"],
        json!({})
    );
    assert_eq!(
        egress(Dialect::Anthropic, &req)["tools"][0]["type"],
        "code_execution_20250522"
    );
    assert_eq!(
        egress(Dialect::Responses, &req)["tools"][0]["type"],
        "code_interpreter"
    );
    assert_eq!(
        egress(Dialect::Chat, &req)["tools"][0]["type"],
        "code_interpreter"
    );
}

#[test]
fn native_unknown_extensions_parts_and_server_tools_pass_through() {
    for to in DIALECTS {
        let mut req = ingress(to);
        let raw = json!({"model":"old", "native_unknown":{"arbitrary":[1,2]},
            "messages":[{"role":"user","content":[{"type":"future_native_blob","payload":42}]}],
            "tools":[{"type":"server_tool_future","configuration":{"x":1}}]});
        req.raw_body = Some(raw.clone());
        let out = egress(to, &req);
        assert_eq!(out["native_unknown"], raw["native_unknown"]);
        assert_eq!(out["messages"], raw["messages"]);
        assert_eq!(out["tools"], raw["tools"]);
    }
}

#[test]
fn tool_result_rich_content_is_not_json_prose() {
    let mut req = anthropic_ingress();
    req.messages.last_mut().unwrap().content = Some(json!([{
        "type":"tool_result", "tool_use_id":"call_1", "content":[{"type":"future_blob","payload":42}]
    }]));
    for to in DIALECTS {
        assert!(try_egress(to, &req).is_err());
    }
}

#[test]
fn audio_parts_map_to_gemini_and_stay_rejected_for_anthropic() {
    // UNQUADSEPTIUM_V1 B-T3:audio 按方言映射 —— Gemini inlineData audio/*;
    // OpenAI 两方言原生逐字;Anthropic 无音频块 → 精确 422(白名单拒)。
    let mut req = chat_ingress();
    req.messages[1].content = Some(json!([
        {"type":"text","text":TEXT},
        {"type":"input_audio","input_audio":{"data":"YXVkaW8","format":"wav"}}
    ]));
    let gemini = egress(Dialect::Gemini, &req);
    assert!(
        contains_str(&gemini, "YXVkaW8"),
        "audio data → gemini; body={gemini}"
    );
    assert!(
        contains_str(&gemini, "audio/wav"),
        "audio mime → gemini; body={gemini}"
    );
    assert!(contains_str(&egress(Dialect::Responses, &req), "YXVkaW8"));
    let error = try_egress(Dialect::Anthropic, &req).unwrap_err();
    assert!(matches!(
        error,
        hermes_core_drivers::DriverError::Unsupported(_)
    ));
    assert!(error.to_string().contains("input_audio"));

    // Gemini 入站音频 → canonical input_audio(mpeg→mp3 别名)→ 出站往返。
    let req = hermes_core_protocol_gemini::decode_gemini_request(
        &json!({
            "contents":[{"role":"user","parts":[{"inlineData":{"mimeType":"audio/mpeg","data":"YXVkaW8"}}]}]
        }),
        "m",
        false,
    )
    .unwrap();
    let chat = egress(Dialect::Chat, &req);
    assert!(
        contains_str(&chat, "YXVkaW8") && contains_str(&chat, "mp3"),
        "gemini audio → chat; body={chat}"
    );
    assert!(contains_str(&egress(Dialect::Gemini, &req), "audio/mpeg"));
}

#[test]
fn file_and_document_parts_map_across_all_dialects() {
    // UNQUADSEPTIUM_V1 B-T3:OpenAI `file` → Anthropic `document` / Gemini
    // inlineData / Responses `input_file`;Anthropic `document` 反向同理;
    // url source 仅 Anthropic 原生承载,其余精确 422。
    let mut req = chat_ingress();
    req.messages[1].content = Some(json!([
        {"type":"text","text":TEXT},
        {"type":"file","file":{"filename":"spec.pdf","file_data":"data:application/pdf;base64,cGRm"}}
    ]));
    let anthropic = egress(Dialect::Anthropic, &req);
    assert_eq!(
        anthropic["messages"][0]["content"][1],
        json!({"type":"document","source":{"type":"base64","media_type":"application/pdf","data":"cGRm"}})
    );
    let gemini = egress(Dialect::Gemini, &req);
    assert!(
        contains_str(&gemini, "cGRm") && contains_str(&gemini, "application/pdf"),
        "file → gemini inlineData; body={gemini}"
    );
    assert!(contains_str(
        &egress(Dialect::Responses, &req),
        "input_file"
    ));

    let mut req = anthropic_ingress();
    // anthropic ingress 把 system 前置为 canonical messages[0],用户消息 = [1]。
    req.messages[1].content = Some(json!([
        {"type":"text","text":TEXT},
        {"type":"document","source":{"type":"base64","media_type":"application/pdf","data":"cGRm"},"title":"spec"}
    ]));
    let chat = egress(Dialect::Chat, &req);
    assert!(
        contains_str(&chat, "cGRm") && contains_str(&chat, "data:application/pdf"),
        "document → chat file; body={chat}"
    );
    assert!(contains_str(&egress(Dialect::Gemini, &req), "cGRm"));
    assert!(contains_str(&egress(Dialect::Responses, &req), "cGRm"));

    let mut req = anthropic_ingress();
    req.messages[1].content = Some(json!([
        {"type":"document","source":{"type":"url","url":"https://example.com/spec.pdf"}}
    ]));
    assert!(try_egress(Dialect::Anthropic, &req).is_ok());
    for to in [Dialect::Chat, Dialect::Responses, Dialect::Gemini] {
        let error = try_egress(to, &req).unwrap_err();
        assert!(
            matches!(error, hermes_core_drivers::DriverError::Unsupported(_)),
            "{to:?}"
        );
    }
}

#[test]
fn code_execution_tools_map_per_dialect() {
    // UNQUADSEPTIUM_V1 B-T3:code-execution 族三方言等价 → 各自原生成形
    // (不再一律拒);配置位不可跨方言承载 → 精确 422(与 search 同纪律)。
    let mut req = chat_ingress();
    req.tools = Some(vec![json!({"type":"code_interpreter"})]);
    assert_eq!(
        egress(Dialect::Chat, &req)["tools"][0]["type"],
        "code_interpreter"
    );
    assert_eq!(
        egress(Dialect::Responses, &req)["tools"][0]["type"],
        "code_interpreter"
    );
    assert_eq!(
        egress(Dialect::Anthropic, &req)["tools"][0]["type"],
        "code_execution_20250522"
    );
    assert_eq!(
        egress(Dialect::Gemini, &req)["tools"][0]["codeExecution"],
        json!({})
    );
    req.tools = Some(vec![
        json!({"type":"code_interpreter","container":{"id":"c_1"}}),
    ]);
    for to in DIALECTS {
        assert!(try_egress(to, &req).is_err(), "{to:?}");
    }
}

async fn count_server(
    response: Value,
    status: axum::http::StatusCode,
) -> (
    String,
    tokio::sync::oneshot::Receiver<(String, axum::http::HeaderMap, Value)>,
    tokio::task::JoinHandle<()>,
) {
    use axum::{extract::Request, response::IntoResponse};
    let (tx, rx) = tokio::sync::oneshot::channel();
    let captured = std::sync::Arc::new(tokio::sync::Mutex::new(Some(tx)));
    let app = axum::Router::new().fallback(move |request: Request| {
        let captured = captured.clone();
        let response = response.clone();
        async move {
            let (parts, body) = request.into_parts();
            let bytes = axum::body::to_bytes(body, 1_048_576).await.unwrap();
            let body = serde_json::from_slice(&bytes).unwrap();
            if let Some(tx) = captured.lock().await.take() {
                let _ = tx.send((parts.uri.to_string(), parts.headers, body));
            }
            (status, axum::Json(response)).into_response()
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (url, rx, task)
}

#[tokio::test]
async fn exact_native_counts_use_correct_endpoints_auth_and_full_prompt() {
    use hermes_core_drivers::{ChannelCredential, OutboundPolicy, Protocol};
    for protocol in [Protocol::AnthropicMessages, Protocol::Gemini] {
        let response = if protocol == Protocol::Gemini {
            json!({"totalTokens":731})
        } else {
            json!({"input_tokens":947})
        };
        let (url, captured, task) = count_server(response, axum::http::StatusCode::OK).await;
        let driver = driver_by_name("custom");
        let credential = ChannelCredential {
            base_url: url,
            api_key: "test-count-key".into(),
            user_agent: "count-test-agent".into(),
            ..Default::default()
        };
        let mut req = chat_ingress();
        req.model = "physical-model".into();
        let count = driver
            .count_tokens(&credential, &req, protocol, &OutboundPolicy::default())
            .await
            .unwrap();
        assert_eq!(
            count,
            if protocol == Protocol::Gemini {
                731
            } else {
                947
            },
            "must use upstream exact value, not chars/4"
        );
        let (path, headers, body) = captured.await.unwrap();
        assert_eq!(headers["user-agent"], "count-test-agent");
        if protocol == Protocol::Gemini {
            assert_eq!(path, "/v1beta/models/physical-model:countTokens");
            assert_eq!(headers["x-goog-api-key"], "test-count-key");
            assert_eq!(
                body["generateContentRequest"]["model"],
                "models/physical-model"
            );
            assert!(contains_str(
                &body["generateContentRequest"]["systemInstruction"],
                "be terse"
            ));
            assert!(contains_str(&body["generateContentRequest"]["tools"], TOOL));
        } else {
            assert_eq!(path, "/v1/messages/count_tokens");
            assert_eq!(headers["x-api-key"], "test-count-key");
            assert_eq!(headers["anthropic-version"], "2023-06-01");
            assert_eq!(body["model"], "physical-model");
            assert!(body.get("max_tokens").is_none());
            assert!(body.get("stream").is_none());
            assert!(contains_str(&body["tools"], TOOL));
            assert_eq!(body["system"], "be terse");
        }
        assert!(contains_str(&body, TEXT));
        task.abort();
    }
}

#[tokio::test]
async fn native_count_zero_errors_and_facade_delegation_are_honest() {
    use hermes_core_drivers::{ChannelCredential, Driver, DriverError, OutboundPolicy, Protocol};
    for protocol in [Protocol::AnthropicMessages, Protocol::Gemini] {
        let field = if protocol == Protocol::Gemini {
            "totalTokens"
        } else {
            "input_tokens"
        };
        for (response, status, expected) in [
            (json!({field:0}), axum::http::StatusCode::OK, "zero"),
            (
                json!({field:4294967296u64}),
                axum::http::StatusCode::OK,
                "parse",
            ),
            (json!({field: -1}), axum::http::StatusCode::OK, "parse"),
            (json!({}), axum::http::StatusCode::OK, "parse"),
            (
                json!({"error":{"message":"count rejected","type":"invalid_request_error"}}),
                axum::http::StatusCode::BAD_REQUEST,
                "upstream",
            ),
        ] {
            let (url, _, task) = count_server(response, status).await;
            let driver = driver_by_name("custom");
            let manifest = driver.manifest();
            let facade = hermes_core_drivers::facade::FacadeDriver::new(driver, manifest);
            let credential = ChannelCredential {
                base_url: url,
                api_key: "test-key".into(),
                ..Default::default()
            };
            let result = facade
                .count_tokens(
                    &credential,
                    &chat_ingress(),
                    protocol,
                    &OutboundPolicy::default(),
                )
                .await;
            match expected {
                "zero" => assert_eq!(result.unwrap(), 0),
                "parse" => assert!(matches!(result, Err(DriverError::ParseResponse(_)))),
                _ => assert!(matches!(
                    result,
                    Err(DriverError::Upstream { status: 400, .. })
                )),
            }
            task.abort();
        }
    }
    let driver = hermes_core_protocol_openai_completions::OpenAIDriver::new(reqwest::Client::new());
    for protocol in [Protocol::OpenAiCompletions, Protocol::OpenAiResponses] {
        assert!(matches!(
            driver
                .count_tokens(
                    &ChannelCredential::default(),
                    &chat_ingress(),
                    protocol,
                    &OutboundPolicy::default()
                )
                .await,
            Err(DriverError::Unsupported(_))
        ));
    }
}

#[tokio::test]
async fn native_count_extensions_are_preserved_without_allowlist_loss() {
    use hermes_core_drivers::{ChannelCredential, OutboundPolicy, Protocol};
    for protocol in [Protocol::AnthropicMessages, Protocol::Gemini] {
        let (url, captured, task) = count_server(
            if protocol == Protocol::Gemini {
                json!({"totalTokens":19})
            } else {
                json!({"input_tokens":23})
            },
            axum::http::StatusCode::OK,
        )
        .await;
        let driver = driver_by_name("custom");
        let credential = ChannelCredential {
            base_url: url,
            api_key: "test-key".into(),
            ..Default::default()
        };
        let mut request = chat_ingress();
        request.model = "physical-model".into();
        let raw = if protocol == Protocol::Gemini {
            json!({"contents":[{"parts":[{"text":"count", "futurePartField":{"x":1}}]}],
                "systemInstruction":{"parts":[{"text":"system"}],"futureSystem":true},
                "generationConfig":{"temperature":0.3,"futureConfig":{"precision":7}},
                "cachedContent":"cachedContents/c1", "futureExtension":{"nested":[1,2,3]}})
        } else {
            json!({"model":"alias", "messages":[{"role":"user","content":[{"type":"text","text":"count","futurePartField":{"x":1}}]}],
                "output_config":{"futureFormat":{"x":1}}, "futureExtension":{"nested":[1,2,3]},
                "max_tokens":200, "stream":true, "temperature":0.3})
        };
        request.raw_body = Some(raw.clone());
        let count = driver
            .count_tokens(&credential, &request, protocol, &OutboundPolicy::default())
            .await
            .unwrap();
        assert_eq!(count, if protocol == Protocol::Gemini { 19 } else { 23 });
        let (_, _, body) = captured.await.unwrap();
        let projected = if protocol == Protocol::Gemini {
            &body["generateContentRequest"]
        } else {
            &body
        };
        assert_eq!(projected["futureExtension"], raw["futureExtension"]);
        if protocol == Protocol::Gemini {
            assert_eq!(projected["generationConfig"], raw["generationConfig"]);
            assert_eq!(projected["contents"], raw["contents"]);
            assert_eq!(projected["cachedContent"], raw["cachedContent"]);
            assert_eq!(projected["systemInstruction"], raw["systemInstruction"]);
        } else {
            assert_eq!(projected["messages"], raw["messages"]);
            assert_eq!(projected["output_config"], raw["output_config"]);
            for key in ["max_tokens", "stream", "temperature"] {
                assert!(projected.get(key).is_none());
            }
        }
        task.abort();
    }
}
