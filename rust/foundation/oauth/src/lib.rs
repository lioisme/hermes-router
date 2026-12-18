//! OAuth 身份提供方域(FORGE_V1 D6/D7;AURUM_V1 D8;APEX_V1 D7 trait v2)。
//!
//! **独立域 crate**(业主要求 10):OAuth 功能与用户功能后端完全独立 ——
//! 本 crate 零 `hermes-router-account` 依赖(审计 FG5);对用户域的感知面收敛为
//! [`port::OAuthAccountPort`](建号/用户名策略/邮箱准入)与
//! [`port::OAuthSecretBox`](凭据密文原语,AAD 域单源保留账号域),由装配层注入。
//!
//! **引擎 + 声明预设**(业主要求 6):RFC 6749 §4.1 wire 全部经 [`engine`]
//! 统一执行 —— 内置平台(github/gitlab)= **编译期预设**声明端点/scope/字段
//! 映射(`github`/`gitlab` 模块),自建平台 = DB 行 config 声明(`generic`);
//! 平台侧零 bespoke wire 代码,核心(注册表/iam/呈现层)零具名遍历声明面。
//!
//! 架构纪律:
//! * HTTP client 由装配层注入单例(禁止 per-call 构建);
//! * 凭据仅经管理台 AES-GCM 入库装配(密钥不入库不入文档),写后 `reload` 热重建;
//! * HARMONY_V1 D7:`redirect_uri` 由呈现层 `public_base_url` 参数化
//!   (authorize/exchange 同值);CSRF = state 双重提交 cookie(iam 呈现层);
//! * `users.password_hash` 空串哨兵 = 无密码(OAuth-only 账号,密码登录恒败)。

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use serde::Serialize;
use serde_json::Value;
use sqlx::{FromRow, SqlitePool};

pub mod binding_token;
pub mod engine;
pub mod generic;
pub mod github;
pub mod gitlab;
pub mod google;
pub mod port;
pub mod preset;
pub mod telegram;

use port::{OAuthAccountPort, OAuthSecretBox};

// ─── 提供方契约(trait v2,APEX_V1 D7)───────────────────────────────────────

/// 提供方凭据与声明参数(装配层注入;仅存内存,不落库不日志)。
/// APEX_V1 D7:`config` = DB 行的声明参数(GENERIC 自建平台全量;内置驱动
/// 读取自身声明字段的覆盖位,如 self-hosted 实例地址)。
#[derive(Debug, Clone)]
pub struct ProviderCredentials {
    pub client_id: String,
    pub client_secret: String,
    pub config: Value,
}

impl ProviderCredentials {
    /// 兼容旧测试构造器(config = 空对象)。
    pub fn new(client_id: impl Into<String>, client_secret: impl Into<String>) -> Self {
        Self {
            client_id: client_id.into(),
            client_secret: client_secret.into(),
            config: Value::Object(Default::default()),
        }
    }
}

/// RFC 6749 §5.1 token 响应的完整快照。
///
/// 为什么不能只留 access_token:GitHub App / 启用「过期用户令牌」的 OAuth App
/// 只发 8 小时 access token,`refresh_token` 是唯一无感续期凭据;把它丢弃等于
/// 把「一次授权长期可用」变成「每 8 小时重新授权」。
#[derive(Debug, Clone, Default)]
pub struct OAuthToken {
    pub access_token: String,
    /// 可空 = 平台不发 refresh token(经典非过期 OAuth token)。
    pub refresh_token: Option<String>,
    /// access token 剩余秒数;None = 非过期 token。
    pub expires_in: Option<i64>,
    /// 实际授予 scope(token 响应为准,不是授权请求的静态声明)。
    pub scope: Option<String>,
}

/// 驱动声明的可配置字段 schema(管理台泛化渲染,前端零 provider 具名感知;
/// 文案键 `oauth.field.${key}` 命中时用四语标签,未命中回退 label 原文)。
#[derive(Debug, Clone, Serialize)]
pub struct OAuthConfigField {
    pub key: &'static str,
    /// 内置英文兜底标签(前端优先查 `oauth.field.${key}` 四语键)
    pub label: &'static str,
    /// 输入形态:url | text | number | switch(前端 Input/校验轨道选择)
    pub kind: &'static str,
}

// ─── RHODIUM_V1 D11(业主要求⑪):准入门槛按平台,不再全局单值 ────────────────
// 唯一载体 = `oauth_providers.config` JSON 的三枚保留键(零迁移);
// 旧全局两键(建号/订阅年龄)四端物理退役(迁移 041 清账)。
// 声明面由框架**集中追加**(见 `GATE_CONFIG_FIELDS`),各驱动零改动、零平台具名。

pub const CONFIG_SIGNUP_MIN_AGE_DAYS: &str = "signup_min_account_age_days";
// PLATINUM_V1 D9(P-9/J-5):订阅年龄门槛键 = **业务属主**(经济语义闸,消费方
// = 网关 `db::oauth_gates`),不再由本框架声明/解析;本解析器对未知键宽容
// (仅读已知键),同桶 JSON 共存零冲突。
pub const CONFIG_REQUIRE_VERIFIED_EMAIL: &str = "require_verified_email";
// OSMIUM_V1 D12(业主要求⑨⑩):「是否采纳提供方邮箱」。
// RUTHENIUM_V1 D5(业主要求⑤/V94):等级门槛改**单数值**(`signup_min_level`,0 = 不限)
// —— 旧「白名单串」双自由文本形态退役:它在内置平台(不声明等级 claim)永不生效 =
// 死配置,且「填最低等级」才是业主明令的配置形态。旧 JSON 键留库不读(零迁移,重存即清)。
pub const CONFIG_SIGNUP_MIN_LEVEL: &str = "signup_min_level";
pub const CONFIG_ADOPT_EMAIL: &str = "adopt_email";

/// 账号年龄合法域(与原全局 NumericBound 同域;唯一登记位在此)。
pub const GATE_AGE_MAX_DAYS: i64 = 36_500;

/// 等级合法域(等级语义随平台自定义;数值单值,0 = 不限)。
pub const GATE_LEVEL_MAX: i64 = 100_000;

