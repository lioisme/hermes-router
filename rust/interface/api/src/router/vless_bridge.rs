//! OGANESSON_V1 T4.5/T4.6(要求 1):VLESS 回环 SOCKS5 桥 + 宿主接入。
//!
//! 为什么是回环 SOCKS5 桥:出站 HTTP 栈(reqwest,`socks` 特性)只认
//! http/https/socks5 代理;VLESS 是任意字节流隧道 ⇒ 在本进程回环上开一个
//! 极小 SOCKS5 服务端,把 CONNECT 目标包进 VLESS 请求头发给上游;隧道打通后
//! 现有 HTTP 客户端(全部驱动/协议腿/目录/验证路径)零改动即可走 VLESS。
//!
//! 纪律(T4 裁决):
//! * **懒启动**:第一条 `vless://` 代理被真正使用时才 bind 监听;
//! * **单监听** `127.0.0.1:0` + **每进程随机口令**(32 字节 hex);路由 id 仅是非秘密句柄;
//! * **无后台 worker**:只有 accept 循环 + 每连接一个任务(请求驱动,进程生命周期);
//! * 代理数与并发隧道数封顶(超限显式失败,不排队);
//! * 任何非法/不支持的链接显式报错(`proxy_misconfigured` / `proxy_unsupported`),
//!   绝不静默降级为直连。
//!
//! 传输(首轮):`type=tcp|raw`、`type=ws`;安全层:`security=none`、`security=tls`
//! (`allowInsecure=1` 关校验);`security=reality` 见 `reality` 子模块(T4.4)。

use std::collections::HashMap;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::task::{Context, Poll};
use std::time::Duration;

use futures::{Sink, Stream};
use hermes_core_primitives::vless::{
    decode_response_header, encode_request_header, parse_vless_link, Address, LinkError, Security,
    Transport, VlessLink, COMMAND_TCP,
};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;

use super::vless_vision::{TunnelInner, Vision, VisionIo};

/// 代理(链路)注册上限
const MAX_ROUTES: usize = 256;
/// 并发 VLESS 隧道上限
const MAX_TUNNELS: usize = 512;
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug)]
pub enum BridgeError {
    Invalid(LinkError),
    Unsupported(&'static str),
    Capacity,
    Io(String),
}

impl std::fmt::Display for BridgeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.detail())
    }
}

impl BridgeError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unsupported(_) => "proxy_unsupported",
            Self::Invalid(_) | Self::Capacity | Self::Io(_) => "proxy_misconfigured",
        }
    }

    pub fn detail(&self) -> String {
        match self {
            Self::Invalid(e) => e.to_string(),
            Self::Unsupported(what) => format!("vless {what} is not supported"),
            Self::Capacity => "vless bridge capacity exhausted".to_string(),
            Self::Io(e) => format!("vless bridge io: {e}"),
        }
    }
}

pub(crate) trait AsyncStream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> AsyncStream for T {}
pub(crate) type BoxStream = Box<dyn AsyncStream>;

#[derive(Clone)]
struct Route {
    parsed: VlessLink,
}

#[derive(Default)]
struct Routes {
    by_user: HashMap<String, Route>,
    by_link: HashMap<String, String>,
}

struct Bridge {
    port: u16,
    token: String,
    routes: parking_lot::Mutex<Routes>,
    next: AtomicU64,
    permits: Arc<Semaphore>,
}

static BRIDGE: tokio::sync::OnceCell<Arc<Bridge>> = tokio::sync::OnceCell::const_new();

/// 代理 URL 归一:非 `vless://` 原样返回;`vless://` 注册链路并返回本地
/// `socks5h://` 句柄(懒启动监听)。
pub async fn resolve_proxy_url(raw: &str) -> Result<String, BridgeError> {
    let trimmed = raw.trim();
    if !trimmed.starts_with("vless://") {
        return Ok(trimmed.to_string());
    }
    let link = parse_vless_link(trimmed).map_err(BridgeError::Invalid)?;
    validate_supported(trimmed, &link)?;
    let bridge = bridge().await?;
    let user = bridge.route_for(trimmed, link)?;
    Ok(format!(
        "socks5h://{user}:{}@127.0.0.1:{}",
        bridge.token, bridge.port
    ))
}

