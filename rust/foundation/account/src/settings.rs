//! 身份功能开关(RECTIFY_V3 D4/D6):system_settings KV 表中的账号语义开关。
//!
//! 归属说明:通用 KV 仓储(读写/配额键)在网关侧 `db::settings`;本模块只
//! 声明**身份语义**的键名与读取口径,使 iam 呈现层不依赖网关 crate。
//!
//! ## OBSIDIAN_V1 D5:预置默认值终态(业主原话「预置数据,而不是硬编码到代码中」)
//!
//! 全部设置键的出厂值一律以**数据**形态存在 —— 身份域键由组件迁移
//! `1009_obsidian_settings_seed.sql` 播种、网关域键由宿主迁移
//! `038_obsidian_settings_seed.sql` 播种(两枚迁移均 `ON CONFLICT(key) DO
//! NOTHING`,绝不覆盖管理员已改的值)。
//!
//! 因此**读取层不再有代码缺省位**:缺行 = [`ConfigError::Missing`]、值非法/
//! 越界 = [`ConfigError::Invalid`],一律冒泡为 500 `config_unavailable`,而不是
//! 静默回落到某个编译期常量。本模块残留的 `*_DEFAULT`/`*_POLICY_DEFAULT`/
//! [`NumericBound::seed`] 常量**只有一个身份 = 迁移播种值的镜像**(供
//! `tests/settings_seed_parity.rs` 对账),不得再作为读时回落。
//!
//! 唯一登记豁免:[`rendered_error_message`] —— 错误文案属展示层内容,DB 故障或
//! 管理员「恢复默认」(= 删键)都不得掩盖**原始错误**,故该函数保留 fail-open,
//! 缺省文案取自本模块 [`ERROR_MESSAGE_DEFAULTS`] 单表(调用点不再传字面量)。

use sqlx::SqlitePool;

/// 设置读取失败(OBSIDIAN_V1 D5:缺行/非法值不再回落代码缺省)。
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// 预置行缺失(迁移未播种,或键被误删)。
    #[error("settings row missing for key '{0}'")]
    Missing(&'static str),
    /// 值不可解析、或落在登记表合法域之外。
    #[error("invalid value for setting '{key}': '{value}'")]
    Invalid { key: &'static str, value: String },
    /// 底层存储故障(读取本身失败)。
    #[error("settings read failed: {0}")]
    Db(#[from] sqlx::Error),
}

impl ConfigError {
    /// 稳定业务码(呈现层据此出 500 `config_unavailable`)。
    pub fn code(&self) -> &'static str {
        match self {
            Self::Missing(_) | Self::Invalid { .. } => "config_unavailable",
            Self::Db(_) => "internal_error",
        }
    }

    /// 是否属「存储本身故障」臂(呈现层可据此选择日志级别;业务判定不用此值)。
    pub fn is_db_fault(&self) -> bool {
        matches!(self, Self::Db(_))
    }
}

/// 注册开关(站内/密码注册,HARMONY_V1 D8 语义收窄):关 → /auth/register
/// 403 `registration_disabled`;**不再**约束 OAuth 建号(见 KEY_OAUTH_SIGNUP_ENABLED)
pub const KEY_REGISTRATION_ENABLED: &str = "registration_enabled";
/// 用户名+密码登录开关:关 → 非 admin login 403 `login_disabled`(is_admin=1 豁免)
pub const KEY_LOGIN_PASSWORD_ENABLED: &str = "login_password_enabled";
/// 邮箱验证码登录开关(业主令②):缺省 **false**;关 → `/auth/email-otp/*` 403
/// `login_disabled`(未知邮箱也不泄露账号存在性)。
pub const KEY_EMAIL_OTP_LOGIN_ENABLED: &str = "email_otp_login_enabled";
/// 邮件能力总开关:关 → Mailer 不发信
pub const KEY_EMAIL_ENABLED: &str = "email_enabled";
/// 邮箱验证开关:开 → 未验证用户 login/refresh 403 `email_not_verified`
/// (互锁:开启须 email_enabled=true,呈现层校验)
pub const KEY_EMAIL_VERIFICATION_ENABLED: &str = "email_verification_enabled";
/// OAuth 建号总闸(HARMONY_V1 D8):关 → OAuth 自动建号 403
/// `oauth_signup_disabled`;已绑定身份的 OAuth 登录不受影响;provider 级
/// 启停(oauth_providers.is_enabled)为平台级独立门。「仅第三方注册登录」
/// 可达态 = 本键 true ∧ KEY_REGISTRATION_ENABLED false ∧ 某平台启用。
pub const KEY_OAUTH_SIGNUP_ENABLED: &str = "oauth_signup_enabled";
/// 第三方账号解绑总闸(OBSIDIAN_V2 要求⑩):缺省 **false** = 用户不可自助解绑
/// (含管理员本人,拍板 OV2-5(a));管理员在管理台「身份与安全」分区即时启停。
/// 关闭时 `DELETE /auth/oauth/{provider}` → 403 `oauth_unbind_disabled`,
/// 互联页(`GET /auth/oauth/directory`)出参位驱动前端隐藏解绑入口(声明驱动,零前端具名)。
pub const KEY_OAUTH_UNBIND_ENABLED: &str = "oauth_unbind_enabled";
/// 邀请机制总闸(RUTHENIUM_V1 D11/V95):开 → 注册面呈现邀请码输入
/// (`/public/config.invite_enabled`)且注册腿消费邀请码;关 → 邀请域静默
/// (既有关系行保留,只是不再发生新邀请)。缺省 false = 出厂不启用。
pub const KEY_INVITE_ENABLED: &str = "invite_enabled";
/// 邀请码必填(RUTHENIUM_V1 后续):开 → 密码/邮箱注册必须携带有效邀请码；
/// 第三方自动建号被拒(要求先用邀请码注册再绑定)。缺省 false = 邀请可选。
pub const KEY_INVITE_REQUIRED: &str = "invite_required";

/// 身份域布尔键全集(1009/1010/1016 迁移播种值 = 本表第二列;对账测试逐键核)。
pub const IDENTITY_BOOL_KEYS: [&str; 15] = [
    KEY_REGISTRATION_ENABLED,
    KEY_LOGIN_PASSWORD_ENABLED,
    KEY_EMAIL_OTP_LOGIN_ENABLED,
    KEY_EMAIL_ENABLED,
    KEY_EMAIL_VERIFICATION_ENABLED,
    KEY_OAUTH_SIGNUP_ENABLED,
    KEY_OAUTH_UNBIND_ENABLED,
    KEY_PASSWORD_REQUIRE_UPPER,
    KEY_PASSWORD_REQUIRE_LOWER,
    KEY_PASSWORD_REQUIRE_DIGIT,
    KEY_PASSWORD_REQUIRE_SYMBOL,
    KEY_EMAIL_BLOCK_DISPOSABLE,
    KEY_EMAIL_REJECT_ALIASES,
    KEY_INVITE_ENABLED,
    KEY_INVITE_REQUIRED,
];

/// 布尔开关读取(OBSIDIAN D5:**无代码缺省位**,缺行/非法值即 Err):
/// 仅 `"true"`/`"false"` 合法(两端空白容忍)。
pub async fn bool_setting(pool: &SqlitePool, key: &'static str) -> Result<bool, ConfigError> {
    let raw = raw_setting(pool, key).await?;
    match raw.trim() {
        "true" => Ok(true),
        "false" => Ok(false),
        value => Err(ConfigError::Invalid {
            key,
            value: value.to_string(),
        }),
    }
}

/// 原始值读取:缺行 = `Missing`(不再返回空串让调用点自行判断)。
async fn raw_setting(pool: &SqlitePool, key: &'static str) -> Result<String, ConfigError> {
    match get(pool, key).await? {
        Some(v) => Ok(v),
        None => Err(ConfigError::Missing(key)),
    }
}

// ─── 品牌名(CRAFT_V1 D11;OBSIDIAN D5:预置行是唯一事实源)──────────────────

/// 品牌名键(展示层:WebUI 标题/登录页/侧栏 + 邮件主题/模板)
pub const KEY_BRAND_NAME: &str = "brand_name";
/// 品牌名**预置值**(1009 迁移播种值;管理员改后即终态)。
/// 不是读时回落值 —— 缺行一律 Err(见 [`brand_name`])。
pub const BRAND_NAME_SEED: &str = "Hermes Router";
/// 品牌名长度上限(trim 后字符数,含)
pub const BRAND_NAME_MAX_CHARS: usize = 32;

/// 品牌名校验(单测与端点校验共用单一来源):trim 后 1..=32 可见字符、
/// 禁控制字符(防响应头/邮件头注入面)。
pub fn is_valid_brand_name(name: &str) -> bool {
    let chars: Vec<char> = name.trim().chars().collect();
    !chars.is_empty()
        && chars.len() <= BRAND_NAME_MAX_CHARS
        && chars.iter().all(|c| !c.is_control())
}

/// 品牌名读取(OBSIDIAN D5):预置行直取;缺行 → `Missing`,空/超限/含控制
/// 字符 → `Invalid`。**零代码兜底**(旧 `BRAND_NAME_DEFAULT` 常量已删)。
pub async fn brand_name(pool: &SqlitePool) -> Result<String, ConfigError> {
    let raw = raw_setting(pool, KEY_BRAND_NAME).await?;
    let trimmed = raw.trim().to_string();
    if is_valid_brand_name(&trimmed) {
        Ok(trimmed)
    } else {
        Err(ConfigError::Invalid {
            key: KEY_BRAND_NAME,
            value: trimmed,
        })
    }
}

pub async fn registration_enabled(pool: &SqlitePool) -> Result<bool, ConfigError> {
    bool_setting(pool, KEY_REGISTRATION_ENABLED).await
}

/// 邀请机制总闸(RUTHENIUM_V1 D11;无代码缺省位,缺行即 Err 与全族同纪律)。
pub async fn invite_enabled(pool: &SqlitePool) -> Result<bool, ConfigError> {
    bool_setting(pool, KEY_INVITE_ENABLED).await
}

/// 邀请码必填开关(缺省 false;与总闸分离)。
pub async fn invite_required(pool: &SqlitePool) -> Result<bool, ConfigError> {
    bool_setting(pool, KEY_INVITE_REQUIRED).await
}

// ─── 品牌色(IRIDIUM_V1 D5,业主要求⑤「管理员可以自定义品牌色」)──────────────

/// 品牌色键 —— 前端把它写进 `--brand-in` 覆写位(暗档与文字配对由客户端派生,
/// 见 `webui/src/lib/color.ts`)。
pub const KEY_BRAND_COLOR: &str = "brand_color";
/// **空串 = 未设置**(用前端 CSS 里的出厂实测色 `#d34516`)。
/// 缺省不入库是刻意的:颜色的终态定义位在样式表,管理员覆写才是数据;
/// 若把出厂色也存进行,管理员改色后「恢复默认」就没有可回退的缺省值了。
pub const BRAND_COLOR_SEED: &str = "";

/// 品牌色校验(单测、PUT 端点与读路径共用单一来源):
/// 空串(未设置)或 `#RRGGBB` 六位十六进制。
/// 不收 3 位缩写、不收 `rgb()`/颜色名 ⇒ 前端 `color-mix`/亮度派生的输入形状恒定。
pub fn is_valid_brand_color(value: &str) -> bool {
    let v = value.trim();
    if v.is_empty() {
        return true;
    }
    let Some(hex) = v.strip_prefix('#') else {
        return false;
    };
    hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit())
}

