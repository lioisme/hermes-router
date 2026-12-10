//! # hermes-router-platform-core —— 平台基础设施核心(UNHEXQUADIUM_V1 TH-WP-02;承 历史审计 §5)
//!
//! 自 `hermes-router-platform` 析出的**基础设施半边**,单一住址:
//!
//! * [`config`] —— 配置加载(env > 文件 > 默认值)
//! * [`utils`] —— 中性请求助手(请求 ID/JSON 错误体)
//! * [`db`] —— SQLite 数据助手(epoch 输入/唯一冲突判定/布尔编码/like 转义)
//!
//! ## 与 platform 的关系
//!
//! `hermes-router-platform` = 平台**业务呈现**半边(users/economy/payments/invites/
//! settings 治理/支付防腐层/端口束/PlatformState/SPA 托管),依赖本 crate;
//! 外部业务项目集成基础设施时**只依赖本 crate**,不连带任何业务呈现 API。
//! 裁定留痕:TH-WP-04(error 层)经归属四问复核 = error.rs 整体属网关错误域
//! (OpenAI 信封贯穿),业务半边留置,本 crate 不设 error 层。
//!
//! ## 围栏
//!
//! 零业务符号:网关错误形态/AI 配额码/宿主表名/业务仓储均禁出现(负控臂钉);
//! 依赖闭集 = axum/prometheus/serde/serde_json/hermes-core-data。

pub mod config;
pub mod db;
pub mod utils;
