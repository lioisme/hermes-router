//! 鉴权管线唯一实现(APOGEE_V1 D4,不变量 V6)。
//!
//! * [`authenticate`] —— JWT access:验签 → 用户行 → is_active → `ver`
//!   即时登出比对;**网关与 iam 共享此单实现**(iam 旧手解臂物理删除)。
//! * [`resolve`] —— 全管线:JWT ∥ `Bearer {prefix}-…` API 密钥分流
//!   (PORTAL_V3 D10 三段结构判定),成功后写 [`crate::ResolvedUser`] 请求扩展。
//!
//! 呈现层信封映射:api 经 `From<ResolveError> for GatewayError` 映官方
//! 信封;iam 按 [`AuthFailure`] kind 重映射自有文案(PLATINUM_V1 D2 腿 b:
//! 本 crate 方言中立,零业务 wire 依赖;密钥查表经凭据端口注入,零业务表 SQL)。

use std::sync::Arc;

use axum::http::header::AUTHORIZATION;
use axum::http::request::Parts;
use axum::http::StatusCode;
use hermes_core_data::TimeStamp;
use hermes_core_primitives::crypto::redact_key;
use hermes_router_identity_types::store::UserRow;

use crate::credentials::api_key_hash;
use crate::error::{AuthError, ResolveError};
use crate::extractors::ResolvedUser;
use crate::state::HttpAuth;

/// 缺省稳定码(与官方 invalid_api_key 同值;非专属 kind 的失败统一此码)。
const CODE_INVALID_API_KEY: &str = "invalid_api_key";

/// 鉴权失败语义(kind 与文案解耦;呈现层各自映射信封)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthFailure {
    /// 无 Bearer 凭证
    MissingBearer,
    /// JWT 验签失败(过期/篡改/算法)
    BadJwt,
    /// 密钥用于非 /v1 管理面(PORTAL_V1:密钥不得自举管理账户)
    ApiKeyNotAllowed,
    /// 密钥存在但已停用(401 `api_key_disabled`)
    ApiKeyDisabled,
    /// 密钥不存在/无效
    ApiKeyRejected,
    /// 用户行不存在(令牌指向已删用户)
    UserMissing,
    /// 用户被停用
    Disabled,
    /// 会话已吊销(`ver` ≠ `users.token_version`,V6 即时登出)
    Revoked,
}

impl AuthFailure {
    /// kind → 稳定码(网关信封与 iam 信封共用语义源;`None` = 无 code 字段值)。
    pub fn code(self) -> &'static str {
        match self {
            Self::ApiKeyDisabled => "api_key_disabled",
            Self::Disabled => "account_disabled",
            Self::Revoked => "session_revoked",
            _ => CODE_INVALID_API_KEY,
        }
    }

    /// kind → HTTP 状态(全部 401;403 场景由 AdminContext 显式构造)。
    pub fn status(self) -> StatusCode {
        StatusCode::UNAUTHORIZED
    }
}

fn err(kind: AuthFailure, message: impl Into<String>) -> ResolveError {
    ResolveError::Auth(AuthError::new(
        kind.status(),
        kind,
        message,
        Some(kind.code().to_string()),
    ))
}

/// 官方口径固定英文文案(PLATINUM_V1 D2 起 = 关节自有字符串常量,经
/// 呈现层映射进各方言信封;脱敏单源 `shared::crypto::redact_key`)。
fn msg_missing_api_key() -> String {
    "You didn't provide an API key. You need to provide your API key in an \
     Authorization header using Bearer auth (i.e. Authorization: Bearer YOUR_KEY)."
        .to_string()
}

fn msg_invalid_api_key(redacted: &str) -> String {
    format!(
        "Incorrect API key provided: {}. You can find your API key at \
         https://platform.openai.com/account/api-keys.",
        redact_key(redacted)
    )
}

