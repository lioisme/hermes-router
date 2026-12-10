//! 令⑦(第一百一十九次):AgnesAI 双区门面契约 —— 注册唯一/区域接入点/标准协议/ApiKey
//! 单值/图标单源;基座名不注册(门面唯一注册同律)。
use hermes_core_drivers::{registrations, CatalogSource, CredentialAcquisition, Protocol};
use hermes_router_driver_agnes as _;

fn facade(name: &str) -> &'static hermes_core_drivers::DriverRegistration {
    registrations()
        .find(|r| r.manifest.name == name)
        .unwrap_or_else(|| panic!("facade {name} must be linked"))
}

#[test]
fn facades_are_registered_and_base_is_not() {
    assert!(
        registrations().all(|r| r.manifest.name != "agnes"),
        "基座 agnes 不得注册(门面唯一注册)"
    );
    for name in ["agnes-intl", "agnes-cn"] {
        let reg = facade(name);
        assert_eq!(reg.manifest.name, name);
        let driver = (reg.build)(reqwest::Client::new());
        assert_eq!(driver.name(), name);
        assert_eq!(driver.manifest().name, name);
        assert_ne!(
            driver.catalog_source(),
            CatalogSource::Unsupported,
            "{name} 声明了模型目录能力(标准 /models)"
        );
    }
}

#[test]
fn each_facade_seeds_only_its_region_endpoint() {
    let intl = facade("agnes-intl");
    let cn = facade("agnes-cn");
    let intl_ep = intl.manifest.built_in.expect("intl builtin").endpoints;
    let cn_ep = cn.manifest.built_in.expect("cn builtin").endpoints;
    assert_eq!(intl_ep.len(), 1);
    assert_eq!(cn_ep.len(), 1);
    assert_eq!(intl_ep[0].url, "https://apihub.agnes-ai.com/v1");
    assert_eq!(cn_ep[0].url, "https://api.agnes-ai.cn/v1");
    assert!(intl_ep[0].enabled_by_default && cn_ep[0].enabled_by_default);
    assert_eq!(
        (intl.build)(reqwest::Client::new()).default_base_url(),
        Some("https://apihub.agnes-ai.com/v1")
    );
    assert_eq!(
        (cn.build)(reqwest::Client::new()).default_base_url(),
        Some("https://api.agnes-ai.cn/v1")
    );
}

#[test]
fn wire_is_standard_openai_chat_with_api_key() {
    for name in ["agnes-intl", "agnes-cn"] {
        let reg = facade(name);
        assert_eq!(reg.manifest.protocols, &[Protocol::OpenAiCompletions]);
        assert_eq!(
            reg.manifest.credential_acquisition,
            &[CredentialAcquisition::ApiKey]
        );
        assert_eq!(reg.manifest.icon_key, Some("agnesai"));
        assert!(reg.manifest.website.is_some());
    }
}

#[test]
fn five_language_i18n_covers_zh_en_ja_ko_pt() {
    let json: serde_json::Value =
        serde_json::from_str(include_str!("../i18n.json")).expect("i18n json");
    for lang in ["zh", "en", "ja", "ko", "pt"] {
        assert!(json[lang]["display_name"].is_string(), "缺语言 {lang}");
        assert!(json[lang]["description"].is_string(), "缺语言 {lang}");
    }
}
