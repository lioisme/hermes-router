//! 验证码三流程(PORTAL_V3 D4;TERRA_V1 D7:自 `lib.rs` 逐字节平移):
//! `POST /auth/email/verify` / `resend-verification` / 换绑两步 / 忘记密码两步。

use crate::state::{
    email_violation, ensure_auth_rate, ensure_email_enabled, err, find_by_identifier, locale_of,
    require_user, verify_current_password, IamError, IamResult, IamState,
};
use axum::extract::State;
use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::Json;
use hermes_router_account::email_policy;
use hermes_router_account::mailer::Locale;
use hermes_router_account::mailer::Mailer;
use hermes_router_account::password;
use hermes_router_account::settings;
use hermes_router_account::store;
use hermes_router_account::verification;
use hermes_router_account::verification::CodePurpose;
use hermes_router_account::AccountError;
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;
#[derive(Debug, Deserialize)]
pub(crate) struct ResendRequest {
    username: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct EmailVerifyRequest {
    username_or_email: String,
    code: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct EmailChangeRequest {
    new_email: String,
    current_password: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct EmailChangeConfirmRequest {
    new_email: String,
    code: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct PasswordResetRequest {
    username_or_email: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct PasswordResetConfirmRequest {
    username_or_email: String,
    code: String,
    new_password: String,
}

/// 发送验证码邮件(异步;失败仅记日志,不阻塞请求路径——PORTAL_V3 D9)。
/// CRAFT_V1 D11:品牌名在异步任务内读系统设置(空/损坏回落 Hermes Router),
/// 发信失败仅记日志的纪律不变。
/// TUNGSTEN_V1 D17:发码改为**事务性 outbox 入队**(业务响应前落行,worker
/// 退避重投)—— 旧 `tokio::spawn` fire-and-forget 在发送失败时邮件即永久
/// 丢失(历史审计 B-03)。载荷(含验证码)以主密钥密封落行(R9);
/// 品牌/TTL 的读取纪律原样保留(预置不可读 ⇒ 不投递 + error 留痕)。
/// `mailer` 形参保留 = 装配面不散改(投递消费方为 outbox worker)。
#[allow(clippy::too_many_arguments)]
pub(crate) fn spawn_send_code(
    pool: &sqlx::SqlitePool,
    mailer: &Arc<dyn Mailer>,
    master_key: &str,
    to: &str,
    code: &str,
    purpose: CodePurpose,
    locale: Locale,
    user_id: &str,
) {
    let _ = mailer;
    let user_id = user_id.to_string();
    let to = to.to_string();
    let code = code.to_string();
    let master_key = master_key.to_string();
    // OBSIDIAN_V1 D5:品牌名只有「预置行/管理员值」一个来源。预置不可读
    // ⇒ 不入队(主题无品牌可用),error 级留痕:配置故障不得被一个
    // 硬编码品牌名掩盖,也不得发出主题错误的邮件。
    let pool = pool.clone();
    let enqueue = async move {
        let brand = match settings::brand_name(&pool).await {
            Ok(brand) => brand,
            Err(e) => {
                tracing::error!(
                    error = %e,
                    user_id = %user_id,
                    purpose = purpose.as_str(),
                    "brand_name preset unreadable; verification code mail skipped"
                );
                return;
            }
        };
        // PALLADIUM_V1 D7(不变量 V76「TTL 不说谎」):正文里的「N 分钟内有效」
        // 必须等于本次签发生效的 TTL。与品牌同一失败策略:配置不可读 ⇒ 不入队。
        let ttl_secs = match settings::verification_policy(&pool).await {
            Ok(policy) => policy.ttl_secs,
            Err(e) => {
                tracing::error!(
                    error = %e,
                    user_id = %user_id,
                    purpose = purpose.as_str(),
                    "verification policy unreadable; verification code mail skipped"
                );
                return;
            }
        };
        // RUTHENIUM_V1 D4/V90:品牌色与 brand/ttl 同点冻结。读取失败走出厂色
        // (化妆位,「空 = 未设置」即合法终态;不发一封因配色缺省而迟到的邮件)。
        let brand_color = settings::brand_color(&pool).await.unwrap_or_default();
        let payload = hermes_router_account::mail_outbox::CodeMailPayload {
            to,
            code,
            purpose: purpose.as_str().to_string(),
            locale: locale.as_code().to_string(),
            brand,
            ttl_secs,
            brand_color,
        };
        if let Err(e) = hermes_router_account::mail_outbox::enqueue_code(
            &pool,
            &master_key,
            &payload,
            hermes_core_primitives::time::now_epoch(),
        )
        .await
        {
            tracing::error!(
                error = %e,
                user_id = %user_id,
                purpose = purpose.as_str(),
                "verification code mail enqueue failed"
            );
        }
    };
    tokio::spawn(enqueue);
}

/// 验证码消费结果 → 统一错误映射(400 稳定 code,不泄露区分)。
fn code_consume_error(e: AccountError) -> IamError {
    match e {
        AccountError::TokenExpired => err(
            StatusCode::BAD_REQUEST,
            "code_expired",
            "verification code expired; request a new one",
        ),
        AccountError::TokenInvalid(_) => err(
            StatusCode::BAD_REQUEST,
            "invalid_code",
            "verification code invalid",
        ),
        other => other.into(),
    }
}

/// POST /auth/email/verify:消费注册验证码 → email_verified=1。
/// 免登录(注册后自动登录态/未登录态皆可);用户以 username_or_email 定位,
/// 未命中与码错误同形(400 invalid_code,不泄露账号存在性);
/// ATLAS_V1 D4:无邮箱用户 → 400 email_not_bound。
pub(crate) async fn email_verify(
    State(iam): State<IamState>,
    headers: HeaderMap,
    ip: crate::client_ip::ClientIp,
    Json(body): Json<EmailVerifyRequest>,
) -> IamResult<Response> {
    let Some(user) = find_by_identifier(&iam.pool, body.username_or_email.trim()).await? else {
        return Err(err(
            StatusCode::BAD_REQUEST,
            "invalid_code",
            "verification code invalid",
        ));
    };
    if user.email.is_none() {
        return Err(err(
            StatusCode::BAD_REQUEST,
            "email_not_bound",
            "account has no bound email to verify",
        ));
    }
    verification::consume(&iam.pool, &user.id, CodePurpose::Register, &body.code, None)
        .await
        .map_err(code_consume_error)?;
    store::update_profile(&iam.pool, &user.id, None, None, Some(true)).await?;
    let ua = headers
        .get("user-agent")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    store::record_auth_event(
        &iam.pool,
        Some(&user.id),
        &user.username,
        "email_verified",
        &ip.0,
        ua,
        "",
    )
    .await;
    Ok((
        StatusCode::OK,
        Json(json!({ "ok": true, "verified": true })),
    )
        .into_response())
}

/// POST /auth/resend-verification:重发注册验证码(按用户名/邮箱定位;
/// 响应一律 202 防枚举;限频由 verification::issue 承担 → 429;
/// email_enabled 门禁 PORTAL_V3 补齐:关 → 503 email_disabled)。
pub(crate) async fn resend(
    State(iam): State<IamState>,
    headers: HeaderMap,
    Json(body): Json<ResendRequest>,
) -> IamResult<Response> {
    ensure_email_enabled(&iam).await?;
    if let Some(user) = find_by_identifier(&iam.pool, body.username.trim()).await? {
        // ATLAS_V1 D4:无邮箱用户无码可发(界面经 email_not_bound 提示绑定流程);
        // 响应保持 202 防枚举(不泄露「无邮箱」这一账号属性)
        if user.email.is_some() && user.email_verified == 0 {
            let email = user.email.clone().unwrap_or_default();
            let code =
                verification::issue(&iam.pool, &user.id, CodePurpose::Register, &email).await?;
            spawn_send_code(
                &iam.pool,
                &iam.mailer,
                &iam.master_key.read().clone(),
                &email,
                &code,
                CodePurpose::Register,
                locale_of(&headers),
                &user.id,
            );
        }
    }
    // 一律 202:不泄露账号存在性/验证状态
    Ok((StatusCode::ACCEPTED, Json(json!({ "accepted": true }))).into_response())
}

/// POST /auth/email/change:换绑第一步(验旧密码 → 校验新邮箱 → 发码至新邮箱,
/// target 绑定)。被占邮箱即时 409(与注册同源:被占邮箱收不到码,提前反馈
/// 无枚举增量——邮箱是公共唯一标识);其余 202。
pub(crate) async fn email_change(
    State(iam): State<IamState>,
    headers: HeaderMap,
    ip: crate::client_ip::ClientIp,
    Json(body): Json<EmailChangeRequest>,
) -> IamResult<Response> {
    let user = require_user(&iam, &headers).await?;
    verify_current_password(&user, &body.current_password).await?;
    let new_email = body.new_email.trim().to_lowercase();
    // MERIDIAN_V1 D8:邮箱准入统一门(换绑第一步提前反馈)
    if let Err(v) = email_policy::ensure_email_allowed(&iam.pool, &new_email).await {
        return Err(email_violation(v));
    }
    // ATLAS_V1 D4:无邮箱用户走同一流程 = 「绑定邮箱」;有邮箱时才要求不同值
    if user.email.is_some() && new_email == user.email.clone().unwrap_or_default() {
        return Err(err(
            StatusCode::BAD_REQUEST,
            "invalid_email",
            "new email must differ from the current one",
        ));
    }
    if let Some(existing) = store::find_by_email(&iam.pool, &new_email).await? {
        // require_user 的快照可能未载 email ⇒ 同值判定在此补足(归自己 = 同值 400)。
        if existing.id == user.id {
            return Err(err(
                StatusCode::BAD_REQUEST,
                "invalid_email",
                "new email must differ from the current one",
            ));
        }
        return Err(err(
            StatusCode::CONFLICT,
            "email_taken",
            "email already taken",
        ));
    }
    ensure_email_enabled(&iam).await?;
    let code =
        verification::issue(&iam.pool, &user.id, CodePurpose::RebindEmail, &new_email).await?;
    spawn_send_code(
        &iam.pool,
        &iam.mailer,
        &iam.master_key.read().clone(),
        &new_email,
        &code,
        CodePurpose::RebindEmail,
        locale_of(&headers),
        &user.id,
    );
    let ua = headers
        .get("user-agent")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    store::record_auth_event(
        &iam.pool,
        Some(&user.id),
        &user.username,
        "email_changed",
        &ip.0,
        ua,
        "requested",
    )
    .await;
    Ok((StatusCode::ACCEPTED, Json(json!({ "accepted": true }))).into_response())
}

/// POST /auth/email/change/confirm:换绑第二步(消费码,target=请求中的新邮箱,
/// 防「用 A 地址的码改绑 B地址」;成功 → 改 email + email_verified=1)。
/// 并发占箱(UNIQUE)→ 409 email_conflict(码已消费,须重发)。
pub(crate) async fn email_change_confirm(
    State(iam): State<IamState>,
    headers: HeaderMap,
    ip: crate::client_ip::ClientIp,
    Json(body): Json<EmailChangeConfirmRequest>,
) -> IamResult<Response> {
    let user = require_user(&iam, &headers).await?;
    let new_email = body.new_email.trim().to_lowercase();
    // MERIDIAN_V1 D8:邮箱准入统一门(第二步为权威落库点,须复检)
    if let Err(v) = email_policy::ensure_email_allowed(&iam.pool, &new_email).await {
        return Err(email_violation(v));
    }
    if let Some(other) = store::find_by_email(&iam.pool, &new_email).await? {
        if other.id != user.id {
            return Err(err(
                StatusCode::CONFLICT,
                "email_conflict",
                "email already taken",
            ));
        }
    }
    verification::consume(
        &iam.pool,
        &user.id,
        CodePurpose::RebindEmail,
        &body.code,
        Some(&new_email),
    )
    .await
    .map_err(code_consume_error)?;
    if let Err(e) =
        store::update_profile(&iam.pool, &user.id, None, Some(&new_email), Some(true)).await
    {
        if e.to_string().contains("UNIQUE") {
            return Err(err(
                StatusCode::CONFLICT,
                "email_conflict",
                "email already taken",
            ));
        }
        return Err(e.into());
    }
    let ua = headers
        .get("user-agent")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    store::record_auth_event(
        &iam.pool,
        Some(&user.id),
        &user.username,
        "email_changed",
        &ip.0,
        ua,
        "confirmed",
    )
    .await;
    Ok((
        StatusCode::OK,
        Json(json!({ "ok": true, "email": new_email })),
    )
        .into_response())
}

/// POST /auth/password/reset:忘记密码第一步。命中且 is_active=1 且非 admin
/// 才发码(管理员重置走管理端通道);响应一律 202 防枚举。
pub(crate) async fn password_reset(
    State(iam): State<IamState>,
    headers: HeaderMap,
    ip: crate::client_ip::ClientIp,
    peer: crate::client_ip::PeerIp,
    Json(body): Json<PasswordResetRequest>,
) -> IamResult<Response> {
    // MEITNERIUM_V1 D2:执行面键与记录面值分离(unknown 回退 socket 对端)。
    ensure_auth_rate(&iam, ip.enforcement_key(&peer.0)).await?;
    ensure_email_enabled(&iam).await?;
    if let Some(user) = find_by_identifier(&iam.pool, body.username_or_email.trim()).await? {
        // ATLAS_V1 D4:无邮箱用户无处发码,静默跳过(恒 202 防枚举不变)
        if user.is_active != 0 && user.is_admin == 0 {
            if let Some(email) = &user.email {
                match verification::issue(&iam.pool, &user.id, CodePurpose::PasswordReset, email)
                    .await
                {
                    Ok(code) => {
                        spawn_send_code(
                            &iam.pool,
                            &iam.mailer,
                            &iam.master_key.read().clone(),
                            email,
                            &code,
                            CodePurpose::PasswordReset,
                            locale_of(&headers),
                            &user.id,
                        );
                        let ua = headers
                            .get("user-agent")
                            .and_then(|v| v.to_str().ok())
                            .unwrap_or("");
                        store::record_auth_event(
                            &iam.pool,
                            Some(&user.id),
                            &user.username,
                            "password_reset_requested",
                            &ip.0,
                            ua,
                            "",
                        )
                        .await;
                    }
                    Err(e) => return Err(e.into()),
                }
            }
        }
    }
    Ok((StatusCode::ACCEPTED, Json(json!({ "accepted": true }))).into_response())
}

/// POST /auth/password/reset/confirm:忘记密码第二步(消费码 → 改密 +
/// token_version+1 全端登出)。密码格式先校验(码不被无效请求烧掉);
/// 用户未命中/停用/admin 与码错误同形(400 invalid_code,不泄露存在性)。
pub(crate) async fn password_reset_confirm(
    State(iam): State<IamState>,
    ip: crate::client_ip::ClientIp,
    peer: crate::client_ip::PeerIp,
    Json(body): Json<PasswordResetConfirmRequest>,
) -> IamResult<Response> {
    // MEITNERIUM_V1 D2:执行面键与记录面值分离(unknown 回退 socket 对端)。
    ensure_auth_rate(&iam, ip.enforcement_key(&peer.0)).await?;
    // GRANITE_V1 D12:策略化校验(与注册同源读取)
    let password_policy = settings::password_policy(&iam.pool).await?;
    if let Err(reason) = password_policy.validate(&body.new_password) {
        return Err(err(StatusCode::BAD_REQUEST, "invalid_password", reason));
    }
    let Some(user) = find_by_identifier(&iam.pool, body.username_or_email.trim()).await? else {
        return Err(err(
            StatusCode::BAD_REQUEST,
            "invalid_code",
            "verification code invalid",
        ));
    };
    if user.is_active == 0 || user.is_admin != 0 {
        return Err(err(
            StatusCode::BAD_REQUEST,
            "invalid_code",
            "verification code invalid",
        ));
    }
    verification::consume(
        &iam.pool,
        &user.id,
        CodePurpose::PasswordReset,
        &body.code,
        None,
    )
    .await
    .map_err(code_consume_error)?;
    let hash = password::hash_password(&body.new_password)
        .map_err(|_| IamError::from(AccountError::Password))?;
    store::set_password(&iam.pool, &user.id, &hash).await?;
    store::bump_token_version(&iam.pool, &user.id).await?;
    store::record_auth_event(
        &iam.pool,
        Some(&user.id),
        &user.username,
        "password_reset_completed",
        &ip.0,
        "",
        "",
    )
    .await;
    Ok((StatusCode::OK, Json(json!({ "ok": true }))).into_response())
}
