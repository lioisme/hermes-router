//! hermes-router-driver-agnes — AgnesAI 厂商驱动(第一百一十九次业主令⑦)。
//!
//! 两个**派生门面**(BOHRIUM_V1 D8 / 契约 §B1-3):`agnes-intl`(国际版)与
//! `agnes-cn`(中国版)共享本实现,差异只住 manifest 声明面(内置接入点与官网)。
//! 基座 `MANIFEST` 只作门面字段来源,**不注册**(与双区门面唯一注册同律)。
//!
//! 接入面 = **标准 OpenAI 兼容协议**(`/v1/chat/completions` + `/v1/models`),
//! API Key 认证(Bearer)。声明单腿 = OpenAI Completions:官方未公开 Anthropic
//! Messages / Responses 原生腿,本驱动不虚构能力(令⑦「标准协议」= 只声明实测/官方
//! 文档支持的面)。
//!
//! 证据:
//! * 国际 `https://apihub.agnes-ai.com/v1` —— 测试环境既有 `.env` 实测根(AGENTS
//!   「测试用模型服务商」节);
//! * 中国 `https://api.agnes-ai.cn/v1` —— 公开目录登记的接入点
//!   `open-sse/config/providers/registry/agnes/cn/index.ts:18-27`(官方文档同源地址
//!   `api.agnes-ai.cn`);单源风险在册(DRIVER_EVIDENCE_V1 agnes-cn 行)。
//!
//! 无状态宪法(C9/C10):零缓存、零共享可变态;HTTP 一律使用装配层注入 client。

use hermes_core_driver_support::{AnthropicAuth, VendorDriver, VendorSpec};
use hermes_core_drivers::{
    AccountKind, BuiltinEndpointSpec, BuiltinSpec, CatalogParser, CatalogSpec,
    CredentialAcquisition, DriverManifest, DriverRegistration, DriverTag, Protocol,
    UserAgentPolicy,
};

/// 基座声明(门面字段来源;不注册)。
pub const MANIFEST: DriverManifest = DriverManifest {
    driver_type: hermes_core_drivers::DriverType::OpenApi,
    error_signals: None,
    name: "agnes",
    display_name: "AgnesAI",
    description: "AgnesAI 标准 OpenAI 兼容接入（Chat Completions + 模型目录，API Key）",
    tags: &[DriverTag::Open],
    website: Some("https://agnes-ai.com"),
    account_kinds: &[AccountKind::Key],
    credential_acquisition: &[CredentialAcquisition::ApiKey],
    protocols: &[Protocol::OpenAiCompletions],
    form_schema: &[],
    ignored_config_keys: &[],
    credential_schema: &[],
    built_in: None,
    default_account_kind: None,
    default_config: &[],
    // 公有 API-Key 驱动 —— 凭据级代理可用(契约 §B1-5 公有列)。
    egress_proxy_allowed: true,
    // 标准接入,无客户端指纹闸 ⇒ 不锁 UA(缺省 = 透传客户端 UA)。
    user_agent_policy: UserAgentPolicy::Passthrough,
    // lobe 资产池有 `agnesai`(Application)⇒ 品牌图标单源。
    icon_key: Some("agnesai"),
    client_envelope: None,
    response_envelope: None,
    transport: None,
};

/// 模型目录活拉(OpenAI `GET /v1/models` data 形)。
pub static CATALOG: CatalogSpec = CatalogSpec::new("/models", CatalogParser::OpenAiData, None);

pub static SPEC: VendorSpec = VendorSpec {
    manifest: &MANIFEST,
    catalog: Some(&CATALOG),
    catalog_snapshot: None,
    catalog_bespoke: false,
    // UNBITRIUM_V1 D6:零参数剥离(缺省形态;声明位见 VendorSpec)
    drop_request_params: &[],
    thinking_param: hermes_core_drivers::wire::ThinkingParam::PassThrough,
    anthropic_auth: AnthropicAuth::XApiKey,
};

const INTL_BASE: &str = "https://apihub.agnes-ai.com/v1";
const CN_BASE: &str = "https://api.agnes-ai.cn/v1";

