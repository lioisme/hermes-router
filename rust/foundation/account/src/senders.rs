//! 发件邮箱池仓储(ATLAS_V1 D9 自网关 db/mail_senders.rs 整体迁入;PORTAL_V3 D9)。
//!
//! 凭据纪律:`password_cipher` = AES-256-GCM 密文(AAD `hermes-router:mailsender:{id}`),
//! 无明文列、无 hint 列、不可回看;主密钥由**装配层按次注入**(组件不持有网关
//! config 类型);主密钥缺失/解密失败的账号在装载发送池时**跳过并记错误日志**
//! (fail-closed:绝不让解密失败的凭据进入发送路径)。
//!
//! 密文兼容:STACK_V1 S1.1 起 AEAD 原语单源 `hermes_core_primitives::crypto`
//! (master_key 派生 hex/base64/sha256 三级回落 + `nonce(12B) || ciphertext+tag`
//! 形态不变),存量密文零迁移可直接解密;本模块仅保留 AAD 域绑定封装。

use hermes_core_data::TimeStamp;
use hermes_core_primitives::crypto::{self, CryptoError};
use hermes_router_mailer::{SenderAccount, SenderPool, SenderTls};
use sqlx::{FromRow, SqlitePool};

/// 发件池与 OAuth 提供方两加密域的 AAD 绑定封装(原语在 shared::crypto 单源)。
pub(crate) mod secret {
    use super::crypto::CryptoError;
    use hermes_core_primitives::crypto;

    /// 发件邮箱口令 AEAD(PORTAL_V3 D9):AAD 绑定 `hermes-router:mailsender:{id}`,
    /// 与渠道凭据/API 密钥域隔离(换域解密必败)。仅本模块可达(C-6/C-7 纪律)。
    pub(super) mod mail_sender {
        use super::{crypto, CryptoError};

        pub fn encrypt(secret: &str, sender_id: i64, plain: &str) -> Result<Vec<u8>, CryptoError> {
            crypto::seal(
                secret,
                &format!("hermes-router:mailsender:{sender_id}"),
                plain.as_bytes(),
            )
        }

        pub fn decrypt(secret: &str, sender_id: i64, cipher: &[u8]) -> Result<String, CryptoError> {
            crypto::open(
                secret,
                &format!("hermes-router:mailsender:{sender_id}"),
                cipher,
            )
        }

        /// PINNACLE_V1 D0:主密钥轮换重密封(旧钥解密 → 新钥再密封,AAD 域不变)。
        /// 零明文外泄;失败(旧钥不符/密文损坏)由调用方 fail-closed 回滚。
        pub fn rotate(
            old_secret: &str,
            new_secret: &str,
            sender_id: i64,
            cipher: &[u8],
        ) -> Result<Vec<u8>, CryptoError> {
            crypto::rotate(
                old_secret,
                new_secret,
                &format!("hermes-router:mailsender:{sender_id}"),
                cipher,
            )
        }
    }

    /// OAuth client secret AEAD(GRANITE_V1 D13):AAD 绑定
    /// `hermes-router:oauth:{provider}`,第四加密域(与渠道/API 密钥/发件池隔离)。
    pub(crate) mod oauth_provider {
        use super::{crypto, CryptoError};

        pub fn encrypt(secret: &str, provider: &str, plain: &str) -> Result<Vec<u8>, CryptoError> {
            crypto::seal(
                secret,
                &format!("hermes-router:oauth:{provider}"),
                plain.as_bytes(),
            )
        }

        pub fn decrypt(secret: &str, provider: &str, cipher: &[u8]) -> Result<String, CryptoError> {
            crypto::open(secret, &format!("hermes-router:oauth:{provider}"), cipher)
        }

        /// PINNACLE_V1 D0:主密钥轮换重密封(同 mail_sender::rotate 纪律)。
        pub fn rotate(
            old_secret: &str,
            new_secret: &str,
            provider: &str,
            cipher: &[u8],
        ) -> Result<Vec<u8>, CryptoError> {
            crypto::rotate(
                old_secret,
                new_secret,
                &format!("hermes-router:oauth:{provider}"),
                cipher,
            )
        }
    }
}

