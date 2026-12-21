//! OAuth 授权码登录(RFC 6749 §4.1;AURUM_V1 D8,TERRA_V1 D7:自 `lib.rs` 逐字节平移)。
//!
//! * state = 256-bit nonce,**双重提交 cookie**(HttpOnly/SameSite=Lax/10min
//!   单次消费)—— CSRF 防护零存储面;HARMONY_V1 F15:比较常量时间,成败一律
//!   单次消费(错误路径同步清除 cookie);
//! * login 模式:已绑身份即登录(停用门照查);未绑走自动建号
//!   (`oauth_signup_enabled` 总闸 + 用户名后缀策略,见 account::oauth;
//!   HARMONY_V1 D8:与密码注册门 `registration_enabled` 解耦,「停用站内
//!   注册、仅第三方注册」为可达态);
//! * link 模式:link/start 验当前密码后签发 link cookie,回调持有效 JWT 关联;
//! * OAuth 为独立登录通道:`login_password_enabled` 不拦;提供方已验证邮箱
//!   (email_verified=1)或无邮箱(ATLAS 豁免),邮箱验证门天然通过;
//! * HARMONY_V1 D7 + PINNACLE_V1 D2:redirect_uri base 优先取 `public_base_url`
//!   显式覆盖;未配置随当前访问域派生(对端受信 → Forwarded/X-Forwarded-Host+Proto,
//!   否则裸 Host),多线路天然可用(provider 侧须登记每线路回调);无任何
//!   合法来源 → 不携带(GitHub 登记回调兜底;Google 等强制平台须配置)。

use crate::state::{
    ensure_auth_rate, err, issue_tokens, require_user, verify_current_password, IamError,
    IamResult, IamState,
};
use axum::extract::Path;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::Json;
use hermes_router_account::settings;
use hermes_router_account::store;
use hermes_router_account::AccountError;
use hermes_router_oauth::LoginMode;
use hermes_router_oauth::OAuthError;
use hermes_router_oauth::OAuthProfile;
use hermes_router_oauth::OAuthProvider;
use hermes_router_oauth::ProviderCredentials;
use serde::Deserialize;
use serde_json::json;
/// HARMONY_V1 D7 + PINNACLE_V1 D2:redirect_uri 派生(纯函数,单元臂全覆盖)。
///
/// 优先级(业主拍板:回调地址随**当前访问域**,支持多线路部署):
/// 1. `public_base_url` Some = **显式覆盖锁定**(单线路部署既有语义不变);
/// 2. 无覆盖:直连对端命中 `trusted_proxies`(P2 信任边界,复用 `Cidr::matches`)
///    → 采纳 `X-Forwarded-Host` / RFC 7239 `Forwarded`(取首个带 host 的段)
///    + scheme 采纳 `X-Forwarded-Proto` / `Forwarded proto`;
/// 3. 裸 `Host` 头;
/// 4. 均无(含非法 authority 字符 / 空)→ None(GitHub 登记回调兜底;
///    Google 等强制平台须配置 `public_base_url`,部署文档注记)。
///
/// scheme **fail-safe 默认 https**(NEXUS_V2 D1,业主要求「禁止硬编码 HTTP」):
/// 仅受信代理显式声明 `proto=http` 才允许 http(本地调试);缺头 / 对端不受信
/// 一律 https —— 消灭无条件 http 回落,生产 HTTPS 部署不再因缺配置被
/// provider 以 redirect_uri 不匹配拒绝。
///
/// 返回 `(base, secure)` —— secure 判定 = 派生 scheme == https
/// (D2·R3 联动:双线路 http/https 混布时 state cookie 不再被浏览器丢弃)。
///
/// **单一派生位**:STRATUM_V1 D4 起上游凭据 OAuth(`api/upstream_oauth.rs::start` 的
/// `redirect_uri`)也走此式 —— 身份域与渠道域两套 OAuth 严格分域(V17),但「本次访问
/// 域是什么」是同一件与域无关的事,禁第二份实现。
pub fn resolve_oauth_base(
    public_base_url: Option<&str>,
    headers: &HeaderMap,
    peer_trusted: bool,
) -> Option<(String, bool)> {
    if let Some(base) = public_base_url.map(str::trim).filter(|s| !s.is_empty()) {
        let secure = base.starts_with("https://");
        return Some((base.trim_end_matches('/').to_string(), secure));
    }
    let header = |name: &str| {
        headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    // Host 来源:受信链优先(可多值,取最左),回落裸 Host 头
    let host = if peer_trusted {
        header("x-forwarded-host").or_else(|| forwarded_first(headers, "host"))
    } else {
        None
    }
    .or_else(|| header("host"));
    let host = valid_authority(host.as_deref())?;
    let scheme = if peer_trusted {
        match header("x-forwarded-proto")
            .or_else(|| forwarded_first(headers, "proto"))
            .as_deref()
        {
            // 仅受信代理显式声明才允许 http(内网线路/本地调试)
            Some("http") => "http",
            // 受信但缺头:fail-safe 默认 https
            _ => "https",
        }
    } else {
        // 对端不受信:恒 https
        "https"
    };
    Some((format!("{scheme}://{host}"), scheme == "https"))
}

/// RFC 7239 `Forwarded` 首段参数提取(`for=` 段不含 host/proto 则继续下一段;
/// 逐段健壮解析,坏段跳过 = PRISM D8 同纪律)。
fn forwarded_first(headers: &HeaderMap, param: &str) -> Option<String> {
    let raw = headers
        .get("forwarded")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    raw.split(',').find_map(|elem| {
        elem.split(';').find_map(|part| {
            let (k, v) = part.trim().split_once('=')?;
            (k.eq_ignore_ascii_case(param))
                .then(|| v.trim().trim_matches('"').to_string())
                .filter(|s| !s.is_empty())
        })
    })
}

/// authority 合法性:仅 `[A-Za-z0-9.\-:]`(域名/IP/端口),拒 scheme、路径、
/// 控制字符与注入面;空 → None。
fn valid_authority(raw: Option<&str>) -> Option<String> {
    let raw = raw?;
    let ok = !raw.is_empty()
        && raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b':'));
    ok.then(|| raw.to_string())
}