/// 承载范围之外的选项显式拒绝(不静默降级)。
fn validate_supported(raw: &str, link: &VlessLink) -> Result<(), BridgeError> {
    if let Some(flow) = link.flow.as_deref().filter(|f| !f.is_empty()) {
        // 只承载 `xtls-rprx-vision`(含 `-udp443` 变体,线上按 16 字节 flow 发送);
        // 其他 flow 显式拒绝。Xray 服务端要求 Vision 外层为 TLS1.3 / REALITY 直连
        // (RAW/TCP),WS 等组合不支持。
        if flow != "xtls-rprx-vision" && flow != "xtls-rprx-vision-udp443" {
            return Err(BridgeError::Unsupported("flow"));
        }
        if !matches!(link.security, Security::Tls | Security::Reality)
            || link.transport != Transport::Raw
        {
            return Err(BridgeError::Unsupported("flow"));
        }
    }
    if link.security == Security::Reality {
        if !reality::ENABLED {
            return Err(BridgeError::Unsupported("security=reality"));
        }
        if crate::router::vless_reality::link_uses_pqv(raw) {
            // pqv(ML-DSA-65 附加校验)未承载:显式拒绝而非静默忽略。
            return Err(BridgeError::Unsupported("reality pqv"));
        }
    }
    Ok(())
}

async fn bridge() -> Result<&'static Arc<Bridge>, BridgeError> {
    BRIDGE
        .get_or_try_init(|| async {
            let listener = TcpListener::bind("127.0.0.1:0")
                .await
                .map_err(|e| BridgeError::Io(e.to_string()))?;
            let port = listener
                .local_addr()
                .map_err(|e| BridgeError::Io(e.to_string()))?
                .port();
            let bridge = Arc::new(Bridge {
                port,
                token: random_token(),
                routes: parking_lot::Mutex::new(Routes::default()),
                next: AtomicU64::new(1),
                permits: Arc::new(Semaphore::new(MAX_TUNNELS)),
            });
            let accept_bridge = Arc::clone(&bridge);
            tokio::spawn(async move {
                accept_loop(listener, accept_bridge).await;
            });
            tracing::info!(port, "vless loopback SOCKS5 bridge started");
            Ok(bridge)
        })
        .await
}

impl Bridge {
    fn route_for(&self, link_key: &str, parsed: VlessLink) -> Result<String, BridgeError> {
        let mut routes = self.routes.lock();
        if let Some(user) = routes.by_link.get(link_key) {
            return Ok(user.clone());
        }
        if routes.by_user.len() >= MAX_ROUTES {
            return Err(BridgeError::Capacity);
        }
        let user = format!("v{}", self.next.fetch_add(1, Ordering::Relaxed));
        routes.by_user.insert(user.clone(), Route { parsed });
        routes.by_link.insert(link_key.to_string(), user.clone());
        Ok(user)
    }
}

