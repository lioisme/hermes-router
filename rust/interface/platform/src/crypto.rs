//! 密码哈希(BP §11:argon2;ATLAS_V1 D12 收归 account::password 单源)、
//! API 密钥哈希与凭据 AEAD 领域封装。
//! 口令用 argon2(低熵);API key 为高熵随机令牌,用 SHA-256 哈希查表;
//! 渠道 api_key 与用户 API 密钥需要可逆(回看/调用期取用),用 AES-256-GCM
//! 加密落库(CHANNEL_V1 D1;PORTAL_V1 §6.3)。
//!
//! STACK_V1 S1.1:AEAD/主密钥派生/SHA-256 原语收敛 `hermes_core_primitives::crypto`
//! 唯一实现(与 account::senders、http-auth::keys 的历史同构/散点实现合一);
//! 本模块仅保留**AAD 域绑定**的领域封装(渠道/API 密钥两域),密文 wire
//! 形态 `nonce(12B) || ciphertext+tag` 与历史实现逐字节兼容,存量零迁移。

use hermes_core_primitives::crypto::{self, CryptoError};

// ─── 密码哈希(ATLAS_V1 D12 去重)────────────────────────────────────────────
// Argon2id 实现(同参数 m=64MiB/t=3/p=4,PHC 兼容)收归 hermes_router_account::password
// 单一来源;网关侧原实现退役,re-export 维持调用点形态(crypto::hash_password 等)。

pub use hermes_router_account::password::{dummy_password_hash, hash_password, verify_password};

/// API key 完整明文 → SHA-256 hex(存储形态;查表即验真)。
/// STACK_V1 S1.1:派生单源沉 `shared::crypto`,http-auth::keys 与本函数
/// 均为其 re-export(创建与验真同一实现)。
pub fn sha256_hex(data: &[u8]) -> String {
    crypto::sha256_hex(data)
}

/// 渠道凭据 AEAD(AAD 绑定 `hermes-router:channel:{channel_id}`,CHANNEL_V1 D1)。
/// DUBNIUM D8(令⑪域单源):**写面原语退役于本域** —— 生产封域 =
/// `credential_secret`(`hermes-router:credential:{id}`);本模块 `decrypt` 仅存量
/// 重加密钩子只读消费,`encrypt` 仅负控夹具构造引用(旧域密文形态),禁新增调用点。
pub mod channel_secret {
    use super::{crypto, CryptoError};

    /// 旧渠道域密封原语:仅负控夹具/单测构造旧域密文形态用(生产写面
    /// 零调用;DUBNIUM D8 域单源)。
    pub fn encrypt(secret: &str, channel_id: i64, plain: &str) -> Result<Vec<u8>, CryptoError> {
        crypto::seal(
            secret,
            &format!("hermes-router:channel:{channel_id}"),
            plain.as_bytes(),
        )
    }

    pub fn decrypt(secret: &str, channel_id: i64, cipher: &[u8]) -> Result<String, CryptoError> {
        crypto::open(
            secret,
            &format!("hermes-router:channel:{channel_id}"),
            cipher,
        )
    }

    /// 凭据末 4 位提示(掩码展示用);空串原样返回。
    pub fn key_hint(plain: &str) -> String {
        let tail: String = plain.chars().rev().take(4).collect();
        let mut hint = "••••".to_string();
        hint.push_str(&tail.chars().rev().collect::<String>());
        hint
    }
}

/// RADON_V1 D7(令④;INV-RD-08):用户提交凭据 AEAD —— AAD 绑定
/// `hermes-router:credential:{channel_credential_id}`。与渠道域隔离:
/// 同一实例下多凭据的密文互换必败(旧 `hermes-router:channel:{id}` 只读过渡)。
pub mod credential_secret {
    use super::{crypto, CryptoError};

    pub fn encrypt(secret: &str, credential_id: i64, plain: &str) -> Result<Vec<u8>, CryptoError> {
        crypto::seal(
            secret,
            &format!("hermes-router:credential:{credential_id}"),
            plain.as_bytes(),
        )
    }

    pub fn decrypt(secret: &str, credential_id: i64, cipher: &[u8]) -> Result<String, CryptoError> {
        crypto::open(
            secret,
            &format!("hermes-router:credential:{credential_id}"),
            cipher,
        )
    }

