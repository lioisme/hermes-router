//! `hermes-router-http-auth` —— 统一鉴权关节(APOGEE_V1 D4,不变量 V6/V7)。
//!
//! 物理唯一实现面:
//! * [`core`] —— Bearer 提取、JWT 三段分流、`authenticate`(验签 + 用户存在
//!   + is_active + `ver` 即时登出)与 [`core::resolve`] 全管线(JWT ∥ API 密钥)。
//!     网关与 iam 两侧共享同一语义,呈现层仅映射各自文案信封。
//! * [`extractors`] —— `AuthContext` / `GatewayAuth` / `AdminContext`
//!   (VANTAGE_V1 D10:目录档位提取器随「订阅即目录」退役)。
//! * [`client_ip`] —— `ClientIp` / `TrustedPeer`(受信代理链,解析核
//!   单源 `shared::net`)。
//! * [`credentials`] —— 凭据查找**端口**(PLATINUM_V1 D2/J-4):关节零业务
//!   表 SQL,`api_keys` 查表验真由网关实现注入;哈希派生单源。
//! * [`metrics`] —— `/metrics` 恒定时间凭证比较。
//!
//! 边界:本 crate 依赖 account/shared/data,**零网关依赖**(C11/C12 重定义),
//! **零业务 wire 依赖**(D2 腿 b:错误 = 方言中立域结构,信封映射在各呈现层);
//! 状态经 [`HttpAuth`] 由 `FromRef` 投影,网关 `AppState` 与 iam `IamState`
//! 各持一份(同一实例 clone)。

pub mod cache;
pub mod client_ip;
pub mod core;
pub mod credentials;
pub mod error;
pub mod extractors;
pub mod metrics;
pub mod state;

pub use client_ip::{ClientIp, PeerIp, TrustedPeer};
pub use core::{looks_like_jwt, AuthFailure};
pub use credentials::{
    api_key_hash, ActiveCredential, CredentialLookup, NoCredentials, LAST_USED_THROTTLE_SECS,
};
pub use error::{AuthError, ResolveError};
pub use extractors::{
    AdminContext, AuthContext, FinanceContext, GatewayAuth, GatewayAuthUser, OptionalAuth,
    OptionalGatewayAuth, ResolvedUser,
};
pub use state::HttpAuth;
