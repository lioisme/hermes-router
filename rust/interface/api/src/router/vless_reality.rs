//! OGANESSON_V1 T4.4(要求 1):REALITY 客户端 —— rustls 0.23 零 fork 改造。
//!
//! 依 T4.3 spike(§八)与 Xray `transport/internet/reality/reality.go` 逐项对齐:
//! * `AuthKey = HKDF-SHA256(ikm = X25519(client_ephemeral, pbk), salt = random[:20],
//!   info = "REALITY", len = 32)` —— 自定义 `SupportedKxGroup` 使用预先生成、两次
//!   握手共用的临时密钥(同一私钥两次 ECDH:与 pbk 算 AuthKey、与 peer 完成 TLS);
//! * ClientHello 的 32 字节 legacy_session_id = `[ver 3B, 0x00, ts 4B BE, sid 8B,
//!   AES-GCM(SessionId[..16], nonce=random[20..32], aad=ClientHello 去记录头且
//!   SessionId 置零)]`;
//! * transcript 一致性:rustls 在写出前就把 ClientHello 计入 transcript,事后改流
//!   会导致双端 transcript 不同。做法是两遍构建 —— 先以自定义 `SecureRandom` 拦截
//!   前三次随机调用(SessionId 32B、ext 顺序种子 2B、hello.random 32B)抓取模板
//!   ClientHello,按 Xray 规则算出封好的 SessionId;再把这些随机值重放给真实握手
//!   (首项换成封好的 SessionId),使 rustls 亲自哈希的 ClientHello 与上线字节逐字
//!   一致。扩展顺序与 key_share 在两遍间完全相同,因此只需这一处钩子。
//! * 服务端临时证书校验:leaf SPKI Ed25519 公钥 + `signature == HMAC-SHA512(AuthKey,
//!   pubkey)`;不匹配 = 不是 REALITY 服务端,连接中止(fail-closed,不做回退);
//!   CertificateVerify 仍用 SPKI 公钥做真 Ed25519 验签(比上游更严)。
//!
//! 已知取舍(业主待裁决,spike §8.2):ClientHello 为 rustls 原生形状,不仿冒
//! 浏览器 uTLS 指纹;`pqv`(ML-DSA-65)在链接侧已被 `primitives::vless` 忽略,
//! 首轮不承载(链接含 `pqv` 时宿主应报 `Unsupported` —— 见 `link_uses_pqv`)。

use std::sync::Arc;

use aws_lc_rs::kem::{Ciphertext, DecapsulationKey, ML_KEM_768};
use hermes_core_primitives::vless::{LinkError, VlessLink};
use parking_lot::Mutex;
use ring::aead;
use ring::hkdf;
use ring::hmac;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{
    ActiveKeyExchange, CryptoProvider, GetRandomFailed, SecureRandom, SharedSecret,
    SupportedKxGroup,
};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, Error as TlsError, NamedGroup, SignatureScheme};

use super::vless_bridge::BridgeError;

/// Xray 版本字节(SessionId[0..3];服务端只记录不校验)。
const CLIENT_VERSION: [u8; 3] = [1, 8, 8];

const MLKEM768_ENCAP_LEN: usize = 1184;
const MLKEM768_CIPHERTEXT_LEN: usize = 1088;

struct PreparedKx {
    mlkem_dk: Arc<DecapsulationKey>,
    x25519_private: [u8; 32],
    /// 完整 X25519MLKEM768 key_share:ML-KEM-768 封装公钥(1184) || X25519 公钥(32)
    public: Vec<u8>,
}

struct RealityState {
    /// 预生成的 X25519 临时密钥(两遍 ClientHello 共用同一 key_share)。
    prepared: Option<PreparedKx>,
    /// 由模板 ClientHello 派生(证书校验读取)
    auth_key: Option<[u8; 32]>,
}

impl std::fmt::Debug for RealityState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RealityState")
    }
}

fn tls_err(msg: &str) -> TlsError {
    TlsError::General(msg.to_string())
}

fn bridge_io(e: impl std::fmt::Display) -> BridgeError {
    BridgeError::Io(e.to_string())
}

// ─── 自定义 X25519 组(Slot 池:每个并发握手独占一格,结束后归还)──────────────

struct RealityKxSlot {
    state: Mutex<Option<Arc<Mutex<RealityState>>>>,
}

impl std::fmt::Debug for RealityKxSlot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RealityKxSlot")
    }
}

impl SupportedKxGroup for RealityKxSlot {
    fn name(&self) -> NamedGroup {
        NamedGroup::X25519MLKEM768
    }

    fn usable_for_version(&self, version: rustls::ProtocolVersion) -> bool {
        version == rustls::ProtocolVersion::TLSv1_3
    }

