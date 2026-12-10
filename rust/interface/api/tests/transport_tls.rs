//! WO-156 D8:实例级 TLS 证书校验开关 —— 真实自签握手用例(零外网)。
//!
//! 判据:同一自签证书服务端,`danger_accept_invalid_certs(false)` 必失败,
//! `true` 必成功。这是「关闭证书校验」能力的唯一可信验证面。

use std::sync::Arc;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;

async fn self_signed_https_server() -> (u16, tokio::task::JoinHandle<()>) {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let mut params = rcgen::CertificateParams::new(vec!["localhost".to_string()]).unwrap();
    params
        .subject_alt_names
        .push(rcgen::SanType::IpAddress("127.0.0.1".parse().unwrap()));
    let key_pair = rcgen::KeyPair::generate().unwrap();
    let cert = params.self_signed(&key_pair).unwrap();
    let cert_der = rustls::pki_types::CertificateDer::from(cert.der().to_vec());
    let key = rustls::pki_types::PrivatePkcs8KeyDer::from(key_pair.serialize_der());
    let config = rustls::ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(vec![cert_der], key.into())
        .unwrap();
    let acceptor = TlsAcceptor::from(Arc::new(config));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = tokio::spawn(async move {
        // 允许多次握手(校验开档的失败尝试也会先建立 TCP 连接)
        for _ in 0..5 {
            let Ok((stream, _)) = listener.accept().await else {
                break;
            };
            let acceptor = acceptor.clone();
            tokio::spawn(async move {
                let Ok(mut tls) = acceptor.accept(stream).await else {
                    return;
                };
                let mut buf = [0u8; 4096];
                let _ = tls.read(&mut buf).await;
                let _ = tls
                    .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nok")
                    .await;
            });
        }
    });
    (port, handle)
}

#[tokio::test]
async fn tls_verify_off_accepts_self_signed_but_on_rejects() {
    let (port, server) = self_signed_https_server().await;
    let url = format!("https://127.0.0.1:{port}/");
    // 校验开启(缺省)⇒ 自签必须失败
    let strict = reqwest::Client::builder().build().unwrap();
    assert!(
        strict.get(&url).send().await.is_err(),
        "自签证书在校验开启时必须被拒"
    );
    // 校验关闭 ⇒ 同一服务端必须成功
    let relaxed = reqwest::Client::builder()
        .danger_accept_invalid_certs(true)
        .build()
        .unwrap();
    let resp = relaxed
        .get(&url)
        .send()
        .await
        .expect("校验关闭后应握手成功");
    assert_eq!(resp.status(), 200);
    server.abort();
}