/// 从已派生 base 组装 redirect_uri(authorize 与 exchange 必须同值,
/// RFC 6749 §4.1.3 强制一致校验;目标 = 前端回调页 `/auth`,
/// provider 经 query 原样回传)。
fn redirect_uri_from_base(base: Option<&(String, bool)>, provider: &str) -> Option<String> {
    base.map(|(b, _)| format!("{b}/auth?provider={provider}"))
}

/// 常量时间字符串相等(HARMONY_V1 F15:state 比较防逐字节时序侧信道;
/// 长度早退不泄漏 —— state 恒 64 hex,长度非机密)。
fn constant_time_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    a.iter()
        .zip(b.iter())
        .fold(0u8, |acc, (x, y)| acc | (x ^ y))
        == 0
}

const OAUTH_STATE_COOKIE: &str = "tr_oauth";
const OAUTH_MODE_COOKIE: &str = "tr_oauth_mode";

fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    let raw = headers.get(axum::http::header::COOKIE)?.to_str().ok()?;
    raw.split("; ").find_map(|pair| {
        let (k, v) = pair.split_once('=')?;
        (k.trim() == name).then(|| v.trim().to_string())
    })
}

fn oauth_cookie(name: &str, value: &str, secure: bool, clear: bool, ttl_secs: i64) -> String {
    let max_age = if clear {
        "Max-Age=0".to_string()
    } else {
        format!("Max-Age={ttl_secs}")
    };
    let secure_flag = if secure { "; Secure" } else { "" };
    format!("{name}={value}; Path=/; HttpOnly; SameSite=Lax; {max_age}{secure_flag}")
}

/// state cookie TTL(settings `oauth_state_ttl_secs`,ZENITH_V1 D5;
/// 读取失败回落编译期缺省 600s,发码链路不因设置层抖动中断)。
async fn oauth_state_ttl(iam: &IamState) -> i64 {
    hermes_router_account::settings::oauth_state_ttl_secs(&iam.pool)
        .await
        .unwrap_or(600)
}

/// TUNGSTEN_V1 D4:cookie 收敛为**单枚不透明引用** = `sha256(state)`。
/// provider/mode/PKCE verifier/TTL 全部由服务端 `oauth_states` 行持有(唯一
/// 事实源);cookie 保留 = **登录 CSRF** 防线(回调 POST 必须来自发起登录的
/// 同一浏览器上下文 —— 攻击者把自己的 code+state 塞给受害者浏览器也无法完成
/// 换权,缺 cookie 即拒)。旧三段格式零兼容(与 SPECTRUM D8 同口径)。
fn state_cookie_value(state_hash: &str) -> String {
    state_hash.to_string()
}

fn with_cookies(resp: Response, cookies: &[String]) -> Response {
    let mut resp = resp;
    for c in cookies {
        if let Ok(v) = axum::http::HeaderValue::from_str(c) {
            resp.headers_mut().append(axum::http::header::SET_COOKIE, v);
        }
    }
    resp
}

/// 提供方解析(HARMONY_V1 F14 三态分码):未注册(声明面无)→ 404;
/// 已声明且 DB 启用位 = 0(管理员停用)→ 403 `oauth_provider_disabled`;
/// 已声明未停用但凭据缺失/解密失败 → 503 `oauth_provider_unconfigured`。
/// GRANITE_V1 D13:凭据为热重建快照的持有克隆(DB 装载,非 env 引用)。
fn resolve_provider(
    iam: &IamState,
    provider: &str,
) -> IamResult<(std::sync::Arc<dyn OAuthProvider>, ProviderCredentials)> {
    let Some(p) = iam.oauth.provider(provider) else {
        return Err(err(
            StatusCode::NOT_FOUND,
            "oauth_provider_not_found",
            "unknown oauth provider",
        ));
    };
    if iam.oauth.disabled(provider) {
        return Err(err(
            StatusCode::FORBIDDEN,
            "oauth_provider_disabled",
            "this sign-in provider is disabled by the administrator",
        ));
    }
    let Some(creds) = iam.oauth.credentials(provider) else {
        return Err(err(
            StatusCode::SERVICE_UNAVAILABLE,
            "oauth_provider_unconfigured",
            "provider credentials are not configured",
        ));
    };
    Ok((p, creds))
}

/// UNPENTENNIUM D1(业主令①):出参形态按 `login_mode` 分叉 —— Redirect =
/// authorize_url(既有契约,补 login_mode 便于前端单点分叉);Widget(Telegram
/// 等 bot 核验平台)= authorize_url 为 null,改携 bot_username 与显式 state
/// (前端据此装配官方 widget,载荷桥接既有 callback 的 `code` 参数)。
/// state 出参与 authorize_url 内嵌同源。OGANESSON_V1 T2.3:redirect 形态也把
/// state 交给前端(浏览器 nonce,跨源部署下三方 cookie 不可依赖);widget 形态
/// 原本就靠出参 state 装配官方 widget。
fn start_response_body(
    p: &dyn OAuthProvider,
    creds: &ProviderCredentials,
    url: String,
    nonce: &str,
) -> IamResult<serde_json::Value> {
    Ok(match p.login_mode() {
        LoginMode::Redirect => json!({
            "authorize_url": url,
            "login_mode": "redirect",
            "state": nonce,
        }),
        LoginMode::Widget => {
            let bot = creds.client_id.trim();
            if bot.is_empty() {
                return Err(err(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "oauth_provider_unconfigured",
                    "widget provider needs the bot username as the app id (client_id)",
                ));
            }
            json!({
                "authorize_url": serde_json::Value::Null,
                "login_mode": "widget",
                "bot_username": bot,
                "state": nonce,
            })
        }
    })
}

fn map_oauth_error(e: OAuthError) -> IamError {
    match e {
        OAuthError::Exchange(d) | OAuthError::Profile(d) => err(
            StatusCode::BAD_GATEWAY,
            "oauth_exchange_failed",
            format!("upstream oauth failure: {d}"),
        ),
        OAuthError::AlreadyLinked => err(
            StatusCode::CONFLICT,
            "oauth_already_linked",
            "this identity is already linked to another account",
        ),
        OAuthError::Db(e) => IamError::from(AccountError::Db(e)),
    }
}

