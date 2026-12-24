//! 状态、错误信封与跨流程公共辅助(TERRA_V1 D7:自 `lib.rs` 逐字节平移,零行为变化)。
//!
//! `IamState` = 呈现层依赖的最小闭包(不携带网关类型);`IamError` = 唯一错误
//! 信封(V11 稳定 code 由它发射);其余为注册/登录/验证码/资料/OAuth 五条流程
//! 共用的取数、门禁与限流辅助。

use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::Json;
use hermes_router_account::email_policy;
use hermes_router_account::jwt::JwtService;
use hermes_router_account::mailer::Locale;
use hermes_router_account::mailer::Mailer;
use hermes_router_account::password;
use hermes_router_account::settings;
use hermes_router_account::store;
use hermes_router_account::AccountError;
use std::sync::Arc;
/// 邮箱准入门错误 → IAM 错误(OBSIDIAN_V1 D5:违规 = 400 稳定 code 单源
/// (MERIDIAN D8 六插桩共用映射);预置不可读 = 500 `config_unavailable`,
/// 不再被伪装成「策略未配置」)。
pub(crate) fn email_violation(v: email_policy::EmailGuardError) -> IamError {
    match v {
        email_policy::EmailGuardError::Violation(v) => {
            err(StatusCode::BAD_REQUEST, v.code(), v.message())
        }
        email_policy::EmailGuardError::Policy(e) => {
            err(StatusCode::INTERNAL_SERVER_ERROR, e.code(), e.to_string())
        }
    }
}

/// APOGEE_V1 D4:`http-auth::ClientIp` / `TrustedPeer` 提取器在 iam 测试装配
/// (S = IamState)下的状态投影;生产路由 S = 网关 AppState 由 api 侧投影。
impl axum::extract::FromRef<IamState> for hermes_router_http_auth::HttpAuth {
    fn from_ref(iam: &IamState) -> Self {
        iam.auth.clone()
    }
}

/// 读取主密钥副本，锁守卫在函数内释放，避免跨 `.await` 持有。
pub(crate) fn master_key_of(iam: &IamState) -> String {
    iam.master_key.read().as_str().to_owned()
}

/// IAM 状态:呈现层依赖的最小闭包(不携带网关类型)。
#[derive(Clone)]
pub struct IamState {
    pub pool: sqlx::SqlitePool,
    pub jwt: JwtService,
    pub mailer: Arc<dyn Mailer>,
    // APOGEE_V1 D4.3:access TTL 改由 settings 键逐请求读取(issue_tokens),
    // 原 `access_ttl_secs` 构造快照字段退役(env `JWT_ACCESS_TTL` 同步退役)。
    /// AURUM_V1 D8:OAuth 注册表(inventory 收集 + env 凭据;测试可注入 mock)
    pub oauth: std::sync::Arc<hermes_router_oauth::OAuthRegistry>,
    /// FORGE_V1 D7:用户域端口(建号/策略面;账号域实现注入)
    pub oauth_port: std::sync::Arc<dyn hermes_router_oauth::port::OAuthAccountPort>,
    /// production 部署形态 → OAuth cookie 追加 Secure
    pub cookie_secure: bool,
    /// APOGEE_V1 D4:统一鉴权关节(真实 IP 信任边界 + JWT 验签管线与网关
    /// 同一实例投影;iam 旧手解臂与同构 ClientIp 壳物理退役)
    pub auth: hermes_router_http_auth::HttpAuth,
    /// HARMONY_V1 D9:auth 面 per-IP 节流器(login/register/password/oauth 共用;
    /// 阈值单源 settings `auth_rate_limit_rpm`,0 = 不限)
    pub auth_rate: hermes_core_primitives::ratelimit::RateLimiter<String>,
    /// HARMONY_V1 D7 + PINNACLE_V1 D2:显式对外基址覆盖位。Some → redirect_uri
    /// 锁定 `{base}/auth?provider={id}`(单线路);None → 随当前访问域派生
    /// (受信 XFH/Host,多线路);均无合法来源 = 不携带(GitHub 登记回调兜底,
    /// Google 等强制平台须配置)。
    pub public_base_url: Option<Arc<String>>,
    /// OGANESSON_V1 T2.3:控制台/前端对外基址。Some → OAuth `redirect_uri` 落
    /// 前端域(`{console}/auth?provider={id}`);None → 回落 `public_base_url`。
    pub console_base_url: Option<Arc<String>>,
    /// TUNGSTEN_V1 D4/D2:主密钥热换持位(AppState 同一 Arc 投影)——
    /// OAuth state 行内 PKCE verifier 密封(AAD `hermes-router:oauthstate:{hash}`)。
    /// V86(到期判定单执行点)由持久化 `oauth_states` 表的行级 TTL 承担。
    pub master_key: std::sync::Arc<parking_lot::RwLock<zeroize::Zeroizing<String>>>,
}