fn random_token() -> String {
    use rand::RngCore;
    let mut bytes = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

async fn accept_loop(listener: TcpListener, bridge: Arc<Bridge>) {
    loop {
        let (sock, _) = match listener.accept().await {
            Ok(v) => v,
            Err(e) => {
                tracing::warn!(error = %e, "vless bridge accept failed");
                tokio::time::sleep(Duration::from_millis(50)).await;
                continue;
            }
        };
        let bridge = Arc::clone(&bridge);
        tokio::spawn(async move {
            let _ = sock.set_nodelay(true);
            // 握手阶段有超时;隧道本身不设总超时(长连接/流式由上层空闲超时管)。
            match tokio::time::timeout(HANDSHAKE_TIMEOUT, handle_socks(sock, bridge)).await {
                Ok(Ok(())) => {}
                Ok(Err(e)) => tracing::debug!(error = %e, "vless bridge connection ended"),
                Err(_) => {}
            }
        });
    }
}

async fn handle_socks(mut sock: TcpStream, bridge: Arc<Bridge>) -> std::io::Result<()> {
    // ── SOCKS5 握手:仅用户名/口令(0x02)──
    let mut head = [0u8; 2];
    sock.read_exact(&mut head).await?;
    if head[0] != 5 {
        return Ok(());
    }
    let mut methods = vec![0u8; head[1] as usize];
    sock.read_exact(&mut methods).await?;
    if !methods.contains(&0x02) {
        sock.write_all(&[5, 0xFF]).await?;
        return Ok(());
    }
    sock.write_all(&[5, 0x02]).await?;

    let mut auth_head = [0u8; 2];
    sock.read_exact(&mut auth_head).await?;
    if auth_head[0] != 1 {
        return Ok(());
    }
    let mut user = vec![0u8; auth_head[1] as usize];
    sock.read_exact(&mut user).await?;
    let mut plen = [0u8; 1];
    sock.read_exact(&mut plen).await?;
    let mut pass = vec![0u8; plen[0] as usize];
    sock.read_exact(&mut pass).await?;
    let user = String::from_utf8_lossy(&user).into_owned();
    let authorized = constant_time_eq(&pass, bridge.token.as_bytes());
    let route = if authorized {
        bridge.routes.lock().by_user.get(&user).cloned()
    } else {
        None
    };
    let Some(route) = route else {
        sock.write_all(&[1, 1]).await?;
        return Ok(());
    };
    sock.write_all(&[1, 0]).await?;

    // ── CONNECT 请求 ──
    let mut req = [0u8; 4];
    sock.read_exact(&mut req).await?;
    if req[0] != 5 {
        return Ok(());
    }
    let fail = |code: u8| [5u8, code, 0, 1, 0, 0, 0, 0, 0, 0];
    if req[1] != 1 {
        // 仅 TCP CONNECT(BIND/UDP ASSOCIATE 不支持)
        sock.write_all(&fail(7)).await?;
        return Ok(());
    }
    let (target, target_port) = match read_socks_address(&mut sock, req[3]).await? {
        Some(v) => v,
        None => {
            sock.write_all(&fail(8)).await?;
            return Ok(());
        }
    };
    let Ok(permit) = Arc::clone(&bridge.permits).try_acquire_owned() else {
        sock.write_all(&fail(1)).await?;
        return Ok(());
    };

    let mut tunnel = match open_tunnel(&route.parsed, &target, target_port).await {
        Ok(t) => t,
        Err(e) => {
            tracing::warn!(error = %e, "vless tunnel open failed");
            sock.write_all(&fail(1)).await?;
            return Ok(());
        }
    };
    sock.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
    let _ = tokio::io::copy_bidirectional(&mut sock, &mut tunnel).await;
    drop(permit);
    Ok(())
}

async fn read_socks_address(
    sock: &mut TcpStream,
    atyp: u8,
) -> std::io::Result<Option<(Address, u16)>> {
    let addr = match atyp {
        1 => {
            let mut o = [0u8; 4];
            sock.read_exact(&mut o).await?;
            Address::Ipv4(std::net::Ipv4Addr::from(o))
        }
        3 => {
            let mut len = [0u8; 1];
            sock.read_exact(&mut len).await?;
            let mut host = vec![0u8; len[0] as usize];
            sock.read_exact(&mut host).await?;
            match Address::parse(&String::from_utf8_lossy(&host)) {
                Ok(a) => a,
                Err(_) => return Ok(None),
            }
        }
        4 => {
            let mut o = [0u8; 16];
            sock.read_exact(&mut o).await?;
            Address::Ipv6(std::net::Ipv6Addr::from(o))
        }
        _ => return Ok(None),
    };
    let mut p = [0u8; 2];
    sock.read_exact(&mut p).await?;
    Ok(Some((addr, u16::from_be_bytes(p))))
}

fn host_string(addr: &Address) -> String {
    match addr {
        Address::Ipv4(v) => v.to_string(),
        Address::Ipv6(v) => v.to_string(),
        Address::Domain(d) => d.clone(),
    }
}

fn io_err(e: impl std::fmt::Display) -> std::io::Error {
    std::io::Error::other(e.to_string())
}

async fn open_tunnel(
    link: &VlessLink,
    target: &Address,
    target_port: u16,
) -> Result<BoxStream, BridgeError> {
    let host = host_string(&link.host);
    let tcp = tokio::time::timeout(
        CONNECT_TIMEOUT,
        TcpStream::connect((host.as_str(), link.port)),
    )
    .await
    .map_err(|_| BridgeError::Io("connect timeout".into()))?
    .map_err(|e| BridgeError::Io(e.to_string()))?;
    let _ = tcp.set_nodelay(true);
    let flow = effective_flow(link);
    let header = encode_request_header(&link.id, flow, COMMAND_TCP, target, target_port);
    if flow.is_some() {
        // Vision 路径:transport 已校验为 RAW,security 为 TLS1.3 / REALITY。
        let (rd, wr) = tcp.into_split();
        let bounded = super::vless_vision::BoundedIo::new(rd, wr);
        let tls = match link.security {
            Security::Tls => tls_connect_vision(bounded, link).await?,
            Security::Reality => crate::router::vless_reality::connect_io(bounded, link).await?,
            Security::None => return Err(BridgeError::Unsupported("flow")),
        };
        let mut io = VisionIo::new(tls);
        io.write_all(&header)
            .await
            .map_err(|e| BridgeError::Io(e.to_string()))?;
        io.flush()
            .await
            .map_err(|e| BridgeError::Io(e.to_string()))?;
        return Ok(Box::new(VlessStream {
            inner: TunnelInner::Vision(io),
            header_done: false,
            buf: Vec::new(),
            pos: 0,
            vision: Some(Vision::new(link.id)),
            wq: Vec::new(),
            wq_pos: 0,
            obuf: Vec::new(),
            obuf_pos: 0,
        }));
    }
    let mut stream: BoxStream = Box::new(tcp);
    match link.security {
        Security::None => {}
        Security::Tls => stream = tls_connect(stream, link).await?,
        Security::Reality => stream = reality::connect(stream, link).await?,
    }
    if link.transport == Transport::WebSocket {
        stream = ws_connect(stream, link).await?;
    }
    stream
        .write_all(&header)
        .await
        .map_err(|e| BridgeError::Io(e.to_string()))?;
    stream
        .flush()
        .await
        .map_err(|e| BridgeError::Io(e.to_string()))?;
    Ok(Box::new(VlessStream {
        inner: TunnelInner::Plain(stream),
        header_done: false,
        buf: Vec::new(),
        pos: 0,
        vision: None,
        wq: Vec::new(),
        wq_pos: 0,
        obuf: Vec::new(),
        obuf_pos: 0,
    }))
}

/// IPv4/IPv6 字面量 host 直接作为字面量;其余按域名透传。
/// 请求头 flow 归一:Xray 把 `xtls-rprx-vision-udp443` 按 16 字节前缀发送。
fn effective_flow(link: &VlessLink) -> Option<&str> {
    link.flow.as_deref().map(|f| {
        if f == "xtls-rprx-vision-udp443" {
            "xtls-rprx-vision"
        } else {
            f
        }
    })
}

// ─── TLS(标准 TLS;`allowInsecure=1` 关校验)────────────────────────────────

fn tls_config(insecure: bool) -> Result<Arc<rustls::ClientConfig>, BridgeError> {
    static VERIFIED: OnceLock<Arc<rustls::ClientConfig>> = OnceLock::new();
    static INSECURE: OnceLock<Arc<rustls::ClientConfig>> = OnceLock::new();
    let cache = if insecure { &INSECURE } else { &VERIFIED };
    if let Some(cfg) = cache.get() {
        return Ok(Arc::clone(cfg));
    }
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let cfg = if insecure {
        rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|e| BridgeError::Io(e.to_string()))?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(NoVerify))
            .with_no_client_auth()
    } else {
        let mut roots = rustls::RootCertStore::empty();
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|e| BridgeError::Io(e.to_string()))?
            .with_root_certificates(roots)
            .with_no_client_auth()
    };
    let cfg = Arc::new(cfg);
    let _ = cache.set(Arc::clone(&cfg));
    Ok(cfg)
}

