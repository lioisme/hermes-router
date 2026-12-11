//! 用户绑定平台的访问令牌(WO-162 令②:GitHub Star 校验)。
//!
//! 为什么需要:GitHub 登录/绑定的 access_token 原流程「用完即弃」,无法在领取奖励时
//! 代表用户校验 Star。本模块把令牌**密文**落 `oauth_binding_tokens`,仅 GitHub 持久化
//! (`PERSIST_PROVIDERS`),解绑即删;回显走受控 reveal(AAD 绑定 user+provider)。
//!
//! 安全:
//! * AEAD 单源 = `hermes_core_primitives::crypto`(库内其余凭证域同源);
//! * AAD = `hermes-router:oauthuser:{user_id}:{provider}`(跨用户/跨平台不可换用);
//! * 不可解密 = fail-closed(错误上抛,不静默返空);
//! * 主密钥轮换必须覆盖本域(`db::secrets` 注册器)。
//!
//! 边界:本模块只读写 `oauth_binding_tokens`,零业务符号。

use hermes_core_primitives::crypto::{self, CryptoError};
use sqlx::{SqliteConnection, SqlitePool};

/// 需要持久化访问令牌的提供方(白名单;其余平台登录令牌仍用完即弃)。
pub const PERSIST_PROVIDERS: [&str; 1] = ["github"];

#[derive(Debug, thiserror::Error)]
pub enum BindingTokenError {
    #[error("binding token ciphertext unreadable: {0}")]
    Crypto(#[from] CryptoError),
    #[error(transparent)]
    Sql(#[from] sqlx::Error),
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

/// 幂等写入/刷新(登录与绑定每次回调都会携带新令牌)。
pub async fn store(
    pool: &SqlitePool,
    user_id: &str,
    provider: &str,
    token: &str,
    secret: &str,
    now: i64,
) -> Result<(), BindingTokenError> {
    let cipher = seal(secret, user_id, provider, token)?;
    sqlx::query(
        "INSERT INTO oauth_binding_tokens (user_id, provider, token_cipher, updated_at) \
         VALUES (?, ?, ?, ?) \
         ON CONFLICT(user_id, provider) DO UPDATE SET \
           token_cipher = excluded.token_cipher, updated_at = excluded.updated_at",
    )
    .bind(user_id)
    .bind(provider)
    .bind(cipher)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(())
}

/// 读取并解密;无行 = `Ok(None)`。
pub async fn load(
    pool: &SqlitePool,
    user_id: &str,
    provider: &str,
    secret: &str,
) -> Result<Option<String>, BindingTokenError> {
    let cipher: Option<Vec<u8>> = sqlx::query_scalar(
        "SELECT token_cipher FROM oauth_binding_tokens WHERE user_id = ? AND provider = ?",
    )
    .bind(user_id)
    .bind(provider)
    .fetch_optional(pool)
    .await?;
    match cipher {
        None => Ok(None),
        Some(c) => Ok(Some(open(secret, user_id, provider, &c)?)),
    }
}

/// 绑定令牌的可用性判定：只有「有行且可解密」才算可用。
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

    #[tokio::test]
    async fn store_load_rotate_delete_roundtrip() {
        let (pool, _d) = setup().await;
        let secret = "test-master-key";
        store(&pool, "u1", "github", "gho_123", secret, 10)
            .await
            .unwrap();
        assert_eq!(
            load(&pool, "u1", "github", secret)
                .await
                .unwrap()
                .as_deref(),
            Some("gho_123")
        );
        // 密文入库(明文不可见)
        let raw: Vec<u8> =
            sqlx::query_scalar("SELECT token_cipher FROM oauth_binding_tokens WHERE user_id='u1'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert!(!raw.windows(7).any(|w| w == b"gho_123"));
        // 轮换重密封
        let rotated = rotate_cipher(secret, "new-key", "u1", "github", &raw).unwrap();
        sqlx::query("UPDATE oauth_binding_tokens SET token_cipher=? WHERE user_id='u1'")
            .bind(rotated)
            .execute(&pool)
            .await
            .unwrap();
        assert!(load(&pool, "u1", "github", secret).await.is_err());
        assert_eq!(
            load(&pool, "u1", "github", "new-key")
                .await
                .unwrap()
                .as_deref(),
            Some("gho_123")
        );
        // 跨平台 AAD 不可换用
        assert!(open(secret, "u1", "gitlab", &raw).is_err());
        // 解绑删除
        assert_eq!(delete(&pool, "u1", "github").await.unwrap(), 1);
        assert!(load(&pool, "u1", "github", secret).await.unwrap().is_none());
    }
}