/// 平台门槛字段声明(管理端编辑面按此泛化渲染 number/switch 轨)。
pub const GATE_CONFIG_FIELDS: &[OAuthConfigField] = &[
    OAuthConfigField {
        key: CONFIG_SIGNUP_MIN_AGE_DAYS,
        label: "Minimum provider account age for sign-up (days)",
        kind: "number",
    },
    // RUTHENIUM_V1 D5/V94:等级门槛 = 单数值,与年龄同形态(「只填一个最低等级」)。
    // 下发面**按声明位分叉**:仅 `declares_level()` 平台出现(见 api/platform/oauth.rs
    // 的快照组装),内置平台恒不显示 ⇒ 配置面零死字段;键仍属框架保留域
    // (`is_gate_config_key`),写路径对不可生效组合 400 拒绝。
    OAuthConfigField {
        key: CONFIG_SIGNUP_MIN_LEVEL,
        label: "Minimum provider account level for sign-up (0 = any)",
        kind: "number",
    },
    OAuthConfigField {
        key: CONFIG_REQUIRE_VERIFIED_EMAIL,
        label: "Require a verified email on the provider account",
        kind: "switch",
    },
    OAuthConfigField {
        key: CONFIG_ADOPT_EMAIL,
        label: "Adopt the provider-reported email into the local account",
        kind: "switch",
    },
];

/// 单个平台的准入门槛快照(缺省 = 全部不限 + 采纳邮箱)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderGate {
    pub signup_min_account_age_days: i64,
    /// RUTHENIUM_V1 D5/V94:允许建号的最低账号等级(0 = 不限;数值比较,
    /// claim 非数字 = fail-closed 拒,见 iam 执行面)。
    pub signup_min_level: i64,
    pub require_verified_email: bool,
    /// 业主要求⑩:不采纳 = 忽略提供方邮箱(与「无邮箱」同径),
    /// **但永不越过用户系统邮箱准入机制**(域名黑白名单 / 一次性域 / 别名)。
    pub adopt_email: bool,
}

/// 缺省 = 零门槛 + 采纳邮箱(与 V62 之前的行为逐字等价)。
/// `adopt_email` 的缺省是 `true`,故不能靠 `#[derive(Default)]`(bool 缺省 false)。
impl Default for ProviderGate {
    fn default() -> Self {
        Self {
            signup_min_account_age_days: 0,
            signup_min_level: 0,
            require_verified_email: false,
            adopt_email: true,
        }
    }
}

/// 有界整数门槛解析(年龄/等级同轨;整数,域 0..=max;缺省 0 = 不限)。
fn gate_bounded_int(config: &Value, key: &str, max: i64) -> Result<i64, String> {
    match config.get(key) {
        None | Some(Value::Null) => Ok(0),
        Some(Value::Number(n)) => {
            // 整数轨:小数/字符串一律拒(禁「静默钳制伪装成配置成功」旧病)
            let v = n
                .as_i64()
                .ok_or_else(|| format!("{key} must be an integer"))?;
            if (0..=max).contains(&v) {
                Ok(v)
            } else {
                Err(format!("{key} must be within 0..={max}"))
            }
        }
        Some(_) => Err(format!("{key} must be a number")),
    }
}

/// 解析并校验门槛键(config 面唯一解释器;写路径与读路径同函数 = 零双源)。
pub fn parse_gate_config(config: &Value) -> Result<ProviderGate, String> {
    let require = match config.get(CONFIG_REQUIRE_VERIFIED_EMAIL) {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => return Err(format!("{CONFIG_REQUIRE_VERIFIED_EMAIL} must be a boolean")),
    };
    // OSMIUM_V1 D12(业主要求⑩):不采纳邮箱 ⇒ 无从谈"必须已验证邮箱"。
    // 两键同时为真时**在解析层就拒**(写路径 = 管理台 PUT 400),不留「验证通过而账户落
    // NULL 邮箱」的假通过形态(V69 的序固定要求)。
    let adopt = match config.get(CONFIG_ADOPT_EMAIL) {
        None | Some(Value::Null) => true,
        Some(Value::Bool(b)) => *b,
        Some(_) => return Err(format!("{CONFIG_ADOPT_EMAIL} must be a boolean")),
    };
    if !adopt && require {
        return Err(format!(
            "{CONFIG_ADOPT_EMAIL}=false conflicts with {CONFIG_REQUIRE_VERIFIED_EMAIL}=true"
        ));
    }
    Ok(ProviderGate {
        signup_min_account_age_days: gate_bounded_int(
            config,
            CONFIG_SIGNUP_MIN_AGE_DAYS,
            GATE_AGE_MAX_DAYS,
        )?,
        signup_min_level: gate_bounded_int(config, CONFIG_SIGNUP_MIN_LEVEL, GATE_LEVEL_MAX)?,
        require_verified_email: require,
        adopt_email: adopt,
    })
}

/// 保留键判定(呈现层据此放行框架级字段,不逐驱动声明)。
pub fn is_gate_config_key(key: &str) -> bool {
    GATE_CONFIG_FIELDS.iter().any(|f| f.key == key)
}

/// RUTHENIUM_V1 D5/V94:配置面等级能力位 —— custom 行 = `level_path` 非空
/// (与 `generic` 的 `declares_level()` 同判据,写路径零第二份语义)。
/// 写路径据此执行「配置即校验」:未声明能力位而设 `signup_min_level > 0` ⇒ 400。
pub fn config_declares_level(config: &Value) -> bool {
    config
        .get("level_path")
        .and_then(|v| v.as_str())
        .is_some_and(|p| !p.trim().is_empty())
}

/// 归一化第三方身份(FORGE_V1 D9:增 provider 侧档案字段 —— created_at
/// 为账号年龄策略(D10)的事实源;宁缺毋造 = 未声明/解析失败为 None)。
#[derive(Debug, Clone, Serialize)]
pub struct OAuthProfile {
    pub provider_account_id: String,
    pub username: String,
    /// primary + verified 邮箱(提供方已验证;可能缺失)
    pub email: Option<String>,
    /// 提供方账号注册时间(epoch 秒;RFC 3339 `created_at` 解析)
    pub created_at_epoch: Option<i64>,
    /// OSMIUM_V1 D12(业主要求⑨):提供方账号等级/档位原样串(小写归一在门槛比对侧做)。
    /// 宁缺毋造:平台未声明 `level_path` 或未返回该字段 = None(等级门禁随之不判,
    /// 与年龄门禁同一「按声明主体生效」口径 V68)。
    pub level: Option<String>,
    /// 提供方原始 profile JSON(档案快照落库;None = 引擎外构造)
    pub raw: Option<Value>,
}

/// 出站 UA(域内统一;三平台预设与 generic 共用)
pub const OAUTH_USER_AGENT: &str = concat!("hermes-router-oauth/", env!("CARGO_PKG_VERSION"));

/// 登录发起形态(UNPENTENNIUM D1,业主令①):Telegram 无 OAuth2 授权码流,
/// 标准登录 = Login Widget(前端嵌官方脚本,载荷经既有 callback 端点 `code`
/// 参数入站);呈现层据此分叉出参,枚举序列化 = snake_case(wire 契约)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LoginMode {
    /// OAuth2 授权码重定向(github/gitlab/google/自定义)
    Redirect,
    /// 平台内嵌 widget(bot token 核验,无 authorize_url)
    Widget,
}

