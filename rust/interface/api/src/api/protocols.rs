//! 协议有效集(NOVA_V1 D4 后的**全链单源**):模型协议集 =
//! 驱动 `manifest.protocols` ∩ 连接级 `channels.protocols` 收窄答案。
//! 连接未声明协议集(空数组)= 不收窄(manifest 全集);交集为空 = 空集
//! (连接不可建模型,create 报 400)。
//! 消费面:调用期门禁与 egress 解析(invoker)、/v1/models 元数据
//! (supported_protocols_map)、管理端出参 `protocols`(admin);
//! DB `physical_models.protocol` 单值列已随 025 迁移退役。
//! **FERRUM_V1 D3(ADR-FR-03)**:收窄答案随 vendor 轴退役 —— 直接吃
//! `channels.protocols`(JSON 数组列)的解析结果,不再解析 vendor_config。

use hermes_core_drivers::{DriverManifest, Protocol};

/// 有效协议集(manifest ∩ 连接协议集;交集为空 = 空集)。
/// `narrowing` = 连接协议集(`channels.protocols`);空 = 不收窄(全集)。
pub fn effective_protocols(manifest: &DriverManifest, narrowing: &[String]) -> Vec<Protocol> {
    manifest
        .protocols
        .iter()
        .copied()
        .filter(|p| narrowing.is_empty() || narrowing.iter().any(|s| s == p.as_str()))
        .collect()
}

