//! OGANESSON_V1 T4(要求 1):VLESS 回环 SOCKS5 桥端到端验证。
//!
//! 判据:
//! 1. `vless://` → 本地 `socks5h://` 句柄 → 现有 reqwest 客户端发出 HTTP 请求,
//!    字节确实经 VLESS 请求头 + 上游隧道到达 mock 服务端(RAW / WS / TLS);
//! 2. 不支持(REALITY/flow)与非法链接显式 fail-closed(`proxy_unsupported` /
//!    `proxy_misconfigured`),绝不静默直连。

use hermes_core_primitives::vless::{parse_vless_link, Address};
use hermes_router_gateway::router::vless_bridge;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::task::{Context, Poll};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::{TcpListener, TcpStream};

const UUID: &str = "11111111-2222-3333-4444-555555555555";

/// VLESS 桥的 accept 循环挂在**首个初始化它的 runtime** 上(T4 单进程单 runtime
/// 前提)。`#[tokio::test]` 每用例各建 runtime ⇒ 首个用例结束即销毁监听任务;
/// 本文件统一跑在一个进程级 runtime 上(测试专用,生产是主 runtime)。
fn bridge_rt() -> &'static tokio::runtime::Runtime {
    static RT: std::sync::OnceLock<tokio::runtime::Runtime> = std::sync::OnceLock::new();
    RT.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap()
    })
}

macro_rules! async_test {
    ($name:ident, $body:ident) => {
        #[test]
        fn $name() {
            bridge_rt().block_on($body());
        }
    };
}

/// 解析 VLESS 请求头,返回 (消耗字节数, id, command, 目标地址, 端口)。
fn parse_request(buf: &[u8]) -> Option<(usize, [u8; 16], u8, String, u16)> {
    if buf.len() < 18 || buf[0] != 0 {
        return None;
    }
    let mut id = [0u8; 16];
    id.copy_from_slice(&buf[1..17]);
    let addons = buf[17] as usize;
    let mut o = 18 + addons;
    if buf.len() < o + 4 {
        return None;
    }
    let cmd = buf[o];
    o += 1;
    let port = u16::from_be_bytes([buf[o], buf[o + 1]]);
    o += 2;
    let atyp = buf[o];
    o += 1;
    let addr = match atyp {
        1 => {
            if buf.len() < o + 4 {
                return None;
            }
            let s = format!("{}.{}.{}.{}", buf[o], buf[o + 1], buf[o + 2], buf[o + 3]);
            o += 4;
            s
        }
        2 => {
            if buf.len() < o + 1 {
                return None;
            }
            let len = buf[o] as usize;
            o += 1;
            if buf.len() < o + len {
                return None;
            }
            let s = String::from_utf8_lossy(&buf[o..o + len]).into_owned();
            o += len;
            s
        }
        3 => {
            if buf.len() < o + 16 {
                return None;
            }
            let mut b = [0u8; 16];
            b.copy_from_slice(&buf[o..o + 16]);
            o += 16;
            std::net::Ipv6Addr::from(b).to_string()
        }
        _ => return None,
    };
    Some((o, id, cmd, addr, port))
}

async fn read_until_http_request<S: AsyncReadExt + Unpin>(
    stream: &mut S,
    buf: &mut Vec<u8>,
) -> usize {
    loop {
        let mut tmp = [0u8; 512];
        let n = stream.read(&mut tmp).await.unwrap();
        assert!(n > 0, "peer closed before HTTP request");
        buf.extend_from_slice(&tmp[..n]);
        if let Some((consumed, ..)) = parse_request(buf) {
            if buf[consumed..].windows(4).any(|w| w == b"\r\n\r\n") {
                return consumed;
            }
        }
    }
}

fn expected_id() -> [u8; 16] {
    parse_vless_link(&format!("vless://{UUID}@127.0.0.1:1"))
        .unwrap()
        .id
}

fn socks_client(socks_url: &str) -> reqwest::Client {
    reqwest::Client::builder()
        .proxy(reqwest::Proxy::all(socks_url).unwrap())
        .build()
        .unwrap()
}

const HTTP_OK: &[u8] = b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\nConnection: close\r\n\r\n";

