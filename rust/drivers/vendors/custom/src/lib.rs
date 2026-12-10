//! 自定义 厂商驱动 — RADON_V1 D2(令①:25 家闭集之一;COPERNICIUM S02 G1-T3
//! 令⑱收口:展示名「自定义上游」→「自定义」,凭证获取收口 api_key 单值)。
//!
//! 声明 = 实现:协议集 / 账号形态 / 凭据获取方式 / 目录来源全部静态声明;
//! 协议编解码与出站纪律由 `hermes-core-driver-support` 单点复用(C9/C10 不变量)。

use hermes_core_driver_support::{AnthropicAuth, VendorDriver, VendorSpec};
use hermes_core_drivers::{
    AccountKind, CatalogParser, CatalogSpec, CredentialAcquisition, DriverManifest,
    DriverRegistration, DriverTag, Protocol, UserAgentPolicy,
};

pub const MANIFEST: DriverManifest = DriverManifest {
    driver_type: hermes_core_drivers::DriverType::OpenApi,
    name: "custom",
    display_name: "自定义",
    description: "通用 OpenAI / Anthropic / Gemini 兼容上游（全部手动配置）",
    tags: &[DriverTag::Open],
    website: None,
    account_kinds: &[AccountKind::Key],
    credential_acquisition: &[CredentialAcquisition::ApiKey],
    protocols: &[
        Protocol::OpenAiCompletions,
        Protocol::OpenAiResponses,
        Protocol::AnthropicMessages,
        Protocol::Gemini,
    ],
    // UNHEXHEXIUM_V1 W6(令②):官网 = 底座保留键(`validate_config` 放行 +
    // 底座「官网」控件承载);驱动 form_schema 不再重复声明,消除双控件。
    form_schema: &[],
    ignored_config_keys: &[],
    credential_schema: &[],
    built_in: None,
    default_account_kind: None,
    default_config: &[],
    egress_proxy_allowed: false,
    user_agent_policy: UserAgentPolicy::Driver,
    icon_key: None,
    client_envelope: None,
    response_envelope: None,
    transport: None,
    error_signals: None,
};

pub static CATALOG: CatalogSpec = CatalogSpec::new("/models", CatalogParser::OpenAiData, None);

pub static SPEC: VendorSpec = VendorSpec {
    manifest: &MANIFEST,
    catalog: Some(&CATALOG),
    catalog_snapshot: None,
    catalog_bespoke: false,
    // UNBITRIUM_V1 D6:零参数剥离(缺省形态;声明位见 VendorSpec)
    drop_request_params: &[],
    thinking_param: hermes_core_drivers::wire::ThinkingParam::Drop,
    anthropic_auth: AnthropicAuth::XApiKey,
};

/// 构造驱动实例(装配层注入共享 HTTP client)。
pub type CustomDriver = VendorDriver;

pub fn new(client: reqwest::Client) -> VendorDriver {
    VendorDriver::new(&SPEC, client)
}

inventory::submit! {
    DriverRegistration {
        manifest: MANIFEST,
        build: |client| std::sync::Arc::new(VendorDriver::new(&SPEC, client)),
    }
}

inventory::submit! {
    hermes_core_drivers::DriverI18n {
        vendor: "custom",
        json: include_str!("../i18n.json"),
    }
}

#[cfg(test)]
mod base_url_tests {
    //! URANIUM_V1 D2(业主第九十一次令②):custom 底座缺省地址 = 空串声明 ⇒ None(不下发空地址)。
    use super::*;
    use hermes_core_drivers::Driver;

    /// UNHEXHEXIUM_V1 W8(令⑤):任意上游 = 无思考形态事实 ⇒ 默认安全剥离
    /// (生产实证 TFC 上游对非布尔 thinking 400;需要思考的上游另行声明)。
    #[test]
    fn thinking_param_defaults_to_drop_for_arbitrary_upstreams() {
        assert_eq!(
            SPEC.thinking_param,
            hermes_core_drivers::wire::ThinkingParam::Drop
        );
    }

    #[test]
    fn empty_default_base_url_is_honest_none() {
        let driver = VendorDriver::new(&SPEC, reqwest::Client::new());
        assert_eq!(Driver::default_base_url(&driver), None);
    }
}
