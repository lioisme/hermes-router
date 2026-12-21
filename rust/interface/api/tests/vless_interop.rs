//! OGANESSON_V1 T4.7(要求 1):与真实 Xray-core / sing-box 服务端的互操作测试。
//!
//! 需环境变量 `XRAY_BIN` / `SINGBOX_BIN` 指向对应可执行文件(本地开发手动指定;
//! CI 下载 Linux 版并设置)。未设置时相应用例跳过,设置后任何失败都算测试失败。
//!
//! 覆盖:WS+TLS、REALITY(无 flow)、REALITY + `xtls-rprx-vision`(明文 HTTP
//! 填充路径)、REALITY + Vision 内层 TLS1.3(触发 splice / Direct)。

use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use hermes_router_gateway::router::vless_bridge;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const UUID: &str = "11111111-2222-3333-4444-555555555555";
const SID_HEX: &str = "0123456789abcdef";

fn xray_bin() -> Option<String> {
    std::env::var("XRAY_BIN").ok().filter(|s| !s.is_empty())
}

fn singbox_bin() -> Option<String> {
    std::env::var("SINGBOX_BIN").ok().filter(|s| !s.is_empty())
}

/// 生成 X25519 密钥对(base64url 无填充,REALITY 服务端 privateKey / 客户端 pbk)。
fn gen_reality_keys() -> (String, String) {
    use base64::Engine as _;
    let mut private = [0u8; 32];
    rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut private);
    let public = curve25519_dalek::MontgomeryPoint::mul_base_clamped(private).to_bytes();
    let enc = base64::engine::general_purpose::URL_SAFE_NO_PAD;
    (enc.encode(private), enc.encode(public))
}

fn free_port() -> u16 {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    l.local_addr().unwrap().port()
}

struct Xray {
    child: Child,
    dir: std::path::PathBuf,
}

impl Drop for Xray {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if std::env::var("XRAY_INTEROP_DEBUG").is_ok() {
            if let Ok(log) = std::fs::read_to_string(self.dir.join("xray.log")) {
                if !log.trim().is_empty() {
                    eprintln!("--- xray log ({}) ---\n{}", self.dir.display(), log);
                }
            }
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

async fn spawn_server(bin: &str, config: serde_json::Value, port: u16) -> Xray {
    let dir = std::env::temp_dir().join(format!(
        "hermes-xray-interop-{}-{}",
        std::process::id(),
        port
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let cfg_path = dir.join("config.json");
    std::fs::write(&cfg_path, serde_json::to_vec_pretty(&config).unwrap()).unwrap();
    let log = std::fs::File::create(dir.join("xray.log")).unwrap();
    let log2 = log.try_clone().unwrap();
    let child = Command::new(bin)
        .arg("run")
        .arg("-c")
        .arg(&cfg_path)
        .stdout(Stdio::from(log))
        .stderr(Stdio::from(log2))
        .spawn()
        .expect("spawn xray");
    let mut xray = Xray { child, dir };
    for _ in 0..120 {
        if TcpStream::connect(("127.0.0.1", port)).await.is_ok() {
            return xray;
        }
        if let Ok(Some(status)) = xray.child.try_wait() {
            panic!("xray exited before listening: {status}");
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("xray did not listen on 127.0.0.1:{port}");
}

struct CertPair {
    cert_pem: String,
    key_pem: String,
    cert_der: Vec<u8>,
    key_der: Vec<u8>,
}

fn make_cert(domain: &str) -> CertPair {
    let cert = rcgen::generate_simple_self_signed(vec![domain.to_string()]).unwrap();
    CertPair {
        cert_pem: cert.cert.pem(),
        key_pem: cert.key_pair.serialize_pem(),
        cert_der: cert.cert.der().to_vec(),
        key_der: cert.key_pair.serialize_der(),
    }
}

async fn http_target(body: &'static str) -> (u16, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                break;
            };
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let _ = sock.read(&mut buf).await;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = sock.write_all(resp.as_bytes()).await;
                let _ = sock.flush().await;
            });
        }
    });
    (port, handle)
}

