//! 平台呈现请求助手(中性原语;自 gateway::api::params 迁址)。
pub mod params;
pub mod platform;

pub use params::{page_window, parse_numeric_ids, validate_batch, ListPageQuery};