/// 品牌色读取(与 [`brand_name`] 同纪律:缺行 `Missing`,非法 `Invalid`,**零代码兜底**)。
/// 返回已归一的小写值(或空串 = 未设置)。
pub async fn brand_color(pool: &SqlitePool) -> Result<String, ConfigError> {
    let raw = raw_setting(pool, KEY_BRAND_COLOR).await?;
    let normalized = raw.trim().to_lowercase();
    if is_valid_brand_color(&normalized) {
        Ok(normalized)
    } else {
        Err(ConfigError::Invalid {
            key: KEY_BRAND_COLOR,
            value: normalized,
        })
    }
}

pub async fn login_password_enabled(pool: &SqlitePool) -> Result<bool, ConfigError> {
    bool_setting(pool, KEY_LOGIN_PASSWORD_ENABLED).await
}

/// 邮箱验证码登录总闸(业主令②;缺省 false = 出厂不启用)。
pub async fn email_otp_login_enabled(pool: &SqlitePool) -> Result<bool, ConfigError> {
    bool_setting(pool, KEY_EMAIL_OTP_LOGIN_ENABLED).await
}

pub async fn email_enabled(pool: &SqlitePool) -> Result<bool, ConfigError> {
    bool_setting(pool, KEY_EMAIL_ENABLED).await
}

pub async fn email_verification_enabled(pool: &SqlitePool) -> Result<bool, ConfigError> {
    bool_setting(pool, KEY_EMAIL_VERIFICATION_ENABLED).await
}

/// OAuth 建号总闸(HARMONY_V1 D8;预置 true)
pub async fn oauth_signup_enabled(pool: &SqlitePool) -> Result<bool, ConfigError> {
    bool_setting(pool, KEY_OAUTH_SIGNUP_ENABLED).await
}

/// 第三方账号解绑总闸(OBSIDIAN_V2 要求⑩;预置 false = 默认关闭自助解绑)
pub async fn oauth_unbind_enabled(pool: &SqlitePool) -> Result<bool, ConfigError> {
    bool_setting(pool, KEY_OAUTH_UNBIND_ENABLED).await
}

// ─── APOGEE_V1 D4:鉴权管线共用的设置面(KV 原语;PLATINUM D8 起 = 平台键属主,
//     业务错误文案键与渲染迁网关 db::settings,Business 属主注册)──

/// 设置键原始值(KV 读取原语单源;网关 `db::settings` re-export 消费)。
/// 缺行 = `None` 是**语义**(如 `trusted_proxy_cidrs` 空集),调用方自行判定。
pub async fn get(pool: &SqlitePool, key: &str) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT value FROM system_settings WHERE key = ?")
        .bind(key)
        .fetch_optional(pool)
        .await
}

// ─── PLATINUM_V1 D8:**Platform 属主文案键**(auth 面节流;消费方 = iam,
//     平台呈现)──业务错误文案键(推理/兑换/并发族 12 键)已改判网关
//     `db::settings`(Business 属主);渲染机制原语单源 = shared::message_template,
//     渲染器随属主各自持有一枚薄封装(消费各自登记表)。

/// APOGEE_V1 D5(AP9):auth 面节流 429 文案({seconds} = Retry-After)。
pub const KEY_ERROR_AUTH_RATE_LIMIT: &str = "error_auth_rate_limit";
pub const ERROR_AUTH_RATE_LIMIT_DEFAULT: &str =
    "Rate limited on authentication attempts for this IP; retry after {seconds} seconds.";

/// 平台属主文案默认表(现仅 auth 节流一键;新增平台文案键入此表)。
pub const PLATFORM_MESSAGE_DEFAULTS: [(&str, &str); 1] =
    [(KEY_ERROR_AUTH_RATE_LIMIT, ERROR_AUTH_RATE_LIMIT_DEFAULT)];

