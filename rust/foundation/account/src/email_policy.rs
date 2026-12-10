//! 邮箱准入策略(MERIDIAN_V1 D8):域名白/黑名单 + 一次性域名拦截 + 别名拒绝。
//!
//! 选型纪律(所有者拍板"禁止手写手搓"):
//! * 语法与字段提取 = `email-address-parser`(RFC 5322/6532 PEG 解析器);
//! * 一次性域名数据 = `mailchecker`(5.5 万+ 域名持续维护的跨语言数据集);
//! * 白/黑名单与策略开关 = system_settings KV(管理台可配,零身份域 DDL)。
//!
//! 校验序:RFC 语法 → 域名策略 → 一次性域名 → 别名;稳定 code 见
//! [`EmailViolation::code`]。C11 合规:纯策略 + sqlx,零 axum/网关依赖。

use crate::settings::ConfigError;
use sqlx::SqlitePool;

/// RFC 语法校验单源(替代手写宽松谓词;调用方无需再做其他形态检查)。
pub fn valid_syntax(email: &str) -> bool {
    email_address_parser::EmailAddress::parse(email, None).is_some()
}

/// 域名策略档位(system_settings `email_domain_policy`)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EmailPolicyMode {
    /// 不做域名准入(缺省;一次性域名拦截与别名开关仍独立生效)
    #[default]
    Off,
    /// 仅白名单域名可注册
    Whitelist,
    /// 黑名单域名拒绝
    Blacklist,
}

impl EmailPolicyMode {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "off" => Some(Self::Off),
            "whitelist" => Some(Self::Whitelist),
            "blacklist" => Some(Self::Blacklist),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Whitelist => "whitelist",
            Self::Blacklist => "blacklist",
        }
    }
}

/// 准入校验违规(稳定 code 单源,呈现层映射各自的错误信封)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmailViolation {
    Syntax,
    DomainNotAllowed,
    DisposableNotAllowed,
    AliasNotAllowed,
}

impl EmailViolation {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Syntax => "invalid_email",
            Self::DomainNotAllowed => "email_domain_not_allowed",
            Self::DisposableNotAllowed => "email_disposable_not_allowed",
            Self::AliasNotAllowed => "email_alias_not_allowed",
        }
    }

    pub fn message(&self) -> &'static str {
        match self {
            Self::Syntax => "invalid email address",
            Self::DomainNotAllowed => "email domain is not allowed by the admission policy",
            Self::DisposableNotAllowed => "disposable email addresses are not allowed",
            Self::AliasNotAllowed => "email aliases (+tags) are not allowed",
        }
    }
}

/// 已装配的准入策略(settings 五键快照;每次校验现读,写后即时生效)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmailPolicy {
    pub mode: EmailPolicyMode,
    /// 域名小写归一去重后的白名单
    pub whitelist: Vec<String>,
    /// 域名小写归一去重后的黑名单
    pub blacklist: Vec<String>,
    /// 一次性域名拦截(mailchecker 数据源;缺省开)
    pub block_disposable: bool,
    /// `+` 别名拒绝(缺省关)
    pub reject_aliases: bool,
}

impl EmailPolicy {
    /// 自 system_settings 装配(OBSIDIAN_V1 D5:五枚预置行直取,
    /// 缺行 = `Missing`、档位/布尔非法 = `Invalid`;零代码缺省回落)。
    pub async fn from_pool(pool: &SqlitePool) -> Result<Self, ConfigError> {
        let raw = crate::settings::email_domain_policy_value(pool).await?;
        let mode = EmailPolicyMode::parse(raw.trim()).ok_or_else(|| ConfigError::Invalid {
            key: crate::settings::KEY_EMAIL_DOMAIN_POLICY,
            value: raw.clone(),
        })?;
        Ok(Self {
            mode,
            whitelist: crate::settings::email_domain_list(
                pool,
                crate::settings::KEY_EMAIL_DOMAIN_WHITELIST,
            )
            .await?,
            blacklist: crate::settings::email_domain_list(
                pool,
                crate::settings::KEY_EMAIL_DOMAIN_BLACKLIST,
            )
            .await?,
            block_disposable: crate::settings::email_block_disposable(pool).await?,
            reject_aliases: crate::settings::email_reject_aliases(pool).await?,
        })
    }

    /// 策略校验(同步;语法定义上先于策略,故 [`Self::check`] 一并承担语法门)。
    pub fn check(&self, email: &str) -> Result<(), EmailViolation> {
        let Some(parsed) = email_address_parser::EmailAddress::parse(email, None) else {
            return Err(EmailViolation::Syntax);
        };
        let domain = parsed.get_domain().to_ascii_lowercase();
        match self.mode {
            EmailPolicyMode::Off => {}
            EmailPolicyMode::Whitelist => {
                if !self.whitelist.contains(&domain) {
                    return Err(EmailViolation::DomainNotAllowed);
                }
            }
            EmailPolicyMode::Blacklist => {
                if self.blacklist.contains(&domain) {
                    return Err(EmailViolation::DomainNotAllowed);
                }
            }
        }
        // 语法已过 ⇒ is_valid == false 即命中一次性域名库(mailchecker 语义)
        if self.block_disposable && !mailchecker::is_valid(email) {
            return Err(EmailViolation::DisposableNotAllowed);
        }
        // RFC 5233 sub-addressing:`+` 后缀为别名标记(字段提取来自解析库)
        if self.reject_aliases && parsed.get_local_part().contains('+') {
            return Err(EmailViolation::AliasNotAllowed);
        }
        Ok(())
    }
}

