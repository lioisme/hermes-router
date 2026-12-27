//! OpenAI 兼容端点(BP §9.1):
//! * `POST /v1/chat/completions` —— model 为虚拟模型名,经 ModelInvoker 强制计费
//! * `GET  /v1/models` —— 当前用户可用虚拟模型
//! * `GET  /v1/usage/logs` / `GET /v1/usage/summary` —— 当前用户日志与汇总(BP §8.3)

use async_stream;
use axum::extract::{FromRequest, Path, Query, Request, State};
use axum::http::header::{HeaderValue, CONTENT_TYPE};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use bytes::Bytes;
use futures::StreamExt;
use hermes_core_drivers::wire::openai::{
    ChatCompletionRequest, ImagesGenerationRequest, ListModelsResponse, Model, SpeechRequest,
    VideoCreateRequest,
};
use hermes_core_drivers::wire::{UnifiedRequest, UnifiedResponse, VideoTask};
use hermes_core_drivers::Protocol;
use hermes_router_platform::error::{
    err_invalid_json, err_missing_content_type, ApiError as WireApiError,
};
use hermes_router_usage_sqlite::UsageSpecExec;
use serde::de::DeserializeOwned;
use serde_json::{json, Value};

use crate::auth::{GatewayAuth, GatewayAuthUser, OptionalGatewayAuth};
use hermes_router_usage_sqlite::spec as usage_spec;

/// IRIDIUM_V1 D4(令⑩):登记簿逐请求读库 ⇒ 错误映射必须 async。
/// 通用组合子:成功穿透,失败经登记簿（文案模板 / 上游透传位）后返回。
async fn with_registry<T>(
    app: &BusinessState,
    outcome: Result<T, GatewayError>,
) -> Result<T, GatewayError> {
    match outcome {
        Ok(v) => Ok(v),
        Err(e) => Err(app.invoker.apply_registry(e).await),
    }
}

use crate::db::virtual_models;
use crate::router::InvokeOutcome;
use crate::utils;
use crate::BusinessState;
use hermes_router_platform::error::GatewayError;
/// DYZPROSIUM_V1 D7（业主令⑥）：SSE 行拼接器 —— 跨 chunk 半行保活。
///
/// 旧形态：每个 chunk 独立 `text.lines()` 逐行喂翻译器，**跨 chunk 切断的
/// 半行事件在 chunk 边界丢失**（上游按 TCP 分段发 `data:` 行是常态而非异常）。
/// 本结构把 chunk 尾巴留在 `buf`，下一 chunk 拼上前缀后再切行；只有遇到
/// 换行（SSE 行边界）才成行，CRLF 归一。
#[derive(Default)]
pub struct SseLineAssembler {
    // RHENIUM_V1 T1.5:字节缓冲 —— UTF-8 只在**整行**成立后解码;旧形态先
    // `from_utf8_lossy` 再拼行,跨 chunk 切断的多字节字符会被替换成 U+FFFD。
    buf: Vec<u8>,
}

const MAX_SSE_LINE_BYTES: usize = 4 * 1024 * 1024;

impl SseLineAssembler {
    /// 吞入一段任意长度的 SSE 字节，返回其中完整行；超长无换行缓冲硬上限 4MiB。
    pub fn feed(&mut self, chunk: &[u8]) -> Vec<String> {
        self.buf.extend_from_slice(chunk);
        let mut out = Vec::new();
        let mut start = 0usize;
        while let Some(rel) = self.buf[start..].iter().position(|&b| b == b'\n') {
            let end = start + rel;
            let mut line = self.buf[start..end].to_vec();
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            out.push(String::from_utf8_lossy(&line).into_owned());
            start = end + 1;
        }
        if start > 0 {
            self.buf.drain(..start);
        }
        if self.buf.len() > MAX_SSE_LINE_BYTES {
            self.buf.clear();
        }
        out
    }

    /// 流结束：冲刷尾部残留（无换行收尾的最后一行也成行）。
    pub fn flush(&mut self) -> Option<String> {
        let rest = String::from_utf8_lossy(&self.buf).trim_end().to_string();
        self.buf.clear();
        (!rest.is_empty()).then_some(rest)
    }
}

#[cfg(test)]
mod sse_line_assembler_tests {
    use super::SseLineAssembler;

    #[test]
    fn half_line_across_chunks_is_kept() {
        let mut a = SseLineAssembler::default();
        let l1 = a.feed(b"data: {\"foo\"");
        assert!(l1.is_empty(), "跨段半行须保留待下一段：{l1:?}");
        let l2 = a.feed(b"\n");
        assert_eq!(l2, vec!["data: {\"foo\""], "半行 + 换行 = 成行");
        let l3 = a.feed(b"data: x\r\ndata: y");
        assert_eq!(l3, vec!["data: x"], "换行成行;尾部无换行者留待下段");
        assert_eq!(a.flush(), Some("data: y".to_string()), "流尾冲刷半行");
    }
}

#[cfg(test)]
mod mask_ip_tests {
    use super::{mask_ip, mask_name, mask_user_agent};

    #[test]
    fn ipv4_keeps_first_two_segments() {
        assert_eq!(mask_ip("203.0.113.5"), "203.0.*.*");
    }

    #[test]
    fn ipv6_keeps_first_three_groups() {
        // 8 组保前 3 组 ⇒ 5 个掩码段
        assert_eq!(mask_ip("2001:db8:1:2:3:4:5:6"), "2001:db8:1:*:*:*:*:*");
    }

    #[test]
    fn short_and_empty_pass_through() {
        assert_eq!(mask_ip(""), "");
        assert_eq!(mask_ip("203.0.113.5"), "203.0.*.*");
        assert_eq!(mask_ip("::1"), "::1");
    }

    #[test]
    fn name_masks_middle_keeping_ends() {
        assert_eq!(mask_name("alice"), "a***e");
        assert_eq!(mask_name("ab"), "**");
        assert_eq!(mask_name("a"), "**");
        assert_eq!(mask_name(""), "");
        // 多字节按 char 计不破字节
        assert_eq!(mask_name("小明王"), "小***王");
    }

    #[test]
    fn user_agent_keeps_head_only() {
        assert_eq!(
            mask_user_agent("Mozilla/5.0 (X11; Linux x86_64)"),
            "Mozilla/***"
        );
        assert_eq!(mask_user_agent(""), "");
    }
}

/// 入口方言直通的 SSE 响应(RHENIUM_V1 T1.1):字节原样转发 —— 不解析、不重组、
/// 不补终帧(终帧由 `wrap_stream` 在非正常收尾时单点补)。
fn raw_sse_response(handle: hermes_core_drivers::wire::StreamHandle) -> Response {
    let stream = handle
        .body
        .map(|item| -> Result<Bytes, axum::Error> { item.map_err(axum::Error::new) });
    let mut resp = axum::response::Response::new(axum::body::Body::from_stream(stream));
    resp.headers_mut().insert(
        CONTENT_TYPE,
        axum::http::HeaderValue::from_static("text/event-stream; charset=utf-8"),
    );
    resp
}

/// OpenAI 方言 JSON 体提取器(BP §11 输入验证):解析/Content-Type/体积失败
/// 一律返回官方错误信封,而非 axum 默认纯文本。
/// 同时保留原始 `Value`(TRANSPARENT_V1 A2):同协议透传驱动据此做字节级转发,
/// 避免 struct 重建丢失别名 / 显式 null / 数值精度 / 键序。
pub struct OpenAiJson<T>(pub T, pub Value);

impl<T, S> FromRequest<S> for OpenAiJson<T>
where
    T: DeserializeOwned,
    S: Send + Sync,
{
    type Rejection = GatewayError;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        let Json(value) = Json::<Value>::from_request(req, state)
            .await
            .map_err(|rej| {
                use axum::extract::rejection::JsonRejection;
                match rej {
                    JsonRejection::JsonSyntaxError(_) => GatewayError::new(
                        StatusCode::BAD_REQUEST,
                        err_invalid_json("malformed JSON in request body"),
                    ),
                    JsonRejection::MissingJsonContentType(_) => {
                        GatewayError::new(StatusCode::BAD_REQUEST, err_missing_content_type())
                    }
                    JsonRejection::BytesRejection(r) => {
                        if r.status() == StatusCode::PAYLOAD_TOO_LARGE {
                            GatewayError::new(
                                StatusCode::PAYLOAD_TOO_LARGE,
                                WireApiError::new(
                                    "Request body was too large.",
                                    hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
                                ),
                            )
                        } else {
                            GatewayError::new(
                                StatusCode::BAD_REQUEST,
                                err_invalid_json("request body could not be buffered"),
                            )
                        }
                    }
                    other => {
                        tracing::error!(error = ?other, "unexpected json rejection");
                        GatewayError::server()
                    }
                }
            })?;
        // UNQUADPENTIUM_V1 令⑦:单树化 —— typed 结构借 `&Value` 解析,消除
        // 旧 `value.clone()` 的第二棵树(8MB 上限体最坏 ~4 份表示 → 2 份;
        // 多模态 base64 大体同源受益)。raw_body 语义不变(TRANSPARENT_V1 A2)。
        let t = T::deserialize(&value).map_err(|e| {
            GatewayError::new(StatusCode::BAD_REQUEST, err_invalid_json(&e.to_string()))
        })?;
        Ok(OpenAiJson(t, value))
    }
}

