//! PINNACLE_V1 D0:主密钥轮换 —— 四密文域重密封统一编排。
//!
//! 域台账(AAD 域单源不变,仅换密封密钥):
//! * `channel_credentials.key_cipher` → `hermes-router:credential:{id}`(crypto::credential_secret;DUBNIUM D8 域单源同轨);
//! * `api_keys.key_cipher` → `hermes-router:apikey:{id}`(crypto::api_key_secret);
//! * `mail_senders.password_cipher` → `hermes-router:mailsender:{id}`(account::senders);
//! * `oauth_providers.client_secret_cipher` → `hermes-router:oauth:{provider}`(account::oauth);
//! * `payment_providers.secret_cipher`+`private_key_cipher` → `hermes-router:payment:{id}`(crypto::payment_secret;BISMUTH 第五域);
//! * `upstream_oauth_flows.payload` → `hermes-router:upstreamflow:{id}`(crypto::UPSTREAM_FLOW_AAD_PREFIX;DARMSTADTIUM D6/F3 漏注册补齐 —— 漏注册 = 轮换后挂起流不可解);
//! * `mail_outbox.payload` → `hermes-router:mailoutbox:{id}`(account::mail_outbox::PAYLOAD_AAD_PREFIX;DARMSTADTIUM D6/F3 扩面 —— 验证码载荷);
//! * `gift_codes.code_cipher` → `hermes-router:redeem:{code_hash}`(crypto::redeem_secret;DARMSTADTIUM D7/F4 兑换码密文化 —— hash 仅查表索引)。
//!
//! 纪律:
//! * **事务内执行**——任一行旧钥解密失败即整体回滚(fail-closed,零半迁移态);
//! * 错误只携带「域 + 行标识」,零密文/明文/密钥材料(C-6);
//! * api_keys.key_cipher 为可空列(004 增列遗留形态;005 已删 NULL 行,
//!   运行期创建路径恒有密文)——NULL 行跳过不视为失败(无可密封之物)。
//!
//! PLATINUM_V1 D14:轮换改**域注册制** —— 每个密文域实现
//! [`CipherDomainRotator`] 并在 [`domain_registry`] 登记(域闭包自带
//! 「读行 → 域函数重密封 → 写回」),`rotate_all` 只按注册序编排;
//! 新增密文域 = 增一个 impl + 注册一列,不再改编排中心。
use thiserror::Error;

/// 逐域重密封计数(响应出参,零敏感)。
#[derive(Debug, Default, Clone, Copy)]
pub struct RotateReport {
    pub channel_credentials: usize,
    pub api_keys: usize,
    pub mail_senders: usize,
    pub oauth_providers: usize,
    /// BISMUTH_V1 第五密文域(出参契约扩位;deploy/README 升级注记在册)
    pub payment_providers: usize,
    /// DARMSTADTIUM_V1 D6/F3:上游 OAuth 在途流载荷域(出参契约扩位)
    pub upstream_oauth_flows: usize,
    /// DARMSTADTIUM_V1 D6/F3:邮件出站载荷域(出参契约扩位)
    pub mail_outbox: usize,
    /// DARMSTADTIUM_V1 D7/F4:钱包兑换码域(出参契约扩位)
    pub gift_codes: usize,
    /// WO-162 令②:用户绑定平台访问令牌域(出参契约扩位)
    pub oauth_binding_tokens: usize,
}