fn tls_server_config(cert: &CertPair, tls13_only: bool) -> rustls::ServerConfig {
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let builder = rustls::ServerConfig::builder_with_provider(provider);
    let builder = if tls13_only {
        builder
            .with_protocol_versions(&[&rustls::version::TLS13])
            .unwrap()
    } else {
        builder.with_safe_default_protocol_versions().unwrap()
    };
    builder
        .with_no_client_auth()
        .with_single_cert(
            vec![rustls::pki_types::CertificateDer::from(
                cert.cert_der.clone(),
            )],
            rustls::pki_types::PrivateKeyDer::Pkcs8(rustls::pki_types::PrivatePkcs8KeyDer::from(
                cert.key_der.clone(),
            )),
        )
        .unwrap()
}

/// 内层 HTTPS 目标(响应固定 HTTP 文本),用于触发 Vision splice。
async fn https_target_tls13() -> (u16, tokio::task::JoinHandle<()>) {
    let cert = make_cert("target.test");
    let cfg = Arc::new(tls_server_config(&cert, true));
    let acceptor = tokio_rustls::TlsAcceptor::from(cfg);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = tokio::spawn(async move {
        loop {
            let Ok((sock, _)) = listener.accept().await else {
                break;
            };
            let acceptor = acceptor.clone();
            tokio::spawn(async move {
                let Ok(mut tls) = acceptor.accept(sock).await else {
                    return;
                };
                let mut buf = [0u8; 4096];
                let _ = tls.read(&mut buf).await;
                let body = "inner-tls-ok";
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = tls.write_all(resp.as_bytes()).await;
                let _ = tls.flush().await;
                let _ = tls.shutdown().await;
            });
        }
    });
    (port, handle)
}