#[derive(Debug)]
struct NoVerify;

impl rustls::client::danger::ServerCertVerifier for NoVerify {
    fn verify_server_cert(
        &self,
        _end_entity: &rustls::pki_types::CertificateDer<'_>,
        _intermediates: &[rustls::pki_types::CertificateDer<'_>],
        _server_name: &rustls::pki_types::ServerName<'_>,
        _ocsp_response: &[u8],
        _now: rustls::pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        Ok(rustls::client::danger::ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &rustls::pki_types::CertificateDer<'_>,
        _dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _message: &[u8],
        _cert: &rustls::pki_types::CertificateDer<'_>,
        _dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        rustls::crypto::ring::default_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

fn tls_server_name(
    link: &VlessLink,
) -> Result<rustls::pki_types::ServerName<'static>, BridgeError> {
    let sni = link
        .sni
        .clone()
        .or_else(|| link.ws_host.clone())
        .unwrap_or_else(|| host_string(&link.host));
    rustls::pki_types::ServerName::try_from(sni)
        .map_err(|_| BridgeError::Invalid(LinkError::Invalid("sni")))
}

async fn tls_connect(stream: BoxStream, link: &VlessLink) -> Result<BoxStream, BridgeError> {
    let server_name = tls_server_name(link)?;
    let connector = tokio_rustls::TlsConnector::from(tls_config(link.allow_insecure)?);
    let tls = connector
        .connect(server_name, stream)
        .await
        .map_err(|e| BridgeError::Io(format!("tls handshake: {e}")))?;
    Ok(Box::new(tls))
}

/// Vision 外层 TLS:必须协商到 TLS1.3(Xray 服务端拒绝更低版本)。
async fn tls_connect_vision(
    bounded: super::vless_vision::BoundedIo,
    link: &VlessLink,
) -> Result<tokio_rustls::client::TlsStream<super::vless_vision::BoundedIo>, BridgeError> {
    let server_name = tls_server_name(link)?;
    let connector = tokio_rustls::TlsConnector::from(tls_config(link.allow_insecure)?);
    let tls = connector
        .connect(server_name, bounded)
        .await
        .map_err(|e| BridgeError::Io(format!("tls handshake: {e}")))?;
    if tls.get_ref().1.protocol_version() != Some(rustls::ProtocolVersion::TLSv1_3) {
        return Err(BridgeError::Io("vision requires outer TLS 1.3".into()));
    }
    Ok(tls)
}

// ─── WebSocket(tokio-tungstenite;跑在任意已连接流之上)──────────────────────

async fn ws_connect(stream: BoxStream, link: &VlessLink) -> Result<BoxStream, BridgeError> {
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;
    let host = link
        .ws_host
        .clone()
        .unwrap_or_else(|| host_string(&link.host));
    let path = link.ws_path.clone().unwrap_or_else(|| "/".to_string());
    let uri: tokio_tungstenite::tungstenite::http::Uri = format!("ws://{host}{path}")
        .parse()
        .map_err(|_| BridgeError::Invalid(LinkError::Invalid("path")))?;
    let mut request = uri
        .into_client_request()
        .map_err(|e| BridgeError::Io(format!("ws request: {e}")))?;
    // Host 头 = `host` 参数(SNI/域名前置),缺省回落链路主机。
    if let Some(ws_host) = &link.ws_host {
        if let Ok(value) = tokio_tungstenite::tungstenite::http::HeaderValue::from_str(ws_host) {
            request.headers_mut().insert("Host", value);
        }
    }
    let (ws, _) = tokio_tungstenite::client_async(request, stream)
        .await
        .map_err(|e| BridgeError::Io(format!("ws handshake: {e}")))?;
    Ok(Box::new(WsIo {
        ws,
        read: Vec::new(),
        read_pos: 0,
        write: Vec::new(),
    }))
}

type WsStream = tokio_tungstenite::WebSocketStream<BoxStream>;

struct WsIo {
    ws: WsStream,
    read: Vec<u8>,
    read_pos: usize,
    write: Vec<u8>,
}

impl AsyncRead for WsIo {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        use tokio_tungstenite::tungstenite::Message;
        let this = self.get_mut();
        loop {
            if this.read_pos < this.read.len() {
                let n = (this.read.len() - this.read_pos).min(buf.remaining());
                buf.put_slice(&this.read[this.read_pos..this.read_pos + n]);
                this.read_pos += n;
                if this.read_pos >= this.read.len() {
                    this.read.clear();
                    this.read_pos = 0;
                }
                return Poll::Ready(Ok(()));
            }
            match Pin::new(&mut this.ws).poll_next(cx) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(None) => return Poll::Ready(Ok(())),
                Poll::Ready(Some(Ok(msg))) => match msg {
                    Message::Binary(b) => {
                        this.read = b;
                        this.read_pos = 0;
                    }
                    Message::Text(t) => {
                        this.read = t.into_bytes();
                        this.read_pos = 0;
                    }
                    Message::Ping(_) | Message::Pong(_) | Message::Frame(_) => {}
                    Message::Close(_) => return Poll::Ready(Ok(())),
                },
                Poll::Ready(Some(Err(e))) => return Poll::Ready(Err(io_err(e))),
            }
        }
    }
}

impl AsyncWrite for WsIo {
    fn poll_write(
        self: Pin<&mut Self>,
        _cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        let this = self.get_mut();
        this.write.extend_from_slice(data);
        Poll::Ready(Ok(data.len()))
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        use tokio_tungstenite::tungstenite::Message;
        let this = self.get_mut();
        loop {
            if this.write.is_empty() {
                return match Pin::new(&mut this.ws).poll_flush(cx) {
                    Poll::Pending => Poll::Pending,
                    Poll::Ready(Ok(())) => Poll::Ready(Ok(())),
                    Poll::Ready(Err(e)) => Poll::Ready(Err(io_err(e))),
                };
            }
            match Pin::new(&mut this.ws).poll_ready(cx) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(Err(e)) => return Poll::Ready(Err(io_err(e))),
                Poll::Ready(Ok(())) => {
                    let payload = std::mem::take(&mut this.write);
                    if let Err(e) = Pin::new(&mut this.ws).start_send(Message::Binary(payload)) {
                        return Poll::Ready(Err(io_err(e)));
                    }
                }
            }
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        let this = self.get_mut();
        match Pin::new(&mut *this).poll_flush(cx) {
            Poll::Pending => return Poll::Pending,
            Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
            Poll::Ready(Ok(())) => {}
        }
        match Pin::new(&mut this.ws).poll_close(cx) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(Ok(())) => Poll::Ready(Ok(())),
            Poll::Ready(Err(e)) => Poll::Ready(Err(io_err(e))),
        }
    }
}