#[derive(Debug, Error)]
pub enum RotateError {
    /// 存量密文无法以旧钥解密(域,行标识)。可能成因:内存密钥与落库密文
    /// 不匹配(多实例密钥漂移/恢复库未同步主密钥)——必须 fail-closed,
    /// 否则丢数据。
    #[error("existing ciphertext undecryptable with old key (domain={domain}, row={row})")]
    Undecryptable { domain: &'static str, row: String },
    #[error(transparent)]
    Sql(#[from] sqlx::Error),
}

/// 密文域轮换器(PLATINUM_V1 D14 注册制):域 = 「表 + 密文列 + AAD 绑定 +
/// 域内重密封函数」的自洽闭包;实现方持全部域知识,编排层零域感知。
#[async_trait::async_trait]
pub trait CipherDomainRotator: Send + Sync {
    /// 域审计名(错误面 `RotateError::Undecryptable.domain`;与历史字面量逐字节一致)
    fn domain(&self) -> &'static str;
    /// 事务内重密封本域全部行;返回处理行数(失败 = Err,调用方整批回滚)
    async fn rotate(
        &self,
        secret: &dyn hermes_router_oauth::port::OAuthSecretBox,
        tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
        old_secret: &str,
        new_secret: &str,
    ) -> Result<usize, RotateError>;
}

/// 域 1:渠道凭据(AAD 绑定凭据行 id;DUBNIUM D8 域单源同轨,与运行时唯一
/// 解密入口 credential_secret 同域,禁回渠道域)。
struct ChannelCredentialsDomain;
#[async_trait::async_trait]
impl CipherDomainRotator for ChannelCredentialsDomain {
    fn domain(&self) -> &'static str {
        "channel_credentials"
    }
    async fn rotate(
        &self,
        _secret: &dyn hermes_router_oauth::port::OAuthSecretBox,
        tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
        old_secret: &str,
        new_secret: &str,
    ) -> Result<usize, RotateError> {
        let rows: Vec<(i64, Vec<u8>)> =
            sqlx::query_as("SELECT id, key_cipher FROM channel_credentials ORDER BY id")
                .fetch_all(&mut **tx)
                .await?;
        let mut n = 0;
        for (id, cipher) in rows {
            let resealed =
                crate::crypto::credential_secret::rotate(old_secret, new_secret, id, &cipher)
                    .map_err(|_| RotateError::Undecryptable {
                        domain: self.domain(),
                        row: id.to_string(),
                    })?;
            sqlx::query("UPDATE channel_credentials SET key_cipher = ? WHERE id = ?")
                .bind(&resealed)
                .bind(id)
                .execute(&mut **tx)
                .await?;
            n += 1;
        }
        Ok(n)
    }
}

/// 域 2:用户 API 密钥(可空列 NULL 跳过)。
struct ApiKeysDomain;
#[async_trait::async_trait]
impl CipherDomainRotator for ApiKeysDomain {
    fn domain(&self) -> &'static str {
        "api_keys"
    }
    async fn rotate(
        &self,
        _secret: &dyn hermes_router_oauth::port::OAuthSecretBox,
        tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
        old_secret: &str,
        new_secret: &str,
    ) -> Result<usize, RotateError> {
        let rows: Vec<(i64, Option<Vec<u8>>)> =
            sqlx::query_as("SELECT id, key_cipher FROM api_keys ORDER BY id")
                .fetch_all(&mut **tx)
                .await?;
        let mut n = 0;
        for (id, cipher) in rows {
            let Some(cipher) = cipher else { continue };
            let resealed =
                crate::crypto::api_key_secret::rotate(old_secret, new_secret, id, &cipher)
                    .map_err(|_| RotateError::Undecryptable {
                        domain: self.domain(),
                        row: id.to_string(),
                    })?;
            sqlx::query("UPDATE api_keys SET key_cipher = ? WHERE id = ?")
                .bind(&resealed)
                .bind(id)
                .execute(&mut **tx)
                .await?;
            n += 1;
        }
        Ok(n)
    }
}

/// 域 3:发件邮箱口令(account 域函数;表 DDL 所有权在 account,此处仅数据行)。
struct MailSendersDomain;
#[async_trait::async_trait]
impl CipherDomainRotator for MailSendersDomain {
    fn domain(&self) -> &'static str {
        "mail_senders"
    }
    async fn rotate(
        &self,
        _secret: &dyn hermes_router_oauth::port::OAuthSecretBox,
        tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
        old_secret: &str,
        new_secret: &str,
    ) -> Result<usize, RotateError> {
        let rows: Vec<(i64, Vec<u8>)> =
            sqlx::query_as("SELECT id, password_cipher FROM mail_senders ORDER BY id")
                .fetch_all(&mut **tx)
                .await?;
        let mut n = 0;
        for (id, cipher) in rows {
            let resealed = hermes_router_account::senders::rotate_password_cipher(
                old_secret, new_secret, id, &cipher,
            )
            .map_err(|_| RotateError::Undecryptable {
                domain: self.domain(),
                row: id.to_string(),
            })?;
            sqlx::query("UPDATE mail_senders SET password_cipher = ? WHERE id = ?")
                .bind(&resealed)
                .bind(id)
                .execute(&mut **tx)
                .await?;
            n += 1;
        }
        Ok(n)
    }
}

