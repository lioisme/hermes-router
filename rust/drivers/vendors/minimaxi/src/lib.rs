//! hermes-router-vendor-minimaxi — MiniMax 开放平台厂商驱动(COPERNICIUM_V1 S09/G5-T2,令④)。
//!
//! **命名**:crate 名 `minimaxi`(官方域 minimaxi.com/minimax.io),与平台其他标识区分。
//!
//! **内置厂商**:接入点 = 主机根(腿前缀承载,ORION_V1 D2):国际
//! `https://api.minimax.io`(默启)/ 中国 `https://api.minimax.cn`(现行官方
//! OpenAPI 域,变体缺省停用;`api.minimaxi.com` 为存活别名域不入册,同类先例)。
//! 双协议官方在册(platform.minimax.io + platform.minimax.cn 双域交叉,置信 A):
//! Chat Completions `/v1/chat/completions`、Anthropic 兼容
//! `/anthropic/v1/messages`(官方明示支持 `x-api-key` ⇒ 缺省 XApiKey)。
//! Responses 腿官方文档索引在册但路径/鉴权未取证到端点级 ⇒ 不声明(诚实纪律)。
//! 目录 = List Models(官方 API 文档在册,OpenAI 规范兼容形)。
//!
//! **无状态宪法**:零缓存、零共享可变态;HTTP 一律装配层注入 client。

use async_trait::async_trait;
use hermes_core_drivers::wire::{PhysicalModel, StreamHandle, UnifiedRequest, UnifiedResponse};
use hermes_core_drivers::{
    AccountKind, BuiltinEndpointSpec, BuiltinSpec, ChannelCredential, Driver, DriverCapabilities,
    DriverError, DriverManifest, DriverRegistration, DriverTag, Protocol, UpstreamModel,
    UserAgentPolicy,
};
use hermes_core_protocol_anthropic_messages::AnthropicDriver;
use hermes_core_protocol_openai_completions::OpenAIDriver;

const OPENAI_LEG: &str = "/v1";
const ANTHROPIC_LEG: &str = "/anthropic";

static BUILTIN_ENDPOINTS: [BuiltinEndpointSpec; 2] = [
    BuiltinEndpointSpec {
        url: "https://api.minimax.io",
        protocols: &[Protocol::OpenAiCompletions, Protocol::AnthropicMessages],
        enabled_by_default: true,
        only_account_kind: None,
    },
    BuiltinEndpointSpec {
        url: "https://api.minimax.cn",
        protocols: &[Protocol::OpenAiCompletions, Protocol::AnthropicMessages],
        enabled_by_default: false,
        only_account_kind: None,
    },
];

static BUILTIN: BuiltinSpec = BuiltinSpec {
    endpoints: &BUILTIN_ENDPOINTS,
    user_agent: concat!("hermes-router-minimaxi/", env!("CARGO_PKG_VERSION")),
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
    name: "minimaxi",
    display_name: "MiniMax 开放平台",
    description: "MiniMax 开放平台;OpenAI 兼容 + Anthropic 兼容双原生端点",
    tags: &[DriverTag::Open],
    website: Some("https://www.minimax.io"),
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
    icon_key: Some("minimax"),
    client_envelope: None,
    response_envelope: None,
    credential_acquisition: &[hermes_core_drivers::CredentialAcquisition::ApiKey],
    transport: None,
};

/// MiniMax 开放平台驱动:openai-completions + anthropic-messages(x-api-key)双腿。
pub struct MinimaxiDriver {
    openai: OpenAIDriver,
    anthropic: AnthropicDriver,
}

impl std::fmt::Debug for MinimaxiDriver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MinimaxiDriver")
    }
}

impl MinimaxiDriver {
    pub fn new(client: reqwest::Client) -> Self {
        Self {
            openai: OpenAIDriver::new(client.clone()),
            // 官方明示 Anthropic 腿支持 x-api-key(缺省鉴权风格)
            anthropic: AnthropicDriver::new(client),
        }
    }
}

#[async_trait]
impl Driver for MinimaxiDriver {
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
            Protocol::AnthropicMessages => {
                self.anthropic
                    .invoke(credential, physical_model, request, egress, policy)
                    .await
            }
            // 防御臂:Responses/Gemini 越集显式 Unsupported(SELENIUM_V1 D8)。
            p @ (Protocol::OpenAiResponses | Protocol::Gemini) => Err(DriverError::Unsupported(
                format!("{} is not implemented by vendor 'minimaxi'", p.as_str()),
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
                format!("{} is not implemented by vendor 'minimaxi'", p.as_str()),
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

    /// ORION_V1 D2:协议腿前缀声明 —— openai 腿 `/v1`,anthropic 腿
    /// `/anthropic`;越集协议 None(防御)。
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
        build: |client| std::sync::Arc::new(MinimaxiDriver::new(client)),
    }
}

inventory::submit! {
    hermes_core_drivers::DriverI18n {
        vendor: "minimaxi",
        json: include_str!("../i18n.json"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 声明 = 实现:双协议腿 + intl/cn 双接入点(intl 默启)。
    #[test]
    fn manifest_declares_dual_protocol_dual_region() {
        assert_eq!(
            MANIFEST.protocols,
            &[Protocol::OpenAiCompletions, Protocol::AnthropicMessages]
        );
        assert_eq!(MANIFEST.account_kinds, &[AccountKind::Key]);
        let builtin = MANIFEST.built_in.expect("minimaxi must be built-in");
        assert_eq!(builtin.endpoints.len(), 2);
        assert!(builtin.endpoints[0].enabled_by_default);
        assert!(!builtin.endpoints[1].enabled_by_default);
        assert_eq!(builtin.endpoints[0].url, "https://api.minimax.io");
        assert_eq!(builtin.endpoints[1].url, "https://api.minimax.cn");
    }

    /// wire 等价性:base + 腿前缀 + 脚手架路径 = 官方端点。
    #[test]
    fn protocol_legs_cover_declared_set() {
        let driver = MinimaxiDriver::new(reqwest::Client::new());
        assert_eq!(driver.name(), "minimaxi");
        let base = "https://api.minimax.io";
        let s = |p| driver.protocol_base_suffix(p).unwrap_or("");
        assert_eq!(
            format!(
                "{base}{}{}",
                s(Protocol::OpenAiCompletions),
                "/chat/completions"
            ),
            "https://api.minimax.io/v1/chat/completions"
        );
        assert_eq!(
            format!("{base}{}{}", s(Protocol::AnthropicMessages), "/v1/messages"),
            "https://api.minimax.io/anthropic/v1/messages"
        );
        assert_eq!(
            format!("{base}{}{}", s(Protocol::OpenAiCompletions), "/models"),
            "https://api.minimax.io/v1/models"
        );
    }
}
