//! 邮箱验证码登录(业主令②;默认停用)。
//!
//! `POST /auth/email-otp/request` 恒 202(防枚举);`POST /auth/email-otp/verify`
//! 校验 `CodePurpose::Login` 后签发令牌。开关 = `email_otp_login_enabled`(缺省 false),
//! 全局邮件开关关闭时请求腿 503 `email_disabled`。
//!
//! 与“邮箱+密码登录”区分:后者仍走 `/auth/login`(邮箱只是标识);本模块是
//! 与密码、第三方并列的第三种登录方式。

use crate::state::{
    ensure_auth_rate, ensure_email_enabled, err, issue_tokens, locale_of, IamResult, IamState,
};
use crate::verification::send_code;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use hermes_router_account::settings;
use hermes_router_account::store;
use hermes_router_account::verification::{self, CodePurpose};
use serde::Deserialize;
use serde_json::json;

#[derive(Debug, Deserialize)]
pub(crate) struct EmailOtpRequest {
    email: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct EmailOtpVerify {
    email: String,
    code: String,
}

/// 统一门禁:开关 + 邮件能力。关闭态不区分“账号存在/不存在”。
async fn ensure_enabled(iam: &IamState) -> IamResult<()> {
    if !settings::email_otp_login_enabled(&iam.pool).await? {
        return Err(err(
            StatusCode::FORBIDDEN,
            "login_disabled",
            "email code login is disabled by the administrator",
        ));
    }
    ensure_email_enabled(iam).await
}

/// POST /auth/email-otp/request:恒 202;仅对存在、启用且邮箱已验证的账号实发。
pub(crate) async fn request_code(
    State(iam): State<IamState>,
    ip: crate::client_ip::ClientIp,
    peer: crate::client_ip::PeerIp,
    headers: HeaderMap,
    Json(body): Json<EmailOtpRequest>,
) -> IamResult<Response> {
    ensure_auth_rate(&iam, ip.enforcement_key(&peer.0)).await?;
    ensure_enabled(&iam).await?;
    let email = body.email.trim().to_lowercase();
    if email.contains('@') {
        if let Some(user) = store::find_by_email(&iam.pool, &email).await? {
            let verified_email = user
                .email
                .as_deref()
                .is_some_and(|e| e.eq_ignore_ascii_case(&email));
            if user.is_active == 1 && user.email_verified == 1 && verified_email {
                match verification::issue(&iam.pool, &user.id, CodePurpose::Login, &email).await {
                    Ok(code) => {
                        send_code(
                            &iam.pool,
                            &iam.mailer,
                            &crate::state::master_key_of(&iam),
                            &email,
                            &code,
                            CodePurpose::Login,
                            locale_of(&headers),
                            &user.id,
                        )
                        .await
                    }
                    Err(e) => {
                        // 限频/日限:仍恒 202(不向第三方泄露账号态与限频细节)。
                        tracing::info!(error = %e, "email otp issue suppressed");
                    }
                }
            }
        }
    }
    Ok((StatusCode::ACCEPTED, Json(json!({ "ok": true }))).into_response())
}

/// POST /auth/email-otp/verify:校验登录码并签发 access/refresh。
pub(crate) async fn verify_code(
    State(iam): State<IamState>,
    ip: crate::client_ip::ClientIp,
    peer: crate::client_ip::PeerIp,
    headers: HeaderMap,
    Json(body): Json<EmailOtpVerify>,
) -> IamResult<Json<crate::state::TokenPair>> {
    ensure_auth_rate(&iam, ip.enforcement_key(&peer.0)).await?;
    ensure_enabled(&iam).await?;
    let email = body.email.trim().to_lowercase();
    let invalid = || {
        err(
            StatusCode::UNAUTHORIZED,
            "invalid_credentials",
            "Invalid email or code.",
        )
    };
    let Some(user) = store::find_by_email(&iam.pool, &email).await? else {
        return Err(invalid());
    };
    if user.is_active == 0
        || user.email_verified == 0
        || !user
            .email
            .as_deref()
            .is_some_and(|e| e.eq_ignore_ascii_case(&email))
    {
        return Err(invalid());
    }
    if verification::consume(
        &iam.pool,
        &user.id,
        CodePurpose::Login,
        &body.code,
        Some(&email),
    )
    .await
    .is_err()
    {
        return Err(invalid());
    }
    let ua = headers
        .get("user-agent")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    store::record_auth_event(
        &iam.pool,
        Some(&user.id),
        &user.username,
        "login",
        &ip.0,
        ua,
        "email_otp",
    )
    .await;
    store::touch_login_snapshot(&iam.pool, &user.id, &ip.0).await;
    issue_tokens(&iam, &user, ua, &ip.0).await.map(Json)
}
