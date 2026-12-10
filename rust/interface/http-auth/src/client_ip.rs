//! 客户端真实 IP 提取器(GRANITE_V1 D9;PRISM_V1 D8 受信代理链;
//! APOGEE_V1 D4 收口:网关与 iam 双侧薄壳合一,解析核仍单源
//! `shared::net::resolve_client_ip`;MEITNERIUM_V1 D2/TG03 治理链收口)。
//!
//! 转发头优先级 = XFF(右→左逐跳)→ X-Real-IP → CF-Connecting-IP →
//! True-Client-IP → RFC 7239 Forwarded → 对端;信任边界 = [`HttpAuth`] 内
//! 受信代理 CIDR 快照(D-3 热重建)。
//!
//! **MEITNERIUM_V1 D2 追加改判(业主 2026-11-04)**:获取优先级 = 真实入站地址
//! 尽力取,取不到真实 ⇒ 依次回落受信代理/容器网关等私有地址(best-available;
//! D2 的 `unknown` 语义废除 —— 其对 docker 发布端口路径全量触发,反而抹掉
//! 一切归因信息)。`unknown` 恒不产生;[`ClientIp::enforcement_key`] 保留
//! 对端回退位(语义恒等于治理值,为强安全面预留)。

use axum::extract::{ConnectInfo, FromRef, FromRequestParts};
use axum::http::request::Parts;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use crate::state::HttpAuth;

/// 客户端真实 IP(**记录面治理值**;解析规则与信任边界见
/// `shared::net::resolve_client_ip`;D2 追加改判后 unknown 恒不产生)。
#[derive(Debug, Clone)]
pub struct ClientIp(pub String);

impl ClientIp {
    /// 执行面键(登录节流 / per-IP 限流;MEITNERIUM_V1 D2):返回治理值
    /// (unknown 语义废除后恒可解析)。**同一键族必须同键**
    /// (throttle/record/clear 三函数一致)。
    pub fn enforcement_key<'a>(&'a self, peer: &'a str) -> &'a str {
        // D2 追加改判:治理值恒可解析(unknown 语义废除);对端形参保留为
        // 强安全面预留位(当前恒返回治理值)。
        let _ = peer;
        &self.0
    }
}

/// 连接对端 socket IP(**执行面原始值**;不经转发头解析,不可伪造)。
/// `ClientIp::enforcement_key` 的回退输入;支付 CIDR 白名单等强安全面
/// 独立决定取值面(见各调用点注记)。
#[derive(Debug, Clone)]
pub struct PeerIp(pub String);

fn remote_addr(parts: &Parts) -> SocketAddr {
    parts
        .extensions
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0)
        .unwrap_or_else(|| {
            // 无 ConnectInfo(测试装配等):UNSPECIFIED 兜底,落库可见可排查
            SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0)
        })
}

/// 前置 CDN/反代未登记进受信网段的形态(INDIUM_V1 D4;现网实证):请求带着
/// 转发头,但对端不受信 ⇒ 解析恒回落对端,于是 `call_logs.client_ip` 记的是
/// **代理/CDN 出口地址而非客户端**。现网实测(近 3 天 5,301 行):20.7% 的行落在
/// Cloudflare 公布出口段内(284 枚不同出口地址)—— 形状是「记成 CDN 的一堆出口」,
/// 不是「全部塌成一枚」;结论不变:该归位的没归位,且按 IP 的限流闸变成按代理出口。
fn forwarded_ignored(
    forward_header_present: bool,
    source: hermes_core_primitives::net::IpSource,
    peer_known: bool,
) -> bool {
    peer_known && forward_header_present && source == hermes_core_primitives::net::IpSource::Direct
}

/// 一次性留痕闩(返回 `true` = 该发声):诊断不得在热路径上刷洪水。
fn take_forwarded_ignored_notice() -> bool {
    !FORWARD_IGNORED_WARNED.swap(true, std::sync::atomic::Ordering::Relaxed)
}

static FORWARD_IGNORED_WARNED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

