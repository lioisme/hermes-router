//! 邮箱验证码原语(PORTAL_V3 D2;RECTIFY_V3 D7 链接式令牌的继任)。
//!
//! 表 `email_verifications`(迁移 014 建,017 扩 attempts/target):
//! * 数字 OTP(CSPRNG),SHA-256 hex 落库,明文码仅存在于邮件与签发返回;
//! * purpose 规范三值 register|rebind_email(链接式 'verify_email' 已退役);
//! * 单用户单用途单活跃码(签发先作废未消费同用途行);
//! * 重发限频(键 = user+purpose):最小间隔 + 每日上限;
//! * 错误码累计尝试阈值次即作废(空间小,防在线爆破);
//! * target 绑定发往地址(换绑场景防「换目标消费」)。
//!
//! 策略(位数/有效期/限频/尝试阈值)= system_settings 五键(ZENITH_V1 D5,
//! [`crate::settings::verification_policy`] 单源),签发/消费逐请求读取,
//! 管理台改后即时生效;缺行/损坏回落 [`crate::settings::VerificationPolicy::DEFAULT`]。
//!
//! 过期判定 RFC3339 parse 失败视为过期(fail-closed,与 FULL_V2 W4 纪律同源)。

use hermes_core_primitives::crypto::sha256_hex;
use sqlx::SqlitePool;

use crate::{settings, AccountError, AccountResult};

/// 验证码用途(迁移 017 purpose 规范值;呈现层稳定错误映射共用;
/// ORBIT_V1:模板覆盖快照的键成分,需 Hash)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CodePurpose {
    /// 注册邮箱验证
    Register,
    /// 换绑邮箱(码发往新地址)
    RebindEmail,
    /// 忘记密码重置
    PasswordReset,
    /// 邮箱验证码登录(业主令②;默认停用,独立开关控制)
    Login,
}

impl CodePurpose {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Register => "register",
            Self::RebindEmail => "rebind_email",
            Self::PasswordReset => "password_reset",
            Self::Login => "login",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "register" => Some(Self::Register),
            "rebind_email" => Some(Self::RebindEmail),
            "password_reset" => Some(Self::PasswordReset),
            "login" => Some(Self::Login),
            _ => None,
        }
    }
}

/// 签发一枚验证码:返回明文(仅此一次);同用户同用途未消费旧码全部作废。
/// 限频/位数/有效期读 settings(`settings::verification_policy`)。
/// 超限频抛 `AccountError::Mail`(呈现层映射 429 `email_resend_limited`)。
pub async fn issue(
    pool: &SqlitePool,
    user_id: &str,
    purpose: CodePurpose,
    target: &str,
) -> AccountResult<String> {
    let policy = settings::verification_policy(pool).await?;
    let now = hermes_core_primitives::time::now_epoch();
    // 限频 1:同 user+purpose 两次发码最小间隔(epoch 纯整数比较,V2)
    let recent: Option<(i64,)> = sqlx::query_as(
        "SELECT created_at FROM email_verifications \
         WHERE user_id = ? AND purpose = ? ORDER BY created_at DESC LIMIT 1",
    )
    .bind(user_id)
    .bind(purpose.as_str())
    .fetch_optional(pool)
    .await?;
    if let Some((created_at,)) = recent {
        let age = now - created_at;
        if (0..policy.resend_interval_secs).contains(&age) {
            return Err(AccountError::Mail("resend rate limited".into()));
        }
    }
    // 限频 2:同 user+purpose 每日发码上限(UTC 日切;epoch 下界直绑)
    // TERRA_V1 D5:日切算法单源 = shared::time::utc_day_start(本函数零 chrono)
    let day_start = hermes_core_primitives::time::utc_day_start(now);
    let today_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM email_verifications \
         WHERE user_id = ? AND purpose = ? AND created_at >= ?",
    )
    .bind(user_id)
    .bind(purpose.as_str())
    .bind(day_start)
    .fetch_one(pool)
    .await?;
    if today_count >= policy.daily_limit {
        return Err(AccountError::Mail("daily resend limit exceeded".into()));
    }
    // 单活跃码:同 user+purpose 未消费旧码作废
    sqlx::query(
        "DELETE FROM email_verifications \
         WHERE user_id = ? AND purpose = ? AND used_at IS NULL",
    )
    .bind(user_id)
    .bind(purpose.as_str())
    .execute(pool)
    .await?;
    // 数字 OTP:CSPRNG 均匀取样 [0, 10^len),定宽 len 位(含前导零);
    // 位数值来自 settings(4..=10),10^10 在 u64 域内,溢出不可达
    let modulus = 10u64
        .checked_pow(policy.code_length as u32)
        .expect("code_length bounded to 10");
    let mut bytes = [0u8; 8];
    rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut bytes);
    let n = u64::from_be_bytes(bytes) % modulus;
    let code = format!("{n:0width$}", width = policy.code_length);
    let expires_at = now + policy.ttl_secs;
    sqlx::query(
        "INSERT INTO email_verifications \
         (user_id, token_hash, purpose, target, expires_at, attempts, created_at) \
         VALUES (?, ?, ?, ?, ?, 0, ?)",
    )
    .bind(user_id)
    .bind(sha256_hex(code.as_bytes()))
    .bind(purpose.as_str())
    .bind(target)
    .bind(expires_at)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(code)
}