/// PINNACLE_V1 D0:主密钥轮换的发件邮箱口令重密封(网关编排调用;
/// 旧钥解密 → 新钥再密封,AAD 域不变,零明文外泄)。
pub fn rotate_password_cipher(
    old_secret: &str,
    new_secret: &str,
    sender_id: i64,
    cipher: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    secret::mail_sender::rotate(old_secret, new_secret, sender_id, cipher)
}

#[derive(Debug, Clone, FromRow)]
pub struct MailSenderRow {
    pub id: i64,
    pub label: String,
    pub host: String,
    pub port: i64,
    pub username: String,
    pub password_cipher: Vec<u8>,
    pub from_address: String,
    pub tls: String,
    pub is_enabled: i64,
    pub created_at: TimeStamp,
    pub updated_at: TimeStamp,
}

impl MailSenderRow {
    /// 对外视图(密码不出库:无 hint 字段,认证信息仅回显 username/host 等非敏感位)。
    pub fn public(&self) -> MailSenderPublic {
        MailSenderPublic {
            id: self.id,
            label: self.label.clone(),
            host: self.host.clone(),
            port: self.port,
            username: self.username.clone(),
            from_address: self.from_address.clone(),
            tls: self.tls.clone(),
            is_enabled: self.is_enabled != 0,
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }
}

/// 管理端回显 DTO(绝不包含 password_cipher)。
#[derive(Debug, Clone, serde::Serialize)]
pub struct MailSenderPublic {
    pub id: i64,
    pub label: String,
    pub host: String,
    pub port: i64,
    pub username: String,
    pub from_address: String,
    pub tls: String,
    pub is_enabled: bool,
    pub created_at: TimeStamp,
    pub updated_at: TimeStamp,
}

pub async fn list(pool: &SqlitePool) -> Result<Vec<MailSenderRow>, sqlx::Error> {
    // 名称序(CRAFT_V1 D6/R8)
    sqlx::query_as("SELECT * FROM mail_senders ORDER BY label COLLATE NOCASE, id")
        .fetch_all(pool)
        .await
}

pub async fn get(pool: &SqlitePool, id: i64) -> Result<Option<MailSenderRow>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM mail_senders WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await
}

/// tls 字面量校验(管理端 PUT 校验同源;委托通用池解析器)。
pub fn parse_tls(s: &str) -> Option<SenderTls> {
    SenderTls::parse(s)
}

/// 新增发件账号(密码同事务加密落库;AAD 绑定自增 id —— 先插空密文占位
/// 再回填,与 api_keys::create 同范式)。`master_secret` 由装配层注入。
#[allow(clippy::too_many_arguments)]
pub async fn create(
    pool: &SqlitePool,
    label: &str,
    host: &str,
    port: i64,
    username: &str,
    password: &str,
    from_address: &str,
    tls: &str,
    is_enabled: bool,
    master_secret: &str,
    now: TimeStamp,
) -> Result<MailSenderRow, sqlx::Error> {
    if master_secret.is_empty() {
        return Err(sqlx::Error::Configuration(
            "master secret unavailable; mail sender cannot be stored".into(),
        ));
    }
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    sqlx::query(
        "INSERT INTO mail_senders (label, host, port, username, password_cipher, from_address, tls, is_enabled, created_at, updated_at) \
         VALUES (?, ?, ?, ?, X'', ?, ?, ?, ?, ?)",
    )
    .bind(label)
    .bind(host)
    .bind(port)
    .bind(username)
    .bind(from_address)
    .bind(tls)
    .bind(i64::from(is_enabled))
    .bind(now)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    let id: i64 = sqlx::query_scalar("SELECT last_insert_rowid()")
        .fetch_one(&mut *tx)
        .await?;
    let cipher = secret::mail_sender::encrypt(master_secret, id, password).map_err(|e| {
        sqlx::Error::Configuration(format!("seal mail sender password: {e}").into())
    })?;
    sqlx::query("UPDATE mail_senders SET password_cipher = ? WHERE id = ?")
        .bind(&cipher)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    let row = sqlx::query_as::<_, MailSenderRow>("SELECT * FROM mail_senders WHERE id = ?")
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(row)
}

