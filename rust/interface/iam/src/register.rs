//! `POST /auth/register`(TERRA_V1 D7:自 `lib.rs` 逐字节平移,零行为变化)。

use crate::state::{
    email_violation, ensure_auth_rate, ensure_email_enabled, err, invite_gate_error, locale_of,
    IamError, IamResult, IamState,
};
use crate::verification::send_code;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::Json;
use hermes_router_account::email_policy;
use hermes_router_account::password;
use hermes_router_account::reserved;
use hermes_router_account::settings;
use hermes_router_account::store;
use hermes_router_account::verification;
use hermes_router_account::verification::CodePurpose;
use hermes_router_account::AccountError;
use serde::Deserialize;
use serde_json::json;
#[derive(Debug, Deserialize)]
pub(crate) struct RegisterRequest {
    username: String,
    /// ATLAS_V1 D4:可空 —— email_enabled=false 时整体忽略(即使提供也存 NULL)
    email: Option<String>,
    password: String,
    /// RUTHENIUM_V1 D11/V95:邀请码(可选;总闸关闭 = 忽略,与 email 关闭同径;
    /// OAuth 建号腿不消费,N9 登记)
    #[serde(default)]
    invite: Option<String>,
}

/// POST /auth/register:注册(开关:registration_enabled;保留名单 PORTAL_V3 D6)。
/// ATLAS_V1 D4:email 可选 —— email_enabled=true 时必填(缺失 400 email_required),
/// =false 时整体忽略(即使提供也存 NULL,邮箱能力随开关整体关闭);
/// **YTTERBIUM_V1 D2(业主令②):「首个注册用户成管」判定已下沉 account::store::register**
/// —— 呈现层不再推导 is_first,也无旗标可传(旧 ATLAS_V1 D11 上移策略作废)。
/// email_verification_enabled 开启 → 置验证位 0 并发码(异步;失败不阻断注册)。
pub(crate) async fn register(
    State(iam): State<IamState>,
    headers: HeaderMap,
    ip: crate::client_ip::ClientIp,
    peer: crate::client_ip::PeerIp,
    Json(body): Json<RegisterRequest>,
) -> IamResult<Response> {
    // MEITNERIUM_V1 D2:执行面键与记录面值分离(unknown 回退 socket 对端)。
    ensure_auth_rate(&iam, ip.enforcement_key(&peer.0)).await?;
    if !settings::registration_enabled(&iam.pool).await? {
        return Err(err(
            StatusCode::FORBIDDEN,
            "registration_disabled",
            "registration is disabled by the administrator",
        ));
    }
    let username = body.username.trim();
    // GRANITE_V1 D12:身份策略 settings 化(缺省 4..=7 仅英数;稳定 code 不变)
    let username_policy = settings::username_policy(&iam.pool).await?;
    if let Err(reason) = username_policy.validate(username) {
        return Err(err(StatusCode::BAD_REQUEST, "invalid_username", reason));
    }
    let password_policy = settings::password_policy(&iam.pool).await?;
    if let Err(reason) = password_policy.validate(&body.password) {
        return Err(err(StatusCode::BAD_REQUEST, "invalid_password", reason));
    }
    // ATLAS_V1 D4:邮箱按开关三态 —— 开=必填且校验;关=整体忽略存 NULL
    let email_enabled = settings::email_enabled(&iam.pool).await?;
    let email = match body
        .email
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) if email_enabled => {
            let normalized = raw.to_lowercase();
            // MERIDIAN_V1 D8:邮箱准入统一门(语法/域名策略/一次性域名/别名)
            if let Err(v) = email_policy::ensure_email_allowed(&iam.pool, &normalized).await {
                return Err(email_violation(v));
            }
            if store::find_by_email(&iam.pool, &normalized)
                .await?
                .is_some()
            {
                return Err(err(
                    StatusCode::CONFLICT,
                    "email_taken",
                    "email already taken",
                ));
            }
            Some(normalized)
        }
        // 开关关闭:忽略所提供的邮箱(ATLAS_V1 D4)
        Some(_) => None,
        None if email_enabled => {
            return Err(err(
                StatusCode::BAD_REQUEST,
                "email_required",
                "email is required while the email capability is enabled",
            ));
        }
        None => None,
    };
    if reserved::exists(&iam.pool, username).await? {
        return Err(err(
            StatusCode::CONFLICT,
            "username_reserved",
            "username is reserved",
        ));
    }
    if store::find_by_username(&iam.pool, username)
        .await?
        .is_some()
    {
        return Err(err(
            StatusCode::CONFLICT,
            "username_taken",
            "username already taken",
        ));
    }
    let pw_hash = password::hash_password(&body.password)
        .map_err(|_| IamError::from(AccountError::Password))?;
    let id = hermes_router_account::store::new_user_id();
    // RUTHENIUM_V1 D11/V96:「预检 → 建户 → 消费」同事务 —— 邀请消费失败
    // (无效/停用/过期/超限/已领取/自邀)整体回滚,用户行零残留。
    // INVITE_REQUIRED_V1:invite_required 与总闸分离 —— 必填时无码即拒,
    // 有码则无论总闸是否开启都消费。
    let invite_wanted = body
        .invite
        .as_deref()
        .map(str::trim)
        .filter(|c| !c.is_empty());
    let invite_required = settings::invite_required(&iam.pool).await?;
    if invite_required && invite_wanted.is_none() {
        return Err(err(
            StatusCode::BAD_REQUEST,
            "invite_required",
            "an invite code is required to register",
        ));
    }
    let invite_active = if invite_wanted.is_some() {
        invite_required || settings::invite_enabled(&iam.pool).await?
    } else {
        false
    };
    let mut tx = iam.pool.begin_with("BEGIN IMMEDIATE").await?;
    let user = store::register(&mut *tx, &id, username, email.as_deref(), &pw_hash).await?;
    if let (Some(code), true) = (invite_wanted, invite_active) {
        let now = hermes_core_primitives::time::now_epoch();
        if let Err(e) = hermes_router_invite::consume(&mut tx, code, &user.id, now).await {
            return Err(invite_gate_error(e));
        }
    }
    tx.commit().await?;
    // YTTERBIUM_V1 D2(业主令②):首管判定已内置于 account::store::register
    // (零用户分支),此处只做日志呈现 —— 不再由呈现层推导 is_first 也无旗标可传。
    if user.is_admin != 0 {
        tracing::info!(user_id = %user.id, "first registered user promoted to admin");
    }
    // GRANITE_V1 D11:注册事件 + 登录快照(审计旁路,失败不阻断)
    let ua = headers
        .get("user-agent")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    store::record_auth_event(
        &iam.pool,
        Some(&user.id),
        username,
        "register",
        &ip.0,
        ua,
        "",
    )
    .await;
    if invite_active {
        store::record_auth_event(
            &iam.pool,
            Some(&user.id),
            username,
            "invite_redeemed",
            &ip.0,
            ua,
            "registration",
        )
        .await;
    }
    store::touch_login_snapshot(&iam.pool, &user.id, &ip.0).await;
    // 邮箱验证:开关开启且已绑定邮箱 → 置未验证 + 发码(异步;发码失败不阻断注册)
    let mut verification_required = false;
    if let Some(email) = &user.email {
        if settings::email_verification_enabled(&iam.pool).await? {
            ensure_email_enabled(&iam).await?;
            store::update_profile(&iam.pool, &user.id, None, None, Some(false)).await?;
            match verification::issue(&iam.pool, &user.id, CodePurpose::Register, email).await {
                Ok(code) => {
                    send_code(
                        &iam.pool,
                        &iam.mailer,
                        &crate::state::master_key_of(&iam),
                        email,
                        &code,
                        CodePurpose::Register,
                        locale_of(&headers),
                        &user.id,
                    )
                    .await;
                    verification_required = true;
                }
                Err(e) => {
                    tracing::error!(error = %e, "verification code issue failed after register")
                }
            }
        }
    }
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "user": user.public(),
            "email_verification_required": verification_required,
        })),
    )
        .into_response())
}
