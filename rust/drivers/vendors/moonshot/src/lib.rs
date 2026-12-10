//! hermes-router-vendor-moonshot — Moonshot AI(Kimi)厂商驱动(COPERNICIUM_V1 S09/G5-T2,令④)。
//!
//! **内置厂商**:接入点 = 主机根(`/v1` 腿由 [`Driver::protocol_base_suffix`]
//! 声明前缀承载,ORION_V1 D2 单点拼接 —— 底座把 base+suffix 合成凭据 base_url):
//! 国际 `https://api.moonshot.ai`(默启)/ 中国 `https://api.moonshot.cn`
//! (同构变体,缺省停用;同类先例)。三协议官方在册(platform.kimi.ai API
//! overview):Chat Completions `/v1/chat/completions`、Responses
//! `/v1/responses`、Anthropic 兼容 `/anthropic/v1/messages`(官方 Claude
//! Code 接入形态 `ANTHROPIC_AUTH_TOKEN` ⇒ Bearer,CRAFT_V1 D4)。
//! 目录 = `GET /v1/models`(官方在册,OpenAI data 形)。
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
use hermes_core_protocol_openai_responses::ResponsesDriver;

/// 三腿官方前缀(声明数据;底座拼接于接入点 base_url 之后)。
const OPENAI_LEG: &str = "/v1";
const ANTHROPIC_LEG: &str = "/anthropic";

static BUILTIN_ENDPOINTS: [BuiltinEndpointSpec; 2] = [
    BuiltinEndpointSpec {
        url: "https://api.moonshot.ai",
        protocols: &[
            Protocol::OpenAiCompletions,
            Protocol::OpenAiResponses,
            Protocol::AnthropicMessages,
        ],
        enabled_by_default: true,
        only_account_kind: None,
    },
    BuiltinEndpointSpec {
        url: "https://api.moonshot.cn",
        protocols: &[
            Protocol::OpenAiCompletions,
            Protocol::OpenAiResponses,
            Protocol::AnthropicMessages,
        ],
        enabled_by_default: false,
        only_account_kind: None,
    },
];

static BUILTIN: BuiltinSpec = BuiltinSpec {
    endpoints: &BUILTIN_ENDPOINTS,
    user_agent: concat!("hermes-router-moonshot/", env!("CARGO_PKG_VERSION")),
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
    name: "moonshot",
    display_name: "Moonshot AI (Kimi)",
    description:
        "Moonshot AI(Kimi)开放平台;Chat Completions + Responses + Anthropic 兼容三原生端点",
    tags: &[DriverTag::Open],
    website: Some("https://platform.moonshot.ai"),
    account_kinds: &[AccountKind::Key],
    protocols: &[
        Protocol::OpenAiCompletions,
        Protocol::OpenAiResponses,
        Protocol::AnthropicMessages,
    ],
    form_schema: &[],
    ignored_config_keys: &[],
    credential_schema: &[],
    built_in: Some(&BUILTIN),
    default_account_kind: None,
    default_config: &[],
    egress_proxy_allowed: true,
    user_agent_policy: UserAgentPolicy::Driver,
    icon_key: Some("moonshot"),
    client_envelope: None,
    response_envelope: None,
    credential_acquisition: &[hermes_core_drivers::CredentialAcquisition::ApiKey],
    transport: None,
};

/// Moonshot 驱动:CC + Responses + Anthropic(Bearer)三腿。
pub struct MoonshotDriver {
    openai: OpenAIDriver,
    responses: ResponsesDriver,
    anthropic: AnthropicDriver,
}

impl std::fmt::Debug for MoonshotDriver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MoonshotDriver")
    }
}

impl MoonshotDriver {
    pub fn new(client: reqwest::Client) -> Self {
        Self {
            openai: OpenAIDriver::new(client.clone()),
            responses: ResponsesDriver::new(client.clone()),
            // 官方 Claude Code 接入形态 ANTHROPIC_AUTH_TOKEN = Authorization Bearer
            anthropic: AnthropicDriver::new_with_auth(client, AnthropicAuth::Bearer),
        }
    }
}