/// 域 4:OAuth client secret(NULL = 未配置,跳过)。
struct OAuthProvidersDomain;
#[async_trait::async_trait]
impl CipherDomainRotator for OAuthProvidersDomain {
    fn domain(&self) -> &'static str {
        "oauth_providers"
    }
    async fn rotate(
        &self,
        secret: &dyn hermes_router_oauth::port::OAuthSecretBox,
        tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
        old_secret: &str,
        new_secret: &str,
    ) -> Result<usize, RotateError> {
        let rows: Vec<(String, Vec<u8>)> = sqlx::query_as(
            "SELECT provider, client_secret_cipher FROM oauth_providers \
             WHERE client_secret_cipher IS NOT NULL ORDER BY provider",
        )
        .fetch_all(&mut **tx)
        .await?;
        let mut n = 0;
        for (provider, cipher) in rows {
            let resealed = secret
                .rotate(old_secret, new_secret, &provider, &cipher)
                .map_err(|_| RotateError::Undecryptable {
                    domain: self.domain(),
                    row: provider.clone(),
                })?;
            sqlx::query("UPDATE oauth_providers SET client_secret_cipher = ? WHERE provider = ?")
                .bind(&resealed)
                .bind(&provider)
                .execute(&mut **tx)
                .await?;
            n += 1;
        }
        Ok(n)
    }
}

/// 域 5:支付通道密钥(BISMUTH_V1;表 DDL 所有权在 commerce 段 2006)。
/// **漏注册 = 轮换后支付密钥全体解不开**(fail-closed 但不可用),故此域必须
/// 在册(V189;臂 BI-06 钉注册位与 RotateReport 字段成对在册)。
struct PaymentProvidersDomain;
#[async_trait::async_trait]
impl CipherDomainRotator for PaymentProvidersDomain {
    fn domain(&self) -> &'static str {
        "payment_providers"
    }
    async fn rotate(
        &self,
        _secret: &dyn hermes_router_oauth::port::OAuthSecretBox,
        tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
        old_secret: &str,
        new_secret: &str,
    ) -> Result<usize, RotateError> {
        // 两枚密文列一起转(TL-02):只换 `secret_cipher` 会留下「入账腿活、签名腿死」的
        // 半坏状态 —— 轮换报告照样非零,只有主动对账/人民币建单第一次被调用时才炸,
        // 归因面极差。私钥列可空(微信/支付宝形态才有),故用 COALESCE 保持 NULL 语义。
        let rows: Vec<(i64, Vec<u8>, Option<Vec<u8>>)> = sqlx::query_as(
            "SELECT id, secret_cipher, private_key_cipher FROM payment_providers ORDER BY id",
        )
        .fetch_all(&mut **tx)
        .await?;
        let mut n = 0;
        for (id, cipher, private_key) in rows {
            let resealed =
                crate::crypto::payment_secret::rotate(old_secret, new_secret, id, &cipher)
                    .map_err(|_| RotateError::Undecryptable {
                        domain: self.domain(),
                        row: id.to_string(),
                    })?;
            let resealed_key = match private_key.as_deref() {
                Some(pem) => Some(
                    crate::crypto::payment_secret::rotate(old_secret, new_secret, id, pem)
                        .map_err(|_| RotateError::Undecryptable {
                            domain: self.domain(),
                            row: id.to_string(),
                        })?,
                ),
                None => None,
            };
            sqlx::query(
                "UPDATE payment_providers SET secret_cipher = ?, private_key_cipher = ? WHERE id = ?",
            )
            .bind(&resealed)
            .bind(resealed_key.as_deref())
            .bind(id)
            .execute(&mut **tx)
            .await?;
            n += 1;
        }
        Ok(n)
    }
}

