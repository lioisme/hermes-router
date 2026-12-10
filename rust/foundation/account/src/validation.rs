//! 身份输入校验(注册与管理端资料编辑共用;RECTIFY_V3 D7 自 api/auth.rs 上移)。
//! GRANITE_V1 D12:策略参数化 —— 长度/字符集/复杂度由管理员经 system_settings
//! 配置([`UsernamePolicy`]/[`PasswordPolicy`]),缺省口径 = 用户拍板
//! (用户名 4..=7 仅英数;密码 ≥8 必含大小写+数字);存量不回填。

/// 用户名字符集档位(GRANITE_V1 D12;管理台可配的「文本类型」)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsernameCharset {
    /// 仅英文字母与数字(缺省)
    Alnum,
    /// 英数 + 下划线
    AlnumUnderscore,
    /// 自由档:维持原行为(无空白、无 '@' 的 UTF-8 可见字符)
    Free,
}

impl UsernameCharset {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "alnum" => Some(Self::Alnum),
            "alnum_underscore" => Some(Self::AlnumUnderscore),
            "free" => Some(Self::Free),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Alnum => "alnum",
            Self::AlnumUnderscore => "alnum_underscore",
            Self::Free => "free",
        }
    }
}

/// 用户名策略:长度窗 + 字符集。
#[derive(Debug, Clone, Copy)]
pub struct UsernamePolicy {
    pub min: usize,
    pub max: usize,
    pub charset: UsernameCharset,
}

/// 缺省策略 = 用户拍板口径(GRANITE_V1 D12):4..=7 字符、仅英数。
pub const USERNAME_POLICY_DEFAULT: UsernamePolicy = UsernamePolicy {
    min: 4,
    max: 7,
    charset: UsernameCharset::Alnum,
};

impl UsernamePolicy {
    /// 边界合法性(PUT settings 校验单源):域取自 `settings` 数值登记表(HORIZON D5)。
    pub fn check_bounds(min: usize, max: usize) -> Result<(), &'static str> {
        let lo = crate::settings::USERNAME_MIN_LENGTH_BOUND;
        let hi = crate::settings::USERNAME_MAX_LENGTH_BOUND;
        if !(lo.accepts(min as i64) && hi.accepts(max as i64) && min <= max) {
            return Err("invalid username length bounds");
        }
        Ok(())
    }

    /// 策略校验(free 档仍强制无空白与无 '@':邮箱分流标识不受策略影响)。
    pub fn validate(&self, name: &str) -> Result<(), &'static str> {
        let n = name.trim();
        let len = n.chars().count();
        if len < self.min {
            return Err("username too short");
        }
        if len > self.max {
            return Err("username too long");
        }
        match self.charset {
            UsernameCharset::Alnum => {
                if !n.bytes().all(|b| b.is_ascii_alphanumeric()) {
                    return Err("username must be letters and digits only");
                }
            }
            UsernameCharset::AlnumUnderscore => {
                if !n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                    return Err("username must be letters, digits or underscore only");
                }
            }
            UsernameCharset::Free => {
                if n.chars().any(char::is_whitespace) {
                    return Err("username must not contain whitespace");
                }
                if n.contains('@') {
                    return Err("username must not contain '@'");
                }
            }
        }
        Ok(())
    }

    /// OAuth 候选名清洗(GRANITE_V1 D12⑥):按 charset 剔除非法字符
    /// (free 档原样返回)。
    pub fn sanitize(&self, name: &str) -> String {
        match self.charset {
            UsernameCharset::Free => name.to_string(),
            UsernameCharset::Alnum => name.chars().filter(|c| c.is_ascii_alphanumeric()).collect(),
            UsernameCharset::AlnumUnderscore => name
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect(),
        }
    }
}

/// 密码策略:长度窗 + 复杂度布尔(符号可选)。
#[derive(Debug, Clone, Copy)]
pub struct PasswordPolicy {
    pub min: usize,
    pub max: usize,
    pub require_upper: bool,
    pub require_lower: bool,
    pub require_digit: bool,
    pub require_symbol: bool,
}

/// 缺省策略 = 用户拍板口径(GRANITE_V1 D12):≥8 字符、必含大小写与数字。
pub const PASSWORD_POLICY_DEFAULT: PasswordPolicy = PasswordPolicy {
    min: 8,
    max: 128,
    require_upper: true,
    require_lower: true,
    require_digit: true,
    require_symbol: false,
};

