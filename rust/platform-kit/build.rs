//! 编译期依赖边守卫(逻辑单源 = tools/boundary/edge_guard.rs;规则单源 = tools/boundary/edges.toml;constitution_audit BR 族禁拆)。
//! ND-06/G-06:新增成员必须挂守卫(64a66b3c 平台套件入 workspace 时漏挂,本件补齐)。
fn main() {
    let manifest_dir =
        std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR set by cargo");
    let crate_name = std::env::var("CARGO_PKG_NAME").expect("CARGO_PKG_NAME set by cargo");
    include!("../../tools/boundary/edge_guard.rs");
}
