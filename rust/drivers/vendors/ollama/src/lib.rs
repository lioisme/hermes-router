//! hermes-router-vendor-ollama — Ollama 本地推理厂商驱动(ORION_V1 D2b)。
//!
//! **无内置接入点**:Ollama 面向自部署实例(base_url 因部署而异,如
//! `http://127.0.0.1:11434/v1`),Base URL 走渠道接入点池**手动填写**
//! (与 custom 同形态;ORION_V1 D1 业主口径「自定义、ollama 等驱动需要
//! 填写 Base URL」)。openai-completions 单腿:Ollama 原生暴露 OpenAI
//! 兼容端点(`/v1/chat/completions`、`/v1/models`),零协议转换。
//!
//! **凭据可选**:本地实例通常无鉴权 —— 渠道可零凭据(仅接入点),调用期
//! 凭据 api_key 为空;上游若经反代加了鉴权,填 Key 即走 Bearer(协议脚手架
//! 单点鉴权入口,本驱动零特判)。目录发现 = OpenAI 兼容 `GET /models`。
//!
//! **无状态宪法(CRAFT_V1 D3)**:零缓存、零共享可变态;HTTP 一律使用装配层
//! 注入 client。

use async_trait::async_trait;
use hermes_core_drivers::wire::{PhysicalModel, StreamHandle, UnifiedRequest, UnifiedResponse};
use hermes_core_drivers::{
    AccountKind, ChannelCredential, Driver, DriverCapabilities, DriverError, DriverManifest,
    DriverRegistration, DriverTag, Protocol, UpstreamModel, UserAgentPolicy,
};
use hermes_core_protocol_openai_completions::OpenAIDriver;

const MANIFEST: DriverManifest = DriverManifest {
    driver_type: hermes_core_drivers::DriverType::OpenApi,
    // YTTRIUM_V1 D1.5(V235):零业务码声明(缺省形态;触发条件 = 生产证据成簇)
    error_signals: None,
    name: "ollama",
    display_name: "Ollama",
    description: "Ollama 本地推理;Base URL 手动填写(如 http://127.0.0.1:11434/v1),凭据可选",
    tags: &[DriverTag::Open],
    website: Some("https://ollama.com"),
    account_kinds: &[AccountKind::Key],
    // ORION_V1 D2b:仅声明原生 openai-completions 腿(Ollama OpenAI 兼容层)
    protocols: &[Protocol::OpenAiCompletions],
    // Base URL 属接入点池(渠道级),无 vendor_config 字段
    form_schema: &[],
    // ORION_V1 D3:无弃置键
    ignored_config_keys: &[],
    // 无内置接入点/内置 UA —— Base URL 与 UA 全手动(Orion D1 业主点名形态)
    credential_schema: &[],
    built_in: None,
    // FORGE_V1 D1/D2/D4:无账号类型维度;UA 可选(本地实例一般不关心指纹)
    default_account_kind: None,
    default_config: &[],
    // BOHRIUM_V1 D5(令⑤):公有 API-Key 驱动 —— 凭据级代理可用(契约 §B1-5 公有列)
    egress_proxy_allowed: true,
    user_agent_policy: UserAgentPolicy::Driver,
    icon_key: Some("ollama"),
    client_envelope: None,
    // FOUNDRY_V1 D3:响应信封声明位(缺省 = 零改写)
    response_envelope: None,
    // KRYPTON_V1 D4:凭据获取形态(缺省 = 手贴 API Key)
    credential_acquisition: &[hermes_core_drivers::CredentialAcquisition::ApiKey],
    // HAFNIUM_V1 D4:出站传输档(缺省 = 共享缺省 client)
    transport: None,
};

/// Ollama 驱动:单 openai-completions 腿 + 手填接入点 + 凭据可选。
pub struct OllamaDriver {
    openai: OpenAIDriver,
}

impl std::fmt::Debug for OllamaDriver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("OllamaDriver")
    }
}

impl OllamaDriver {
    pub fn new(client: reqwest::Client) -> Self {
        Self {
            openai: OpenAIDriver::new(client),
        }
    }

    // NOVA_V1 D4:出站协议 = 调用期 `egress` 形参(单协议厂商,防御臂显式拒绝)。
}

#[async_trait]
impl Driver for OllamaDriver {
    fn manifest(&self) -> &'static DriverManifest {
        &MANIFEST
    }

    fn name(&self) -> &str {
        MANIFEST.name
    }

    fn capabilities(&self) -> DriverCapabilities {
        DriverCapabilities {
            // Ollama 原生 OpenAI 兼容 /models;本地目录稳定可达(无外网依赖)
            list_models: true,
            query_balance: false,
            // Ollama OpenAI 兼容层不支持 images;保守关闭(invoker fail-closed 提示)
        }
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
                "protocol is not implemented by vendor 'ollama'".into(),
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
                "protocol is not implemented by vendor 'ollama'".into(),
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

inventory::submit! {
    DriverRegistration {
        manifest: MANIFEST,
        build: |client| std::sync::Arc::new(OllamaDriver::new(client)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_declares_manual_base_url_single_leg() {
        // ORION_V1 D2b:无内置接入点(Base URL 手填)、单协议、Key 单形态
        assert!(MANIFEST.built_in.is_none());
        assert_eq!(MANIFEST.protocols, &[Protocol::OpenAiCompletions]);
        assert_eq!(MANIFEST.account_kinds, &[AccountKind::Key]);
        assert!(MANIFEST.form_schema.is_empty());
        assert!(MANIFEST.ignored_config_keys.is_empty());
        let driver = OllamaDriver::new(reqwest::Client::new());
        assert_eq!(driver.name(), "ollama");
    }

    #[test]
    fn manifest_declares_single_protocol() {
        // NOVA_V1 D4:声明 = 实现;ollama 单协议,越集由调用期门禁拦截、
        // 驱动 egress match 穷尽为防御臂
        let driver = OllamaDriver::new(reqwest::Client::new());
        assert_eq!(driver.name(), "ollama");
        assert_eq!(MANIFEST.protocols, &[Protocol::OpenAiCompletions]);
    }
}

// COBALT_V1 D11(V351):驱动自带国际化资源(inventory 增量注册;五语 i18n.json 编译期嵌入)。
inventory::submit! {
    hermes_core_drivers::DriverI18n {
        vendor: "ollama",
        json: include_str!("../i18n.json"),
    }
}