    pub fn rotate(
        old_secret: &str,
        new_secret: &str,
        credential_id: i64,
        cipher: &[u8],
    ) -> Result<Vec<u8>, CryptoError> {
        crypto::rotate(
            old_secret,
            new_secret,
            &format!("hermes-router:credential:{credential_id}"),
            cipher,
        )
    }
}

/// OGANESSON_V1 T4.1(F3):实例出网代理 AEAD —— AAD 绑定
/// `hermes-router:instance-proxy:{instance_id}`(与凭据域隔离;密文互换必败)。
pub mod instance_proxy_secret {
    use super::{crypto, CryptoError};

    pub fn encrypt(secret: &str, instance_id: i64, plain: &str) -> Result<Vec<u8>, CryptoError> {
        crypto::seal(
            secret,
            &format!("hermes-router:instance-proxy:{instance_id}"),
            plain.as_bytes(),
        )
    }

    pub fn decrypt(secret: &str, instance_id: i64, cipher: &[u8]) -> Result<String, CryptoError> {
        crypto::open(
            secret,
            &format!("hermes-router:instance-proxy:{instance_id}"),
            cipher,
        )
    }
}

/// 支付通道密钥 AEAD(BISMUTH_V1):AAD 绑定 `hermes-router:payment:{provider_id}`
/// —— 第五密文域(shared::crypto 域纪律注释同步)。解密可达点 = 支付适配器装配
/// 与管理端 reveal(BI-14 白名单臂);明文零外泄零入日志(C-6 扩词)。
pub mod payment_secret {
    use super::{crypto, CryptoError};

    pub fn encrypt(secret: &str, provider_id: i64, plain: &str) -> Result<Vec<u8>, CryptoError> {
        crypto::seal(
            secret,
            &format!("hermes-router:payment:{provider_id}"),
            plain.as_bytes(),
        )
    }

    pub fn decrypt(secret: &str, provider_id: i64, cipher: &[u8]) -> Result<String, CryptoError> {
        crypto::open(
            secret,
            &format!("hermes-router:payment:{provider_id}"),
            cipher,
        )
    }

    pub fn rotate(
        old_secret: &str,
        new_secret: &str,
        provider_id: i64,
        cipher: &[u8],
    ) -> Result<Vec<u8>, CryptoError> {
        crypto::rotate(
            old_secret,
            new_secret,
            &format!("hermes-router:payment:{provider_id}"),
            cipher,
        )
    }
}

/// 用户 API 密钥 AEAD(PORTAL_V1 §6.3):AAD 绑定 `hermes-router:apikey:{key_id}`,
/// 与渠道凭据域隔离(换域解密必败)。仅密钥回看端点可达(C-7)。
pub mod api_key_secret {
    use super::{crypto, CryptoError};

    pub fn encrypt(secret: &str, key_id: i64, plain: &str) -> Result<Vec<u8>, CryptoError> {
        crypto::seal(
            secret,
            &format!("hermes-router:apikey:{key_id}"),
            plain.as_bytes(),
        )
    }

    pub fn decrypt(secret: &str, key_id: i64, cipher: &[u8]) -> Result<String, CryptoError> {
        crypto::open(secret, &format!("hermes-router:apikey:{key_id}"), cipher)
    }

    /// PINNACLE_V1 D0:主密钥轮换重密封(同渠道凭据域纪律)。
    pub fn rotate(
        old_secret: &str,
        new_secret: &str,
        key_id: i64,
        cipher: &[u8],
    ) -> Result<Vec<u8>, CryptoError> {
        crypto::rotate(
            old_secret,
            new_secret,
            &format!("hermes-router:apikey:{key_id}"),
            cipher,
        )
    }
}

/// 上游 OAuth 在途流载荷 AAD 前缀(DARMSTADTIUM_V1 D6/TG06:轮换域单源 ——
/// api::db::upstream_flows 写读面与本仓轮换面共用此常量,禁两处手搓)。
pub const UPSTREAM_FLOW_AAD_PREFIX: &str = "hermes-router:upstreamflow:";

