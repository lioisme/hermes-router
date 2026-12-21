//! 统一错误类型:网关所有 handler 的 `Err` 形态,输出 OpenAI 错误信封(BP §9)。

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;

// ─── OpenAI 错误对象(平台侧自持;GADOLINIUM_V1 D4)────────────────────────
// wire 形态与 `crate::error::ApiError` 同形(官方四
// 字段 + pricingUrl 容忍键;serde 序列化逐字节兼容)—— 本 crate 禁依赖
// drivers 家族(GD-01),错误对象按官方契约自持,跨 crate 一致性由
// contract.rs 契约测试与 V11 信封钉死。
use serde::{Deserialize, Serialize};

pub const ERROR_TYPE_INVALID_REQUEST: &str = "invalid_request_error";
pub const ERROR_TYPE_SERVER: &str = "server_error";
pub const ERROR_TYPE_RATE_LIMIT: &str = "requests";
pub const ERROR_TYPE_INSUFFICIENT_QUOTA: &str = "insufficient_quota";

pub const ERROR_CODE_RATE_LIMIT_EXCEEDED: &str = "rate_limit_exceeded";

/// UNBITRIUM_V1 D4(业主令⑤):上游余额/额度耗尽(成功率分母扣除位;动态码)。
pub const ERROR_CODE_UPSTREAM_BILLING: &str = "upstream_billing";
/// 上游拒绝但请求体合法(400;动态码;文案网关固定)。
pub const ERROR_CODE_INVALID_PAYLOAD: &str = "invalid_payload";
/// 上游不接受请求中的某参数(400;动态码)。
pub const ERROR_CODE_UNSUPPORTED_PARAMETER: &str = "unsupported_parameter";
pub const ERROR_CODE_INSUFFICIENT_QUOTA: &str = "insufficient_quota";
/// UNTRIHEXIUM_V1 令⑬(2026-11-19):上游配额/限流耗尽(FailureClass::Quota;503;
/// 生产取证 = opencode 免费档 429 FreeUsageLimitError 全桶,旧泛码
/// `upstream_error` 不可读致业主误读「非 opencode 客户端」)。
pub const ERROR_CODE_UPSTREAM_QUOTA: &str = "upstream_quota_exhausted";

/// UNBITRIUM_V1 D4(业主令⑤):类别→网关码的**声明面**(parity 读取;状态 =
/// `gateway_status_for` 的静态映射;码面消费单源 = invoker `gateway_client_error`
/// 同常量)。DB_FAULT_CODES 同型先例。
pub const GATEWAY_CLASS_ERROR_CODES: [(&str, u16); 4] = [
    (ERROR_CODE_UPSTREAM_BILLING, 503),
    (ERROR_CODE_INVALID_PAYLOAD, 400),
    (ERROR_CODE_UNSUPPORTED_PARAMETER, 400),
    (ERROR_CODE_UPSTREAM_QUOTA, 503),
];
pub const ERROR_CODE_MODEL_NOT_FOUND: &str = "model_not_found";

/// OpenAI error object(官方四字段恒出线;`param`/`code` 缺省 null)。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ApiError {
    pub message: String,
    #[serde(rename = "type")]
    pub type_: String,
    pub param: Option<String>,
    pub code: Option<String>,
    #[serde(
        rename = "pricingUrl",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub pricing_url: Option<String>,
}

impl ApiError {
    pub fn new(message: impl Into<String>, type_: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            type_: type_.into(),
            param: None,
            code: None,
            pricing_url: None,
        }
    }

    pub fn with_code(mut self, code: impl Into<String>) -> Self {
        self.code = Some(code.into());
        self
    }

    pub fn with_param(mut self, param: impl Into<String>) -> Self {
        self.param = Some(param.into());
        self
    }
}

