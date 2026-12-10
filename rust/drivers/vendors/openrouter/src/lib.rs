//! hermes-router-vendor-openrouter — OpenRouter 厂商驱动(CRAFT_V1 D5)。
//!
//! **内置厂商(CRAFT_V1 D1)**:manifest 声明内置接入点
//! (`https://openrouter.ai/api/v1`)与内置 UA;底座据 manifest 机械种入
//! channel_endpoints(仅可启停)。账号类型仅 Key(无匿名语义)。
//!
//! **原生协议优先(CRAFT_V1 D5 拍板①)**:仅声明原生支持的
//! openai-completions 出口腿(OpenRouter 为 OpenAI 兼容聚合;/responses、
//! /messages 非原生,不做协议转换);目录发现复用 OpenAI 兼容 `GET /models`。
//!
//! **无状态宪法(CRAFT_V1 D3)**:零缓存、零共享可变态;HTTP 一律使用装配层
//! 注入 client(本 crate 持有 clone = 装配层所有物)。

use async_trait::async_trait;
use hermes_core_drivers::wire::{PhysicalModel, StreamHandle, UnifiedRequest, UnifiedResponse};
use hermes_core_drivers::{
    AccountKind, BuiltinEndpointSpec, BuiltinSpec, ChannelCredential, Driver, DriverBalance,
    DriverCapabilities, DriverError, DriverManifest, DriverRegistration, DriverTag, Protocol,
    UpstreamModel, UserAgentPolicy,
};
use hermes_core_protocol_openai_completions::OpenAIDriver;

const OPENROUTER_BASE: &str = "https://openrouter.ai/api/v1";

static BUILTIN_ENDPOINTS: [BuiltinEndpointSpec; 1] = [BuiltinEndpointSpec {
    url: OPENROUTER_BASE,
    protocols: &[Protocol::OpenAiCompletions],
    enabled_by_default: true,
    only_account_kind: None,
}];

static BUILTIN: BuiltinSpec = BuiltinSpec {
    endpoints: &BUILTIN_ENDPOINTS,
    user_agent: concat!("hermes-router-openrouter/", env!("CARGO_PKG_VERSION")),
    headers: &[],
    // VANTAGE_V1 D5(REQ-03b):内置接入点管理员可维护位(缺省 false = 仅可启停)
    // COPPER_V1 D3:指纹声明位(缺省空 = 零染色;分档 UA 与派生标识头按需声明)
    user_agent_by_model_family: &[],
    identity_headers: &[],
    anonymous_credential: None,
    embedded: None,
    catalog_user_agent: None,
    // FOUNDRY_V1 D3:令牌前缀归一声明位(缺省 = 不归一)
    token_prefix_rule: None,
};

const MANIFEST: DriverManifest = DriverManifest {
    driver_type: hermes_core_drivers::DriverType::OpenApi,
    // YTTRIUM_V1 D1.5(V235):零业务码声明(缺省形态;触发条件 = 生产证据成簇)
    // UNQUADSEPTIUM_V1 B-T4:厂商自述耗尽短语 —— OpenRouter 官方错误表 402 =
    // "insufficient credits. Add more credits and retry the request."
    // (openrouter.ai/docs/api-reference/errors;通用 BILLING_HINTS 未覆盖)。
    error_signals: Some(
        &hermes_core_drivers::ErrorSignalSpec::from_table_with_exhaustion(
            &[],
            &["insufficient credits"],
        ),
    ),
    name: "openrouter",
    display_name: "OpenRouter",
    description: "OpenRouter 多模型聚合;OpenAI 兼容原生出口",
    tags: &[DriverTag::Open],
    website: Some("https://openrouter.ai"),
    account_kinds: &[AccountKind::Key],
    // CRAFT_V1 D5 拍板①:仅声明原生协议,不做协议转换
    protocols: &[Protocol::OpenAiCompletions],
    // CRAFT_V1 D5:内置厂商无 vendor_config 字段(URL/UA 均内置)
    form_schema: &[],
    // ORION_V1 D3:无弃置键
    ignored_config_keys: &[],
    credential_schema: &[],
    built_in: Some(&BUILTIN),
    // FORGE_V1 D1/D2/D4:无账号类型维度;内置 UA 既有优先级;图标资产键
    default_account_kind: None,
    default_config: &[],
    // BOHRIUM_V1 D5(令⑤):公有 API-Key 驱动 —— 凭据级代理可用(契约 §B1-5 公有列)
    egress_proxy_allowed: true,
    user_agent_policy: UserAgentPolicy::Driver,
    icon_key: Some("openrouter"),
    client_envelope: None,
    // FOUNDRY_V1 D3:响应信封声明位(缺省 = 零改写)
    response_envelope: None,
    // KRYPTON_V1 D4:凭据获取形态(缺省 = 手贴 API Key)
    credential_acquisition: &[hermes_core_drivers::CredentialAcquisition::ApiKey],
    // HAFNIUM_V1 D4:出站传输档(缺省 = 共享缺省 client)
    transport: None,
};