/// 邮箱准入门的错误面(OBSIDIAN_V1 D5):策略**装配故障**与**准入违规**二分。
///
/// 旧实现在装配失败(DB 异常)时静默回落「off + 一次性域名拦截开」的**代码
/// 缺省策略** —— 预置终态下缺省位已撤,配置的缺行/非法值必须冒泡(500
/// `config_unavailable`),不得伪装成「策略未配置」。
#[derive(Debug, thiserror::Error)]
pub enum EmailGuardError {
    /// 策略五键读取失败(缺预置行 / 值非法 / DB 故障)→ 500 族。
    #[error(transparent)]
    Policy(ConfigError),
    /// 邮箱本身不合规 → 400 族(稳定 code 单源 [`EmailViolation::code`])。
    #[error("email not allowed: {}", .0.code())]
    Violation(EmailViolation),
}

impl EmailGuardError {
    /// 稳定业务码(呈现层据此本地化)。
    pub fn code(&self) -> &'static str {
        match self {
            Self::Policy(e) => e.code(),
            Self::Violation(v) => v.code(),
        }
    }

    pub fn message(&self) -> &'static str {
        match self {
            Self::Policy(_) => "email admission policy is unavailable",
            Self::Violation(v) => v.message(),
        }
    }

    /// 是否属准入违规臂(引导管理员建号等「降级为无邮箱」场景据此判定;
    /// 配置故障不属此列 —— 不得把故障伪装成用户输入问题)。
    pub fn is_violation(&self) -> bool {
        matches!(self, Self::Violation(_))
    }
}

