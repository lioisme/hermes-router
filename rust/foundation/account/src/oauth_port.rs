//! 账号域侧的 OAuth 端口实现(FORGE_V1 D7):OAuth 域(hermes-router-oauth)
//! 对用户域的全部调用经此注入 —— 建号/用户名策略/保留名/占用/邮箱准入走
//! account 仓储与策略单源;client secret 密文原语保留 AAD 域单源
//! `hermes-router:oauth:{provider}`(GRANITE_V1 D13 语义不变)。

use hermes_router_oauth::port::{OAuthAccountPort, OAuthCreatedUser, OAuthSecretBox};
use sqlx::SqlitePool;

/// 用户域端口(建号与策略面)。
pub struct AccountOAuthPort;

#[async_trait::async_trait]
impl OAuthAccountPort for AccountOAuthPort {
    async fn candidate_username(
        &self,
        pool: &SqlitePool,
        candidate: &str,
    ) -> Result<Option<String>, sqlx::Error> {
        // GRANITE_V1 D12:候选名按现行用户名策略清洗与校验(alnum 预置档剔除连字符等)
        // OBSIDIAN_V1 D5:策略读取失败(缺预置行/非法值)如实冒泡 —— 端口错误面
        // 由 OAuth 域钉死为 `sqlx::Error`,故此处包装为协议级错误(呈现层 → 500),
        // 绝不回落某个「安全」的用户名策略。
        let policy = crate::settings::username_policy(pool)
            .await
            .map_err(|e| sqlx::Error::Protocol(e.to_string()))?;
        let sanitized = policy.sanitize(candidate);
        if sanitized.is_empty() {
            return Ok(None);
        }
        if policy.validate(&sanitized).is_err() {
            return Ok(None);
        }
        if crate::reserved::exists(pool, &sanitized).await? {
            return Ok(None);
        }
        if crate::store::find_by_username(pool, &sanitized)
            .await?
            .is_some()
        {
            return Ok(None);
        }
        Ok(Some(sanitized))
    }

    async fn email_admissible_and_free(
        &self,
        pool: &SqlitePool,
        email: &str,
    ) -> Result<bool, sqlx::Error> {
        match crate::email_policy::ensure_email_allowed(pool, email).await {
            Ok(()) => Ok(crate::store::find_by_email(pool, email).await?.is_none()),
            // MERIDIAN_V1 D8:不合规邮箱落 NULL(不阻断建号)。OBSIDIAN D5 起
            // 准入故障与违规二分 —— 故障不再是「静默视为不合规」:同样落 NULL
            // (端口错误面无 500 通道),但必须留 WARN,配置缺行不得被伪装成
            // 用户输入问题而静默消失。
            Err(crate::email_policy::EmailGuardError::Policy(e)) => {
                tracing::warn!(
                    error = %e,
                    "email admission policy unreadable; treating OAuth email as inadmissible (落 NULL)"
                );
                Ok(false)
            }
            Err(_) => Ok(false),
        }
    }

    async fn register_user(
        &self,
        pool: &SqlitePool,
        username: &str,
        email: Option<&str>,
    ) -> Result<OAuthCreatedUser, sqlx::Error> {
        // 空串哨兵 = 无密码(§10.2 偏差-2);Argon2 verify 恒败 fail-closed。
        // **YTTERBIUM_V1 D2(业主令②):管理员旗标无入口**—— `store::register` 内部
        // 按「零用户分支」判定,OAuth 首建号与密码注册共用同一道闸门。
        let user =
            crate::store::register(pool, &crate::store::new_user_id(), username, email, "").await?;
        Ok(OAuthCreatedUser {
            id: user.id,
            username: user.username,
            email: user.email,
        })
    }

    fn short_user_id(&self) -> String {
        short_user_id(&crate::store::new_user_id())
    }
}

/// TUNGSTEN_V1 D16:OAuth 候选名消歧后缀的**显式文档化派生** —— UUIDv7 规范串
/// (36 字符,8-4-4-4-12)末 4 字符 = 第 5 组随机段的尾部,碰撞面 ≈ 62⁴/建号。
/// 旧形态 `chars().skip(29).take(4)` 语义仅靠注释,现收口为具名函数 + 测试锚定。
fn short_user_id(uuid_v7: &str) -> String {
    uuid_v7
        .get(uuid_v7.len().saturating_sub(4)..)
        .unwrap_or_default()
        .to_string()
}

/// 密文端口(AES-GCM 原语单源 senders::crypto;AAD 第四域不变)。
pub struct AccountOAuthSecretBox;

impl OAuthSecretBox for AccountOAuthSecretBox {
    fn seal(&self, master_key: &str, provider: &str, plaintext: &str) -> Result<Vec<u8>, String> {
        crate::senders::secret::oauth_provider::encrypt(master_key, provider, plaintext)
            .map_err(|e| e.to_string())
    }

    fn unseal(&self, master_key: &str, provider: &str, cipher: &[u8]) -> Result<String, String> {
        crate::senders::secret::oauth_provider::decrypt(master_key, provider, cipher)
            .map_err(|e| e.to_string())
    }

    fn rotate(
        &self,
        old_master_key: &str,
        new_master_key: &str,
        provider: &str,
        cipher: &[u8],
    ) -> Result<Vec<u8>, String> {
        crate::senders::secret::oauth_provider::rotate(
            old_master_key,
            new_master_key,
            provider,
            cipher,
        )
        .map_err(|_| "oauth secret rotate failed".to_string())
    }
}

#[cfg(test)]
mod short_user_id_tests {
    use super::short_user_id;

    #[test]
    fn derives_last_four_chars() {
        assert_eq!(
            short_user_id("01936b2f-8f1a-7c34-9abc-def012345678"),
            "5678"
        );
        assert_eq!(short_user_id("xxxxxxxx-xxxx-7xxx-yxxx-abcdefgh"), "efgh");
    }

    #[test]
    fn malformed_input_never_panics() {
        // 宁缺毋造:非规范串不 panic;短串取全长(仅消歧后缀,候选链自行判重)
        assert_eq!(short_user_id("ab"), "ab");
        assert_eq!(short_user_id(""), "");
    }
}