/// 授权码流适配(实现 = 提供方 wire 细节;HTTP 由注册表注入)。
#[async_trait::async_trait]
pub trait OAuthProvider: Send + Sync {
    /// 稳定提供方 id(URL 段 + 注册表键;如 `github`)
    fn id(&self) -> &str;
    /// 展示名(登录按钮/管理卡;缺省 = id)
    fn display_name(&self) -> String {
        self.id().to_string()
    }
    /// 图标键(webui assets/oauth 资产名;None = generic)
    fn icon_key(&self) -> Option<&str> {
        None
    }
    /// 授权 scope
    fn scope(&self) -> &str;
    /// 可配置字段声明(缺省空 = 无可配参数)
    fn config_fields(&self) -> &'static [OAuthConfigField] {
        &[]
    }
    /// T8(2026-12-15 令⑧):access token 是否加密持久化(声明位;缺省 false)。
    fn persists_access_token(&self) -> bool {
        false
    }
    /// UNPENTENNIUM D1(业主令①):平台「创建 OAuth 应用」官方页(管理台
    /// 编辑面直达外链;None = 平台未声明/自建平台无权威页)
    fn setup_url(&self) -> Option<&str> {
        None
    }
    /// UNPENTENNIUM D1:登录发起形态(缺省 = OAuth2 重定向)
    fn login_mode(&self) -> LoginMode {
        LoginMode::Redirect
    }
    /// 授权页 URL(RFC 6749 §4.1.1;redirect_uri 与 exchange 同值)。
    /// `pkce_verifier` = TUNGSTEN_V1 D4(OAuth 2.1):Some ⇒ URL 附 S256 challenge。
    fn authorize_url(
        &self,
        creds: &ProviderCredentials,
        state: &str,
        redirect_uri: Option<&str>,
        pkce_verifier: Option<&str>,
    ) -> String;
    /// 授权码换 token(RFC 6749 §4.1.3;`pkce_verifier` 配对校验)。
    /// 返回完整 token 快照 —— access/refresh/expiry/scope 不允许在域边界丢弃。
    async fn exchange(
        &self,
        http: &reqwest::Client,
        creds: &ProviderCredentials,
        code: &str,
        redirect_uri: Option<&str>,
        pkce_verifier: Option<&str>,
    ) -> Result<OAuthToken, OAuthError>;

    /// RFC 6749 §6:refresh token 换新 access token(可轮换 refresh token)。
    /// 缺省不支持;只有声明 `persists_access_token` 的平台需要实现。
    async fn refresh(
        &self,
        _http: &reqwest::Client,
        _creds: &ProviderCredentials,
        _refresh_token: &str,
    ) -> Result<OAuthToken, OAuthError> {
        Err(OAuthError::Exchange(
            "refresh token not supported by this provider".into(),
        ))
    }
    /// 拉取归一化身份(携凭据 —— self-hosted 的 userinfo 与 token 同源)
    async fn profile(
        &self,
        http: &reqwest::Client,
        creds: &ProviderCredentials,
        access_token: &str,
    ) -> Result<OAuthProfile, OAuthError>;

    /// FORGE_V1 D9:平台侧档案手动刷新(服务端出站,公开端点免 token;
    /// 缺省不支持 → 呈现层 409 `oauth_profile_refresh_unsupported`)。
    async fn public_profile(
        &self,
        _http: &reqwest::Client,
        _username: &str,
    ) -> Result<OAuthProfile, OAuthError> {
        Err(OAuthError::Profile(
            "public profile refresh not supported by this provider".into(),
        ))
    }

    /// FORGE_V1 D10:平台是否声明 created_at 路径(未声明 = 年龄门禁跳过;
    /// 声明而未取得 = fail-closed,FG-3)。
    fn declares_created_at(&self) -> bool {
        false
    }

    /// OSMIUM_V1 D12(业主要求⑨ · V68):平台是否声明「等级」claim。
    /// 与 `declares_created_at` 同口径 —— 声明了就必判,取不到即拒(静默空转才是 bug)。
    fn declares_level(&self) -> bool {
        false
    }
}

/// provider 注册桩(`inventory::submit!` 自注册;拆卸 = 删模块,零核心改动)
pub struct OAuthProviderRegistration {
    pub build: fn() -> Box<dyn OAuthProvider>,
}
inventory::collect!(OAuthProviderRegistration);

/// T8(2026-12-15 令⑧):access token 持久化由**提供方声明**决定 —— 宿主不再维护
/// 「哪些平台需要绑定令牌」的硬编码名单(`PERSIST_PROVIDERS`)。
pub fn persists_access_token(provider_id: &str) -> bool {
    inventory::iter::<OAuthProviderRegistration>()
        .map(|r| (r.build)())
        .any(|p| p.id() == provider_id && p.persists_access_token())
}

// ─── 错误 ────────────────────────────────────────────────────────────────────