/// 域 6:上游 OAuth 在途流载荷(DARMSTADTIUM_V1 D6/F3:漏注册 = 轮换后挂起流
/// 不可解 ⇒ 设备码/授权码流程数据丢失)。仅转**未过期**行 —— 过期行载荷已无
/// 消费语义,corrupt 死行不再阻断轮换(fail-closed 语义 = 存量**未过期**密文必须可解)。
struct UpstreamOAuthFlowsDomain;
#[async_trait::async_trait]
impl CipherDomainRotator for UpstreamOAuthFlowsDomain {
    fn domain(&self) -> &'static str {
        "upstream_oauth_flows"
    }
    async fn rotate(
        &self,
        _secret: &dyn hermes_router_oauth::port::OAuthSecretBox,
        tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
        old_secret: &str,
        new_secret: &str,
    ) -> Result<usize, RotateError> {
        let now = hermes_core_primitives::time::now_epoch();
        let rows: Vec<(String, Vec<u8>)> = sqlx::query_as(
            "SELECT id, payload FROM upstream_oauth_flows WHERE expires_at > ? ORDER BY id",
        )
        .bind(now)
        .fetch_all(&mut **tx)
        .await?;
        let mut n = 0;
        for (id, cipher) in rows {
            let aad = format!("{}{id}", crate::crypto::UPSTREAM_FLOW_AAD_PREFIX);
            let plain =
                hermes_core_primitives::crypto::open(old_secret, &aad, &cipher).map_err(|_| {
                    RotateError::Undecryptable {
                        domain: self.domain(),
                        row: id.clone(),
                    }
                })?;
            let resealed = hermes_core_primitives::crypto::seal(new_secret, &aad, plain.as_bytes())
                .map_err(|_| RotateError::Undecryptable {
                    domain: self.domain(),
                    row: id.clone(),
                })?;
            sqlx::query("UPDATE upstream_oauth_flows SET payload = ? WHERE id = ?")
                .bind(&resealed)
                .bind(&id)
                .execute(&mut **tx)
                .await?;
            n += 1;
        }
        Ok(n)
    }
}

/// 域 7:邮件出站载荷(DARMSTADTIUM_V1 D6/F3 扩面:验证码载荷密文;AAD 单源 =
/// account::mail_outbox::PAYLOAD_AAD_PREFIX)。全行转 —— queued/sent/dead 同域
/// 同钥,终态行 7 天保留窗内仍须可解(管理面取证)。
struct MailOutboxDomain;
#[async_trait::async_trait]
impl CipherDomainRotator for MailOutboxDomain {
    fn domain(&self) -> &'static str {
        "mail_outbox"
    }
    async fn rotate(
        &self,
        _secret: &dyn hermes_router_oauth::port::OAuthSecretBox,
        tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
        old_secret: &str,
        new_secret: &str,
    ) -> Result<usize, RotateError> {
        let rows: Vec<(String, Vec<u8>)> =
            sqlx::query_as("SELECT id, payload FROM mail_outbox ORDER BY id")
                .fetch_all(&mut **tx)
                .await?;
        let mut n = 0;
        for (id, cipher) in rows {
            let aad = format!(
                "{}{id}",
                hermes_router_account::mail_outbox::PAYLOAD_AAD_PREFIX
            );
            let plain =
                hermes_core_primitives::crypto::open(old_secret, &aad, &cipher).map_err(|_| {
                    RotateError::Undecryptable {
                        domain: self.domain(),
                        row: id.clone(),
                    }
                })?;
            let resealed = hermes_core_primitives::crypto::seal(new_secret, &aad, plain.as_bytes())
                .map_err(|_| RotateError::Undecryptable {
                    domain: self.domain(),
                    row: id.clone(),
                })?;
            sqlx::query("UPDATE mail_outbox SET payload = ? WHERE id = ?")
                .bind(&resealed)
                .bind(&id)
                .execute(&mut **tx)
                .await?;
            n += 1;
        }
        Ok(n)
    }
}

/// 域 8:礼品兑换码(DARMSTADTIUM_V1 D7/F4:明文列退役 → hash+cipher;AAD =
/// `hermes-router:redeem:{code_hash}`,hash 插入前已知唯一身份)。NULL 密文行 =
/// 回填钩子未及(fail-closed 明文保留态),跳过不视为失败(与 api_keys NULL 同律;
/// 回填钩子 serving 前清账,serving 态无 NULL)。
struct GiftCodesDomain;
#[async_trait::async_trait]
impl CipherDomainRotator for GiftCodesDomain {
    fn domain(&self) -> &'static str {
        "gift_codes"
    }
    async fn rotate(
        &self,
        _secret: &dyn hermes_router_oauth::port::OAuthSecretBox,
        tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
        old_secret: &str,
        new_secret: &str,
    ) -> Result<usize, RotateError> {
        let rows: Vec<(i64, String, Vec<u8>)> = sqlx::query_as(
            "SELECT id, code_hash, code_cipher FROM gift_codes \
             WHERE code_cipher IS NOT NULL AND code_hash IS NOT NULL ORDER BY id",
        )
        .fetch_all(&mut **tx)
        .await?;
        let mut n = 0;
        for (id, hash, cipher) in rows {
            let resealed =
                crate::crypto::redeem_secret::rotate(old_secret, new_secret, &hash, &cipher)
                    .map_err(|_| RotateError::Undecryptable {
                        domain: self.domain(),
                        row: id.to_string(),
                    })?;
            sqlx::query("UPDATE gift_codes SET code_cipher = ? WHERE id = ?")
                .bind(&resealed)
                .bind(id)
                .execute(&mut **tx)
                .await?;
            n += 1;
        }
        Ok(n)
    }
}