/// POST /auth/oauth/{provider}/start:签发 state cookie + 授权 URL(login 模式)。
/// HARMONY_V1 D7 + PINNACLE_V1 D2:redirect_uri base 随当前访问域派生
/// (`public_base_url` 配置 = 显式锁定;否则 受信 XFH/Host),Secure 位同步派生。
pub(crate) async fn oauth_start(
    State(iam): State<IamState>,
    headers: HeaderMap,
    peer: crate::client_ip::TrustedPeer,
    ip: crate::client_ip::ClientIp,
    socket_peer: crate::client_ip::PeerIp,
    Path(provider): Path<String>,
) -> IamResult<Response> {
    // MEITNERIUM_V1 D2:执行面键与记录面值分离(unknown 回退 socket 对端)。
    ensure_auth_rate(&iam, ip.enforcement_key(&socket_peer.0)).await?;
    let (p, creds) = resolve_provider(&iam, &provider)?;
    // TUNGSTEN_V1 D4:state 持久化落表(`oauth_states`,单次消费 + TTL + provider
    // 绑定 + PKCE verifier 密文;进程内在途表退役)—— 重启不丢、多实例共享。
    // PKCE S256(OAuth 2.1):verifier 密文落行,challenge 随 URL 出站。
    let nonce = hermes_router_oauth::new_state();
    let verifier = hermes_router_oauth::new_pkce_verifier();
    let state_hash = hermes_core_primitives::crypto::sha256_hex(nonce.as_bytes());
    let base = resolve_oauth_base(iam.oauth_base_override(), &headers, peer.0);
    let url = p.authorize_url(
        &creds,
        &nonce,
        redirect_uri_from_base(base.as_ref(), &provider).as_deref(),
        Some(&verifier),
    );
    let resp = (
        StatusCode::OK,
        Json(start_response_body(p.as_ref(), &creds, url, &nonce)?),
    )
        .into_response();
    let ttl = oauth_state_ttl(&iam).await;
    let master_key = iam.master_key.read().clone();
    hermes_router_account::session_guard::issue_oauth_state(
        &iam.pool,
        &state_hash,
        &provider,
        "login",
        None,
        &verifier,
        &master_key,
        ttl,
        hermes_core_primitives::time::now_epoch(),
    )
    .await?;
    let secure = base.as_ref().map(|(_, s)| *s).unwrap_or(iam.cookie_secure);
    Ok(with_cookies(
        resp,
        &[
            oauth_cookie(
                OAUTH_STATE_COOKIE,
                &state_cookie_value(&state_hash),
                secure,
                false,
                ttl,
            ),
            // 旧独立 mode cookie 停写,仅在回调期清残留(升级兼容)
        ],
    ))
}

#[derive(Debug, Deserialize)]
pub(crate) struct OAuthLinkStartRequest {
    #[serde(default)]
    current_password: Option<String>,
}

/// POST /auth/oauth/{provider}/link/start:绑定模式(需当前密码确认;
/// 无密码账号免验 —— 密码通道不可用,JWT 会话即身份验证)。
pub(crate) async fn oauth_link_start(
    State(iam): State<IamState>,
    headers: HeaderMap,
    peer: crate::client_ip::TrustedPeer,
    ip: crate::client_ip::ClientIp,
    socket_peer: crate::client_ip::PeerIp,
    Path(provider): Path<String>,
    Json(body): Json<OAuthLinkStartRequest>,
) -> IamResult<Response> {
    // MEITNERIUM_V1 D2:执行面键与记录面值分离(unknown 回退 socket 对端)。
    ensure_auth_rate(&iam, ip.enforcement_key(&socket_peer.0)).await?;
    let user = require_user(&iam, &headers).await?;
    let (p, creds) = resolve_provider(&iam, &provider)?;
    if !user.password_hash.is_empty() {
        verify_current_password(&user, body.current_password.as_deref().unwrap_or("")).await?;
    }
    let nonce = hermes_router_oauth::new_state();
    let verifier = hermes_router_oauth::new_pkce_verifier();
    let state_hash = hermes_core_primitives::crypto::sha256_hex(nonce.as_bytes());
    let base = resolve_oauth_base(iam.oauth_base_override(), &headers, peer.0);
    let url = p.authorize_url(
        &creds,
        &nonce,
        redirect_uri_from_base(base.as_ref(), &provider).as_deref(),
        Some(&verifier),
    );
    let resp = (
        StatusCode::OK,
        Json(start_response_body(p.as_ref(), &creds, url, &nonce)?),
    )
        .into_response();
    let ttl = oauth_state_ttl(&iam).await;
    // 绑定模式:行绑 user_id(回调期仅本人可关联)
    let master_key = iam.master_key.read().clone();
    hermes_router_account::session_guard::issue_oauth_state(
        &iam.pool,
        &state_hash,
        &provider,
        "link",
        Some(&user.id),
        &verifier,
        &master_key,
        ttl,
        hermes_core_primitives::time::now_epoch(),
    )
    .await?;
    let secure = base.as_ref().map(|(_, s)| *s).unwrap_or(iam.cookie_secure);
    Ok(with_cookies(
        resp,
        &[oauth_cookie(
            OAUTH_STATE_COOKIE,
            &state_cookie_value(&state_hash),
            secure,
            false,
            ttl,
        )],
    ))
}

#[derive(Debug, Deserialize)]
pub(crate) struct OAuthCallbackRequest {
    code: String,
    state: String,
}