// ─── VLESS 响应头剥离:首个读之前消费 `[version, addons_len, addons…]` ──────

struct VlessStream {
    inner: TunnelInner,
    header_done: bool,
    buf: Vec<u8>,
    pos: usize,
    vision: Option<Vision>,
    /// Vision 上行待写队列(编码后的帧或裸字节)
    wq: Vec<u8>,
    wq_pos: usize,
    /// Vision 下行已解包、待交付的字节
    obuf: Vec<u8>,
    obuf_pos: usize,
}

impl VlessStream {
    /// 从内层读一块数据追加到 buf;EOF 返回 Ok(false)。
    fn poll_fill(&mut self, cx: &mut Context<'_>) -> Poll<std::io::Result<bool>> {
        if self.pos > 0 {
            self.buf.drain(..self.pos);
            self.pos = 0;
        }
        let mut tmp = [0u8; 8192];
        let mut rb = ReadBuf::new(&mut tmp);
        match self.inner.poll_read(cx, &mut rb) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(Err(e)) => Poll::Ready(Err(e)),
            Poll::Ready(Ok(())) => {
                let n = rb.filled().len();
                if n == 0 {
                    Poll::Ready(Ok(false))
                } else {
                    self.buf.extend_from_slice(rb.filled());
                    Poll::Ready(Ok(true))
                }
            }
        }
    }

    fn poll_drain_wq(&mut self, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        while self.wq_pos < self.wq.len() {
            match self.inner.poll_write(cx, &self.wq[self.wq_pos..]) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                Poll::Ready(Ok(0)) => {
                    return Poll::Ready(Err(io_err("vless write zero")));
                }
                Poll::Ready(Ok(n)) => self.wq_pos += n,
            }
        }
        self.wq.clear();
        self.wq_pos = 0;
        Poll::Ready(Ok(()))
    }

    /// 排水 + 冲刷;若队列里最后带 Direct 帧,外层 TLS 冲完后切裸 TCP。
    fn poll_flush_vision(&mut self, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        match self.poll_drain_wq(cx) {
            Poll::Pending => return Poll::Pending,
            Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
            Poll::Ready(Ok(())) => {}
        }
        match self.inner.poll_flush(cx) {
            Poll::Pending => return Poll::Pending,
            Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
            Poll::Ready(Ok(())) => {}
        }
        let switch = self
            .vision
            .as_ref()
            .is_some_and(|v| v.switch_write_after_flush && !v.write_direct);
        if switch {
            if let TunnelInner::Vision(io) = &mut self.inner {
                if let Err(e) = io.switch_write_raw() {
                    return Poll::Ready(Err(io_err(e)));
                }
            }
            if let Some(v) = self.vision.as_mut() {
                v.write_direct = true;
                v.switch_write_after_flush = false;
            }
        }
        Poll::Ready(Ok(()))
    }
}