impl IamState {
    /// OAuth 回调基址:控制台基址优先(前后端分域时回调落前端域),
    /// 否则用 `public_base_url`;两者皆空 = 随访问域派生。
    pub fn oauth_base_override(&self) -> Option<&str> {
        self.console_base_url
            .as_deref()
            .map(String::as_str)
            .or_else(|| self.public_base_url.as_deref().map(String::as_str))
    }
}

/// 装配错误(呈现层稳定 code:前端据此精确本地化)。
#[derive(Debug, thiserror::Error)]
pub enum IamError {
    #[error("account error: {0}")]
    Account(#[from] AccountError),
    #[error("{code}: {message}")]
    Coded {
        status: StatusCode,
        code: &'static str,
        message: String,
    },
    /// HARMONY_V1 D9:auth 面节流命中(429 + Retry-After;信封 code
    /// `rate_limit_exceeded`,与网关推理限流同形态)。
    /// APOGEE_V1 D5(AP9):message = settings `error_auth_rate_limit` 渲染
    /// (每请求读库,管理员改文案即时生效;缺省 = 标准英文)。
    /// STACK_V1 S3.1:limit = 本窗生效限额(X-RateLimit-Limit 头来源)。
    #[error("rate limited: retry after {retry_after}s")]
    RateLimited {
        message: String,
        retry_after: u64,
        limit: i64,
    },
}

impl IntoResponse for IamError {
    fn into_response(self) -> Response {
        match self {
            // 认证族:统一 401 OpenAI 形信封(与网关 auth 现契约逐字对齐)
            IamError::Account(AccountError::TokenExpired) => coded(
                StatusCode::UNAUTHORIZED,
                "refresh_expired",
                "refresh token expired",
            ),
            IamError::Account(AccountError::TokenInvalid(m)) => {
                coded(StatusCode::UNAUTHORIZED, "refresh_invalid", &m)
            }
            // 发码限频(verification::issue):429 稳定 code
            IamError::Account(AccountError::Mail(m))
                if m.contains("rate limit") || m.contains("limit exceeded") =>
            {
                coded(StatusCode::TOO_MANY_REQUESTS, "email_resend_limited", &m)
            }
            // 发送池为空(未配置发件邮箱):503(POOL_V3 D9 fail-closed)
            IamError::Account(AccountError::Mail(m)) if m.contains("no mail sender") => coded(
                StatusCode::SERVICE_UNAVAILABLE,
                "email_not_configured",
                "no mail sender configured",
            ),
            IamError::Account(AccountError::Config(e)) => {
                tracing::error!(error = %e, "preset setting unreadable on auth surface");
                coded(StatusCode::INTERNAL_SERVER_ERROR, e.code(), &e.to_string())
            }
            IamError::Account(e) => coded(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                &e.to_string(),
            ),
            IamError::Coded {
                status,
                code,
                message,
            } => coded(status, code, &message),
            IamError::RateLimited {
                message,
                retry_after,
                limit,
            } => {
                let mut resp = coded(
                    StatusCode::TOO_MANY_REQUESTS,
                    "rate_limit_exceeded",
                    &message,
                );
                if let Ok(v) = axum::http::HeaderValue::from_str(&retry_after.to_string()) {
                    resp.headers_mut()
                        .insert(axum::http::header::RETRY_AFTER, v);
                }
                // STACK_V1 S3.1:X-RateLimit-Limit/Remaining/Reset(P3 行业约定;
                // Remaining = 0,Reset = 最老记录出窗 epoch 秒下界)
                {
                    let headers = resp.headers_mut();
                    if let Ok(v) = axum::http::HeaderValue::from_str(&limit.to_string()) {
                        headers.insert(axum::http::HeaderName::from_static("x-ratelimit-limit"), v);
                    }
                    headers.insert(
                        axum::http::HeaderName::from_static("x-ratelimit-remaining"),
                        axum::http::HeaderValue::from_static("0"),
                    );
                    let reset = hermes_core_primitives::time::now_epoch()
                        + i64::try_from(retry_after).unwrap_or(i64::MAX);
                    if let Ok(v) = axum::http::HeaderValue::from_str(&reset.to_string()) {
                        headers.insert(axum::http::HeaderName::from_static("x-ratelimit-reset"), v);
                    }
                }
                resp
            }
        }
    }
}

/// iam 错误信封 `type` 按状态分类(HARMONY_V1 F28:对齐 OpenAI 错误类型体系,
/// 不再恒 `invalid_request_error`;code 面不变,前端按 code 本地化零影响)。
fn error_type(status: StatusCode) -> &'static str {
    if status == StatusCode::UNAUTHORIZED {
        "authentication_error"
    } else if status == StatusCode::TOO_MANY_REQUESTS {
        "rate_limit_error"
    } else if status.is_server_error() {
        "api_error"
    } else {
        "invalid_request_error"
    }
}

