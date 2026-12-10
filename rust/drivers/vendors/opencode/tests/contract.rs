//! RADON_V1 D2:单驱动契约 —— 注册/清单/目录声明/五语 i18n。
//! COPERNICIUM_V1 S03(G2-T1,令⑧):门面唯一注册 —— 基座退役,可选闭集 = 门面集合。
use hermes_core_drivers::{registrations, CatalogSource};
use hermes_router_driver_opencode as _;

#[test]
fn vendor_is_registered_with_manifest() {
    let reg = registrations()
        .find(|r| r.manifest.name == "opencode-zen")
        .expect("vendor registration must be linked");
    assert_eq!(reg.manifest.name, "opencode-zen");
    assert!(!reg.manifest.protocols.is_empty());
    let driver = (reg.build)(reqwest::Client::new());
    assert_eq!(driver.name(), "opencode-zen");
    assert_eq!(driver.manifest().name, "opencode-zen");
    let source = driver.catalog_source();
    assert!(
        source != CatalogSource::Unsupported || !driver.capabilities().list_models,
        "driver {} claims catalog capability without a source",
        driver.name()
    );
}

#[test]
fn i18n_is_embedded_for_all_five_locales() {
    let raw = hermes_core_drivers::driver_i18n("opencode").expect("i18n");
    let v: serde_json::Value = serde_json::from_str(raw).unwrap();
    for code in ["zh", "en", "ja", "ko", "pt"] {
        assert!(v.get(code).is_some(), "missing locale {code}");
    }
}

/// DUBNIUM_V1 D9(第一百零二次业主令⑭;任务书 AC-34):Base URL 与官方文档
/// 一致性断言(防回潮锚)。官方 OpenAI 兼容端点 = `https://opencode.ai/
/// inference/openai/v1`(GO 档 `/inference/go/openai/v1`;来源 opencode.ai/docs/zen,
/// 2026-10-31 复核;THORIUM D10 UA 重基 2.1.4 同源)。Base 常量漂移即红。
#[test]
fn base_urls_match_official_docs() {
    // COPERNICIUM_V1 S03(G2-T1):门面唯一注册 —— zen 门面 = PAYG 族,go 门面 =
    // Go 族(接入点子集随门面固化);官方域红线按门面分别断言。
    let urls_of = |name: &str| -> Vec<&'static str> {
        hermes_core_drivers::registrations()
            .find(|r| r.manifest.name == name)
            .unwrap_or_else(|| panic!("{name} registered"))
            .manifest
            .built_in
            .map(|b| b.endpoints)
            .unwrap_or(&[])
            .iter()
            .map(|e| e.url)
            .collect()
    };
    let zen = urls_of("opencode-zen");
    let go = urls_of("opencode-go");
    assert!(
        zen.contains(&"https://opencode.ai/inference/openai/v1"),
        "zen PAYG Base 必须与官方文档一致(实见 {zen:?})"
    );
    assert!(
        go.contains(&"https://opencode.ai/inference/go/openai/v1"),
        "go Base 必须与官方文档一致(实见 {go:?})"
    );
    assert!(
        zen.iter()
            .chain(go.iter())
            .all(|u| u.starts_with("https://opencode.ai/")),
        "opencode 接入点仅允许官方域名(实见 {zen:?} + {go:?})"
    );
    assert!(
        zen.iter().all(|u| !u.contains("/inference/go")),
        "zen 门面禁混入 Go 接入点(实见 {zen:?})"
    );
}

/// BOHRIUM_V1 D5(令⑤,契约 §B1-4/V-BH4;任务书 AC-14):opencode **禁接入出网
/// 代理**的机判锚 —— 出站链路与代理层互斥:声明位必须
/// 关闭,且 `vendor_config.proxy_url` 有值时 `prepare_credential` 不晋升
/// (恒 None = 出站永不改道)。该红线禁改坏(业主令②)。
#[test]
fn egress_proxy_is_structurally_excluded() {
    let manifest = &registrations()
        .find(|r| r.manifest.name == "opencode-zen")
        .expect("opencode-zen registration")
        .manifest;
    assert!(
        !manifest.egress_proxy_allowed,
        "opencode 禁代理:egress_proxy_allowed 必须为 false"
    );
    let mut cred = hermes_core_drivers::ChannelCredential {
        base_url: "https://opencode.ai/inference/openai/v1".into(),
        api_key: "public".into(),
        user_agent: String::new(),
        vendor_config: serde_json::json!({ "proxy_url": "http://127.0.0.1:18080" }),
        signing: None,
        envelope: None,
        response_envelope: None,
        proxy_url: None,
    };
    manifest.prepare_credential(&mut cred);
    assert!(
        cred.proxy_url.is_none(),
        "声明位关闭 = proxy_url 不晋升(出站恒直连/同形出口)"
    );
}

/// BOHRIUM_V1 D8(令⑨,契约 §B1-3/V-BH3;任务书 AC-21/24):派生门面 —— zen/go
/// 两门面在册(独立 name/内置接入点子集),实现单源(零分支)。
/// COPERNICIUM_V1 S03(G2-T1,令⑧):基座退役,注册名集恰为门面集合。
#[test]
fn facades_are_registered_with_distinct_views() {
    let names: Vec<&str> = registrations()
        .filter(|r| r.manifest.name.starts_with("opencode"))
        .map(|r| r.manifest.name)
        .collect();
    assert!(
        !names.contains(&"opencode"),
        "基座 opencode 应已退役(实见 {names:?};G2-T1 门面唯一注册)"
    );
    for expected in ["opencode-zen", "opencode-go"] {
        assert!(
            names.contains(&expected),
            "门面 {expected} 应在册(实见 {names:?})"
        );
    }
    // 门面固化视图(令⑧):account_kind Select 退役,档位由 default_account_kind
    // 唯一决定;存量键迁移 144 清零 + ignored_config_keys 兜底。
    let zen = &registrations()
        .find(|r| r.manifest.name == "opencode-zen")
        .expect("zen facade")
        .manifest;
    assert!(zen.form_schema.is_empty());
    assert_eq!(zen.ignored_config_keys, &["api_key_hint", "account_kind"]);
    let zen = &registrations()
        .find(|r| r.manifest.name == "opencode-zen")
        .expect("zen facade")
        .manifest;
    let go = &registrations()
        .find(|r| r.manifest.name == "opencode-go")
        .expect("go facade")
        .manifest;
    // 视图差异只在 manifest 声明面:内置接入点子集 + 缺省变体 + 展示名
    assert_eq!(zen.default_account_kind, Some("zen"));
    assert_eq!(go.default_account_kind, Some("go"));
    assert_ne!(zen.display_name, go.display_name);
    let zen_urls: Vec<&str> = zen
        .built_in
        .unwrap()
        .endpoints
        .iter()
        .map(|e| e.url)
        .collect();
    let go_urls: Vec<&str> = go
        .built_in
        .unwrap()
        .endpoints
        .iter()
        .map(|e| e.url)
        .collect();
    assert!(zen_urls.iter().all(|u| !u.contains("/inference/go")));
    assert!(go_urls.iter().all(|u| u.contains("/inference/go")));
    // 红线:门面出站语义与基座同形(UA/头族/信封同一声明)
    assert_eq!(zen.user_agent_policy, go.user_agent_policy);
    assert_eq!(
        zen.client_envelope.map(|e| e as *const _),
        go.client_envelope.map(|e| e as *const _)
    );
    // 结构性禁代理随视图同值
    assert!(!zen.egress_proxy_allowed && !go.egress_proxy_allowed);
}