static INTL_ENDPOINTS: [BuiltinEndpointSpec; 1] = [BuiltinEndpointSpec {
    url: INTL_BASE,
    protocols: &[Protocol::OpenAiCompletions],
    enabled_by_default: true,
    only_account_kind: None,
}];
static CN_ENDPOINTS: [BuiltinEndpointSpec; 1] = [BuiltinEndpointSpec {
    url: CN_BASE,
    protocols: &[Protocol::OpenAiCompletions],
    enabled_by_default: true,
    only_account_kind: None,
}];
static INTL_BUILTIN: BuiltinSpec = BuiltinSpec {
    endpoints: &INTL_ENDPOINTS,
    user_agent: "",
    headers: &[],
    user_agent_by_model_family: &[],
    identity_headers: &[],
    anonymous_credential: None,
    embedded: None,
    catalog_user_agent: None,
    token_prefix_rule: None,
};
static CN_BUILTIN: BuiltinSpec = BuiltinSpec {
    endpoints: &CN_ENDPOINTS,
    ..INTL_BUILTIN
};

const INTL_FACADE_MANIFEST: DriverManifest = DriverManifest {
    name: "agnes-intl",
    // UNHEXBIUM W7(令⑦):国际版**不标注区域**;只有地区专供才带「中国版/欧洲版」。
    display_name: "AgnesAI",
    description: "AgnesAI 国际域门面（apihub.agnes-ai.com;标准 OpenAI 兼容,API Key）",
    website: Some("https://agnes-ai.com"),
    built_in: Some(&INTL_BUILTIN),
    ..MANIFEST
};

const CN_FACADE_MANIFEST: DriverManifest = DriverManifest {
    name: "agnes-cn",
    display_name: "AgnesAI 中国版",
    description: "AgnesAI 中国域门面（api.agnes-ai.cn;标准 OpenAI 兼容,API Key）",
    website: Some("https://agnes-ai.cn"),
    built_in: Some(&CN_BUILTIN),
    ..MANIFEST
};

inventory::submit! {
    DriverRegistration {
        manifest: INTL_FACADE_MANIFEST,
        build: |client| {
            std::sync::Arc::new(hermes_core_drivers::facade::FacadeDriver::new(
                std::sync::Arc::new(VendorDriver::new(&SPEC, client)),
                &INTL_FACADE_MANIFEST,
            ))
        },
    }
}

inventory::submit! {
    DriverRegistration {
        manifest: CN_FACADE_MANIFEST,
        build: |client| {
            std::sync::Arc::new(hermes_core_drivers::facade::FacadeDriver::new(
                std::sync::Arc::new(VendorDriver::new(&SPEC, client)),
                &CN_FACADE_MANIFEST,
            ))
        },
    }
}

inventory::submit! {
    hermes_core_drivers::DriverI18n {
        vendor: "agnes-intl",
        json: include_str!("../i18n.json"),
    }
}

// UNHEXBIUM W7(令⑦):中国版自有五语资源 —— 旧形态只注册 intl 一份 ⇒ cn 在
// 非中文界面回落 manifest 中文名(「AgnesAI 中国版」直穿英文界面)。
inventory::submit! {
    hermes_core_drivers::DriverI18n {
        vendor: "agnes-cn",
        json: include_str!("../i18n-cn.json"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn facades_declare_their_own_region_endpoint() {
        let intl = INTL_FACADE_MANIFEST.built_in.expect("intl builtin");
        assert_eq!(intl.endpoints.len(), 1);
        assert_eq!(intl.endpoints[0].url, INTL_BASE);
        let cn = CN_FACADE_MANIFEST.built_in.expect("cn builtin");
        assert_eq!(cn.endpoints.len(), 1);
        assert_eq!(cn.endpoints[0].url, CN_BASE);
        assert_ne!(INTL_BASE, CN_BASE);
    }

    #[test]
    fn standard_wire_and_api_key_only() {
        for m in [&INTL_FACADE_MANIFEST, &CN_FACADE_MANIFEST] {
            assert_eq!(m.protocols, &[Protocol::OpenAiCompletions]);
            assert_eq!(m.account_kinds, &[AccountKind::Key]);
            assert_eq!(m.credential_acquisition, &[CredentialAcquisition::ApiKey]);
            assert!(m.built_in.is_some());
            assert_eq!(m.icon_key, Some("agnesai"));
        }
    }
}