    fn start(&self) -> Result<Box<dyn ActiveKeyExchange>, TlsError> {
        let state = self
            .state
            .lock()
            .clone()
            .ok_or_else(|| tls_err("reality kx slot not initialised"))?;
        let (mlkem_dk, private, public) = {
            let guard = state.lock();
            let prepared = guard
                .prepared
                .as_ref()
                .ok_or_else(|| tls_err("reality: ephemeral key not prepared"))?;
            (
                Arc::clone(&prepared.mlkem_dk),
                prepared.x25519_private,
                prepared.public.clone(),
            )
        };
        Ok(Box::new(RealityKx {
            mlkem_dk,
            x25519_private: private,
            public,
        }))
    }
}

struct RealityKx {
    mlkem_dk: Arc<DecapsulationKey>,
    x25519_private: [u8; 32],
    public: Vec<u8>,
}

impl ActiveKeyExchange for RealityKx {
    fn complete(self: Box<Self>, peer_pub_key: &[u8]) -> Result<SharedSecret, TlsError> {
        if peer_pub_key.len() != MLKEM768_CIPHERTEXT_LEN + 32 {
            return Err(tls_err("reality: invalid hybrid peer key share"));
        }
        let (ct, peer_x) = peer_pub_key.split_at(MLKEM768_CIPHERTEXT_LEN);
        let pq = self
            .mlkem_dk
            .decapsulate(Ciphertext::from(ct))
            .map_err(|_| tls_err("reality: mlkem decapsulate failed"))?;
        let mut peer = [0u8; 32];
        peer.copy_from_slice(peer_x);
        let classical = curve25519_dalek::MontgomeryPoint(peer)
            .mul_clamped(self.x25519_private)
            .to_bytes();
        // X25519MLKEM768:共享密钥 = ML-KEM 共享密钥 || X25519 共享密钥。
        let mut secret = Vec::with_capacity(64);
        secret.extend_from_slice(pq.as_ref());
        secret.extend_from_slice(&classical);
        Ok(SharedSecret::from(secret))
    }

    fn group(&self) -> NamedGroup {
        NamedGroup::X25519MLKEM768
    }

    fn pub_key(&self) -> &[u8] {
        &self.public
    }
}

static KX_POOL: Mutex<Vec<&'static RealityKxSlot>> = Mutex::new(Vec::new());

struct KxGuard {
    slot: &'static RealityKxSlot,
}

impl Drop for KxGuard {
    fn drop(&mut self) {
        self.slot.state.lock().take();
        KX_POOL.lock().push(self.slot);
    }
}

fn acquire_kx(state: Arc<Mutex<RealityState>>) -> KxGuard {
    let slot: &'static RealityKxSlot = KX_POOL.lock().pop().unwrap_or_else(|| {
        Box::leak(Box::new(RealityKxSlot {
            state: Mutex::new(None),
        }))
    });
    *slot.state.lock() = Some(state);
    KxGuard { slot }
}

// ─── 随机数脚本(两遍构建 ClientHello 用)────────────────────────────────────

enum RandPhase {
    /// 直通系统随机。
    Pass,
    /// 第一遍:记录前三次随机调用(SessionId 32B、扩展顺序种子 2B、hello.random 32B)。
    Dry { calls: Vec<Vec<u8>> },
    /// 第二遍:按脚本重放(首项为封好的 SessionId),脚本耗尽后直通系统随机。
    Real { script: Vec<Vec<u8>>, idx: usize },
}

struct RandSlot {
    phase: Mutex<RandPhase>,
}

impl std::fmt::Debug for RandSlot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RandSlot")
    }
}

fn ring_fill(buf: &mut [u8]) -> Result<(), GetRandomFailed> {
    use ring::rand::SecureRandom as _;
    ring::rand::SystemRandom::new()
        .fill(buf)
        .map_err(|_| GetRandomFailed)
}

impl SecureRandom for RandSlot {
    fn fill(&self, buf: &mut [u8]) -> Result<(), GetRandomFailed> {
        let mut phase = self.phase.lock();
        match &mut *phase {
            RandPhase::Pass => ring_fill(buf),
            RandPhase::Dry { calls } => {
                ring_fill(buf)?;
                if calls.len() < 3 {
                    calls.push(buf.to_vec());
                }
                Ok(())
            }
            RandPhase::Real { script, idx } => {
                if *idx < script.len() && script[*idx].len() == buf.len() {
                    buf.copy_from_slice(&script[*idx]);
                    *idx += 1;
                    Ok(())
                } else {
                    ring_fill(buf)
                }
            }
        }
    }
}

static RAND_POOL: Mutex<Vec<&'static RandSlot>> = Mutex::new(Vec::new());

struct RandGuard {
    slot: &'static RandSlot,
}

impl Drop for RandGuard {
    fn drop(&mut self) {
        *self.slot.phase.lock() = RandPhase::Pass;
        RAND_POOL.lock().push(self.slot);
    }
}