/// 平台属主文案默认查表(未登记键 = None)。
pub fn error_message_default(key: &str) -> Option<&'static str> {
    PLATFORM_MESSAGE_DEFAULTS
        .into_iter()
        .find(|(k, _)| *k == key)
        .map(|(_, v)| v)
}

/// 平台属主文案渲染(ORION D14 机制;fail-open 唯一登记豁免语义不变:
/// 缺行/空白/DB 故障回落默认表 —— 设置面故障不得掩盖原始错误)。
pub async fn rendered_error_message(
    pool: &SqlitePool,
    key: &'static str,
    vars: &[(&str, String)],
) -> String {
    let default = error_message_default(key).unwrap_or_else(|| {
        tracing::error!(key, "error message key has no registered default");
        ""
    });
    let raw = get(pool, key).await.ok().flatten();
    let template = raw
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(default);
    let owned: Vec<(&str, &str)> = vars.iter().map(|(k, v)| (*k, v.as_str())).collect();
    hermes_core_primitives::message_template::render_message_template(template, &owned)
}

/// APOGEE_V1 D5(D-3):受信代理 CIDR 设置键(逗号/换行分隔;运行时唯一事实源,
/// 预置 = 空串(不信任任何代理,fail-closed 防伪造);env/CLI 仅在行缺失**或为
/// 空**时作为首启动预设写入,见 `AppState::reconcile_trusted_proxies`)。
/// 写路径校验 + 热重建归网关(hub 持位);本组件仅承载 KV 原语语义(零解析,
/// 解析核单源 `shared::net`)。
pub const KEY_TRUSTED_PROXY_CIDRS: &str = "trusted_proxy_cidrs";
/// 预置值 = 空集(不信任任何代理)。
pub const TRUSTED_PROXY_CIDRS_SEED: &str = "";

