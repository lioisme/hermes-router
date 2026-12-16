//! `/auth/*` 路由装配(TERRA_V1 D7)。
//!
//! 路由表与 handler 的对应关系唯一在本文件;handler 本体按流程分文件
//! (`register`/`login`/`verification`/`profile`/`oauth`)。

use crate::login::{login, refresh};
use crate::oauth::{
    oauth_callback, oauth_directory, oauth_identities, oauth_link_start, oauth_profile_refresh,
    oauth_start, oauth_unbind,
};
use crate::profile::{update_password, update_username};
use crate::register::register;
use crate::session;
use crate::state::{coded, IamState};
use crate::verification::{
    email_change, email_change_confirm, email_verify, password_reset, password_reset_confirm,
    resend,
};
use axum::extract::FromRef;
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::delete;
use axum::routing::get;
use axum::routing::patch;
use axum::routing::post;
use axum::Router;
/// IAM 路由:`/auth/*` 全套(;/auth/me 仍由网关装配,订阅业务语义)。
pub fn routes<S>(state: S) -> Router<S>
where
    IamState: FromRef<S>,
    // APOGEE_V1 D4:ClientIp/TrustedPeer 提取器统一来自 http-auth(状态投影)
    hermes_router_http_auth::HttpAuth: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    Router::new()
        .route("/auth/register", post(register))
        .route("/auth/login", post(login))
        .route("/auth/refresh", post(refresh))
        // IRIDIUM_V1 D1.5(令③):会话生命周期;2026-12-13 起为逐会话实体
        .route("/auth/logout", post(session::logout))
        .route("/auth/sessions", get(session::list_sessions))
        .route("/auth/sessions/batch", post(session::batch_sessions))
        .route("/auth/sessions/revoke-all", post(session::revoke_all))
        // RECTIFY_V3 遗迹:链接式验证零兼容退役,哨兵 404 显式拒绝
        .route("/auth/verify", get(verify_link_retired))
        // PORTAL_V3 D4:验证码三流程
        .route("/auth/email/verify", post(email_verify))
        .route("/auth/resend-verification", post(resend))
        .route("/auth/email/change", post(email_change))
        .route("/auth/email/change/confirm", post(email_change_confirm))
        .route("/auth/password/reset", post(password_reset))
        .route("/auth/password/reset/confirm", post(password_reset_confirm))
        // 业主令②:邮箱验证码登录(默认停用;独立开关)
        .route(
            "/auth/email-otp/request",
            post(crate::email_otp::request_code),
        )
        .route(
            "/auth/email-otp/verify",
            post(crate::email_otp::verify_code),
        )
        // PORTAL_V3 D5:自助资料
        .route("/auth/username", patch(update_username))
        .route("/auth/password", patch(update_password))
        // AURUM_V1 D8:OAuth 授权码登录(RFC 6749 §4.1;state cookie CSRF;
        // login=自动建号/登录,link=手动绑定既有账号)
        .route("/auth/oauth/{provider}/start", post(oauth_start))
        .route("/auth/oauth/{provider}/link/start", post(oauth_link_start))
        .route("/auth/oauth/{provider}/callback", post(oauth_callback))
        .route("/auth/oauth/identities", get(oauth_identities))
        // VANTAGE_V1 D6(VO-11):声明面 × 本人链接集单请求联合视图
        .route("/auth/oauth/directory", get(oauth_directory))
        // FORGE_V1 D9:档案手动刷新(仅本人;服务端出站公开端点)
        .route(
            "/auth/oauth/identities/{provider}/refresh",
            post(oauth_profile_refresh),
        )
        .route("/auth/oauth/{provider}", delete(oauth_unbind))
        .with_state(state)
}

/// 兼容占位:`/auth/verify` 链接式端点零兼容退役 —— 返回 404 恒定信封,
/// 显式拒绝而非静默 404 fallback,便于排障。
async fn verify_link_retired() -> Response {
    coded(
        StatusCode::NOT_FOUND,
        "invalid_token",
        "link-based verification retired; use POST /auth/email/verify",
    )
}