/// POST /auth/oauth/{provider}/callback:验 state(双重提交,单次消费)→
/// 授权码换 token → 拉取身份 → 绑定 / 登录 / 自动建号。
/// HARMONY_V1 F15:**成败一律**清除 state/mode cookie(单次消费语义贯穿错误
/// 路径,残留 cookie 不可重放);state 比较常量时间。
pub(crate) async fn oauth_callback(
    State(iam): State<IamState>,
    headers: HeaderMap,
    peer: crate::client_ip::TrustedPeer,
    ip: crate::client_ip::ClientIp,
    socket_peer: crate::client_ip::PeerIp,
    Path(provider): Path<String>,
    Json(body): Json<OAuthCallbackRequest>,
) -> IamResult<Response> {
    // PINNACLE_V1 D2:清除 cookie 的 Secure 判定与 start 时同源(请求域派生);
    // 属性错配会导致 http 线路拒收清除头,残留 state 可被 TTL 内重放路径引用
    let secure = resolve_oauth_base(iam.oauth_base_override(), &headers, peer.0)
        .map(|(_, s)| s)
        .unwrap_or(iam.cookie_secure);
    let clear = [
        oauth_cookie(OAUTH_STATE_COOKIE, "", secure, true, 0),
        oauth_cookie(OAUTH_MODE_COOKIE, "", secure, true, 0),
    ];
    match oauth_callback_inner(&iam, headers, peer, ip, provider, body, &socket_peer).await {
        Ok(resp) => Ok(with_cookies(resp, &clear)),
        Err(e) => {
            // SPECTRUM_V1 D8:错误详情落日志(502 交换失败等此前只见于 tower 状态码,
            // 无法定位真实原因);随后错误路径同样附清除头
            tracing::warn!(error = ?e, "oauth callback failed");
            let resp = e.into_response();
            Ok(with_cookies(resp, &clear))
        }
    }
}

/// WO-162(令②):持久化绑定平台令牌(是否持久化 = 提供方声明位,T8 令⑧;
/// 密文落库)。返回错误让绑定/建号路径 fail-closed —— 静默吞错会让 UI 显示
/// 「绑定成功」而领取时立刻 409,是最难定位的坏态。登录路径仅在日志告警
/// (登录本身不应因奖励证据面失败而失败)。
async fn persist_binding_token(
    iam: &IamState,
    user_id: &str,
    provider: &str,
    provider_account_id: &str,
    token: &hermes_router_oauth::OAuthToken,
    persists: bool,
) -> Result<(), hermes_router_oauth::binding_token::BindingTokenError> {
    if !persists {
        return Ok(());
    }
    let secret = iam.master_key.read().clone();
    hermes_router_oauth::binding_token::store(
        &iam.pool,
        user_id,
        provider,
        &hermes_router_oauth::binding_token::BindingToken {
            access_token: token.access_token.clone(),
            refresh_token: token.refresh_token.clone(),
            expires_at: token
                .expires_in
                .map(|secs| hermes_core_primitives::time::now_epoch() + secs),
            scope: token.scope.clone().unwrap_or_default(),
            provider_account_id: provider_account_id.to_string(),
        },
        &secret,
        hermes_core_primitives::time::now_epoch(),
    )
    .await
}