/// 域 9(WO-162 令②):用户绑定平台访问令牌(表 DDL 所有权在 API 基线段;
/// AAD = `hermes-router:oauthuser:{user_id}:{provider}`)。**漏注册 = 轮换后
/// GitHub Star 校验全体解不开**(fail-closed 但奖励不可领),故必须在册。
struct OAuthBindingTokensDomain;
#[async_trait::async_trait]
impl CipherDomainRotator for OAuthBindingTokensDomain {
    fn domain(&self) -> &'static str {
        "oauth_binding_tokens"
    }
    async fn rotate(
        &self,
        _secret: &dyn hermes_router_oauth::port::OAuthSecretBox,
        tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
        old_secret: &str,
        new_secret: &str,
    ) -> Result<usize, RotateError> {
        let rows: Vec<(String, String, Vec<u8>, Option<Vec<u8>>)> = sqlx::query_as(
            "SELECT user_id, provider, token_cipher, refresh_token_cipher \
             FROM oauth_binding_tokens ORDER BY user_id, provider",
        )
        .fetch_all(&mut **tx)
        .await?;
        let mut n = 0;
        for (user_id, provider, cipher, refresh_cipher) in rows {
            let resealed = hermes_router_oauth::binding_token::rotate_cipher(
                old_secret, new_secret, &user_id, &provider, &cipher,
            )
            .map_err(|_| RotateError::Undecryptable {
                domain: self.domain(),
                row: format!("{user_id}/{provider}"),
            })?;
            // refresh token 与 access token 同域同 AAD;漏转 = 过期后无法续期。
            let resealed_refresh = match refresh_cipher.as_deref() {
                Some(cipher) => Some(
                    hermes_router_oauth::binding_token::rotate_cipher(
                        old_secret, new_secret, &user_id, &provider, cipher,
                    )
                    .map_err(|_| RotateError::Undecryptable {
                        domain: self.domain(),
                        row: format!("{user_id}/{provider}/refresh"),
                    })?,
                ),
                None => None,
            };
            sqlx::query(
                "UPDATE oauth_binding_tokens SET token_cipher = ?, refresh_token_cipher = ? \
                 WHERE user_id = ? AND provider = ?",
            )
            .bind(&resealed)
            .bind(resealed_refresh)
            .bind(&user_id)
            .bind(&provider)
            .execute(&mut **tx)
            .await?;
            n += 1;
        }
        Ok(n)
    }
}

/// 密文域注册表(唯一登记位;注册序 = 历史编排序,行为逐字节保持)。
fn domain_registry() -> Vec<Box<dyn CipherDomainRotator>> {
    vec![
        Box::new(ChannelCredentialsDomain),
        Box::new(ApiKeysDomain),
        Box::new(MailSendersDomain),
        Box::new(OAuthProvidersDomain),
        Box::new(PaymentProvidersDomain),
        Box::new(UpstreamOAuthFlowsDomain),
        Box::new(MailOutboxDomain),
        Box::new(GiftCodesDomain),
        Box::new(OAuthBindingTokensDomain),
    ]
}

/// 在调用方事务内完成全域重密封(注册制编排单点):handler 负责 begin/commit
/// 与内存热换 + 池重建,本函数零副作用泄漏(失败 = 事务未提交 = 库零变化)。
/// 计数按域名归位到 [`RotateReport`] 字段(出参契约不变)。
pub async fn rotate_all(
    secret: &dyn hermes_router_oauth::port::OAuthSecretBox,
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    old_secret: &str,
    new_secret: &str,
) -> Result<RotateReport, RotateError> {
    let mut report = RotateReport::default();
    for rotator in domain_registry() {
        let n = rotator.rotate(secret, tx, old_secret, new_secret).await?;
        match rotator.domain() {
            "channel_credentials" => report.channel_credentials = n,
            "api_keys" => report.api_keys = n,
            "mail_senders" => report.mail_senders = n,
            "oauth_providers" => report.oauth_providers = n,
            "payment_providers" => report.payment_providers = n,
            "upstream_oauth_flows" => report.upstream_oauth_flows = n,
            "mail_outbox" => report.mail_outbox = n,
            "gift_codes" => report.gift_codes = n,
            "oauth_binding_tokens" => report.oauth_binding_tokens = n,
            other => unreachable!("unregistered rotate report field: {other}"),
        }
    }
    Ok(report)
}