impl ApiError {
    /// CURIUM CU-21:统一封套单点(shared::openai_error_envelope)+ 本域附加成员
    /// (`pricingUrl`,字段序在四字段之后,与既有 derive 序列化逐字节同序)。
    pub fn to_envelope_value(&self) -> serde_json::Value {
        let mut v = hermes_core_ai_lexicon::message_template::openai_error_envelope(
            &self.message,
            &self.type_,
            self.param.as_deref(),
            self.code.as_deref(),
        );
        if let Some(url) = &self.pricing_url {
            v["error"]["pricingUrl"] = serde_json::json!(url);
        }
        v
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for ApiError {}

pub const ERROR_CODE_INVALID_API_KEY: &str = "invalid_api_key";

/// 官方措辞构造器(fixed English;与 drivers wire::openai 同文 — 错误信封
/// 两处同文案由 contract.rs 契约测试钉一致,平台侧自持避免 drivers 依赖)。
pub fn err_invalid_api_key(redacted: &str) -> ApiError {
    ApiError::new(
        format!(
            "Incorrect API key provided: {}. You can find your API key at \
             https://platform.openai.com/account/api-keys.",
            hermes_core_primitives::crypto::redact_key(redacted)
        ),
        ERROR_TYPE_INVALID_REQUEST,
    )
    .with_code(ERROR_CODE_INVALID_API_KEY)
}

pub fn err_model_not_found(model: &str) -> ApiError {
    ApiError::new(
        format!(
            "The model `{}` does not exist or you do not have access to it.",
            model
        ),
        ERROR_TYPE_INVALID_REQUEST,
    )
    .with_param("model")
    .with_code(ERROR_CODE_MODEL_NOT_FOUND)
}

pub fn err_invalid_json(detail: &str) -> ApiError {
    ApiError::new(
        format!("We could not parse the JSON body of your request: {detail}."),
        ERROR_TYPE_INVALID_REQUEST,
    )
}

/// 文案与 `drivers wire::openai::err_missing_content_type` 逐字同(契约测试)。
pub fn err_missing_content_type() -> ApiError {
    ApiError::new(
        "The 'Content-Type' header must be 'application/json'.",
        ERROR_TYPE_INVALID_REQUEST,
    )
}

pub fn err_server() -> ApiError {
    ApiError::new(
        "The server had an error while processing your request.",
        ERROR_TYPE_SERVER,
    )
    .with_code("internal_error")
}

/// UNBITRIUM_V1 D4(业主令⑥):上游响应不可读的**固定文案** —— `detail` 只进
/// 服务端日志,不再拼进客户端信封(旧形把上游原文/内部细节外泄,A11)。
pub fn err_bad_gateway(detail: &str) -> ApiError {
    let _ = detail;
    ApiError::new(
        "The upstream service returned an invalid response.",
        ERROR_TYPE_SERVER,
    )
    .with_code("upstream_unavailable")
}

/// 429 限流响应元数据(STACK_V1 S3.1):`Retry-After` + `X-RateLimit-*`
/// 注入单源(P3 行业约定;Limit 为计数维度生效限额,Remaining 恒 0,
/// Reset = 最老记录出窗的 epoch 秒下界)。
#[derive(Debug, Clone)]
pub struct RateLimitInfo {
    /// 建议重试秒数(Retry-After 头)
    pub retry_after: u32,
    /// 本窗生效限额(X-RateLimit-Limit;None = 非计数维度,如 USD 额度窗)
    pub limit: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct UpstreamFailureFacts {
    pub message: String,
    pub code: Option<String>,
}

/// 网关错误:HTTP 状态 + OpenAI 错误信封。
#[derive(Debug, Clone)]
pub struct GatewayError {
    pub status: StatusCode,
    /// Box 化以控制 `GatewayError` 尺寸(与 `rate_limit` / `raw_error` 同纪律:
    /// 本类型是**每个**端点 `Result` 的 Err 臂,`ApiError` 四字段合 96B 会把全仓
    /// 函数集体推进 `clippy::result_large_err` 红测)。
    pub error: Box<ApiError>,
    /// 429 限流面(Some = 注入 Retry-After + X-RateLimit-*;None = 其他状态)。
    /// Box 化以控制 `GatewayError` 尺寸(clippy::result_large_err,与 raw_error 同纪律)。
    pub rate_limit: Option<Box<RateLimitInfo>>,
    /// 上游 `error` 对象完整 JSON —— **仅事实位**(台账 `upstream_detail` 从它取值,
    /// 必须完整);客户端响应永不含它(第一百一十九次业主令⑨:上游信息只在管理端
    /// 全局用量可见)。TRANSPARENT_V1 A6 的客户端透传与其配置位已随该令退役。
    /// Box 化以控制 `GatewayError` 尺寸(clippy::result_large_err)。
    pub raw_error: Option<Box<serde_json::Value>>,
    /// CADMIUM_V1 R6(V141):这次失败的**语义类别**(主责域字符串闭集:
    /// driver/upstream/client/offer/routing/platform)。GADOLINIUM_V1 D4:
    /// drivers `FailureClass` 枚举 → 主责域字符串的归类在业务编排
    /// (`map_driver_error`)完成;本字段只承载归类结果(平台 crate 零
    /// drivers 依赖;`error_source()` 由本字段驱动,判据同 V141)。
    pub fault: Option<String>,

    /// 上游追踪单号(GERMANIUM_V1 D1 / V156):仅「真实收到过应答」的失败有值
    /// (`map_driver_error` 从 `DriverError::Upstream.request_id` 搬运)。
    /// 平台自产错误与传输失败(无应答)= None,不伪造。
    pub upstream_request_id: Option<String>,
    /// UNBITRIUM_V1 D4(业主令⑥):上游**真实 HTTP 状态码** —— 仅管理端台账
    /// (`call_logs.upstream_status` / `call_matches`)消费,**永不出客户端面**。
    /// `self.status` 自此恒为网关自有状态(客户端可见),两者解耦:A10 根因
    /// (上游状态原样当客户端状态)的承载位。
    pub upstream_status: Option<u16>,
    /// 上游 `Retry-After` 秒数(YTTRIUM_V1 D1.4/V234):仅「真实收到过应答且
    /// 上游明示」的失败有值(`map_driver_error` 从 `DriverError::Upstream.retry_after`
    /// 搬运);冷却时长取 `max(settings 地板, 本值)`,封顶 3600s。平台自产错误
    /// (自带 Retry-After 的 429 走 `rate_limit` 面,两码事)= None。
    pub upstream_retry_after: Option<u32>,
    /// 服务端归因与规则匹配事实，不序列化到客户端错误面。
    pub upstream_failure: Option<Box<UpstreamFailureFacts>>,
    /// UNBITRIUM_V1 D4(业主令⑪):**禁止重撮合**标记 —— 200-空回复在
    /// `rematch_on_empty = false` 时仍按失败记账,但不再换腿(延迟敏感形态)。
    pub no_rematch: bool,
    pub retry_after_secs: Option<u64>,
}

impl GatewayError {
    pub fn new(status: StatusCode, error: ApiError) -> Self {
        Self {
            status,
            error: Box::new(error),
            rate_limit: None,
            raw_error: None,
            fault: None,
            upstream_request_id: None,
            upstream_status: None,
            upstream_retry_after: None,
            upstream_failure: None,
            no_rematch: false,
            retry_after_secs: None,
        }
    }

    /// 附加语义类别(CADMIUM_V1 R6;主责域字符串闭集,归类在业务编排)。
    pub fn with_fault(mut self, fault: impl Into<String>) -> Self {
        self.fault = Some(fault.into());
        self
    }

    /// UNBITRIUM_V1 D4(业主令⑥):附上游真实 HTTP 状态(仅台账消费位)。
    pub fn with_upstream_status_raw(mut self, status: u16) -> Self {
        self.upstream_status = Some(status);
        self
    }

    /// UNBITRIUM_V1 D4(业主令⑪):标记「本次失败不重撮合」。
    pub fn with_no_rematch(mut self) -> Self {
        self.no_rematch = true;
        self
    }

    /// 这次失败的**主责域**(V141「一失败一主责」;判据 = fault 字符串,
    /// 与 drivers-trait FailureClass 归类等值 — 归类映射住业务编排单点)。
    pub fn error_source(&self) -> &'static str {
        // fault 词表 = drivers-trait `FailureClass::as_str()`(camelCase 闭集)。
        // HYDRARGYUM_V1 D7(第七十次业主令③ / ADR-HG-04)归域改判:
        //   · `transport`(连不上/超时)与 `parse`(上游返了不可解读的体)**主责在上游**
        //     —— 事实由上游侧造成,客户端文案与台账徽标必须直出「上游…」;
        //   · `buildRequest`(底座自认请求非法)与 `unsupported`(驱动不支持该能力)
        //     仍是平台/驱动侧事实 ⇒ 留 `driver`。
        // 旧形态把四类一律归 driver ⇒ 「上游透传」徽标不亮、`upstream_status` 缺失,
        // 上游故障被读成网关故障(审计 V-007 现网取证)。
        match self.fault.as_deref() {
            Some("buildRequest" | "build_request" | "unsupported") => "driver",
            // 2026-12-12 业主令②:责任域由 `FailureClass::source()` 单源派生；
            // 这里只做字符串逆映射，不再按状态码区间二次改判。
            Some(
                "invalidPayload" | "invalid_payload" | "unsupportedParam" | "unsupported_param",
            ) => "client",
            Some(_) => "upstream",
            None => match self.error.code.as_deref() {
                Some("model_not_found") => "client",
                Some("model_withdrawn") => "offer",
                Some(
                    "no_physical_models_routed"
                    | "model_inactive"
                    | "protocol_not_supported_by_model"
                    | "route_target_missing"
                    | "endpoint_leg_unavailable"
                    | "credential_unavailable"
                    | "credential_not_set"
                    | "vendor_unavailable"
                    | "no_available_upstream",
                ) => "routing",
                Some(
                    "provider_capacity_exhausted"
                    | "provider_credential_cooling"
                    | "rate_limit_exceeded"
                    | "quota_exceeded"
                    | "concurrency_limit_exceeded"
                    | "internal_error"
                    | "upstream_unavailable",
                ) => "platform",
                Some(c) if c.starts_with("driver_") => "driver",
                // 无 fault、无登记码 = 网关自产事实；状态码不再冒充客户端责任。
                _ => "platform",
            },
        }
    }

    /// `call_logs.upstream_status` 列取值(主责在上游/驱动才带)。
    ///
    /// UNBITRIUM_V1 D4(业主令⑥):**真实上游状态**住 `upstream_status` 字段
    /// (管理端台账位),与客户端可见的 `self.status`(网关自有)解耦 ——
    /// 两者相等仅当网关未做状态改判。
    pub fn upstream_status_column(&self) -> Option<i64> {
        // RHENIUM_V1 T3.2:客户端可归因的上游 4xx 也要留真实上游状态(台账事实),
        // 归域与状态是两个维度,不互相吞。
        (matches!(self.error_source(), "upstream" | "driver" | "client")
            || self.upstream_status.is_some())
        .then(|| {
            self.upstream_status
                .map(i64::from)
                .unwrap_or_else(|| i64::from(self.status.as_u16()))
        })
    }

    /// 附加上游追踪单号(GERMANIUM_V1 D1;唯一调用点 = `map_driver_error`)。
    pub fn with_upstream_request_id(mut self, rid: Option<String>) -> Self {
        self.upstream_request_id = rid;
        self
    }

    /// 附加上游 `Retry-After` 秒数(YTTRIUM_V1 D1.4/V234;唯一调用点 =
    /// `map_driver_error`)。冷却时长消费点 = `maybe_demote`。
    pub fn with_upstream_retry_after(mut self, secs: Option<u32>) -> Self {
        self.upstream_retry_after = secs;
        self
    }

    /// 主责域闭集(单源;`error_source()` 只能产出这六个值,管理端筛选按同一表校验)。
    ///
    /// 立成常量而不是两端各抄一份:筛选与写侧一旦不同源,「筛了个不存在的值 = 零行」
    /// 会被读成「这段时间没有这类失败」。
    pub const ERROR_SOURCES: [&str; 6] = [
        "client", "offer", "routing", "driver", "upstream", "platform",
    ];

    /// GALLIUM_V1 D10(ADR-G2 / Q2 批准):**保护性拒绝**稳定码闭集 ——
    /// 平台自保**生效**(限流/额度/并发),不是平台故障。M-P 分母扣除它们
    /// (触发器/重建/读侧三处同吃本闭集;`usage_rollup_hourly.
    /// protection_rejected_calls` 度量列,迁移 049)。社区网关 `ClassifyRelayOutcome`
    /// 判 Ignored 的同形态:扣除必须配可见性(分诊端点 `protection_rejected`)。
    // 退役码仅由 usage 历史口径保留；此处登记仍可产出的保护拒绝。
    pub const PROTECTION_REJECTION_CODES: [&str; 3] = [
        "rate_limit_exceeded",
        "provider_capacity_exhausted",
        "provider_credential_cooling",
    ];

    /// 这次失败的**主责域**(CADMIUM_V1 R4 / 不变量 V141「一失败一主责」)。
    ///
    /// 派生而非逐调用点手填:同一事实写两处必然漂移(本仓已为此付过学费,见
    /// V21「一指标一名一值」与 AP12「键四端对等」两族的成因)。序 = 先语义类别
    /// (错误本体最硬的信息),再平台稳定码表,最后状态码档。
    /// 附加上游原始 error 对象(响应体透传用)。
    pub fn with_raw_error(mut self, raw: serde_json::Value) -> Self {
        self.raw_error = Some(Box::new(raw));
        self
    }

    /// 附加稳定 code(PORTAL_V3:前端 ERROR_CODE_KEYS 精确本地化;
    /// 委托 ApiError::with_code,与既有用法同源)。
    pub fn with_code(mut self, code: impl Into<String>) -> Self {
        self.error = Box::new(self.error.with_code(code));
        self
    }

    /// STACK_V1 S3.1:附本窗生效限额(429 响应头 X-RateLimit-Limit 来源)。
    pub fn with_rate_limit_limit(mut self, limit: i64) -> Self {
        if let Some(info) = self.rate_limit.as_mut() {
            info.limit = Some(limit);
        }
        self
    }

    pub fn unauthorized(err: ApiError) -> Self {
        Self::new(StatusCode::UNAUTHORIZED, err)
    }

    pub fn forbidden(msg: &str) -> Self {
        Self::new(
            StatusCode::FORBIDDEN,
            ApiError::new(msg.to_string(), ERROR_TYPE_INVALID_REQUEST),
        )
    }

    pub fn not_found(err: ApiError) -> Self {
        Self::new(StatusCode::NOT_FOUND, err)
    }

    pub fn bad_request(msg: &str) -> Self {
        Self::new(
            StatusCode::BAD_REQUEST,
            ApiError::new(msg.to_string(), ERROR_TYPE_INVALID_REQUEST),
        )
    }

    pub fn conflict(msg: &str) -> Self {
        Self::new(
            StatusCode::CONFLICT,
            ApiError::new(msg.to_string(), ERROR_TYPE_INVALID_REQUEST),
        )
    }

    /// LUTETIUM_V2 D3(第六十九次业主令①⑨;ADR-LU-04):**余额不足**
    /// (预授权冻结失败)—— HTTP **402 Payment Required**(RFC 9110 §15.5.2
    /// 的支付语义位),`type = insufficient_quota`(与钱包面既有码族同源),
    /// `code = insufficient_balance`(与订阅购买腿同码,前端同一文案键)。
    ///
    /// 为什么不是 429:这是「钱不够」不是「太快了」—— 429 会让客户端退避重试
    /// (退避一万次也还是没钱),402 才是可判的动作(去充值)。
    pub fn payment_required(msg: &str) -> Self {
        Self::new(
            StatusCode::PAYMENT_REQUIRED,
            ApiError::new(msg.to_string(), ERROR_TYPE_INSUFFICIENT_QUOTA)
                .with_code("insufficient_balance"),
        )
    }

    // ─── ORION_V1 D14:管理员可定制文案变体(_msg)─────────────────────────
    // settings `error_*` 键组经 `db::settings::rendered_error_message` 渲染后
    // 传入;code/type 面与标准变体逐字段一致,仅 message 可覆盖。

    /// RPM 超限(自定义文案)。
    pub fn rate_limit_requests_msg(message: String, retry_after: u64) -> Self {
        Self {
            status: StatusCode::TOO_MANY_REQUESTS,
            error: Box::new(
                ApiError::new(message, ERROR_TYPE_RATE_LIMIT)
                    .with_code(ERROR_CODE_RATE_LIMIT_EXCEEDED),
            ),
            rate_limit: Some(Box::new(RateLimitInfo {
                retry_after: retry_after.min(u32::MAX as u64) as u32,
                limit: None,
            })),
            raw_error: None,
            fault: None,
            upstream_request_id: None,
            upstream_status: None,
            upstream_retry_after: None,
            upstream_failure: None,
            no_rematch: false,
            retry_after_secs: None,
        }
    }

    pub fn server() -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, err_server())
    }

