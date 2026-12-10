//! hermes-router-vendor-gemini — Google Gemini 官方厂商驱动。
//!
//! 单一接入点 `https://generativelanguage.googleapis.com`;原生 `gemini` 协议
//! (`v1beta/models/{model}:generateContent`)。目录 = `GET /v1beta/models`
//! (`x-goog-api-key`;`pageToken` 游标)。协议编解码/鉴权头由 hermes-core
//! Gemini 脚手架单点承担。

use hermes_core_driver_support::{AnthropicAuth, VendorDriver, VendorSpec};
use hermes_core_drivers::{
    AccountKind, BuiltinEndpointSpec, BuiltinSpec, CatalogAuth, CatalogPagination, CatalogParser,
    CatalogSpec, CredentialAcquisition, DriverManifest, DriverRegistration, DriverTag, Protocol,
    UserAgentPolicy,
};

/// 官方目录:`pageSize=1000` 单页尽量取全,`nextPageToken` 游标续页。
pub static CATALOG: CatalogSpec = CatalogSpec::new(
    "/v1beta/models?pageSize=1000",
    CatalogParser::GeminiModels,
    None,
)
.auth(CatalogAuth::XGoogApiKey)
.pagination(CatalogPagination::Cursor {
    cursor_field: "pageToken",
    next_field: "nextPageToken",
    more_field: None,
    max_pages: 10,
});

static BUILTIN_ENDPOINTS: [BuiltinEndpointSpec; 1] = [BuiltinEndpointSpec {
    url: "https://generativelanguage.googleapis.com",
    protocols: &[Protocol::Gemini],
    enabled_by_default: true,
    only_account_kind: None,
}];

static BUILTIN: BuiltinSpec = BuiltinSpec {
    endpoints: &BUILTIN_ENDPOINTS,
    user_agent: concat!("hermes-router-gemini/", env!("CARGO_PKG_VERSION")),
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
    name: "gemini",
    display_name: "Google Gemini",
    description: "Google Gemini 官方 API;原生 generateContent 协议",
    tags: &[DriverTag::Open],
    website: Some("https://ai.google.dev/gemini-api/docs"),
    account_kinds: &[AccountKind::Key],
    protocols: &[Protocol::Gemini],
    form_schema: &[],
    ignored_config_keys: &[],
    credential_schema: &[],
    built_in: Some(&BUILTIN),
    default_account_kind: None,
    default_config: &[],
    egress_proxy_allowed: true,
    user_agent_policy: UserAgentPolicy::Driver,
    icon_key: Some("gemini"),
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
        vendor: "gemini",
        json: include_str!("../i18n.json"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_declares_official_gemini_endpoint() {
        assert_eq!(MANIFEST.protocols, &[Protocol::Gemini]);
        assert_eq!(MANIFEST.account_kinds, &[AccountKind::Key]);
        assert_eq!(
            MANIFEST.credential_acquisition,
            &[CredentialAcquisition::ApiKey]
        );
        let builtin = MANIFEST.built_in.expect("gemini must be built-in");
        assert_eq!(builtin.endpoints.len(), 1);
        assert_eq!(
            builtin.endpoints[0].url,
            "https://generativelanguage.googleapis.com"
        );
        assert!(builtin.endpoints[0].enabled_by_default);
        assert!(builtin.user_agent.starts_with("hermes-router-gemini/"));
    }

    #[test]
    fn catalog_uses_google_key_auth_and_page_token() {
        let catalog = SPEC.catalog.expect("gemini catalog");
        assert_eq!(catalog.auth, CatalogAuth::XGoogApiKey);
        assert!(catalog.headers.is_empty());
        assert!(matches!(
            catalog.pagination,
            CatalogPagination::Cursor {
                cursor_field: "pageToken",
                next_field: "nextPageToken",
                ..
            }
        ));
    }
}
