//! 用量与计费(BP 3.2 `usage/`、BP 8.1;NEODYMIUM_V1 ADR-ND-2 后的组合根适配面)。
//!
//! `UsageSink` 契约住 `crate::router::record`;
//! `SqliteUsageReporter` = `hermes-router-usage-sqlite` 的 SQLite 异步批量实现。
//! 本模块的 [`SqliteUsageSink`] 提供 `UsageRecord → CallLog` 映射。
//! **零丢失不变量**(BP 6.2 "任何调用都无法绕过"):有界通道满时降级为
//! 同步直写,绝不丢弃计费事实。

pub mod attribution;
pub mod settlement;
pub mod sink;

pub use attribution::SqliteAttributionExistence;
pub use hermes_router_usage_sqlite::SqliteUsageReporter;
pub use sink::SqliteUsageSink;
