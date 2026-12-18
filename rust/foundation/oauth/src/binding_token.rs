//! 用户绑定平台的令牌快照(WO-162 令②:GitHub Star 校验)。
//!
//! 为什么需要:GitHub 登录/绑定的 access_token 原流程「用完即弃」,无法在领取
//! 奖励时代表用户校验 Star。本模块把令牌**密文**落 `oauth_binding_tokens`;
//! 是否持久化由**提供方声明位**决定(`OAuthProvider::persists_access_token`,T8),
//! 解绑即删;回显走受控 reveal(AAD 绑定 user+provider)。
//!
//! 2026-12-18:完整保存 RFC 6749 §5.1 token 快照 —— `refresh_token`/`expires_at`/
//! 授予 scope 不再丢弃。GitHub App / 启用过期令牌的 OAuth App 只发 8 小时
//! access token,refresh token 是「一次授权长期可用」的唯一凭据。
//!
//! 安全:
//! * AEAD 单源 = `hermes_core_primitives::crypto`(库内其余凭证域同源);
//! * AAD = `hermes-router:oauthuser:{user_id}:{provider}`(跨用户/跨平台不可换用);
//! * 不可解密 = fail-closed(错误上抛,不静默返空);**不删除坏行** ——
//!   先修主密钥/恢复备份,删行会让唯一证据永久消失;
//! * 主密钥轮换必须覆盖 access 与 refresh 两列(`db::secrets` 注册器)。
//!
//! 边界:本模块只读写 `oauth_binding_tokens`,零业务符号。

use hermes_core_primitives::crypto::{self, CryptoError};
use sqlx::{SqliteConnection, SqlitePool};

