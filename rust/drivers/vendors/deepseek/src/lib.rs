//! hermes-router-vendor-deepseek — DeepSeek 厂商驱动(CRAFT_V1 D5;ORION_V1 D2 v3)。
//!
//! **内置厂商(CRAFT_V1 D1)**:单一内置接入点 `https://api.deepseek.com` 承载
//! 双协议;anthropic-messages 腿经 [`Driver::protocol_base_suffix`] 声明前缀
//! `/anthropic`,由底座调用期拼接(DeepSeek 官方 Anthropic 兼容端点,Bearer
//! 鉴权 —— CRAFT_V1 D4 `AnthropicAuth::Bearer`)。Base URL 与接口协议解耦:
//! 接入点池一主机一行,腿路径不再伪装成第二条 Base URL(ORION_V1 D2)。
//!
//! **原生协议优先(CRAFT_V1 D5 拍板①)**:两协议均为官方原生兼容端点,不做
//! 协议转换;目录发现复用 OpenAI 兼容 `GET /models`。
//!
//! **无状态宪法(CRAFT_V1 D3)**:零缓存、零共享可变态;HTTP 一律使用装配层
//! 注入 client。

use async_trait::async_trait;
use hermes_core_drivers::wire::{PhysicalModel, StreamHandle, UnifiedRequest, UnifiedResponse};
use hermes_core_drivers::{
    AccountKind, BuiltinEndpointSpec, BuiltinSpec, ChannelCredential, Driver, DriverBalance,
    DriverCapabilities, DriverError, DriverManifest, DriverRegistration, DriverTag, OutboundPolicy,
    Protocol, UpstreamModel, UserAgentPolicy,
};
use hermes_core_protocol_anthropic_messages::{AnthropicAuth, AnthropicDriver};
use hermes_core_protocol_openai_completions::OpenAIDriver;

const DEEPSEEK_BASE: &str = "https://api.deepseek.com";
/// ORION_V1 D2:anthropic-messages 协议腿路径前缀(声明数据;底座拼接于
/// 接入点 base_url 之后,最终 wire = `{base}/anthropic/v1/messages` 不变)。
const ANTHROPIC_LEG_SUFFIX: &str = "/anthropic";

/// ORION_V1 D2:单一内置接入点承载双协议(CRAFT_V1 D5 时代「按协议分址 = 两条
/// base_url 行」的形态退役;腿路径改由 protocol_base_suffix 声明)。
static BUILTIN_ENDPOINTS: [BuiltinEndpointSpec; 1] = [BuiltinEndpointSpec {
    url: DEEPSEEK_BASE,
    protocols: &[Protocol::OpenAiCompletions, Protocol::AnthropicMessages],
    enabled_by_default: true,
    only_account_kind: None,
}];

static BUILTIN: BuiltinSpec = BuiltinSpec {
    endpoints: &BUILTIN_ENDPOINTS,
    user_agent: concat!("hermes-router-deepseek/", env!("CARGO_PKG_VERSION")),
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
    error_signals: None,
    name: "deepseek",
    display_name: "DeepSeek",
    description: "DeepSeek 官方 API;OpenAI 兼容 + Anthropic 兼容双原生端点",
    tags: &[DriverTag::Open],
    website: Some("https://platform.deepseek.com"),
    account_kinds: &[AccountKind::Key],
    // CRAFT_V1 D5 拍板①:双协议均为官方原生兼容端点
    protocols: &[Protocol::OpenAiCompletions, Protocol::AnthropicMessages],
    // CRAFT_V1 D5:内置厂商无 vendor_config 字段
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
    icon_key: Some("deepseek"),
    client_envelope: None,
    // FOUNDRY_V1 D3:响应信封声明位(缺省 = 零改写)
    response_envelope: None,
    // KRYPTON_V1 D4:凭据获取形态(缺省 = 手贴 API Key)
    credential_acquisition: &[hermes_core_drivers::CredentialAcquisition::ApiKey],
    // HAFNIUM_V1 D4:出站传输档(缺省 = 共享缺省 client)
    transport: None,
};

