//! Argon2id 密码哈希(自 hermes-router-gateway crypto.rs 迁入,RECTIFY_V3 D7)。
//! 口令用 argon2(低熵);参数与既有 PHC 完全一致,存量哈希无需迁移。

use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;

/// Argon2id 参数(OWASP 推荐 m≥19 MiB;取交互式档 64 MiB / t=3 / p=4)。
/// 旧哈希(PHC 字符串内嵌参数)仍可验证:verify 按哈希自带参数执行。
const ARGON2_M_COST_KIB: u32 = 65_536;
const ARGON2_T_COST: u32 = 3;
const ARGON2_P_COST: u32 = 4;

/// Argon2id 哈希(PHC 字符串,盐随机)
pub fn hash_password(password: &str) -> Result<String, argon2::password_hash::Error> {
    let salt = SaltString::generate(&mut rand::rngs::OsRng);
    let params = argon2::Params::new(ARGON2_M_COST_KIB, ARGON2_T_COST, ARGON2_P_COST, None)
        .expect("static argon2 params");
    Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params)
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
}

/// 固定 dummy 哈希(进程内生成一次):未知账号登录时也执行一次 Argon2
/// 验证,抹平「账号不存在」与「口令错误」的时序差。
pub fn dummy_password_hash() -> &'static str {
    static DUMMY: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    DUMMY.get_or_init(|| {
        hash_password("hermes-router-dummy-timing-equalizer")
            .expect("dummy password hash must never fail")
    })
}

/// 校验密码,内部自动解析 PHC 参数
pub fn verify_password(password: &str, hash: &str) -> Result<bool, argon2::password_hash::Error> {
    let parsed = PasswordHash::new(hash)?;
    let params = argon2::Params::new(ARGON2_M_COST_KIB, ARGON2_T_COST, ARGON2_P_COST, None)
        .expect("static argon2 params");
    Ok(
        Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params)
            .verify_password(password.as_bytes(), &parsed)
            .is_ok(),
    )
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
}