pub(crate) fn coded(status: StatusCode, code: &'static str, message: &str) -> Response {
    // CURIUM CU-21:封套构造单点 = shared::openai_error_envelope(与网关同构)
    (
        status,
        Json(
            hermes_core_ai_lexicon::message_template::openai_error_envelope(
                message,
                error_type(status),
                None,
                Some(code),
            ),
        ),
    )
        .into_response()
}

pub(crate) type IamResult<T> = Result<T, IamError>;

impl From<sqlx::Error> for IamError {
    fn from(e: sqlx::Error) -> Self {
        IamError::Account(AccountError::Db(e))
    }
}

/// OBSIDIAN_V1 D5:设置预置不可读 → 500 + 稳定 code `config_unavailable`
/// (读取层已无代码缺省位,配置故障必须可辨)。
impl From<hermes_router_identity_types::JwtError> for IamError {
    /// TH-WP-07:JWT 原语中性错误直映(经 Account 变体保持既有 coded 语义零变化)。
    fn from(e: hermes_router_identity_types::JwtError) -> Self {
        Self::from(AccountError::from(e))
    }
}

impl From<settings::ConfigError> for IamError {
    fn from(e: settings::ConfigError) -> Self {
        match e {
            settings::ConfigError::Db(inner) => Self::from(inner),
            other => {
                let code = other.code();
                err(StatusCode::INTERNAL_SERVER_ERROR, code, other.to_string())
            }
        }
    }
}

pub(crate) fn err(status: StatusCode, code: &'static str, message: impl Into<String>) -> IamError {
    IamError::Coded {
        status,
        code,
        message: message.into(),
    }
}

#[derive(Debug, serde::Serialize)]
pub(crate) struct TokenPair {
    pub(crate) access_token: String,
    pub(crate) refresh_token: String,
    pub(crate) token_type: &'static str,
    pub(crate) expires_in: i64,
}

/// 按用户名或邮箱定位用户(login/resend/验证码流共用)。
pub(crate) async fn find_by_identifier(
    pool: &sqlx::SqlitePool,
    identifier: &str,
) -> Result<Option<store::UserRow>, sqlx::Error> {
    if identifier.contains('@') {
        store::find_by_email(pool, identifier).await
    } else {
        store::find_by_username(pool, identifier).await
    }
}

