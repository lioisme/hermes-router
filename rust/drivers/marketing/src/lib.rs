//! `hermes-router-marketing-drivers` — 营销条件驱动(WO-165 令②⑥⑩;WO-166 令③ 单注册表)。
//!
//! 条件类型 = 独立驱动模块,经 `inventory` 编译期自注册;API/页面/框架零具体类型
//! 分支。新增类型 = 新模块 + `inventory::submit!` + 五语标签。
//!
//! 依赖边界:本 crate 只依赖 serde/inventory/async-trait;事实由宿主
//! [`framework::FactSource`] 注入,不持连接池/HTTP/业务域依赖。

pub mod framework;
pub mod gates;
pub mod tasks;

pub use framework::{
    condition_driver, condition_drivers, facts, CatalogSource, ConditionDriver, ConditionProgress,
    DriverError, DriverManifest, FactSource, FactValue, FieldInput, FieldSpec,
};