/// 分隔归一(逗号/换行/空白 → 条目;读侧宽容,写侧严格校验同源函数)。
pub fn split_cidr_list(raw: &str) -> Vec<String> {
    raw.split([',', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

// ─── auth 面节流(HARMONY_V1 D9)─────────────────────────────────────────────

/// auth 面 per-IP 节流阈值键:每分钟请求数(0 = 不限;预置 30)。
/// 作用面 = /auth/login|register|password/*|oauth/*(呈现层 ensure_auth_rate)。
pub const KEY_AUTH_RATE_LIMIT_RPM: &str = "auth_rate_limit_rpm";
pub const AUTH_RATE_LIMIT_RPM_DEFAULT: i64 = 30;

/// auth 面节流阈值(预置行直取;缺行/越界 = Err)。
pub async fn auth_rate_limit_rpm(pool: &SqlitePool) -> Result<i64, ConfigError> {
    numeric_setting(pool, &AUTH_RATE_LIMIT_RPM_BOUND).await
}

// ─── 账户级登录防爆破(TUNGSTEN_V1 D3)──────────────────────────────────────

/// 触发阈值:同「用户名哈希 × IP 哈希」的连续失败次数(达到后进入延迟窗;
/// 0 = 管理员关闭;预置 5)。
pub const KEY_LOGIN_THROTTLE_MAX_FAILS: &str = "login_throttle_max_fails";
pub const LOGIN_THROTTLE_MAX_FAILS_DEFAULT: i64 = 5;

/// 延迟窗上限秒数(指数步长 `15 × 2^(fails - max_fails)` 的封顶;预置 600)。
pub const KEY_LOGIN_THROTTLE_MAX_DELAY_SECS: &str = "login_throttle_max_delay_secs";
pub const LOGIN_THROTTLE_MAX_DELAY_DEFAULT: i64 = 600;

pub const LOGIN_THROTTLE_MAX_FAILS_BOUND: NumericBound = NumericBound {
    key: KEY_LOGIN_THROTTLE_MAX_FAILS,
    min: 0,
    max: 100,
    seed: LOGIN_THROTTLE_MAX_FAILS_DEFAULT,
};

pub const LOGIN_THROTTLE_MAX_DELAY_BOUND: NumericBound = NumericBound {
    key: KEY_LOGIN_THROTTLE_MAX_DELAY_SECS,
    min: 0,
    max: 3_600,
    seed: LOGIN_THROTTLE_MAX_DELAY_DEFAULT,
};

/// 渐进延迟的**步长基数**秒数(SILICON_V1 D7:旧形态是 `session_guard.rs` 里的
/// 裸常量 `THROTTLE_BASE_DELAY_SECS = 15`,属 V272「零隐性功能」打击面 ——
/// 它决定对外行为却不可见不可改)。0 = 关闭该闸(与 `max_fails = 0` 同径);
/// 预置 15(阶梯 `base × 2^(fails - max_fails)`,封顶 `max_delay`)。
pub const KEY_LOGIN_THROTTLE_BASE_DELAY_SECS: &str = "login_throttle_base_delay_secs";
pub const LOGIN_THROTTLE_BASE_DELAY_DEFAULT: i64 = 15;

pub const LOGIN_THROTTLE_BASE_DELAY_BOUND: NumericBound = NumericBound {
    key: KEY_LOGIN_THROTTLE_BASE_DELAY_SECS,
    min: 0,
    max: 600,
    seed: LOGIN_THROTTLE_BASE_DELAY_DEFAULT,
};

/// 防爆破触发阈值(预置行直取;缺行/越界 = Err)。
pub async fn login_throttle_max_fails(pool: &SqlitePool) -> Result<i64, ConfigError> {
    numeric_setting(pool, &LOGIN_THROTTLE_MAX_FAILS_BOUND).await
}

/// 防爆破延迟窗上限(预置行直取;缺行/越界 = Err)。
pub async fn login_throttle_max_delay_secs(pool: &SqlitePool) -> Result<i64, ConfigError> {
    numeric_setting(pool, &LOGIN_THROTTLE_MAX_DELAY_BOUND).await
}

/// 渐进延迟步长基数(SILICON_V1 D7 第三键;预置行直取,缺行/越界 = Err)。
pub async fn login_throttle_base_delay_secs(pool: &SqlitePool) -> Result<i64, ConfigError> {
    numeric_setting(pool, &LOGIN_THROTTLE_BASE_DELAY_BOUND).await
}

// ─── JWT 会话 TTL(APOGEE_V1 D4.3;要求⑥:登出时效 = 管理员可控变量)─────────
// env 通道物理退役(AP11 禁回潮);签发路径逐请求读取,改后新签发即生效
// (存量 access 凭 TTL 自然滚动,即时性由 `ver` 比对兑现 —— 鉴权关节)。

/// access token 有效期秒数(60..=86400;预置 900)
pub const KEY_JWT_ACCESS_TTL_SECS: &str = "jwt_access_ttl_secs";
pub const JWT_ACCESS_TTL_DEFAULT: i64 = 900;
/// refresh token 有效期秒数(3600..=2592000;预置 604800 = 7d)
pub const KEY_JWT_REFRESH_TTL_SECS: &str = "jwt_refresh_ttl_secs";
pub const JWT_REFRESH_TTL_DEFAULT: i64 = 604_800;

/// JWT TTL 键全集(GET/PUT 登记消费;AP12 四端对等)。
pub const JWT_TTL_KEYS: [&str; 2] = [KEY_JWT_ACCESS_TTL_SECS, KEY_JWT_REFRESH_TTL_SECS];

pub async fn jwt_access_ttl_secs(pool: &SqlitePool) -> Result<i64, ConfigError> {
    numeric_setting(pool, &JWT_ACCESS_TTL_BOUND).await
}

pub async fn jwt_refresh_ttl_secs(pool: &SqlitePool) -> Result<i64, ConfigError> {
    numeric_setting(pool, &JWT_REFRESH_TTL_BOUND).await
}

// ─── 身份策略键(GRANITE_V1 D12):用户名/密码策略管理台可配 ─────────────────

/// 用户名策略键族(预置口径 = 4..=7 仅英数,用户拍板)
pub const KEY_USERNAME_MIN_LENGTH: &str = "username_min_length";
pub const KEY_USERNAME_MAX_LENGTH: &str = "username_max_length";
pub const KEY_USERNAME_CHARSET: &str = "username_charset";
/// 密码策略键族(预置口径 = ≥8 必含大小写+数字)
pub const KEY_PASSWORD_MIN_LENGTH: &str = "password_min_length";
pub const KEY_PASSWORD_MAX_LENGTH: &str = "password_max_length";
pub const KEY_PASSWORD_REQUIRE_UPPER: &str = "password_require_upper";
pub const KEY_PASSWORD_REQUIRE_LOWER: &str = "password_require_lower";
pub const KEY_PASSWORD_REQUIRE_DIGIT: &str = "password_require_digit";
pub const KEY_PASSWORD_REQUIRE_SYMBOL: &str = "password_require_symbol";

/// 字符串枚举键读取(如 `username_charset`/`email_domain_policy`):
/// 缺行/非法值 = Err,由调用侧据 [`ConfigError`] 出 500。
async fn enum_setting(pool: &SqlitePool, key: &'static str) -> Result<String, ConfigError> {
    Ok(raw_setting(pool, key).await?.trim().to_string())
}

/// 身份策略读取(预置三行直取;charset 非法 → `Invalid`;
/// `max < min` 属库内自相矛盾 → `Invalid`,不静默钳制)。
pub async fn username_policy(
    pool: &SqlitePool,
) -> Result<crate::validation::UsernamePolicy, ConfigError> {
    let min = numeric_setting(pool, &USERNAME_MIN_LENGTH_BOUND).await? as usize;
    let max = numeric_setting(pool, &USERNAME_MAX_LENGTH_BOUND).await? as usize;
    let raw_charset = enum_setting(pool, KEY_USERNAME_CHARSET).await?;
    let charset = crate::validation::UsernameCharset::parse(&raw_charset).ok_or_else(|| {
        ConfigError::Invalid {
            key: KEY_USERNAME_CHARSET,
            value: raw_charset.clone(),
        }
    })?;
    if max < min {
        return Err(ConfigError::Invalid {
            key: KEY_USERNAME_MAX_LENGTH,
            value: max.to_string(),
        });
    }
    Ok(crate::validation::UsernamePolicy { min, max, charset })
}

/// 密码策略读取(预置六行直取;越界/非法 = Err,不静默钳制)。
pub async fn password_policy(
    pool: &SqlitePool,
) -> Result<crate::validation::PasswordPolicy, ConfigError> {
    let min = numeric_setting(pool, &PASSWORD_MIN_LENGTH_BOUND).await? as usize;
    let max = numeric_setting(pool, &PASSWORD_MAX_LENGTH_BOUND).await? as usize;
    if max < min {
        return Err(ConfigError::Invalid {
            key: KEY_PASSWORD_MAX_LENGTH,
            value: max.to_string(),
        });
    }
    Ok(crate::validation::PasswordPolicy {
        min,
        max,
        require_upper: bool_setting(pool, KEY_PASSWORD_REQUIRE_UPPER).await?,
        require_lower: bool_setting(pool, KEY_PASSWORD_REQUIRE_LOWER).await?,
        require_digit: bool_setting(pool, KEY_PASSWORD_REQUIRE_DIGIT).await?,
        require_symbol: bool_setting(pool, KEY_PASSWORD_REQUIRE_SYMBOL).await?,
    })
}

/// 身份策略键全集(PUT settings 校验消费;GRANITE_V1 D4 注册表形态)。
pub const IDENTITY_POLICY_KEYS: [&str; 9] = [
    KEY_USERNAME_MIN_LENGTH,
    KEY_USERNAME_MAX_LENGTH,
    KEY_USERNAME_CHARSET,
    KEY_PASSWORD_MIN_LENGTH,
    KEY_PASSWORD_MAX_LENGTH,
    KEY_PASSWORD_REQUIRE_UPPER,
    KEY_PASSWORD_REQUIRE_LOWER,
    KEY_PASSWORD_REQUIRE_DIGIT,
    KEY_PASSWORD_REQUIRE_SYMBOL,
];

// ─── 验证码策略(ZENITH_V1 D5):OTP 长度/有效期/重发限频全量 settings 化 ────
// 编译期常量已降格为「迁移播种值」;发码/校验路径逐请求读取
// (与 rate_limit 同款「设置每请求查库」纪律),管理台改后即时生效。

/// OTP 位数(数字;4..=10)
pub const KEY_VERIFICATION_CODE_LENGTH: &str = "verification_code_length";
/// 验证码有效期秒数(60..=86400)
pub const KEY_VERIFICATION_CODE_TTL_SECS: &str = "verification_code_ttl_secs";
/// 同用户同用途两次发码最小间隔秒数(10..=3600)
pub const KEY_VERIFICATION_RESEND_INTERVAL_SECS: &str = "verification_resend_interval_secs";
/// 同用户同用途每日发码上限(1..=100)
pub const KEY_VERIFICATION_DAILY_LIMIT: &str = "verification_daily_limit";
/// 错误码尝试作废阈值(3..=10)
pub const KEY_VERIFICATION_MAX_ATTEMPTS: &str = "verification_max_attempts";

/// 验证码策略快照(签发/消费路径共享;任一预置行缺失/非法 = Err)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VerificationPolicy {
    pub code_length: usize,
    pub ttl_secs: i64,
    pub resend_interval_secs: i64,
    pub daily_limit: i64,
    pub max_attempts: i64,
}

impl VerificationPolicy {
    /// 预置值(PORTAL_V3 D2 行业惯例口径)= 1009 迁移播种值镜像。
    /// OBSIDIAN D5 起**不再**是读时回落值。
    pub const SEED: Self = Self {
        code_length: 6,
        ttl_secs: 600,
        resend_interval_secs: 60,
        daily_limit: 10,
        max_attempts: 5,
    };

    /// 兼容读法(历史命名 `DEFAULT` 保留给播种值语义;新代码请用 [`Self::SEED`])。
    pub const DEFAULT: Self = Self::SEED;

    /// 域校验(PUT settings 与域边界单源 = 登记表;Err 由呈现层映射 400
    /// `invalid_verification_setting`)。
    pub fn check_bounds(
        code_length: usize,
        ttl_secs: i64,
        resend_interval_secs: i64,
        daily_limit: i64,
        max_attempts: i64,
    ) -> Result<(), &'static str> {
        for (bound, value) in [
            (&VERIFICATION_CODE_LENGTH_BOUND, code_length as i64),
            (&VERIFICATION_CODE_TTL_BOUND, ttl_secs),
            (&VERIFICATION_RESEND_INTERVAL_BOUND, resend_interval_secs),
            (&VERIFICATION_DAILY_LIMIT_BOUND, daily_limit),
            (&VERIFICATION_MAX_ATTEMPTS_BOUND, max_attempts),
        ] {
            if !bound.accepts(value) {
                return Err("verification policy value out of registered range");
            }
        }
        Ok(())
    }
}

/// 验证码策略键全集(PUT settings 校验消费)。
pub const VERIFICATION_POLICY_KEYS: [&str; 5] = [
    KEY_VERIFICATION_CODE_LENGTH,
    KEY_VERIFICATION_CODE_TTL_SECS,
    KEY_VERIFICATION_RESEND_INTERVAL_SECS,
    KEY_VERIFICATION_DAILY_LIMIT,
    KEY_VERIFICATION_MAX_ATTEMPTS,
];

/// 验证码策略读取(五枚预置行直取;缺行/非法/越界 = Err)。
pub async fn verification_policy(pool: &SqlitePool) -> Result<VerificationPolicy, ConfigError> {
    Ok(VerificationPolicy {
        code_length: numeric_setting(pool, &VERIFICATION_CODE_LENGTH_BOUND).await? as usize,
        ttl_secs: numeric_setting(pool, &VERIFICATION_CODE_TTL_BOUND).await?,
        resend_interval_secs: numeric_setting(pool, &VERIFICATION_RESEND_INTERVAL_BOUND).await?,
        daily_limit: numeric_setting(pool, &VERIFICATION_DAILY_LIMIT_BOUND).await?,
        max_attempts: numeric_setting(pool, &VERIFICATION_MAX_ATTEMPTS_BOUND).await?,
    })
}

// ─── PLUMBUM_V1 D4(第七十一次业主令⑫ / 审计 PB-64):读侧降级读 ────────────────
//
// 病灶:严格读(fail-closed)被**读出面**复用 —— 一个设置域的库内自相矛盾
// (`username_max_length < username_min_length`)会让 `/public/config`(匿名面!)
// 与 `GET /admin/settings` 同时 500 ⇒ 前端壳起不来、管理端也改不回去 = 业主所见
// 「大量功能不可用,提示内部服务器错误」。
//
// 纪律边界(**不违反 OBSIDIAN D5「不静默钳制」**):
//  ① **执行路径**(注册/登录/发码/改名)仍走严格读 ⇒ 故障期间这些动作照旧
//     fail-closed(可读稳定码),不拿默认值放行;
//  ② 只有**读出面**(`/public/config`、`GET /admin/settings`)降级,且降级
//     **必然可见**:每次降级 `tracing::error!` 留痕 + 调用方把键名写进出参的
//     `settings_degraded` 列表(前端横幅 / 管理端可读),修复动作 = PUT 写回一致值;
//  ③ 降级值 = 播种值(与迁移播种同源),不是「随手兜底」。
/// 身份策略读出面降级读 → `(策略, 降级键)`。
pub async fn username_policy_readout(
    pool: &SqlitePool,
) -> (crate::validation::UsernamePolicy, Option<&'static str>) {
    match username_policy(pool).await {
        Ok(p) => (p, None),
        Err(e) => {
            tracing::error!(error = %e, key = KEY_USERNAME_MAX_LENGTH, "identity policy unreadable; read-out degrades to seed");
            (
                crate::validation::USERNAME_POLICY_DEFAULT,
                Some(KEY_USERNAME_MAX_LENGTH),
            )
        }
    }
}

/// 密码策略读出面降级读 → `(策略, 降级键)`。
pub async fn password_policy_readout(
    pool: &SqlitePool,
) -> (crate::validation::PasswordPolicy, Option<&'static str>) {
    match password_policy(pool).await {
        Ok(p) => (p, None),
        Err(e) => {
            tracing::error!(error = %e, key = KEY_PASSWORD_MAX_LENGTH, "password policy unreadable; read-out degrades to seed");
            (
                crate::validation::PASSWORD_POLICY_DEFAULT,
                Some(KEY_PASSWORD_MAX_LENGTH),
            )
        }
    }
}

/// 验证码策略读出面降级读 → `(策略, 降级键)`。
pub async fn verification_policy_readout(
    pool: &SqlitePool,
) -> (VerificationPolicy, Option<&'static str>) {
    match verification_policy(pool).await {
        Ok(p) => (p, None),
        Err(e) => {
            tracing::error!(error = %e, "verification policy unreadable; read-out degrades to seed");
            (VerificationPolicy::SEED, Some(KEY_VERIFICATION_CODE_LENGTH))
        }
    }
}

/// 设置域**自洽巡检**(启动期调用,只读):返回不自洽的键名清单(空 = 健康)。
///
/// 只报告不修复 —— 「配置故障必须可见」(OBSIDIAN D5):启动日志 `error!` 指名到键,
/// 由管理员经 `PUT /admin/settings` 写回一致值(写侧合并校验在 D4 同批落地,
/// 保证**不可能再写坏**,故本巡检只会命中存量/人工改库)。
pub async fn integrity_issues(pool: &SqlitePool) -> Vec<&'static str> {
    let mut issues = Vec::new();
    if let Err(e) = username_policy(pool).await {
        tracing::error!(error = %e, "settings integrity: username policy inconsistent");
        issues.push(KEY_USERNAME_MAX_LENGTH);
    }
    if let Err(e) = password_policy(pool).await {
        tracing::error!(error = %e, "settings integrity: password policy inconsistent");
        issues.push(KEY_PASSWORD_MAX_LENGTH);
    }
    if let Err(e) = verification_policy(pool).await {
        tracing::error!(error = %e, "settings integrity: verification policy inconsistent");
        issues.push(KEY_VERIFICATION_CODE_LENGTH);
    }
    issues
}