/// 绑定令牌无感续期的错误面(与登录/绑定错误分开:领取路径据此决定
/// 「稍后重试」还是「重新授权」)。
#[derive(Debug, thiserror::Error)]
pub enum BindingRefreshError {
    #[error(transparent)]
    Token(#[from] binding_token::BindingTokenError),
    #[error(transparent)]
    OAuth(#[from] OAuthError),
    #[error("oauth provider is not configured: {0}")]
    ProviderUnavailable(String),
}

#[derive(Debug, thiserror::Error)]
pub enum OAuthError {
    #[error("token exchange failed: {0}")]
    Exchange(String),
    #[error("profile fetch failed: {0}")]
    Profile(String),
    #[error("oauth identity already linked")]
    AlreadyLinked,
    #[error(transparent)]
    Db(#[from] sqlx::Error),
}

// ─── 注册表(内置驱动 ∪ DB 行自建平台;APEX_V1 D7)───────────────────────────

/// 提供方可观测元数据(public/config、管理卡与前端图标解析的声明面事实源)。
#[derive(Debug, Clone, Serialize)]
pub struct OAuthProviderMeta {
    pub id: String,
    pub display_name: String,
    pub icon_key: Option<String>,
    /// 驱动声明的可配置字段(前端泛化渲染;空 = 无参数)
    pub config_fields: &'static [OAuthConfigField],
    /// builtin = 代码驱动(inventory);custom = DB 行 generic 平台
    pub kind: &'static str,
    /// UNPENTENNIUM D1:平台建应用官方页(管理台直达外链;None = 未声明)
    pub setup_url: Option<String>,
}

/// 提供方注册表:**内置驱动工厂(inventory)∪ DB `kind='custom'` 行构建的
/// generic provider**,两源共用凭据快照与停用集。GRANITE_V1 D13:凭据治理化
/// (AES-GCM 密文入库,写后 `reload(pool)` 热重建);FORGE_V1 D7:密文原语
/// 经 [`OAuthSecretBox`] 端口注入(域边界,零账号依赖)。
pub struct OAuthRegistry {
    http: reqwest::Client,
    secret: Arc<dyn OAuthSecretBox>,
    builtins: Vec<Arc<dyn OAuthProvider>>,
    credentials: parking_lot::RwLock<HashMap<String, ProviderCredentials>>,
    /// APEX_V1 D7:DB 行驱动的自建平台(reload 装载;config 解析失败的行不出现)
    customs: parking_lot::RwLock<HashMap<String, Arc<generic::GenericProvider>>>,
    /// HARMONY_V1 F14:管理员显式停用的 provider 集(disabled → 403;
    /// 未配置 → 503,分码呈现层裁决)
    disabled: parking_lot::RwLock<HashSet<String>>,
    /// 主密钥(reload 解密凭据用;装配层注入,不自持派生纪律)
    master_key: parking_lot::RwLock<String>,
    /// CURIUM_V1 D1(令① / CU-05):本次 reload 中解密失败/主密钥缺失被
    /// fail-closed 跳过的提供方数(每次 reload 归零重计;/ready 出参消费)。
    decrypt_skipped: std::sync::atomic::AtomicU64,
}

impl OAuthRegistry {
    /// 显式构造(测试注入 mock 提供方用;credentials = 初始凭据快照)。
    pub fn new(
        http: reqwest::Client,
        secret: Arc<dyn OAuthSecretBox>,
        provider_factories: Vec<Arc<dyn OAuthProvider>>,
        credentials: HashMap<String, ProviderCredentials>,
    ) -> Self {
        Self {
            http,
            secret,
            builtins: provider_factories,
            credentials: parking_lot::RwLock::new(credentials),
            customs: parking_lot::RwLock::new(HashMap::new()),
            disabled: parking_lot::RwLock::new(HashSet::new()),
            master_key: parking_lot::RwLock::new(String::new()),
            decrypt_skipped: std::sync::atomic::AtomicU64::new(0),
        }
    }

    /// inventory 零具名收集(对齐厂商驱动 N1 断言模式)。
    pub fn from_inventory(
        http: reqwest::Client,
        secret: Arc<dyn OAuthSecretBox>,
        credentials: HashMap<String, ProviderCredentials>,
    ) -> Self {
        let provider_factories = inventory::iter::<OAuthProviderRegistration>()
            .map(|r| Arc::from((r.build)()))
            .collect();
        Self::new(http, secret, provider_factories, credentials)
    }

    /// 装配层注入主密钥(GRANITE_V1 D13;reload 解密必需)。
    pub fn with_master_key(self, key: impl Into<String>) -> Self {
        *self.master_key.write() = key.into();
        self
    }

    /// PINNACLE_V1 D0:主密钥轮换热换(先换钥再 `reload(pool)`)。
    pub fn set_master_key(&self, key: impl Into<String>) {
        *self.master_key.write() = key.into();
    }

    /// 密文端口访问器(管理端 upsert/reveal/rotate 呈现层用)。
    pub fn secret_box(&self) -> &Arc<dyn OAuthSecretBox> {
        &self.secret
    }

    /// 当前主密钥快照(呈现层加密参数;与 reload 同源)。
    pub fn master_key(&self) -> String {
        self.master_key.read().clone()
    }

    /// 从 DB 装载提供方配置(写后热重建 + 启动装载):凭据行 → credentials
    /// 快照(`is_enabled = 0` 记停用集);`kind='custom'` 且凭据可用 → 解析
    /// config 构建 generic provider(非法 = fail-closed 跳过并告警)。
    pub async fn reload(&self, pool: &SqlitePool) -> Result<usize, sqlx::Error> {
        let key = self.master_key.read().clone();
        let rows = list_provider_configs(pool).await?;
        self.decrypt_skipped
            .store(0, std::sync::atomic::Ordering::Relaxed);
        let mut map = HashMap::new();
        let mut disabled = HashSet::new();
        let mut customs: HashMap<String, Arc<generic::GenericProvider>> = HashMap::new();
        for row in rows {
            let is_custom = row.kind == "custom";
            if row.is_enabled == 0 {
                disabled.insert(row.provider.clone());
                continue;
            }
            let Some(cipher) = row.client_secret_cipher.clone() else {
                continue;
            };
            if key.is_empty() {
                self.decrypt_skipped
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                tracing::error!(provider = %row.provider, "master key not configured; oauth provider skipped");
                continue;
            }
            match self.secret.unseal(&key, &row.provider, &cipher) {
                Ok(secret) => {
                    let config = parse_provider_config(row.config.as_deref());
                    map.insert(
                        row.provider.clone(),
                        ProviderCredentials {
                            client_id: row.client_id.clone(),
                            client_secret: secret,
                            config,
                        },
                    );
                    if is_custom {
                        match generic::GenericProvider::from_row(&row.provider, &row) {
                            Some(p) => {
                                customs.insert(row.provider.clone(), Arc::new(p));
                            }
                            None => tracing::warn!(
                                provider = %row.provider,
                                "custom oauth provider config invalid; skipped (fail-closed)"
                            ),
                        }
                    }
                }
                Err(e) => {
                    self.decrypt_skipped
                        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    tracing::error!(
                        provider = %row.provider,
                        error = %e,
                        "oauth credential decrypt failed; provider disabled (fail-closed)"
                    )
                }
            }
        }
        let n = map.len();
        *self.credentials.write() = map;
        *self.customs.write() = customs;
        *self.disabled.write() = disabled;
        Ok(n)
    }

    /// 本次 reload 中解密失败被 fail-closed 跳过的提供方数
    /// (CURIUM_V1 D1 CU-05;启动装配读入 `/ready` 出参,禁静默)。
    pub fn decrypt_skipped(&self) -> u64 {
        self.decrypt_skipped
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    pub fn provider(&self, id: &str) -> Option<Arc<dyn OAuthProvider>> {
        if let Some(p) = self
            .customs
            .read()
            .get(id)
            .map(|p| Arc::clone(p) as Arc<dyn OAuthProvider>)
        {
            return Some(p);
        }
        self.builtins.iter().find(|p| p.id() == id).map(Arc::clone)
    }

    pub fn credentials(&self, id: &str) -> Option<ProviderCredentials> {
        self.credentials.read().get(id).cloned()
    }

    /// 用已持久化的 refresh token 无感续期,成功后整行覆盖新快照。
    ///
    /// 返回 `Ok(None)` = 没有绑定行或没有 refresh token(经典非过期 token);
    /// 返回 `Err` = 刷新被平台拒绝/网络失败,调用方应提示重授权或稍后重试,
    /// **不得删除绑定行**。
    pub async fn refresh_binding_token(
        &self,
        pool: &SqlitePool,
        user_id: &str,
        provider: &str,
    ) -> Result<Option<String>, BindingRefreshError> {
        // 先把密钥快照拷出:parking_lot 读锁 guard 不可跨 await(否则 future !Send)。
        let secret = self.master_key.read().clone();
        let Some(mut token) = binding_token::load(pool, user_id, provider, &secret).await? else {
            return Ok(None);
        };
        let Some(refresh_token) = token.refresh_token.clone() else {
            return Ok(None);
        };
        let p = self
            .provider(provider)
            .ok_or_else(|| BindingRefreshError::ProviderUnavailable(provider.to_string()))?;
        let creds = self
            .credentials(provider)
            .ok_or_else(|| BindingRefreshError::ProviderUnavailable(provider.to_string()))?;
        let next = p.refresh(&self.http, &creds, &refresh_token).await?;
        token.access_token = next.access_token;
        // 平台可能轮换 refresh token;未回传时保留旧值(RFC 6749 §6 允许)。
        token.refresh_token = match next.refresh_token {
            Some(rotated) => Some(rotated),
            None => Some(refresh_token),
        };
        token.expires_at = next
            .expires_in
            .map(|secs| hermes_core_primitives::time::now_epoch() + secs);
        if let Some(scope) = next.scope {
            token.scope = scope;
        }
        binding_token::store(
            pool,
            user_id,
            provider,
            &token,
            &secret,
            hermes_core_primitives::time::now_epoch(),
        )
        .await?;
        Ok(Some(token.access_token))
    }

    /// HARMONY_V1 F14:管理员显式停用位(端点 403 分码依据)。
    pub fn disabled(&self, id: &str) -> bool {
        self.disabled.read().contains(id)
    }

    /// 是否代码内置驱动(自建平台删除面守卫)。
    pub fn is_builtin(&self, id: &str) -> bool {
        self.builtins.iter().any(|p| p.id() == id)
    }

    /// 声明面全集(内置 ∪ 自建;按 id 排序;管理端列表唯一事实源,禁具名)。
    pub fn declared_providers(&self) -> Vec<OAuthProviderMeta> {
        let mut metas: Vec<OAuthProviderMeta> = self
            .builtins
            .iter()
            .map(|p| OAuthProviderMeta {
                id: p.id().to_string(),
                display_name: p.display_name(),
                icon_key: p.icon_key().map(str::to_string),
                config_fields: p.config_fields(),
                kind: "builtin",
                setup_url: p.setup_url().map(str::to_string),
            })
            .collect();
        for row in self.customs.read().values() {
            metas.push(OAuthProviderMeta {
                id: row.id().to_string(),
                display_name: row.display_name(),
                icon_key: row.icon_key().map(str::to_string),
                config_fields: row.config_fields(),
                kind: "custom",
                // 自建平台无权威建应用页(链接由管理员自持)
                setup_url: None,
            });
        }
        metas.sort_by(|a, b| a.id.cmp(&b.id));
        metas
    }

    /// 当前可用 provider 元数据(声明面 ∩ 凭据齐备;`/public/config` 唯一事实源)。
    pub fn enabled_providers(&self) -> Vec<OAuthProviderMeta> {
        let creds = self.credentials.read();
        let mut metas: Vec<OAuthProviderMeta> = self
            .declared_providers()
            .into_iter()
            .filter(|m| creds.contains_key(&m.id))
            .collect();
        metas.sort_by(|a, b| a.id.cmp(&b.id));
        metas
    }

    /// HARMONY_V1 D7:登录页按钮显隐 + 端点 503 判定的唯一事实源。
    pub fn enabled(&self, id: &str) -> bool {
        self.provider(id).is_some() && self.credentials.read().contains_key(id)
    }

    pub fn http(&self) -> &reqwest::Client {
        &self.http
    }
}

/// DB `config` 列解析(空/NULL/非法 = 空对象;generic provider 自有校验)。
fn parse_provider_config(raw: Option<&str>) -> Value {
    raw.and_then(|s| serde_json::from_str(s).ok())
        .unwrap_or_else(|| Value::Object(Default::default()))
}

// ─── 凭据治理仓储(oauth_providers,迁移 1004;GRANITE_V1 D13)──────────────

#[derive(Debug, Clone, FromRow)]
pub struct ProviderConfigRow {
    pub provider: String,
    pub client_id: String,
    pub client_secret_cipher: Option<Vec<u8>>,
    pub is_enabled: i64,
    pub updated_at: hermes_core_data::TimeStamp,
    /// APEX_V1 D7(1006):builtin = 代码驱动;custom = DB 行 generic 平台
    #[sqlx(default)]
    pub kind: String,
    /// APEX_V1 D7:自建平台展示名(custom 必填;builtin 走代码声明)
    #[sqlx(default)]
    pub display_name: Option<String>,
    /// BERKELIUM_V1 D4(第九十四次业主令③):自建平台图标 URL(管理面呈现;
    /// 公开面按 YTTRIUM V238 不恢复远程通道;NULL = 未配置)
    #[sqlx(default)]
    pub icon_url: Option<String>,
    /// APEX_V1 D7:声明参数 JSON(custom = 端点/映射全量;builtin = 覆盖位)
    #[sqlx(default)]
    pub config: Option<String>,
}

pub async fn list_provider_configs(
    pool: &SqlitePool,
) -> Result<Vec<ProviderConfigRow>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM oauth_providers ORDER BY provider")
        .fetch_all(pool)
        .await
}

pub async fn get_provider_config(
    pool: &SqlitePool,
    provider: &str,
) -> Result<Option<ProviderConfigRow>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM oauth_providers WHERE provider = ?")
        .bind(provider)
        .fetch_optional(pool)
        .await
}

/// 启用的登录提供方存在性(营销任务配置校验；键 = `provider`)。
pub async fn provider_enabled(pool: &SqlitePool, provider: &str) -> Result<bool, sqlx::Error> {
    let n: i64 = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM oauth_providers WHERE provider = ? AND is_enabled = 1)",
    )
    .bind(provider)
    .fetch_one(pool)
    .await?;
    Ok(n != 0)
}