impl PasswordPolicy {
    /// 边界合法性(PUT settings 校验单源):域取自 `settings` 数值登记表(HORIZON D5)。
    pub fn check_bounds(min: usize, max: usize) -> Result<(), &'static str> {
        let lo = crate::settings::PASSWORD_MIN_LENGTH_BOUND;
        let hi = crate::settings::PASSWORD_MAX_LENGTH_BOUND;
        if !(lo.accepts(min as i64) && hi.accepts(max as i64) && min <= max) {
            return Err("invalid password length bounds");
        }
        Ok(())
    }

    pub fn validate(&self, pw: &str) -> Result<(), &'static str> {
        let len = pw.chars().count();
        if len < self.min {
            return Err("password too short");
        }
        if len > self.max {
            return Err("password too long");
        }
        if self.require_upper && !pw.chars().any(|c| c.is_ascii_uppercase()) {
            return Err("password must contain an uppercase letter");
        }
        if self.require_lower && !pw.chars().any(|c| c.is_ascii_lowercase()) {
            return Err("password must contain a lowercase letter");
        }
        if self.require_digit && !pw.chars().any(|c| c.is_ascii_digit()) {
            return Err("password must contain a digit");
        }
        if self.require_symbol && !pw.chars().any(|c| !c.is_ascii_alphanumeric()) {
            return Err("password must contain a symbol");
        }
        Ok(())
    }
}

/// 用户名合法性(free 语义,恒定不变):1..=64 字符、无空白、不含 '@'
/// ('@' 是邮箱登录标识符的分流依据)。**保留名输入等豁免面使用本函数**;
/// 注册/改名等策略面使用 [`UsernamePolicy::validate`]。
pub fn valid_username(name: &str) -> bool {
    let n = name.trim();
    !n.is_empty()
        && n.chars().count() <= 64
        && !n.chars().any(char::is_whitespace)
        && !n.contains('@')
}

/// 邮箱合法性(MERIDIAN_V1 D8):RFC 5322/6532 解析单源(email-address-parser),
/// 手写宽松谓词退役。域名/别名/一次性域名策略面见 [`crate::email_policy`]。
pub fn valid_email(email: &str) -> bool {
    crate::email_policy::valid_syntax(email)
}

/// 密码合法性(free 语义,恒定不变):≥8 字符且同时含字母与数字。
/// 策略面(注册/改密/管理员建户与重置)使用 [`PasswordPolicy::validate`]。
pub fn valid_password(pw: &str) -> bool {
    pw.chars().count() >= 8
        && pw.chars().any(|c| c.is_ascii_alphabetic())
        && pw.chars().any(|c| c.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn username_rules() {
        assert!(valid_username("alice"));
        assert!(!valid_username("al ice"));
        assert!(!valid_username("al@ice"));
        assert!(!valid_username(""));
        assert!(!valid_username(&"x".repeat(65)));
    }

    #[test]
    fn email_and_password_rules() {
        assert!(valid_email("a@b.com"));
        assert!(!valid_email("no-at-sign"));
        assert!(!valid_email("a b@c.com"));
        assert!(valid_password("Passw0rd"));
        assert!(!valid_password("passwordonly"));
        assert!(!valid_password("12345678"));
        assert!(!valid_password("Pw1"));
    }

    #[test]
    fn username_policy_default_is_four_to_seven_alnum() {
        let p = USERNAME_POLICY_DEFAULT;
        assert!(p.validate("ab12").is_ok(), "4 位英数通过");
        assert!(p.validate("abcd7").is_ok(), "5 位英数通过");
        assert!(p.validate("abc").is_err(), "3 位过短");
        assert!(p.validate("abcd6789").is_err(), "8 位超长");
        assert!(p.validate("ab_12").is_err(), "下划线不在 alnum 档");
        assert!(p.validate("用户名").is_err(), "非 ASCII 不在 alnum 档");
        // free 档:维持 legacy 语义但长度窗仍生效
        let free = UsernamePolicy {
            min: 2,
            max: 64,
            charset: UsernameCharset::Free,
        };
        assert!(free.validate("no-reply").is_ok());
        assert!(free.validate("a").is_err());
        // 边界校验
        assert!(UsernamePolicy::check_bounds(4, 7).is_ok());
        assert!(UsernamePolicy::check_bounds(0, 7).is_err());
        assert!(UsernamePolicy::check_bounds(8, 7).is_err());
    }

    #[test]
    fn password_policy_default_requires_cases_and_digit() {
        let p = PASSWORD_POLICY_DEFAULT;
        assert!(p.validate("Passw0rd").is_ok());
        assert!(p.validate("password1").is_err(), "缺大写");
        assert!(p.validate("PASSWORD1").is_err(), "缺小写");
        assert!(p.validate("Password").is_err(), "缺数字");
        assert!(p.validate("Pw1xyz").is_err(), "7 位过短");
        assert!(p.validate("Pw1").is_err());
        // 符号可选(缺省 false)
        assert!(PASSWORD_POLICY_DEFAULT.validate("Passw0rd").is_ok());
        let sym = PasswordPolicy {
            require_symbol: true,
            ..PASSWORD_POLICY_DEFAULT
        };
        assert!(sym.validate("Passw0rd").is_err());
        assert!(sym.validate("Passw0rd!").is_ok());
        assert!(PasswordPolicy::check_bounds(8, 128).is_ok());
        assert!(PasswordPolicy::check_bounds(5, 128).is_err());
    }

    #[test]
    fn oauth_sanitize_strips_by_charset() {
        let p = USERNAME_POLICY_DEFAULT;
        assert_eq!(p.sanitize("octo-cat"), "octocat");
        assert_eq!(p.sanitize("ada_l"), "adal");
    }
}