#[async_trait]
impl Driver for MoonshotDriver {
    fn manifest(&self) -> &'static DriverManifest {
        &MANIFEST
    }

    fn name(&self) -> &str {
        MANIFEST.name
    }

    fn capabilities(&self) -> DriverCapabilities {
        DriverCapabilities {
            list_models: true,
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
            Protocol::OpenAiResponses => {
                self.responses
                    .invoke(credential, physical_model, request, egress, policy)
                    .await
            }
            Protocol::AnthropicMessages => {
                self.anthropic
                    .invoke(credential, physical_model, request, egress, policy)
                    .await
            }
            // manifest.protocols 已收窄为三协议;防御臂(API 层拦截越集)
            // SELENIUM_V1 D8:越集协议显式 Unsupported(禁静默归并,VENDOR_V1 D8)。
            p @ Protocol::Gemini => Err(DriverError::Unsupported(format!(
                "{} is not implemented by vendor 'moonshot'",
                p.as_str()
            ))),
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
            Protocol::OpenAiResponses => {
                self.responses
                    .invoke_stream(credential, physical_model, request, egress, policy)
                    .await
            }
            Protocol::AnthropicMessages => {
                self.anthropic
                    .invoke_stream(credential, physical_model, request, egress, policy)
                    .await
            }
            p @ Protocol::Gemini => Err(DriverError::Unsupported(format!(
                "{} is not implemented by vendor 'moonshot'",
                p.as_str()
            ))),
        }
    }

    async fn list_models(
        &self,
        credential: &ChannelCredential,
        policy: &hermes_core_drivers::OutboundPolicy,
    ) -> Result<Vec<UpstreamModel>, DriverError> {
        self.openai.list_models(credential, policy).await
    }

    /// ORION_V1 D2:协议腿前缀声明 —— openai/responses 腿 `/v1`,anthropic 腿
    /// `/anthropic`;越集协议 None(防御)。
    fn protocol_base_suffix(&self, protocol: Protocol) -> Option<&'static str> {
        match protocol {
            Protocol::OpenAiCompletions | Protocol::OpenAiResponses => Some(OPENAI_LEG),
            Protocol::AnthropicMessages => Some(ANTHROPIC_LEG),
            Protocol::Gemini => None,
        }
    }
}

inventory::submit! {
    DriverRegistration {
        manifest: MANIFEST,
        build: |client| std::sync::Arc::new(MoonshotDriver::new(client)),
    }
}

inventory::submit! {
    hermes_core_drivers::DriverI18n {
        vendor: "moonshot",
        json: include_str!("../i18n.json"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 声明 = 实现:三协议腿 + 双区接入点(intl 默启/cn 变体停用)。
    #[test]
    fn manifest_declares_tri_protocol_dual_region() {
        assert_eq!(
            MANIFEST.protocols,
            &[
                Protocol::OpenAiCompletions,
                Protocol::OpenAiResponses,
                Protocol::AnthropicMessages
            ]
        );
        assert_eq!(MANIFEST.account_kinds, &[AccountKind::Key]);
        let builtin = MANIFEST.built_in.expect("moonshot must be built-in");
        assert_eq!(builtin.endpoints.len(), 2);
        assert!(builtin.endpoints[0].enabled_by_default);
        assert!(!builtin.endpoints[1].enabled_by_default);
        assert_eq!(builtin.endpoints[0].url, "https://api.moonshot.ai");
        assert_eq!(builtin.endpoints[1].url, "https://api.moonshot.cn");
    }

    /// wire 等价性:base + 腿前缀 + 脚手架路径 = 官方端点(deepseek 同型)。
    #[test]
    fn protocol_legs_cover_declared_set() {
        let driver = MoonshotDriver::new(reqwest::Client::new());
        assert_eq!(driver.name(), "moonshot");
        let base = "https://api.moonshot.ai";
        let s = |p| driver.protocol_base_suffix(p).unwrap_or("");
        assert_eq!(
            format!(
                "{base}{}{}",
                s(Protocol::OpenAiCompletions),
                "/chat/completions"
            ),
            "https://api.moonshot.ai/v1/chat/completions"
        );
        assert_eq!(
            format!("{base}{}{}", s(Protocol::OpenAiResponses), "/responses"),
            "https://api.moonshot.ai/v1/responses"
        );
        assert_eq!(
            format!("{base}{}{}", s(Protocol::AnthropicMessages), "/v1/messages"),
            "https://api.moonshot.ai/anthropic/v1/messages"
        );
        assert_eq!(
            format!("{base}{}{}", s(Protocol::OpenAiCompletions), "/models"),
            "https://api.moonshot.ai/v1/models"
        );
    }
}