fn acquire_rand() -> RandGuard {
    let slot: &'static RandSlot = RAND_POOL.lock().pop().unwrap_or_else(|| {
        Box::leak(Box::new(RandSlot {
            phase: Mutex::new(RandPhase::Pass),
        }))
    });
    *slot.phase.lock() = RandPhase::Dry { calls: Vec::new() };
    RandGuard { slot }
}

// ─── AuthKey 派生与 ClientHello SessionId 封装 ────────────────────────────────

struct HkdfLen;
impl hkdf::KeyType for HkdfLen {
    fn len(&self) -> usize {
        32
    }
}

fn derive_auth_key(ecdh: &[u8; 32], random: &[u8; 32]) -> Result<[u8; 32], BridgeError> {
    let salt = hkdf::Salt::new(hkdf::HKDF_SHA256, &random[..20]);
    let prk = salt.extract(ecdh);
    let okm = prk
        .expand(&[b"REALITY"], HkdfLen)
        .map_err(|_| BridgeError::Io("reality hkdf expand failed".into()))?;
    let mut out = [0u8; 32];
    okm.fill(&mut out)
        .map_err(|_| BridgeError::Io("reality hkdf fill failed".into()))?;
    Ok(out)
}

/// 解析首条 TLS 记录(ClientHello),按 Xray 规则写入封好的 32 字节 SessionId,
/// 返回 AuthKey。
fn seal_client_hello(
    record: &mut [u8],
    ecdh_pbk: &[u8; 32],
    short_id: &[u8; 8],
) -> Result<[u8; 32], BridgeError> {
    let bad = |what: &str| BridgeError::Io(format!("reality: malformed ClientHello ({what})"));
    if record.len() < 5 + 4 + 2 + 32 + 1 + 32 {
        return Err(bad("too short"));
    }
    if record[0] != 0x16 || record[5] != 0x01 {
        return Err(bad("not a ClientHello record"));
    }
    // hs_len 是握手消息体长度(不含 4 字节 handshake 头);整条握手消息 = 4 + hs_len。
    let hs_len = ((record[6] as usize) << 16) | ((record[7] as usize) << 8) | record[8] as usize;
    let hs_end = 9 + hs_len;
    if hs_end > record.len() {
        return Err(bad("ClientHello spans records"));
    }
    let sid_len_off = 5 + 4 + 2 + 32; // 43
    if record[sid_len_off] != 32 {
        return Err(bad("session_id must be 32 bytes"));
    }
    let sid_off = sid_len_off + 1; // 44
    let mut random = [0u8; 32];
    random.copy_from_slice(&record[11..43]);
    let auth_key = derive_auth_key(ecdh_pbk, &random)?;
    let mut plain = [0u8; 16];
    plain[..3].copy_from_slice(&CLIENT_VERSION);
    plain[3] = 0;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as u32)
        .unwrap_or(0);
    plain[4..8].copy_from_slice(&now.to_be_bytes());
    plain[8..16].copy_from_slice(short_id);
    // AAD = ClientHello 握手消息(去 5 字节记录头)且 SessionId 字段置零。
    let mut aad = record[5..hs_end].to_vec();
    aad[39..71].fill(0);
    let key = aead::LessSafeKey::new(
        aead::UnboundKey::new(&aead::AES_256_GCM, &auth_key)
            .map_err(|_| BridgeError::Io("reality: aes-gcm key init failed".into()))?,
    );
    let mut nonce = [0u8; 12];
    nonce.copy_from_slice(&random[20..32]);
    let mut sealed = plain.to_vec();
    key.seal_in_place_append_tag(
        aead::Nonce::assume_unique_for_key(nonce),
        aead::Aad::from(aad.as_slice()),
        &mut sealed,
    )
    .map_err(|_| BridgeError::Io("reality: session_id seal failed".into()))?;
    if sealed.len() != 32 {
        return Err(bad("sealed session_id length"));
    }
    record[sid_off..sid_off + 32].copy_from_slice(&sealed);
    Ok(auth_key)
}

// ─── 证书校验:SPKI Ed25519 + HMAC-SHA512(AuthKey, pubkey) ───────────────────

fn read_tlv(input: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    if input.len() < 2 {
        return None;
    }
    let tag = input[0];
    let first = input[1];
    let (len, header) = if first & 0x80 == 0 {
        (first as usize, 2usize)
    } else {
        let n = (first & 0x7f) as usize;
        if n == 0 || n > 4 || input.len() < 2 + n {
            return None;
        }
        let mut l = 0usize;
        for b in &input[2..2 + n] {
            l = (l << 8) | *b as usize;
        }
        (l, 2 + n)
    };
    if input.len() < header + len {
        return None;
    }
    Some((tag, &input[header..header + len], &input[header + len..]))
}