async fn oauth_callback_inner(
    iam: &IamState,
    headers: HeaderMap,
    peer: crate::client_ip::TrustedPeer,
    ip: crate::client_ip::ClientIp,
    provider: String,
    body: OAuthCallbackRequest,
    socket_peer: &crate::client_ip::PeerIp,
) -> IamResult<Response> {
    // MEITNERIUM_V1 D2:执行面键与记录面值分离(unknown 回退 socket 对端)。
    ensure_auth_rate(iam, ip.enforcement_key(&socket_peer.0)).await?;
    let (p, creds) = resolve_provider(iam, &provider)?;
    let cookie_state = cookie_value(&headers, OAUTH_STATE_COOKIE);
    // AURORA_V1 + SPECTRUM_V1 D8-F3:cookie = `{provider}:{mode}:{nonce}`,三验
    // —— 提供方一致 + mode 合法(login|link;mode 唯一事实源即本 cookie,旧
    // tr_oauth_mode 独立 cookie 已退役,静默回落登录的身份错绑路径根除)+
    // nonce 常量时间相等。任一不满足皆 state invalid(旧两段/裸 nonce 格式
    // 解析失败同径拒绝,10min TTL 无兼容负担)。
    // TUNGSTEN_V1 D4:cookie = `sha256(state)`(单枚不透明引用)。双重提交保留
    // —— 登录 CSRF 防线(回调必须来自发起登录的同一浏览器);provider/mode/
    // PKCE verifier/TTL 的权威值全部在 `oauth_states` 行(服务端唯一事实源)。
    let state_hash = hermes_core_primitives::crypto::sha256_hex(body.state.as_bytes());
    // OGANESSON_V1 T2.3(要求 5):跨源部署下 Set-Cookie 被三方 cookie 策略丢弃 ——
    // CSRF 绑定改**浏览器 nonce**:start 响应把 state 交给前端保存,回调页先本地
    // 比对再把 state 送回;服务端以 `oauth_states` 行(单次消费 + TTL + provider
    // 绑定 + PKCE)为权威。同源旧客户端仍带 cookie 时照旧做常量时间校验(双保险)。
    if let Some(cookie_ref) = cookie_state {
        if !constant_time_eq(&cookie_ref, &state_hash) {
            return Err(err(
                StatusCode::UNAUTHORIZED,
                "oauth_state_invalid",
                "oauth state mismatch; restart the sign-in flow",
            ));
        }
    }
    // 服务端裁决:命中即焚(单次消费)+ 到期判定(V86)+ provider 绑定 +
    // verifier 解密 —— 四者一行定夺;mode 由服务端记录给出(唯一事实源)。
    let now = hermes_core_primitives::time::now_epoch();
    let master_key = iam.master_key.read().clone();
    let (mode, verifier) = match hermes_router_account::session_guard::consume_oauth_state(
        &iam.pool,
        &state_hash,
        &provider,
        &master_key,
        now,
    )
    .await?
    {
        hermes_router_account::session_guard::OAuthStateOutcome::Valid { mode, verifier } => {
            (mode, verifier)
        }
        hermes_router_account::session_guard::OAuthStateOutcome::Expired => {
            return Err(err(
                StatusCode::UNAUTHORIZED,
                "oauth_state_expired",
                "oauth state expired; restart the sign-in flow",
            ));
        }
        hermes_router_account::session_guard::OAuthStateOutcome::Unknown
        | hermes_router_account::session_guard::OAuthStateOutcome::Mismatch => {
            return Err(err(
                StatusCode::UNAUTHORIZED,
                "oauth_state_invalid",
                "oauth state mismatch; restart the sign-in flow",
            ));
        }
    };
    // PINNACLE_V1 D2:exchange 携带与 authorize **同源派生**的 redirect_uri
    // (回调请求与 start 同访问域 → 派生值一致,RFC 6749 §4.1.3 校验必过)
    let redirect = redirect_uri_from_base(
        resolve_oauth_base(iam.oauth_base_override(), &headers, peer.0).as_ref(),
        &provider,
    );
    let token = p
        .exchange(
            iam.oauth.http(),
            &creds,
            &body.code,
            redirect.as_deref(),
            Some(&verifier),
        )
        .await
        .map_err(map_oauth_error)?;
    let profile = p
        .profile(iam.oauth.http(), &creds, &token.access_token)
        .await
        .map_err(map_oauth_error)?;
    let resp = if mode == "link" {
        // 手动绑定:state 已验 → 持有效 JWT 关联当前账号
        let user = require_user(iam, &headers).await?;
        // 已绑同一账号 = 重新授权：刷新资料与令牌，不再报 already_linked。
        match hermes_router_oauth::identity_user_id(
            &iam.pool,
            &provider,
            &profile.provider_account_id,
        )
        .await?
        {
            Some(existing) if existing == user.id => {
                hermes_router_oauth::update_profile_snapshot(
                    &iam.pool, &user.id, &provider, &profile,
                )
                .await
                .map_err(|e| {
                    err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "oauth_profile_refresh_failed",
                        e.to_string(),
                    )
                })?;
            }
            Some(_) => {
                return Err(err(
                    StatusCode::CONFLICT,
                    "oauth_already_linked",
                    "this provider account is already linked to another account",
                ));
            }
            None => {
                hermes_router_oauth::link_identity(&iam.pool, &user.id, &provider, &profile)
                    .await
                    .map_err(map_oauth_error)?;
            }
        }
        // WO-162(令②):GitHub Star 校验所需令牌(密文落库;其余平台零持久化)。
        // 绑定是证据面的唯一入口 —— 写失败必须 fail-closed,不能返回 linked=true。
        persist_binding_token(
            iam,
            &user.id,
            &provider,
            &profile.provider_account_id,
            &token,
            p.persists_access_token(),
        )
        .await
        .map_err(|e| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "oauth_binding_token_store_failed",
                e.to_string(),
            )
        })?;
        // FORGE_V1 D9(V-OAT-05):绑定事件(审计旁路,失败不阻断)
        store::record_auth_event(
            &iam.pool,
            Some(&user.id),
            &user.username,
            "oauth_linked",
            &ip.0,
            headers
                .get("user-agent")
                .and_then(|v| v.to_str().ok())
                .unwrap_or(""),
            &format!("provider={provider}"),
        )
        .await;
        (
            StatusCode::OK,
            Json(json!({ "linked": true, "provider": provider })),
        )
            .into_response()
    } else if let Some(user) = (async {
        // FORGE_V1 D7 域边界:OAuth 域只裁 user id,用户行由账号域查
        let id = hermes_router_oauth::identity_user_id(
            &iam.pool,
            &provider,
            &profile.provider_account_id,
        )
        .await?;
        match id {
            Some(id) => store::find_by_id(&iam.pool, &id).await,
            None => Ok(None),
        }
    })
    .await?
    {
        // 已绑身份:停用门照查;签发 access + refresh(与 login 同径)
        if user.is_active == 0 {
            return Err(err(
                StatusCode::FORBIDDEN,
                "account_disabled",
                "account disabled; contact your administrator",
            ));
        }
        // GRANITE_V1 D11:OAuth 登录事件 + 快照(审计旁路)
        let ua = headers
            .get("user-agent")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        // WO-162:每次登录刷新令牌(令牌可能轮换;登录本身不因证据面失败而失败,
        // 但必须留 WARN —— 静默会让「登录成功、领取 409」再次成为无头案)
        if let Err(e) = persist_binding_token(
            iam,
            &user.id,
            &provider,
            &profile.provider_account_id,
            &token,
            p.persists_access_token(),
        )
        .await
        {
            tracing::warn!(
                error = %e,
                user_id = %user.id,
                provider = %provider,
                "binding token persist failed; star reward may require re-auth"
            );
        }
        // 每次登录都刷新第三方资料快照，避免绑定信息陈旧/不可用。
        if let Err(e) =
            hermes_router_oauth::update_profile_snapshot(&iam.pool, &user.id, &provider, &profile)
                .await
        {
            tracing::warn!(error = %e, user_id = %user.id, provider = %provider, "oauth profile snapshot refresh failed");
        }
        store::record_auth_event(
            &iam.pool,
            Some(&user.id),
            &user.username,
            "oauth_login",
            &ip.0,
            ua,
            &format!("provider={provider}"),
        )
        .await;
        store::touch_login_snapshot(&iam.pool, &user.id, &ip.0).await;
        (
            StatusCode::OK,
            Json(issue_tokens(iam, &user, ua, &ip.0).await?),
        )
            .into_response()
    } else {
        // 自动建号:OAuth 建号总闸(HARMONY_V1 D8;与密码注册门
        // `registration_enabled` 解耦 ——「停用站内注册、仅第三方注册」可达态);
        // 首用户成管策略(与注册同径)
        // INVITE_REQUIRED_V1:邀请码必填时第三方自动建号一律拒绝 ——
        // 用户须先用邀请码注册密码账号,再绑定第三方身份。既有账号登录不受影响。
        if settings::invite_required(&iam.pool).await? {
            return Err(err(
                StatusCode::FORBIDDEN,
                "invite_required",
                "register with an invite code first, then link this provider",
            ));
        }
        if !settings::oauth_signup_enabled(&iam.pool).await? {
            return Err(err(
                StatusCode::FORBIDDEN,
                "oauth_signup_disabled",
                "third-party sign-up is disabled by the administrator",
            ));
        }
        // FORGE_V1 D10(FG-3):账号年龄门槛(仅自动建号;手动绑定不受限)
        enforce_oauth_signup_gates(iam, &provider, &profile).await?;
        // FORGE_V1 D6/D7:候选链通用化(零 `-gh` 具名)+ 用户域经端口建号。
        // **YTTERBIUM_V1 D2(业主令②):首管判定无 is_first 可传** —— 与密码注册
        // 共用 account::store::register 内部的零用户分支(OAuth 首建号 = 首个用户)。
        let created = hermes_router_oauth::create_user_for_oauth(
            &iam.pool,
            iam.oauth_port.as_ref(),
            &provider,
            &profile,
        )
        .await
        .map_err(map_oauth_error)?;
        // 建号即绑定该身份(后续登录经 identity_user_id 命中);完整用户行
        // 由账号域查询(签发令牌所需 token_version 等)
        let user = store::find_by_id(&iam.pool, &created.id)
            .await?
            .ok_or_else(|| {
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "oauth_signup_user_missing",
                    "created user row not found",
                )
            })?;
        hermes_router_oauth::link_identity(&iam.pool, &user.id, &provider, &profile)
            .await
            .map_err(map_oauth_error)?;
        // WO-162:建号即登录也持久化令牌(与绑定/登录两径同律;失败 fail-closed)
        persist_binding_token(
            iam,
            &user.id,
            &provider,
            &profile.provider_account_id,
            &token,
            p.persists_access_token(),
        )
        .await
        .map_err(|e| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "oauth_binding_token_store_failed",
                e.to_string(),
            )
        })?;
        tracing::info!(
            user_id = %user.id,
            provider = %provider,
            username = %user.username,
            "oauth signup created"
        );
        // GRANITE_V1 D11:OAuth 建号即登录(事件 + 快照;审计旁路)
        let ua = headers
            .get("user-agent")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        store::record_auth_event(
            &iam.pool,
            Some(&user.id),
            &user.username,
            "oauth_signup",
            &ip.0,
            ua,
            &format!("provider={provider}"),
        )
        .await;
        store::touch_login_snapshot(&iam.pool, &user.id, &ip.0).await;
        (
            StatusCode::OK,
            Json(issue_tokens(iam, &user, ua, &ip.0).await?),
        )
            .into_response()
    };
    Ok(resp)
}