    pub fn bad_gateway(detail: &str) -> Self {
        Self::new(StatusCode::BAD_GATEWAY, err_bad_gateway(detail))
    }

    pub fn service_unavailable(msg: &str) -> Self {
        Self::new(
            StatusCode::SERVICE_UNAVAILABLE,
            ApiError::new(msg.to_string(), ERROR_TYPE_SERVER),
        )
    }

    /// OGANESSON_V1 T3.4:容量耗尽 = 可重试事实 → 429 + Retry-After(缺省 5s;
    /// 调用点可用实际排队结果覆盖秒数)。
    pub fn provider_capacity_exhausted() -> Self {
        let mut error = Self::new(
            StatusCode::TOO_MANY_REQUESTS,
            ApiError::new(
                "Provider capacity is temporarily unavailable.",
                ERROR_TYPE_RATE_LIMIT,
            )
            .with_code("provider_capacity_exhausted"),
        );
        error.retry_after_secs = Some(5);
        error
    }

    /// 冷却中的凭据 = 可重试事实 → 429;调用点按实际冷却窗注入 Retry-After。
    pub fn provider_credential_cooling() -> Self {
        Self::new(
            StatusCode::TOO_MANY_REQUESTS,
            ApiError::new(
                "Provider credentials are temporarily cooling down.",
                ERROR_TYPE_RATE_LIMIT,
            )
            .with_code("provider_credential_cooling"),
        )
    }