// ─── OAuth state cookie TTL(ZENITH_V1 D5):原 iam 硬编码 600s 收口 ──────────

pub const KEY_OAUTH_STATE_TTL_SECS: &str = "oauth_state_ttl_secs";

pub async fn oauth_state_ttl_secs(pool: &SqlitePool) -> Result<i64, ConfigError> {
    numeric_setting(pool, &OAUTH_STATE_TTL_BOUND).await
}

// ─── FORGE_V1 D10:OAuth 账号年龄策略键 ───────────────────────────────────────
// RHODIUM_V1 D11(业主要求⑪)整体退役:账号年龄/邮箱资格等门槛改按**每个平台**
// 配置,唯一载体 = `oauth_providers.config` 保留键(解释器单源
// `hermes_router_oauth::parse_gate_config`);本模块不再持有全局两键
// (数据行由 account 迁移 1012 清账,V8 孤儿键纪律)。

// ─── HORIZON_V1 D5:数值设置键合法域单源登记(NM-35)──────────────────────────
// 三处消费共用本表,杜绝「后端改预置 → 前端文案成谎言」:
// ① reader 域校验(`numeric_setting`:越界即 Err,OBSIDIAN D5 起不再静默钳制)
// ② PUT 域校验(`NumericBound::accepts`)
// ③ `GET /admin/settings` 的 `bounds` 快照下发(管理台文案插服务端 `{min}`/
// `{max}`/`{default}`,不再以 i18n 散文复述)。

/// 数值设置键的合法域与**预置值**。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NumericBound {
    pub key: &'static str,
    pub min: i64,
    pub max: i64,
    /// 本值是**迁移播种值**(1009/038),不再是读时回落值 —— 缺行/越界一律
    /// [`ConfigError`](OBSIDIAN_V1 D5)。
    pub seed: i64,
}

impl NumericBound {
    /// PUT 域校验判据(闭区间)。
    pub fn accepts(&self, v: i64) -> bool {
        (self.min..=self.max).contains(&v)
    }
}

