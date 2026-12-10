//! hermes-router-vendor-zai — Z.AI 开放平台(智谱 GLM)厂商驱动(COPERNICIUM_V1 S09/G5-T2,令④)。
//!
//! **内置厂商**:接入点 = 域根(腿前缀承载路径,ORION_V1 D2):国际
//! `https://api.z.ai`(默启)/ 中国 `https://open.bigmodel.cn`(同路径变体,
//! 缺省停用;同类双域先例)。双协议官方在册(docs.z.ai + docs.bigmodel.cn 双域
//! 交叉,置信 A):Chat Completions `/api/paas/v4/chat/completions`、
//! Anthropic 兼容 `/api/anthropic/v1/messages`(官方 `ANTHROPIC_AUTH_TOKEN`
//! ⇒ Bearer,CRAFT_V1 D4)。Responses 腿官方仅 devpack 文档单源列
//! `api.z.ai/api/v1`,路径/鉴权未达 A/B 门 ⇒ 不声明(诚实纪律)。
//! 目录腿:`/models` 端点未获官方文档证实 ⇒ 诚实 Unsupported(禁伪装)。
//!
//! **无状态宪法**:零缓存、零共享可变态;HTTP 一律装配层注入 client。

use async_trait::async_trait;
use hermes_core_drivers::wire::{PhysicalModel, StreamHandle, UnifiedRequest, UnifiedResponse};
use hermes_core_drivers::{
    AccountKind, BuiltinEndpointSpec, BuiltinSpec, ChannelCredential, Driver, DriverCapabilities,
    DriverError, DriverManifest, DriverRegistration, DriverTag, Protocol, UpstreamModel,
    UserAgentPolicy,
};
use hermes_core_protocol_anthropic_messages::{AnthropicAuth, AnthropicDriver};
use hermes_core_protocol_openai_completions::OpenAIDriver;

const OPENAI_LEG: &str = "/api/paas/v4";
const ANTHROPIC_LEG: &str = "/api/anthropic";

static BUILTIN_ENDPOINTS: [BuiltinEndpointSpec; 2] = [
    BuiltinEndpointSpec {
        url: "https://api.z.ai",
        protocols: &[Protocol::OpenAiCompletions, Protocol::AnthropicMessages],
        enabled_by_default: true,
        only_account_kind: None,
    },
    BuiltinEndpointSpec {
        url: "https://open.bigmodel.cn",
        protocols: &[Protocol::OpenAiCompletions, Protocol::AnthropicMessages],
        enabled_by_default: false,
        only_account_kind: None,
    },
];

static BUILTIN: BuiltinSpec = BuiltinSpec {
    endpoints: &BUILTIN_ENDPOINTS,
    user_agent: concat!("hermes-router-zai/", env!("CARGO_PKG_VERSION")),
    headers: &[],
    user_agent_by_model_family: &[],
    identity_headers: &[],
    anonymous_credential: None,
    embedded: None,
    catalog_user_agent: None,
    token_prefix_rule: None,
};

const MANIFEST: DriverManifest = DriverManifest {
    driver_type: hermes_core_drivers::DriverType::OpenApi,
    error_signals: None,
    name: "zai",
    display_name: "Z.AI",
    description: "Z.AI 开放平台(智谱 GLM);OpenAI 兼容 + Anthropic 兼容双原生端点",
    tags: &[DriverTag::Open],
    website: Some("https://z.ai"),
    account_kinds: &[AccountKind::Key],
    protocols: &[Protocol::OpenAiCompletions, Protocol::AnthropicMessages],
    form_schema: &[],
    ignored_config_keys: &[],
    credential_schema: &[],
    built_in: Some(&BUILTIN),
    default_account_kind: None,
    default_config: &[],
    egress_proxy_allowed: true,
    user_agent_policy: UserAgentPolicy::Driver,
    icon_key: Some("zai"),
    client_envelope: None,
    response_envelope: None,
    credential_acquisition: &[hermes_core_drivers::CredentialAcquisition::ApiKey],
    transport: None,
};

/// Z.AI 驱动:openai-completions + anthropic-messages(Bearer)双腿。
pub struct ZaiDriver {
    openai: OpenAIDriver,
    anthropic: AnthropicDriver,
}

impl std::fmt::Debug for ZaiDriver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ZaiDriver")
    }
}

impl ZaiDriver {
    pub fn new(client: reqwest::Client) -> Self {
        Self {
            openai: OpenAIDriver::new(client.clone()),
            // 官方 Claude 兼容接入形态 ANTHROPIC_AUTH_TOKEN = Authorization Bearer
            anthropic: AnthropicDriver::new_with_auth(client, AnthropicAuth::Bearer),
        }
    }
}

