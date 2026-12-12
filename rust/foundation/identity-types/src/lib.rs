//! # hermes-router-identity-types —— 身份域原语(UNHEXQUADIUM_V1 TH-WP-07/08;承 历史审计 §5)
//!
//! 自 `hermes-router-account` 析出的**身份原语单源**:users 表仓储 SQL([`store`])与
//! JWT 计算原语([`jwt`])。裁决依据:UserRow 类型形状被鉴权关节(http-auth)与
//! 全部呈现层消费,而 JWT 计算与 users SQL 均为**纯计算/单表原语,零高层身份
//! 流程语义**(验证码/策略/outbox/settings 留 account)——原语下沉后:
//!
//! * `hermes-router-http-auth` 零 `hermes-router-account` 依赖(可独立集成的鉴权关节);
//! * account 经 `pub use` 兼容层保持 `account::store::*` / `account::jwt::*`
//!   调用点路径零改动(单一事实源不动,只有住址下沉);
//! * 其它业务项目集成身份存储 = 直接依赖本 crate。
//!
//! ## 围栏
//!
//! 依赖闭集 = sqlx/jsonwebtoken/serde/chrono/uuid/zeroize/hex/rand/
//! hermes-core-{data,primitives};禁 axum/禁高层身份流程(验证码/邮件/策略)。

pub mod jwt;
pub mod session_store;
pub mod store;

pub use jwt::{Claims, JwtError, JwtResult, JwtService, RefreshClaims, RefreshVerdict};
pub use session_store::SessionRow;
pub use store::{UserPublic, UserRow};
