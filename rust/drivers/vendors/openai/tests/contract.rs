//! COPERNICIUM_V1 S09/G5-T2:单驱动契约 —— 注册/清单/目录声明/五语 i18n。
use hermes_core_drivers::{registrations, CatalogSource};
use hermes_router_driver_openai as _;

#[test]
fn vendor_is_registered_with_manifest() {
    let reg = registrations()
        .find(|r| r.manifest.name == "openai")
        .expect("vendor registration must be linked");
    assert_eq!(reg.manifest.name, "openai");
    assert!(!reg.manifest.protocols.is_empty());
    let driver = (reg.build)(reqwest::Client::new());
    assert_eq!(driver.name(), "openai");
    assert_eq!(driver.manifest().name, "openai");
    let source = driver.catalog_source();
    assert!(
        source != CatalogSource::Unsupported || !driver.capabilities().list_models,
        "driver {} claims catalog capability without a source",
        driver.name()
    );
}

#[test]
fn i18n_is_embedded_for_all_five_locales() {
    let raw = hermes_core_drivers::driver_i18n("openai").expect("i18n");
    let v: serde_json::Value = serde_json::from_str(raw).unwrap();
    for code in ["zh", "en", "ja", "ko", "pt"] {
        assert!(v.get(code).is_some(), "missing locale {code}");
    }
}
