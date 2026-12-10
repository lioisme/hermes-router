//! 通用平台管理域呈现(GADOLINIUM_V1 D4 物理迁址):模块实现迁
//! `hermes_router_platform::api::platform`(users/settings/mail/economy/oauth/
//! ops/payments/invites/reserved/client_whitelist/catalog);
//! 本命名空间维持路由聚合调用点(`platform::routes()` 单点 merge)。

pub use hermes_router_platform::api::platform::routes;

/// 各呈现模块的兼容 re-export(类型与 handler 符号;网关测试面引用零改动)。
pub use hermes_router_platform::api::platform::*;