async fn raw_vless_mock() -> (u16, tokio::task::JoinHandle<(Vec<u8>, String)>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = tokio::spawn(async move {
        let (mut sock, _) = listener.accept().await.unwrap();
        let mut buf = Vec::new();
        let consumed = read_until_http_request(&mut sock, &mut buf).await;
        let (_, id, cmd, addr, target_port) = parse_request(&buf).expect("vless request header");
        assert_eq!(id, expected_id());
        assert_eq!(cmd, 1, "CONNECT command");
        assert_eq!(addr, "example.test");
        assert_eq!(target_port, 8080);
        let http = String::from_utf8_lossy(&buf[consumed..]).into_owned();
        assert!(http.starts_with("GET /hello HTTP/1.1"), "{http}");
        // VLESS 响应头(version=0, addons 长度=0) + HTTP 响应
        sock.write_all(&[0, 0]).await.unwrap();
        sock.write_all(HTTP_OK).await.unwrap();
        sock.write_all(b"vl-raw-ok").await.unwrap();
        sock.flush().await.unwrap();
        (id.to_vec(), http)
    });
    (port, handle)
}

async fn body_vless_raw_tunnel_carries_http_through_the_bridge() {
    let (port, mock) = raw_vless_mock().await;
    let link = format!("vless://{UUID}@127.0.0.1:{port}?security=none&type=tcp");
    let socks = vless_bridge::resolve_proxy_url(&link).await.unwrap();
    assert!(socks.starts_with("socks5h://"), "{socks}");
    let client = socks_client(&socks);
    let resp = client
        .get("http://example.test:8080/hello")
        .send()
        .await
        .expect("request must traverse the vless tunnel");
    assert_eq!(resp.status(), 200);
    assert_eq!(resp.text().await.unwrap(), "vl-raw-ok");
    let (id, http) = mock.await.unwrap();
    assert_eq!(id, expected_id().to_vec());
    assert!(http.starts_with("GET /hello"));
}

async fn body_vless_websocket_tunnel_carries_http() {
    use futures::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message;

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let mock = tokio::spawn(async move {
        let (sock, _) = listener.accept().await.unwrap();
        let mut ws = tokio_tungstenite::accept_async(sock).await.unwrap();
        let mut acc = Vec::new();
        loop {
            let msg = ws.next().await.unwrap().unwrap();
            if let Message::Binary(b) = msg {
                acc.extend_from_slice(&b);
            }
            if let Some((consumed, id, cmd, addr, target_port)) = parse_request(&acc) {
                assert_eq!(id, expected_id());
                assert_eq!(cmd, 1);
                assert_eq!(addr, "example.test");
                assert_eq!(target_port, 8080);
                if acc[consumed..].windows(4).any(|w| w == b"\r\n\r\n") {
                    let http = String::from_utf8_lossy(&acc[consumed..]).into_owned();
                    assert!(http.starts_with("GET /x HTTP/1.1"), "{http}");
                    break;
                }
            }
        }
        ws.send(Message::Binary(vec![0, 0])).await.unwrap();
        let mut resp =
            b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\nConnection: close\r\n\r\n".to_vec();
        resp.extend_from_slice(b"vl-ws-ok!");
        ws.send(Message::Binary(resp)).await.unwrap();
        ws.flush().await.unwrap();
        // 让客户端读完再收尾(避免过早关闭丢帧)
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    });
    let link = format!(
        "vless://{UUID}@127.0.0.1:{port}?security=none&type=ws&path=%2Fws-test&host=example.test"
    );
    let socks = vless_bridge::resolve_proxy_url(&link).await.unwrap();
    let client = socks_client(&socks);
    let resp = client
        .get("http://example.test:8080/x")
        .send()
        .await
        .expect("request must traverse the vless ws tunnel");
    assert_eq!(resp.status(), 200);
    assert_eq!(resp.text().await.unwrap(), "vl-ws-ok!");
    mock.await.unwrap();
}

