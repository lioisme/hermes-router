//! hermes-router-account — 账号身份领域组件(RECTIFY_V3 D7;PORTAL_V3 D1/D2/D6 扩展)。
//!
//! 与业务(网关/计费/路由)**最大程度解耦**的独立身份基座:
//! * [`store`]:users 表仓储(纯 SQL,无网关类型)—— UNHEXQUADIUM TH-WP-07 起
//!   原语住 `hermes-router-identity-types`,此处 re-export 保持调用点路径零改动;
//! * [`password`]:Argon2id 哈希/校验(含登录时序均衡 dummy 哈希);
//! * [`jwt`]:access/refresh 签发与验签(refresh jti 单次使用 + ver 快照)——
//!   同上,原语住 `hermes-router-identity-types`;
//! * [`verification`]:邮箱验证码原语(6 位 OTP/SHA-256 存储/单次消费/限频/attempts);
//! * [`reserved`]:保留用户名仓储(NOCASE 比较);
//! * [`mailer`]:发件端口 `Mailer` trait(`send_code`)+ minijinja HTML 模板 +
//!   `PoolMailer` 适配(传输委托 hermes-router-mailer 通用发送池);
//! * [`templates`]:邮件模板集仓储与运行时覆盖(ORBIT_V1 D1/D2)——
//!   多套自定义模板单集生效,槽位级回落内置默认,写后热重建;
//!
//! 约束:本 crate **禁依赖** axum/网关类型(BP §3.2 foundation 层纯净;
//! constitution_audit C1/C11 同源纪律)。HTTP 呈现层见 `rust/interface/iam`。

pub mod admin_events;
pub mod email_policy;
pub mod mail_outbox;
pub mod mailer;
pub mod oauth_port;
pub mod password;
pub mod reserved;
pub mod senders;
pub mod session_guard;
pub mod settings;
pub mod templates;
pub mod validation;
pub mod verification;

// UNHEXQUADIUM_V1 TH-WP-07:身份原语(store/jwt)下沉 hermes-router-identity-types
// (鉴权关节 http-auth 零 account 依赖的可集成形态);模块名经 re-export 保持
// `account::store::*` / `account::jwt::*` 调用点形态零改动,单一事实源不动。
pub use hermes_router_identity_types::jwt;
pub use hermes_router_identity_types::store;

/// 领域错误:身份组件内部错误的最小闭包(不携带 HTTP 语义,
/// 由呈现层映射为稳定 code)。
#[derive(Debug, thiserror::Error)]
pub enum AccountError {
    #[error("db error: {0}")]
    Db(#[from] sqlx::Error),
    #[error("token invalid: {0}")]
    TokenInvalid(String),
    #[error("refresh token expired")]
    TokenExpired,
    #[error("password hashing error")]
    Password,
    #[error("mail delivery failed: {0}")]
    Mail(String),
    /// OBSIDIAN_V1 D5:设置预置行缺失/值非法(呈现层映射 500
    /// `config_unavailable`;读取层不再有代码缺省回落位)。
    #[error("config error: {0}")]
    Config(#[from] settings::ConfigError),
}

pub type AccountResult<T> = Result<T, AccountError>;

impl From<hermes_router_identity_types::JwtError> for AccountError {
    /// TH-WP-07:JWT 原语中性错误 → 领域错误(`?` 链兼容;变体语义逐字等值)。
    fn from(e: hermes_router_identity_types::JwtError) -> Self {
        match e {
            hermes_router_identity_types::JwtError::Invalid(m) => Self::TokenInvalid(m),
            hermes_router_identity_types::JwtError::Expired => Self::TokenExpired,
        }
    }
}