/// GET /auth/oauth/identities:当前用户已绑身份列表(设置页展示)。
pub(crate) async fn oauth_identities(
    State(iam): State<IamState>,
    headers: HeaderMap,
) -> IamResult<Json<serde_json::Value>> {
    let user = require_user(&iam, &headers).await?;
    let rows = hermes_router_oauth::identities_for_user(&iam.pool, &user.id).await?;
    // VANTAGE_V1 D6(VO-07):投影单源 = `OAuthIdentityPublic`(与管理端出参同形)
    Ok(Json(json!({
        "identities": rows
            .iter()
            .map(hermes_router_oauth::OAuthIdentityPublic::from)
            .collect::<Vec<_>>(),
    })))
}

/// GET /auth/oauth/directory(VANTAGE_V1 D6 / VO-11):账号互联页唯一数据源 ——
/// 「可用平台全集 ∪ 本人已绑平台」× 本人链接态,单请求消除前端 join
/// (旧形态:`/public/config` 拿目录 + `/auth/oauth/identities` 拿绑定,两源自己拼)。
/// 零 `config_fields`(VO-10:表单 schema 属管理面);零令牌/scope 字段
/// (V-4 边界 = 本系统只登记身份链接,不托管 provider 令牌)。
/// 已绑但当前不可用(管理员停用 / 凭据撤除)的身份仍下发,否则用户无法解绑。
pub(crate) async fn oauth_directory(
    State(iam): State<IamState>,
    headers: HeaderMap,
) -> IamResult<Json<serde_json::Value>> {
    let user = require_user(&iam, &headers).await?;
    let rows = hermes_router_oauth::identities_for_user(&iam.pool, &user.id).await?;
    let mut providers: Vec<serde_json::Value> = iam
        .oauth
        .enabled_providers()
        .into_iter()
        .map(|m| {
            let bound = rows.iter().find(|r| r.provider == m.id);
            json!({
                "id": m.id,
                "display_name": m.display_name,
                "icon_key": m.icon_key,
                "kind": m.kind,
                "enabled": true,
                "linked": bound.is_some(),
                "identity": bound.map(hermes_router_oauth::OAuthIdentityPublic::from),
            })
        })
        .collect();
    for r in rows.iter().filter(|r| !iam.oauth.enabled(&r.provider)) {
        providers.push(json!({
            "id": r.provider,
            "display_name": r.provider,
            "icon_key": serde_json::Value::Null,
            "icon_url": serde_json::Value::Null,
            "kind": "unavailable",
            "enabled": false,
            "linked": true,
            "identity": hermes_router_oauth::OAuthIdentityPublic::from(r),
        }));
    }
    // OBSIDIAN_V2 要求⑩:解绑能力位随目录一并下发(声明驱动)⇒ 互联页据此隐藏解绑入口,
    // 前端零自判、零具名,且与服务端 403 门同一事实源不会「有钮必成」。
    let unbind_enabled = settings::oauth_unbind_enabled(&iam.pool).await?;
    Ok(Json(
        json!({ "providers": providers, "unbind_enabled": unbind_enabled }),
    ))
}

