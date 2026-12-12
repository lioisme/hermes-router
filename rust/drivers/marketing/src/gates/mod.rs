//! 门槛驱动模块(十类;每类一个文件、各自 `inventory` 自注册)。
//!
//! 2026-12-12 业主令⑧:条件门槛是同一事物，不再按 `gates/` / `tasks/` 两个
//! 目录分名。视图模式门槛与领取时校验门槛都住本目录。

pub mod account_age;
pub mod activity;
pub mod client_call;
pub mod credential_verified;
pub mod email_bound;
pub mod github_star;
pub mod invite_count;
pub mod invited;
pub mod provider_bound;
pub mod token_usage;