impl AsyncRead for VlessStream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let this = self.get_mut();
        loop {
            // ── VLESS 响应头 ──
            if !this.header_done {
                let start = this.pos.min(this.buf.len());
                match decode_response_header(&this.buf[start..]) {
                    Ok(Some((_, consumed))) => {
                        this.pos = start + consumed;
                        this.header_done = true;
                        if this.pos >= this.buf.len() {
                            this.buf.clear();
                            this.pos = 0;
                        }
                        continue;
                    }
                    Ok(None) => {}
                    Err(e) => return Poll::Ready(Err(io_err(e))),
                }
                match this.poll_fill(cx) {
                    Poll::Pending => return Poll::Pending,
                    Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                    Poll::Ready(Ok(true)) => continue,
                    Poll::Ready(Ok(false)) => {
                        return Poll::Ready(Err(io_err("vless stream closed before header")));
                    }
                }
            }
            if this.vision.is_none() {
                if this.pos < this.buf.len() {
                    let n = (this.buf.len() - this.pos).min(buf.remaining());
                    buf.put_slice(&this.buf[this.pos..this.pos + n]);
                    this.pos += n;
                    if this.pos >= this.buf.len() {
                        this.buf.clear();
                        this.pos = 0;
                    }
                    return Poll::Ready(Ok(()));
                }
                return this.inner.poll_read(cx, buf);
            }
            // ── Vision 下行 ──
            loop {
                if this.obuf_pos < this.obuf.len() {
                    let n = (this.obuf.len() - this.obuf_pos).min(buf.remaining());
                    buf.put_slice(&this.obuf[this.obuf_pos..this.obuf_pos + n]);
                    this.obuf_pos += n;
                    if this.obuf_pos >= this.obuf.len() {
                        this.obuf.clear();
                        this.obuf_pos = 0;
                    }
                    return Poll::Ready(Ok(()));
                }
                if this.vision.as_ref().is_some_and(|v| v.read_direct) {
                    return this.inner.poll_read(cx, buf);
                }
                if this.pos < this.buf.len() {
                    let v = this.vision.as_ref().unwrap();
                    if v.initial_pending() && this.buf.len() - this.pos < 21 {
                        // 首个帧前缀(uuid16+头)尚未凑齐:继续等,不误判直通
                        match this.poll_fill(cx) {
                            Poll::Pending => return Poll::Pending,
                            Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                            Poll::Ready(Ok(true)) => continue,
                            Poll::Ready(Ok(false)) => {}
                        }
                    }
                    let chunk: Vec<u8> = this.buf[this.pos..].to_vec();
                    this.buf.clear();
                    this.pos = 0;
                    let mut out = Vec::new();
                    let direct = this.vision.as_mut().unwrap().process_read(&chunk, &mut out);
                    if direct {
                        if let TunnelInner::Vision(io) = &mut this.inner {
                            if let Err(e) = io.switch_read_raw() {
                                return Poll::Ready(Err(io_err(e)));
                            }
                        }
                        if let Some(v) = this.vision.as_mut() {
                            v.read_direct = true;
                        }
                    }
                    if !out.is_empty() {
                        this.obuf = out;
                        this.obuf_pos = 0;
                    }
                    continue;
                }
                match this.poll_fill(cx) {
                    Poll::Pending => return Poll::Pending,
                    Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                    Poll::Ready(Ok(true)) => continue,
                    Poll::Ready(Ok(false)) => return Poll::Ready(Ok(())),
                }
            }
        }
    }
}

