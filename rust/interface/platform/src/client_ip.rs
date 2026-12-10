//! 客户端真实 IP 提取器薄 re-export(APOGEE_V1 D4:解析与信任边界实现
//! 单源于 `hermes-router-http-auth::client_ip`;本模块仅维持网关侧既有 import
//! 路径,零逻辑)。

pub use hermes_router_http_auth::client_ip::{ClientIp, PeerIp, TrustedPeer};