/// 按平台的准入门槛(RHODIUM_V1 D11,业主要求⑪)。唯一事实源 = 该平台的
/// `oauth_providers.config` 行(管理台写、此处读,零缓存 ⇒ 改完即生效)。
/// 无行 / 无 config / 脏值 ⇒ 缺省不限(脏值写路径已被 400 拒,此处仅防御,
/// 绝不因坏配置把登录面整块打挂)。
pub async fn gate_for(pool: &SqlitePool, provider: &str) -> ProviderGate {
    get_provider_config(pool, provider)
        .await
        .ok()
        .flatten()
        .and_then(|r| r.config)
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .and_then(|c| parse_gate_config(&c).ok())
        .unwrap_or_default()
}

/// Upsert 提供方配置(管理端 PUT/POST):`secret_plain = None` → 保留原密文;
/// `Some("")` → 清除;`Some(v)` → 更新。三态扩列 None = 保留原行值。
#[allow(clippy::too_many_arguments)]
pub async fn upsert_provider_config(
    pool: &SqlitePool,
    secret: &dyn OAuthSecretBox,
    master_key: &str,
    provider: &str,
    client_id: &str,
    secret_plain: Option<&str>,
    is_enabled: bool,
    display_name: Option<&str>,
    icon_url: Option<&str>,
    config: Option<&Value>,
    kind: &str,
) -> Result<(), sqlx::Error> {
    let existing = get_provider_config(pool, provider).await?;
    let cipher = match secret_plain {
        None => existing
            .as_ref()
            .and_then(|r| r.client_secret_cipher.clone()),
        Some("") => None,
        Some(s) => Some(secret.seal(master_key, provider, s).map_err(|e| {
            sqlx::Error::Configuration(format!("oauth secret seal failed: {e}").into())
        })?),
    };
    let display_name = match display_name {
        Some(v) => Some(v.trim().to_string()),
        None => existing.as_ref().and_then(|r| r.display_name.clone()),
    };
    // BERKELIUM_V1 D4:icon_url 三态 —— None = 保留;Some("") = 清除;Some(v) = 更新
    // (形态校验在 API 层单源,本层只做存储)。
    let icon_url = match icon_url {
        Some("") => None,
        Some(v) => {
            let v = v.trim();
            if v.is_empty() {
                None
            } else {
                Some(v.to_string())
            }
        }
        None => existing.as_ref().and_then(|r| r.icon_url.clone()),
    };
    let config = match config {
        Some(v) => Some(v.to_string()),
        None => existing.as_ref().and_then(|r| r.config.clone()),
    };
    let kind = match existing.as_ref() {
        Some(r) if r.kind == "custom" => "custom",
        _ => kind,
    };
    sqlx::query(
        "INSERT INTO oauth_providers (provider, client_id, client_secret_cipher, is_enabled, updated_at, kind, display_name, icon_url, config) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?) \
         ON CONFLICT(provider) DO UPDATE SET \
         client_id = excluded.client_id, client_secret_cipher = excluded.client_secret_cipher, \
         is_enabled = excluded.is_enabled, updated_at = excluded.updated_at, \
         kind = excluded.kind, display_name = excluded.display_name, icon_url = excluded.icon_url, config = excluded.config",
    )
    .bind(provider)
    .bind(client_id)
    .bind(cipher)
    .bind(i64::from(is_enabled))
    .bind(hermes_core_data::TimeStamp::now())
    .bind(kind)
    .bind(display_name)
    .bind(icon_url)
    .bind(config)
    .execute(pool)
    .await?;
    Ok(())
}