/// OpenRouter 驱动:单 openai-completions 腿 + 内置接入点。
pub struct OpenRouterDriver {
    openai: OpenAIDriver,
    /// 余额查询腿持有 clone(装配层所有物;零状态纪律不变 —— client 不可变共享)
    http: reqwest::Client,
}

impl std::fmt::Debug for OpenRouterDriver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("OpenRouterDriver")
    }
}

impl OpenRouterDriver {
    pub fn new(client: reqwest::Client) -> Self {
        Self {
            openai: OpenAIDriver::new(client.clone()),
            http: client,
        }
    }

    // NOVA_V1 D4:出站协议 = 调用期 `egress` 形参(单协议厂商,防御臂显式拒绝)。
}

#[async_trait]
impl Driver for OpenRouterDriver {
    fn manifest(&self) -> &'static DriverManifest {
        &MANIFEST
    }

    fn name(&self) -> &str {
        MANIFEST.name
    }

    fn capabilities(&self) -> DriverCapabilities {
        DriverCapabilities {
            list_models: true,
            query_balance: true,
        }
    }

    /// SAMARIUM_V1 D7(业主要求⑤「主流的余额查询」):OpenRouter 官方余额面
    /// `GET {base}/credits`(Authorization: Bearer)⇒
    /// `{ "data": { "total_credits": "…", "total_usage": "…" } }`(USD 十进制串)。
    /// 归一 = [`DriverBalance`]:balance = total_credits − total_usage(可用),
    /// total_used = total_usage,total = total_credits(UNTRIOCTIUM T3 进度条分母);
    /// 币种恒 usd(OpenRouter 报价轴)。
    async fn query_balance(
        &self,
        credential: &ChannelCredential,
        policy: &hermes_core_drivers::OutboundPolicy,
    ) -> Result<DriverBalance, DriverError> {
        if credential.api_key.is_empty() {
            return Err(DriverError::Unsupported(
                "balance query requires an API key".into(),
            ));
        }
        let url = format!("{}/credits", credential.base_url.trim_end_matches('/'));
        let resp = self
            .http
            .get(url)
            .timeout(policy.list)
            .bearer_auth(&credential.api_key)
            .send()
            .await
            .map_err(|e| DriverError::Upstream {
                status: 0,
                message: e.to_string(),
                error_type: "gateway_transport_error".into(),
                param: None,
                code: None,
                raw_error: None,
                request_id: None,
                retry_after: None,
            })?;
        let status = resp.status().as_u16();
        let body: serde_json::Value = resp.json().await.map_err(|_| DriverError::Upstream {
            status,
            message: "credits response is not valid JSON".into(),
            error_type: "gateway_transport_error".into(),
            param: None,
            code: None,
            raw_error: None,
            request_id: None,
            retry_after: None,
        })?;
        if !(200..300).contains(&status) {
            let message = body
                .pointer("/error/message")
                .and_then(|v| v.as_str())
                .unwrap_or("credits query failed")
                .to_string();
            return Err(DriverError::Upstream {
                status,
                message,
                error_type: "invalid_request_error".into(),
                param: None,
                code: None,
                raw_error: None,
                request_id: None,
                retry_after: None,
            });
        }
        let total_credits = body
            .pointer("/data/total_credits")
            .and_then(|v| v.as_str())
            .ok_or_else(|| DriverError::Upstream {
                status,
                message: "credits response missing data.total_credits".into(),
                error_type: "invalid_request_error".into(),
                param: None,
                code: None,
                raw_error: None,
                request_id: None,
                retry_after: None,
            })?
            .to_string();
        let total_usage = body
            .pointer("/data/total_usage")
            .and_then(|v| v.as_str())
            .unwrap_or("0")
            .to_string();
        // 可用 = 总额 − 已用(十进制串减法,零浮点;两位小数补齐对齐)
        let balance = decimal_sub(&total_credits, &total_usage);
        Ok(DriverBalance {
            currency: "usd".into(),
            balance,
            total_used: Some(total_usage),
            // UNTRIOCTIUM T3:total_credits 即总额度(进度条分母)
            total: Some(total_credits),
        })
    }

    async fn invoke(
        &self,
        credential: &ChannelCredential,
        physical_model: &PhysicalModel,
        request: &UnifiedRequest,
        egress: Protocol,
        policy: &hermes_core_drivers::OutboundPolicy,
    ) -> Result<UnifiedResponse, DriverError> {
        match egress {
            Protocol::OpenAiCompletions => {
                self.openai
                    .invoke(credential, physical_model, request, egress, policy)
                    .await
            }
            // manifest.protocols 已收窄为单协议;防御臂(API 层拦截越集)
            _ => Err(DriverError::Unsupported(
                "protocol is not implemented by vendor 'openrouter'".into(),
            )),
        }
    }

    async fn invoke_stream(
        &self,
        credential: &ChannelCredential,
        physical_model: &PhysicalModel,
        request: &UnifiedRequest,
        egress: Protocol,
        policy: &hermes_core_drivers::OutboundPolicy,
    ) -> Result<StreamHandle, DriverError> {
        match egress {
            Protocol::OpenAiCompletions => {
                self.openai
                    .invoke_stream(credential, physical_model, request, egress, policy)
                    .await
            }
            _ => Err(DriverError::Unsupported(
                "protocol is not implemented by vendor 'openrouter'".into(),
            )),
        }
    }

    async fn list_models(
        &self,
        credential: &ChannelCredential,
        policy: &hermes_core_drivers::OutboundPolicy,
    ) -> Result<Vec<UpstreamModel>, DriverError> {
        self.openai.list_models(credential, policy).await
    }
}