/// REALITY 的 dest 回落目标:本地 TLS1.3 服务端(仅需完成握手并保持)。
async fn reality_dest(domain: &str) -> (u16, tokio::task::JoinHandle<()>) {
    let cert = make_cert(domain);
    let cfg = Arc::new(tls_server_config(&cert, true));
    let acceptor = tokio_rustls::TlsAcceptor::from(cfg);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = tokio::spawn(async move {
        loop {
            let Ok((sock, _)) = listener.accept().await else {
                break;
            };
            let acceptor = acceptor.clone();
            tokio::spawn(async move {
                if let Ok(mut tls) = acceptor.accept(sock).await {
                    let mut buf = [0u8; 1024];
                    let _ = tls.read(&mut buf).await;
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
            });
        }
    });
    (port, handle)
}

fn socks_client(socks_url: &str) -> reqwest::Client {
    reqwest::Client::builder()
        .proxy(reqwest::Proxy::all(socks_url).unwrap())
        .build()
        .unwrap()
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
    assert_eq!(rep[1], 0, "socks connect failed: {}", rep[1]);
    sock
}

async fn body_ws_tls_interop() {
    let Some(bin) = xray_bin() else {
        eprintln!("XRAY_BIN not set; skipping xray interop tests");
        return;
    };
    let cert = make_cert("example.test");
    let port = free_port();
    let dir =
        std::env::temp_dir().join(format!("hermes-xray-cert-{}-{}", std::process::id(), port));
    std::fs::create_dir_all(&dir).unwrap();
    let cert_path = dir.join("cert.pem");
    let key_path = dir.join("key.pem");
    std::fs::write(&cert_path, &cert.cert_pem).unwrap();
    std::fs::write(&key_path, &cert.key_pem).unwrap();
    let config = serde_json::json!({
        "log": {"loglevel": "warning"},
        "inbounds": [{
            "listen": "127.0.0.1",
            "port": port,
            "protocol": "vless",
            "settings": {"clients": [{"id": UUID}], "decryption": "none"},
            "streamSettings": {
                "network": "ws",
                "security": "tls",
                "tlsSettings": {"certificates": [{
                    "certificateFile": cert_path.to_str().unwrap(),
                    "keyFile": key_path.to_str().unwrap()
                }]},
                "wsSettings": {"path": "/xray-ws", "host": "example.test"}
            }
        }],
        "outbounds": [{"protocol": "freedom", "settings": {"firewall": [{"action": "allow", "ip": ["127.0.0.0/8"]}], "finalRules": [{"action": "allow", "ip": ["127.0.0.0/8"]}]}}]
    });
    let _server = spawn_server(&bin, config, port).await;
    let (target_port, _target) = http_target("xray-ws-ok").await;
    let link = format!(
        "vless://{UUID}@127.0.0.1:{port}?security=tls&sni=example.test&allowInsecure=1&type=ws&path=%2Fxray-ws&host=example.test"
    );
    let socks = vless_bridge::resolve_proxy_url(&link).await.unwrap();
    let resp = socks_client(&socks)
        .get(format!("http://127.0.0.1:{target_port}/ws"))
        .send()
        .await
        .expect("ws+tls request via xray");
    assert_eq!(resp.status(), 200);
    assert_eq!(resp.text().await.unwrap(), "xray-ws-ok");
    let _ = std::fs::remove_dir_all(&dir);
}

fn reality_config(
    port: u16,
    dest_port: u16,
    private_key: &str,
    flow: Option<&str>,
) -> serde_json::Value {
    let mut client = serde_json::json!({"id": UUID});
    if let Some(flow) = flow {
        client["flow"] = serde_json::Value::String(flow.to_string());
    }
    let debug = std::env::var("XRAY_INTEROP_DEBUG").is_ok();
    serde_json::json!({
        "log": {"loglevel": if debug { "debug" } else { "warning" }},
        "inbounds": [{
            "listen": "127.0.0.1",
            "port": port,
            "protocol": "vless",
            "settings": {"clients": [client], "decryption": "none"},
            "streamSettings": {
                "network": "tcp",
                "security": "reality",
                "realitySettings": {
                    "show": debug,
                    "dest": format!("127.0.0.1:{dest_port}"),
                    "xver": 0,
                    "serverNames": ["www.example.test"],
                    "privateKey": private_key,
                    "shortIds": [SID_HEX]
                }
            }
        }],
        "outbounds": [{"protocol": "freedom", "settings": {"firewall": [{"action": "allow", "ip": ["127.0.0.0/8"]}], "finalRules": [{"action": "allow", "ip": ["127.0.0.0/8"]}]}}]
    })
}

async fn body_reality_http_interop() {
    let Some(bin) = xray_bin() else {
        eprintln!("XRAY_BIN not set; skipping xray interop tests");
        return;
    };
    let (private_key, public_key) = gen_reality_keys();
    let (dest_port, _dest) = reality_dest("www.example.test").await;
    let port = free_port();
    let config = reality_config(port, dest_port, &private_key, None);
    let _server = spawn_server(&bin, config, port).await;
    let (target_port, _target) = http_target("xray-reality-ok").await;
    let link = format!(
        "vless://{UUID}@127.0.0.1:{port}?security=reality&sni=www.example.test&pbk={public_key}&sid={SID_HEX}&type=tcp"
    );
    let socks = vless_bridge::resolve_proxy_url(&link).await.unwrap();
    let resp = socks_client(&socks)
        .get(format!("http://127.0.0.1:{target_port}/reality"))
        .send()
        .await
        .expect("reality request via xray");
    assert_eq!(resp.status(), 200);
    assert_eq!(resp.text().await.unwrap(), "xray-reality-ok");
}

async fn body_reality_vision_http_interop() {
    let Some(bin) = xray_bin() else {
        eprintln!("XRAY_BIN not set; skipping xray interop tests");
        return;
    };
    let (private_key, public_key) = gen_reality_keys();
    let (dest_port, _dest) = reality_dest("www.example.test").await;
    let port = free_port();
    let config = reality_config(port, dest_port, &private_key, Some("xtls-rprx-vision"));
    let _server = spawn_server(&bin, config, port).await;
    let (target_port, _target) = http_target("xray-vision-ok").await;
    let link = format!(
        "vless://{UUID}@127.0.0.1:{port}?security=reality&sni=www.example.test&pbk={public_key}&sid={SID_HEX}&type=tcp&flow=xtls-rprx-vision"
    );
    let socks = vless_bridge::resolve_proxy_url(&link).await.unwrap();
    let resp = socks_client(&socks)
        .get(format!("http://127.0.0.1:{target_port}/vision"))
        .send()
        .await
        .expect("reality+vision request via xray");
    assert_eq!(resp.status(), 200);
    assert_eq!(resp.text().await.unwrap(), "xray-vision-ok");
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

async fn body_reality_vision_inner_tls13_splice_interop() {
    let Some(bin) = xray_bin() else {
        eprintln!("XRAY_BIN not set; skipping xray interop tests");
        return;
    };
    let (private_key, public_key) = gen_reality_keys();
    let (dest_port, _dest) = reality_dest("www.example.test").await;
    let port = free_port();
    let config = reality_config(port, dest_port, &private_key, Some("xtls-rprx-vision"));
    let _server = spawn_server(&bin, config, port).await;
    let (target_port, _target) = https_target_tls13().await;
    let link = format!(
        "vless://{UUID}@127.0.0.1:{port}?security=reality&sni=www.example.test&pbk={public_key}&sid={SID_HEX}&type=tcp&flow=xtls-rprx-vision"
    );
    let socks = vless_bridge::resolve_proxy_url(&link).await.unwrap();
    let stream = socks5_connect(&socks, "127.0.0.1", target_port).await;
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let cfg = rustls::ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .unwrap()
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(NoVerify))
        .with_no_client_auth();
    let connector = tokio_rustls::TlsConnector::from(Arc::new(cfg));
    let name = rustls::pki_types::ServerName::try_from("target.test".to_string()).unwrap();
    let mut tls = connector
        .connect(name, stream)
        .await
        .expect("inner TLS 1.3 handshake through reality+vision");
    tls.write_all(b"GET /inner HTTP/1.1\r\nHost: target.test\r\nConnection: close\r\n\r\n")
        .await
        .unwrap();
    tls.flush().await.unwrap();
    let mut resp = Vec::new();
    tls.read_to_end(&mut resp).await.unwrap();
    let text = String::from_utf8_lossy(&resp);
    assert!(text.contains("inner-tls-ok"), "{text}");
}

/// 复用 vless_proxy.rs 的进程级 runtime 约定:桥 listener 挂在首个 runtime。
fn interop_rt() -> &'static tokio::runtime::Runtime {
    static RT: std::sync::OnceLock<tokio::runtime::Runtime> = std::sync::OnceLock::new();
    RT.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap()
    })
}