/// 消费验证码:命中未过期未使用 → 置 used_at(一次性);业务副作用
/// (email_verified/密码更新/邮箱变更)由调用方紧随执行。
/// `target` 传 Some 时额外校验签发时绑定的发往地址一致(换绑场景防
/// 「用 A 地址的码改绑 B 地址」);register/reset 场景传 None。
/// 错误码累计达尝试阈值(settings `verification_max_attempts`)即作废
/// (防在线爆破)。无效/已用/目标不符 → 统一 TokenInvalid(不泄露区分);
/// 过期 → TokenExpired。
pub async fn consume(
    pool: &SqlitePool,
    user_id: &str,
    purpose: CodePurpose,
    code: &str,
    target: Option<&str>,
) -> AccountResult<()> {
    let policy = settings::verification_policy(pool).await?;
    let hash = sha256_hex(code.trim().as_bytes());
    let row: Option<(i64, i64, i64)> = sqlx::query_as(
        "SELECT id, expires_at, attempts FROM email_verifications \
         WHERE user_id = ? AND purpose = ? AND used_at IS NULL",
    )
    .bind(user_id)
    .bind(purpose.as_str())
    .fetch_optional(pool)
    .await?;
    let Some((id, expires_at, attempts)) = row else {
        return Err(AccountError::TokenInvalid("verification code".into()));
    };
    if expires_at < hermes_core_primitives::time::now_epoch() {
        return Err(AccountError::TokenExpired);
    }
    // 按目标码哈希精确比对(同用途单活跃码,行内即唯一候选)
    let stored: (String, String) =
        sqlx::query_as("SELECT token_hash, target FROM email_verifications WHERE id = ?")
            .bind(id)
            .fetch_one(pool)
            .await?;
    let target_ok = match target {
        Some(t) => stored.1 == t,
        None => true,
    };
    if stored.0 != hash || !target_ok {
        let attempts = attempts + 1;
        if attempts >= policy.max_attempts {
            sqlx::query("DELETE FROM email_verifications WHERE id = ?")
                .bind(id)
                .execute(pool)
                .await?;
        } else {
            sqlx::query("UPDATE email_verifications SET attempts = ? WHERE id = ?")
                .bind(attempts)
                .bind(id)
                .execute(pool)
                .await?;
        }
        return Err(AccountError::TokenInvalid("verification code".into()));
    }
    sqlx::query("UPDATE email_verifications SET used_at = ? WHERE id = ?")
        .bind(hermes_core_primitives::time::now_epoch())
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store;
    use sqlx::SqlitePool;

    async fn pool() -> (SqlitePool, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let pool =
            sqlx::SqlitePool::connect(&format!("sqlite://{}/t.db?mode=rwc", dir.path().display()))
                .await
                .unwrap();
        for ddl in [
            "CREATE TABLE IF NOT EXISTS system_settings \
             (key TEXT PRIMARY KEY, value TEXT NOT NULL, updated_at TEXT NOT NULL)",
            "CREATE TABLE IF NOT EXISTS users (\
             id TEXT PRIMARY KEY, username TEXT NOT NULL UNIQUE, \
             email TEXT UNIQUE COLLATE NOCASE, password_hash TEXT NOT NULL, \
             is_admin INTEGER NOT NULL DEFAULT 0, is_active INTEGER NOT NULL DEFAULT 1, \
             email_verified INTEGER NOT NULL DEFAULT 1, token_version INTEGER NOT NULL DEFAULT 0, \
             is_initial_admin INTEGER NOT NULL DEFAULT 0, \
             admin_role TEXT NOT NULL DEFAULT 'none', \
             last_login_ip TEXT NOT NULL DEFAULT '', last_login_at INTEGER, \
             created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL)",
            "CREATE TABLE IF NOT EXISTS email_verifications (\
             id INTEGER PRIMARY KEY AUTOINCREMENT, user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE, \
             token_hash TEXT NOT NULL UNIQUE, purpose TEXT NOT NULL DEFAULT 'verify_email', \
             target TEXT NOT NULL DEFAULT '', expires_at INTEGER NOT NULL, used_at INTEGER, \
             attempts INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL)",
        ] {
            sqlx::query(ddl).execute(&pool).await.unwrap();
        }
        // OBSIDIAN_V1 D5:验证码五键的出厂值来自预置行(迁移 1009),读取层已无
        // 代码缺省位 ⇒ 测试库须自行播种(值与 VerificationPolicy::SEED 同源)。
        for (key, value) in [
            (
                settings::KEY_VERIFICATION_CODE_LENGTH,
                settings::VerificationPolicy::SEED.code_length.to_string(),
            ),
            (
                settings::KEY_VERIFICATION_CODE_TTL_SECS,
                settings::VerificationPolicy::SEED.ttl_secs.to_string(),
            ),
            (
                settings::KEY_VERIFICATION_RESEND_INTERVAL_SECS,
                settings::VerificationPolicy::SEED
                    .resend_interval_secs
                    .to_string(),
            ),
            (
                settings::KEY_VERIFICATION_DAILY_LIMIT,
                settings::VerificationPolicy::SEED.daily_limit.to_string(),
            ),
            (
                settings::KEY_VERIFICATION_MAX_ATTEMPTS,
                settings::VerificationPolicy::SEED.max_attempts.to_string(),
            ),
        ] {
            sqlx::query(
                "INSERT INTO system_settings(key,value,updated_at) VALUES (?,?,'seeded') \
                 ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            )
            .bind(key)
            .bind(&value)
            .execute(&pool)
            .await
            .unwrap();
        }
        (pool, dir)
    }

    #[tokio::test]
    async fn code_issue_six_digits_and_consume_once() {
        let (pool, _dir) = pool().await;
        store::register(&pool, "u1", "a", Some("a@x.com"), "h")
            .await
            .unwrap();
        let code = issue(&pool, "u1", CodePurpose::Register, "a@x.com")
            .await
            .unwrap();
        assert_eq!(code.len(), 6);
        assert!(code.bytes().all(|b| b.is_ascii_digit()));
        consume(&pool, "u1", CodePurpose::Register, &code, None)
            .await
            .unwrap();
        // 单次使用:再消费必败
        assert!(matches!(
            consume(&pool, "u1", CodePurpose::Register, &code, None).await,
            Err(AccountError::TokenInvalid(_))
        ));
        // 无效码统一 TokenInvalid
        assert!(matches!(
            consume(&pool, "u1", CodePurpose::Register, "000000", None).await,
            Err(AccountError::TokenInvalid(_))
        ));
    }

    #[tokio::test]
    async fn target_binding_mismatch_rejected() {
        let (pool, _dir) = pool().await;
        store::register(&pool, "u1", "a", Some("a@x.com"), "h")
            .await
            .unwrap();
        let code = issue(&pool, "u1", CodePurpose::RebindEmail, "new@x.com")
            .await
            .unwrap();
        // 目标不符(拿 A 地址的码改绑 B 地址)→ 拒绝且计 attempts
        assert!(matches!(
            consume(
                &pool,
                "u1",
                CodePurpose::RebindEmail,
                &code,
                Some("other@x.com")
            )
            .await,
            Err(AccountError::TokenInvalid(_))
        ));
        // 目标一致 → 消费成功
        consume(
            &pool,
            "u1",
            CodePurpose::RebindEmail,
            &code,
            Some("new@x.com"),
        )
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn purposes_isolated_and_single_active_per_purpose() {
        let (pool, _dir) = pool().await;
        store::register(&pool, "u2", "b", Some("b@x.com"), "h")
            .await
            .unwrap();
        let reg = issue(&pool, "u2", CodePurpose::Register, "b@x.com")
            .await
            .unwrap();
        // 跨用途互不可消费
        assert!(matches!(
            consume(&pool, "u2", CodePurpose::PasswordReset, &reg, None).await,
            Err(AccountError::TokenInvalid(_))
        ));
        // 单活跃码:清掉限频记录(模拟限频窗口外重签发)后再签发,
        // 同用途未消费行恒为 1
        sqlx::query("DELETE FROM email_verifications WHERE user_id = 'u2'")
            .execute(&pool)
            .await
            .unwrap();
        let _reg2 = issue(&pool, "u2", CodePurpose::Register, "b@x.com")
            .await
            .unwrap();
        let (count,): (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM email_verifications \
             WHERE user_id = 'u2' AND purpose = 'register' AND used_at IS NULL",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(count, 1);
    }

    #[tokio::test]
    async fn resend_rate_limited_within_interval() {
        let (pool, _dir) = pool().await;
        store::register(&pool, "u3", "c", Some("c@x.com"), "h")
            .await
            .unwrap();
        let _c1 = issue(&pool, "u3", CodePurpose::RebindEmail, "new@x.com")
            .await
            .unwrap();
        // 60s 内重发被限(同用途);异用途不受影响
        assert!(matches!(
            issue(&pool, "u3", CodePurpose::RebindEmail, "new@x.com").await,
            Err(AccountError::Mail(_))
        ));
        let _c2 = issue(&pool, "u3", CodePurpose::PasswordReset, "c@x.com")
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn wrong_code_attempts_cap_invalidates() {
        let (pool, _dir) = pool().await;
        store::register(&pool, "u4", "d", Some("d@x.com"), "h")
            .await
            .unwrap();
        let code = issue(&pool, "u4", CodePurpose::PasswordReset, "d@x.com")
            .await
            .unwrap();
        // 连续输错尝试阈值次(settings 缺省)→ 码作废(正确码也失效)
        let max_attempts = settings::VerificationPolicy::DEFAULT.max_attempts;
        for _ in 0..max_attempts {
            assert!(matches!(
                consume(&pool, "u4", CodePurpose::PasswordReset, "000000", None).await,
                Err(AccountError::TokenInvalid(_))
            ));
        }
        assert!(matches!(
            consume(&pool, "u4", CodePurpose::PasswordReset, &code, None).await,
            Err(AccountError::TokenInvalid(_))
        ));
    }

    #[tokio::test]
    async fn target_binding_recorded() {
        let (pool, _dir) = pool().await;
        store::register(&pool, "u5", "e", Some("e@x.com"), "h")
            .await
            .unwrap();
        issue(&pool, "u5", CodePurpose::RebindEmail, "new@x.com")
            .await
            .unwrap();
        let (target,): (String,) =
            sqlx::query_as("SELECT target FROM email_verifications WHERE user_id = 'u5'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(target, "new@x.com");
    }

    #[tokio::test]
    async fn policy_settings_drive_length_and_rate() {
        let (pool, _dir) = pool().await;
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS system_settings \
             (key TEXT PRIMARY KEY, value TEXT NOT NULL, updated_at TEXT NOT NULL)",
        )
        .execute(&pool)
        .await
        .unwrap();
        store::register(&pool, "u6", "f", Some("f@x.com"), "h")
            .await
            .unwrap();
        // settings 位数 8 → 签发 8 位(ZENITH_V1 D5:位数/限频全量可配)
        sqlx::query(
            "INSERT INTO system_settings(key,value,updated_at) VALUES (?,?,'x') \
             ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        )
        .bind(settings::KEY_VERIFICATION_CODE_LENGTH)
        .bind("8")
        .execute(&pool)
        .await
        .unwrap();
        let code = issue(&pool, "u6", CodePurpose::Register, "f@x.com")
            .await
            .unwrap();
        assert_eq!(code.len(), 8);
        assert!(code.bytes().all(|b| b.is_ascii_digit()));
        // 8 位码可正常消费
        consume(&pool, "u6", CodePurpose::Register, &code, None)
            .await
            .unwrap();
        // 限频间隔来自 settings(30s):紧邻重发仍受限
        sqlx::query("DELETE FROM email_verifications WHERE user_id = 'u6'")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO system_settings(key,value,updated_at) VALUES (?,?,'x') \
             ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        )
        .bind(settings::KEY_VERIFICATION_RESEND_INTERVAL_SECS)
        .bind("30")
        .execute(&pool)
        .await
        .unwrap();
        let _c1 = issue(&pool, "u6", CodePurpose::Register, "f@x.com")
            .await
            .unwrap();
        assert!(matches!(
            issue(&pool, "u6", CodePurpose::Register, "f@x.com").await,
            Err(AccountError::Mail(_))
        ));
    }

    #[test]
    fn purpose_roundtrip() {
        for p in [
            CodePurpose::Register,
            CodePurpose::RebindEmail,
            CodePurpose::PasswordReset,
        ] {
            assert_eq!(CodePurpose::parse(p.as_str()), Some(p));
        }
        assert_eq!(CodePurpose::parse("verify_email"), None);
    }
}