/// 十进制串减法(零浮点;两位小数语义,负数钳 0 —— 余额面不呈现透支形态)。
fn decimal_sub(a: &str, b: &str) -> String {
    let parse = |s: &str| -> i128 {
        let t = s.trim();
        let (i, f) = t.split_once('.').unwrap_or((t, ""));
        let int_part: i128 = i.parse().unwrap_or(0);
        let frac: String = f.chars().take(2).collect();
        let frac_pad = format!("{frac:0<2}");
        int_part * 100 + frac_pad.parse::<i128>().unwrap_or(0)
    };
    let cents = (parse(a) - parse(b)).max(0);
    format!("{}.{:02}", cents / 100, cents % 100)
}

inventory::submit! {
    DriverRegistration {
        manifest: MANIFEST,
        build: |client| std::sync::Arc::new(OpenRouterDriver::new(client)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_declares_single_builtin_endpoint() {
        // CRAFT_V1 D1/D5:内置接入点 + 仅 Key + 单原生协议 + 空 schema
        let builtin = MANIFEST.built_in.expect("openrouter must be built-in");
        assert_eq!(builtin.endpoints.len(), 1);
        assert_eq!(builtin.endpoints[0].url, OPENROUTER_BASE);
        assert!(builtin.endpoints[0].enabled_by_default);
        assert_eq!(builtin.endpoints[0].only_account_kind, None);
        assert!(builtin.endpoints[0]
            .protocols
            .contains(&Protocol::OpenAiCompletions));
        assert_eq!(MANIFEST.account_kinds, &[AccountKind::Key]);
        assert_eq!(MANIFEST.protocols, &[Protocol::OpenAiCompletions]);
        assert!(MANIFEST.form_schema.is_empty());
        // 内置 UA 随编译期版本注入
        assert!(builtin.user_agent.starts_with("hermes-router-openrouter/"));
    }

    #[test]
    fn builtin_endpoints_resolve_regardless_of_vendor_config() {
        // only_account_kind = None:任意 vendor_config 均适用
        assert_eq!(
            MANIFEST.builtin_endpoints_for(&serde_json::json!({})).len(),
            1
        );
    }

    #[test]
    fn driver_is_key_only_no_anonymous_fallback() {
        // 仅 Key 账号类型:零接入点/零凭据时不允许匿名兜底(409 credential_not_set)
        let driver = OpenRouterDriver::new(reqwest::Client::new());
        assert!(driver
            .fallback_base_url(&ChannelCredential::default())
            .is_none());
        assert_eq!(driver.name(), "openrouter");
    }
}

// COBALT_V1 D11(V351):驱动自带国际化资源(inventory 增量注册;五语 i18n.json 编译期嵌入)。
inventory::submit! {
    hermes_core_drivers::DriverI18n {
        vendor: "openrouter",
        json: include_str!("../i18n.json"),
    }
}

#[cfg(test)]
mod balance_tests {
    use super::*;

    /// SAMARIUM D7:十进制串减法(零浮点;两位小数;负数钳 0)。
    #[test]
    fn decimal_sub_is_exact_and_clamped() {
        assert_eq!(decimal_sub("95.50", "4.50"), "91.00");
        assert_eq!(decimal_sub("100", "4.5"), "95.50");
        assert_eq!(decimal_sub("0.01", "0.02"), "0.00");
        assert_eq!(decimal_sub("10", "0"), "10.00");
    }

    /// SAMARIUM D7:缺凭据 ⇒ 诚实 Unsupported(不伪装上游错)。
    #[tokio::test]
    async fn query_balance_without_key_is_unsupported() {
        let driver = OpenRouterDriver::new(reqwest::Client::new());
        let cred = ChannelCredential {
            proxy_url: None,
            base_url: OPENROUTER_BASE.into(),
            api_key: String::new(),
            user_agent: String::new(),
            vendor_config: serde_json::Value::Null,
            signing: None,
            envelope: None,
            response_envelope: None,
        };
        let err = driver
            .query_balance(&cred, &hermes_core_drivers::OutboundPolicy::default())
            .await;
        assert!(matches!(err, Err(DriverError::Unsupported(_))));
    }
}
