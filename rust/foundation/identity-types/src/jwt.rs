//! JWT 无状态认证(自 hermes-router-gateway jwt.rs 迁入,RECTIFY_V3 D7;
//! APOGEE_V1 D4.3/D4.4 升级)。
//!
//! * Access Token:含 user_id(sub)、exp、iat、**ver**(token_version 签发
//!   快照;鉴权关节逐请求比对 `users.token_version` → 强制登出/改密即时生效,
//!   不变量 V6);历史幽灵字段 `jti`(从不消费)随本期物理退役。
//! * Refresh Token:长期,含 user_id、ver 快照、jti(单次消费检测;
//!   消费裁决 = `used_refresh_jti` 表,D1)。
//! * **TTL 为签发期入参**(管理员可控键 `jwt_access_ttl_secs`/
//!   `jwt_refresh_ttl_secs`,`account::settings` 逐请求读取;env
//!   `JWT_ACCESS_TTL/JWT_REFRESH_TTL` 物理退役,AP11 禁回潮)。
//! * jti 单次消费为**持久化裁决**(TUNGSTEN_V1 D1:`used_refresh_jti` 表,
//!   `INSERT OR IGNORE` 原子判重;旧进程内存缓存重启即清空 ⇒ 重启窗口内
//!   已消费 refresh 可重放一次,历史审计 A-01)。本模块仍不接触
//!   数据库:消费与清扫由呈现层经 `store::consume_refresh_jti` 执行。
//!
//! 密钥材料(JWT_SECRET/OLD)属部署机密,不入库不入 settings 登记表(§13.8)。
//! 本模块不接触数据库;`revoke_all_sessions` 亦由呈现层经 store 完成,
//! 保持 jwt 模块纯计算(与 gateway 版的差异:去除 sqlx 依赖)。

use {
    chrono::{DateTime, Utc},
    jsonwebtoken::{decode, encode, Algorithm, DecodingKey, EncodingKey, Header, Validation},
    serde::{Deserialize, Serialize},
};

/// JWT 计算域中性错误(UNHEXQUADIUM_V1 TH-WP-07:自 AccountError 析出的身份原语
/// 错误面;account 侧经 `From<JwtError>` 保持既有错误链零变化)。
#[derive(Debug, thiserror::Error)]
pub enum JwtError {
    #[error("{0}")]
    Invalid(String),
    #[error("token expired")]
    Expired,
}

pub type JwtResult<T> = Result<T, JwtError>;

const ISSUER: &str = "hermes-router";
const AUDIENCE: &str = "hermes-router";
const REFRESH_JWT_ISSUER: &str = "hermes-router-refresh";

/// Access token 的 JWT claims(APOGEE_V1:`ver` = users.token_version 快照,
/// 验签方即时比对兑现强制登出;`jti` 幽灵字段退役,存量串多余键经 serde
/// 未知字段忽略零失效)。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Claims {
    pub sub: String,
    /// Session id (`user_sessions.id`); every access token is bound to one.
    pub sid: String,
    pub iat: i64,
    pub exp: i64,
    pub aud: String,
    pub iss: String,
    pub ver: i64,
}

/// Refresh token 的 JWT claims。`ver` = users.token_version 签发快照。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RefreshClaims {
    pub sub: String,
    pub sid: String,
    pub jti: String,
    pub iat: i64,
    pub exp: i64,
    pub aud: String,
    pub iss: String,
    pub ver: i64,
}

/// refresh 验证裁决(纯验签结果;jti 单次消费由呈现层经
/// `store::consume_refresh_jti` 落表执行 —— TUNGSTEN_V1 D1)。
#[derive(Debug, Clone)]
pub struct RefreshVerdict {
    pub user_id: String,
    pub token_version: i64,
    pub sid: String,
    /// 本次 refresh 的 jti(消费裁决键)。
    pub jti: String,
    /// 过期时刻(epoch 秒;消费行 TTL 依据)。
    pub expires_at: i64,
}

/// JWT 签发/验签服务(HS256,支持密钥轮换)。
#[derive(Clone)]
pub struct JwtService {
    secret: zeroize::Zeroizing<[u8; 32]>,
    old_secret: Option<zeroize::Zeroizing<[u8; 32]>>,
}

/// TUNGSTEN_V1 D2:JWT 签名密钥内存驻留零化(drop 即擦)。
fn key_bytes(hex_str: &str) -> zeroize::Zeroizing<[u8; 32]> {
    let bytes = hex::decode(hex_str).expect("JWT secret must be 64 hex chars (32 bytes)");
    let mut key = [0u8; 32];
    key.copy_from_slice(&bytes);
    zeroize::Zeroizing::new(key)
}

impl JwtService {
    pub fn new(secret_hex: &str, old_secret_hex: Option<&str>) -> Self {
        Self {
            secret: key_bytes(secret_hex),
            old_secret: old_secret_hex.map(key_bytes),
        }
    }