/// JWT 三段结构判定(PORTAL_V3 D10):标准 compact serialization =
/// 三段 base64url 以 `.` 分隔且各段非空;API 密钥体为 base64url **无 '.'**。
pub fn looks_like_jwt(token: &str) -> bool {
    let mut it = token.split('.');
    let (h, p, s) = (
        it.next().unwrap_or(""),
        it.next().unwrap_or(""),
        it.next().unwrap_or(""),
    );
    it.next().is_none()
        && !h.is_empty()
        && !p.is_empty()
        && !s.is_empty()
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

/// 请求 Parts 提取 Bearer(PORTAL 口径:`Bearer `/`bearer ` 双前缀)。
///
/// SELENIUM_V1 D8(R7,业主令⑦):凭证**载体**在关节内扩两枚 —— Google Gemini
/// 官方 SDK 不发 `Authorization`,而是 `x-goog-api-key` 头或 `?key=` 查询串。
/// UNBITRIUM_V1 D1(第一百二十四次业主令①):再扩一枚 Anthropic 官方载体
/// `x-api-key` —— Anthropic SDK / Claude Code 默认只发该头,不认 Bearer;
/// 缺此腿时 `/v1/messages` 对标准客户端恒 401。
/// 扩在唯一实现里 ⇒ AP1「本 crate 是唯一读鉴权材料之处」不破(不是另起第二腿);
/// 载体之后的验签/存在性/启停/`token_version` 全管线**一字不改** ⇒ 四协议腿
/// 同权(V180:无例外腿)。
/// ⚠ `?key=` 会进上游访问日志(URL 参与),属厂商惯例的既成风险;
/// 建议客户端优先用头,服务端自身零日志泄漏(键值永不入日志)。
///
/// 查询串值**不做**百分号解码:本站凭证 = JWT(`.`/`-`/`_`)与 `sk-…` 密钥体
/// (字母数字),两者在 URL 里天然逐字出现;真要传 `%` 的载体请走头。
pub fn bearer_from_parts(parts: &Parts) -> Option<&str> {
    authorization_bearer(&parts.headers)
        .or_else(|| parts.headers.get("x-api-key").and_then(|v| v.to_str().ok()))
        .or_else(|| {
            parts
                .headers
                .get("x-goog-api-key")
                .and_then(|v| v.to_str().ok())
        })
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .or_else(|| {
            parts
                .uri
                .query()
                .unwrap_or_default()
                .split('&')
                .find_map(|pair| pair.strip_prefix("key="))
                .map(str::trim)
                .filter(|t| !t.is_empty())
        })
}

/// `Authorization` 头的 Bearer 位(PORTAL 口径:`Bearer `/`bearer ` 双前缀)。
fn authorization_bearer(headers: &axum::http::HeaderMap) -> Option<&str> {
    headers
        .get(AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| {
            v.strip_prefix("Bearer ")
                .or_else(|| v.strip_prefix("bearer "))
        })
}

/// HeaderMap 提取 Bearer(iam 口径:严格 `Bearer ` 前缀)。
pub fn bearer_from_headers(headers: &axum::http::HeaderMap) -> Option<&str> {
    headers
        .get(AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(str::trim)
        .filter(|t| !t.is_empty())
}

/// epoch 秒(R13:仅 UTC 纪元整数,零本地时区轨道)。
pub fn now_epoch() -> TimeStamp {
    // TG05/D1:取时钟恒走全程序唯一取时钟点(shared::time),本薄壳只保留
    // TimeStamp 载体语义(存储形态 = epoch 秒 INTEGER)。
    TimeStamp(hermes_core_primitives::time::now_epoch())
}

/// JWT access 鉴权单实现(V6):验签 → 用户存在 → 停用 → `ver` 即时登出。
pub async fn authenticate(auth: &HttpAuth, token: &str) -> Result<Arc<UserRow>, ResolveError> {
    Ok(authenticate_bound(auth, token, |_, _| ()).await?.0)
}

/// Attach revocation listeners after signature verification, before reading either row.
pub async fn authenticate_bound<T>(
    auth: &HttpAuth,
    token: &str,
    bind: impl FnOnce(&str, &str) -> T,
) -> Result<(Arc<UserRow>, i64, T), ResolveError> {
    let claims = auth
        .jwt
        .verify_access(token)
        .map_err(|_| err(AuthFailure::BadJwt, msg_invalid_api_key(token)))?;
    let binding = bind(&claims.sub, &claims.sid);
    // RECTIFY_V3 P6:sub 即派生 UUIDv7 文本;旧整数 sub 令牌查无此行 →
    // 统一「用户不存在」401(零兼容,强制重登)。
    // CURIUM D6(CU-14):用户行缓存读(纪元整代失效 = 停用/吊销即时;30s TTL 兜底)
    let user = auth
        .cached_user(&claims.sub)
        .await?
        .ok_or_else(|| err(AuthFailure::UserMissing, msg_invalid_api_key("user")))?;
    if user.is_active == 0 {
        return Err(err(
            AuthFailure::Disabled,
            "account disabled; contact your administrator",
        ));
    }
    // APOGEE_V1 D4.4(不变量 V6):access 快照 `ver` 与当前 token_version
    // 不符 → 会话已吊销(改密/强制登出/revoke-sessions 零滞后全网生效)。
    if claims.ver != user.token_version {
        return Err(err(AuthFailure::Revoked, "session revoked"));
    }
    // 2026-12-13 业主令⑨:逐会话实体。JWT 携 `sid`;行被吊销/过期/换主
    // 即拒。缓存以 auth_epoch 即时失效(单进程/单库部署)。
    let now = hermes_core_primitives::time::now_epoch();
    let session = auth
        .cached_session(&claims.sid)
        .await?
        .ok_or_else(|| err(AuthFailure::Revoked, "session revoked"))?;
    if session.user_id != user.id || session.revoked_at.is_some() || session.expires_at <= now {
        return Err(err(AuthFailure::Revoked, "session revoked"));
    }
    Ok((user, claims.exp.min(session.expires_at), binding))
}

/// 全管线鉴权:`allow_api_key` 决定是否接受密钥凭证;两路径共享
/// [`authenticate`] 的存在性/启停/会话校验。成功返回
/// `(user_id, api_key_id, 用户行)` 并写入 [`ResolvedUser`] 请求扩展
/// (HARDEN T2.3:AdminContext 复用免二查)。
pub async fn resolve(
    auth: &HttpAuth,
    parts: &mut Parts,
    allow_api_key: bool,
) -> Result<(String, Option<i64>, Arc<UserRow>), ResolveError> {
    let token = bearer_from_parts(parts)
        .ok_or_else(|| err(AuthFailure::MissingBearer, msg_missing_api_key()))?;
    let (user_id, api_key_id) = if looks_like_jwt(token) {
        // JWT 路径:authenticate 内部即 V6 全校验
        let user = authenticate(auth, token).await?;
        parts.extensions.insert(ResolvedUser(user.clone()));
        return Ok((user.id.clone(), None, user));
    } else {
        // PORTAL_V3 D10:非 JWT 结构 → API 密钥路径(哈希查表与前缀无关);
        // allow_api_key=false 恒拒(密钥不得用于账户管理面)。
        if !allow_api_key {
            return Err(err(
                AuthFailure::ApiKeyNotAllowed,
                "API keys are only accepted on /v1 gateway endpoints; use a Bearer JWT for account management.",
            ));
        }
        // PLATINUM_V1 D2(接缝 J-4):查表/停用判定/心跳经凭据端口,本 crate
        // 零业务表 SQL;连接面 = 关节持有池,实现方无状态。
        let lookup = auth.credential_lookup();
        let hash = api_key_hash(token);
        // CURIUM D6(CU-14):密钥缓存读(哈希负缓存;纪元失效 = 轮换/启停/删除即时)
        let Some(key) = auth.cached_active_key(&hash).await? else {
            // RECTIFY_V1 D5:hash 命中但停用 → 401 api_key_disabled
            // (稳定 code 供前端本地化);否则通用 401,不泄露存在性。
            if lookup.exists_by_hash_disabled(&auth.pool, &hash).await? {
                // ORION_V1 D14:文案 settings 化(code/type 不变);PLATINUM D2
                // 起渲染属主 = 网关实现方(业务键属主,D8 注册制收口)
                let message = lookup.disabled_message(&auth.pool).await;
                return Err(err(AuthFailure::ApiKeyDisabled, message));
            }
            return Err(err(AuthFailure::ApiKeyRejected, msg_invalid_api_key(token)));
        };
        // 节流更新 last_used_at(失败不影响调用)
        if let Err(e) = lookup
            .touch_last_used(&auth.pool, key.id, now_epoch())
            .await
        {
            tracing::debug!(error = %e, "failed to update api key last_used_at");
        }
        (key.user_id, Some(key.id))
    };
    // 密钥路径同样过 V6 校验(用户存在 + 停用全局拒绝;ver 校验不适用 =
    // 密钥无会话态,token 非 JWT 无 ver 声明)
    let user = auth
        .cached_user(&user_id)
        .await?
        .ok_or_else(|| err(AuthFailure::UserMissing, msg_invalid_api_key("user")))?;
    if user.is_active == 0 {
        return Err(err(
            AuthFailure::Disabled,
            "account disabled; contact your administrator",
        ));
    }
    parts.extensions.insert(ResolvedUser(user.clone()));
    Ok((user_id, api_key_id, user))
}
