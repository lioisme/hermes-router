//! OGANESSON_V1 T4(要求 1):VLESS 回环 SOCKS5 桥端到端验证。
//!
//! 判据:
//! 1. `vless://` → 本地 `socks5h://` 句柄 → 现有 reqwest 客户端发出 HTTP 请求,
//!    字节确实经 VLESS 请求头 + 上游隧道到达 mock 服务端(RAW / WS / TLS);
//! 2. 不支持(REALITY/flow)与非法链接显式 fail-closed(`proxy_unsupported` /
//!    `proxy_misconfigured`),绝不静默直连。

use hermes_core_primitives::vless::{parse_vless_link, Address};
use hermes_router_gateway::router::vless_bridge;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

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
    // 未承载的 REALITY / flow 选项:显式报错,绝不静默降级
    let reality = format!(
        "vless://{UUID}@127.0.0.1:443?security=reality&sni=example.test&pbk=AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
    );
    let err = vless_bridge::resolve_proxy_url(&reality).await.unwrap_err();
    assert_eq!(err.code(), "proxy_unsupported", "{err:?}");
    let flow = format!("vless://{UUID}@127.0.0.1:443?flow=xtls-rprx-vision&security=none");
    let err = vless_bridge::resolve_proxy_url(&flow).await.unwrap_err();
    assert_eq!(err.code(), "proxy_unsupported", "{err:?}");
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
