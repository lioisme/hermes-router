//! 门槛驱动模块(六类;每类一个文件、各自 `inventory` 自注册)。

pub mod account_age;
pub mod activity;
pub mod email_bound;
pub mod invited;
pub mod provider_bound;
pub mod token_usage;
