//! 组合根唯一驱动接线点。
//!
//! 宿主编译期只依赖本 crate;具体驱动由 `extern crate` 强制链接,inventory
//! 注册表(`hermes_core_drivers::registrations()`)才能看见它们。
//! 本仓 12 家顶级厂商;新增/卸载驱动 =
//! 本文件的 extern 行 + 本包 Cargo.toml 依赖行 + 根 Cargo.toml 的成员/依赖行。
#![allow(unused_extern_crates)]

// 本仓顶级厂商驱动(12)。
extern crate hermes_router_driver_agnes;
extern crate hermes_router_driver_anthropic;
extern crate hermes_router_driver_custom;
extern crate hermes_router_driver_deepseek;
extern crate hermes_router_driver_gemini;
extern crate hermes_router_driver_minimaxi;
extern crate hermes_router_driver_moonshot;
extern crate hermes_router_driver_ollama;
extern crate hermes_router_driver_openai;
extern crate hermes_router_driver_opencode;
extern crate hermes_router_driver_openrouter;
extern crate hermes_router_driver_zai;

/// 强制链接钩子(幂等空函数;调用点 = 宿主组合根,读取 registrations 之前)。
pub fn link() {}