/// 删除自建平台配置行(仅 custom,端点层守卫);存量 identities 行保留为展示事实。
pub async fn delete_provider_config(
    pool: &SqlitePool,
    provider: &str,
) -> Result<bool, sqlx::Error> {
    Ok(
        sqlx::query("DELETE FROM oauth_providers WHERE provider = ? AND kind = 'custom'")
            .bind(provider)
            .execute(pool)
            .await?
            .rows_affected()
            > 0,
    )
}

/// 管理端 client_secret 明文回看(ZENITH_V1 D6);无密文 = Ok(None)。
pub fn reveal_secret(
    secret: &dyn OAuthSecretBox,
    master_key: &str,
    row: &ProviderConfigRow,
) -> Result<Option<String>, String> {
    let Some(cipher) = row.client_secret_cipher.as_deref() else {
        return Ok(None);
    };
    if master_key.is_empty() {
        return Err("master key not configured".into());
    }
    secret.unseal(master_key, &row.provider, cipher).map(Some)
}

// ─── state(CSRF)────────────────────────────────────────────────────────────

/// 生成 256-bit url-safe state(双重提交 cookie;呈现层 10 分钟 TTL 单次消费)
/// TUNGSTEN_V1 D4(OAuth 2.1):生成 PKCE S256 **code_verifier**(`oauth2`
/// crate CSPRNG;challenge 由引擎按 verifier 派生,不落库;verifier 密文落
/// `oauth_states`,AAD `hermes-router:oauthstate:{state_hash}`,R9)。
pub fn new_pkce_verifier() -> String {
    oauth2::PkceCodeChallenge::new_random_sha256()
        .1
        .secret()
        .to_string()
}

pub fn new_state() -> String {
    use rand::RngCore;
    let mut buf = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut buf);
    hex::encode(buf)
}

pub use engine::percent_encode;

// ─── 身份关联仓储(user_oauth_identities,迁移 1003)─────────────────────────

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct OAuthIdentityRow {
    pub id: i64,
    pub user_id: String,
    pub provider: String,
    pub provider_account_id: String,
    pub provider_username: String,
    pub created_at: hermes_core_data::TimeStamp,
    // ── FORGE_V1 D9:provider 侧档案(1008 列;宁缺毋造 = NULL)──
    pub provider_email: Option<String>,
    /// 提供方账号注册时间(epoch 秒;账号年龄策略事实源)
    pub provider_created_at: Option<i64>,
    /// 提供方原始 profile JSON(审计可回溯)
    pub profile_json: Option<String>,
    /// 最近档案同步时刻(epoch 秒;手动刷新 60s 节流判据)
    pub synced_at: Option<i64>,
}

/// 以第三方身份定位本地用户 id(登录路径;用户完整行由呈现层经账号域查询
/// —— FORGE_V1 D7 域边界:OAuth 域只裁 id,不触 users 表)。
pub async fn identity_user_id(
    pool: &SqlitePool,
    provider: &str,
    provider_account_id: &str,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT user_id FROM user_oauth_identities \
         WHERE provider = ? AND provider_account_id = ?",
    )
    .bind(provider)
    .bind(provider_account_id)
    .fetch_optional(pool)
    .await
}

/// 用户已绑身份列表(设置页展示)。
pub async fn identities_for_user(
    pool: &SqlitePool,
    user_id: &str,
) -> Result<Vec<OAuthIdentityRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, user_id, provider, provider_account_id, provider_username, \
         provider_email, provider_created_at, profile_json, synced_at, created_at \
         FROM user_oauth_identities WHERE user_id = ? ORDER BY id",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await
}

/// 用户已绑定平台（`provider`）集合 —— 营销/通用组合面的只读证据
/// （UNHEXHEXIUM_V1 W1：证据查询住本域，宿主零直读 `user_oauth_identities`）。
pub async fn providers_for_user(
    pool: &SqlitePool,
    user_id: &str,
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT DISTINCT provider FROM user_oauth_identities WHERE user_id = ? ORDER BY provider",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await
}