/// email_enabled 门禁(PORTAL_V3:全发码路径统一;关 → 503 email_disabled)。
pub(crate) async fn ensure_email_enabled(iam: &IamState) -> IamResult<()> {
    if !settings::email_enabled(&iam.pool).await? {
        return Err(err(
            StatusCode::SERVICE_UNAVAILABLE,
            "email_disabled",
            "email capability is disabled",
        ));
    }
    Ok(())
}

/// 语种归一:唯一判定在 `account::mailer::Locale::resolve`(不变量 V77
/// 「缺省语种单源」)。旧实现在此另写了一支「缺值落中文」的回落,而解析器
/// 自身缺值落英文 ⇒ 同一请求经两条腿可发出两种语种的邮件。
pub(crate) fn locale_of(headers: &HeaderMap) -> Locale {
    Locale::resolve(
        headers
            .get(axum::http::header::ACCEPT_LANGUAGE)
            .and_then(|v| v.to_str().ok()),
    )
}

/// JWT 鉴权(access;sub = UUIDv7 文本;停用账号拒绝)。
pub(crate) async fn require_user(iam: &IamState, headers: &HeaderMap) -> IamResult<store::UserRow> {
    // APOGEE_V1 D4:鉴权管线单实现 —— 旧手解臂(verify_access + 用户行 +
    // is_active + ver 比对)物理删除,改呼 `http-auth::authenticate`(V6);
    // 呈现层按 kind 映射自有文案信封(历史契约逐字保持)。
    let token = hermes_router_http_auth::core::bearer_from_headers(headers).ok_or_else(|| {
        err(
            StatusCode::UNAUTHORIZED,
            "invalid_credentials",
            "missing bearer token",
        )
    })?;
    let user = hermes_router_http_auth::core::authenticate(&iam.auth, token)
        .await
        .map_err(|e| match e {
            hermes_router_http_auth::ResolveError::Db(e) => e.into(),
            hermes_router_http_auth::ResolveError::Auth(a) => match a.kind {
                hermes_router_http_auth::AuthFailure::BadJwt => err(
                    StatusCode::UNAUTHORIZED,
                    "invalid_credentials",
                    "invalid or expired access token",
                ),
                hermes_router_http_auth::AuthFailure::UserMissing
                | hermes_router_http_auth::AuthFailure::Disabled => err(
                    StatusCode::UNAUTHORIZED,
                    "invalid_credentials",
                    "account not found or disabled",
                ),
                hermes_router_http_auth::AuthFailure::Revoked => err(
                    StatusCode::UNAUTHORIZED,
                    "session_revoked",
                    "session revoked; sign in again",
                ),
                _ => err(
                    StatusCode::UNAUTHORIZED,
                    "invalid_credentials",
                    "missing bearer token",
                ),
            },
        })?;
    Ok(Arc::unwrap_or_clone(user))
}

/// 当前密码确认(改密/改名/换绑共用;失败 401 invalid_credentials)。
/// AURUM_V1 D8:无密码账号(`password_hash` 空串哨兵,OAuth-only)免当前密码
/// 确认 —— 密码通道不可用,JWT 会话即身份验证(首次设密/改名/换绑直达),
/// 一旦设密恢复强校验。
pub(crate) async fn verify_current_password(user: &store::UserRow, pwd: &str) -> IamResult<()> {
    if user.password_hash.is_empty() {
        return Ok(());
    }
    let ok = password::verify_password(pwd, &user.password_hash)
        .map_err(|_| IamError::from(AccountError::Password))?;
    if !ok {
        return Err(err(
            StatusCode::UNAUTHORIZED,
            "invalid_credentials",
            "current password is incorrect",
        ));
    }
    Ok(())
}