    /// 管理端资源不存在(非 OpenAI 方言,通用 not_found_error)。
    pub fn admin_not_found() -> Self {
        Self::new(
            StatusCode::NOT_FOUND,
            ApiError::new("resource not found".to_string(), ERROR_TYPE_INVALID_REQUEST),
        )
    }
}

impl IntoResponse for GatewayError {
    fn into_response(self) -> Response {
        // 第一百一十九次业主令⑨:客户端**只**见本网关状态 —— 信封恒由网关重建
        // (`raw_error` 是台账事实位,永不出线)。旧形按 `client_hidden` /
        // 上游非空 message 两态透传提供商原文与私有成员(TRANSPARENT_V1 A6),
        // 属「上游状态信息外泄」根因,随本令整体退役。
        let mut resp = (self.status, Json(self.error.to_envelope_value())).into_response();
        if let Some(seconds) = self.retry_after_secs {
            resp.headers_mut().insert(
                axum::http::header::RETRY_AFTER,
                axum::http::HeaderValue::from_str(&seconds.to_string())
                    .expect("digits are a valid header value"),
            );
        }
        if let Some(info) = self.rate_limit {
            // STACK_V1 S3.1:429 响应头单源 —— Retry-After + X-RateLimit-
            // Limit/Remaining/Reset(P3 行业约定;Remaining = 0 拒绝面,
            // Reset = 最老记录出窗 epoch 秒下界,与 Retry-After 同源;
            // 额度窗 429 不带 Limit —— 语义为 USD 配额)
            let headers = resp.headers_mut();
            headers.insert(
                axum::http::header::RETRY_AFTER,
                axum::http::HeaderValue::from_str(&info.retry_after.to_string())
                    .expect("digits are a valid header value"),
            );
            if let Some(limit) = info.limit {
                if let Ok(v) = axum::http::HeaderValue::from_str(&limit.to_string()) {
                    headers.insert(axum::http::HeaderName::from_static("x-ratelimit-limit"), v);
                }
            }
            headers.insert(
                axum::http::HeaderName::from_static("x-ratelimit-remaining"),
                axum::http::HeaderValue::from_static("0"),
            );
            let reset = hermes_core_primitives::time::now_epoch() + i64::from(info.retry_after);
            if let Ok(v) = axum::http::HeaderValue::from_str(&reset.to_string()) {
                headers.insert(axum::http::HeaderName::from_static("x-ratelimit-reset"), v);
            }
        }
        resp
    }
}