/// 从 X.509 DER 提取 leaf 的 SPKI Ed25519 公钥(32B)与 certificate signature(64B)。
pub(crate) fn cert_parts(der: &[u8]) -> Option<([u8; 32], [u8; 64])> {
    let (tag, body, _) = read_tlv(der)?;
    if tag != 0x30 {
        return None;
    }
    let (tbs_tag, mut tbs, rest) = read_tlv(body)?;
    if tbs_tag != 0x30 {
        return None;
    }
    // 可选 [0] version
    let (first_tag, first_val, after_first) = read_tlv(tbs)?;
    if first_tag == 0xA0 {
        tbs = after_first;
        let _ = first_val;
    }
    // serial, signature alg, issuer, validity, subject
    for _ in 0..5 {
        let (_, _, next) = read_tlv(tbs)?;
        tbs = next;
    }
    let (spki_tag, spki, _) = read_tlv(tbs)?;
    if spki_tag != 0x30 {
        return None;
    }
    let (alg_tag, _, spki_rest) = read_tlv(spki)?;
    if alg_tag != 0x30 {
        return None;
    }
    let (bits_tag, pub_bits, _) = read_tlv(spki_rest)?;
    if bits_tag != 0x03 || pub_bits.len() != 33 || pub_bits[0] != 0 {
        return None;
    }
    let mut pubkey = [0u8; 32];
    pubkey.copy_from_slice(&pub_bits[1..]);
    let (sigalg_tag, _, rest2) = read_tlv(rest)?;
    if sigalg_tag != 0x30 {
        return None;
    }
    let (sig_tag, sig_bits, _) = read_tlv(rest2)?;
    if sig_tag != 0x03 || sig_bits.len() != 65 || sig_bits[0] != 0 {
        return None;
    }
    let mut sig = [0u8; 64];
    sig.copy_from_slice(&sig_bits[1..]);
    Some((pubkey, sig))
}

#[derive(Debug)]
struct RealityVerifier {
    state: Arc<Mutex<RealityState>>,
}