#[derive(Debug, thiserror::Error)]
pub enum BindingTokenError {
    #[error("binding token ciphertext unreadable: {0}")]
    Crypto(#[from] CryptoError),
    #[error(transparent)]
    Sql(#[from] sqlx::Error),
}

/// 可长期使用的绑定证据快照(access + refresh + 到期 + 授予 scope + 账号)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BindingToken {
    pub access_token: String,
    /// GitHub/GitLab 等平台会轮换 refresh token;每次刷新后必须整行覆盖。
    pub refresh_token: Option<String>,
    /// epoch 秒;None = 平台声明非过期 token。
    pub expires_at: Option<i64>,
    /// token 响应实际授予 scope(空格分隔;空串 = 响应未回传)。
    pub scope: String,
    /// provider 内的账号 id(同 provider 多身份时用于呈现/排歧)。
    pub provider_account_id: String,
}

impl BindingToken {
    /// 是否需要在领取前刷新(默认提前 5 分钟,避免网络往返中过期)。
    pub fn needs_refresh(&self, now: i64) -> bool {
        const SKEW_SECS: i64 = 5 * 60;
        self.expires_at
            .is_some_and(|expires_at| expires_at <= now + SKEW_SECS)
    }
}

fn aad(user_id: &str, provider: &str) -> String {
    format!("hermes-router:oauthuser:{user_id}:{provider}")
}

/// 加密为密文(AAD 绑定用户 + 平台)。
pub fn seal(
    secret: &str,
    user_id: &str,
    provider: &str,
    token: &str,
) -> Result<Vec<u8>, CryptoError> {
    crypto::seal(secret, &aad(user_id, provider), token.as_bytes())
}

/// 解密(不可解密 = `Crypto`;调用方 fail-closed)。
pub fn open(
    secret: &str,
    user_id: &str,
    provider: &str,
    cipher: &[u8],
) -> Result<String, CryptoError> {
    crypto::open(secret, &aad(user_id, provider), cipher)
}

/// 主密钥轮换重密封(同域 AAD 不变)。
pub fn rotate_cipher(
    old_secret: &str,
    new_secret: &str,
    user_id: &str,
    provider: &str,
    cipher: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    crypto::rotate(old_secret, new_secret, &aad(user_id, provider), cipher)
}

/// 幂等写入/刷新(登录、绑定、刷新每次回调都会携带新快照)。
pub async fn store(
    pool: &SqlitePool,
    user_id: &str,
    provider: &str,
    token: &BindingToken,
    secret: &str,
    now: i64,
) -> Result<(), BindingTokenError> {
    let access_cipher = seal(secret, user_id, provider, &token.access_token)?;
    let refresh_cipher = match token.refresh_token.as_deref() {
        Some(refresh) => Some(seal(secret, user_id, provider, refresh)?),
        None => None,
    };
    sqlx::query(
        "INSERT INTO oauth_binding_tokens \
             (user_id, provider, token_cipher, refresh_token_cipher, expires_at, scope, \
              provider_account_id, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?) \
         ON CONFLICT(user_id, provider) DO UPDATE SET \
           token_cipher = excluded.token_cipher, \
           refresh_token_cipher = excluded.refresh_token_cipher, \
           expires_at = excluded.expires_at, \
           scope = excluded.scope, \
           provider_account_id = excluded.provider_account_id, \
           updated_at = excluded.updated_at",
    )
    .bind(user_id)
    .bind(provider)
    .bind(access_cipher)
    .bind(refresh_cipher)
    .bind(token.expires_at)
    .bind(&token.scope)
    .bind(&token.provider_account_id)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(())
}

/// `load` 的列面:access 密文 / refresh 密文 / 到期 / scope / 账号 id。
type BindingTokenRow = (Vec<u8>, Option<Vec<u8>>, Option<i64>, String, String);

/// 读取并解密;无行 = `Ok(None)`。
pub async fn load(
    pool: &SqlitePool,
    user_id: &str,
    provider: &str,
    secret: &str,
) -> Result<Option<BindingToken>, BindingTokenError> {
    let row: Option<BindingTokenRow> = sqlx::query_as(
        "SELECT token_cipher, refresh_token_cipher, expires_at, scope, provider_account_id \
         FROM oauth_binding_tokens WHERE user_id = ? AND provider = ?",
    )
    .bind(user_id)
    .bind(provider)
    .fetch_optional(pool)
    .await?;
    let Some((access_cipher, refresh_cipher, expires_at, scope, provider_account_id)) = row else {
        return Ok(None);
    };
    let access_token = open(secret, user_id, provider, &access_cipher)?;
    let refresh_token = match refresh_cipher.as_deref() {
        Some(cipher) => Some(open(secret, user_id, provider, cipher)?),
        None => None,
    };
    Ok(Some(BindingToken {
        access_token,
        refresh_token,
        expires_at,
        scope,
        provider_account_id,
    }))
}

/// 绑定令牌的可用性判定:只有「有行且可解密」才算可用。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindingTokenState {
    Missing,
    Unreadable,
    Valid,
}

pub async fn status(
    pool: &SqlitePool,
    user_id: &str,
    provider: &str,
    secret: &str,
) -> Result<BindingTokenState, sqlx::Error> {
    match load(pool, user_id, provider, secret).await {
        Ok(None) => Ok(BindingTokenState::Missing),
        Ok(Some(_)) => Ok(BindingTokenState::Valid),
        Err(BindingTokenError::Crypto(_)) => Ok(BindingTokenState::Unreadable),
        Err(BindingTokenError::Sql(e)) => Err(e),
    }
}

/// 是否存在绑定令牌(不解密;列表页判定「能否在领取时校验」用)。
pub async fn exists(pool: &SqlitePool, user_id: &str, provider: &str) -> Result<bool, sqlx::Error> {
    let n: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM oauth_binding_tokens WHERE user_id = ? AND provider = ?",
    )
    .bind(user_id)
    .bind(provider)
    .fetch_one(pool)
    .await?;
    Ok(n > 0)
}

/// 解绑即删(幂等)。
pub async fn delete(pool: &SqlitePool, user_id: &str, provider: &str) -> Result<u64, sqlx::Error> {
    let n = sqlx::query("DELETE FROM oauth_binding_tokens WHERE user_id = ? AND provider = ?")
        .bind(user_id)
        .bind(provider)
        .execute(pool)
        .await?
        .rows_affected();
    Ok(n)
}

