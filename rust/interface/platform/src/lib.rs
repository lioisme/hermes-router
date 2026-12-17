// settings_payload 单 json! 字面量键值对多(与网关 lib.rs 同因同解;APOGEE D6)。
#![recursion_limit = "512"] // URANIUM D3:settings GET payload json! 层深超 256

//! # hermes-router-platform —— 通用平台域(GADOLINIUM_V1 D4;ADR-GD-2)
//!
//! 通用平台域独立 crate(业主十二令⑦「通用基础域与 AI 网关业务域完全分离」
//! 的呈现层落位;领域层 foundation 套件早已独立,本 crate 收编**呈现半边**):
//! 身份呈现支撑(错误信封/密码与凭据 AEAD 域封装/请求助手)、邮件、经济、
//! OAuth、系统设置、运维、支付协议防腐层(epay/gmpay/alipay/wechat;零 SQL)
//! 与客户端白名单治理。
//!
//! ## 依赖围栏(GD-01 臂 + edges.toml 负控)
//!
//! * 允许:foundation 套件(shared/data/account/commerce/invite/oauth/mailer)、
//!   鉴权关节(http-auth)、Web 框架(axum/tower/tower-http)、reqwest(支付
//!   出站与管理面 HTTP 单源;非驱动层,C10 不适用)。
//! * **禁依赖**:hermes-router-gateway(反向)、hermes-core-usage(统计核心)、
//!   hermes-core-routing(路由核心)、drivers 家族 —— 平台呈现零推理面知识。
//! * 跨越缺口的接缝全部**端口化**(DIP,端口住本 crate):
//!   - [`ports::ClientRegistryPort`] —— 客户端白名单重载(分类引擎住统计核心)。
//!
//! ## 与网关的关系
//!
//! `AppState.platform: PlatformState` 自本 crate 导入;网关 `build_app` 装配
//! `platform_router(Router<PlatformState>)`(axum 泛型状态分域,编译器强制
//! 平台模块零业务符号)。业务面(推理/账本/渠道治理)留 `hermes-router-gateway`。

pub mod api;
pub mod cache;
pub mod client_ip;
pub mod crypto;
pub mod db;
pub mod error;
pub mod payment;
pub mod ports;
pub mod ports_db_init;
pub mod rates;
pub mod state;
pub mod web;

// UNHEXQUADIUM_V1 TH-WP-02:基础设施半边(config/metrics/utils/db 助手)析出
// `hermes-router-platform-core`;本 crate 收窄为平台业务呈现(users/economy/payments/
// invites/settings 治理/支付防腐/端口束/PlatformState/SPA 托管)。模块名经
// re-export 保持调用点形态零改动;外部业务项目集成基础设施 = 直接依赖 platform-core。
pub use hermes_router_platform_core::config;
pub mod metrics;
pub use hermes_router_platform_core::utils;

pub use error::{
    ApiError, GatewayError, RateLimitInfo, ERROR_CODE_INSUFFICIENT_QUOTA,
    ERROR_CODE_RATE_LIMIT_EXCEEDED, ERROR_TYPE_INSUFFICIENT_QUOTA, ERROR_TYPE_INVALID_REQUEST,
    ERROR_TYPE_RATE_LIMIT, ERROR_TYPE_SERVER,
};
pub use metrics::Metrics;
pub use state::{BootFacts, PlatformLimiters, PlatformState};
pub use web::{
    manifest_endpoint, robots_endpoint, serve_or_spa, sitemap_endpoint, spa_service, SpaService,
};

pub use api::{page_window, parse_numeric_ids, validate_batch, ListPageQuery};

/// 平台面 RPM 429 构造单点(自 `hermes-router-gateway::rates` 迁入;窗口判定
/// 原语 = `hermes_core_primitives::ratelimit::RateLimiter::check_single_window`,
/// 平台侧**零路由核心感知** —— 原 gateway::rates 经 routing::RateGovernor
/// 的中间层在本 crate 退役,判定语义等值:60s 窗、`limit_rpm <= 0` 不限)。
pub use rates::rpm_reject;
