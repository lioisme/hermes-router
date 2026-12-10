//! 客户端真实 IP 提取器薄 re-export(APOGEE_V1 D4:解析、信任边界与
//! `TrustedPeer` 采纳闸实现单源于 `hermes-router-http-auth::client_ip`;
//! 本模块仅维持 iam 侧既有 import 路径,零逻辑)。

pub use hermes_router_http_auth::client_ip::{ClientIp, PeerIp, TrustedPeer};