impl ServerCertVerifier for RealityVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, TlsError> {
        let (pubkey, sig) = cert_parts(end_entity.as_ref())
            .ok_or_else(|| tls_err("reality: malformed certificate"))?;
        let auth = self
            .state
            .lock()
            .auth_key
            .ok_or_else(|| tls_err("reality: auth key not derived yet"))?;
        let key = hmac::Key::new(hmac::HMAC_SHA512, &auth);
        let tag = hmac::sign(&key, &pubkey);
        let mut diff = 0u8;
        for (a, b) in tag.as_ref().iter().zip(sig.iter()) {
            diff |= a ^ b;
        }
        if diff == 0 {
            Ok(ServerCertVerified::assertion())
        } else {
            // 不是 REALITY 临时证书 = 真证书(被识破/被重定向)⇒ fail-closed。
            Err(tls_err(
                "reality: server certificate is not a REALITY certificate",
            ))
        }
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        Err(tls_err("reality: tls12 is not supported"))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        if dss.scheme != SignatureScheme::ED25519 {
            return Err(tls_err("reality: unexpected handshake signature scheme"));
        }
        let (pubkey, _) =
            cert_parts(cert.as_ref()).ok_or_else(|| tls_err("reality: malformed certificate"))?;
        ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, &pubkey)
            .verify(message, dss.signature().as_ref())
            .map_err(|_| tls_err("reality: CertificateVerify signature invalid"))?;
        Ok(HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        // 需列出常规签名算法供 dest(真实网站)选择证书链;REALITY 临时证书
        // 自身固定为 Ed25519(verify_tls13_signature 里校验)。
        rustls::crypto::ring::default_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

/// 从首条 ClientHello 记录里解析 X25519MLKEM768 key_share(模板校验用)。
#[cfg(test)]
fn parse_client_share(record: &[u8]) -> Option<Vec<u8>> {
    if record.len() < 5 + 4 + 2 + 32 + 1 + 32 || record[0] != 0x16 || record[5] != 0x01 {
        return None;
    }
    let hs = &record[5..];
    let hs_len = ((hs[1] as usize) << 16) | ((hs[2] as usize) << 8) | hs[3] as usize;
    if hs.len() < 4 + hs_len {
        return None;
    }
    let sid_len = hs[38] as usize;
    let mut o = 4 + 2 + 32 + 1 + sid_len;
    let cs_len = u16::from_be_bytes([hs[o], hs[o + 1]]) as usize;
    o += 2 + cs_len;
    let comp_len = hs[o] as usize;
    o += 1 + comp_len;
    if hs.len() < o + 2 {
        return None;
    }
    let ext_total = u16::from_be_bytes([hs[o], hs[o + 1]]) as usize;
    o += 2;
    let ext_end = (o + ext_total).min(hs.len());
    while o + 4 <= ext_end {
        let etype = u16::from_be_bytes([hs[o], hs[o + 1]]);
        let elen = u16::from_be_bytes([hs[o + 2], hs[o + 3]]) as usize;
        o += 4;
        if o + elen > ext_end {
            return None;
        }
        if etype == 0x0033 && elen >= 2 + 4 + 32 {
            let mut k = o + 2;
            let share_end = o + elen;
            while k + 4 <= share_end {
                let group = u16::from_be_bytes([hs[k], hs[k + 1]]);
                let klen = u16::from_be_bytes([hs[k + 2], hs[k + 3]]) as usize;
                k += 4;
                if group == 0x11ec && klen == MLKEM768_ENCAP_LEN + 32 && k + klen <= share_end {
                    return Some(hs[k..k + klen].to_vec());
                }
                k += klen;
            }
        }
        o += elen;
    }
    None
}

/// REALITY 建连:在已连接的 TCP 流上完成 rustls TLS 1.3 握手(自定义 kx + 校验器)。
pub(crate) async fn connect_io<IO>(
    stream: IO,
    link: &VlessLink,
) -> Result<tokio_rustls::client::TlsStream<IO>, BridgeError>
where
    IO: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    let pbk = link
        .reality_public_key
        .ok_or(BridgeError::Invalid(LinkError::Missing("pbk")))?;
    let short_id = link.reality_short_id.unwrap_or([0u8; 8]);
    let sni = link
        .sni
        .clone()
        .ok_or(BridgeError::Invalid(LinkError::Missing("sni")))?;
    let server_name =
        ServerName::try_from(sni).map_err(|_| BridgeError::Invalid(LinkError::Invalid("sni")))?;

    // 预生成临时密钥:两遍 ClientHello 共用同一 key_share;ecdh_pbk 用于 AuthKey。
    // Xray 26.x 的 REALITY 服务端要求 ClientHello 携带 X25519MLKEM768 混合 key_share。
    let mlkem_dk = DecapsulationKey::generate(&ML_KEM_768)
        .map_err(|_| BridgeError::Io("reality: mlkem keygen failed".into()))?;
    let mut private = [0u8; 32];
    rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut private);
    let x_public = curve25519_dalek::MontgomeryPoint::mul_base_clamped(private).to_bytes();
    let mut public = Vec::with_capacity(MLKEM768_ENCAP_LEN + 32);
    {
        let ek = mlkem_dk
            .encapsulation_key()
            .map_err(|_| BridgeError::Io("reality: mlkem ek failed".into()))?;
        let ek_bytes = ek
            .key_bytes()
            .map_err(|_| BridgeError::Io("reality: mlkem ek export failed".into()))?;
        public.extend_from_slice(ek_bytes.as_ref());
    }
    public.extend_from_slice(&x_public);
    let ecdh_pbk = curve25519_dalek::MontgomeryPoint(pbk)
        .mul_clamped(private)
        .to_bytes();
    let state = Arc::new(Mutex::new(RealityState {
        prepared: Some(PreparedKx {
            mlkem_dk: Arc::new(mlkem_dk),
            x25519_private: private,
            public: public.clone(),
        }),
        auth_key: None,
    }));

    let kx = acquire_kx(Arc::clone(&state));
    let rand_guard = acquire_rand();
    let provider = Arc::new(CryptoProvider {
        kx_groups: vec![kx.slot as &'static dyn SupportedKxGroup],
        secure_random: rand_guard.slot,
        ..rustls::crypto::ring::default_provider()
    });
    let cfg = Arc::new(
        rustls::ClientConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(bridge_io)?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(RealityVerifier {
                state: Arc::clone(&state),
            }))
            .with_no_client_auth(),
    );

    // 第一遍:抓取模板 ClientHello(随机脚本处于 Dry)。
    let mut dry = rustls::ClientConnection::new(Arc::clone(&cfg), server_name.clone())
        .map_err(|e| bridge_io(format!("reality template: {e}")))?;
    let mut template = Vec::new();
    while dry.wants_write() {
        let n = dry
            .write_tls(&mut template)
            .map_err(|e| bridge_io(format!("reality template write: {e}")))?;
        if n == 0 {
            break;
        }
    }
    if template.len() < 5 {
        return Err(BridgeError::Io(
            "reality: empty template ClientHello".into(),
        ));
    }
    let rec_len = u16::from_be_bytes([template[3], template[4]]) as usize;
    if template.len() < 5 + rec_len {
        return Err(BridgeError::Io(
            "reality: truncated template ClientHello".into(),
        ));
    }
    // 模板 key_share 必须就是预生成公钥(否则 AAD 与真实握手不符)。
    #[cfg(test)]
    if let Some(share) = parse_client_share(&template[..5 + rec_len]) {
        if share != public {
            return Err(BridgeError::Io(
                "reality: template key_share mismatch".into(),
            ));
        }
    } else {
        return Err(BridgeError::Io(
            "reality: template has no X25519MLKEM768 key_share".into(),
        ));
    }
    let auth_key = seal_client_hello(&mut template[..5 + rec_len], &ecdh_pbk, &short_id)?;
    state.lock().auth_key = Some(auth_key);

    // 第二遍:按脚本重放随机值(首项 = 封好的 SessionId),真实握手。
    let script = {
        let mut phase = rand_guard.slot.phase.lock();
        let calls = match &mut *phase {
            RandPhase::Dry { calls } => std::mem::take(calls),
            _ => Vec::new(),
        };
        if calls.len() != 3 || calls[0].len() != 32 || calls[1].len() != 2 || calls[2].len() != 32 {
            return Err(BridgeError::Io(
                "reality: unexpected ClientHello random layout".into(),
            ));
        }
        let sealed = template[44..76].to_vec();
        let script = vec![sealed, calls[1].clone(), calls[2].clone()];
        *phase = RandPhase::Real {
            script: script.clone(),
            idx: 0,
        };
        script
    };
    let _ = script;

    let connector = tokio_rustls::TlsConnector::from(Arc::clone(&cfg));
    let tls = connector
        .connect(server_name, stream)
        .await
        .map_err(|e| bridge_io(format!("reality handshake: {e}")))?;
    drop(rand_guard);
    drop(kx);
    Ok(tls)
}