/// 会话标识归一(PLATINUM_V2 D7 / AC-11):六类头优先,其次 body
/// `metadata.session_id`。只认客户端自述值;None = 不注入缓存键。
fn session_id_of(headers: &HeaderMap, body: Option<&Value>) -> Option<String> {
    utils::session_id_from_headers(headers).or_else(|| {
        body.and_then(|b| b.pointer("/metadata/session_id"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty() && s.len() <= 128)
            .map(str::to_string)
    })
}

/// POST /v1/chat/completions(BP §9.2 示例契约)
pub async fn chat_completions(
    State(app): State<BusinessState>,
    auth: GatewayAuth,
    ip: crate::client_ip::ClientIp,
    uri: axum::http::Uri,
    headers: HeaderMap,
    OpenAiJson(body, raw): OpenAiJson<ChatCompletionRequest>,
) -> Result<Response, GatewayError> {
    // SAMARIUM_V1 D6(业主要求⑤):逐协议启停门禁 —— 停用协议的推理入口
    // 结构性 404(404 而非 403:入口面不存在,与「未注册路由」同语义)。
    // CURIUM D6(CU-13):门禁读热路径设置快照(零回源;admin 写后热交换)。
    if !app
        .gateway_settings
        .load()
        .protocol_enabled("openai-completions")
    {
        return Err(GatewayError::not_found(
            WireApiError::new(
                "this protocol ingress is disabled by the administrator",
                hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
            )
            .with_code("protocol_disabled"),
        ));
    }
    // TRANSPARENT_V1 A1:不再拒绝未知参数 —— 上游一切功能(思考链 reasoning /
    // thinking、top_k、chat_template_kwargs、provider 私有参数等)经 `extra`
    // flatten 与 raw_body 字节级透传原样送达上游,网关零损耗。仅保留结构校验。
    body.validate().map_err(wire_api_err)?;
    let mut unified = UnifiedRequest::from_chat_request(&body).map_err(wire_api_err)?;
    unified.session_id = session_id_of(&headers, Some(&raw));
    unified.raw_body = Some(raw);
    // RHENIUM_V1 T2.1/T2.2:宿主白名单化的客户端协议头与 query 随请求下行。
    unified.forward_headers = utils::forward_headers(&headers);
    unified.forward_query = utils::forward_query(&uri);
    let rid = utils::request_id_from_headers(&headers);
    if let Some(resp) = crate::api::fence_response::gate(
        &app,
        &body.model,
        &unified,
        unified.stream,
        Protocol::OpenAiCompletions,
        false,
    )
    .await
    {
        return Ok(resp);
    }

    match with_registry(
        &app,
        app.invoker
            .invoke_virtual_model(
                &auth.user_id,
                &ip.0,
                // GERMANIUM_V1 D1(V156):客户端 UA 随行落账(截断在提取点)。
                &utils::user_agent_from_headers(&headers),
                // SELENIUM_V1 D5(V177):受理腿路径随行落账
                "/v1/chat/completions",
                auth.api_key_id,
                &body.model,
                &unified,
                &rid,
                // CALIBER_V1 D5:chat 入口方言 = openai-completions(原生协议门禁依据)
                Protocol::OpenAiCompletions,
            )
            // HYDRARGYUM_V1 D6(令③):登记簿文案模板 / 上游透传位在**客户端响应出口**消费
            .await,
    )
    .await?
    {
        InvokeOutcome::Json(resp) => {
            if let Some(blocked) = crate::api::fence_response::output_gate(
                &app,
                &body.model,
                &serde_json::to_string(&*resp).unwrap_or_default(),
                Protocol::OpenAiCompletions,
                false,
            )
            .await
            {
                return Ok(blocked);
            }
            let enabled = app.gateway_settings.load().expose_upstream_model;
            Ok(with_upstream_model_header(
                enabled,
                &resp,
                Json(build_chat_response(&resp, &body.model)).into_response(),
            ))
        }
        InvokeOutcome::Stream(handle) => {
            let handle = match crate::api::fence_response::guard_stream(
                &app,
                &body.model,
                handle,
                Protocol::OpenAiCompletions,
            )
            .await
            {
                Ok(handle) => handle,
                Err(response) => return Ok(response),
            };
            // 字节级透传驱动产出的 OpenAI 形态 SSE(计费 tee 已在 invoker 内绑定)
            // INDIUM_V1 D5(V214):Cache-Control 与 X-Accel-Buffering 由 `web.rs`
            // 的 security_headers 中间件**唯一**声明;`Connection: keep-alive` 是
            // 逐跳头,HTTP/2 下属禁发字段(RFC 9110 §8.2.3),连接管理归 hyper。
            Ok(raw_sse_response(handle))
        }
    }
}

/// UnifiedResponse → OpenAI chat.completion 信封(BP §9.2 响应示例)。
///
/// 无损路径(FULL_V1 D5/T1.2):驱动携带上游完整信封时原样直返,仅把 `model`
/// 改写为虚拟模型名 —— 多候选(n>1)、logprobs、refusal、audio、usage 细节全部
/// 保真。仅当信封缺失(异常上游)时回退到单 choice 重建。
/// CADMIUM_V1 R8(V-007):上游**自报**身份经响应头回显(`X-Upstream-Model`)。
///
/// 三条纪律:① body 恒为客户端请求名(V117 不破)—— 头是**附加**事实,不是替代;
/// ② 缺省停用(`expose_upstream_model` = false):多租户/转售形态下「谁在应答」是经营信息;
/// ③ 头值经 `HeaderValue::from_str` 校验 —— 上游自报串是**外部输入**,不合法即不携,
///    绝不 panic 也不注入。
fn with_upstream_model_header(
    enabled: bool,
    resp: &UnifiedResponse,
    mut out: axum::response::Response,
) -> axum::response::Response {
    if !enabled {
        return out;
    }
    // GERMANIUM_V1 D2:列侧「上游自报模型」按令退役;响应头是**附加事实**而非
    // 使用记录指标(ADR-GE2 的窄刀口)⇒ 取值就地从保真信封读,零跨模块助手。
    let name = resp
        .envelope
        .as_ref()
        .and_then(|e| e.get("model"))
        .and_then(Value::as_str)
        .map(str::to_string);
    if let Some(name) = name {
        if let Ok(v) = axum::http::HeaderValue::from_str(&name) {
            out.headers_mut()
                .insert(axum::http::HeaderName::from_static("x-upstream-model"), v);
        }
    }
    out
}

/// UNBITRIUM_V1 D2(业主令②③):原生非流式应答直传体。
///
/// 判据 = 驱动保留了原始上游 JSON 且其方言 == 本次入口方言。命中时只把
/// 模型标识改写为客户端请求名(Responses/Anthropic 的 `model`、Gemini 的
/// `modelVersion`),其余字段逐字节保真 —— annotations / 原生 output item /
/// incomplete_details / 自定义工具输出不再经 chat envelope 往返丢失。
fn native_envelope_for(
    resp: &UnifiedResponse,
    ingress: Protocol,
    requested_model: &str,
) -> Option<Value> {
    if resp.native_protocol != Some(ingress) {
        return None;
    }
    let mut v = resp.raw_envelope.clone()?;
    let obj = v.as_object_mut()?;
    match ingress {
        Protocol::OpenAiResponses | Protocol::AnthropicMessages => {
            obj.insert("model".into(), json!(requested_model));
        }
        Protocol::Gemini => {
            obj.insert("modelVersion".into(), json!(requested_model));
        }
        Protocol::OpenAiCompletions => {}
    }
    Some(v)
}

pub fn build_chat_response(resp: &UnifiedResponse, requested_model: &str) -> Value {
    let envelope = resp.envelope.clone().unwrap_or(Value::Null);
    if envelope.get("choices").is_some_and(Value::is_array) {
        let mut full = envelope;
        full["model"] = json!(requested_model);
        if full
            .get("object")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .is_empty()
        {
            full["object"] = json!("chat.completion");
        }
        return full;
    }
    let id = envelope
        .get("id")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("chatcmpl-{}", uuid::Uuid::new_v4().simple()));
    let created = envelope
        .get("created")
        .and_then(Value::as_i64)
        .filter(|c| *c > 0)
        .unwrap_or_else(|| chrono::Utc::now().timestamp());
    let model = envelope
        .get("model")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or(requested_model);
    let has_tool_calls = resp
        .tool_calls
        .as_ref()
        .and_then(Value::as_array)
        .is_some_and(|a| !a.is_empty());
    let message = if has_tool_calls {
        json!({
            "role": "assistant",
            "content": if resp.content.is_empty() { Value::Null } else { json!(resp.content) },
            "tool_calls": resp.tool_calls,
        })
    } else {
        json!({ "role": "assistant", "content": resp.content })
    };
    json!({
        "id": id,
        "object": "chat.completion",
        "created": created,
        "model": model,
        "choices": [{
            "index": 0,
            "message": message,
            "logprobs": null,
            "finish_reason": resp.finish_reason.clone().unwrap_or_else(|| "stop".into()),
        }],
        "usage": {
            "prompt_tokens": resp.prompt_tokens,
            "completion_tokens": resp.completion_tokens,
            "total_tokens": resp.total_tokens(),
        },
        "system_fingerprint": envelope.get("system_fingerprint").cloned().unwrap_or(Value::Null),
    })
}

/// POST /v1/images/generations(PORTAL_V1 §7.1):OpenAI Images 透传,
/// model 为平台模型名;强制计费与计量经 `ModelInvoker::invoke_images`。
pub async fn images_generations(
    State(app): State<BusinessState>,
    auth: GatewayAuth,
    ip: crate::client_ip::ClientIp,
    headers: HeaderMap,
    OpenAiJson(body, _raw): OpenAiJson<ImagesGenerationRequest>,
) -> Result<Response, GatewayError> {
    // HYDRARGYUM_V1 D8(第七十次业主令① / 审计 V-011):逐协议启停门禁补齐 ——
    // 本端点此前**无**开关(管理员停用该方言入口无效),四端点准入因此不同构。
    // 语义与其余三入口逐字一致:停用 = 404(入口面不存在,与「未注册路由」同义)。
    if !app
        .gateway_settings
        .load()
        .protocol_enabled("openai-images")
    {
        return Err(GatewayError::not_found(
            WireApiError::new(
                "this protocol ingress is disabled by the administrator",
                hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
            )
            .with_code("protocol_disabled"),
        ));
    }
    // 推理端点限流(HARDEN_V1 T3.1/D3,同 chat/completions)
    // TRANSPARENT_V1 A1:未知参数不再拒绝,经 `extra` flatten 原样透传上游
    // (gpt-image-1 的 background/output_format/output_compression/moderation 等)
    body.validate().map_err(wire_api_err)?;
    let rid = utils::request_id_from_headers(&headers);
    let envelope = with_registry(
        &app,
        app.invoker
            .invoke_images(
                &auth.user_id,
                &ip.0,
                // GERMANIUM_V1 D1(V156):客户端 UA 随行落账(截断在提取点)。
                &utils::user_agent_from_headers(&headers),
                // SELENIUM_V1 D5(V177):受理腿路径随行落账
                "/v1/images/generations",
                auth.api_key_id,
                &body.model,
                &body,
                &rid,
                // CALIBER_V1 D5/D6:images 入口方言 = openai-completions
                Protocol::OpenAiCompletions,
            )
            // HYDRARGYUM_V1 D6(令③):登记簿文案模板 / 上游透传位在客户端响应出口消费
            .await,
    )
    .await?;
    // 上游信封原样透传(Images 响应无 model 字段,无需改写)
    Ok(Json(envelope).into_response())
}

/// POST /v1/audio/speech — standard OpenAI TTS; binary response.
pub async fn audio_speech(
    State(app): State<BusinessState>,
    auth: GatewayAuth,
    ip: crate::client_ip::ClientIp,
    headers: HeaderMap,
    OpenAiJson(body, _raw): OpenAiJson<SpeechRequest>,
) -> Result<Response, GatewayError> {
    if !app
        .gateway_settings
        .load()
        .protocol_enabled("openai-speech")
    {
        return Err(ingress_disabled());
    }
    body.validate().map_err(wire_api_err)?;
    let rid = utils::request_id_from_headers(&headers);
    let audio = with_registry(
        &app,
        app.invoker
            .invoke_speech(
                &auth.user_id,
                &ip.0,
                &utils::user_agent_from_headers(&headers),
                "/v1/audio/speech",
                auth.api_key_id,
                &body.model,
                &body,
                &rid,
            )
            .await,
    )
    .await?;
    Ok(binary_response(
        audio.content_type,
        audio.bytes,
        "audio/mpeg",
    ))
}

/// RHENIUM_V1 T4.1:原样中继四腿的共用骨架。
///
/// 只做三件事:取 model(路由用)、把原始体与 content-type 交给 invoker、
/// 把上游字节与 content-type 原样下发。不解析业务字段、不重编码。
async fn raw_media(
    app: BusinessState,
    auth: GatewayAuth,
    ip: crate::client_ip::ClientIp,
    headers: HeaderMap,
    body: axum::body::Bytes,
    op: hermes_core_drivers::EgressOp,
    path: &'static str,
) -> Result<Response, GatewayError> {
    if !app
        .gateway_settings
        .load()
        .protocol_enabled("openai-completions")
    {
        return Err(ingress_disabled());
    }
    let content_type = headers
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_string();
    if content_type.is_empty() {
        return Err(GatewayError::bad_request(
            "missing content-type for this media endpoint",
        ));
    }
    let model = crate::router::invoke::media::raw_model_of(&body, &content_type)
        .ok_or_else(|| GatewayError::bad_request("request body must carry a 'model' field"))?;
    let request = hermes_core_drivers::wire::RawMediaRequest { body, content_type };
    let rid = utils::request_id_from_headers(&headers);
    let response = with_registry(
        &app,
        app.invoker
            .invoke_raw_media(
                &auth.user_id,
                &ip.0,
                &utils::user_agent_from_headers(&headers),
                path,
                auth.api_key_id,
                &model,
                op,
                &request,
                &rid,
            )
            .await,
    )
    .await?;
    // 回程 model 回显客户端请求名(物理锚不出网关);非 JSON 原样。
    let bytes = match response.content_type.as_deref() {
        Some(ct) if ct.to_ascii_lowercase().contains("json") => {
            match serde_json::from_slice::<Value>(&response.bytes) {
                Ok(mut v) if v.get("model").is_some() => {
                    v["model"] = json!(model);
                    Bytes::from(serde_json::to_vec(&v).unwrap_or_default())
                }
                _ => response.bytes,
            }
        }
        _ => response.bytes,
    };
    Ok(binary_response(
        response.content_type,
        bytes,
        "application/octet-stream",
    ))
}

