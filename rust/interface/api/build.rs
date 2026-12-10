//! UNQUADBIUM_V1 令③(基线压扁):schema 单源**构建期断言**。
//!
//! 单一来源 = `rust/db/schema_baseline.sql`(全新空库的完整逻辑转储)。
//! `db_init.rs` 的 `SCHEMA_GENERATION` 保留字面量 = 部署脚本(`deploy.ps1`
//! 代次同源闸)可读锚;本断言把「基线缺失/常量漂移」提前到**编译期**硬红。
use std::path::Path;

fn main() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    println!("cargo:rerun-if-changed=../../db/schema_baseline.sql");
    println!("cargo:rerun-if-changed=src/db_init.rs");
    // TENNESSINE_V1 D7:构建指纹(部署时以 HERMES_ROUTER_BUILD_ID=git short sha 注入;
    // 本地构建缺省 = "dev")。rerun-if-env-changed 保证改注入值即重编。
    println!("cargo:rerun-if-env-changed=HERMES_ROUTER_BUILD_ID");

    // 基线在位且非空(含 DDL;空文件/误删 = 编译期红)
    let baseline = manifest.join("../../db/schema_baseline.sql");
    let body = std::fs::read_to_string(&baseline)
        .unwrap_or_else(|e| panic!("schema baseline missing ({e}): {}", baseline.display()));
    assert!(
        body.contains("CREATE TABLE"),
        "schema baseline must contain DDL: {}",
        baseline.display()
    );

    // 代次常量可解析(部署代次闸与 RS-D1c 均读该字面量)
    let src =
        std::fs::read_to_string(manifest.join("src/db_init.rs")).expect("db_init.rs readable");
    let marker = "SCHEMA_GENERATION: i64 = ";
    let pos = src
        .find(marker)
        .unwrap_or_else(|| panic!("SCHEMA_GENERATION const not found in db_init.rs"));
    let digits: String = src[pos + marker.len()..]
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    let declared: i64 = digits
        .parse()
        .unwrap_or_else(|_| panic!("SCHEMA_GENERATION literal not parseable: {digits:?}"));
    assert!(declared >= 1, "SCHEMA_GENERATION must be >= 1: {declared}");

    // 编译期依赖边守卫(D1/ADR-D2-1;BR-02/ND-06 要求每成员 build.rs 必挂;
    // 逻辑单源 = tools/boundary/edge_guard.rs,规则单源 = edges.toml)
    let manifest_dir =
        std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR set by cargo");
    let crate_name = std::env::var("CARGO_PKG_NAME").expect("CARGO_PKG_NAME set by cargo");
    include!("../../../tools/boundary/edge_guard.rs");
}