/// DELETE /auth/oauth/{provider}:解绑。守卫顺序:404 未绑定 →
/// 409 `oauth_last_auth_method` → 删。HARMONY_V1 F19:守卫条件 =「解绑后
/// 无任何可用登录通道」—— 无剩余已绑身份 ∧(无密码 ∨(非 admin ∧
/// `login_password_enabled=false`))—— 密码存在但密码登录被禁的非 admin
/// 账号同样不可解绑唯一身份。
pub(crate) async fn oauth_unbind(
    State(iam): State<IamState>,
    headers: HeaderMap,
    Path(provider): Path<String>,
) -> IamResult<Json<serde_json::Value>> {
    let user = require_user(&iam, &headers).await?;
    // OBSIDIAN_V2 要求⑩:解绑总闸(预置关闭)。拍板 OV2-5(a) = 管理员本人不豁免,
    // 「默认关闭」若被管理员绕过即名存实亡;管理员在管理台「身份与安全」分区开启后
    // 即时生效(每请求读库,与 login_password_enabled 同径)。
    if !settings::oauth_unbind_enabled(&iam.pool).await? {
        return Err(err(
            StatusCode::FORBIDDEN,
            "oauth_unbind_disabled",
            "third-party sign-in unbinding is disabled by the administrator",
        ));
    }
    let linked = hermes_router_oauth::identities_for_user(&iam.pool, &user.id).await?;
    if !linked.iter().any(|r| r.provider == provider) {
        return Err(err(
            StatusCode::NOT_FOUND,
            "oauth_identity_not_found",
            "no linked identity for this provider",
        ));
    }
    let remaining = linked.iter().filter(|r| r.provider != provider).count();
    if remaining == 0 {
        let password_usable = !user.password_hash.is_empty()
            && (user.is_admin != 0 || settings::login_password_enabled(&iam.pool).await?);
        if !password_usable {
            return Err(err(
                StatusCode::CONFLICT,
                "oauth_last_auth_method",
                "set a password before unbinding your only sign-in method",
            ));
        }
    }
    hermes_router_oauth::unlink_identity(&iam.pool, &user.id, &provider).await?;
    // FORGE_V1 D9(V-OAT-05):解绑事件(审计旁路,失败不阻断)
    store::record_auth_event(
        &iam.pool,
        Some(&user.id),
        &user.username,
        "oauth_unlinked",
        "",
        "",
        &format!("provider={provider}"),
    )
    .await;
    Ok(Json(json!({ "ok": true })))
}

/// FORGE_V1 D10(FG-3)+ RHODIUM_V1 D11(业主要求⑪)+ OSMIUM_V1 D12(业主要求⑨):
/// OAuth 自动建号准入门槛 —— **按平台**取(`oauth_providers.config` 保留键,全局 settings 两键退役)。
///
/// 三条门槛一律走「**按声明主体生效**」同口径(不变量 V68):
/// - 年龄：平台未声明 created_at → 门禁跳过；声明而本次未取得 → fail-closed 拒绝；
///   取得且年龄不足 → 403 `oauth_account_too_young`。
/// - 等级(RUTHENIUM_V1 D5/V94 单值化)：平台未声明 `level_path` → 跳过；
///   声明而未取得 → 403 `oauth_level_unavailable`；取得但**非数值** → 同码 fail-closed
///   (禁把 "vip3" 之类静默当 0);数值 < `signup_min_level` → 403 `oauth_level_below_minimum`
///   (旧白名单集合判断退役,配置面见 `GATE_CONFIG_FIELDS`)。
/// - 邮箱：`require_verified_email` 开启而档案无「primary + verified」邮箱 →
///   403 `oauth_email_not_verified`。
async fn enforce_oauth_signup_gates(
    iam: &IamState,
    provider: &str,
    profile: &OAuthProfile,
) -> IamResult<()> {
    let gate = hermes_router_oauth::gate_for(&iam.pool, provider).await;
    if gate.require_verified_email && profile.email.is_none() {
        return Err(err(
            StatusCode::FORBIDDEN,
            "oauth_email_not_verified",
            "this provider account has no verified email; required to create an account here",
        ));
    }
    if gate.signup_min_level > 0 {
        // 与年龄门槛同口径(V68):平台**未声明** level claim ⇒ 该门槛对此平台不适用;
        // 声明了而本次取不到 ⇒ 拒(不得静默放行 = 「配了门槛却静默不判」)。
        //
        // PALLADIUM_V1 D10(不变量 V87,业主要求⑦同族):「不适用」= **本闸不判并继续下一闸**,
        // 而不是 `return Ok(())`。旧写法在这里提前返回,把**下面的年龄闸整段跳过** ⇒
        // 管理员给自建平台配了「注册满 N 天」而它不返回等级时,门槛看起来设了、实际永不生效
        // (PA-A10,配了不生效 = 比报错更糟的假合规)。
        //
        // RUTHENIUM_V1 D5(业主要求⑤/V94):门槛 = **单数值**「最低等级」——
        // claim 解析为数值比较;非数值串 fail-closed(宁拒不放,与「声明而未取得」同险)。
        // 「配了却永不生效」的形态在**写路径**就被 400 拒绝(平台未声明能力位),
        // 本闸只需处理声明平台的运行时判定。
        let declares_level = iam
            .oauth
            .provider(provider)
            .map(|p| p.declares_level())
            .unwrap_or(false);
        if declares_level {
            let Some(level_raw) = profile
                .level
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                return Err(err(
                    StatusCode::FORBIDDEN,
                    "oauth_level_unavailable",
                    "this provider account level could not be verified; refresh your profile first",
                ));
            };
            let Ok(level) = level_raw.parse::<f64>() else {
                return Err(err(
                    StatusCode::FORBIDDEN,
                    "oauth_level_unavailable",
                    "this provider account level could not be verified; refresh your profile first",
                ));
            };
            if level < gate.signup_min_level as f64 {
                return Err(err(
                    StatusCode::FORBIDDEN,
                    "oauth_level_below_minimum",
                    "this provider account does not meet the minimum level required to sign up",
                ));
            }
        }
    }
    let min_days = gate.signup_min_account_age_days;
    if min_days <= 0 {
        return Ok(());
    }
    let declares = iam
        .oauth
        .provider(provider)
        .map(|p| p.declares_created_at())
        .unwrap_or(false);
    if !declares {
        return Ok(());
    }
    let now = hermes_core_primitives::time::now_epoch();
    let Some(created) = profile.created_at_epoch else {
        return Err(err(
            StatusCode::FORBIDDEN,
            "oauth_account_too_young",
            "provider account age could not be verified; refresh your profile first",
        ));
    };
    if now.saturating_sub(created) < min_days.saturating_mul(hermes_core_primitives::time::DAY_SECS)
    {
        return Err(err(
            StatusCode::FORBIDDEN,
            "oauth_account_too_young",
            "this provider account does not meet the minimum account age required to sign up",
        ));
    }
    Ok(())
}