/// 钱包兑换码 AEAD(DARMSTADTIUM_V1 D7/TG06 F4):AAD 绑定
/// `hermes-router:redeem:{code_hash}`(hash = 插入前已知的唯一身份 —— AUTOINCREMENT
/// id 插入前不可知,故域绑定 hash;hash 本身入列不泄密)。明文唯一出口 =
/// 创建响应一次 + reveal 端点;**hash 仅核销查表索引,非口令哈希语义**。
pub mod redeem_secret {
    use super::{crypto, CryptoError};

    pub fn encrypt(secret: &str, code_hash: &str, plain: &str) -> Result<Vec<u8>, CryptoError> {
        crypto::seal(
            secret,
            &format!("hermes-router:redeem:{code_hash}"),
            plain.as_bytes(),
        )
    }

    pub fn decrypt(secret: &str, code_hash: &str, cipher: &[u8]) -> Result<String, CryptoError> {
        crypto::open(secret, &format!("hermes-router:redeem:{code_hash}"), cipher)
    }

    /// 主密钥轮换重密封(同渠道凭据域纪律;注册表 = db::secrets 域 8)。
    pub fn rotate(
        old_secret: &str,
        new_secret: &str,
        code_hash: &str,
        cipher: &[u8],
    ) -> Result<Vec<u8>, CryptoError> {
        crypto::rotate(
            old_secret,
            new_secret,
            &format!("hermes-router:redeem:{code_hash}"),
            cipher,
        )
    }
}

/// 生产者上游连接凭据 AEAD（PLUTONIUM_V1 D3）：AAD 绑定
/// `hermes-router:provider:{connection_id}`，与渠道/支付/API key 域隔离。
pub mod provider_secret {
    use super::{crypto, CryptoError};

    pub fn encrypt(secret: &str, connection_id: i64, plain: &str) -> Result<Vec<u8>, CryptoError> {
        crypto::seal(
            secret,
            &format!("hermes-router:provider:{connection_id}"),
            plain.as_bytes(),
        )
    }

    pub fn decrypt(secret: &str, connection_id: i64, cipher: &[u8]) -> Result<String, CryptoError> {
        crypto::open(
            secret,
            &format!("hermes-router:provider:{connection_id}"),
            cipher,
        )
    }