/// DeepSeek 驱动:openai-completions + anthropic-messages(Bearer)双腿。
pub struct DeepSeekDriver {
    openai: OpenAIDriver,
    anthropic: AnthropicDriver,
    /// THORIUM D9:余额查询辅助的出站客户端(与 invoke 腿同池)。
    client: reqwest::Client,
}

impl std::fmt::Debug for DeepSeekDriver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DeepSeekDriver")
    }
}

impl DeepSeekDriver {
    pub fn new(client: reqwest::Client) -> Self {
        Self {
            openai: OpenAIDriver::new(client.clone()),
            // CRAFT_V1 D4:DeepSeek anthropic 兼容端点用 Bearer(非 x-api-key)
            anthropic: AnthropicDriver::new_with_auth(client.clone(), AnthropicAuth::Bearer),
            client,
        }
    }

    // NOVA_V1 D4:出站协议 = 调用期 `egress` 形参(双腿按形参分派);
    // match 穷尽覆盖 + 防御臂(manifest 双协议外 = 显式 Unsupported)。
}

#[async_trait]
impl Driver for DeepSeekDriver {
    fn manifest(&self) -> &'static DriverManifest {
        &MANIFEST
    }

    fn name(&self) -> &str {
        MANIFEST.name
    }

    fn capabilities(&self) -> DriverCapabilities {
        // THORIUM D9(令⑪):OpenAI 兼容系主流余额面(生态双端点)
        // opt-in;实现 = `drivers_support::openai_billing`(声明 = 实现)。
        DriverCapabilities {
            list_models: true,
            query_balance: true,
        }
    }

    /// THORIUM D9(令⑪):社区主流双端点余额(生态内;
    /// 归一 DriverBalance;两腿皆缺 = 诚实 Unsupported)。声明 = 实现。
    async fn query_balance(
        &self,
        credential: &ChannelCredential,
        policy: &OutboundPolicy,
    ) -> Result<DriverBalance, DriverError> {
        hermes_core_driver_support::openai_billing::query_openai_billing_balance(
            &self.client,
            credential.base_url.trim_end_matches('/'),
            &credential.api_key,
            policy,
        )
        .await
    }

    async fn count_tokens(
        &self,
        credential: &ChannelCredential,
        request: &UnifiedRequest,
        egress: Protocol,
        policy: &hermes_core_drivers::OutboundPolicy,
    ) -> Result<u32, DriverError> {
        self.anthropic
            .count_tokens(credential, request, egress, policy)
            .await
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
            Protocol::AnthropicMessages => {
                self.anthropic
                    .invoke(credential, physical_model, request, egress, policy)
                    .await
            }
            Protocol::OpenAiCompletions => {
                self.openai
                    .invoke(credential, physical_model, request, egress, policy)
                    .await
            }
            // manifest.protocols 已收窄为两协议;防御臂(API 层拦截越集)
            // SELENIUM_V1 D8:gemini 同判(第四协议新增位由编译器强制各厂商
            // 显式表态;静默归并到他腿 = VENDOR_V1 D8 禁止形态)。
            p @ (Protocol::OpenAiResponses | Protocol::Gemini) => Err(DriverError::Unsupported(
                format!("{} is not implemented by vendor 'deepseek'", p.as_str()),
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
            Protocol::AnthropicMessages => {
                self.anthropic
                    .invoke_stream(credential, physical_model, request, egress, policy)
                    .await
            }
            Protocol::OpenAiCompletions => {
                self.openai
                    .invoke_stream(credential, physical_model, request, egress, policy)
                    .await
            }
            // SELENIUM_V1 D8:gemini 同判(第四协议新增位由编译器强制各厂商
            // 显式表态;静默归并到他腿 = VENDOR_V1 D8 禁止形态)。
            p @ (Protocol::OpenAiResponses | Protocol::Gemini) => Err(DriverError::Unsupported(
                format!("{} is not implemented by vendor 'deepseek'", p.as_str()),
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

    /// ORION_V1 D2:协议腿前缀声明 —— anthropic-messages 腿经 `/anthropic`
    /// 分址,openai-completions 腿无前缀;越集协议 None(防御)。
    fn protocol_base_suffix(&self, protocol: Protocol) -> Option<&'static str> {
        match protocol {
            Protocol::AnthropicMessages => Some(ANTHROPIC_LEG_SUFFIX),
            Protocol::OpenAiCompletions => None,
            Protocol::OpenAiResponses => None,

            // SELENIUM_V1 D8:第四协议无腿前缀(本厂商不声明 gemini)。
            Protocol::Gemini => None,
        }
    }
}

inventory::submit! {
    DriverRegistration {
        manifest: MANIFEST,
        build: |client| std::sync::Arc::new(DeepSeekDriver::new(client)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// THORIUM D9(令⑪):能力声明 = 实现(声明 true 必有 query_balance 覆写)。
    #[test]
    fn capabilities_declare_balance_when_implemented() {
        let driver = DeepSeekDriver::new(reqwest::Client::new());
        assert!(driver.capabilities().query_balance);
    }

    /// THORIUM D9(令⑪):缺 Key ⇒ 诚实 Unsupported(不伪装上游错,同 openrouter 判例)。
    #[tokio::test]
    async fn query_balance_without_key_is_unsupported() {
        let driver = DeepSeekDriver::new(reqwest::Client::new());
        let cred = ChannelCredential {
            proxy_url: None,
            base_url: DEEPSEEK_BASE.into(),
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

    #[test]
    fn manifest_declares_single_dual_protocol_endpoint() {
        // ORION_V1 D2:单一接入点承载双协议;腿路径由声明表达而非 base_url
        let builtin = MANIFEST.built_in.expect("deepseek must be built-in");
        assert_eq!(builtin.endpoints.len(), 1);
        let ep = &builtin.endpoints[0];
        assert_eq!(ep.url, DEEPSEEK_BASE);
        assert!(ep.protocols.contains(&Protocol::OpenAiCompletions));
        assert!(ep.protocols.contains(&Protocol::AnthropicMessages));
        assert!(ep.enabled_by_default);
        assert_eq!(MANIFEST.account_kinds, &[AccountKind::Key]);
        assert!(MANIFEST.form_schema.is_empty());
        assert!(builtin.user_agent.starts_with("hermes-router-deepseek/"));
    }

    #[test]
    fn protocol_leg_suffix_declared_not_baked_into_base_url() {
        // ORION_V1 D2:anthropic 腿 = 声明前缀;openai 腿无前缀;
        // wire 等价性:base + 前缀 + 脚手架路径 = 旧双行形态的最终 URL
        let driver = DeepSeekDriver::new(reqwest::Client::new());
        assert_eq!(
            driver.protocol_base_suffix(Protocol::AnthropicMessages),
            Some(ANTHROPIC_LEG_SUFFIX)
        );
        assert_eq!(
            driver.protocol_base_suffix(Protocol::OpenAiCompletions),
            None
        );
        assert_eq!(driver.protocol_base_suffix(Protocol::OpenAiResponses), None);
        let anthropic_url = format!(
            "{}{}{}",
            DEEPSEEK_BASE,
            driver
                .protocol_base_suffix(Protocol::AnthropicMessages)
                .unwrap_or(""),
            "/v1/messages"
        );
        assert_eq!(
            anthropic_url,
            "https://api.deepseek.com/anthropic/v1/messages"
        );
        let openai_url = format!(
            "{}{}{}",
            DEEPSEEK_BASE,
            driver
                .protocol_base_suffix(Protocol::OpenAiCompletions)
                .unwrap_or(""),
            "/chat/completions"
        );
        assert_eq!(openai_url, "https://api.deepseek.com/chat/completions");
    }

    #[test]
    fn protocol_legs_cover_declared_set() {
        // NOVA_V1 D4:声明 = 实现 —— 双协议 manifest + 双腿结构(构造即佐证);
        // 出站协议由调用期 `egress` 形参选择,越集由调用期门禁拦截
        let driver = DeepSeekDriver::new(reqwest::Client::new());
        assert_eq!(driver.name(), "deepseek");
        assert_eq!(
            MANIFEST.protocols,
            &[Protocol::OpenAiCompletions, Protocol::AnthropicMessages]
        );
    }
}

// COBALT_V1 D11(V351):驱动自带国际化资源(inventory 增量注册;五语 i18n.json 编译期嵌入)。
inventory::submit! {
    hermes_core_drivers::DriverI18n {
        vendor: "deepseek",
        json: include_str!("../i18n.json"),
    }
}