/// FORGE_V1 D9(业主要求 6b):OAuth 档案手动刷新 —— 仅本人,服务端出站
/// 公开端点拉取(免 token;GitHub /users/{username} 形态),60s per-user
/// 节流(DB `synced_at` 判据);平台未声明公开端点 → 400 稳定码。
pub(crate) async fn oauth_profile_refresh(
    State(iam): State<IamState>,
    headers: HeaderMap,
    Path(provider): Path<String>,
) -> IamResult<Json<serde_json::Value>> {
    let user = require_user(&iam, &headers).await?;
    let linked = hermes_router_oauth::identities_for_user(&iam.pool, &user.id).await?;
    let Some(row) = linked.iter().find(|r| r.provider == provider) else {
        return Err(err(
            StatusCode::NOT_FOUND,
            "oauth_identity_not_found",
            "no linked identity for this provider",
        ));
    };
    if iam.oauth.disabled(&provider) {
        return Err(err(
            StatusCode::FORBIDDEN,
            "oauth_provider_disabled",
            "this sign-in provider is disabled by the administrator",
        ));
    }
    let Some(p) = iam.oauth.provider(&provider) else {
        return Err(err(
            StatusCode::NOT_FOUND,
            "oauth_provider_not_found",
            "unknown oauth provider",
        ));
    };
    let profile = p
        .public_profile(iam.oauth.http(), &row.provider_username)
        .await
        .map_err(map_oauth_error)?;
    hermes_router_oauth::update_profile_snapshot(&iam.pool, &user.id, &provider, &profile).await?;
    Ok(Json(json!({
        "provider": provider,
        "provider_username": profile.username,
        "provider_email": profile.email,
        "provider_created_at": profile.created_at_epoch,
    })))
}

#[cfg(test)]
mod oauth_base_tests {
    use super::*;

    fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for (k, v) in pairs {
            h.insert(
                axum::http::header::HeaderName::from_bytes(k.as_bytes()).unwrap(),
                axum::http::header::HeaderValue::from_str(v).unwrap(),
            );
        }
        h
    }

    #[test]
    fn explicit_public_base_url_locks_regardless_of_headers() {
        let h = headers(&[("host", "b.example")]);
        let (base, secure) = resolve_oauth_base(Some("https://a.example/"), &h, false).unwrap();
        assert_eq!(base, "https://a.example");
        assert!(secure);
        // http 显式覆盖(dev 单线路)= secure false
        let (base, secure) = resolve_oauth_base(Some("http://127.0.0.1:8080"), &h, true).unwrap();
        assert_eq!(base, "http://127.0.0.1:8080");
        assert!(!secure);
    }

    #[test]
    fn trusted_forwards_win_over_host() {
        let h = headers(&[
            ("host", "direct.internal"),
            ("x-forwarded-host", "a.example"),
            ("x-forwarded-proto", "https"),
        ]);
        let (base, secure) = resolve_oauth_base(None, &h, true).unwrap();
        assert_eq!(base, "https://a.example");
        assert!(secure);
    }

    #[test]
    fn rfc7239_forwarded_host_and_proto() {
        let h = headers(&[
            ("host", "direct.internal"),
            (
                "forwarded",
                r#"for=203.0.113.7;proto=https;host="c.example:8443""#,
            ),
        ]);
        let (base, _) = resolve_oauth_base(None, &h, true).unwrap();
        assert_eq!(base, "https://c.example:8443");
    }

    #[test]
    fn untrusted_peer_must_ignore_spoofed_forwards() {
        // 伪造 XFH(公网直连,对端不受信)→ 恒取裸 Host,伪造面不扩大;
        // scheme fail-safe https(NEXUS_V2 D1,消灭无条件 http 回落)
        let h = headers(&[
            ("host", "real.example"),
            ("x-forwarded-host", "evil.example"),
            ("x-forwarded-proto", "https"),
        ]);
        let (base, secure) = resolve_oauth_base(None, &h, false).unwrap();
        assert_eq!(base, "https://real.example");
        assert!(secure);
    }

    #[test]
    fn scheme_failsafe_defaults_https_without_trusted_proto() {
        // NEXUS_V2 D1:缺 proto 头 / 对端不受信 → 一律 https(禁止硬编码 http 回落)
        let bare = headers(&[("host", "b.example")]);
        let (base, secure) = resolve_oauth_base(None, &bare, false).unwrap();
        assert_eq!((base.as_str(), secure), ("https://b.example", true));
        // 受信代理但缺 proto 头 → 亦 fail-safe https
        let trusted_no_proto = headers(&[("host", "b.example"), ("x-forwarded-host", "a.example")]);
        let (base, secure) = resolve_oauth_base(None, &trusted_no_proto, true).unwrap();
        assert_eq!((base.as_str(), secure), ("https://a.example", true));
    }

    #[test]
    fn invalid_or_absent_host_yields_none() {
        // 无 Host(oneshot 装配)→ None(GitHub 登记回调兜底语义)
        assert!(resolve_oauth_base(None, &headers(&[]), true).is_none());
        // 注入面:路径/userinfo/空白/控制字符/URI 残字一律拒绝(空串 header 构造即非法)
        // 已由 header 层挡下;此处覆盖可构造的非法形态)
        for bad in [
            "a.example/evil",
            "user@example.com",
            "a exam",
            "a	b",
            "a?b#c",
        ] {
            let h = headers(&[("host", bad)]);
            assert!(
                resolve_oauth_base(None, &h, false).is_none(),
                "must reject host: {bad:?}"
            );
        }
    }

    #[test]
    fn trusted_proto_only_http_keeps_insecure_even_in_production_shape() {
        // 受信代理显式声明 http(如内网线路)→ 尊重声明,不强升 https
        let h = headers(&[("host", "internal.lan"), ("x-forwarded-proto", "http")]);
        let (base, secure) = resolve_oauth_base(None, &h, true).unwrap();
        assert_eq!((base.as_str(), secure), ("http://internal.lan", false));
    }
}