macro_rules! interop_test {
    ($name:ident, $body:ident) => {
        #[test]
        fn $name() {
            if xray_bin().is_none() {
                eprintln!("XRAY_BIN not set; skipping {}", stringify!($name));
                return;
            }
            interop_rt().block_on($body());
        }
    };
}

interop_test!(ws_tls_interop, body_ws_tls_interop);
interop_test!(reality_http_interop, body_reality_http_interop);
interop_test!(
    reality_vision_http_interop,
    body_reality_vision_http_interop
);
interop_test!(
    reality_vision_inner_tls13_splice_interop,
    body_reality_vision_inner_tls13_splice_interop
);

fn singbox_config(
    port: u16,
    dest_port: u16,
    private_key: &str,
    flow: Option<&str>,
) -> serde_json::Value {
    let mut user = serde_json::json!({"uuid": UUID});
    if let Some(flow) = flow {
        user["flow"] = serde_json::Value::String(flow.to_string());
    }
    let debug = std::env::var("INTEROP_DEBUG").is_ok();
    serde_json::json!({
        "log": {"level": if debug { "debug" } else { "warn" }},
        "inbounds": [{
            "type": "vless",
            "tag": "vless-in",
            "listen": "127.0.0.1",
            "listen_port": port,
            "users": [user],
            "tls": {
                "enabled": true,
                "server_name": "www.example.test",
                "reality": {
                    "enabled": true,
                    "handshake": {"server": "127.0.0.1", "server_port": dest_port},
                    "private_key": private_key,
                    "short_id": [SID_HEX]
                }
            }
        }],
        "outbounds": [{"type": "direct", "tag": "direct"}]
    })
}

async fn body_singbox_ws_tls_interop() {
    let Some(bin) = singbox_bin() else {
        eprintln!("SINGBOX_BIN not set; skipping sing-box interop tests");
        return;
    };
    let cert = make_cert("example.test");
    let port = free_port();
    let dir = std::env::temp_dir().join(format!("hermes-sb-cert-{}-{}", std::process::id(), port));
    std::fs::create_dir_all(&dir).unwrap();
    let cert_path = dir.join("cert.pem");
    let key_path = dir.join("key.pem");
    std::fs::write(&cert_path, &cert.cert_pem).unwrap();
    std::fs::write(&key_path, &cert.key_pem).unwrap();
    let config = serde_json::json!({
        "log": {"level": "warn"},
        "inbounds": [{
            "type": "vless",
            "tag": "vless-in",
            "listen": "127.0.0.1",
            "listen_port": port,
            "users": [{"uuid": UUID}],
            "transport": {"type": "ws", "path": "/sb-ws", "headers": {"Host": "example.test"}},
            "tls": {
                "enabled": true,
                "server_name": "example.test",
                "certificate_path": cert_path.to_str().unwrap(),
                "key_path": key_path.to_str().unwrap()
            }
        }],
        "outbounds": [{"type": "direct", "tag": "direct"}]
    });
    let _server = spawn_server(&bin, config, port).await;
    let (target_port, _target) = http_target("sb-ws-ok").await;
    let link = format!(
        "vless://{UUID}@127.0.0.1:{port}?security=tls&sni=example.test&allowInsecure=1&type=ws&path=%2Fsb-ws&host=example.test"
    );
    let socks = vless_bridge::resolve_proxy_url(&link).await.unwrap();
    let resp = socks_client(&socks)
        .get(format!("http://127.0.0.1:{target_port}/ws"))
        .send()
        .await
        .expect("sb ws+tls request");
    assert_eq!(resp.status(), 200);
    assert_eq!(resp.text().await.unwrap(), "sb-ws-ok");
    let _ = std::fs::remove_dir_all(&dir);
}

