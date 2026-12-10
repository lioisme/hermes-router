//! UNHEXBIUM_V1 W8:编译期依赖边守卫(逻辑单源 = tools/boundary/edge_guard.rs;规则 = tools/boundary/edges.toml)。
fn main() {
    let manifest_dir =
        std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR set by cargo");
    let crate_name = std::env::var("CARGO_PKG_NAME").expect("CARGO_PKG_NAME set by cargo");
    include!("../../../../tools/boundary/edge_guard.rs");
}