impl From<hermes_router_http_auth::ResolveError> for GatewayError {
    /// APOGEE_V1 D4:鉴权关节错误信封直映网关错误;PLATINUM_V1 D2 腿 b 起
    /// 关节产出方言中立域错误(status + kind + message + code),本映射点 =
    /// OpenAI 官方信封构造位(与旧输出逐字节等价: type 恒
    /// invalid_request_error、param 恒 null、code 按 kind)。
    fn from(e: hermes_router_http_auth::ResolveError) -> Self {
        match e {
            hermes_router_http_auth::ResolveError::Auth(a) => {
                let mut api = ApiError::new(a.message, ERROR_TYPE_INVALID_REQUEST);
                if let Some(code) = a.code {
                    api = api.with_code(code);
                }
                Self::new(a.status, api)
            }
            hermes_router_http_auth::ResolveError::Db(e) => Self::from(e),
        }
    }
}

/// HYDRARGYUM_V1 D7b(V-014 / 第七十次业主令③):**DB 故障分档**稳定码。
///
/// 旧形态一律塌成 `internal_error` ⇒ 现网 26 条 DB 故障在管理端无法归因
/// (「服务器出错了」既不能定位也不能分流)。三档与 SQLite 结果码一一对应:
/// * `db_constraint` —— 约束冲突(UNIQUE/FK/CHECK/NOT NULL/PK;SQLite 扩展码 19/275/
///   787/1299/1555/2067)。**到这一层说明调用点没有就地处理**,是缺陷信号;
/// * `db_busy` —— 锁竞争/忙(5/6/261/262):可重试,与「库坏了」是两件事;
/// * `db_unavailable` —— 其余(连接/池耗尽/损坏/未找到)。
///
/// 用户面文案仍是通用串(**SQL 原文绝不外泄**);分档只进台账稳定码与观测面。
pub const DB_FAULT_CONSTRAINT: &str = "db_constraint";
pub const DB_FAULT_BUSY: &str = "db_busy";
pub const DB_FAULT_UNAVAILABLE: &str = "db_unavailable";