    pub fn rotate(
        old_secret: &str,
        new_secret: &str,
        connection_id: i64,
        cipher: &[u8],
    ) -> Result<Vec<u8>, CryptoError> {
        crypto::rotate(
            old_secret,
            new_secret,
            &format!("hermes-router:provider:{connection_id}"),
            cipher,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_hash_verify() {
        let hash = hash_password("s3cret!密码").unwrap();
        assert!(hash.starts_with("$argon2id$"));
        assert!(verify_password("s3cret!密码", &hash).unwrap());
        assert!(!verify_password("wrong", &hash).unwrap());
        assert!(verify_password("x", "not-a-hash").is_err());
    }

    #[test]
    fn sha256_hex_is_deterministic_and_fixed_width() {
        let a = sha256_hex(b"abc");
        let b = sha256_hex(b"abc");
        let c = sha256_hex(b"abd");
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert_eq!(a.len(), 64);
        // 官方向量:SHA-256("abc") = ba7816bf...
        assert!(a.starts_with("ba7816bf"));
    }

    #[test]
    fn channel_secret_roundtrip_and_aad_binding() {
        let secret = "aabbccdd".repeat(8); // 32B hex
        let ct = channel_secret::encrypt(&secret, 7, "sk-upstream-key").unwrap();
        assert_ne!(ct, b"sk-upstream-key");
        assert_eq!(
            channel_secret::decrypt(&secret, 7, &ct).unwrap(),
            "sk-upstream-key"
        );
        // AAD 绑定 channel id:换 id 解密必须失败
        assert!(channel_secret::decrypt(&secret, 8, &ct).is_err());
        // 主密钥不符必须失败
        assert!(channel_secret::decrypt("eeeeffff".repeat(8).as_str(), 7, &ct).is_err());
        // 密文被篡改必须失败
        let mut tampered = ct.clone();
        tampered[13] ^= 0xFF;
        assert!(channel_secret::decrypt(&secret, 7, &tampered).is_err());
        // 短密文拒解
        assert!(channel_secret::decrypt(&secret, 7, &[0u8; 5]).is_err());
        // 32 字节 base64 主密钥亦可
        use base64::Engine;
        let b64 = base64::engine::general_purpose::STANDARD.encode([7u8; 32]);
        let ct2 = channel_secret::encrypt(&b64, 1, "k2").unwrap();
        assert_eq!(channel_secret::decrypt(&b64, 1, &ct2).unwrap(), "k2");
    }

    #[test]
    fn channel_secret_hint_masks_key() {
        assert_eq!(channel_secret::key_hint("sk-1234abcd"), "••••abcd");
        assert_eq!(channel_secret::key_hint("ab"), "••••ab");
        assert_eq!(channel_secret::key_hint(""), "••••");
    }

    /// PLUTONIUM_V1 D3：生产者连接凭据 AEAD 往返 + AAD 域隔离。
    #[test]
    fn provider_secret_roundtrip_and_domain_binding() {
        let secret = "aabbccdd".repeat(8);
        let ct = provider_secret::encrypt(&secret, 42, "sk-provider").unwrap();
        assert_eq!(
            provider_secret::decrypt(&secret, 42, &ct).unwrap(),
            "sk-provider"
        );
        assert!(provider_secret::decrypt(&secret, 43, &ct).is_err());
        assert!(provider_secret::decrypt(&secret, 42, &[0u8; 5]).is_err());
    }

    /// PORTAL_V1 T1.1:API 密钥 AEAD 往返 + 域隔离(AAD 绑定 key id)。
    #[test]
    fn api_key_secret_roundtrip_and_domain_binding() {
        let secret = "aabbccdd".repeat(8); // 32B hex
        let ct = api_key_secret::encrypt(&secret, 42, "sk-hermes-router-abc").unwrap();
        assert_eq!(
            api_key_secret::decrypt(&secret, 42, &ct),
            Ok("sk-hermes-router-abc".to_string())
        );
        // AAD 绑定 key id:换 id 解密必须失败
        assert!(api_key_secret::decrypt(&secret, 43, &ct).is_err());
        // 与渠道凭据域隔离:同 id 不同域互解必败
        assert!(channel_secret::decrypt(&secret, 42, &ct).is_err());
        // 主密钥不符必须失败
        assert!(api_key_secret::decrypt("eeeeffff".repeat(8).as_str(), 42, &ct).is_err());
    }
}

#[cfg(test)]
mod rotate_tests {
    use super::*;

    /// PINNACLE_V1 D0 纯函数臂(网关持有域):rotate 与 encrypt/decrypt 密封往返
    /// 等价 —— 新钥可解、旧钥必败、AAD 域绑定维持、旧钥不符即失败。
    /// DUBNIUM D8:渠道凭据域 = credential_secret(凭据行 id AAD);account 两域
    /// (mail_senders/oauth_providers)同型断言由 tests/rotate_secret.rs 经真实
    /// 表行覆盖。
    #[test]
    fn crypto_domain_rotation_roundtrip() {
        let old = "aabbccdd".repeat(8);
        let new = "11223344".repeat(8);

        let ct = credential_secret::encrypt(&old, 7, "sk-up").unwrap();
        let rot = credential_secret::rotate(&old, &new, 7, &ct).unwrap();
        assert_eq!(credential_secret::decrypt(&new, 7, &rot).unwrap(), "sk-up");
        assert!(credential_secret::decrypt(&old, 7, &rot).is_err());
        // AAD 域绑定维持:换凭据行 id 解旋转后的密文必败
        assert!(credential_secret::decrypt(&new, 8, &rot).is_err());
        // 旧钥不符 → 旋转失败(绝不解出半态)
        assert!(credential_secret::rotate("ffffffff".repeat(8).as_str(), &new, 7, &ct).is_err());

        let ct = api_key_secret::encrypt(&old, 42, "sk-user").unwrap();
        let rot = api_key_secret::rotate(&old, &new, 42, &ct).unwrap();
        assert_eq!(api_key_secret::decrypt(&new, 42, &rot).unwrap(), "sk-user");
        assert!(api_key_secret::decrypt(&old, 42, &rot).is_err());
    }
}
