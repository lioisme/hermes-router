//! 虚拟模型路由层(BP §3.2 `router/`):驱动注册表与 ModelInvoker 编排环。
//! 本模块是核心业务层,包含强制计费组件(BP §6.2)。
//!
//! 决策原语(策略/熔断/尝试规划/准入判定)住 `hermes-core-routing`;
//! 编排环、生命周期与落账契约住本模块。

pub mod billing_gate; // UNBIENNIUM P4-⑤:余额闸端口组合根实现(AC-29 第一增量) // PRASEODYMIUM_V1 D7:决策链落账适配(DecisionSink 组合根实现)
pub(crate) mod capacity;
pub mod decision;
pub mod inflight;
pub(crate) mod invoke; // UNQUADHEXIUM_V1 A-T1:invoker 按操作拆分(chat/images/embeddings/session)
pub(crate) mod invoker;
pub mod record;
pub mod registry;
pub mod vless_bridge;
pub(crate) mod vless_reality;
pub(crate) mod vless_vision;

pub use decision::{DbDecisionSink, DecisionRowInput, NoopDecisionSink};
pub use invoker::{InvokeOutcome, ModelInvoker};
pub use registry::DriverRegistry;