impl<S> FromRequestParts<S> for ClientIp
where
    HttpAuth: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let auth = HttpAuth::from_ref(state);
        let header = |name: &str| parts.headers.get(name).and_then(|v| v.to_str().ok());
        let xff = header("x-forwarded-for");
        let xreal = header("x-real-ip");
        let forwarded = header("forwarded");
        // MEITNERIUM_V1 D2(M10):CDN 单值头族(仅对端受信时被核采纳)
        let cf = header("cf-connecting-ip");
        let tci = header("true-client-ip");
        let headers = hermes_core_primitives::net::ForwardedHeaders {
            x_forwarded_for: xff,
            x_real_ip: xreal,
            cf_connecting_ip: cf,
            true_client_ip: tci,
            forwarded,
        };
        let info = hermes_core_primitives::net::resolve_client_ip(
            &auth.trusted_snapshot(),
            headers,
            remote_addr(parts),
        );
        let peer_known = parts.extensions.get::<ConnectInfo<SocketAddr>>().is_some();
        if forwarded_ignored(
            xff.is_some()
                || xreal.is_some()
                || forwarded.is_some()
                || cf.is_some()
                || tci.is_some(),
            info.source,
            peer_known,
        ) && take_forwarded_ignored_notice()
        {
            tracing::warn!(
                "client IP forwarded headers ignored: the peer is absent from \
                 `trusted_proxy_cidrs`, so call_logs.client_ip records the proxy address \
                 instead of the client (warned once; register the front CDN / reverse-proxy \
                 egress ranges to restore per-client attribution)"
            );
        }
        Ok(ClientIp(info.ip))
    }
}

impl<S> FromRequestParts<S> for PeerIp
where
    S: Send + Sync,
{
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        Ok(PeerIp(remote_addr(parts).ip().to_string()))
    }
}

/// PINNACLE_V1 D2:对端地址是否命中受信代理 CIDR —— `Forwarded` /
/// `X-Forwarded-Host` / `X-Forwarded-Proto` 头族的采纳闸(OAuth 回调域名
/// 派生)。与 [`ClientIp`] 同一信任边界;无 ConnectInfo 恒视为不受信。
#[derive(Debug, Clone, Copy)]
pub struct TrustedPeer(pub bool);

impl<S> FromRequestParts<S> for TrustedPeer
where
    HttpAuth: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let auth = HttpAuth::from_ref(state);
        let trusted = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|c| auth.is_trusted_peer(c.0.ip()))
            .unwrap_or(false);
        Ok(Self(trusted))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hermes_core_primitives::net::IpSource;

    /// D4 判据真值表:「带转发头 ∧ 结果仍是直连对端 ∧ 对端可知」三者同真才发声。
    /// 少任一件都静默 —— 真直连部署与已配好受信网段的部署都不该被这条诊断打扰,
    /// 否则告警很快退化成噪音(噪音比缺失更糟:它会教会运维忽略这一行)。
    #[test]
    fn indium_forwarded_ignored_truth_table() {
        assert!(forwarded_ignored(true, IpSource::Direct, true));
        assert!(
            !forwarded_ignored(true, IpSource::ForwardedFor, true),
            "解析成功 = 前置已在受信表内,不该再报"
        );
        assert!(
            !forwarded_ignored(false, IpSource::Direct, true),
            "无转发头 = 真直连,不是配置缺陷"
        );
        assert!(
            !forwarded_ignored(true, IpSource::Direct, false),
            "无 ConnectInfo(测试装配)不得产生诊断噪音"
        );
    }

    /// 闩只发声一次(第二次必须 false):热路径日志洪水是本诊断自己引入的新缺陷。
    #[test]
    fn indium_notice_fires_at_most_once() {
        let first = take_forwarded_ignored_notice();
        let second = take_forwarded_ignored_notice();
        assert!(!second, "第二呼必须静默");
        assert!(!(first && second), "同一进程内不得重复发声");
    }

    /// D2 追加改判:治理值恒可解析(unknown 退役)⇒ 恒返回治理值。
    #[test]
    fn enforcement_key_returns_governed_value() {
        assert_eq!(
            ClientIp("198.51.100.7".into()).enforcement_key("10.9.9.9"),
            "198.51.100.7"
        );
    }
}
