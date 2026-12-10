//! OAuth 域与用户域的**端口边界**(FORGE_V1 D7,业主要求 10):
//! OAuth crate 对用户域的全部感知收敛为两个注入端口 —— 建号用户名/邮箱策略
//! 与用户仓储由账号域实现,密文密封原语由账号域实现(AAD 域单源保留)。
//! 依赖方向铁律:hermes-router-oauth **零** hermes-router-account 依赖(审计 FG5)。

use sqlx::SqlitePool;

/// OAuth 自动建号产物(呈现层据此签发令牌;完整 UserRow 由 iam 经账号域
/// `store::find_by_id` 二次获取 —— 域边界上只传递 OAuth 域已知字段)。
#[derive(Debug, Clone, serde::Serialize)]
pub struct OAuthCreatedUser {
    pub id: String,
    pub username: String,
    pub email: Option<String>,
}

/// 用户域端口(账号域实现;bootstrap/装配层注入)。
#[async_trait::async_trait]
pub trait OAuthAccountPort: Send + Sync {
    /// 候选用户名整体可用性 = 策略清洗 → 非空 → 校验通过 → 非保留名 → 未占用。
    /// 返回 Some(清洗后用户名) = 可直接建号;None = 该候选不可用,链上取下一个。
    async fn candidate_username(
        &self,
        pool: &SqlitePool,
        candidate: &str,
    ) -> Result<Option<String>, sqlx::Error>;

    /// 邮箱准入 + 本地未占用(MERIDIAN_V1 D8:OAuth 邮箱不合规落 NULL 不阻断)。
    async fn email_admissible_and_free(
        &self,
        pool: &SqlitePool,
        email: &str,
    ) -> Result<bool, sqlx::Error>;

    /// 建号(密码 = 空串哨兵,无密码账号)。**YTTERBIUM_V1 D2(业主令②):管理员
    /// 旗标无入口** —— 是否成管由 account 域按「零用户分支」独占判定。
    async fn register_user(
        &self,
        pool: &SqlitePool,
        username: &str,
        email: Option<&str>,
    ) -> Result<OAuthCreatedUser, sqlx::Error>;

    /// 候选链尾部兜底用的短随机 id(`u{...}` 档;GRANITE_V1 D12)。
    fn short_user_id(&self) -> String;
}

/// OAuth client secret 密文端口(AES-GCM 原语 + AAD 域 `hermes-router:oauth:{provider}`
/// 单源保留在账号域 senders::secret;GRANITE_V1 D13 语义逐字节不变)。
pub trait OAuthSecretBox: Send + Sync {
    fn seal(&self, master_key: &str, provider: &str, plaintext: &str) -> Result<Vec<u8>, String>;
    fn unseal(&self, master_key: &str, provider: &str, cipher: &[u8]) -> Result<String, String>;
    fn rotate(
        &self,
        old_master_key: &str,
        new_master_key: &str,
        provider: &str,
        cipher: &[u8],
    ) -> Result<Vec<u8>, String>;
}