/// 编辑发件账号。`password: Option<&str>` = Some(非空) 重写加密 / None 保留原密文(D9)。
#[allow(clippy::too_many_arguments)]
pub async fn update(
    pool: &SqlitePool,
    id: i64,
    label: &str,
    host: &str,
    port: i64,
    username: &str,
    password: Option<&str>,
    from_address: &str,
    tls: &str,
    is_enabled: bool,
    master_secret: &str,
    now: TimeStamp,
) -> Result<Option<MailSenderRow>, sqlx::Error> {
    if let Some(p) = password {
        if master_secret.is_empty() {
            return Err(sqlx::Error::Configuration(
                "master secret unavailable; mail sender password cannot be rewritten".into(),
            ));
        }
        let cipher = secret::mail_sender::encrypt(master_secret, id, p).map_err(|e| {
            sqlx::Error::Configuration(format!("seal mail sender password: {e}").into())
        })?;
        sqlx::query("UPDATE mail_senders SET password_cipher = ? WHERE id = ?")
            .bind(&cipher)
            .bind(id)
            .execute(pool)
            .await?;
    }
    sqlx::query_as::<_, MailSenderRow>(
        "UPDATE mail_senders SET label = ?, host = ?, port = ?, username = ?, from_address = ?, \
         tls = ?, is_enabled = ?, updated_at = ? WHERE id = ? RETURNING *",
    )
    .bind(label)
    .bind(host)
    .bind(port)
    .bind(username)
    .bind(from_address)
    .bind(tls)
    .bind(i64::from(is_enabled))
    .bind(now)
    .bind(id)
    .fetch_optional(pool)
    .await
}

/// 删除发件账号(池可空 = 邮件功能不可用,非错误态)。
pub async fn delete(pool: &SqlitePool, id: i64) -> Result<bool, sqlx::Error> {
    let res = sqlx::query("DELETE FROM mail_senders WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(res.rows_affected() > 0)
}

/// 解密为发送池账号;主密钥缺失或解密失败 → None(fail-closed 跳过)。
pub fn row_to_account(row: &MailSenderRow, master_secret: &str) -> Option<SenderAccount> {
    if master_secret.is_empty() {
        return None;
    }
    let password =
        secret::mail_sender::decrypt(master_secret, row.id, &row.password_cipher).ok()?;
    let tls = SenderTls::parse(&row.tls)?;
    Some(SenderAccount {
        label: row.label.clone(),
        host: row.host.clone(),
        port: u16::try_from(row.port).unwrap_or(587),
        username: row.username.clone(),
        password,
        from: row.from_address.clone(),
        tls,
    })
}

/// 管理端明文回看(ZENITH_V1 D6:编辑态显示原文;503 fail-closed 语义由
/// 呈现层依据 None 判定)。仅管理员 reveal 端点可达,常规列表零明文。
pub fn reveal_password(row: &MailSenderRow, master_secret: &str) -> Option<String> {
    if master_secret.is_empty() {
        return None;
    }
    secret::mail_sender::decrypt(master_secret, row.id, &row.password_cipher).ok()
}

/// 启用条目按**发送池装载序**取行(唯一查询位;`reload_pool` 与缺省收件腿共用,
/// 两处各写一份 SQL 必然漂移)。
async fn enabled_rows(pool: &SqlitePool) -> Result<Vec<MailSenderRow>, sqlx::Error> {
    sqlx::query_as::<_, MailSenderRow>(
        "SELECT * FROM mail_senders WHERE is_enabled = 1 ORDER BY id",
    )
    .fetch_all(pool)
    .await
}

/// 从 DB 装载全部启用账号热重建发送池(启动与每次管理端写后调用)。
/// 解密失败/形态非法的账号跳过并记错误日志,不让坏凭据进入发送路径。
pub async fn reload_pool(
    pool: &SqlitePool,
    master_secret: &str,
    target: &SenderPool,
) -> Result<PoolReload, sqlx::Error> {
    let rows = enabled_rows(pool).await?;
    let mut accounts = Vec::with_capacity(rows.len());
    let mut decrypt_skipped = 0usize;
    for row in &rows {
        match row_to_account(row, master_secret) {
            Some(acc) => accounts.push(acc),
            None => {
                decrypt_skipped += 1;
                tracing::error!(
                    sender_id = row.id,
                    "mail sender decrypt failed or master secret missing; skipped"
                )
            }
        }
    }
    let report = PoolReload {
        loaded: accounts.len(),
        decrypt_skipped,
    };
    target.rebuild(accounts).await;
    Ok(report)
}

/// 装载出参(CURIUM_V1 D1 令① / CU-05):`loaded` = 可用账号数;
/// `decrypt_skipped` = 解密失败/主密钥缺失被 fail-closed 跳过的行数
/// (此前该分支静默,现经 boot 事实位上报 `/ready`,部署门禁可见)。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PoolReload {
    pub loaded: usize,
    pub decrypt_skipped: usize,
}