#[async_trait]
impl Driver for ZaiDriver {
    fn manifest(&self) -> &'static DriverManifest {
        &MANIFEST
    }

    fn name(&self) -> &str {
        MANIFEST.name
    }

    fn capabilities(&self) -> DriverCapabilities {
        // 目录腿未获官方文档证实 ⇒ 诚实 false(禁伪装,CALIFORNIUM CF-09)。
        DriverCapabilities {
            list_models: false,
            query_balance: false,
        }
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
            Protocol::OpenAiCompletions => {
                self.openai
                    .invoke(credential, physical_model, request, egress, policy)
                    .await
            }
            Protocol::AnthropicMessages => {
                self.anthropic
                    .invoke(credential, physical_model, request, egress, policy)
                    .await
            }
            // 防御臂:Responses/Gemini 越集显式 Unsupported(SELENIUM_V1 D8)。
            p @ (Protocol::OpenAiResponses | Protocol::Gemini) => Err(DriverError::Unsupported(
                format!("{} is not implemented by vendor 'zai'", p.as_str()),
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
            Protocol::AnthropicMessages => {
                self.anthropic
                    .invoke_stream(credential, physical_model, request, egress, policy)
                    .await
            }
            p @ (Protocol::OpenAiResponses | Protocol::Gemini) => Err(DriverError::Unsupported(
                format!("{} is not implemented by vendor 'zai'", p.as_str()),
            )),
        }
    }

    async fn list_models(
        &self,
        _credential: &ChannelCredential,
        _policy: &hermes_core_drivers::OutboundPolicy,
    ) -> Result<Vec<UpstreamModel>, DriverError> {
        Err(DriverError::Unsupported(
            "this vendor does not provide a live model catalog".into(),
        ))
    }

    /// ORION_V1 D2:协议腿前缀声明 —— openai 腿 `/api/paas/v4`,anthropic 腿
    /// `/api/anthropic`;越集协议 None(防御)。
    fn protocol_base_suffix(&self, protocol: Protocol) -> Option<&'static str> {
        match protocol {
            Protocol::OpenAiCompletions => Some(OPENAI_LEG),
            Protocol::AnthropicMessages => Some(ANTHROPIC_LEG),
            Protocol::OpenAiResponses | Protocol::Gemini => None,
        }
    }
}

inventory::submit! {
    DriverRegistration {
        manifest: MANIFEST,
        build: |client| std::sync::Arc::new(ZaiDriver::new(client)),
    }
}

inventory::submit! {
    hermes_core_drivers::DriverI18n {
        vendor: "zai",
        json: include_str!("../i18n.json"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 声明 = 实现:双协议腿 + 双区接入点(intl 默启/cn 变体停用)+ 无目录腿。
    #[test]
    fn manifest_declares_dual_protocol_dual_region() {
        assert_eq!(
            MANIFEST.protocols,
            &[Protocol::OpenAiCompletions, Protocol::AnthropicMessages]
        );
        assert_eq!(MANIFEST.account_kinds, &[AccountKind::Key]);
        let builtin = MANIFEST.built_in.expect("zai must be built-in");
        assert_eq!(builtin.endpoints.len(), 2);
        assert!(builtin.endpoints[0].enabled_by_default);
        assert!(!builtin.endpoints[1].enabled_by_default);
        assert_eq!(builtin.endpoints[0].url, "https://api.z.ai");
        assert_eq!(builtin.endpoints[1].url, "https://open.bigmodel.cn");
    }

    /// wire 等价性:base + 腿前缀 + 脚手架路径 = 官方端点。
    #[test]
    fn protocol_legs_cover_declared_set() {
        let driver = ZaiDriver::new(reqwest::Client::new());
        assert_eq!(driver.name(), "zai");
        let base = "https://api.z.ai";
        let s = |p| driver.protocol_base_suffix(p).unwrap_or("");
        assert_eq!(
            format!(
                "{base}{}{}",
                s(Protocol::OpenAiCompletions),
                "/chat/completions"
            ),
            "https://api.z.ai/api/paas/v4/chat/completions"
        );
        assert_eq!(
            format!("{base}{}{}", s(Protocol::AnthropicMessages), "/v1/messages"),
            "https://api.z.ai/api/anthropic/v1/messages"
        );
    }

    /// 目录腿诚实声明:Unsupported(无官方 /models 证据,禁伪装)。
    #[tokio::test]
    async fn list_models_is_unsupported() {
        let driver = ZaiDriver::new(reqwest::Client::new());
        let cred = ChannelCredential {
            proxy_url: None,
            base_url: "https://api.z.ai".into(),
            api_key: "k".into(),
            user_agent: String::new(),
            vendor_config: serde_json::Value::Null,
            signing: None,
            envelope: None,
            response_envelope: None,
        };
        let err = driver
            .list_models(&cred, &hermes_core_drivers::OutboundPolicy::default())
            .await;
        assert!(matches!(err, Err(DriverError::Unsupported(_))));
        assert!(!driver.capabilities().list_models);
    }
}
