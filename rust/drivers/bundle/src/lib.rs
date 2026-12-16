//! 组合根唯一驱动接线点(本仓 5 家)。
//!
//! 宿主编译期依赖本 crate 与外部 `hermes-driver-bundle`;具体驱动由
//! `extern crate` 强制链接,inventory 注册表才能看见它们。
#![allow(unused_extern_crates)]

extern crate hermes_router_driver_anthropic;
extern crate hermes_router_driver_custom;
extern crate hermes_router_driver_deepseek;
extern crate hermes_router_driver_gemini;
extern crate hermes_router_driver_openai;

/// 强制链接钩子(幂等空函数;调用点 = 宿主组合根,读取 registrations 之前)。
pub fn link() {}