/// POST /v1/audio/transcriptions — multipart 原样中继。
pub async fn audio_transcriptions(
    State(app): State<BusinessState>,
    auth: GatewayAuth,
    ip: crate::client_ip::ClientIp,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Result<Response, GatewayError> {
    raw_media(
        app,
        auth,
        ip,
        headers,
        body,
        hermes_core_drivers::EgressOp::Transcription,
        "/v1/audio/transcriptions",
    )
    .await
}

/// POST /v1/audio/translations — multipart 原样中继。
pub async fn audio_translations(
    State(app): State<BusinessState>,
    auth: GatewayAuth,
    ip: crate::client_ip::ClientIp,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Result<Response, GatewayError> {
    raw_media(
        app,
        auth,
        ip,
        headers,
        body,
        hermes_core_drivers::EgressOp::Translation,
        "/v1/audio/translations",
    )
    .await
}

/// POST /v1/rerank — JSON 原样中继。
pub async fn rerank(
    State(app): State<BusinessState>,
    auth: GatewayAuth,
    ip: crate::client_ip::ClientIp,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Result<Response, GatewayError> {
    raw_media(
        app,
        auth,
        ip,
        headers,
        body,
        hermes_core_drivers::EgressOp::Rerank,
        "/v1/rerank",
    )
    .await
}

/// POST /v1/images/edits — multipart 原样中继。
pub async fn image_edits(
    State(app): State<BusinessState>,
    auth: GatewayAuth,
    ip: crate::client_ip::ClientIp,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Result<Response, GatewayError> {
    raw_media(
        app,
        auth,
        ip,
        headers,
        body,
        hermes_core_drivers::EgressOp::ImageEdit,
        "/v1/images/edits",
    )
    .await
}

/// POST /v1/videos — create an async video task (billed once at submit).
pub async fn videos_create(
    State(app): State<BusinessState>,
    auth: GatewayAuth,
    ip: crate::client_ip::ClientIp,
    headers: HeaderMap,
    OpenAiJson(body, _raw): OpenAiJson<VideoCreateRequest>,
) -> Result<Response, GatewayError> {
    if !app
        .gateway_settings
        .load()
        .protocol_enabled("openai-videos")
    {
        return Err(ingress_disabled());
    }
    if body.model.trim().is_empty() || body.prompt.trim().is_empty() {
        return Err(
            GatewayError::bad_request("video requests require non-empty model and prompt")
                .with_code("invalid_video_request"),
        );
    }
    let rid = utils::request_id_from_headers(&headers);
    let task = with_registry(
        &app,
        app.invoker
            .invoke_video_create(
                &auth.user_id,
                &ip.0,
                &utils::user_agent_from_headers(&headers),
                "/v1/videos",
                auth.api_key_id,
                &body.model,
                &body,
                &rid,
            )
            .await,
    )
    .await?;
    let payload = video_payload(&format!("video_{rid}"), &task, &body);
    Ok(Json(payload).into_response())
}

/// GET /v1/videos/{id} — refresh an in-flight task once, then return the snapshot.
pub async fn videos_get(
    State(app): State<BusinessState>,
    auth: GatewayAuth,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Response, GatewayError> {
    if !app
        .gateway_settings
        .load()
        .protocol_enabled("openai-videos")
    {
        return Err(ingress_disabled());
    }
    let payload = with_registry(
        &app,
        app.invoker
            .invoke_video_query(
                &auth.user_id,
                &utils::user_agent_from_headers(&headers),
                &id,
            )
            .await,
    )
    .await?;
    Ok(Json(payload).into_response())
}

/// GET /v1/videos/{id}/content — proxy the completed MP4.
pub async fn videos_content(
    State(app): State<BusinessState>,
    auth: GatewayAuth,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Response, GatewayError> {
    if !app
        .gateway_settings
        .load()
        .protocol_enabled("openai-videos")
    {
        return Err(ingress_disabled());
    }
    let content = with_registry(
        &app,
        app.invoker
            .invoke_video_content(
                &auth.user_id,
                &utils::user_agent_from_headers(&headers),
                &id,
            )
            .await,
    )
    .await?;
    Ok(binary_response(
        content.content_type,
        content.bytes,
        "video/mp4",
    ))
}

fn ingress_disabled() -> GatewayError {
    GatewayError::not_found(
        WireApiError::new(
            "this protocol ingress is disabled by the administrator",
            hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
        )
        .with_code("protocol_disabled"),
    )
}

fn binary_response(content_type: Option<String>, bytes: Bytes, fallback: &'static str) -> Response {
    let value = content_type
        .as_deref()
        .and_then(|value| HeaderValue::from_str(value).ok())
        .unwrap_or_else(|| HeaderValue::from_static(fallback));
    let mut response = Response::new(axum::body::Body::from(bytes));
    response.headers_mut().insert(CONTENT_TYPE, value);
    response
}

fn video_payload(id: &str, task: &VideoTask, request: &VideoCreateRequest) -> Value {
    json!({
        "id": id,
        "object": "video",
        "created_at": task.created_at.unwrap_or_else(hermes_core_primitives::time::now_epoch),
        "status": task.status.as_str(),
        "model": task.model.clone().unwrap_or_else(|| request.model.clone()),
        "progress": task.progress,
        "seconds": task.seconds.or(request.seconds),
        "size": task.size.clone().or_else(|| request.size.clone()),
        "error": task.error,
        "completed_at": task.completed_at,
    })
}

/// POST /v1/embeddings(MENDELEVIUM_V1 D8 / MD-G4 / 令⑪「主流 REST API」)。
///
/// OpenAI 兼容 Embeddings 透传腿:入口方言 = **openai-completions**(同协议
/// 开关;停用 = 404 `protocol_disabled`,与四入口同构)。请求体原样保真
/// (未知参数经 `Value` 直传,零白名单);`model` 必填(空 = 400
/// `invalid_embeddings_request`)。计费 = 上游 `usage.prompt_tokens` × 平台
/// 模型输入价(token 统一轨道;无 usage = 0 成本语义,不猜)。
pub async fn embeddings(
    State(app): State<BusinessState>,
    auth: GatewayAuth,
    ip: crate::client_ip::ClientIp,
    headers: HeaderMap,
    OpenAiJson(body, _raw): OpenAiJson<Value>,
) -> Result<Response, GatewayError> {
    if !app
        .gateway_settings
        .load()
        .protocol_enabled("openai-completions")
    {
        return Err(GatewayError::not_found(
            WireApiError::new(
                "this protocol ingress is disabled by the administrator",
                hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
            )
            .with_code("protocol_disabled"),
        ));
    }
    let model = body
        .get("model")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if model.is_empty() {
        return Err(
            GatewayError::bad_request("model is required").with_code("invalid_embeddings_request")
        );
    }
    let rid = utils::request_id_from_headers(&headers);
    let envelope = with_registry(
        &app,
        app.invoker
            .invoke_embeddings(
                &auth.user_id,
                &ip.0,
                &utils::user_agent_from_headers(&headers),
                "/v1/embeddings",
                auth.api_key_id,
                &model,
                &body,
                &rid,
            )
            .await,
    )
    .await?;
    Ok(Json(envelope).into_response())
}

/// GET /v1/models:模型目录(TOPAZ_V1 D2 / 不变量 V303;V16 整体退役)。
///
/// 唯一规则,零配置位:**全用户可见全部可服务平台模型** —— 可见集 ≡ 可服务集
/// = `is_active = 1` ∧ 此刻有活跃腿。**零订阅门槛**(业主令②「全用户可调用全
/// 平台模型」):订阅角色由「目录准入」改为「包含额度 + 按量计费」(D1),
/// 授权层零计费语义。防「广告死模型」的等价锚 = 「可见 ≡ 可服务」(非删除),
/// 零腿模型仍被 `routable_virtual_model_ids` 剔除(CADMIUM R2/V140)。
///
/// 呈现面维持 VERTEX_V1 D1/D2 口径:出参 = 官方 Model 四字段,零协议/模态
/// 元数据、零条目过滤(V9 能力无关;`created` 取模型创建时刻 epoch,VX-2a)。
///
/// STRONTIUM_V1 D6(V366,业主令⑦):提取器换 [`OptionalGatewayAuth`] ——
/// 总闸 `models_public`(071 播种 false = 出厂关):关态匿名 → 401 缺凭证文案
/// (与原强制鉴权逐字节兼容);开态匿名放行,可见集 = 登录用户同谓词
/// (`is_tester=false` 档:匿名无身份,测试档隐藏语义沿用「非测试人员」口径)。
/// 有凭证仍按原语义解析(JWT ∨ sk- 密钥);坏凭证恒 401 fail-closed。
pub async fn list_models(
    State(app): State<BusinessState>,
    auth: OptionalGatewayAuth,
) -> Result<Json<ListModelsResponse>, GatewayError> {
    let user_id = ensure_models_access(&app.gateway_settings, auth.0.as_ref()).await?;
    // COBALT_V1 D14(V355):测试档模型对非测试人员隐藏(目录 ≡ 可调);
    // 匿名腿 user_id = None ⇒ is_tester 恒 false(非测试人员口径)。
    let is_tester = match &user_id {
        Some(uid) => crate::db::user_is_tester(&app.pool, uid).await,
        None => false,
    };
    let vms = catalog_virtual_models(&app.pool, is_tester).await?;
    let owned_by = catalog_owner(&app.gateway_settings).await?;
    Ok(Json(ListModelsResponse {
        object: "list".to_string(),
        data: vms
            .into_iter()
            .map(|vm| Model {
                id: vm.name,
                object: "model".to_string(),
                created: vm.created_at.epoch(),
                owned_by: owned_by.clone(),
            })
            .collect(),
    }))
}

/// 模型目录两面(`/v1/models` ∨ `/v1/catalog/models`)的访问闸单源(V366):
/// 有凭证 → 原样放行(返回 user_id);无凭证 → 总闸 `models_public` 判定,
/// 关 = 401 缺凭证文案(逐字节兼容强制鉴权现状,不泄露公开面存在),
/// 开 = 匿名放行。坏凭证在提取器已 fail-closed,此处不可达。
pub(crate) async fn ensure_models_access(
    snapshot: &arc_swap::ArcSwap<hermes_router_platform::db::settings::GatewaySnapshot>,
    auth: Option<&GatewayAuthUser>,
) -> Result<Option<String>, GatewayError> {
    match auth {
        Some(gw) => Ok(Some(gw.user_id.clone())),
        None => {
            if !snapshot.load().models_public {
                return Err(GatewayError::unauthorized(
                    hermes_router_platform::error::err_invalid_api_key(
                        "you didn't provide an api key. you need to provide your api key in an \
                         authorization header using bearer auth (i.e. authorization: bearer \
                         YOUR_KEY).",
                    ),
                ));
            }
            Ok(None)
        }
    }
}

/// 目录 `owned_by` 单源(VANTAGE D10 / FIND-02):取运行时
/// `system_settings.brand_name`,ASCII 品牌 slug 化为小写标识形态(OpenAI 族
/// 惯例);slug 为空(纯中文品牌等)即原样回传 —— 该字段本就是自由串。
async fn catalog_owner(
    snapshot: &arc_swap::ArcSwap<hermes_router_platform::db::settings::GatewaySnapshot>,
) -> Result<String, GatewayError> {
    let brand = snapshot.load().brand_name.clone();
    let slug: String = brand
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .flat_map(char::to_lowercase)
        .collect();
    Ok(if slug.is_empty() {
        brand.trim().to_string()
    } else {
        slug
    })
}

/// GET /v1/usage/logs:当前用户调用日志(BP §8.3,支持时间/模型筛选;
/// UTC_UI_V1 W4:from/to 按 `tz_offset_minutes` 偏移后的本地日切界;
/// ZENITH_V1 D9:status 闭集筛选;FERRUM_V1 D8:direction 方向维)。
#[derive(Debug, Default, serde::Deserialize)]
pub struct UsageQuery {
    pub virtual_model: Option<String>,
    // SELENIUM_V1 D6(V178):UTC epoch 整数秒(`to` 排他)
    pub from: Option<String>,
    pub to: Option<String>,
    pub tz_offset_minutes: Option<i32>,
    /// DA-04:切换点日程(升序 `epoch:offset` 逗号串;缺省 = 恒定偏移 = 旧契约不变)
    #[serde(default)]
    pub tz_transitions: Option<String>,
    pub status: Option<String>,
    /// FERRUM_V1 D8(令⑨⑫):`consumed`(缺省)| `produced` | `all` —— 账单方向维;
    /// 非法值 400 `invalid_direction`(不猜)。
    pub direction: Option<String>,
    pub page: Option<u32>,
    pub page_size: Option<u32>,
    /// CURIUM CU-26(令⑤):append-only 游标分页 —— `id < after_id`(与排序同序,
    /// 零 offset 漂移;与 page 并存 = 游标优先)。响应出 `next_after_id`。
    #[serde(default)]
    pub after_id: Option<i64>,
}

/// 方向维解析(FERRUM_V1 D8 立法;WO-151 业主令②改判缺省)。
///
/// **ZINC_V1 D2b**:提升为 crate 内共用 —— 管理端台账的 `direction` 入参走**同一把
/// 尺**(闭集解析 + `invalid_direction` 400),禁第二份解析器。
/// **WO-151(业主令②)**:缺省 = **全量** —— 模型调用记录统计所有调用,与
/// 调用模型/消费模型类型无关(类型 = 性质标注);旧「缺省消费」口径退役。
pub(crate) fn parse_direction(raw: Option<&str>) -> Result<usage_spec::Direction, GatewayError> {
    match raw {
        None => Ok(usage_spec::Direction::All),
        Some(s) => usage_spec::Direction::parse(s).ok_or_else(|| {
            GatewayError::bad_request("direction must be consumed, produced, called or all")
                .with_code("invalid_direction")
        }),
    }
}

/// 方向维解析（缺省 = **全量**）—— 管理端专用（ZINC_V1 D2b）。
///
/// 与 [`parse_direction`] 现同缺省（均为全量,WO-151 业主令②）;保留具名包装
/// 作为管理端调用点的语义标注。闭集与错误码同源（非法值 400
/// `invalid_direction`，不猜）。
pub(crate) fn parse_direction_all_default(
    raw: Option<&str>,
) -> Result<usage_spec::Direction, GatewayError> {
    match raw {
        None => Ok(usage_spec::Direction::All),
        Some(s) => parse_direction(Some(s)),
    }
}

/// /v1 域 virtual_model 名称解析(目录域内;未知名称 404)。
async fn resolve_vm_id_for_user(
    app: &BusinessState,
    user_id: &str,
    name: Option<&str>,
) -> Result<Option<i64>, GatewayError> {
    match name {
        Some(name) => {
            let is_tester = crate::db::user_is_tester(&app.pool, user_id).await;
            let vms = catalog_virtual_models(&app.pool, is_tester).await?;
            match vms.into_iter().find(|vm| vm.name == name) {
                Some(vm) => Ok(Some(vm.id)),
                // ORION_V1 D14:文案 settings 化(与推理入口同键同默认)
                None => {
                    let message = crate::db::settings::rendered_error_message(
                        &app.pool,
                        crate::db::settings::KEY_ERROR_MODEL_NOT_FOUND,
                        &[("model", name.to_string())],
                    )
                    .await;
                    Err(GatewayError::new(
                        axum::http::StatusCode::NOT_FOUND,
                        WireApiError::new(
                            message,
                            hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
                        )
                        .with_param("model")
                        .with_code(hermes_router_platform::error::ERROR_CODE_MODEL_NOT_FOUND),
                    ))
                }
            }
        }
        None => Ok(None),
    }
}

/// 用户域用量行的**白名单投影**(STRATUM_V1 D3,业主要求③「弹窗显示完整数据」的边界)。
///
/// 明细行 DTO 与管理端共用一份仓储读型(含上游归因与内部编号),旧 `/v1` 腿直接
/// 序列化整个结构体 ⇒ 把 `channel_id` / `credential_id` / `channel_slug` /
/// `credential_label` / `user_id` / 平台与上游模型自增 FK 一并送给终端用户
/// (路由机制外泄,违反 R15 口径)。取「允许清单」而非「剔除清单」:未来给 DTO
/// 加列默认不外泄。`api_key_id` 保留 —— 那是**本人**密钥行号,`/v1/keys` 早已下发。
///
/// FERRUM_V1 D8(令⑨⑫):`direction` = 本行在**我**的账单里的方向 ——
/// 消费模型(`user_id = 我`)/ 生产模型(`producer_user_id = 我`)。筛选方向为
/// 消费/生产时标签随筛选(整屏同轴);`all` 档按行归属派生。`producer_user_id`
/// 本身不外泄(归因位),只出派生标签;`producer_cost` = 生产收入腿(生产行钱数)。
/// WO-118 令⑩(业主 2026-11-08 拍板「DB 明文 + API 分层脱敏」):用户面**生产行**的
/// 调用方 IP 掩码 —— 生产行的调用方 = 他人(非本人),消费行 = 本人 IP 不掩。
/// 规则:IPv4 保前 2 段(`203.0.*.*`)、IPv6 保前 3 组(`2001:db8:1:*…`);空串原样。
fn mask_ip(ip: &str) -> String {
    if ip.is_empty() {
        return String::new();
    }
    let sep = if ip.contains(':') { ':' } else { '.' };
    let keep = if sep == ':' { 3 } else { 2 };
    let segs: Vec<&str> = ip.split(sep).collect();
    if segs.len() <= keep {
        return ip.to_string();
    }
    let mut out = segs[..keep].join(&sep.to_string());
    for _ in keep..segs.len() {
        out.push(sep);
        out.push('*');
    }
    out
}

/// T10(2026-12-14 令⑩):对方用户名/Key 备注掩码 —— 与 IP 同口径(生产行他人)。
/// 规则:首尾各留 1 字符、中间 `***`(`alice` → `a***e`;≤2 字符全掩 `**`;
/// 空串原样)。多字节按 char 计,禁按字节切。
fn mask_name(name: &str) -> String {
    let chars: Vec<char> = name.chars().collect();
    match chars.len() {
        0 => String::new(),
        1 | 2 => "**".to_string(),
        _ => format!("{}***{}", chars[0], chars[chars.len() - 1]),
    }
}

/// T10:对方 UA 掩码 —— 与 IP 同口径。规则:保首段前 8 字符 + `***`
/// (`Mozilla/5.0 …` → `Mozilla/***`);空串原样。UA 常含 OSCPU/版本细节,
/// 全量在用户面属对方指纹外泄;管理面不受此限。
fn mask_user_agent(ua: &str) -> String {
    if ua.is_empty() {
        return String::new();
    }
    let head: String = ua.chars().take(8).collect();
    format!("{head}***")
}

/// 用户域明细 wire 行(WO-147 D-T6 单次序列化):字段集 = STRATUM_V1 D3 白名单
/// 加派生事实(direction/multiplier/paid/received/unbilled/counterparty),键名
/// 与序列化顺序 = 旧手搓 `json!` 逐键一致;行构造按 move(消 `client_ip.clone()`)。
/// 白名单由「结构体无此字段」结构性保证 —— `error_code`/`upstream_detail` 等
/// 归因位在瘦行 `UserCallLogRow` 层即不存在,不再依赖读面挑键。
#[derive(serde::Serialize)]
pub(crate) struct UserUsageLogWire {
    id: i64,
    request_id: String,
    api_key_id: Option<i64>,
    /// 令③⑧:调用方身份(本人)—— 账单表「用户」列与全局用量同构
    username: Option<String>,
    api_key_name: Option<String>,
    virtual_model_name: Option<String>,
    /// FLEROVIUM D4:类型直出;`direction` 保留为五语筛选词的线协议名
    record_type: String,
    direction: &'static str,
    prompt_tokens: i64,
    completion_tokens: i64,
    total_tokens: i64,
    cached_tokens: i64,
    client_ip: String,
    user_agent: String,
    /// 令⑨:上游追踪单号 = 上游状态信息,用户面**不外泄**;管理端全局用量仍可见。
    request_path: String,
    /// UNTRITRIUM 批3 C4(业主裁决 Q3 2026-11-18):出站接入点 URL 双面显示。
    upstream_endpoint: Option<String>,
    stream: Option<i64>,
    reasoning_effort: Option<String>,
    /// 令⑥:原价 / 倍率 / 折后应结额(定价事实)
    list: Option<f64>,
    multiplier: f64,
    quote: f64,
    /// 令⑤:资金事实(钱包域只读投影;None = 未结算)
    paid: Option<f64>,
    received: Option<f64>,
    unbilled: f64,
    /// LAWRENCIUM_V1 D6/D7:归属与状态机
    settlement_status: String,
    payer_kind: String,
    payee_kind: String,
    billing_mode: String,
    latency_ms: Option<i64>,
    ttft_ms: Option<i64>,
    duration_ms: Option<i64>,
    usage_estimated: i64,
    status: Option<hermes_core_data::Outcome>,
    phase: Option<String>,
    attempt_no: Option<i64>,
    finished_at: Option<hermes_core_data::TimeStamp>,
    started_at_source: String,
    http_status: Option<i64>,
    error_message: Option<String>,
    /// 令④:统一时间轴 = 受理锚点(与进行时快照同轴)
    started_at: hermes_core_data::TimeStamp,
    created_at: hermes_core_data::TimeStamp,
    /// 令③:用户只与平台交易(呈现证据)
    counterparty: &'static str,
}

/// 用量明细信封(用户/管理两眼同构;键序 = 旧 `json!` 信封逐键一致;axum
/// `Json` 直写 wire,不再经 `Vec<Value>` 中间树)。
#[derive(serde::Serialize)]
pub(crate) struct UsageLogsEnvelope<W: serde::Serialize> {
    pub(crate) object: &'static str,
    pub(crate) direction: &'static str,
    pub(crate) data: Vec<W>,
    pub(crate) total: i64,
    pub(crate) page: i64,
    pub(crate) page_size: i64,
    pub(crate) next_after_id: Option<i64>,
}

pub(crate) type UserUsageLogsEnvelope = UsageLogsEnvelope<UserUsageLogWire>;

fn user_usage_wire(
    r: hermes_router_usage_sqlite::call_logs::UserCallLogRow,
    money: &hermes_router_commerce::wallet::CallMoneyFacts,
) -> UserUsageLogWire {
    // FLEROVIUM D4 + WO-155 T3:方向 = 账务腿/归属三元(produced/called/consumed)。
    let direction = if r.record_type == "production" {
        "produced"
    } else if r.credential_ownership == "own" {
        "called"
    } else {
        "consumed"
    };
    let me = r.user_id.as_deref().unwrap_or_default();
    let is_production = r.record_type == "production";
    let paid = (!is_production
        && r.status.is_some()
        && r.settlement_status != "unsettled"
        && r.settlement_status != "zero_value")
        .then(|| money.paid(r.settlement_ref.as_deref().unwrap_or(""), me))
        .flatten()
        .or_else(|| (!is_production && r.settlement_status == "zero_value").then_some(0));
    let received = (is_production
        && r.status.is_some()
        && r.settlement_status != "unsettled"
        && r.settlement_status != "zero_value")
        .then(|| money.received(r.settlement_ref.as_deref().unwrap_or(""), me))
        .flatten()
        .or_else(|| (is_production && r.settlement_status == "zero_value").then_some(0));
    let unbilled = if is_production {
        0
    } else {
        money.unbilled(r.settlement_ref.as_deref().unwrap_or(""), me)
    };
    // 令⑩:生产行调用方 IP 掩码(他人 IP);端点非身份字段,原样下发。
    let client_ip = if is_production {
        mask_ip(&r.client_ip)
    } else {
        r.client_ip
    };
    // T10:同口径——生产行(他人)三字段掩码;消费行(本人)原样。管理面
    // 走独立 admin 投影(不经本函数),全量可见。
    let (username, api_key_name, user_agent) = if is_production {
        (
            r.username.map(|s| mask_name(&s)),
            r.api_key_name.map(|s| mask_name(&s)),
            mask_user_agent(&r.user_agent),
        )
    } else {
        (r.username, r.api_key_name, r.user_agent)
    };
    UserUsageLogWire {
        id: r.id,
        request_id: r.request_id,
        api_key_id: r.api_key_id,
        username,
        api_key_name,
        virtual_model_name: r.virtual_model_name,
        record_type: r.record_type,
        direction,
        prompt_tokens: r.prompt_tokens,
        completion_tokens: r.completion_tokens,
        total_tokens: r.total_tokens,
        cached_tokens: r.cached_tokens,
        client_ip,
        user_agent,
        request_path: r.request_path,
        upstream_endpoint: r.upstream_endpoint,
        stream: r.stream,
        reasoning_effort: r.reasoning_effort,
        list: r.list,
        multiplier: hermes_router_commerce::billing::ppm_to_ratio(r.multiplier_ppm),
        quote: r.quote,
        paid: paid.map(crate::db::money::micros_to_usd),
        received: received.map(crate::db::money::micros_to_usd),
        unbilled: crate::db::money::micros_to_usd(unbilled),
        settlement_status: r.settlement_status,
        payer_kind: r.payer_kind,
        payee_kind: r.payee_kind,
        billing_mode: r.billing_mode,
        latency_ms: r.latency_ms,
        ttft_ms: r.ttft_ms,
        duration_ms: r.duration_ms,
        usage_estimated: r.usage_estimated,
        status: r.status,
        // 业主令③：用户面只暴露四态（requesting/queued/responding/completed）；
        // matching/retrying/settling 是内部过程态，不出用户面。
        phase: Some(
            crate::router::inflight::InflightState::public_state_of(
                r.phase.as_deref(),
                r.status.is_some(),
            )
            .to_string(),
        ),
        attempt_no: r.attempt_no,
        finished_at: r.finished_at,
        started_at_source: r.started_at_source,
        http_status: r.http_status,
        error_message: r.error_message,
        started_at: r.started_at,
        created_at: r.created_at,
        counterparty: "platform",
    }
}

pub(crate) async fn usage_logs(
    State(app): State<BusinessState>,
    auth: GatewayAuth,
    Query(q): Query<UsageQuery>,
) -> Result<Json<UserUsageLogsEnvelope>, GatewayError> {
    let tz = super::reports::validate_tz(q.tz_offset_minutes, q.tz_transitions.as_deref())?;
    let status = super::reports::validate_status(&q.status)?;
    let direction = parse_direction(q.direction.as_deref())?;
    let vm_id = resolve_vm_id_for_user(&app, &auth.user_id, q.virtual_model.as_deref()).await?;
    let page = hermes_core_data::clamp_page_depth(q.page.unwrap_or(1) as i64);
    let page_size = app
        .gateway_settings
        .load()
        .clamp_page_size(q.page_size.map(i64::from));
    // APOGEE D2:唯一门面(用户域;R15 围栏天然满足)
    let spec = usage_spec::UsageSpec::for_user(
        auth.user_id.clone(),
        vm_id,
        status,
        usage_spec::UsageSpec::range_from(
            super::reports::parse_epoch_bound(&q.from)?,
            super::reports::parse_epoch_bound(&q.to)?,
        ),
        tz,
    )
    .with_direction(direction)
    .with_after_id(q.after_id)
    // 明细列表默认包含失败调用:失败本身就是一条模型调用记录。成功率/汇总仍
    // 走 Effective 口径，二者不互相污染。
    .with_outcome_scope(usage_spec::OutcomeScope::All);
    let mut snapshot = app.pool.begin().await?;
    let (rows, total) = spec
        .logs_tx_user(
            &mut snapshot,
            hermes_core_data::PageWindow {
                limit: page_size,
                offset: (page - 1) * page_size,
            },
        )
        .await?;
    // CURIUM CU-26:游标出口(先取再消费 rows)
    let next_after_id = rows.last().map(|r| r.id);
    // FLEROVIUM D5(令⑤):资金事实 = 钱包域只读投影(按页一次批量查询)
    let request_ids: Vec<String> = rows
        .iter()
        .filter_map(|r| r.settlement_ref.clone())
        .collect();
    let money =
        hermes_router_commerce::wallet::call_money_facts_tx(&mut snapshot, &request_ids).await?;
    snapshot.commit().await?;
    Ok(Json(UserUsageLogsEnvelope {
        object: "list",
        direction: direction.as_str(),
        data: rows
            .into_iter()
            .map(|r| user_usage_wire(r, &money))
            .collect(),
        total,
        page,
        page_size,
        next_after_id,
    }))
}

/// GET /v1/usage/summary:当前用户用量汇总(BP §8.3;PORTAL_V1 D9 增可选区间;
/// ZENITH_V1 D9:virtual_model/status 筛选 —— KPI 与明细同界;
/// FERRUM_V1 D8:direction 方向维)。
#[derive(Debug, Default, serde::Deserialize)]
pub struct SummaryQuery {
    // SELENIUM_V1 D6(V178):UTC epoch 整数秒(`to` 排他)
    pub from: Option<String>,
    pub to: Option<String>,
    pub tz_offset_minutes: Option<i32>,
    /// DA-04:切换点日程(升序 `epoch:offset` 逗号串;缺省 = 恒定偏移 = 旧契约不变)
    #[serde(default)]
    pub tz_transitions: Option<String>,
    pub virtual_model: Option<String>,
    pub status: Option<String>,
    /// INDIUM_V1 D10:可选分组(model|client|endpoint)⇒ 响应改 list 信封。
    /// **用户面白名单**:R15 围栏下用户只见自己的模型/客户端/端点分布;
    /// 上游归因维(vendor/channel/credential)是管理面专属,越集 400。
    pub group_by: Option<String>,
    /// FERRUM_V1 D8(令⑨⑫):`consumed`(缺省)| `produced` | `all`。
    /// 消费/生产 = 单向上限同形 UsageSummary;`all` = 两向合成信封
    /// `{direction, consumed, produced}`(一份账单两向 KPI,零跨向算术)。
    pub direction: Option<String>,
}

pub async fn usage_summary(
    State(app): State<BusinessState>,
    auth: GatewayAuth,
    Query(q): Query<SummaryQuery>,
) -> Result<Json<Value>, GatewayError> {
    let range = super::reports::normalize_range(
        &q.from,
        &q.to,
        q.tz_offset_minutes,
        q.tz_transitions.as_deref(),
        None,
        app.gateway_settings.load().usage_max_range_days,
    )?;
    let (from, to, tz) = range.as_tuple();
    let status = super::reports::validate_status(&q.status)?;
    let direction = parse_direction(q.direction.as_deref())?;
    let vm_id = resolve_vm_id_for_user(&app, &auth.user_id, q.virtual_model.as_deref()).await?;
    let spec = usage_spec::UsageSpec::for_user(
        auth.user_id.clone(),
        vm_id,
        status,
        usage_spec::UsageSpec::range_from(from, to),
        tz,
    )
    .with_direction(direction);
    // INDIUM_V1 D10:group_by 命中白名单 ⇒ 与管理面同形的 list 信封
    // (GroupSummary 不含责任划分键,strip 幂等;越集 = invalid_usage_group_by)。
    if let Some(dim) = q.group_by.as_deref() {
        // FERRUM_V1 D8:produced/called 与 group_by 同用 = 生产者/凭证所有者
        // 视角分组,用户域语义不成立 ⇒ 400(筛了没筛,不猜)。
        // WO-151(业主令②):`all` 分组放开 —— grouped 走明细轨全量单查,
        // 调用记录统计与类型无关,不再有 rollup 半区谎报问题。
        if matches!(
            direction,
            usage_spec::Direction::Produced | usage_spec::Direction::Called
        ) {
            return Err(
                GatewayError::bad_request("direction is not supported with group_by")
                    .with_code("invalid_direction"),
            );
        }
        const USER_ALLOWED: [usage_spec::GroupDim; 3] = [
            usage_spec::GroupDim::Model,
            usage_spec::GroupDim::Client,
            usage_spec::GroupDim::Endpoint,
        ];
        let parsed = usage_spec::GroupDim::parse(dim).filter(|d| USER_ALLOWED.contains(d));
        let Some(parsed) = parsed else {
            return Err(
                GatewayError::bad_request("group_by must be model, client or endpoint")
                    .with_code("invalid_usage_group_by"),
            );
        };
        let groups = spec.grouped(&app.pool, parsed).await?;
        return Ok(Json(
            json!({ "object": "list", "group_by": parsed.as_str(), "groups": groups }),
        ));
    }
    // FERRUM_V1 D8:合一档 = 各向各取其单源 summary(消费 = 报表轨;生产 =
    // 明细轨收入),零跨向算术 —— 「一份账单多向」的 KPI 分解源。
    // WO-150 T2(业主令⑦):补 `called`(调用模型 = own)腿 —— own 行不入
    // rollup、也不是生产行,旧两向分解对 own 调用双盲 ⇒ summary(all) 与
    // logs(all) 分母不一致(同窗对不上)。三向分解后口径闭合。
    if direction == usage_spec::Direction::All {
        let consumed = spec
            .clone()
            .with_direction(usage_spec::Direction::Consumed)
            .summary(&app.pool)
            .await?;
        let produced = spec
            .clone()
            .with_direction(usage_spec::Direction::Produced)
            .summary(&app.pool)
            .await?;
        let called = spec
            .clone()
            .with_direction(usage_spec::Direction::Called)
            .summary(&app.pool)
            .await?;
        // WO-151(业主令②):`total` = 调用侧全量单形(消费 + own;生产行是同一
        // 调用的另一面不计,杜绝双计) —— 看板 KPI 的统计口径单源,前端零合成。
        let total = spec.call_side_if_all().summary(&app.pool).await?;
        let v = json!({
            "object": "summary",
            "direction": "all",
            "consumed": strip_responsibility_keys(
                serde_json::to_value(consumed).map_err(|_| GatewayError::server())?,
            ),
            "produced": strip_responsibility_keys(
                serde_json::to_value(produced).map_err(|_| GatewayError::server())?,
            ),
            "called": strip_responsibility_keys(
                serde_json::to_value(called).map_err(|_| GatewayError::server())?,
            ),
            "total": strip_responsibility_keys(
                serde_json::to_value(total).map_err(|_| GatewayError::server())?,
            ),
        });
        return Ok(Json(v));
    }
    let s = spec.summary(&app.pool).await?;
    let v = serde_json::to_value(s).map_err(|_| GatewayError::server())?;
    Ok(Json(strip_responsibility_keys(v)))
}

/// 业主令②(V160):责任划分参数不出 `/v1`。
///
/// 用户面只答「平台有没有把服务做成」—— 口径 = 后端 `AGG_METRICS` 唯一表达式,
/// 分母已排除客户端主责与保护性拒绝。`client_failure_count` 与 UNTRITRIUM 批4
/// 并列出参的两枚扣除量(`protection_rejected_calls`/`billing_error_calls`)同属
/// **审计量**,唯一合法出口 = 管理面 `/admin/usage/*`(六值 `error_source` 同规,GA-02 拦键名)。
///
/// 递归剔键而非另建投影结构:同一份 `UsageSummary`/`Point` 服务两面,
/// 复制一份用户版结构 = 第二事实源(V21 同族的契约形态)。
fn strip_responsibility_keys(value: serde_json::Value) -> serde_json::Value {
    const KEYS: [&str; 5] = [
        "client_failure_count",
        "protection_rejected_calls",
        "billing_error_calls",
        // WO-141 令⑧:全站活跃人数属管理面审计量(用户面只答自己);
        // peak_tokens 是用户自身数据峰值,保留。
        "active_users",
        "peak_active_users",
    ];
    fn cut(v: &mut serde_json::Value) {
        match v {
            serde_json::Value::Object(map) => {
                for k in KEYS {
                    map.remove(k);
                }
                map.values_mut().for_each(cut);
            }
            serde_json::Value::Array(items) => items.iter_mut().for_each(cut),
            _ => {}
        }
    }
    let mut out = value;
    cut(&mut out);
    out
}

/// GET /v1/usage/daily:日粒度用量明细(PORTAL_V1 §8.1;缺省近 30 天,含合计;
/// ZENITH_V1 D9:virtual_model/status 筛选)。
pub async fn usage_daily(
    State(app): State<BusinessState>,
    auth: GatewayAuth,
    Query(q): Query<super::reports::RangeQuery>,
) -> Result<Json<Value>, GatewayError> {
    let range = super::reports::normalize_range(
        &q.from,
        &q.to,
        q.tz_offset_minutes,
        q.tz_transitions.as_deref(),
        Some(30),
        app.gateway_settings.load().usage_max_range_days,
    )?;
    let (from, to, tz) = range.as_tuple();
    // WO-153 令①:桶数预算(daily 恒日桶;超预算 fail-closed 而非静默截断)
    super::reports::ensure_bucket_budget(
        from,
        to,
        hermes_core_primitives::time::DAY_SECS,
        crate::db::now_epoch().epoch(),
    )?;
    let status = super::reports::validate_status(&q.status)?;
    let direction = parse_direction(q.direction.as_deref())?;
    let vm_id = resolve_vm_id_for_user(&app, &auth.user_id, q.virtual_model.as_deref()).await?;
    let spec = usage_spec::UsageSpec::for_user(
        auth.user_id.clone(),
        vm_id,
        status,
        usage_spec::UsageSpec::range_from(from, to),
        tz,
    )
    .with_direction(direction);
    let rows = spec.series(&app.pool, usage_spec::Grain::Day).await?;
    Ok(Json(strip_responsibility_keys(
        super::reports::daily_payload(rows, &range),
    )))
}

/// GET /v1/usage/timeseries:用量趋势(FULL_V1 G-3 兼容 `days`;PORTAL_V1 §8.1
/// 新形态 `from/to + granularity=day|hour + tz_offset_minutes`)。
/// (字段平铺声明:Query 提取器对 serde flatten 的 URL 反序列化不可靠)
#[derive(Debug, Default, serde::Deserialize)]
pub struct TimeseriesQuery {
    // SELENIUM_V1 D6(V178):UTC epoch 整数秒(`to` 排他)
    pub from: Option<String>,
    pub to: Option<String>,
    pub tz_offset_minutes: Option<i32>,
    /// DA-04:切换点日程(升序 `epoch:offset` 逗号串;缺省 = 恒定偏移 = 旧契约不变)
    #[serde(default)]
    pub tz_transitions: Option<String>,
    pub granularity: Option<String>,
    // ZENITH_V1 D9:virtual_model/status 筛选
    pub virtual_model: Option<String>,
    pub status: Option<String>,
    /// ASTATINE_V1 D8：趋势与 KPI/日明细同界。
    pub direction: Option<String>,
    /// WO-141 令⑨:趋势分组维(现支持 `model`;缺省 = 不分组,单值轨不变)。
    pub group_by: Option<String>,
}

pub async fn usage_timeseries(
    State(app): State<BusinessState>,
    auth: GatewayAuth,
    Query(q): Query<TimeseriesQuery>,
) -> Result<Json<Value>, GatewayError> {
    // APOGEE D2.4:FULL_V1 `days` 兼容形态物理退役(统一区间 + 粒度形态)
    let range_q = super::reports::RangeQuery {
        from: q.from,
        to: q.to,
        tz_offset_minutes: q.tz_offset_minutes,
        tz_transitions: q.tz_transitions,
        granularity: q.granularity,
        virtual_model: q.virtual_model,
        status: q.status,
        direction: q.direction,
    };
    let granularity = super::reports::granularity_of(&range_q)?;
    // 分组维闭集:非 model 不静默忽略(与 summary 的越集同码 400)
    let group_by = super::reports::timeseries_group_by(q.group_by.as_deref())?;
    let range = super::reports::normalize_range(
        &range_q.from,
        &range_q.to,
        range_q.tz_offset_minutes,
        range_q.tz_transitions.as_deref(),
        Some(30),
        app.gateway_settings.load().usage_max_range_days,
    )?;
    let (from, to, tz) = range.as_tuple();
    // WO-153 令①:桶数预算(按本请求粒度;hour × 长区间必须 fail-closed)
    super::reports::ensure_bucket_budget(
        from,
        to,
        super::reports::granularity_bucket_secs(&range_q.granularity),
        crate::db::now_epoch().epoch(),
    )?;
    let status = super::reports::validate_status(&range_q.status)?;
    let direction = parse_direction(range_q.direction.as_deref())?;
    let vm_id =
        resolve_vm_id_for_user(&app, &auth.user_id, range_q.virtual_model.as_deref()).await?;
    let spec = usage_spec::UsageSpec::for_user(
        auth.user_id.clone(),
        vm_id,
        status,
        usage_spec::UsageSpec::range_from(from, to),
        tz,
    )
    .with_direction(direction);
    let grain = match granularity {
        "hour" => usage_spec::Grain::Hour,
        _ => usage_spec::Grain::Day,
    };
    // WO-141 令⑨:group_by=model ⇒ 桶×模型两维聚合(与管理端同一条 grouped_series
    // 单源;点位只含模型名与两枚量,无责任/审计量,用户面无需剥离)。
    if group_by == Some("model") {
        let bucket_div = match grain {
            usage_spec::Grain::Hour => 3600,
            usage_spec::Grain::Day => hermes_core_primitives::time::DAY_SECS,
        };
        let cells = spec
            .grouped_series(&app.pool, usage_spec::GroupDim::Model, bucket_div)
            .await?;
        return Ok(Json(super::reports::series_payload_grouped(
            cells,
            &range,
            granularity,
        )));
    }
    let rows = spec.series(&app.pool, grain).await?;
    Ok(Json(strip_responsibility_keys(
        super::reports::series_payload(rows, &range, granularity),
    )))
}

/// **目录面**集合（ZINC_V1 D4；第八十一次业主令⑤；ADR-ZN-03）——
/// **全部活跃平台模型**，零可路由前置。
///
/// 为什么必须与 [`catalog_virtual_models`] 分成两条（而不是共用一条再放宽）：
/// 两个消费方的需求**互斥**——
///  * 方言面 `/v1/models`（SDK 调）需要「列出来的都能调」⇒ 可服务集（V303 逐字节不变，
///    放宽会让 CADMIUM V140 的死模型广告回潮：生产 7 天 17 次 `no_physical_models_routed`）；
///  * 目录面 `/v1/catalog/models`（人看）需要「平台上有哪些、为什么不可用」⇒ 全量活跃集
///    + 状态器。旧形态把两个需求塞进一条谓词 ⇒ 对业主说谎（零腿模型整个消失，业主只能
///      猜「是不是没有上游对接」—— 本轮令⑤ 的原话）。
///
/// 判据（`CT-13a` 改判 + 双向负控）：目录面漏列活跃模型 ⇒ 红；方言面放行零腿模型 ⇒ 红。
/// 两面的 tester 可见性策略同尺（`model_tier = 'test'` 对非测试人员隐藏 = 隐藏即不可调）。
pub(crate) async fn catalog_platform_models(
    pool: &sqlx::SqlitePool,
    viewer_is_tester: bool,
) -> Result<Vec<virtual_models::VirtualModelRow>, GatewayError> {
    // UNBIOCTIUM 令⑨⑫⑬:实例开放性(is_public)不再跨层传播进模型可见性 ——
    // 平台模型对用户负责,可见集 = 活跃(＋测试档),对一切登录用户同尺;
    // 实例开放性只管实例发现与凭证提交(provider_instances::list_public /
    // channel_accepts_submission)。零腿模型照常显示(状态器如实给「不可用」)。
    let mut out = Vec::new();
    for vm in virtual_models::list(pool).await? {
        if vm.is_active == 0 {
            continue;
        }
        if !viewer_is_tester && vm.model_tier == "test" {
            continue;
        }
        out.push(vm);
    }
    Ok(out)
}

/// 模型目录集(TOPAZ_V1 D2 / V303):可见集 ≡ 可服务集。
///
/// CADMIUM_V1 R2(V140):判据 = `is_active` ∧ **此刻有活跃腿**,后者单源
/// `db::route_targets::routable_virtual_model_ids`,与调用期授权
/// (`invoker::authorize` → `is_routable`)同尺。零订阅门槛 —— 旧 V16
/// 「有效凭证 + 订阅计划所含」在本期整体退役:全用户可见全部可服务模型。
///
/// **ZINC_V1 D4(第八十一次业主令⑤;ADR-ZN-03)**:本函数自此**只服务方言面**
/// `/v1/models`。目录面 `/v1/catalog/models` 改吃 [`catalog_platform_models`]
/// (全量活跃 + 状态器)。两面谓词各自单源、各有负控 —— 不再是「一条谓词两个消费方」。
///
/// COBALT_V1 D14(V355):**测试档模型对非测试人员隐藏** —— `viewer_is_tester`
/// 为假时剔除 `model_tier = 'test'` 行(目录与调用授权同尺:隐藏即不可调)。
///
/// UNBIOCTIUM 令⑨⑫⑬改判(推翻 WO-126 令①的实例可见性传播):可见集对**一切
/// 调用者同尺** —— 绝对可服务谓词,角色零限定(管理员除管理面外与普通用户
/// 完全一致);实例开放性不再入尺(跨层感知禁令,平台模型对用户负责)。
pub(crate) async fn catalog_virtual_models(
    pool: &sqlx::SqlitePool,
    viewer_is_tester: bool,
) -> Result<Vec<virtual_models::VirtualModelRow>, GatewayError> {
    let routable = crate::db::route_targets::routable_virtual_model_ids(pool).await?;
    let mut out = Vec::new();
    for vm in virtual_models::list(pool).await? {
        // IRIDIUM_V1 令⑨/⑬：模型访问规则已物理删除 —— 可见 ≡ 可服务
        // （活跃 ∧ 可路由）；判据字面与门禁同形（CT-13a）。
        if vm.is_active != 0 && routable.contains(&vm.id) {
            if !viewer_is_tester && vm.model_tier == "test" {
                continue;
            }
            out.push(vm);
        }
    }
    Ok(out)
}

// body.validate() 的 wire ApiError → 平台错误信封(孤儿规则:From 不可跨 crate
// 双外类型 — 调用点单点映射;GADOLINIUM_V1 D4)。
fn wire_api_err(e: hermes_core_drivers::wire::openai::ApiError) -> GatewayError {
    GatewayError::new(
        axum::http::StatusCode::BAD_REQUEST,
        hermes_router_platform::error::ApiError {
            message: e.message,
            type_: e.type_,
            param: e.param,
            code: e.code,
            pricing_url: e.pricing_url,
        },
    )
}

/// ─── /v1/responses 入口(RECTIFY_V3 D13;OpenAI Responses 方言)───────────────
/// POST /v1/responses:Responses 方言入口。decode → invoker(canonical)→
/// 非流式 encode_responses_response / 流式 ResponsesEgressTranslator 出口翻译。
/// 鉴权/限流/计费/用量零丢失与 chat/completions 完全一致。
pub async fn responses_endpoint(
    State(app): State<BusinessState>,
    auth: GatewayAuth,
    ip: crate::client_ip::ClientIp,
    uri: axum::http::Uri,
    headers: HeaderMap,
    raw_body: String,
) -> Result<Response, GatewayError> {
    // SAMARIUM_V1 D6:逐协议启停门禁(停用 = 404 protocol_disabled)
    if !app
        .gateway_settings
        .load()
        .protocol_enabled("openai-responses")
    {
        return Err(GatewayError::not_found(
            WireApiError::new(
                "this protocol ingress is disabled by the administrator",
                hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
            )
            .with_code("protocol_disabled"),
        ));
    }
    let raw: Value = serde_json::from_str(&raw_body)
        .map_err(|e| GatewayError::bad_request(&format!("invalid JSON body: {e}")))?;
    let mut unified =
        hermes_core_protocol_openai_responses::ingress::decode_responses_request(&raw)
            .map_err(map_driver_build_error)?;
    unified.session_id = session_id_of(&headers, Some(&raw));
    // UNBITRIUM_V1 D2:原生 Responses 请求保留客户端原始体 —— 出站腿与入口
    // 同方言时逐字节直传(仅 model/stream 改写),不再经 canonical 重建丢字段
    // (store/include/previous_response_id/text.format 等)。跨协议转换时由
    // invoker 清除本字段,禁止把 Responses 私有键塞进别的方言。
    unified.raw_body = Some(raw);
    // RHENIUM_V1 T2.1/T2.2:白名单头与 query 随请求下行。
    unified.forward_headers = utils::forward_headers(&headers);
    unified.forward_query = utils::forward_query(&uri);
    let model = unified.model.clone();
    let rid = utils::request_id_from_headers(&headers);
    if let Some(resp) = crate::api::fence_response::gate(
        &app,
        &model,
        &unified,
        unified.stream,
        Protocol::OpenAiResponses,
        false,
    )
    .await
    {
        return Ok(resp);
    }

    match with_registry(
        &app,
        app.invoker
            .invoke_virtual_model(
                &auth.user_id,
                &ip.0,
                // GERMANIUM_V1 D1(V156):客户端 UA 随行落账(截断在提取点)。
                &utils::user_agent_from_headers(&headers),
                // SELENIUM_V1 D5(V177):受理腿路径随行落账
                "/v1/responses",
                auth.api_key_id,
                &model,
                &unified,
                &rid,
                // CALIBER_V1 D5:responses 入口方言 = openai-responses
                Protocol::OpenAiResponses,
            )
            .await,
    )
    .await?
    {
        InvokeOutcome::Json(resp) => {
            if let Some(blocked) = crate::api::fence_response::output_gate(
                &app,
                &model,
                &serde_json::to_string(&*resp).unwrap_or_default(),
                Protocol::OpenAiResponses,
                false,
            )
            .await
            {
                return Ok(blocked);
            }
            let enabled = app.gateway_settings.load().expose_upstream_model;
            let body = match native_envelope_for(&resp, Protocol::OpenAiResponses, &model) {
                Some(native) => Json(native),
                None => {
                    let envelope = resp.envelope.clone().unwrap_or(Value::Null);
                    Json(
                        hermes_core_protocol_openai_responses::ingress::encode_responses_response(
                            &envelope, &model,
                        ),
                    )
                }
            };
            Ok(with_upstream_model_header(
                enabled,
                &resp,
                body.into_response(),
            ))
        }
        InvokeOutcome::Stream(handle) => {
            let handle = match crate::api::fence_response::guard_stream(
                &app,
                &model,
                handle,
                Protocol::OpenAiResponses,
            )
            .await
            {
                Ok(handle) => handle,
                Err(response) => return Ok(response),
            };
            // RHENIUM_V1 T1.1:入口方言直通 —— 上游字节原样转发,禁再翻译
            // (旧形态对原生 leg 也逐帧重编码,造成 id 伪造与假成功收尾)。
            if handle.passthrough == Some(Protocol::OpenAiResponses) {
                return Ok(raw_sse_response(handle));
            }
            let mut translator =
                hermes_core_protocol_openai_responses::ingress::ResponsesEgressTranslator::new(
                    &model,
                    hermes_core_primitives::time::now_epoch() as u64,
                );
            let inner = handle.body;
            let stream = async_stream::stream! {
                let mut inner = inner;
                let mut sse_assembler = SseLineAssembler::default();
                while let Some(item) = inner.next().await {
                    match item {
                        Ok(bytes) => {
                            // DYZPROSIUM_V1 D7 + RHENIUM_V1 T1.5:字节级行拼接
                            for line in sse_assembler.feed(&bytes) {
                                for chunk in translator.feed_line(&line) {
                                    yield Ok::<Bytes, axum::Error>(Bytes::from(chunk));
                                }
                            }
                        }
                        Err(e) => yield Err(axum::Error::new(e)),
                    }
                }
                // WO-150 T3(业主令⑤⑧):Responses 方言**无 `[DONE]` 哨兵** ——
                // 终态事件(completed/failed)后即 EOF(VALIDATION T3 INF-08 的
                // 「必须补 [DONE]」旧判随规范对齐做语义改判;对未完成流伪造
                // completed 的代偿件同批清除)。上游未给终止符即断流 ⇒ 如实发
                // response.failed。
                for chunk in translator.fail_incomplete() {
                    yield Ok(Bytes::from(chunk));
                }
            };
            let mut resp = axum::response::Response::new(axum::body::Body::from_stream(stream));
            resp.headers_mut().insert(
                axum::http::header::CONTENT_TYPE,
                axum::http::HeaderValue::from_static("text/event-stream; charset=utf-8"),
            );
            Ok(resp)
        }
    }
}

fn map_driver_build_error(e: hermes_core_drivers::DriverError) -> GatewayError {
    match e {
        hermes_core_drivers::DriverError::BuildRequest(m) => GatewayError::bad_request(&m),
        other => GatewayError::bad_request(&other.to_string()),
    }
}

/// ─── /v1beta/models/{model}:generateContent 入口(SELENIUM_V1 D8 / 业主令⑦)────
///
/// Google Gemini 方言第四协议腿。装配走 catch-all `/v1beta/{*rest}` —— 官方路径
/// 在参数段后带字面量 `:generateContent`,axum 0.8 路由器不接受该形态(实测不
/// 命中,任务书 §9.5),故**模型名与动词在本 handler 内自解析**。
///
/// 与另三条腿**同权**(V180:无例外腿):鉴权/限流/计费/落账/用量零丢失全走
/// 同一 `ModelInvoker`;凭证可经 `Authorization: Bearer` ∥ `x-goog-api-key` ∥
/// `?key=`(载体扩在鉴权关节内,AP1 单实现不破)。回程模型标识 = 客户端请求名
/// (V117,落 `modelVersion` 位);上游物理锚永不出网关,只存归因面。
pub async fn gemini_endpoint(
    State(app): State<BusinessState>,
    auth: GatewayAuth,
    ip: crate::client_ip::ClientIp,
    uri: axum::http::Uri,
    headers: HeaderMap,
    Path(rest): Path<String>,
    raw_body: String,
) -> Result<Response, GatewayError> {
    // SAMARIUM_V1 D6:逐协议启停门禁(停用 = 404 protocol_disabled)
    if !app.gateway_settings.load().protocol_enabled("gemini") {
        return Err(GatewayError::not_found(
            WireApiError::new(
                "this protocol ingress is disabled by the administrator",
                hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
            )
            .with_code("protocol_disabled"),
        ));
    }
    let (model, verb_streaming, count_only) = parse_gemini_rest(&rest)?;
    // RHENIUM_V1 T1.6:官方 `streamGenerateContent` 的默认输出是 **JSON 数组**,
    // 只有 `alt=sse` 才是 SSE。旧形态恒回 SSE ⇒ 非 sse 客户端解析失败。
    let wants_sse = uri
        .query()
        .is_some_and(|q| q.split('&').any(|p| p == "alt=sse"));
    let streaming = verb_streaming && wants_sse;
    // 落账用腿常量(与 INGRESS_LEGS 自证清单同形),不回写客户端实际串:
    // 模型名是用户数据,不是路径事实。
    let leg_path = if verb_streaming {
        "/v1beta/models/{model}:streamGenerateContent"
    } else {
        "/v1beta/models/{model}:generateContent"
    };
    let raw: Value = serde_json::from_str(&raw_body)
        .map_err(|e| GatewayError::bad_request(&format!("invalid JSON body: {e}")))?;
    // CountTokens is native-first with an explicit estimate-source header, zero inference billing.
    if count_only {
        if raw.get("generateContentRequest").is_some() && raw.get("contents").is_some() {
            return Err(GatewayError::bad_request(
                "contents and generateContentRequest are mutually exclusive",
            ));
        }
        let count_request = raw.get("generateContentRequest").unwrap_or(&raw);
        let mut unified = hermes_core_protocol_gemini::ingress::decode_gemini_request(
            count_request,
            &model,
            false,
        )
        .map_err(map_driver_build_error)?;
        unified.raw_body = Some(count_request.clone());
        let tokens = app
            .invoker
            .count_tokens(
                &auth.user_id,
                &utils::user_agent_from_headers(&headers),
                &unified,
                Protocol::Gemini,
            )
            .await?;
        let source = if tokens.is_some() {
            "upstream"
        } else {
            "estimated"
        };
        let tokens = tokens.unwrap_or_else(|| estimate_prompt_tokens(&unified));
        return Ok((
            [("x-token-count-source", source)],
            Json(json!({ "totalTokens": tokens })),
        )
            .into_response());
    }
    let mut unified =
        hermes_core_protocol_gemini::ingress::decode_gemini_request(&raw, &model, streaming)
            .map_err(map_driver_build_error)?;
    unified.session_id = session_id_of(&headers, Some(&raw));
    // UNBITRIUM_V1 D2:原生 Gemini 请求保留客户端原始体(见 responses 同注);
    // safetySettings / cachedContent / generationConfig 私有键只在原体里完整。
    unified.raw_body = Some(raw);
    // V117:回程标识 = 客户端请求的平台模型名(Gemini 把它放在 URL 里)
    unified.echo_model = Some(model.clone());
    // RHENIUM_V1 T2.1/T2.2:白名单头与 query 随请求下行。
    unified.forward_headers = utils::forward_headers(&headers);
    unified.forward_query = utils::forward_query(&uri);
    let rid = utils::request_id_from_headers(&headers);
    if let Some(resp) = crate::api::fence_response::gate(
        &app,
        &model,
        &unified,
        streaming,
        Protocol::Gemini,
        verb_streaming && !streaming,
    )
    .await
    {
        return Ok(resp);
    }

    match with_registry(
        &app,
        app.invoker
            .invoke_virtual_model(
                &auth.user_id,
                &ip.0,
                &utils::user_agent_from_headers(&headers),
                // SELENIUM_V1 D5(V177):受理腿路径随行落账
                leg_path,
                auth.api_key_id,
                &model,
                &unified,
                &rid,
                Protocol::Gemini,
            )
            .await,
    )
    .await?
    {
        InvokeOutcome::Json(resp) => {
            if let Some(blocked) = crate::api::fence_response::output_gate(
                &app,
                &model,
                &serde_json::to_string(&*resp).unwrap_or_default(),
                Protocol::Gemini,
                false,
            )
            .await
            {
                return Ok(blocked);
            }
            let enabled = app.gateway_settings.load().expose_upstream_model;
            let body = match native_envelope_for(&resp, Protocol::Gemini, &model) {
                Some(native) => native,
                None => {
                    let envelope = resp.envelope.clone().unwrap_or(Value::Null);
                    hermes_core_protocol_gemini::encode_gemini_response(&envelope, &model)
                }
            };
            // 非 sse 的 stream 动词 = 官方「流式结果的 JSON 数组」形态。
            let body = if verb_streaming { json!([body]) } else { body };
            Ok(with_upstream_model_header(
                enabled,
                &resp,
                Json(body).into_response(),
            ))
        }
        InvokeOutcome::Stream(handle) => {
            let handle = match crate::api::fence_response::guard_stream(
                &app,
                &model,
                handle,
                Protocol::Gemini,
            )
            .await
            {
                Ok(handle) => handle,
                Err(response) => return Ok(response),
            };
            // RHENIUM_V1 T1.1:原生 Gemini leg 字节直通。旧形态把原生帧喂给
            // canonical 翻译器(只认 `choices`),每个内容帧都返回空 ⇒ 恒空流。
            if handle.passthrough == Some(Protocol::Gemini) {
                return Ok(raw_sse_response(handle));
            }
            let mut translator = hermes_core_protocol_gemini::GeminiEgressTranslator::new(&model);
            let inner = handle.body;
            let stream = async_stream::stream! {
                let mut inner = inner;
                let mut sse_assembler = SseLineAssembler::default();
                while let Some(item) = inner.next().await {
                    match item {
                        Ok(bytes) => {
                            // DYZPROSIUM_V1 D7 + RHENIUM_V1 T1.5:字节级行拼接
                            for line in sse_assembler.feed(&bytes) {
                                for frame in translator.feed_line(&line) {
                                    yield Ok::<Bytes, axum::Error>(Bytes::from(frame));
                                }
                            }
                        }
                        Err(e) => yield Err(axum::Error::new(e)),
                    }
                }
                // 终帧:canonical 流的 `[DONE]` 在此翻成 Gemini 的 finishReason 帧
                // (该方言无 DONE 哨兵,官方 SDK 以带终态的帧收敛)。
                for frame in translator.feed_line("data: [DONE]") {
                    yield Ok(Bytes::from(frame));
                }
            };
            let mut resp = axum::response::Response::new(axum::body::Body::from_stream(stream));
            resp.headers_mut().insert(
                axum::http::header::CONTENT_TYPE,
                axum::http::HeaderValue::from_static("text/event-stream; charset=utf-8"),
            );
            Ok(resp)
        }
    }
}

/// UNBITRIUM_V1 D1(业主令①):canonical 提示侧 token 估算(count_tokens 单源)。
///
/// 判据 = 文本字符数 / 4，与流式估算函数共用字符口径；不保证 tokenizer
/// 精度。官方 JSON 保持数字响应，`x-token-count-source: estimated` 明示降级。
/// 多模态部件按 JSON 字符参与粗估，不能替代上游原生计数。
fn estimate_prompt_tokens(req: &UnifiedRequest) -> u32 {
    let mut chars = 0usize;
    for m in &req.messages {
        if let Some(c) = &m.content {
            chars += match c {
                Value::String(s) => s.chars().count(),
                other => serde_json::to_string(other)
                    .map(|s| s.chars().count())
                    .unwrap_or(0),
            };
        }
        if let Some(calls) = m.tool_calls.as_ref().and_then(Value::as_array) {
            for call in calls {
                chars += call
                    .pointer("/function/arguments")
                    .and_then(Value::as_str)
                    .map(str::chars)
                    .map(Iterator::count)
                    .unwrap_or(0);
            }
        }
    }
    // 工具声明 schema 参与提示(与官方语义一致:tools 计入 input)
    if let Some(tools) = req.tools.as_ref() {
        chars += serde_json::to_string(tools)
            .map(|s| s.chars().count())
            .unwrap_or(0);
    }
    if let Some(sys) = req.web_search_options.as_ref() {
        chars += serde_json::to_string(sys)
            .map(|s| s.chars().count())
            .unwrap_or(0);
    }
    hermes_core_drivers::wire::estimated_completion_tokens(chars).max(1)
}

/// UNBITRIUM_V1 D1(业主令①):`POST /v1/messages/count_tokens` —— Anthropic
/// 标准面腿(非推理,零计费零落账;鉴权/限流与推理腿同链)。响应 = 官方形
/// `{"input_tokens": N}`。
pub async fn count_tokens_anthropic(
    State(app): State<BusinessState>,
    auth: GatewayAuth,
    headers: HeaderMap,
    raw_body: String,
) -> Result<Response, GatewayError> {
    if !app
        .gateway_settings
        .load()
        .protocol_enabled("anthropic-messages")
    {
        return Err(GatewayError::not_found(
            WireApiError::new(
                "this protocol ingress is disabled by the administrator",
                hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
            )
            .with_code("protocol_disabled"),
        ));
    }
    let raw: Value = serde_json::from_str(&raw_body)
        .map_err(|e| anthropic_bad_request(&format!("invalid JSON body: {e}")))?;
    // count_tokens 契约无 max_tokens(推理腿必填位在此不适用) ⇒ 解码前垫 1。
    let mut raw_for_decode = raw.clone();
    if raw_for_decode.get("max_tokens").is_none() {
        if let Some(o) = raw_for_decode.as_object_mut() {
            o.insert("max_tokens".into(), json!(1));
        }
    }
    let mut unified =
        hermes_core_protocol_anthropic_messages::ingress::decode_anthropic_request(&raw_for_decode)
            .map_err(|e| anthropic_bad_request(&e.to_string()))?;
    unified.raw_body = Some(raw);
    let tokens = app
        .invoker
        .count_tokens(
            &auth.user_id,
            &utils::user_agent_from_headers(&headers),
            &unified,
            Protocol::AnthropicMessages,
        )
        .await?;
    let source = if tokens.is_some() {
        "upstream"
    } else {
        "estimated"
    };
    let tokens = tokens.unwrap_or_else(|| estimate_prompt_tokens(&unified));
    Ok((
        [("x-token-count-source", source)],
        Json(json!({ "input_tokens": tokens })),
    )
        .into_response())
}

/// 解析 Gemini catch-all 尾部:`models/{model}:{verb}`。
///
/// 非法路径 = 客户端错(400 `invalid_gemini_path`),不回落成「模型不存在」——
/// 两者对调用方是不同结论(V11 可机判归属域)。
fn parse_gemini_rest(rest: &str) -> Result<(String, bool, bool), GatewayError> {
    let bad = || {
        GatewayError::bad_request(
            "path must be /v1beta/models/{model}:generateContent or :streamGenerateContent",
        )
        .with_code("invalid_gemini_path")
    };
    let tail = rest
        .trim_start_matches('/')
        .strip_prefix("models/")
        .ok_or_else(bad)?;
    let (model, verb) = tail.rsplit_once(':').ok_or_else(bad)?;
    if model.trim().is_empty() {
        return Err(bad());
    }
    // UNBITRIUM_V1 D1(业主令①):三动词闭集(generateContent / streamGenerateContent /
    // countTokens;countTokens = 标准面腿,非推理,零计费,canonical 估算单源)。
    let (streaming, count_only) = match verb {
        "generateContent" => (false, false),
        "streamGenerateContent" => (true, false),
        "countTokens" => (false, true),
        _ => return Err(bad()),
    };
    Ok((model.to_string(), streaming, count_only))
}

/// ─── /v1/messages 入口(RECTIFY_V3 D13;Anthropic Messages 方言)────────────────
/// POST /v1/messages:Anthropic 方言入口。max_tokens 必填(方言契约);
/// 非流式 encode_anthropic_response / 流式 AnthropicEgressTranslator 出口;
/// 网关错误(含鉴权/限流/未知模型)以 Anthropic error 形态输出。
pub async fn messages_endpoint(
    State(app): State<BusinessState>,
    auth: GatewayAuth,
    ip: crate::client_ip::ClientIp,
    uri: axum::http::Uri,
    headers: HeaderMap,
    raw_body: String,
) -> Result<Response, GatewayError> {
    // SAMARIUM_V1 D6:逐协议启停门禁(停用 = 404 protocol_disabled)
    if !app
        .gateway_settings
        .load()
        .protocol_enabled("anthropic-messages")
    {
        return Err(GatewayError::not_found(
            WireApiError::new(
                "this protocol ingress is disabled by the administrator",
                hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
            )
            .with_code("protocol_disabled"),
        ));
    }
    let raw: Value = serde_json::from_str(&raw_body)
        .map_err(|e| anthropic_bad_request(&format!("invalid JSON body: {e}")))?;
    let mut unified =
        hermes_core_protocol_anthropic_messages::ingress::decode_anthropic_request(&raw)
            .map_err(|e| anthropic_bad_request(&e.to_string()))?;
    unified.session_id = session_id_of(&headers, Some(&raw));
    // UNBITRIUM_V1 D2:原生 Anthropic 请求保留客户端原始体(见 responses 同注)。
    // Claude Code 的 system cache_control / thinking signature / metadata 等
    // 只在原始体里完整;canonical 重建必丢。
    unified.raw_body = Some(raw);
    let model = unified.model.clone();
    // RHENIUM_V1 T2.1/T2.2:白名单头与 query 随请求下行。
    unified.forward_headers = utils::forward_headers(&headers);
    unified.forward_query = utils::forward_query(&uri);
    let rid = utils::request_id_from_headers(&headers);
    if let Some(resp) = crate::api::fence_response::gate(
        &app,
        &model,
        &unified,
        unified.stream,
        Protocol::AnthropicMessages,
        false,
    )
    .await
    {
        return Ok(resp);
    }

    match app
        .invoker
        .invoke_virtual_model(
            &auth.user_id,
            &ip.0,
            // GERMANIUM_V1 D1(V156):客户端 UA 随行落账(截断在提取点)。
            &utils::user_agent_from_headers(&headers),
            // SELENIUM_V1 D5(V177):受理腿路径随行落账
            "/v1/messages",
            auth.api_key_id,
            &model,
            &unified,
            &rid,
            // CALIBER_V1 D5:messages 入口方言 = anthropic-messages
            Protocol::AnthropicMessages,
        )
        .await
    {
        Ok(InvokeOutcome::Json(resp)) => {
            if let Some(blocked) = crate::api::fence_response::output_gate(
                &app,
                &model,
                &serde_json::to_string(&*resp).unwrap_or_default(),
                Protocol::AnthropicMessages,
                false,
            )
            .await
            {
                return Ok(blocked);
            }
            let enabled = app.gateway_settings.load().expose_upstream_model;
            let body = match native_envelope_for(&resp, Protocol::AnthropicMessages, &model) {
                Some(native) => Json(native),
                None => {
                    let envelope = resp.envelope.clone().unwrap_or(Value::Null);
                    // T11(2026-12-14 令⑪):encode 改 Result(多 choice 跨协议
                    // 不可承载 → 显式 422,禁静默截首响应)。
                    match hermes_core_protocol_anthropic_messages::ingress::encode_anthropic_response(
                        &envelope, &model,
                    ) {
                        Ok(v) => Json(v),
                        Err(e) => {
                            return Err(GatewayError::new(
                                StatusCode::UNPROCESSABLE_ENTITY,
                                WireApiError::new(
                                    e.to_string(),
                                    hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
                                )
                                .with_code("modality_unsupported"),
                            ));
                        }
                    }
                }
            };
            Ok(with_upstream_model_header(
                enabled,
                &resp,
                body.into_response(),
            ))
        }
        Ok(InvokeOutcome::Stream(handle)) => {
            let handle = match crate::api::fence_response::guard_stream(
                &app,
                &model,
                handle,
                Protocol::AnthropicMessages,
            )
            .await
            {
                Ok(handle) => handle,
                Err(response) => return Ok(response),
            };
            // RHENIUM_V1 T1.1:Anthropic 原生 leg 字节直通(上游 `message_stop`
            // 即终态)。旧形态逐帧重编码并额外追加非规范 `data: [DONE]`。
            if handle.passthrough == Some(Protocol::AnthropicMessages) {
                return Ok(raw_sse_response(handle));
            }
            let mut translator =
                hermes_core_protocol_anthropic_messages::ingress::AnthropicEgressTranslator::new(
                    &model,
                );
            let mut inner = handle.body;
            let mut sse_assembler = SseLineAssembler::default();
            let stream = async_stream::stream! {
                while let Some(item) = inner.next().await {
                    match item {
                        Ok(bytes) => {
                            // DYZPROSIUM_V1 D7 + RHENIUM_V1 T1.5:字节级行拼接
                            for line in sse_assembler.feed(&bytes) {
                                for chunk in translator.feed_line(&line) {
                                    yield Ok::<Bytes, axum::Error>(Bytes::from(chunk));
                                }
                            }
                        }
                        Err(e) => yield Err(axum::Error::new(e)),
                    }
                }
                for chunk in translator.feed_line("data: [DONE]") {
                    yield Ok(Bytes::from(chunk));
                }
                // RHENIUM_V1 T1.2:Anthropic 规范无 `data: [DONE]` —— 终态由
                // `message_stop` 表达;翻译器 `finish()` 已按方言补终帧。
            };
            let mut resp = axum::response::Response::new(axum::body::Body::from_stream(stream));
            resp.headers_mut().insert(
                axum::http::header::CONTENT_TYPE,
                axum::http::HeaderValue::from_static("text/event-stream; charset=utf-8"),
            );
            Ok(resp)
        }
        // Anthropic 入口错误必须以方言信封返回(D13;code 前置保留可解析性)。
        // CALIBER_V1 D5:稳定 code(如 protocol_not_supported_by_model)经
        // 非标 `error.code` 扩展透出,客户端机器可读判别。
        Err(ge) => {
            // HYDRARGYUM_V1 D6(令③):方言错误信封同样吃登记簿(文案模板 / 透传位)
            let ge = app.invoker.apply_registry(ge).await;
            let status = ge.status;
            let body = hermes_core_protocol_anthropic_messages::ingress::anthropic_error_with_code(
                status.as_u16(),
                "invalid_request_error",
                &ge.error.message,
                ge.error.code.as_deref(),
            );
            Ok((status, Json(body)).into_response())
        }
    }
}

/// Anthropic 入口的 400 快捷构造(方言信封)。
fn anthropic_bad_request(message: &str) -> GatewayError {
    GatewayError::bad_request(message)
}

/// Gemini 入口错误必须以 Google RPC 方言信封返回(非 OpenAI 形):
/// `{"error":{"code":<http>, "message":..., "status":"INVALID_ARGUMENT", ...}}`。
/// 只改错误体,保留 Retry-After / 限流头;成功响应原样不动。
pub async fn gemini_error_envelope_middleware(
    req: Request,
    next: axum::middleware::Next,
) -> Response {
    let is_gemini = req.uri().path().starts_with("/v1beta/models/");
    let resp = next.run(req).await;
    if !is_gemini || !(resp.status().is_client_error() || resp.status().is_server_error()) {
        return resp;
    }
    let (parts, body) = resp.into_parts();
    let Ok(bytes) = axum::body::to_bytes(body, 1 << 20).await else {
        return Response::from_parts(parts, axum::body::Body::empty());
    };
    let value: serde_json::Value =
        serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);
    let err = value
        .get("error")
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let message = err
        .get("message")
        .and_then(|m| m.as_str())
        .unwrap_or("request failed")
        .to_string();
    let code = err.get("code").and_then(|c| c.as_str()).map(str::to_string);
    let details = match code.as_deref() {
        Some(c) => serde_json::json!([
            {"@type": "type.googleapis.com/google.rpc.ErrorInfo", "reason": c}
        ]),
        None => serde_json::json!([]),
    };
    let status = parts.status;
    let envelope = serde_json::json!({"error": {
        "code": status.as_u16(),
        "message": message,
        "status": gemini_status_name(status.as_u16()),
        "details": details
    }});
    let mut headers = parts.headers;
    headers.remove(axum::http::header::CONTENT_LENGTH);
    headers.remove(CONTENT_TYPE);
    let mut out = (status, Json(envelope)).into_response();
    for (k, v) in headers {
        if let Some(k) = k {
            out.headers_mut().insert(k, v);
        }
    }
    out
}

fn gemini_status_name(status: u16) -> &'static str {
    match status {
        400 => "INVALID_ARGUMENT",
        401 => "UNAUTHENTICATED",
        403 => "PERMISSION_DENIED",
        404 => "NOT_FOUND",
        409 => "ABORTED",
        429 => "RESOURCE_EXHAUSTED",
        499 => "CANCELLED",
        500 => "INTERNAL",
        501 => "UNIMPLEMENTED",
        503 => "UNAVAILABLE",
        504 => "DEADLINE_EXCEEDED",
        _ if status >= 500 => "INTERNAL",
        _ => "UNKNOWN",
    }
}