/// 用户是否绑定了指定平台（单查；营销任务判定用）。
pub async fn has_provider(
    pool: &SqlitePool,
    user_id: &str,
    provider: &str,
) -> Result<bool, sqlx::Error> {
    let n: i64 = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM user_oauth_identities WHERE user_id = ? AND provider = ?)",
    )
    .bind(user_id)
    .bind(provider)
    .fetch_one(pool)
    .await?;
    Ok(n != 0)
}
/// `GET /auth/oauth/identities`、`GET /auth/oauth/directory` 与管理端
/// `GET /admin/users/{id}` 的 `oauth_identities` 三处唯一序列化源。
/// 内部联结键(`provider_account_id`)与原始 profile JSON 不入投影
/// (宁缺毋造 + 最小暴露);新增字段只改此处,双端不可能再漂移。
#[derive(Debug, Clone, Serialize)]
pub struct OAuthIdentityPublic {
    pub provider: String,
    /// STRONTIUM_V1 D9(业主令⑰):provider 侧用户 ID(不只是用户名)——
    /// `user_oauth_identities.provider_account_id` 原样下发(github/gitlab 的
    /// 数字 id、custom 驱动 `id_path` 声明位;绑定唯一键的一半,非敏感)。
    pub provider_account_id: String,
    pub provider_username: String,
    pub created_at: hermes_core_data::TimeStamp,
    /// FORGE_V1 D9:provider 侧档案(账号年龄/邮箱/同步时刻;NULL = 未知)
    pub provider_email: Option<String>,
    pub provider_created_at: Option<i64>,
    pub synced_at: Option<i64>,
}

impl From<&OAuthIdentityRow> for OAuthIdentityPublic {
    fn from(r: &OAuthIdentityRow) -> Self {
        Self {
            provider: r.provider.clone(),
            provider_account_id: r.provider_account_id.clone(),
            provider_username: r.provider_username.clone(),
            created_at: r.created_at,
            provider_email: r.provider_email.clone(),
            provider_created_at: r.provider_created_at,
            synced_at: r.synced_at,
        }
    }
}

/// VANTAGE_V1 D6(VO-09):某平台的一条绑定(管理侧绑定面;用户名由
/// 账号域补齐 —— FG5 域边界:OAuth 域零 `users` 表访问)。
#[derive(Debug, Clone, FromRow, Serialize)]
pub struct OAuthBindingRow {
    pub user_id: String,
    pub provider_username: String,
    pub created_at: hermes_core_data::TimeStamp,
}

/// 绑定分页读取(名称序 = provider_username NOCASE,与 R8 口径一致)。
pub async fn bindings_for_provider(
    pool: &SqlitePool,
    provider: &str,
    limit: i64,
    offset: i64,
) -> Result<Vec<OAuthBindingRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT user_id, provider_username, created_at FROM user_oauth_identities \
         WHERE provider = ? ORDER BY provider_username COLLATE NOCASE, id LIMIT ? OFFSET ?",
    )
    .bind(provider)
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await
}

pub async fn count_bindings(pool: &SqlitePool, provider: &str) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT COUNT(*) FROM user_oauth_identities WHERE provider = ?")
        .bind(provider)
        .fetch_one(pool)
        .await
}

/// 关联身份到既有用户(手动绑定;UNIQUE 冲突 → AlreadyLinked)。
pub async fn link_identity(
    pool: &SqlitePool,
    user_id: &str,
    provider: &str,
    profile: &OAuthProfile,
) -> Result<(), OAuthError> {
    // FORGE_V1 D9:档案随绑定同写(created_at/邮箱/原始 JSON/同步时刻)
    let profile_json = profile.raw.as_ref().map(|v| v.to_string());
    sqlx::query(
        "INSERT INTO user_oauth_identities (user_id, provider, provider_account_id, provider_username, \
         provider_email, provider_created_at, profile_json, synced_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(user_id)
    .bind(provider)
    .bind(&profile.provider_account_id)
    .bind(&profile.username)
    .bind(&profile.email)
    .bind(profile.created_at_epoch)
    .bind(profile_json)
    .bind(hermes_core_data::TimeStamp::now())
    .execute(pool)
    .await
    .map_err(|e| {
        if e.as_database_error()
            .map(|d| d.message().contains("UNIQUE"))
            .unwrap_or(false)
        {
            OAuthError::AlreadyLinked
        } else {
            OAuthError::Db(e)
        }
    })?;
    Ok(())
}

/// FORGE_V1 D9:档案快照更新(手动刷新路径;按 user+provider 定位)。
/// 返回是否命中行(未绑定 → false,呈现层 404)。
pub async fn update_profile_snapshot(
    pool: &SqlitePool,
    user_id: &str,
    provider: &str,
    profile: &OAuthProfile,
) -> Result<bool, sqlx::Error> {
    let profile_json = profile.raw.as_ref().map(|v| v.to_string());
    let res = sqlx::query(
        "UPDATE user_oauth_identities SET \
         provider_email = COALESCE(?2, provider_email), \
         provider_created_at = COALESCE(?3, provider_created_at), \
         profile_json = COALESCE(?4, profile_json), \
         synced_at = ?5, \
         provider_username = CASE WHEN ?6 != '' THEN ?6 ELSE provider_username END \
         WHERE user_id = ?1 AND provider = ?7",
    )
    .bind(user_id)
    .bind(&profile.email)
    .bind(profile.created_at_epoch)
    .bind(profile_json)
    .bind(hermes_core_data::TimeStamp::now())
    .bind(&profile.username)
    .bind(provider)
    .execute(pool)
    .await?;
    Ok(res.rows_affected() > 0)
}

/// 解绑(返回是否存在该提供方身份)。WO-162:同事务删除绑定访问令牌(解绑即删)。
pub async fn unlink_identity(
    pool: &SqlitePool,
    user_id: &str,
    provider: &str,
) -> Result<bool, sqlx::Error> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let res = sqlx::query("DELETE FROM user_oauth_identities WHERE user_id = ? AND provider = ?")
        .bind(user_id)
        .bind(provider)
        .execute(&mut *tx)
        .await?;
    binding_token::delete_tx(&mut tx, user_id, provider).await?;
    tx.commit().await?;
    Ok(res.rows_affected() > 0)
}