pub(crate) async fn issue_tokens(
    iam: &IamState,
    user: &store::UserRow,
    user_agent: &str,
    ip: &str,
) -> IamResult<TokenPair> {
    // APOGEE_V1 D4.3:TTL 逐请求读 settings 键(管理员可控;env 退役);
    // D4.4:access 携 `ver` = token_version 快照 → 验签侧即时登出(V6)。
    let access_ttl = hermes_router_account::settings::jwt_access_ttl_secs(&iam.pool)
        .await
        .unwrap_or(900);
    let refresh_ttl = hermes_router_account::settings::jwt_refresh_ttl_secs(&iam.pool)
        .await
        .unwrap_or(604_800);
    let now = hermes_core_primitives::time::now_epoch();
    let sid = hermes_router_identity_types::session_store::new_id();
    let jti = hermes_router_identity_types::session_store::new_id();
    hermes_router_identity_types::session_store::create(
        &iam.pool,
        &sid,
        &user.id,
        &jti,
        user_agent,
        ip,
        now,
        now + refresh_ttl,
    )
    .await?;
    let access = iam
        .jwt
        .issue_access(&user.id, user.token_version, &sid, access_ttl)?;
    let refresh = iam
        .jwt
        .issue_refresh(&user.id, user.token_version, &sid, &jti, refresh_ttl)?;
    Ok(TokenPair {
        access_token: access,
        refresh_token: refresh,
        token_type: "bearer",
        expires_in: access_ttl,
    })
}

/// auth 面 per-IP 滑窗节流(HARMONY_V1 D9):login/register/password/oauth
/// 共用;阈值单源 settings `auth_rate_limit_rpm`(0 = 不限,缺省 30);
/// 命中 → 429 `rate_limit_exceeded` + Retry-After。admin 不豁免(爆破面在
/// 凭据本身,与推理限流的 is_admin 豁免语义不同)。
pub(crate) async fn ensure_auth_rate(iam: &IamState, ip: &str) -> IamResult<()> {
    let limit = settings::auth_rate_limit_rpm(&iam.pool)
        .await
        .unwrap_or(settings::AUTH_RATE_LIMIT_RPM_DEFAULT);
    // 0 = 不限(原语 check_single_window 内零值守卫单源;此处短路省一次 await)
    if limit > 0 {
        if let Some(wait) = iam
            .auth_rate
            .check_single_window(ip.to_string(), limit as u32, 60)
            .await
        {
            // APOGEE_V1 D5(AP9):429 文案 settings 化(渲染单源 account::settings,
            // 与网关枢纽同一机制;每请求读库零缓存,改完即生效)
            let message = settings::rendered_error_message(
                &iam.pool,
                settings::KEY_ERROR_AUTH_RATE_LIMIT,
                &[("seconds", wait.to_string())],
            )
            .await;
            return Err(IamError::RateLimited {
                message,
                retry_after: wait,
                limit,
            });
        }
    }
    Ok(())
}

/// RUTHENIUM_V1 D11/V96:邀请守卫族 → 400(逐枚稳定码)。
/// 形态纪律 = 每臂一枚 `err(StatusCode::…, "字面量", …)`:码以**字面量**出现在
/// 发射点,`scripts/i18n_error_codes.mjs` 的采集臂 ③ 才看得见(元组中转形态对
/// 门禁不可见 ⇒ 五语 `errCodes` 漏配会静默把英文码喷到界面)。
pub(crate) fn invite_gate_error(e: hermes_router_invite::InviteError) -> IamError {
    match e {
        hermes_router_invite::InviteError::Invalid => err(
            StatusCode::BAD_REQUEST,
            "invite_invalid",
            "this invite code is not valid",
        ),
        hermes_router_invite::InviteError::Disabled => err(
            StatusCode::BAD_REQUEST,
            "invite_disabled",
            "this invite code is disabled",
        ),
        hermes_router_invite::InviteError::Expired => err(
            StatusCode::BAD_REQUEST,
            "invite_expired",
            "this invite code has expired",
        ),
        hermes_router_invite::InviteError::Exhausted => err(
            StatusCode::BAD_REQUEST,
            "invite_exhausted",
            "this invite code has no uses left",
        ),
        hermes_router_invite::InviteError::AlreadyUsed => err(
            StatusCode::BAD_REQUEST,
            "invite_already_used",
            "this account already has an inviter",
        ),
        hermes_router_invite::InviteError::SelfInvite => err(
            StatusCode::BAD_REQUEST,
            "invite_self",
            "you cannot redeem your own invite code",
        ),
        hermes_router_invite::InviteError::Db(e) => IamError::from(e),
    }
}