pub const AUTH_RATE_LIMIT_RPM_BOUND: NumericBound = NumericBound {
    key: KEY_AUTH_RATE_LIMIT_RPM,
    min: 0,
    max: 10_000,
    seed: AUTH_RATE_LIMIT_RPM_DEFAULT,
};
pub const JWT_ACCESS_TTL_BOUND: NumericBound = NumericBound {
    key: KEY_JWT_ACCESS_TTL_SECS,
    min: 60,
    max: hermes_core_primitives::time::DAY_SECS,
    seed: JWT_ACCESS_TTL_DEFAULT,
};
pub const JWT_REFRESH_TTL_BOUND: NumericBound = NumericBound {
    key: KEY_JWT_REFRESH_TTL_SECS,
    min: 3_600,
    max: 2_592_000,
    seed: JWT_REFRESH_TTL_DEFAULT,
};
pub const USERNAME_MIN_LENGTH_BOUND: NumericBound = NumericBound {
    key: KEY_USERNAME_MIN_LENGTH,
    min: 1,
    max: 32,
    seed: crate::validation::USERNAME_POLICY_DEFAULT.min as i64,
};
pub const USERNAME_MAX_LENGTH_BOUND: NumericBound = NumericBound {
    key: KEY_USERNAME_MAX_LENGTH,
    min: 1,
    max: 64,
    seed: crate::validation::USERNAME_POLICY_DEFAULT.max as i64,
};
pub const PASSWORD_MIN_LENGTH_BOUND: NumericBound = NumericBound {
    key: KEY_PASSWORD_MIN_LENGTH,
    min: 6,
    max: 128,
    seed: crate::validation::PASSWORD_POLICY_DEFAULT.min as i64,
};
pub const PASSWORD_MAX_LENGTH_BOUND: NumericBound = NumericBound {
    key: KEY_PASSWORD_MAX_LENGTH,
    min: 6,
    max: 256,
    seed: crate::validation::PASSWORD_POLICY_DEFAULT.max as i64,
};
pub const VERIFICATION_CODE_LENGTH_BOUND: NumericBound = NumericBound {
    key: KEY_VERIFICATION_CODE_LENGTH,
    min: 4,
    max: 10,
    seed: VerificationPolicy::SEED.code_length as i64,
};
pub const VERIFICATION_CODE_TTL_BOUND: NumericBound = NumericBound {
    key: KEY_VERIFICATION_CODE_TTL_SECS,
    min: 60,
    max: hermes_core_primitives::time::DAY_SECS,
    seed: VerificationPolicy::SEED.ttl_secs,
};
pub const VERIFICATION_RESEND_INTERVAL_BOUND: NumericBound = NumericBound {
    key: KEY_VERIFICATION_RESEND_INTERVAL_SECS,
    min: 10,
    max: 3_600,
    seed: VerificationPolicy::SEED.resend_interval_secs,
};
pub const VERIFICATION_DAILY_LIMIT_BOUND: NumericBound = NumericBound {
    key: KEY_VERIFICATION_DAILY_LIMIT,
    min: 1,
    max: 100,
    seed: VerificationPolicy::SEED.daily_limit,
};
pub const VERIFICATION_MAX_ATTEMPTS_BOUND: NumericBound = NumericBound {
    key: KEY_VERIFICATION_MAX_ATTEMPTS,
    min: 3,
    max: 10,
    seed: VerificationPolicy::SEED.max_attempts,
};
pub const OAUTH_STATE_TTL_BOUND: NumericBound = NumericBound {
    key: KEY_OAUTH_STATE_TTL_SECS,
    min: 120,
    max: 1_800,
    seed: 600,
};

/// 身份域数值键登记全集(`GET /admin/settings` bounds 快照消费)。
pub const NUMERIC_BOUNDS: [&NumericBound; 16] = [
    &AUTH_RATE_LIMIT_RPM_BOUND,
    &LOGIN_THROTTLE_MAX_FAILS_BOUND,
    &LOGIN_THROTTLE_MAX_DELAY_BOUND,
    &LOGIN_THROTTLE_BASE_DELAY_BOUND,
    &JWT_ACCESS_TTL_BOUND,
    &JWT_REFRESH_TTL_BOUND,
    &USERNAME_MIN_LENGTH_BOUND,
    &USERNAME_MAX_LENGTH_BOUND,
    &PASSWORD_MIN_LENGTH_BOUND,
    &PASSWORD_MAX_LENGTH_BOUND,
    &VERIFICATION_CODE_LENGTH_BOUND,
    &VERIFICATION_CODE_TTL_BOUND,
    &VERIFICATION_RESEND_INTERVAL_BOUND,
    &VERIFICATION_DAILY_LIMIT_BOUND,
    &VERIFICATION_MAX_ATTEMPTS_BOUND,
    &OAUTH_STATE_TTL_BOUND,
];

/// 按键查登记(未登记键 = None;PUT 校验侧据此拒绝「无域键伪装可校验」)。
pub fn bound_for(key: &str) -> Option<&'static NumericBound> {
    NUMERIC_BOUNDS.into_iter().find(|b| b.key == key)
}

/// 身份域**非数值**键的出厂预置值(布尔开关 + 字符串/枚举 + 品牌 + 受信代理)。
///
/// 数值键的出厂值不在此重复 —— 由 [`NUMERIC_BOUNDS`] 的 `seed` 单源派生,
/// 错误文案由 [`ERROR_MESSAGE_DEFAULTS`] 单源派生(OBSIDIAN_V1 D5 零兜底纪律:
/// 这些值是**播种值**,不是读取回落值)。
pub const PRESET_NON_NUMERIC_ROWS: [(&str, &str); 23] = [
    (KEY_BRAND_NAME, BRAND_NAME_SEED),
    (KEY_BRAND_COLOR, BRAND_COLOR_SEED),
    (KEY_TRUSTED_PROXY_CIDRS, TRUSTED_PROXY_CIDRS_SEED),
    (KEY_REGISTRATION_ENABLED, "true"),
    (KEY_LOGIN_PASSWORD_ENABLED, "true"),
    (KEY_EMAIL_OTP_LOGIN_ENABLED, "false"),
    (KEY_EMAIL_ENABLED, "true"),
    (KEY_EMAIL_VERIFICATION_ENABLED, "false"),
    (KEY_OAUTH_SIGNUP_ENABLED, "true"),
    (KEY_OAUTH_UNBIND_ENABLED, "false"),
    (KEY_PASSWORD_REQUIRE_UPPER, "true"),
    (KEY_PASSWORD_REQUIRE_LOWER, "true"),
    (KEY_PASSWORD_REQUIRE_DIGIT, "true"),
    (KEY_PASSWORD_REQUIRE_SYMBOL, "false"),
    (KEY_USERNAME_CHARSET, "alnum"),
    (KEY_EMAIL_DOMAIN_POLICY, "off"),
    (KEY_EMAIL_DOMAIN_WHITELIST, ""),
    (KEY_EMAIL_DOMAIN_BLACKLIST, ""),
    (KEY_EMAIL_BLOCK_DISPOSABLE, "true"),
    (KEY_EMAIL_REJECT_ALIASES, "false"),
    // RUTHENIUM_V1 D11:邀请机制总闸(1016 播种;出厂不启用)
    (KEY_INVITE_ENABLED, "false"),
    // 邀请码必填(与总闸分离;出厂停用)
    (KEY_INVITE_REQUIRED, "false"),
    // PLATINUM_V1 D8:平台属主文案键(auth 节流)预置行
    (KEY_ERROR_AUTH_RATE_LIMIT, ERROR_AUTH_RATE_LIMIT_DEFAULT),
];