/// OAuth 自动建号(AURUM_V1 D8;FORGE_V1 D6 候选链通用化 —— 零厂商具名
/// 后缀,V-OAT-03):候选链 = `[base, {base}-{provider},
/// {base}-{provider}{account_id}, {provider}{account_id}, user{account_id},
/// u{short_id}]`(GitHub 下与旧链逐项等价);策略清洗/校验/保留名/占用/
/// 邮箱准入/建号全部经 [`OAuthAccountPort`] 端口(FORGE_V1 D7 域边界)。
pub async fn create_user_for_oauth(
    pool: &SqlitePool,
    port: &dyn OAuthAccountPort,
    provider: &str,
    profile: &OAuthProfile,
) -> Result<port::OAuthCreatedUser, OAuthError> {
    let base = profile.username.trim().to_lowercase();
    let account_id = &profile.provider_account_id;
    let candidates = [
        base.clone(),
        format!("{base}-{provider}"),
        format!("{base}-{provider}{account_id}"),
        format!("{provider}{account_id}"),
        format!("user{account_id}"),
        format!("u{}", port.short_user_id()),
    ];
    let mut username = None;
    for candidate in candidates {
        if let Some(usable) = port.candidate_username(pool, &candidate).await? {
            username = Some(usable);
            break;
        }
    }
    let Some(username) = username else {
        return Err(OAuthError::Profile(
            "no available username after suffix strategy".into(),
        ));
    };
    // MERIDIAN_V1 D8:OAuth 邮箱不合规(语法/域名/一次性/别名)或已占用
    // → 落 NULL 不阻断注册(与「占用落 NULL」同径);小写归一。
    //
    // OSMIUM_V1 D12(业主要求⑩ · 不变量 V69):**采纳序在准入序之前** ——
    // `adopt_email = false` 只是「不取这枚邮箱」，取到的那枚仍必经账号域
    // `email_admissible_and_free`(语法 / 域名黑白名单 / 一次性域 / 别名)，
    // 即「提供方开关优先级低于用户系统邮箱准入机制」由调用序保证、不可反向。
    // 两键互斥(`adopt_email=false` ∧ `require_verified_email=true`)已在
    // [`parse_gate_config`] 解析层拒绝，故此处不存在「验过邮箱却落 NULL」的假通过。
    let gate = gate_for(pool, provider).await;
    let claimed_email = if gate.adopt_email {
        profile.email.as_ref().map(|e| e.to_lowercase())
    } else {
        None
    };
    let email = match claimed_email {
        Some(normalized) if port.email_admissible_and_free(pool, &normalized).await? => {
            Some(normalized)
        }
        _ => None,
    };
    Ok(port
        .register_user(pool, &username, email.as_deref())
        .await?)
}

#[cfg(test)]
mod refresh_binding_tests {
    use super::*;

    struct MockProvider;
    struct NoopSecretBox;

    impl OAuthSecretBox for NoopSecretBox {
        fn seal(&self, _k: &str, _p: &str, plain: &str) -> Result<Vec<u8>, String> {
            Ok(plain.as_bytes().to_vec())
        }
        fn unseal(&self, _k: &str, _p: &str, cipher: &[u8]) -> Result<String, String> {
            String::from_utf8(cipher.to_vec()).map_err(|e| e.to_string())
        }
        fn rotate(&self, _o: &str, _n: &str, _p: &str, cipher: &[u8]) -> Result<Vec<u8>, String> {
            Ok(cipher.to_vec())
        }
    }

    #[async_trait::async_trait]
    impl OAuthProvider for MockProvider {
        fn id(&self) -> &str {
            "github"
        }
        fn scope(&self) -> &str {
            "read:user"
        }
        fn persists_access_token(&self) -> bool {
            true
        }
        fn authorize_url(
            &self,
            _c: &ProviderCredentials,
            _s: &str,
            _r: Option<&str>,
            _p: Option<&str>,
        ) -> String {
            String::new()
        }
        async fn exchange(
            &self,
            _h: &reqwest::Client,
            _c: &ProviderCredentials,
            _code: &str,
            _r: Option<&str>,
            _p: Option<&str>,
        ) -> Result<OAuthToken, OAuthError> {
            unreachable!()
        }
        async fn refresh(
            &self,
            _h: &reqwest::Client,
            _c: &ProviderCredentials,
            refresh: &str,
        ) -> Result<OAuthToken, OAuthError> {
            assert_eq!(refresh, "refresh-old");
            Ok(OAuthToken {
                access_token: "access-new".into(),
                refresh_token: Some("refresh-new".into()),
                expires_in: Some(3600),
                scope: Some("read:user".into()),
            })
        }
        async fn profile(
            &self,
            _h: &reqwest::Client,
            _c: &ProviderCredentials,
            _t: &str,
        ) -> Result<OAuthProfile, OAuthError> {
            unreachable!()
        }
    }

    async fn pool() -> SqlitePool {
        let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
        sqlx::raw_sql(include_str!("../../../db/schema_baseline.sql"))
            .execute(&pool)
            .await
            .unwrap();
        pool
    }

    #[tokio::test]
    async fn refresh_uses_stored_refresh_token_and_rotates_it() {
        let pool = pool().await;
        let secret = "master-key";
        binding_token::store(
            &pool,
            "u1",
            "github",
            &binding_token::BindingToken {
                access_token: "access-old".into(),
                refresh_token: Some("refresh-old".into()),
                expires_at: Some(1),
                scope: "read:user".into(),
                provider_account_id: "42".into(),
            },
            secret,
            10,
        )
        .await
        .unwrap();
        let mut creds = HashMap::new();
        creds.insert(
            "github".to_string(),
            ProviderCredentials::new("client", "secret"),
        );
        let registry = OAuthRegistry::new(
            reqwest::Client::new(),
            Arc::new(NoopSecretBox),
            vec![Arc::new(MockProvider)],
            creds,
        )
        .with_master_key(secret);
        let access = registry
            .refresh_binding_token(&pool, "u1", "github")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(access, "access-new");
        let stored = binding_token::load(&pool, "u1", "github", secret)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(stored.access_token, "access-new");
        assert_eq!(stored.refresh_token.as_deref(), Some("refresh-new"));
        assert_eq!(stored.provider_account_id, "42");
        assert!(stored.expires_at.unwrap() > 10);
    }

    #[tokio::test]
    async fn no_refresh_token_is_not_an_error() {
        let pool = pool().await;
        binding_token::store(
            &pool,
            "u1",
            "github",
            &binding_token::BindingToken {
                access_token: "access-old".into(),
                refresh_token: None,
                expires_at: None,
                scope: String::new(),
                provider_account_id: "42".into(),
            },
            "master-key",
            10,
        )
        .await
        .unwrap();
        let registry = OAuthRegistry::new(
            reqwest::Client::new(),
            Arc::new(NoopSecretBox),
            vec![Arc::new(MockProvider)],
            HashMap::new(),
        )
        .with_master_key("master-key");
        assert!(registry
            .refresh_binding_token(&pool, "u1", "github")
            .await
            .unwrap()
            .is_none());
    }
}