async fn body_vless_tls_tunnel_with_allow_insecure() {
    let der = {
        let cert = rcgen::generate_simple_self_signed(vec!["example.test".to_string()]).unwrap();
        (
            rustls::pki_types::CertificateDer::from(cert.cert.der().to_vec()),
            rustls::pki_types::PrivateKeyDer::Pkcs8(rustls::pki_types::PrivatePkcs8KeyDer::from(
                cert.key_pair.serialize_der(),
            )),
        )
    };
    let server_cfg = rustls::ServerConfig::builder_with_provider(std::sync::Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_no_client_auth()
    .with_single_cert(vec![der.0], der.1)
    .unwrap();
    let acceptor = tokio_rustls::TlsAcceptor::from(std::sync::Arc::new(server_cfg));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let mock = tokio::spawn(async move {
        let (sock, _) = listener.accept().await.unwrap();
        let mut tls = acceptor.accept(sock).await.unwrap();
        let mut buf = Vec::new();
        let consumed = read_until_http_request(&mut tls, &mut buf).await;
        let (_, id, ..) = parse_request(&buf).unwrap();
        assert_eq!(id, expected_id());
        assert!(String::from_utf8_lossy(&buf[consumed..]).starts_with("GET /tls HTTP/1.1"));
        tls.write_all(&[0, 0]).await.unwrap();
        tls.write_all(HTTP_OK).await.unwrap();
        tls.write_all(b"vl-tls-ok").await.unwrap();
        tls.flush().await.unwrap();
    });
    let link = format!(
        "vless://{UUID}@127.0.0.1:{port}?security=tls&sni=example.test&allowInsecure=1&type=tcp"
    );
    let socks = vless_bridge::resolve_proxy_url(&link).await.unwrap();
    let client = socks_client(&socks);
    let resp = client
        .get("http://example.test:8080/tls")
        .send()
        .await
        .expect("request must traverse the vless tls tunnel");
    assert_eq!(resp.status(), 200);
    assert_eq!(resp.text().await.unwrap(), "vl-tls-ok");
    mock.await.unwrap();
}

async fn body_unsupported_and_invalid_links_fail_closed() {
    // 未知 flow / Vision 与 WS 或不加密组合 / pqv:显式报错,绝不静默降级
    let flow_non_tls = format!("vless://{UUID}@127.0.0.1:443?flow=xtls-rprx-vision&security=none");
    let err = vless_bridge::resolve_proxy_url(&flow_non_tls)
        .await
        .unwrap_err();
    assert_eq!(err.code(), "proxy_unsupported", "{err:?}");
    let flow_ws =
        format!("vless://{UUID}@127.0.0.1:443?flow=xtls-rprx-vision&security=tls&type=ws");
    let err = vless_bridge::resolve_proxy_url(&flow_ws).await.unwrap_err();
    assert_eq!(err.code(), "proxy_unsupported", "{err:?}");
    let unknown_flow = format!("vless://{UUID}@127.0.0.1:443?flow=xtls-rprx-direct&security=tls");
    let err = vless_bridge::resolve_proxy_url(&unknown_flow)
        .await
        .unwrap_err();
    assert_eq!(err.code(), "proxy_unsupported", "{err:?}");
    let pbk = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
    let pqv =
        format!("vless://{UUID}@127.0.0.1:443?security=reality&sni=example.test&pbk={pbk}&pqv=abc");
    let err = vless_bridge::resolve_proxy_url(&pqv).await.unwrap_err();
    assert_eq!(err.code(), "proxy_unsupported", "{err:?}");
    // REALITY + Vision 属承载范围:链接可解析并注册(真正建连由 T4.4 单测覆盖)
    let vision =
        format!("vless://{UUID}@127.0.0.1:443?security=tls&sni=example.test&flow=xtls-rprx-vision");
    let socks = vless_bridge::resolve_proxy_url(&vision).await.unwrap();
    assert!(socks.starts_with("socks5h://"), "{socks}");
    // 非法链接:proxy_misconfigured
    let err = vless_bridge::resolve_proxy_url("vless://not-a-uuid@127.0.0.1:443")
        .await
        .unwrap_err();
    assert_eq!(err.code(), "proxy_misconfigured", "{err:?}");
    // 非 vless 原样返回(普通代理路径零变化)
    assert_eq!(
        vless_bridge::resolve_proxy_url("socks5://127.0.0.1:1080")
            .await
            .unwrap(),
        "socks5://127.0.0.1:1080"
    );
    let _ = Address::Ipv4;
}

async_test!(
    vless_raw_tunnel_carries_http_through_the_bridge,
    body_vless_raw_tunnel_carries_http_through_the_bridge
);
async_test!(
    vless_websocket_tunnel_carries_http,
    body_vless_websocket_tunnel_carries_http
);
async_test!(
    vless_tls_tunnel_with_allow_insecure,
    body_vless_tls_tunnel_with_allow_insecure
);
async_test!(
    unsupported_and_invalid_links_fail_closed,
    body_unsupported_and_invalid_links_fail_closed
);

// ─── T4.4 Vision(xtls-rprx-vision)───────────────────────────────────────────

fn tls_acceptor() -> tokio_rustls::TlsAcceptor {
    let cert = rcgen::generate_simple_self_signed(vec!["example.test".to_string()]).unwrap();
    let cert_der = rustls::pki_types::CertificateDer::from(cert.cert.der().to_vec());
    let key_der = rustls::pki_types::PrivateKeyDer::Pkcs8(
        rustls::pki_types::PrivatePkcs8KeyDer::from(cert.key_pair.serialize_der()),
    );
    let cfg = rustls::ServerConfig::builder_with_provider(std::sync::Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_no_client_auth()
    .with_single_cert(vec![cert_der], key_der)
    .unwrap();
    tokio_rustls::TlsAcceptor::from(std::sync::Arc::new(cfg))
}

/// 读 VLESS 请求头,返回 (flow, uuid)。
async fn read_vless_request<S: AsyncReadExt + Unpin>(sock: &mut S) -> (String, [u8; 16]) {
    let mut head = [0u8; 18];
    sock.read_exact(&mut head).await.unwrap();
    assert_eq!(head[0], 0);
    let mut id = [0u8; 16];
    id.copy_from_slice(&head[1..17]);
    let addons_len = head[17] as usize;
    let mut flow = String::new();
    if addons_len > 0 {
        let mut addons = vec![0u8; addons_len];
        sock.read_exact(&mut addons).await.unwrap();
        if addons.len() >= 2 && addons[0] == 0x0a {
            let l = addons[1] as usize;
            flow = String::from_utf8_lossy(&addons[2..2 + l]).into_owned();
        }
    }
    let mut fixed = [0u8; 4];
    sock.read_exact(&mut fixed).await.unwrap();
    assert_eq!(fixed[0], 1, "CONNECT");
    match fixed[3] {
        1 => {
            let mut b = [0u8; 4];
            sock.read_exact(&mut b).await.unwrap();
        }
        2 => {
            let mut l = [0u8; 1];
            sock.read_exact(&mut l).await.unwrap();
            let mut b = vec![0u8; l[0] as usize];
            sock.read_exact(&mut b).await.unwrap();
        }
        3 => {
            let mut b = [0u8; 16];
            sock.read_exact(&mut b).await.unwrap();
        }
        other => panic!("unexpected atyp {other}"),
    }
    (flow, id)
}

/// 服务端视角的 Vision 解帧:首帧校验 uuid16,其余帧头 5 字节 + 内容 + 填充。
struct SrvFrames {
    first: bool,
    uuid: [u8; 16],
}

impl SrvFrames {
    fn new(uuid: [u8; 16]) -> Self {
        Self { first: true, uuid }
    }

    async fn next<S: AsyncReadExt + Unpin>(&mut self, sock: &mut S) -> (u8, Vec<u8>) {
        if self.first {
            let mut u = [0u8; 16];
            sock.read_exact(&mut u).await.unwrap();
            assert_eq!(u, self.uuid, "first frame must carry uuid");
            self.first = false;
        }
        let mut h = [0u8; 5];
        sock.read_exact(&mut h).await.unwrap();
        let cmd = h[0];
        let clen = u16::from_be_bytes([h[1], h[2]]) as usize;
        let plen = u16::from_be_bytes([h[3], h[4]]) as usize;
        let mut content = vec![0u8; clen];
        sock.read_exact(&mut content).await.unwrap();
        if plen > 0 {
            let mut pad = vec![0u8; plen];
            sock.read_exact(&mut pad).await.unwrap();
        }
        (cmd, content)
    }
}

fn srv_frame(out: &mut Vec<u8>, uuid: Option<&[u8; 16]>, cmd: u8, content: &[u8], padding: usize) {
    if let Some(u) = uuid {
        out.extend_from_slice(u);
    }
    out.push(cmd);
    out.extend_from_slice(&(content.len() as u16).to_be_bytes());
    out.extend_from_slice(&(padding as u16).to_be_bytes());
    out.extend_from_slice(content);
    out.resize(out.len() + padding, 0);
}

async fn body_vless_vision_plain_http_over_tls() {
    let acceptor = tls_acceptor();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let mock = tokio::spawn(async move {
        let (sock, _) = listener.accept().await.unwrap();
        let mut tls = acceptor.accept(sock).await.unwrap();
        let (flow, id) = read_vless_request(&mut tls).await;
        assert_eq!(flow, "xtls-rprx-vision");
        tls.write_all(&[0, 0]).await.unwrap();
        tls.flush().await.unwrap();
        let mut frames = SrvFrames::new(id);
        let mut seen = Vec::new();
        loop {
            let (cmd, content) = frames.next(&mut tls).await;
            assert_ne!(cmd, 2, "plain HTTP must not splice");
            seen.extend_from_slice(&content);
            if seen.windows(4).any(|w| w == b"\r\n\r\n") || cmd == 1 {
                break;
            }
        }
        let req = String::from_utf8_lossy(&seen);
        assert!(req.starts_with("GET /vision HTTP/1.1"), "{req}");
        let mut out = Vec::new();
        srv_frame(
            &mut out,
            Some(&id),
            0,
            b"HTTP/1.1 200 OK\r\nContent-Length: 11\r\nConnection: close\r\n\r\n",
            13,
        );
        srv_frame(&mut out, None, 1, b"vision-ok!!", 5);
        tls.write_all(&out).await.unwrap();
        tls.flush().await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    });
    let link = format!(
        "vless://{UUID}@127.0.0.1:{port}?security=tls&sni=example.test&allowInsecure=1&flow=xtls-rprx-vision&type=tcp"
    );
    let socks = vless_bridge::resolve_proxy_url(&link).await.unwrap();
    let client = socks_client(&socks);
    let resp = client
        .get("http://example.test:8080/vision")
        .send()
        .await
        .expect("request must traverse vision tunnel");
    assert_eq!(resp.status(), 200);
    assert_eq!(resp.text().await.unwrap(), "vision-ok!!");
    mock.await.unwrap();
}

/// 测试侧记录边界包装(与服务端 BoundedIo 同义):splice 切换前不越过外层 TLS 记录。
struct TestBounded {
    rd: Option<OwnedReadHalf>,
    wr: Option<OwnedWriteHalf>,
    hdr: [u8; 5],
    hdr_fill: usize,
    hdr_pos: usize,
    body: usize,
    need_header: bool,
}

impl AsyncRead for TestBounded {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let this = self.get_mut();
        let started = buf.filled().len();
        loop {
            if buf.remaining() == 0 {
                return Poll::Ready(Ok(()));
            }
            if this.need_header {
                while this.hdr_fill < 5 {
                    let mut rb = ReadBuf::new(&mut this.hdr[this.hdr_fill..]);
                    let rd = this.rd.as_mut().unwrap();
                    match Pin::new(rd).poll_read(cx, &mut rb) {
                        Poll::Pending => {
                            return if buf.filled().len() > started {
                                Poll::Ready(Ok(()))
                            } else {
                                Poll::Pending
                            };
                        }
                        Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                        Poll::Ready(Ok(())) => {
                            let n = rb.filled().len();
                            if n == 0 {
                                return Poll::Ready(Ok(()));
                            }
                            this.hdr_fill += n;
                        }
                    }
                }
                let len = u16::from_be_bytes([this.hdr[3], this.hdr[4]]) as usize;
                this.hdr_fill = 0;
                this.hdr_pos = 0;
                this.body = len;
                this.need_header = false;
            }
            if this.hdr_pos < 5 {
                let n = (5 - this.hdr_pos).min(buf.remaining());
                buf.put_slice(&this.hdr[this.hdr_pos..this.hdr_pos + n]);
                this.hdr_pos += n;
                if this.hdr_pos == 5 && this.body == 0 {
                    this.need_header = true;
                }
                if buf.remaining() == 0 {
                    return Poll::Ready(Ok(()));
                }
                continue;
            }
            if this.body > 0 {
                let cap = this.body.min(buf.remaining()).min(8192);
                let mut tmp = [0u8; 8192];
                let mut rb = ReadBuf::new(&mut tmp[..cap]);
                let rd = this.rd.as_mut().unwrap();
                match Pin::new(rd).poll_read(cx, &mut rb) {
                    Poll::Pending => {
                        return if buf.filled().len() > started {
                            Poll::Ready(Ok(()))
                        } else {
                            Poll::Pending
                        };
                    }
                    Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                    Poll::Ready(Ok(())) => {
                        let n = rb.filled().len();
                        if n == 0 {
                            return Poll::Ready(Ok(()));
                        }
                        buf.put_slice(&tmp[..n]);
                        this.body -= n;
                        if this.body == 0 {
                            this.need_header = true;
                        }
                        return Poll::Ready(Ok(()));
                    }
                }
            }
            this.need_header = true;
            continue;
        }
    }
}

impl AsyncWrite for TestBounded {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        let this = self.get_mut();
        match this.wr.as_mut() {
            Some(wr) => Pin::new(wr).poll_write(cx, data),
            None => Poll::Ready(Err(std::io::Error::other("write half taken"))),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        let this = self.get_mut();
        match this.wr.as_mut() {
            Some(wr) => Pin::new(wr).poll_flush(cx),
            None => Poll::Ready(Err(std::io::Error::other("write half taken"))),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        let this = self.get_mut();
        match this.wr.as_mut() {
            Some(wr) => Pin::new(wr).poll_shutdown(cx),
            None => Poll::Ready(Ok(())),
        }
    }
}

fn fake_client_hello() -> Vec<u8> {
    let mut b = vec![0u8; 40];
    b[0] = 0x16;
    b[1] = 0x03;
    b[2] = 0x01;
    b[3] = 0x00;
    b[4] = 0x23;
    b[5] = 0x01; // ClientHello
    b[6] = 0x00;
    b[7] = 0x00;
    b[8] = 0x1f;
    b
}

/// 内层 TLS1.3 ServerHello(带 supported_versions 与 0x1301 套件),触发 EnableXtls。
fn fake_server_hello() -> Vec<u8> {
    let mut b = vec![0u8; 90];
    b[0] = 0x16;
    b[1] = 0x03;
    b[2] = 0x03;
    b[3] = 0x00;
    b[4] = 0x55;
    b[5] = 0x02;
    b[6] = 0x00;
    b[7] = 0x00;
    b[8] = 0x51;
    b[9] = 0x03;
    b[10] = 0x03;
    b[43] = 0; // session_id length
    b[44] = 0x13;
    b[45] = 0x01;
    b[60..66].copy_from_slice(&[0x00, 0x2b, 0x00, 0x02, 0x03, 0x04]);
    b
}

fn tls_app_record(payload: &[u8]) -> Vec<u8> {
    let mut v = vec![0x17, 0x03, 0x03, 0x00, payload.len() as u8];
    v.extend_from_slice(payload);
    v
}

async fn socks5_connect(socks_url: &str, host: &str, port: u16) -> TcpStream {
    let rest = socks_url.strip_prefix("socks5h://").unwrap();
    let (userinfo, addr) = rest.split_once('@').unwrap();
    let (user, pass) = userinfo.split_once(':').unwrap();
    let (ip, p) = addr.rsplit_once(':').unwrap();
    let mut sock = TcpStream::connect((ip, p.parse::<u16>().unwrap()))
        .await
        .unwrap();
    sock.write_all(&[5, 1, 2]).await.unwrap();
    let mut m = [0u8; 2];
    sock.read_exact(&mut m).await.unwrap();
    assert_eq!(m, [5, 2]);
    let mut auth = vec![1u8, user.len() as u8];
    auth.extend_from_slice(user.as_bytes());
    auth.push(pass.len() as u8);
    auth.extend_from_slice(pass.as_bytes());
    sock.write_all(&auth).await.unwrap();
    let mut ar = [0u8; 2];
    sock.read_exact(&mut ar).await.unwrap();
    assert_eq!(ar, [1, 0]);
    let mut req = vec![5u8, 1, 0, 3, host.len() as u8];
    req.extend_from_slice(host.as_bytes());
    req.extend_from_slice(&port.to_be_bytes());
    sock.write_all(&req).await.unwrap();
    let mut rep = [0u8; 10];
    sock.read_exact(&mut rep).await.unwrap();
    assert_eq!(rep[1], 0, "socks connect failed");
    sock
}

async fn body_vless_vision_tls13_splice_direct() {
    let acceptor = tls_acceptor();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let raw_a = tls_app_record(b"A-RECORD");
    let raw_b = tls_app_record(b"B-RAW");
    let raw_c = tls_app_record(b"C-SRV");
    let raw_d = tls_app_record(b"D-RAW");
    let mock = {
        let raw_a = raw_a.clone();
        let raw_b = raw_b.clone();
        let raw_c = raw_c.clone();
        let raw_d = raw_d.clone();
        tokio::spawn(async move {
            let (sock, _) = listener.accept().await.unwrap();
            let (rd, wr) = sock.into_split();
            let bounded = TestBounded {
                rd: Some(rd),
                wr: Some(wr),
                hdr: [0; 5],
                hdr_fill: 0,
                hdr_pos: 0,
                body: 0,
                need_header: true,
            };
            let mut tls = acceptor.accept(bounded).await.unwrap();
            let (flow, id) = read_vless_request(&mut tls).await;
            assert_eq!(flow, "xtls-rprx-vision");
            tls.write_all(&[0, 0]).await.unwrap();
            tls.flush().await.unwrap();

            let mut frames = SrvFrames::new(id);
            let (cmd, hello) = frames.next(&mut tls).await;
            assert_eq!(cmd, 0);
            assert_eq!(&hello[..3], &[0x16, 0x03, 0x01]);
            assert_eq!(hello[5], 0x01);

            // 下行 ServerHello(TLS1.3)→ 客户端识别 EnableXtls
            let mut out = Vec::new();
            srv_frame(&mut out, Some(&id), 0, &fake_server_hello(), 9);
            tls.write_all(&out).await.unwrap();
            tls.flush().await.unwrap();

            // 客户端首个完整应用数据记录 → Direct 帧
            let (cmd, a) = frames.next(&mut tls).await;
            assert_eq!(cmd, 2, "client must send Direct on inner TLS1.3 app record");
            assert_eq!(a, raw_a);

            // 服务端切裸读:后续客户端裸写 B 直达
            let mut rd = tls.get_mut().0.rd.take().unwrap();
            let mut b = vec![0u8; raw_b.len()];
            rd.read_exact(&mut b).await.unwrap();
            assert_eq!(b, raw_b);

            // 下行 Direct 帧(C)经外层 TLS 冲刷后切裸写(D)
            let mut out = Vec::new();
            srv_frame(&mut out, None, 2, &raw_c, 0);
            tls.write_all(&out).await.unwrap();
            tls.flush().await.unwrap();
            let mut wr = tls.get_mut().0.wr.take().unwrap();
            wr.write_all(&raw_d).await.unwrap();
            wr.flush().await.unwrap();
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        })
    };
    let link = format!(
        "vless://{UUID}@127.0.0.1:{port}?security=tls&sni=example.test&allowInsecure=1&flow=xtls-rprx-vision&type=tcp"
    );
    let socks = vless_bridge::resolve_proxy_url(&link).await.unwrap();
    let mut conn = socks5_connect(&socks, "example.test", 8080).await;
    conn.write_all(&fake_client_hello()).await.unwrap();
    conn.flush().await.unwrap();
    let mut sh = vec![0u8; fake_server_hello().len()];
    conn.read_exact(&mut sh).await.unwrap();
    assert_eq!(sh, fake_server_hello());
    conn.write_all(&raw_a).await.unwrap();
    conn.flush().await.unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    conn.write_all(&raw_b).await.unwrap();
    conn.flush().await.unwrap();
    let mut c = vec![0u8; raw_c.len()];
    conn.read_exact(&mut c).await.unwrap();
    assert_eq!(c, raw_c);
    let mut d = vec![0u8; raw_d.len()];
    conn.read_exact(&mut d).await.unwrap();
    assert_eq!(d, raw_d);
    mock.await.unwrap();
}

async_test!(
    vless_vision_plain_http_over_tls,
    body_vless_vision_plain_http_over_tls
);
async_test!(
    vless_vision_tls13_splice_direct,
    body_vless_vision_tls13_splice_direct
);

// ─── OGANESSON_V1 T6:桥接并发压力(40 路 RAW + 20 路 Vision TLS 并发)─────────

async fn body_vless_bridge_concurrent_requests_stress() {
    const N: usize = 40;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let handled = Arc::new(AtomicUsize::new(0));
    let handled_srv = Arc::clone(&handled);
    let server = tokio::spawn(async move {
        let mut tasks = Vec::with_capacity(N);
        for _ in 0..N {
            let (mut sock, _) = listener.accept().await.unwrap();
            let handled = Arc::clone(&handled_srv);
            tasks.push(tokio::spawn(async move {
                let mut buf = Vec::new();
                let consumed = read_until_http_request(&mut sock, &mut buf).await;
                let (_, id, cmd, addr, target_port) = parse_request(&buf).unwrap();
                assert_eq!(id, expected_id());
                assert_eq!(cmd, 1);
                assert_eq!(addr, "example.test");
                assert_eq!(target_port, 8080);
                let http = String::from_utf8_lossy(&buf[consumed..]).into_owned();
                assert!(http.starts_with("GET /stress-"), "{http}");
                sock.write_all(&[0, 0]).await.unwrap();
                sock.write_all(HTTP_OK).await.unwrap();
                sock.write_all(b"stress-ok").await.unwrap();
                sock.flush().await.unwrap();
                handled.fetch_add(1, Ordering::SeqCst);
            }));
        }
        for t in tasks {
            t.await.unwrap();
        }
        handled.load(Ordering::SeqCst)
    });
    let link = format!("vless://{UUID}@127.0.0.1:{port}?security=none&type=tcp");
    let socks = vless_bridge::resolve_proxy_url(&link).await.unwrap();
    let client = socks_client(&socks);
    let futs = (0..N).map(|i| {
        let client = client.clone();
        async move {
            let resp = client
                .get(format!("http://example.test:8080/stress-{i}"))
                .send()
                .await
                .expect("concurrent vless request");
            assert_eq!(resp.status(), 200);
            assert_eq!(resp.text().await.unwrap(), "stress-ok");
        }
    });
    futures::future::join_all(futs).await;
    assert_eq!(server.await.unwrap(), N);
}

async fn body_vless_vision_bridge_concurrent_requests_stress() {
    const N: usize = 20;
    let acceptor = tls_acceptor();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(async move {
        let mut tasks = Vec::with_capacity(N);
        for _ in 0..N {
            let (sock, _) = listener.accept().await.unwrap();
            let acceptor = acceptor.clone();
            tasks.push(tokio::spawn(async move {
                let mut tls = acceptor.accept(sock).await.unwrap();
                let (flow, id) = read_vless_request(&mut tls).await;
                assert_eq!(flow, "xtls-rprx-vision");
                tls.write_all(&[0, 0]).await.unwrap();
                tls.flush().await.unwrap();
                let mut frames = SrvFrames::new(id);
                let mut seen = Vec::new();
                loop {
                    let (cmd, content) = frames.next(&mut tls).await;
                    assert_ne!(cmd, 2, "stop-and-wait stress must stay in padding mode");
                    seen.extend_from_slice(&content);
                    if seen.windows(4).any(|w| w == b"\r\n\r\n") || cmd == 1 {
                        break;
                    }
                }
                let req = String::from_utf8_lossy(&seen);
                assert!(req.starts_with("GET /vstress-"), "{req}");
                let mut out = Vec::new();
                srv_frame(
                    &mut out,
                    Some(&id),
                    0,
                    b"HTTP/1.1 200 OK\r\nContent-Length: 11\r\nConnection: close\r\n\r\n",
                    5,
                );
                srv_frame(&mut out, None, 1, b"vision-ok!!", 3);
                tls.write_all(&out).await.unwrap();
                tls.flush().await.unwrap();
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }));
        }
        for t in tasks {
            t.await.unwrap();
        }
    });
    let link = format!(
        "vless://{UUID}@127.0.0.1:{port}?security=tls&sni=example.test&allowInsecure=1&flow=xtls-rprx-vision&type=tcp"
    );
    let socks = vless_bridge::resolve_proxy_url(&link).await.unwrap();
    let client = socks_client(&socks);
    let futs = (0..N).map(|i| {
        let client = client.clone();
        async move {
            let resp = client
                .get(format!("http://example.test:8080/vstress-{i}"))
                .send()
                .await
                .expect("concurrent vision request");
            assert_eq!(resp.status(), 200);
            assert_eq!(resp.text().await.unwrap(), "vision-ok!!");
        }
    });
    futures::future::join_all(futs).await;
    server.await.unwrap();
}

async_test!(
    vless_bridge_concurrent_requests_stress,
    body_vless_bridge_concurrent_requests_stress
);
async_test!(
    vless_vision_bridge_concurrent_requests_stress,
    body_vless_vision_bridge_concurrent_requests_stress
);