/// 身份域(平台键属主)全量出厂预置行 = 迁移 1000/1007/1009/1010 应落库的
/// 同一集合(PLATINUM_V1 D8:业务错误文案键属主改判网关,不再入本表)。
///
/// 用途 = 测试夹具播种与对账(`rust/interface/api/tests/settings_seed_parity.rs`
/// 逐键核「库值 == 本表」)。登记式而非各夹具自抄:身份读取已撤代码兜底,
/// 任何一份手写副本漂移都会把「缺预置行」伪装成业务 500(iam `portal_v3` 曾因此
/// 15 例全红 —— 副本失同步的根因即在此)。
pub fn preset_rows() -> Vec<(&'static str, String)> {
    let mut rows: Vec<(&'static str, String)> = NUMERIC_BOUNDS
        .into_iter()
        .map(|b| (b.key, b.seed.to_string()))
        .collect();
    rows.extend(
        PRESET_NON_NUMERIC_ROWS
            .into_iter()
            .map(|(k, v)| (k, v.to_string())),
    );
    rows
}

/// 登记式读取(域取自登记表;**缺行 = Missing、解析失败或越界 = Invalid**)。
pub async fn numeric_setting(
    pool: &SqlitePool,
    bound: &'static NumericBound,
) -> Result<i64, ConfigError> {
    bounded_int_setting(pool, bound.key, bound.min, bound.max).await
}

/// 整数键直取(闭区间域校验;OBSIDIAN D5:无 default 形参,越界不钳制)。
async fn bounded_int_setting(
    pool: &SqlitePool,
    key: &'static str,
    min: i64,
    max: i64,
) -> Result<i64, ConfigError> {
    let raw = raw_setting(pool, key).await?;
    let trimmed = raw.trim();
    let parsed: i64 = trimmed.parse().map_err(|_| ConfigError::Invalid {
        key,
        value: trimmed.to_string(),
    })?;
    if (min..=max).contains(&parsed) {
        Ok(parsed)
    } else {
        Err(ConfigError::Invalid {
            key,
            value: trimmed.to_string(),
        })
    }
}

// ─── 邮箱准入策略键(MERIDIAN_V1 D8):策略档位 + 白/黑名单 + 两开关 ──────────

/// 域名策略档位键:off|whitelist|blacklist(预置 off;非法值 = Err)
pub const KEY_EMAIL_DOMAIN_POLICY: &str = "email_domain_policy";
/// 域名白名单键(逗号/换行分隔;读取时小写归一去重;预置 = 空串)
pub const KEY_EMAIL_DOMAIN_WHITELIST: &str = "email_domain_whitelist";
/// 域名黑名单键(同上;预置 = 空串)
pub const KEY_EMAIL_DOMAIN_BLACKLIST: &str = "email_domain_blacklist";
/// 一次性域名拦截开关(mailchecker 数据源;预置 true)
pub const KEY_EMAIL_BLOCK_DISPOSABLE: &str = "email_block_disposable";
/// `+` 别名拒绝开关(预置 false;拍板形态 = 拒绝式)
pub const KEY_EMAIL_REJECT_ALIASES: &str = "email_reject_aliases";

/// 邮箱准入域键全集(1009 播种 + 对账消费)。
pub const EMAIL_POLICY_KEYS: [&str; 5] = [
    KEY_EMAIL_DOMAIN_POLICY,
    KEY_EMAIL_DOMAIN_WHITELIST,
    KEY_EMAIL_DOMAIN_BLACKLIST,
    KEY_EMAIL_BLOCK_DISPOSABLE,
    KEY_EMAIL_REJECT_ALIASES,
];

/// 策略档位原始值(PUT 回显与 [`crate::email_policy`] 装配共用)。
pub async fn email_domain_policy_value(pool: &SqlitePool) -> Result<String, ConfigError> {
    enum_setting(pool, KEY_EMAIL_DOMAIN_POLICY).await
}

/// 域名列表解析(逗号/分号/换行/空白分隔 → trim → 小写归一 → 去重去空)。
/// 预置空串 = 空列表(合法的「未配置」态,非缺省回落)。
pub async fn email_domain_list(
    pool: &SqlitePool,
    key: &'static str,
) -> Result<Vec<String>, ConfigError> {
    let raw = raw_setting(pool, key).await?;
    let mut out: Vec<String> = Vec::new();
    for item in raw.split([',', ';', '\n', '\r', ' ', '\t']) {
        let d = item.trim().to_lowercase();
        if !d.is_empty() && !out.contains(&d) {
            out.push(d);
        }
    }
    Ok(out)
}

pub async fn email_block_disposable(pool: &SqlitePool) -> Result<bool, ConfigError> {
    bool_setting(pool, KEY_EMAIL_BLOCK_DISPOSABLE).await
}

pub async fn email_reject_aliases(pool: &SqlitePool) -> Result<bool, ConfigError> {
    bool_setting(pool, KEY_EMAIL_REJECT_ALIASES).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::SqlitePool;

    /// 建「已按预置行播种」的测试库:先建表(与宿主终态同型 updated_at INTEGER)
    /// 再按 [`preset_rows`] 逐键播种 —— 与本模块的登记面同源(零手写副本)。
    async fn seeded_pool() -> (SqlitePool, tempfile::TempDir) {
        let (pool, dir) = empty_pool().await;
        for (key, value) in preset_rows() {
            set(&pool, key, &value).await;
        }
        (pool, dir)
    }

    async fn empty_pool() -> (SqlitePool, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let pool =
            sqlx::SqlitePool::connect(&format!("sqlite://{}/t.db?mode=rwc", dir.path().display()))
                .await
                .unwrap();
        sqlx::query("CREATE TABLE IF NOT EXISTS system_settings (key TEXT PRIMARY KEY, value TEXT NOT NULL, updated_at INTEGER NOT NULL)")
            .execute(&pool)
            .await
            .unwrap();
        (pool, dir)
    }

    async fn set(pool: &SqlitePool, key: &str, value: &str) {
        sqlx::query("INSERT INTO system_settings(key,value,updated_at) VALUES (?,?,1) ON CONFLICT(key) DO UPDATE SET value=excluded.value")
            .bind(key)
            .bind(value)
            .execute(pool)
            .await
            .unwrap();
    }

    async fn unset(pool: &SqlitePool, key: &str) {
        sqlx::query("DELETE FROM system_settings WHERE key=?")
            .bind(key)
            .execute(pool)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn verification_policy_seeded_values_and_bounds() {
        let (pool, _dir) = seeded_pool().await;
        // 预置行 → 播种值
        assert_eq!(
            verification_policy(&pool).await.unwrap(),
            VerificationPolicy::SEED
        );
        // 合法写入按写入返回
        for (k, v) in [
            (KEY_VERIFICATION_CODE_LENGTH, "8"),
            (KEY_VERIFICATION_CODE_TTL_SECS, "300"),
            (KEY_VERIFICATION_RESEND_INTERVAL_SECS, "30"),
            (KEY_VERIFICATION_DAILY_LIMIT, "20"),
            (KEY_VERIFICATION_MAX_ATTEMPTS, "7"),
        ] {
            set(&pool, k, v).await;
        }
        let p = verification_policy(&pool).await.unwrap();
        assert_eq!(p.code_length, 8);
        assert_eq!(p.ttl_secs, 300);
        assert_eq!(p.resend_interval_secs, 30);
        assert_eq!(p.daily_limit, 20);
        assert_eq!(p.max_attempts, 7);
        // OBSIDIAN D5:损坏/越界值 = Err(不再静默钳制回缺省)
        set(&pool, KEY_VERIFICATION_CODE_TTL_SECS, "bogus").await;
        assert!(matches!(
            verification_policy(&pool).await,
            Err(ConfigError::Invalid { key, .. }) if key == KEY_VERIFICATION_CODE_TTL_SECS
        ));
        set(&pool, KEY_VERIFICATION_CODE_TTL_SECS, "600").await;
        set(&pool, KEY_VERIFICATION_DAILY_LIMIT, "999").await;
        assert!(matches!(
            verification_policy(&pool).await,
            Err(ConfigError::Invalid { key, .. }) if key == KEY_VERIFICATION_DAILY_LIMIT
        ));
        // 缺行 = Missing
        set(&pool, KEY_VERIFICATION_DAILY_LIMIT, "10").await;
        unset(&pool, KEY_VERIFICATION_MAX_ATTEMPTS).await;
        assert!(matches!(
            verification_policy(&pool).await,
            Err(ConfigError::Missing(KEY_VERIFICATION_MAX_ATTEMPTS))
        ));
        // 域校验单源:合法通过、越界拒绝
        assert!(VerificationPolicy::check_bounds(6, 600, 60, 10, 5).is_ok());
        assert!(VerificationPolicy::check_bounds(3, 600, 60, 10, 5).is_err());
        assert!(VerificationPolicy::check_bounds(6, 59, 60, 10, 5).is_err());
        assert!(VerificationPolicy::check_bounds(6, 600, 9, 10, 5).is_err());
        assert!(VerificationPolicy::check_bounds(6, 600, 60, 0, 5).is_err());
        assert!(VerificationPolicy::check_bounds(6, 600, 60, 10, 11).is_err());
        // OAuth state TTL 键:预置值直取
        assert_eq!(oauth_state_ttl_secs(&pool).await.unwrap(), 600);
    }

    #[tokio::test]
    async fn seeded_switches_and_fail_closed_reads() {
        let (pool, _dir) = seeded_pool().await;
        assert!(registration_enabled(&pool).await.unwrap());
        assert!(login_password_enabled(&pool).await.unwrap());
        assert!(email_enabled(&pool).await.unwrap());
        assert!(!email_verification_enabled(&pool).await.unwrap());
        assert!(oauth_signup_enabled(&pool).await.unwrap());
        assert_eq!(auth_rate_limit_rpm(&pool).await.unwrap(), 30);
        // 写入规范值后按写入返回
        for (k, v) in [
            (KEY_REGISTRATION_ENABLED, "false"),
            (KEY_LOGIN_PASSWORD_ENABLED, "false"),
            (KEY_EMAIL_ENABLED, "false"),
            (KEY_EMAIL_VERIFICATION_ENABLED, "true"),
            (KEY_OAUTH_SIGNUP_ENABLED, "false"),
            (KEY_AUTH_RATE_LIMIT_RPM, "0"),
        ] {
            set(&pool, k, v).await;
        }
        assert!(!registration_enabled(&pool).await.unwrap());
        assert!(!login_password_enabled(&pool).await.unwrap());
        assert!(!email_enabled(&pool).await.unwrap());
        assert!(email_verification_enabled(&pool).await.unwrap());
        assert!(!oauth_signup_enabled(&pool).await.unwrap());
        assert_eq!(auth_rate_limit_rpm(&pool).await.unwrap(), 0);
        // OBSIDIAN D5:损坏值 = Err(缺省常量已不存在于读取路径)
        set(&pool, KEY_EMAIL_ENABLED, "bogus").await;
        assert!(matches!(
            email_enabled(&pool).await,
            Err(ConfigError::Invalid { key, .. }) if key == KEY_EMAIL_ENABLED
        ));
        // 缺行 = Missing(删除预置行即 fail-closed,绝不回落代码缺省)
        unset(&pool, KEY_EMAIL_ENABLED).await;
        assert!(matches!(
            email_enabled(&pool).await,
            Err(ConfigError::Missing(KEY_EMAIL_ENABLED))
        ));
    }

    #[tokio::test]
    async fn brand_name_is_preset_row_not_code_constant() {
        let (pool, _dir) = seeded_pool().await;
        assert_eq!(brand_name(&pool).await.unwrap(), BRAND_NAME_SEED);
        set(&pool, KEY_BRAND_NAME, "  My Brand ").await;
        assert_eq!(brand_name(&pool).await.unwrap(), "My Brand");
        // 超限 / 空 / 控制字符 = Invalid;缺行 = Missing(零代码兜底)
        set(&pool, KEY_BRAND_NAME, &"x".repeat(33)).await;
        assert!(matches!(
            brand_name(&pool).await,
            Err(ConfigError::Invalid { .. })
        ));
        set(&pool, KEY_BRAND_NAME, "").await;
        assert!(matches!(
            brand_name(&pool).await,
            Err(ConfigError::Invalid { .. })
        ));
        set(&pool, KEY_BRAND_NAME, "bad\u{7}name").await;
        assert!(matches!(
            brand_name(&pool).await,
            Err(ConfigError::Invalid { .. })
        ));
        unset(&pool, KEY_BRAND_NAME).await;
        assert!(matches!(
            brand_name(&pool).await,
            Err(ConfigError::Missing(KEY_BRAND_NAME))
        ));
    }

    #[tokio::test]
    async fn identity_policies_read_preset_rows_and_reject_contradictions() {
        let (pool, _dir) = seeded_pool().await;
        let up = username_policy(&pool).await.unwrap();
        assert_eq!(up.min, 4);
        assert_eq!(up.max, 7);
        assert!(matches!(
            up.charset,
            crate::validation::UsernameCharset::Alnum
        ));
        let pp = password_policy(&pool).await.unwrap();
        let d = crate::validation::PASSWORD_POLICY_DEFAULT;
        assert_eq!((pp.min, pp.max), (d.min, d.max));
        assert_eq!(
            (
                pp.require_upper,
                pp.require_lower,
                pp.require_digit,
                pp.require_symbol
            ),
            (
                d.require_upper,
                d.require_lower,
                d.require_digit,
                d.require_symbol
            )
        );
        // 非法 charset = Invalid(旧静默回落 alnum 已退役)
        set(&pool, KEY_USERNAME_CHARSET, "cyrillic").await;
        assert!(matches!(
            username_policy(&pool).await,
            Err(ConfigError::Invalid { key, .. }) if key == KEY_USERNAME_CHARSET
        ));
        // max < min 的库内自相矛盾 = Invalid(旧 max.max(min) 静默钳制已退役)
        set(&pool, KEY_USERNAME_CHARSET, "alnum").await;
        set(&pool, KEY_USERNAME_MAX_LENGTH, "2").await;
        assert!(matches!(
            username_policy(&pool).await,
            Err(ConfigError::Invalid { key, .. }) if key == KEY_USERNAME_MAX_LENGTH
        ));
        // charset 预置行缺失 = Missing
        unset(&pool, KEY_USERNAME_CHARSET).await;
        assert!(matches!(
            username_policy(&pool).await,
            Err(ConfigError::Missing(KEY_USERNAME_CHARSET))
        ));
    }

    #[tokio::test]
    async fn email_policy_keys_read_preset_rows() {
        let (pool, _dir) = seeded_pool().await;
        assert_eq!(email_domain_policy_value(&pool).await.unwrap(), "off");
        assert!(email_domain_list(&pool, KEY_EMAIL_DOMAIN_WHITELIST)
            .await
            .unwrap()
            .is_empty());
        assert!(email_block_disposable(&pool).await.unwrap());
        assert!(!email_reject_aliases(&pool).await.unwrap());
        set(&pool, KEY_EMAIL_DOMAIN_WHITELIST, "A.com, b.com\na.com").await;
        assert_eq!(
            email_domain_list(&pool, KEY_EMAIL_DOMAIN_WHITELIST)
                .await
                .unwrap(),
            vec!["a.com".to_string(), "b.com".to_string()]
        );
        // 缺行 = Missing
        unset(&pool, KEY_EMAIL_DOMAIN_POLICY).await;
        assert!(matches!(
            email_domain_policy_value(&pool).await,
            Err(ConfigError::Missing(KEY_EMAIL_DOMAIN_POLICY))
        ));
    }
}