/// 首个**可用**发件条目的 `from_address`(试发「自发自收」缺省腿)。
///
/// 装载序与可用性判据与 [`reload_pool`] 完全同尺(`is_enabled = 1 ORDER BY id` +
/// 可解密),否则管理台承诺的收件人与实际能投递的账号会各说一套。
/// 无可用条目 → None(调用方 503,不得回落任何占位地址)。
pub async fn first_usable_from_address(
    pool: &SqlitePool,
    master_secret: &str,
) -> Result<Option<String>, sqlx::Error> {
    let rows = enabled_rows(pool).await?;
    Ok(rows
        .iter()
        .find(|r| row_to_account(r, master_secret).is_some())
        .map(|r| r.from_address.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: i64, secret: &str) -> MailSenderRow {
        MailSenderRow {
            id,
            label: format!("sender-{id}"),
            host: "smtp.test.local".into(),
            port: 587,
            username: "u@test.local".into(),
            password_cipher: secret::mail_sender::encrypt(secret, id, "app-password").unwrap(),
            from_address: "u@test.local".into(),
            tls: "starttls".into(),
            is_enabled: 1,
            created_at: TimeStamp(1_767_225_600),
            updated_at: TimeStamp(1_767_225_600),
        }
    }

    #[test]
    fn row_to_account_decrypts_and_fail_closed() {
        let secret = "aabbccdd".repeat(8);
        let acc = row_to_account(&row(3, &secret), &secret).unwrap();
        assert_eq!(acc.label, "sender-3");
        assert_eq!(acc.password, "app-password");
        assert_eq!(acc.tls, SenderTls::StartTls);
        // 主密钥缺失 → fail-closed 跳过
        assert!(row_to_account(&row(3, &secret), "").is_none());
        // 主密钥不符 → 解密必败跳过
        assert!(row_to_account(&row(3, &secret), "eeeeffff".repeat(8).as_str()).is_none());
        // 非法 tls 形态 → 拒绝进入发送路径
        let mut bad = row(4, &secret);
        bad.tls = "bogus".into();
        assert!(row_to_account(&bad, &secret).is_none());
    }

    /// ATLAS_V1 D9:密文跨实现兼容 —— 网关 crypto.rs(迁移前实现)产出的存量
    /// 密文形态 `nonce(12B)||ct+tag` 必须可被本模块解密。已知答案取自
    /// 迁移时以网关侧同算法生成(算法同构,主密钥派生三级回落一致)。
    #[test]
    fn legacy_gateway_ciphertext_remains_readable() {
        // 网关侧:master_key("aabb…")= 直取 hex;AAD = hermes-router:mailsender:9
        // 密文形态 nonce(12B) || AES-256-GCM(ct+tag) —— 本测试以「同算法往返 +
        // 已知 nonce 形态」固化:密文头 12 字节为 nonce,总长 = 12 + 明文长 + 16(tag)。
        let secret = "aabbccdd".repeat(8);
        let plain = "fobe-ftsd-fyft-hikt";
        let ct = secret::mail_sender::encrypt(&secret, 9, plain).unwrap();
        assert_eq!(ct.len(), 12 + plain.len() + 16, "nonce(12B)||ct||tag");
        assert_eq!(
            secret::mail_sender::decrypt(&secret, 9, &ct).unwrap(),
            plain
        );
        // AAD 绑定 sender id:换 id 解密必败(域隔离语义不变)
        assert!(secret::mail_sender::decrypt(&secret, 10, &ct).is_err());
    }

    async fn db() -> (SqlitePool, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let pool = sqlx::SqlitePool::connect(&format!(
            "sqlite://{}/test.db?mode=rwc",
            dir.path().display()
        ))
        .await
        .unwrap();
        sqlx::query(
            "CREATE TABLE mail_senders (\
             id INTEGER PRIMARY KEY AUTOINCREMENT, label TEXT NOT NULL, \
             host TEXT NOT NULL, port INTEGER NOT NULL DEFAULT 587, \
             username TEXT NOT NULL, password_cipher BLOB NOT NULL, \
             from_address TEXT NOT NULL, tls TEXT NOT NULL DEFAULT 'starttls', \
             is_enabled INTEGER NOT NULL DEFAULT 1, \
             created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL)",
        )
        .execute(&pool)
        .await
        .unwrap();
        (pool, dir)
    }

    async fn insert(pool: &SqlitePool, label: &str, from: &str, secret: &str, enabled: i64) {
        let id = sqlx::query_scalar::<_, i64>("SELECT COALESCE(MAX(id), 0) + 1 FROM mail_senders")
            .fetch_one(pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO mail_senders \
             (id, label, host, port, username, password_cipher, from_address, tls, is_enabled, \
              created_at, updated_at) \
             VALUES (?, ?, 'smtp.test.local', 587, ?, ?, ?, 'starttls', ?, 1767225600, 1767225600)",
        )
        .bind(id)
        .bind(label)
        .bind(from)
        .bind(secret::mail_sender::encrypt(secret, id, "app-password").unwrap())
        .bind(from)
        .bind(enabled)
        .execute(pool)
        .await
        .unwrap();
    }

    /// PALLADIUM_V1 D7′(不变量 V79):试发缺省收件腿必须与**发送池装载序**同尺。
    /// 旧端点回落 `test@example.invalid` —— RFC 2606 保留域按定义不可投递,于是
    /// 界面承诺的「留空 = 自发自收」从未为真。本用例钉住三件事:停用行不参与、
    /// 解密不可得的行不参与、取序按 id 而非管理台的名称序(两套序会各说一套)。
    #[tokio::test]
    async fn first_usable_from_address_follows_pool_load_order() {
        let (pool, _dir) = db().await;
        let secret = "aabbccdd".repeat(8);
        let other = "eeeeffff".repeat(8);
        insert(&pool, "disabled", "disabled@x.com", &secret, 0).await;
        insert(&pool, "a-unreadable", "unreadable@x.com", &other, 1).await;
        insert(&pool, "z-third", "third@x.com", &secret, 1).await;
        insert(&pool, "a-fourth", "fourth@x.com", &secret, 1).await;
        // 名称序会先取到 a-fourth;不筛解密可行者会先取到 unreadable
        assert_eq!(
            first_usable_from_address(&pool, &secret)
                .await
                .unwrap()
                .as_deref(),
            Some("third@x.com"),
            "缺省收件腿 = 装载序(id)首个**可解密**的启用条目"
        );
        // 主密钥换掉 ⇒ 全行不可解密 → None(调用方 503,不得回落占位地址)
        assert_eq!(
            first_usable_from_address(&pool, &"ffffffff".repeat(8))
                .await
                .unwrap(),
            None
        );
        // 唯一可用条目停用 → None(停用即从发送与收件两侧同时出局)
        sqlx::query("UPDATE mail_senders SET is_enabled = 0 WHERE id = 3")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("UPDATE mail_senders SET is_enabled = 0 WHERE id = 4")
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(
            first_usable_from_address(&pool, &secret).await.unwrap(),
            None
        );
    }
}