/// 事务内解绑删除(与身份行删除同事务;`unlink_identity` 使用)。
pub async fn delete_tx(
    conn: &mut SqliteConnection,
    user_id: &str,
    provider: &str,
) -> Result<u64, sqlx::Error> {
    let n = sqlx::query("DELETE FROM oauth_binding_tokens WHERE user_id = ? AND provider = ?")
        .bind(user_id)
        .bind(provider)
        .execute(&mut *conn)
        .await?
        .rows_affected();
    Ok(n)
}

/// 密文域行数(轮换/密钥健康巡检输入)。
pub async fn count(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT COUNT(*) FROM oauth_binding_tokens")
        .fetch_one(pool)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::sqlite::SqliteConnectOptions;
    use sqlx::Connection;

    async fn setup() -> (SqlitePool, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        let options = SqliteConnectOptions::new()
            .filename(&path)
            .create_if_missing(true);
        {
            let mut conn = sqlx::SqliteConnection::connect_with(&options)
                .await
                .unwrap();
            sqlx::raw_sql(include_str!("../../../db/schema_baseline.sql"))
                .execute(&mut conn)
                .await
                .unwrap();
            conn.close().await.unwrap();
        }
        let pool = SqlitePool::connect_with(options).await.unwrap();
        (pool, dir)
    }

    fn sample(access: &str) -> BindingToken {
        BindingToken {
            access_token: access.to_string(),
            refresh_token: Some("ghr_456".to_string()),
            expires_at: Some(1_700_000_000),
            scope: "read:user user:email".to_string(),
            provider_account_id: "42".to_string(),
        }
    }

    #[tokio::test]
    async fn store_load_rotate_delete_roundtrip() {
        let (pool, _d) = setup().await;
        let secret = "test-master-key";
        store(&pool, "u1", "github", &sample("gho_123"), secret, 10)
            .await
            .unwrap();
        let loaded = load(&pool, "u1", "github", secret).await.unwrap().unwrap();
        assert_eq!(loaded, sample("gho_123"));
        // 密文入库(明文两列都不可见)
        let raw: (Vec<u8>, Option<Vec<u8>>) = sqlx::query_as(
            "SELECT token_cipher, refresh_token_cipher FROM oauth_binding_tokens WHERE user_id='u1'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(!raw.0.windows(7).any(|w| w == b"gho_123"));
        assert!(!raw
            .1
            .as_deref()
            .unwrap_or_default()
            .windows(7)
            .any(|w| w == b"ghr_456"));
        // 轮换重密封(两列)
        let access = rotate_cipher(secret, "new-key", "u1", "github", &raw.0).unwrap();
        let refresh =
            rotate_cipher(secret, "new-key", "u1", "github", raw.1.as_deref().unwrap()).unwrap();
        sqlx::query(
            "UPDATE oauth_binding_tokens SET token_cipher=?, refresh_token_cipher=? \
             WHERE user_id='u1'",
        )
        .bind(access)
        .bind(refresh)
        .execute(&pool)
        .await
        .unwrap();
        assert!(load(&pool, "u1", "github", secret).await.is_err());
        assert_eq!(
            load(&pool, "u1", "github", "new-key")
                .await
                .unwrap()
                .unwrap(),
            sample("gho_123")
        );
        // 跨平台 AAD 不可换用
        assert!(open(secret, "u1", "gitlab", &raw.0).is_err());
        // 解绑删除
        assert_eq!(delete(&pool, "u1", "github").await.unwrap(), 1);
        assert!(load(&pool, "u1", "github", secret).await.unwrap().is_none());
    }

    #[test]
    fn refresh_window_is_five_minutes() {
        let mut token = sample("x");
        token.expires_at = Some(1000);
        assert!(!token.needs_refresh(500));
        assert!(token.needs_refresh(701));
        token.expires_at = None;
        assert!(!token.needs_refresh(i64::MAX));
    }
}
