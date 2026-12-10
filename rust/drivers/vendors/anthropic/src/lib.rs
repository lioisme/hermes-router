//! hermes-router-vendor-anthropic — Anthropic 官方厂商驱动。
//!
//! 单一接入点 `https://api.anthropic.com`;原生 `anthropic-messages` 协议。
//! 目录 = `GET /v1/models`(官方,`x-api-key` + `anthropic-version`,`after_id`
//! 游标;`has_more=false` 止页)。协议编解码/鉴权头由 hermes-core 协议脚手架单点承担。

use hermes_core_driver_support::{AnthropicAuth, VendorDriver, VendorSpec};
use hermes_core_drivers::{
    AccountKind, BuiltinEndpointSpec, BuiltinSpec, CatalogAuth, CatalogPagination, CatalogParser,
    CatalogSpec, CredentialAcquisition, DriverManifest, DriverRegistration, DriverTag, Protocol,
    UserAgentPolicy,
};

/// 官方目录:100/页,`after_id` 游标,`has_more=false` 止页。
pub static CATALOG: CatalogSpec =
    CatalogSpec::new("/v1/models?limit=100", CatalogParser::OpenAiData, None)
        .auth(CatalogAuth::XApiKey)
        .headers(&[("anthropic-version", "2023-06-01")])
        .pagination(CatalogPagination::Cursor {
            cursor_field: "after_id",
            next_field: "last_id",
            more_field: Some("has_more"),
            max_pages: 10,
        });

static BUILTIN_ENDPOINTS: [BuiltinEndpointSpec; 1] = [BuiltinEndpointSpec {
    url: "https://api.anthropic.com",
    protocols: &[Protocol::AnthropicMessages],
    enabled_by_default: true,
    only_account_kind: None,
}];

static BUILTIN: BuiltinSpec = BuiltinSpec {
    endpoints: &BUILTIN_ENDPOINTS,
    user_agent: concat!("hermes-router-anthropic/", env!("CARGO_PKG_VERSION")),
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
    name: "anthropic",
    display_name: "Anthropic",
    description: "Anthropic 官方 API;原生 Messages 协议",
    tags: &[DriverTag::Open],
    website: Some("https://www.anthropic.com"),
    account_kinds: &[AccountKind::Key],
    protocols: &[Protocol::AnthropicMessages],
    form_schema: &[],
    ignored_config_keys: &[],
    credential_schema: &[],
    built_in: Some(&BUILTIN),
    default_account_kind: None,
    default_config: &[],
    egress_proxy_allowed: true,
    user_agent_policy: UserAgentPolicy::Driver,
    icon_key: Some("anthropic"),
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
        vendor: "anthropic",
        json: include_str!("../i18n.json"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_declares_official_messages_endpoint() {
        assert_eq!(MANIFEST.protocols, &[Protocol::AnthropicMessages]);
        assert_eq!(MANIFEST.account_kinds, &[AccountKind::Key]);
        assert_eq!(
            MANIFEST.credential_acquisition,
            &[CredentialAcquisition::ApiKey]
        );
        let builtin = MANIFEST.built_in.expect("anthropic must be built-in");
        assert_eq!(builtin.endpoints.len(), 1);
        assert_eq!(builtin.endpoints[0].url, "https://api.anthropic.com");
        assert!(builtin.endpoints[0].enabled_by_default);
        assert!(builtin.user_agent.starts_with("hermes-router-anthropic/"));
    }

    #[test]
    fn catalog_uses_anthropic_auth_and_version_header() {
        let catalog = SPEC.catalog.expect("anthropic catalog");
        assert_eq!(catalog.auth, CatalogAuth::XApiKey);
        assert_eq!(catalog.headers, &[("anthropic-version", "2023-06-01")]);
        assert!(matches!(
            catalog.pagination,
            CatalogPagination::Cursor {
                cursor_field: "after_id",
                next_field: "last_id",
                more_field: Some("has_more"),
                ..
            }
        ));
    }
}
