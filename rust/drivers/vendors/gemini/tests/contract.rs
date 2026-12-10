//! 单驱动契约:注册/清单/目录声明/五语 i18n。
use hermes_core_drivers::{registrations, CatalogSource};
use hermes_router_driver_gemini as _;

#[test]
fn vendor_is_registered_with_manifest() {
    let reg = registrations()
        .find(|r| r.manifest.name == "gemini")
        .expect("vendor registration must be linked");
    assert_eq!(reg.manifest.name, "gemini");
    assert_eq!(
        reg.manifest.protocols,
        &[hermes_core_drivers::Protocol::Gemini]
    );
    let driver = (reg.build)(reqwest::Client::new());
    assert_eq!(driver.name(), "gemini");
    assert_eq!(driver.manifest().name, "gemini");
    assert_ne!(driver.catalog_source(), CatalogSource::Unsupported);
}

#[test]
fn i18n_is_embedded_for_all_five_locales() {
    let raw = hermes_core_drivers::driver_i18n("gemini").expect("i18n");
    let v: serde_json::Value = serde_json::from_str(raw).unwrap();
    for code in ["zh", "en", "ja", "ko", "pt"] {
        assert!(v.get(code).is_some(), "missing locale {code}");
    }
}
