//! hermes-router-vendor-openai — OpenAI 官方厂商驱动(COPERNICIUM_V1 S09/G5-T2,令④)。
//!
//! **内置厂商**:单一接入点 `https://api.openai.com/v1`;双协议 = Chat
//! Completions + Responses(官方原生,developers.openai.com API reference;
//! 置信 B = 官方文档域单源直取,控制台域本机 403 属网络屏蔽非事实冲突)。
//! 目录 = `GET /v1/models`(官方在册,OpenAI data 形)。
//!
//! **无状态宪法**:零缓存、零共享可变态;HTTP 一律装配层注入 client。

use hermes_core_driver_support::{AnthropicAuth, VendorDriver, VendorSpec};
use hermes_core_drivers::{
    AccountKind, BuiltinEndpointSpec, BuiltinSpec, CatalogParser, CatalogSpec,
    CredentialAcquisition, DriverManifest, DriverRegistration, DriverTag, Protocol,
    UserAgentPolicy,
};

/// 模型目录活拉(OpenAI `GET /v1/models` data 形,官方在册)。
pub static CATALOG: CatalogSpec = CatalogSpec::new("/models", CatalogParser::OpenAiData, None);

static BUILTIN_ENDPOINTS: [BuiltinEndpointSpec; 1] = [BuiltinEndpointSpec {
    url: "https://api.openai.com/v1",
    protocols: &[Protocol::OpenAiCompletions, Protocol::OpenAiResponses],
    enabled_by_default: true,
    only_account_kind: None,
}];

static BUILTIN: BuiltinSpec = BuiltinSpec {
    endpoints: &BUILTIN_ENDPOINTS,
    user_agent: concat!("hermes-router-openai/", env!("CARGO_PKG_VERSION")),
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
    name: "openai",
    display_name: "OpenAI",
    description: "OpenAI 官方 API;Chat Completions + Responses 双原生端点",
    tags: &[DriverTag::Open],
    website: Some("https://platform.openai.com"),
    account_kinds: &[AccountKind::Key],
    protocols: &[Protocol::OpenAiCompletions, Protocol::OpenAiResponses],
    form_schema: &[],
    ignored_config_keys: &[],
    credential_schema: &[],
    built_in: Some(&BUILTIN),
    default_account_kind: None,
    default_config: &[],
    egress_proxy_allowed: true,
    user_agent_policy: UserAgentPolicy::Driver,
    icon_key: Some("openai"),
    client_envelope: None,
    response_envelope: None,
    credential_acquisition: &[CredentialAcquisition::ApiKey],
    transport: None,
};

pub static SPEC: VendorSpec = VendorSpec {
    manifest: &MANIFEST,
    catalog: Some(&CATALOG),
    catalog_snapshot: None,
    catalog_bespoke: false,
    drop_request_params: &[],
    thinking_param: hermes_core_drivers::wire::ThinkingParam::PassThrough,
    anthropic_auth: AnthropicAuth::XApiKey,
};

inventory::submit! {
    DriverRegistration {
        manifest: MANIFEST,
        build: |client| std::sync::Arc::new(VendorDriver::new(&SPEC, client)),
    }
}

inventory::submit! {
    hermes_core_drivers::DriverI18n {
        vendor: "openai",
        json: include_str!("../i18n.json"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 声明 = 实现:双协议腿 + 单接入点 + Key-only(wire 事实单测钉住)。
    #[test]
    fn manifest_declares_dual_openai_protocols() {
        assert_eq!(
            MANIFEST.protocols,
            &[Protocol::OpenAiCompletions, Protocol::OpenAiResponses]
        );
        assert_eq!(MANIFEST.account_kinds, &[AccountKind::Key]);
        assert_eq!(
            MANIFEST.credential_acquisition,
            &[CredentialAcquisition::ApiKey]
        );
        let builtin = MANIFEST.built_in.expect("openai must be built-in");
        assert_eq!(builtin.endpoints.len(), 1);
        assert_eq!(builtin.endpoints[0].url, "https://api.openai.com/v1");
        assert!(builtin.endpoints[0].enabled_by_default);
        assert!(builtin.user_agent.starts_with("hermes-router-openai/"));
    }
}
