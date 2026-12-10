//! `/metrics` 凭证关节(APOGEE_V1 D4.2):恒定时间比较单实现(subtle 标准
//! crate,G-D4.2 时序侧信道修复;网关 handler 仅调用本函数)。

use std::net::IpAddr;

use axum::http::HeaderMap;
use subtle::ConstantTimeEq;

use crate::state::HttpAuth;

/// 恒定时间字符串比较(长度预检防 panic 路径差异;禁手搓底层比较)。
pub fn constant_time_eq(a: &str, b: &str) -> bool {
    a.len() == b.len() && bool::from(a.as_bytes().ct_eq(b.as_bytes()))
}

/// 判定对端是否可读指标:环回直连放行;否则要求 `Authorization: Bearer <tok>`
/// ∨ `x-metrics-token` 恒定时间匹配(空令牌 = 一律拒绝)。
pub fn metrics_authorized(auth: &HttpAuth, headers: &HeaderMap, remote: IpAddr) -> bool {
    if remote.is_loopback() {
        return true;
    }
    let token = auth.metrics_token.as_str();
    if token.is_empty() {
        return false;
    }
    let bearer = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .unwrap_or("");
    let alt = headers
        .get("x-metrics-token")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    constant_time_eq(bearer, token) || constant_time_eq(alt, token)
}