    /// 生成随机密钥(未配置 JWT_SECRET 时的开发兜底;重启后会话失效)。
    pub fn generate_secret() -> String {
        let mut bytes = [0u8; 32];
        rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut bytes);
        hex::encode(bytes)
    }

    /// 签发 access(TTL = 签发期入参,由调用方逐请求读 settings;APOGEE D4.3)。
    pub fn issue_access(
        &self,
        user_id: &str,
        token_version: i64,
        sid: &str,
        access_ttl_secs: i64,
    ) -> JwtResult<String> {
        // TG05/D1:取时钟恒走全程序唯一取时钟点(shared::time;iat/exp 恒 epoch 秒)
        let now = hermes_core_primitives::time::now_epoch();
        let claims = Claims {
            sub: user_id.to_string(),
            sid: sid.to_string(),
            iat: now,
            exp: now + access_ttl_secs,
            aud: AUDIENCE.to_string(),
            iss: ISSUER.to_string(),
            ver: token_version,
        };
        self.encode(&claims)
    }

    pub fn issue_refresh(
        &self,
        user_id: &str,
        token_version: i64,
        sid: &str,
        jti: &str,
        refresh_ttl_secs: i64,
    ) -> JwtResult<String> {
        // TG05/D1:取时钟恒走全程序唯一取时钟点(shared::time)
        let now = hermes_core_primitives::time::now_epoch();
        let claims = RefreshClaims {
            sub: user_id.to_string(),
            sid: sid.to_string(),
            jti: jti.to_string(),
            iat: now,
            exp: now + refresh_ttl_secs,
            aud: AUDIENCE.to_string(),
            iss: REFRESH_JWT_ISSUER.to_string(),
            ver: token_version,
        };
        self.encode(&claims)
    }

    fn encode<T: Serialize>(&self, claims: &T) -> JwtResult<String> {
        encode(
            &Header::new(Algorithm::HS256),
            claims,
            &EncodingKey::from_secret(&*self.secret),
        )
        .map_err(|e| JwtError::Invalid(e.to_string()))
    }

    /// 验签 access token(优先新密钥,失败后用旧密钥 → 平滑轮换)。
    /// `ver` 与 `users.token_version` 的即时比对由鉴权关节执行(V6)。
    pub fn verify_access(&self, token: &str) -> JwtResult<Claims> {
        let mut validation = Validation::new(Algorithm::HS256);
        validation.set_issuer(&[ISSUER]);
        validation.set_audience(&[AUDIENCE]);
        validation.set_required_spec_claims(&["exp", "sub", "iat"]);
        // DID-V-001:jsonwebtoken 默认 leeway=60s,过期 access 令牌在到期后一分钟内
        // 仍被接受(计费面安全缺陷);收窄为 5s,仅容忍时钟偏斜。
        validation.leeway = 5;
        let decode_with = |key: &[u8; 32]| -> JwtResult<Claims> {
            decode::<Claims>(token, &DecodingKey::from_secret(key), &validation)
                .map(|d| d.claims)
                .map_err(|e| JwtError::Invalid(e.to_string()))
        };
        decode_with(&self.secret)
            .or_else(|_| match self.old_secret {
                Some(ref old) => decode_with(old),
                None => Err(JwtError::Invalid("signature or claims invalid".into())),
            })
            .map_err(|e| match e {
                JwtError::Invalid(_) => JwtError::Invalid("signature or claims invalid".into()),
                other => other,
            })
    }

    /// 验证 refresh JWT:签名 + 过期 + sub 非空。返回签发快照 ver 与 jti/过期
    /// (消费裁决由呈现层落表执行,TUNGSTEN_V1 D1 —— 本函数保持纯计算,
    /// 不接触数据库的 crate 纪律不变)。
    pub fn verify_refresh(&self, token: &str) -> JwtResult<RefreshVerdict> {
        let mut validation = Validation::new(Algorithm::HS256);
        validation.set_issuer(&[REFRESH_JWT_ISSUER]);
        validation.set_audience(&[AUDIENCE]);
        validation.set_required_spec_claims(&["exp", "sub", "jti"]);
        let claims =
            decode::<RefreshClaims>(token, &DecodingKey::from_secret(&*self.secret), &validation)
                .map_err(|e| JwtError::Invalid(e.to_string()))?
                .claims;
        let exp_dt: DateTime<Utc> =
            DateTime::from_timestamp(claims.exp, 0).unwrap_or_else(Utc::now);
        if exp_dt < Utc::now() {
            return Err(JwtError::Expired);
        }
        if claims.sub.trim().is_empty() {
            return Err(JwtError::Invalid("invalid user_id in refresh token".into()));
        }
        Ok(RefreshVerdict {
            user_id: claims.sub,
            token_version: claims.ver,
            sid: claims.sid,
            jti: claims.jti,
            expires_at: exp_dt.timestamp(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn service() -> JwtService {
        JwtService::new(&JwtService::generate_secret(), None)
    }

    #[test]
    fn access_roundtrip_carries_ver_and_tamper_rejected() {
        let s = service();
        let token = s.issue_access("42", 7, "sid", 900).unwrap();
        let claims = s.verify_access(&token).unwrap();
        assert_eq!(claims.sub, "42");
        assert_eq!(claims.ver, 7);
        assert!(s.verify_access(&format!("{token}x")).is_err());
    }

    #[test]
    fn refresh_verdict_carries_jti_and_expiry_for_persisted_single_use() {
        // TUNGSTEN_V1 D1:纯验签携带 jti/exp;重放裁决在 store 层
        // (tests/store_refresh_jti.rs 集成锚)。同 token 两次验签同判,
        // 「复用 = 数据库冲突」而非内存态。
        let s = service();
        let token = s.issue_refresh("7", 3, "sid", "jti", 604_800).unwrap();
        let v1 = s.verify_refresh(&token).unwrap();
        let v2 = s.verify_refresh(&token).unwrap();
        assert_eq!((v1.user_id.as_str(), v1.token_version), ("7", 3));
        assert_eq!(v1.jti, v2.jti);
        assert_eq!(v1.expires_at, v2.expires_at);
        assert!(v1.expires_at > chrono::Utc::now().timestamp());
    }

    #[test]
    fn secret_rotation_verifies_old_tokens() {
        let old_secret = JwtService::generate_secret();
        let issuer = JwtService::new(&old_secret, None);
        let token = issuer.issue_access("1", 0, "sid", 900).unwrap();
        let new_secret = JwtService::generate_secret();
        let rotator = JwtService::new(&new_secret, Some(&old_secret));
        assert!(rotator.verify_access(&token).is_ok());
    }
}