/// DB 故障三档的**声明面**(码, HTTP 状态)。
///
/// 为什么需要这一面:三码由 `db_error_code()` 动态给出,源码里**没有**
/// `.with_code("…")` 字面量 ⇒ 字面量提取面看不见它们。此表即该形态的登记位,
/// 供 `scripts/validation/error_registry_parity.mjs` 读取(与已入库 SQL 两输入互证),
/// 也是 `db_error_code()` 的取值单源。
pub const DB_FAULT_CODES: [(&str, u16); 3] = [
    // 约束冲突到这一层 = 调用点缺陷(500);busy/unavailable = 服务暂不可用
    // (503,可重试;OGANESSON_V1 T3.4)。
    (DB_FAULT_CONSTRAINT, 500),
    (DB_FAULT_BUSY, 503),
    (DB_FAULT_UNAVAILABLE, 503),
];

pub fn db_error_code(e: &sqlx::Error) -> &'static str {
    match e {
        sqlx::Error::Database(db) => match db.code().as_deref() {
            Some("19" | "275" | "787" | "1299" | "1555" | "2067") => DB_FAULT_CONSTRAINT,
            Some("5" | "6" | "261" | "262") => {
                crate::metrics::record_db_busy();
                DB_FAULT_BUSY
            }
            _ => DB_FAULT_UNAVAILABLE,
        },
        sqlx::Error::PoolTimedOut | sqlx::Error::PoolClosed => DB_FAULT_UNAVAILABLE,
        _ => DB_FAULT_UNAVAILABLE,
    }
}