async fn body_singbox_reality_vision_http_interop() {
    let Some(bin) = singbox_bin() else {
        eprintln!("SINGBOX_BIN not set; skipping sing-box interop tests");
        return;
    };
    let (private_key, public_key) = gen_reality_keys();
    let (dest_port, _dest) = reality_dest("www.example.test").await;
    let port = free_port();
    let config = singbox_config(port, dest_port, &private_key, Some("xtls-rprx-vision"));
    let _server = spawn_server(&bin, config, port).await;
    let (target_port, _target) = http_target("sb-vision-ok").await;
    let link = format!(
        "vless://{UUID}@127.0.0.1:{port}?security=reality&sni=www.example.test&pbk={public_key}&sid={SID_HEX}&type=tcp&flow=xtls-rprx-vision"
    );
    let socks = vless_bridge::resolve_proxy_url(&link).await.unwrap();
    let resp = socks_client(&socks)
        .get(format!("http://127.0.0.1:{target_port}/vision"))
        .send()
        .await
        .expect("sb reality+vision request");
    assert_eq!(resp.status(), 200);
    assert_eq!(resp.text().await.unwrap(), "sb-vision-ok");
}

async fn body_singbox_reality_vision_inner_tls13_splice_interop() {
    let Some(bin) = singbox_bin() else {
        eprintln!("SINGBOX_BIN not set; skipping sing-box interop tests");
        return;
    };
    let (private_key, public_key) = gen_reality_keys();
    let (dest_port, _dest) = reality_dest("www.example.test").await;
    let port = free_port();
    let config = singbox_config(port, dest_port, &private_key, Some("xtls-rprx-vision"));
    let _server = spawn_server(&bin, config, port).await;
    let (target_port, _target) = https_target_tls13().await;
    let link = format!(
        "vless://{UUID}@127.0.0.1:{port}?security=reality&sni=www.example.test&pbk={public_key}&sid={SID_HEX}&type=tcp&flow=xtls-rprx-vision"
    );
    let socks = vless_bridge::resolve_proxy_url(&link).await.unwrap();
    let stream = socks5_connect(&socks, "127.0.0.1", target_port).await;
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let cfg = rustls::ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .unwrap()
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(NoVerify))
        .with_no_client_auth();
    let connector = tokio_rustls::TlsConnector::from(Arc::new(cfg));
    let name = rustls::pki_types::ServerName::try_from("target.test".to_string()).unwrap();
    let mut tls = connector
        .connect(name, stream)
        .await
        .expect("inner TLS 1.3 handshake through sb reality+vision");
    tls.write_all(b"GET /inner HTTP/1.1\r\nHost: target.test\r\nConnection: close\r\n\r\n")
        .await
        .unwrap();
    tls.flush().await.unwrap();
    let mut resp = Vec::new();
    tls.read_to_end(&mut resp).await.unwrap();
    let text = String::from_utf8_lossy(&resp);
    assert!(text.contains("inner-tls-ok"), "{text}");
}

macro_rules! singbox_test {
    ($name:ident, $body:ident) => {
        #[test]
        fn $name() {
            if singbox_bin().is_none() {
                eprintln!("SINGBOX_BIN not set; skipping {}", stringify!($name));
                return;
            }
            interop_rt().block_on($body());
        }
    };
}

singbox_test!(singbox_ws_tls_interop, body_singbox_ws_tls_interop);
singbox_test!(
    singbox_reality_vision_http_interop,
    body_singbox_reality_vision_http_interop
);
singbox_test!(
    singbox_reality_vision_inner_tls13_splice_interop,
    body_singbox_reality_vision_inner_tls13_splice_interop
);