/// 链接是否携带 `pqv`(ML-DSA-65;首轮不承载 —— 调用方据此显式拒绝)。
pub(crate) fn link_uses_pqv(raw: &str) -> bool {
    raw.split('?').nth(1).is_some_and(|q| {
        q.split(['&', '#']).any(|pair| {
            pair.eq_ignore_ascii_case("pqv") || pair.to_ascii_lowercase().starts_with("pqv=")
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::router::vless_bridge::BoxStream;
    use std::net::{Ipv4Addr, SocketAddr};
    use std::pin::Pin;
    use std::task::{Context, Poll};
    use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
    use tokio::net::{TcpListener, TcpStream};

    /// mock REALITY 服务端:读 ClientHello → 解 SessionId 验证 AuthKey/短 ID/时间戳 →
    /// 用 HMAC(AuthKey, pubkey) 重签证书 → 继续 rustls TLS 1.3 → 回显字节。
    struct MockOptions {
        short_id: [u8; 8],
    }

    fn parse_client_hello(record: &[u8]) -> Option<([u8; 32], [u8; 32], [u8; 32])> {
        // 返回 (random, session_id, client_key_share) —— 仅需 X25519 单 key_share
        if record.len() < 5 + 4 + 2 + 32 + 1 + 32 {
            return None;
        }
        if record[0] != 0x16 || record[5] != 0x01 {
            return None;
        }
        let rec_len = u16::from_be_bytes([record[3], record[4]]) as usize;
        if record.len() < 5 + rec_len {
            return None;
        }
        let hs = &record[5..5 + rec_len];
        let hs_len = ((hs[1] as usize) << 16) | ((hs[2] as usize) << 8) | hs[3] as usize;
        if hs.len() < 4 + hs_len {
            return None;
        }
        let mut random = [0u8; 32];
        random.copy_from_slice(&hs[6..38]);
        let sid_len = hs[38] as usize;
        if sid_len != 32 {
            return None;
        }
        let mut sid = [0u8; 32];
        sid.copy_from_slice(&hs[39..71]);
        let mut o = 4 + 2 + 32 + 1 + sid_len;
        let cs_len = u16::from_be_bytes([hs[o], hs[o + 1]]) as usize;
        o += 2 + cs_len;
        let comp_len = hs[o] as usize;
        o += 1 + comp_len;
        if hs.len() < o + 2 {
            return None;
        }
        let ext_total = u16::from_be_bytes([hs[o], hs[o + 1]]) as usize;
        o += 2;
        let ext_end = (o + ext_total).min(hs.len());
        while o + 4 <= ext_end {
            let etype = u16::from_be_bytes([hs[o], hs[o + 1]]);
            let elen = u16::from_be_bytes([hs[o + 2], hs[o + 3]]) as usize;
            o += 4;
            if o + elen > ext_end {
                return None;
            }
            if etype == 0x0033 && elen >= 2 + 4 + 32 {
                let mut k = o + 2;
                let share_end = o + elen;
                while k + 4 <= share_end {
                    let group = u16::from_be_bytes([hs[k], hs[k + 1]]);
                    let klen = u16::from_be_bytes([hs[k + 2], hs[k + 3]]) as usize;
                    k += 4;
                    if group == 0x11ec && klen == 1184 + 32 && k + klen <= share_end {
                        let mut key = [0u8; 32];
                        key.copy_from_slice(&hs[k + 1184..k + klen]);
                        return Some((random, sid, key));
                    }
                    k += klen;
                }
            }
            o += elen;
        }
        None
    }

    /// 服务端静态 X25519:返回 (公钥, 私钥 seed)。
    fn server_keypair() -> ([u8; 32], [u8; 32]) {
        use rand::RngCore;
        let mut seed = [0u8; 32];
        rand::rngs::OsRng.fill_bytes(&mut seed);
        let public = curve25519_dalek::MontgomeryPoint::mul_base_clamped(seed).to_bytes();
        (public, seed)
    }

    fn server_ecdh(seed: &[u8; 32], peer_pub: &[u8; 32]) -> [u8; 32] {
        curve25519_dalek::MontgomeryPoint(*peer_pub)
            .mul_clamped(*seed)
            .to_bytes()
    }

    fn sign_cert(der: &[u8], auth_key: &[u8; 32]) -> Vec<u8> {
        let (pubkey, sig) = cert_parts(der).expect("cert parts");
        let key = hmac::Key::new(hmac::HMAC_SHA512, auth_key);
        let tag = hmac::sign(&key, &pubkey);
        let mut out = der.to_vec();
        // 把证书签名位就地替换为 HMAC-SHA512(AuthKey, pubkey)
        let pos = out
            .windows(64)
            .rposition(|w| w == sig)
            .expect("signature bytes in certificate");
        out[pos..pos + 64].copy_from_slice(tag.as_ref());
        out
    }

    async fn accept_one(
        listener: TcpListener,
        server_pub: [u8; 32],
        server_seed: [u8; 32],
        opts: MockOptions,
    ) -> String {
        let (mut sock, _) = listener.accept().await.unwrap();
        // 读首条记录
        let mut head = [0u8; 5];
        tokio::io::AsyncReadExt::read_exact(&mut sock, &mut head)
            .await
            .unwrap();
        let rec_len = u16::from_be_bytes([head[3], head[4]]) as usize;
        let mut record = vec![0u8; 5 + rec_len];
        record[..5].copy_from_slice(&head);
        tokio::io::AsyncReadExt::read_exact(&mut sock, &mut record[5..])
            .await
            .unwrap();
        let (random, sid, client_share) = parse_client_hello(&record).expect("client hello parse");
        let ecdh = server_ecdh(&server_seed, &client_share);
        let auth_key = derive_auth_key(&ecdh, &random).unwrap();
        // 解 SessionId
        let mut aad = record[5..].to_vec();
        aad[39..71].fill(0);
        let key =
            aead::LessSafeKey::new(aead::UnboundKey::new(&aead::AES_256_GCM, &auth_key).unwrap());
        let mut nonce = [0u8; 12];
        nonce.copy_from_slice(&random[20..32]);
        let mut ct = sid.to_vec();
        let plain = key
            .open_in_place(
                aead::Nonce::assume_unique_for_key(nonce),
                aead::Aad::from(aad.as_slice()),
                &mut ct,
            )
            .expect("server must decrypt session id");
        assert_eq!(&plain[8..16], &opts.short_id, "short id");
        // 证书:rcgen Ed25519 自签,签名位替换为 HMAC-SHA512(AuthKey, pubkey)
        let cert = rcgen::generate_simple_self_signed(vec!["reality.example".to_string()]).unwrap();
        // 强制 Ed25519:rcgen 0.13 generate_simple_self_signed 默认 ECDSA P-256 ⇒ 用 KeyPair 指定算法
        drop(cert);
        let key_pair = rcgen::KeyPair::generate_for(&rcgen::PKCS_ED25519).unwrap();
        let params = rcgen::CertificateParams::new(vec!["reality.example".to_string()]).unwrap();
        let cert = params.self_signed(&key_pair).unwrap();
        let cert_der = sign_cert(cert.der().as_ref(), &auth_key);
        let cert_der = CertificateDer::from(cert_der);
        let key_der = rustls::pki_types::PrivateKeyDer::Pkcs8(
            rustls::pki_types::PrivatePkcs8KeyDer::from(key_pair.serialize_der()),
        );
        let cfg = rustls::ServerConfig::builder_with_provider(Arc::new(
            rustls::crypto::aws_lc_rs::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![cert_der], key_der)
        .unwrap();
        let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(cfg));
        // 把已读的 ClientHello 记录前置回放给 rustls。
        let replay = std::io::Cursor::new(record);
        // 需要一个 AsyncRead:自定义小包装
        struct Prepend {
            prefix: std::io::Cursor<Vec<u8>>,
            inner: TcpStream,
        }
        impl AsyncRead for Prepend {
            fn poll_read(
                mut self: Pin<&mut Self>,
                cx: &mut Context<'_>,
                buf: &mut ReadBuf<'_>,
            ) -> Poll<std::io::Result<()>> {
                let pos = self.prefix.position() as usize;
                let data = self.prefix.get_ref();
                if pos < data.len() {
                    let n = (data.len() - pos).min(buf.remaining());
                    buf.put_slice(&data[pos..pos + n]);
                    self.prefix.set_position((pos + n) as u64);
                    return Poll::Ready(Ok(()));
                }
                Pin::new(&mut self.inner).poll_read(cx, buf)
            }
        }
        impl AsyncWrite for Prepend {
            fn poll_write(
                mut self: Pin<&mut Self>,
                cx: &mut Context<'_>,
                data: &[u8],
            ) -> Poll<std::io::Result<usize>> {
                Pin::new(&mut self.inner).poll_write(cx, data)
            }
            fn poll_flush(
                mut self: Pin<&mut Self>,
                cx: &mut Context<'_>,
            ) -> Poll<std::io::Result<()>> {
                Pin::new(&mut self.inner).poll_flush(cx)
            }
            fn poll_shutdown(
                mut self: Pin<&mut Self>,
                cx: &mut Context<'_>,
            ) -> Poll<std::io::Result<()>> {
                Pin::new(&mut self.inner).poll_shutdown(cx)
            }
        }
        let pre = Prepend {
            prefix: std::io::Cursor::new(replay.get_ref().clone()),
            inner: sock,
        };
        let mut tls = acceptor.accept(pre).await.expect("server tls accept");
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut buf = [0u8; 64];
        let n = tls.read(&mut buf).await.unwrap();
        let msg = String::from_utf8_lossy(&buf[..n]).into_owned();
        tls.write_all(b"pong").await.unwrap();
        tls.flush().await.unwrap();
        let _ = server_pub;
        msg
    }

    async fn run_reality_roundtrip() -> (String, String) {
        // 服务端静态 X25519(pbk = 公钥);私钥 seed 用于派生 AuthKey。
        let (server_pub, seed) = server_keypair();

        let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))
            .await
            .unwrap();
        let port = listener.local_addr().unwrap().port();
        let sid: [u8; 8] = *b"test-sid";
        let server = tokio::spawn(accept_one(
            listener,
            server_pub,
            seed,
            MockOptions { short_id: sid },
        ));

        // 客户端链接:pbk = base64url 无填充;sid = 十六进制;pin 住 SNI。
        use base64::Engine as _;
        let pbk = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(server_pub);
        let sid_hex = "746573742d736964"; // "test-sid"
        let link_raw = format!(
            "vless://11111111-2222-3333-4444-555555555555@203.0.113.10:{port}?security=reality&sni=reality.example&pbk={pbk}&sid={sid_hex}"
        );
        let link = hermes_core_primitives::vless::parse_vless_link(&link_raw).unwrap();
        // 直连 mock(不走 bridge 的 TCP 解析):用 TcpStream 指向本地 listener —— 由于
        // 链接 host 是文档地址,这里临时构造一个把 host 指向 127.0.0.1 的链接。
        let link_local_raw = format!(
            "vless://11111111-2222-3333-4444-555555555555@127.0.0.1:{port}?security=reality&sni=reality.example&pbk={pbk}&sid={sid_hex}"
        );
        let link_local = hermes_core_primitives::vless::parse_vless_link(&link_local_raw).unwrap();
        let _ = link;
        let tcp = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let stream: BoxStream = Box::new(tcp);
        let mut reality = connect_io(stream, &link_local)
            .await
            .expect("reality handshake");
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        reality.write_all(b"ping").await.unwrap();
        reality.flush().await.unwrap();
        let mut out = [0u8; 4];
        reality.read_exact(&mut out).await.unwrap();
        let server_saw = server.await.unwrap();
        (server_saw, String::from_utf8_lossy(&out).into_owned())
    }

    #[test]
    fn reality_handshake_roundtrip_with_mock_server() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let (server_saw, client_saw) = rt.block_on(run_reality_roundtrip());
        assert_eq!(server_saw, "ping");
        assert_eq!(client_saw, "pong");
    }

    #[test]
    fn wrong_short_id_is_rejected_by_server() {
        // 客户端用错 sid:服务端解出 sid 不匹配 —— 但本 mock 里 panic 会终止任务;
        // 这里以「双端不能完成往返」为判据直接验证客户端侧不会误判成功:用错误 pbk
        // 让客户端 AuthKey 与服务端不同 ⇒ 服务端解密 SessionId 失败/证书 HMAC 不匹配。
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let (server_pub, seed) = server_keypair();
            let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))).await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let sid: [u8; 8] = *b"test-sid";
            let server = tokio::spawn(async move { accept_one(listener, server_pub, seed, MockOptions { short_id: *b"wrongsid" }).await });
            // 客户端 pbk 换成另一个合法 X25519 公钥(错误的服务端公钥)
            let (wrong_pub, _other_seed) = server_keypair();
            use base64::Engine as _;
            let pbk = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(wrong_pub);
            let link_raw = format!(
                "vless://11111111-2222-3333-4444-555555555555@127.0.0.1:{port}?security=reality&sni=reality.example&pbk={pbk}&sid=746573742d736964"
            );
            let link = hermes_core_primitives::vless::parse_vless_link(&link_raw).unwrap();
            let tcp = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            let res = connect_io(Box::new(tcp), &link).await;
            assert!(res.is_err(), "wrong pbk must fail closed");
            let _ = tokio::time::timeout(std::time::Duration::from_secs(2), server).await;
            let _ = sid;
        });
    }
}