impl AsyncWrite for VlessStream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        let this = self.get_mut();
        if this.vision.is_none() {
            return this.inner.poll_write(cx, data);
        }
        let direct = this.vision.as_ref().is_some_and(|v| v.write_direct);
        if direct {
            if this.wq_pos < this.wq.len() {
                match this.poll_drain_wq(cx) {
                    Poll::Pending => return Poll::Pending,
                    Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                    Poll::Ready(Ok(())) => {}
                }
            }
            return this.inner.poll_write(cx, data);
        }
        let pending_switch = this
            .vision
            .as_ref()
            .is_some_and(|v| v.switch_write_after_flush);
        if pending_switch {
            match this.poll_flush_vision(cx) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                Poll::Ready(Ok(())) => {}
            }
            return this.inner.poll_write(cx, data);
        }
        if this.wq.len().saturating_sub(this.wq_pos) > 64 * 1024 {
            match this.poll_drain_wq(cx) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                Poll::Ready(Ok(())) => {}
            }
        }
        let mut switch_after = false;
        if let Some(v) = this.vision.as_mut() {
            v.encode_write(data, &mut this.wq, &mut switch_after);
        }
        if switch_after {
            if let Some(v) = this.vision.as_mut() {
                v.switch_write_after_flush = true;
            }
        }
        let _ = this.poll_drain_wq(cx);
        if switch_after {
            match this.poll_flush_vision(cx) {
                Poll::Pending => {}
                Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                Poll::Ready(Ok(())) => {}
            }
        }
        Poll::Ready(Ok(data.len()))
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        let this = self.get_mut();
        if this.vision.is_some() {
            return this.poll_flush_vision(cx);
        }
        if this.wq_pos < this.wq.len() {
            match this.poll_drain_wq(cx) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                Poll::Ready(Ok(())) => {}
            }
        }
        this.inner.poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        let this = self.get_mut();
        if this.vision.is_some() {
            match this.poll_flush_vision(cx) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                Poll::Ready(Ok(())) => {}
            }
            return this.inner.poll_shutdown(cx);
        }
        if this.wq_pos < this.wq.len() {
            match this.poll_drain_wq(cx) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                Poll::Ready(Ok(())) => {}
            }
        }
        this.inner.poll_shutdown(cx)
    }
}

// ─── REALITY(T4.4;见子模块)────────────────────────────────────────────────

mod reality {
    //! OGANESSON_V1 T4.4:REALITY 客户端(TLS 栈改造;实现在 `vless_reality`)。
    pub(super) const ENABLED: bool = true;

    use super::{BoxStream, BridgeError, VlessLink};

    pub(super) async fn connect(
        stream: BoxStream,
        link: &VlessLink,
    ) -> Result<BoxStream, BridgeError> {
        let tls = crate::router::vless_reality::connect_io(stream, link).await?;
        Ok(Box::new(tls))
    }
}