impl From<sqlx::Error> for GatewayError {
    fn from(e: sqlx::Error) -> Self {
        // V-014:分档落码;OGANESSON_V1 T3.4:busy/unavailable → 503(可重试),
        // 约束冲突 → 500(调用点缺陷信号)。
        let code = db_error_code(&e);
        tracing::error!(error = %e, code, "db error");
        let mut api = ApiError::new(
            "The server had an error while processing your request.",
            ERROR_TYPE_SERVER,
        );
        api.code = Some(code.to_string());
        let status = DB_FAULT_CODES
            .iter()
            .find(|(known, _)| *known == code)
            .map(|(_, status)| {
                StatusCode::from_u16(*status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR)
            })
            .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        Self::new(status, api)
    }
}

/// OBSIDIAN_V1 D5:设置预置行缺失/值非法 → 500 `config_unavailable`。
/// 读取层不再有代码缺省回落位,故配置故障必须**可见**,而不是被某个常量掩盖。
impl From<hermes_router_account::settings::ConfigError> for GatewayError {
    fn from(e: hermes_router_account::settings::ConfigError) -> Self {
        match e {
            hermes_router_account::settings::ConfigError::Db(inner) => Self::from(inner),
            other => {
                tracing::error!(error = %other, "preset setting unreadable");
                Self::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    ApiError::new(other.to_string(), ERROR_TYPE_SERVER).with_code(other.code()),
                )
            }
        }
    }
}