/// 存量密文行总量(密文域 UNION;CURIUM_V1 D1 令① / CU-04 密钥丢失预判的
/// 判据输入;DARMSTADTIUM D6 扩 flows/mail_outbox 两域)。只读;零 = 新库或
/// 已全轮换,> 0 = 存量密文等待密钥匹配。
pub async fn count_cipher_rows(pool: &sqlx::SqlitePool) -> sqlx::Result<i64> {
    sqlx::query_scalar(
        "SELECT \
         (SELECT COUNT(*) FROM channel_credentials WHERE key_cipher IS NOT NULL) + \
         (SELECT COUNT(*) FROM api_keys WHERE key_cipher IS NOT NULL) + \
         (SELECT COUNT(*) FROM mail_senders WHERE password_cipher IS NOT NULL) + \
         (SELECT COUNT(*) FROM oauth_providers WHERE client_secret_cipher IS NOT NULL) + \
         (SELECT COUNT(*) FROM payment_providers WHERE secret_cipher IS NOT NULL) + \
         (SELECT COUNT(*) FROM upstream_oauth_flows) + \
         (SELECT COUNT(*) FROM mail_outbox) + \
         (SELECT COUNT(*) FROM gift_codes WHERE code_cipher IS NOT NULL) + \
         (SELECT COUNT(*) FROM oauth_binding_tokens)",
    )
    .fetch_one(pool)
    .await
}

#[cfg(test)]
mod count_tests {
    use super::*;

    async fn memory_pool() -> sqlx::SqlitePool {
        let pool = sqlx::SqlitePool::connect("sqlite::memory:")
            .await
            .expect("memory pool");
        for ddl in [
            "CREATE TABLE channel_credentials (id INTEGER PRIMARY KEY, key_cipher BLOB)",
            "CREATE TABLE api_keys (id INTEGER PRIMARY KEY, key_cipher BLOB)",
            "CREATE TABLE mail_senders (id INTEGER PRIMARY KEY, password_cipher BLOB)",
            "CREATE TABLE oauth_providers (provider TEXT PRIMARY KEY, client_secret_cipher BLOB)",
            "CREATE TABLE payment_providers (id INTEGER PRIMARY KEY, secret_cipher BLOB)",
            "CREATE TABLE upstream_oauth_flows (id TEXT PRIMARY KEY, payload BLOB, expires_at INTEGER)",
            "CREATE TABLE mail_outbox (id TEXT PRIMARY KEY, payload BLOB, status TEXT)",
            "CREATE TABLE gift_codes (id INTEGER PRIMARY KEY, code_hash TEXT, code_cipher BLOB)",
            "CREATE TABLE oauth_binding_tokens (user_id TEXT, provider TEXT, token_cipher BLOB, refresh_token_cipher BLOB, expires_at INTEGER, scope TEXT NOT NULL DEFAULT '', provider_account_id TEXT NOT NULL DEFAULT '', updated_at INTEGER, PRIMARY KEY (user_id, provider))",
        ] {
            sqlx::query(ddl).execute(&pool).await.expect("ddl");
        }
        pool
    }

    #[tokio::test]
    async fn empty_database_counts_zero() {
        let pool = memory_pool().await;
        assert_eq!(count_cipher_rows(&pool).await.unwrap(), 0);
    }

    #[tokio::test]
    async fn sums_across_all_cipher_domains() {
        let pool = memory_pool().await;
        sqlx::query("INSERT INTO channel_credentials (key_cipher) VALUES (x'01'), (x'02')")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO api_keys (key_cipher) VALUES (NULL)") // NULL 不计
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO mail_senders (password_cipher) VALUES (x'03')")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO oauth_providers VALUES ('github', x'04')")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO payment_providers (secret_cipher) VALUES (x'05')")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO upstream_oauth_flows VALUES ('f1', x'06', 9999999999)")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO mail_outbox VALUES ('m1', x'07', 'queued')")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO gift_codes (code_hash, code_cipher) VALUES ('h1', x'08')")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO oauth_binding_tokens (user_id, provider, token_cipher, updated_at) \
             VALUES ('u1', 'github', x'09', 1)",
        )
        .execute(&pool)
        .await
        .unwrap();
        assert_eq!(count_cipher_rows(&pool).await.unwrap(), 9);
    }
}