/// 六写路径共用的单源入口:装配策略 + 校验(注册/换绑两步/管理员建改户/
/// OAuth 建号/引导管理员)。装配失败(缺预置行/非法值/DB 故障)如实冒泡。
pub async fn ensure_email_allowed(pool: &SqlitePool, email: &str) -> Result<(), EmailGuardError> {
    let policy = EmailPolicy::from_pool(pool)
        .await
        .map_err(EmailGuardError::Policy)?;
    policy.check(email).map_err(EmailGuardError::Violation)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::SqlitePool;

    /// 建「已按 1009 预置」的库(五键齐备;OBSIDIAN D5 起读取层零代码缺省)。
    async fn pool() -> (SqlitePool, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let pool =
            sqlx::SqlitePool::connect(&format!("sqlite://{}/t.db?mode=rwc", dir.path().display()))
                .await
                .unwrap();
        sqlx::query("CREATE TABLE IF NOT EXISTS system_settings (key TEXT PRIMARY KEY, value TEXT NOT NULL, updated_at TEXT NOT NULL)")
            .execute(&pool)
            .await
            .unwrap();
        for (key, value) in [
            ("email_domain_policy", "off"),
            ("email_domain_whitelist", ""),
            ("email_domain_blacklist", ""),
            ("email_block_disposable", "true"),
            ("email_reject_aliases", "false"),
        ] {
            set_key(&pool, key, value).await;
        }
        (pool, dir)
    }

    /// 预置被破坏的场景(缺行)用的裸库。
    async fn bare_pool() -> (SqlitePool, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let pool =
            sqlx::SqlitePool::connect(&format!("sqlite://{}/t.db?mode=rwc", dir.path().display()))
                .await
                .unwrap();
        sqlx::query("CREATE TABLE IF NOT EXISTS system_settings (key TEXT PRIMARY KEY, value TEXT NOT NULL, updated_at TEXT NOT NULL)")
            .execute(&pool)
            .await
            .unwrap();
        (pool, dir)
    }

    async fn set_key(pool: &SqlitePool, key: &str, value: &str) {
        sqlx::query("INSERT INTO system_settings(key,value,updated_at) VALUES (?,?,'x') ON CONFLICT(key) DO UPDATE SET value=excluded.value")
            .bind(key)
            .bind(value)
            .execute(pool)
            .await
            .unwrap();
    }

    #[test]
    fn syntax_gate_is_rfc_gbased() {
        assert!(valid_syntax("a@b.com"));
        assert!(valid_syntax("user.name+tag@sub.domain.io"));
        assert!(!valid_syntax("no-at-sign"));
        assert!(!valid_syntax("a b@c.com"));
        assert!(!valid_syntax("a@"));
        assert!(!valid_syntax("@b.com"));
        assert!(!valid_syntax("a@b..com"), "空域标签不过 RFC 语法");
    }

    #[test]
    fn default_policy_only_blocks_by_disposable() {
        let p = EmailPolicy {
            mode: EmailPolicyMode::Off,
            whitelist: vec![],
            blacklist: vec![],
            block_disposable: true,
            reject_aliases: false,
        };
        assert!(p.check("someone@gmail.com").is_ok());
        // mailchecker 数据集中的知名一次性域名
        assert_eq!(
            p.check("someone@mailinator.com"),
            Err(EmailViolation::DisposableNotAllowed)
        );
    }

    #[test]
    fn whitelist_blacklist_and_alias_matrix() {
        let wl = EmailPolicy {
            mode: EmailPolicyMode::Whitelist,
            whitelist: vec!["icloud.com".into()],
            blacklist: vec![],
            block_disposable: false,
            reject_aliases: false,
        };
        assert!(wl.check("a@icloud.com").is_ok());
        assert_eq!(
            wl.check("a@gmail.com"),
            Err(EmailViolation::DomainNotAllowed)
        );
        // 别名拒绝开关(拍板形态):白名单内域名 + 别名仍可拒绝
        let wl_alias = EmailPolicy {
            reject_aliases: true,
            ..wl
        };
        assert_eq!(
            wl_alias.check("xxx+1@icloud.com"),
            Err(EmailViolation::AliasNotAllowed)
        );
        let bl = EmailPolicy {
            mode: EmailPolicyMode::Blacklist,
            whitelist: vec![],
            blacklist: vec!["spam.example".into()],
            block_disposable: false,
            reject_aliases: false,
        };
        assert_eq!(
            bl.check("a@SPAM.example"),
            Err(EmailViolation::DomainNotAllowed),
            "域名比较大小写归一"
        );
        assert!(bl.check("a@ok.example").is_ok());
    }

    #[tokio::test]
    async fn from_pool_reads_preset_rows() {
        let (pool, _dir) = pool().await;
        let p = EmailPolicy::from_pool(&pool).await.unwrap();
        assert_eq!(p.mode, EmailPolicyMode::Off, "预置 off");
        assert!(p.block_disposable, "预置:一次性拦截开");
        assert!(!p.reject_aliases, "预置:别名拒绝关");
        assert!(
            p.whitelist.is_empty() && p.blacklist.is_empty(),
            "预置空名单"
        );
        set_key(&pool, crate::settings::KEY_EMAIL_DOMAIN_POLICY, "whitelist").await;
        set_key(
            &pool,
            crate::settings::KEY_EMAIL_DOMAIN_WHITELIST,
            "Example.com\na@b.cn, ,",
        )
        .await;
        set_key(&pool, crate::settings::KEY_EMAIL_REJECT_ALIASES, "true").await;
        let p = EmailPolicy::from_pool(&pool).await.unwrap();
        assert_eq!(p.mode, EmailPolicyMode::Whitelist);
        assert_eq!(
            p.whitelist,
            vec!["example.com".to_string(), "a@b.cn".to_string()]
        );
        assert!(p.reject_aliases);
        // OBSIDIAN D5:非法档位 = Invalid(旧「损坏静默回落 off」已退役)
        set_key(&pool, crate::settings::KEY_EMAIL_DOMAIN_POLICY, "bogus").await;
        assert!(matches!(
            EmailPolicy::from_pool(&pool).await,
            Err(ConfigError::Invalid { .. })
        ));
        // 缺预置行 = Missing
        sqlx::query("DELETE FROM system_settings WHERE key = ?")
            .bind(crate::settings::KEY_EMAIL_DOMAIN_POLICY)
            .execute(&pool)
            .await
            .unwrap();
        assert!(matches!(
            EmailPolicy::from_pool(&pool).await,
            Err(ConfigError::Missing(_))
        ));
    }

    /// OBSIDIAN D5:预置缺失时准入门 fail-closed(不得伪装成「策略未配置」)。
    #[tokio::test]
    async fn missing_preset_rows_fail_closed_not_silent_default_policy() {
        let (pool, _dir) = bare_pool().await;
        let err = ensure_email_allowed(&pool, "a@gmail.com")
            .await
            .expect_err("缺预置行必须冒泡");
        assert!(matches!(err, EmailGuardError::Policy(_)));
        assert!(!err.is_violation());
        assert_eq!(err.code(), "config_unavailable");
    }

    #[tokio::test]
    async fn ensure_email_allowed_end_to_end() {
        let (pool, _dir) = pool().await;
        // 预置策略(off + 一次性拦截开):语法门仍生效
        assert_eq!(
            ensure_email_allowed(&pool, "not-an-email")
                .await
                .err()
                .map(|e| e.code()),
            Some("invalid_email")
        );
        assert!(ensure_email_allowed(&pool, "user@example.com")
            .await
            .is_ok());
        assert_eq!(
            ensure_email_allowed(&pool, "user@mailinator.com")
                .await
                .err()
                .map(|e| e.code()),
            Some("email_disposable_not_allowed")
        );
    }
}