/// OBSIDIAN_V1 D5:邮箱准入门错误面(Policy 臂 = 配置故障 500,
/// Violation 臂 = 400 稳定 code 单源)。
impl From<hermes_router_account::email_policy::EmailGuardError> for GatewayError {
    fn from(e: hermes_router_account::email_policy::EmailGuardError) -> Self {
        match e {
            hermes_router_account::email_policy::EmailGuardError::Policy(cfg) => Self::from(cfg),
            hermes_router_account::email_policy::EmailGuardError::Violation(v) => {
                Self::bad_request(v.message()).with_code(v.code())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// HYDRARGYUM_V1 D7b(AC-19 / V-014):DB 故障三档分类必须与 SQLite 结果码一一对应。
    ///
    /// 用**真实 sqlx 错误**取证(不自造枚举,也不依赖 sqlx 私有构造器):
    /// 真库上触发 UNIQUE / NOT NULL / 缺表,断言各归其档;三码全部落在
    /// `DB_FAULT_CODES` 声明面内(码面单源)。
    #[tokio::test]
    async fn db_fault_classes_cover_the_sqlite_result_codes() {
        for (code, status) in DB_FAULT_CODES {
            let expected = if code == DB_FAULT_CONSTRAINT {
                500
            } else {
                503
            };
            assert_eq!(status, expected, "分档状态: {code}");
        }
        let pool = sqlx::SqlitePool::connect("sqlite::memory:").await.unwrap();
        sqlx::query("CREATE TABLE t (id INTEGER PRIMARY KEY, v TEXT NOT NULL UNIQUE)")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO t (id, v) VALUES (1, 'a')")
            .execute(&pool)
            .await
            .unwrap();

        // UNIQUE 冲突(2067)与 NOT NULL(1299)同属约束档
        let e = sqlx::query("INSERT INTO t (id, v) VALUES (2, 'a')")
            .execute(&pool)
            .await
            .expect_err("UNIQUE 冲突");
        assert_eq!(db_error_code(&e), DB_FAULT_CONSTRAINT, "{e}");
        let e = sqlx::query("INSERT INTO t (id, v) VALUES (3, NULL)")
            .execute(&pool)
            .await
            .expect_err("NOT NULL");
        assert_eq!(db_error_code(&e), DB_FAULT_CONSTRAINT, "{e}");

        // 缺表等其余形态 ⇒ 不可用(不伪装成约束,也不伪装成忙)
        let e = sqlx::query("SELECT * FROM nope")
            .execute(&pool)
            .await
            .expect_err("缺表");
        assert_eq!(db_error_code(&e), DB_FAULT_UNAVAILABLE, "{e}");
        assert_eq!(
            db_error_code(&sqlx::Error::RowNotFound),
            DB_FAULT_UNAVAILABLE,
            "非数据库层错误同样归不可用"
        );
        // 忙/锁档在真实环境不可稳定复现(需并发写锁),以声明面存在性为判据
        assert!(DB_FAULT_CODES.iter().any(|(c, _)| *c == DB_FAULT_BUSY));
    }

    fn gated(status: u16, code: Option<&str>, fault: Option<&str>) -> GatewayError {
        let mut api = ApiError::new("probe".to_string(), ERROR_TYPE_SERVER);
        if let Some(c) = code {
            api = api.with_code(c);
        }
        let e = GatewayError::new(StatusCode::from_u16(status).unwrap(), api);
        match fault {
            Some(f) => e.with_fault(f),
            None => e,
        }
    }

    /// HYDRARGYUM_V1 D7(业主令③ / ADR-HG-04):上游侧事实一律归 `upstream`,
    /// 平台/驱动自认事实才留 `driver` —— 文案与「上游透传」徽标都吃这一判定。
    #[test]
    fn upstream_side_faults_attribute_to_upstream() {
        for fault in [
            "transport",
            "parse",
            "rateLimit",
            "capacity",
            "quota",
            "envelope_unrecognized",
        ] {
            assert_eq!(
                gated(502, Some("upstream_transport"), Some(fault)).error_source(),
                "upstream",
                "fault={fault} 应归上游(令③:上游来源必须直出上游)",
            );
        }
    }

    #[test]
    fn driver_side_faults_stay_driver() {
        for fault in ["buildRequest", "unsupported"] {
            assert_eq!(
                gated(502, Some("driver_build_request"), Some(fault)).error_source(),
                "driver",
                "fault={fault} 是平台/驱动侧事实,不得甩给上游",
            );
        }
    }

    /// 无 fault 时按稳定码名单归域(与 V141 一失败一主责同律,改判只动 fault 半区)。
    #[test]
    fn code_table_attribution_unchanged() {
        assert_eq!(
            gated(404, Some("model_not_found"), None).error_source(),
            "client"
        );
        assert_eq!(
            gated(503, Some("model_withdrawn"), None).error_source(),
            "offer"
        );
        assert_eq!(
            gated(503, Some("no_physical_models_routed"), None).error_source(),
            "routing"
        );
        assert_eq!(
            gated(429, Some("rate_limit_exceeded"), None).error_source(),
            "platform"
        );
        assert_eq!(
            gated(503, Some("credential_not_set"), None).error_source(),
            "routing"
        );
    }
}