/// 协议串解析(serde 枚举);非法串 → 400 `invalid_protocol`。
pub fn parse_protocol(raw: &str) -> Result<Protocol, hermes_router_platform::error::GatewayError> {
    serde_json::from_value::<Protocol>(serde_json::Value::String(raw.to_string())).map_err(|_| {
        hermes_router_platform::error::GatewayError::new(
            axum::http::StatusCode::BAD_REQUEST,
            hermes_router_platform::error::ApiError::new(
                format!(
                    "unknown protocol '{raw}'; supported: {}",
                    PROTOCOL_REGISTRY
                        .iter()
                        .map(|s| s.protocol.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
            )
            .with_code("invalid_protocol"),
        )
    })
}

// ─── SAMARIUM_V1 D5/D6:协议一等注册表(编译期声明;底座零具名新增)──────────

/// 协议声明条目(wire 名 + 入口路径面;声明序 = 展示与排序唯一依据)。
/// **编译期集成**(V-SM-03):新增协议 = `Protocol` 枚举加变体 + 此处登记一行,
/// 底座分派点零 `match` 修改。入口路径段由枚举 wire 名派生(见
/// `ingress_prefix`),驱动声明缺省 = 全启用(缺省全启用语义在 settings 读侧,
/// 缺行即启用)。
pub struct ProtocolSpec {
    pub protocol: Protocol,
    /// 入口路径前缀(sha256-free 字面声明;路由 catch-all 判据消费)
    pub ingress_prefix: &'static str,
}

/// 内置协议注册表(首批四协议;声明序 = 全站协议展示序)。
pub const PROTOCOL_REGISTRY: &[ProtocolSpec] = &[
    ProtocolSpec {
        protocol: Protocol::OpenAiCompletions,
        ingress_prefix: "/v1/chat/completions",
    },
    ProtocolSpec {
        protocol: Protocol::OpenAiResponses,
        ingress_prefix: "/v1/responses",
    },
    ProtocolSpec {
        protocol: Protocol::AnthropicMessages,
        ingress_prefix: "/v1/messages",
    },
    ProtocolSpec {
        protocol: Protocol::Gemini,
        ingress_prefix: "/v1beta",
    },
];

/// 声明序全量(展示与排序唯一口径;替代 invoker 内散落的 `ORDER` 数组)。
pub fn registry_protocols() -> Vec<Protocol> {
    PROTOCOL_REGISTRY.iter().map(|s| s.protocol).collect()
}

/// **仅入口面**协议(`wire`, 入口前缀)。
///
/// HYDRARGYUM_V1 D8(第七十次业主令① / 审计 V-011):`/v1/images/generations`
/// 此前**没有**启停开关 —— 管理员在设置页停用不了这个方言入口(四端点准入不同构)。
///
/// 为什么不给 [`Protocol`] 加变体:那个枚举是**上游**协议空间(`effective_protocols`
/// 判定某条腿会说什么方言、协议转换的目标集),而图像生成走上游
/// `openai-completions` 腿 —— 塞一个入口专用变体会污染上游协议空间与转换判定。
/// 故本表只登记「入口有独立启停、无独立上游方言」的协议;启停机制与
/// `PROTOCOL_REGISTRY` 共用同一个键空间(`protocol_enabled_<wire>`)与同一条 PUT
/// 白名单,不新造第二套开关。
pub const INGRESS_ONLY_PROTOCOLS: &[(&str, &str)] = &[
    ("openai-images", "/v1/images/generations"),
    ("openai-speech", "/v1/audio/speech"),
    ("openai-videos", "/v1/videos"),
];

/// settings 键(逐协议启停;`protocol_enabled_<wire>`;缺行 = 启用)。
pub fn protocol_setting_key(p: Protocol) -> String {
    format!("protocol_enabled_{}", p.as_str())
}

/// 仅入口面协议的 settings 键(同 [`protocol_setting_key`] 形态)。
pub fn ingress_only_setting_key(wire: &str) -> String {
    format!("protocol_enabled_{wire}")
}

#[cfg(test)]
mod registry_tests {
    use super::*;

    /// SM-03(V-SM-03):注册表 = 编译期闭集,四协议在册、序 = 声明序。
    #[test]
    fn registry_covers_builtin_four_in_declaration_order() {
        let got = registry_protocols();
        assert_eq!(got.len(), 4);
        assert_eq!(got[0], Protocol::OpenAiCompletions);
        assert_eq!(got[1], Protocol::OpenAiResponses);
        assert_eq!(got[2], Protocol::AnthropicMessages);
        assert_eq!(got[3], Protocol::Gemini);
    }

    /// settings 键与 wire 名同源(前端协议卡按同键读写)。
    #[test]
    fn setting_key_derives_from_wire_name() {
        assert_eq!(
            protocol_setting_key(Protocol::Gemini),
            "protocol_enabled_gemini"
        );
        assert_eq!(
            protocol_setting_key(Protocol::AnthropicMessages),
            "protocol_enabled_anthropic-messages"
        );
    }

    /// 入口前缀与 gateway.rs 实际挂载路径同源(契约测试:改路径必改注册表)。
    #[test]
    fn ingress_prefixes_match_gateway_mounts() {
        assert_eq!(PROTOCOL_REGISTRY[0].ingress_prefix, "/v1/chat/completions");
        assert_eq!(PROTOCOL_REGISTRY[1].ingress_prefix, "/v1/responses");
        assert_eq!(PROTOCOL_REGISTRY[2].ingress_prefix, "/v1/messages");
        assert_eq!(PROTOCOL_REGISTRY[3].ingress_prefix, "/v1beta");
    }
}

/// 协议 ∈ 有效集校验;越集 → 400 `protocol_not_supported_by_vendor`(附有效集)。
pub fn ensure_protocol_supported(
    protocol: Protocol,
    effective: &[Protocol],
    vendor_name: &str,
) -> Result<(), hermes_router_platform::error::GatewayError> {
    if effective.contains(&protocol) {
        return Ok(());
    }
    let set: Vec<&str> = effective.iter().map(|p| p.as_str()).collect();
    Err(hermes_router_platform::error::GatewayError::new(
        axum::http::StatusCode::BAD_REQUEST,
        hermes_router_platform::error::ApiError::new(
            format!(
                "protocol '{}' is not supported by vendor '{vendor_name}'; effective protocols: {set:?}",
                protocol.as_str()
            ),
            hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
        )
        .with_code("protocol_not_supported_by_vendor"),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(
        protocols: &'static [Protocol],
        ignored: &'static [&'static str],
    ) -> DriverManifest {
        DriverManifest {
            error_signals: None,
            credential_schema: &[],
            driver_type: hermes_core_drivers::DriverType::OpenApi,
            tags: &[],
            website: None,
            name: "test",
            display_name: "t",
            description: "",
            account_kinds: &[],
            credential_acquisition: &[hermes_core_drivers::CredentialAcquisition::ApiKey],
            protocols,
            form_schema: &[],
            ignored_config_keys: ignored,
            built_in: None,
            default_account_kind: None,
            default_config: &[],
            egress_proxy_allowed: false,
            user_agent_policy: hermes_core_drivers::UserAgentPolicy::Driver,
            icon_key: None,
            client_envelope: None,
            // FOUNDRY_V1 D3:响应信封声明位(缺省 = 零改写)
            response_envelope: None,
            // HAFNIUM_V1 D4:出站传输档(缺省 = 共享缺省 client)
            transport: None,
        }
    }

    #[test]
    fn no_narrowing_yields_full_set() {
        let m = manifest(
            &[Protocol::OpenAiCompletions, Protocol::AnthropicMessages],
            &[],
        );
        // 空协议集 = 不收窄(manifest 全集)
        assert_eq!(effective_protocols(&m, &[]).len(), 2);
    }

    #[test]
    fn narrowing_intersects_manifest() {
        let m = manifest(
            &[Protocol::OpenAiCompletions, Protocol::AnthropicMessages],
            &[],
        );
        let got = effective_protocols(&m, &["anthropic-messages".to_string()]);
        assert_eq!(got, vec![Protocol::AnthropicMessages]);
        // 收窄答案含 manifest 外的串:交集语义,不影响合法项
        let got = effective_protocols(&m, &["anthropic-messages".to_string(), "bogus".to_string()]);
        assert_eq!(got, vec![Protocol::AnthropicMessages]);
        // 完全错开 = 空集
        let got = effective_protocols(&m, &["openai-responses".to_string()]);
        assert!(got.is_empty());
        // FERRUM_V1 D3(AC-11):连接选 2 协议 ⇒ 两条腿在有效集
        let m2 = manifest(
            &[
                Protocol::OpenAiCompletions,
                Protocol::OpenAiResponses,
                Protocol::AnthropicMessages,
            ],
            &[],
        );
        let got = effective_protocols(
            &m2,
            &[
                "openai-completions".to_string(),
                "anthropic-messages".to_string(),
            ],
        );
        assert_eq!(
            got,
            vec![Protocol::OpenAiCompletions, Protocol::AnthropicMessages]
        );
    }

    #[test]
    fn protocol_parse_and_guard() {
        assert!(parse_protocol("openai-completions").is_ok());
        assert!(parse_protocol("anthropic-messages").is_ok());
        assert!(parse_protocol("openai-responses").is_ok());
        assert!(parse_protocol("bogus").is_err());
        assert!(parse_protocol("").is_err());

        let m = manifest(&[Protocol::OpenAiCompletions], &[]);
        let effective = effective_protocols(&m, &[]);
        assert!(ensure_protocol_supported(Protocol::OpenAiCompletions, &effective, "t").is_ok());
        let err =
            ensure_protocol_supported(Protocol::AnthropicMessages, &effective, "t").unwrap_err();
        assert!(format!("{err:?}").contains("protocol_not_supported_by_vendor"));
    }
}
