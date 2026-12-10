//! 自助资料(PORTAL_V3 D5,全部密码确认;TERRA_V1 D7:自 `lib.rs` 逐字节平移):
//! `PUT /auth/username` / `PUT /auth/password`。

use crate::state::{err, require_user, verify_current_password, IamError, IamResult, IamState};
use axum::extract::State;
use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::Json;
use hermes_router_account::password;
use hermes_router_account::reserved;
use hermes_router_account::settings;
use hermes_router_account::store;
use hermes_router_account::AccountError;
use serde::Deserialize;
use serde_json::json;
#[derive(Debug, Deserialize)]
pub(crate) struct UsernameChangeRequest {
    username: String,
    current_password: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct PasswordChangeRequest {
    current_password: String,
    new_password: String,
}

/// PUT /auth/username:自助改名(验旧密码 → 保留名单 409 → UNIQUE 409 → 更新;
/// JWT sub 为 UUIDv7,改名不失效既有令牌)。
pub(crate) async fn update_username(
    State(iam): State<IamState>,
    headers: HeaderMap,
    ip: crate::client_ip::ClientIp,
    Json(body): Json<UsernameChangeRequest>,
) -> IamResult<Response> {
    let user = require_user(&iam, &headers).await?;
    verify_current_password(&user, &body.current_password).await?;
    let username = body.username.trim();
    // GRANITE_V1 D12:策略化校验(自助改名面)
    let username_policy = settings::username_policy(&iam.pool).await?;
    if let Err(reason) = username_policy.validate(username) {
        return Err(err(StatusCode::BAD_REQUEST, "invalid_username", reason));
    }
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
    store::update_profile(&iam.pool, &user.id, Some(username), None, None).await?;
    let ua = headers
        .get("user-agent")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    store::record_auth_event(
        &iam.pool,
        Some(&user.id),
        username,
        "username_changed",
        &ip.0,
        ua,
        &format!("from={}", user.username),
    )
    .await;
    Ok((
        StatusCode::OK,
        Json(json!({ "ok": true, "username": username })),
    )
        .into_response())
}

/// PUT /auth/password:自助改密(验旧密码 → 改密 + token_version+1 全端登出;
/// 「两遍新密码」一致性为前端校验契约,服务端收单值)。
pub(crate) async fn update_password(
    State(iam): State<IamState>,
    headers: HeaderMap,
    ip: crate::client_ip::ClientIp,
    Json(body): Json<PasswordChangeRequest>,
) -> IamResult<Response> {
    let user = require_user(&iam, &headers).await?;
    verify_current_password(&user, &body.current_password).await?;
    // GRANITE_V1 D12:策略化校验(自助改密面)
    let password_policy = settings::password_policy(&iam.pool).await?;
    if let Err(reason) = password_policy.validate(&body.new_password) {
        return Err(err(StatusCode::BAD_REQUEST, "invalid_password", reason));
    }
    let hash = password::hash_password(&body.new_password)
        .map_err(|_| IamError::from(AccountError::Password))?;
    store::set_password(&iam.pool, &user.id, &hash).await?;
    store::bump_token_version(&iam.pool, &user.id).await?;
    let ua = headers
        .get("user-agent")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    store::record_auth_event(
        &iam.pool,
        Some(&user.id),
        &user.username,
        "password_changed",
        &ip.0,
        ua,
        "self-service",
    )
    .await;
    Ok((StatusCode::OK, Json(json!({ "ok": true }))).into_response())
}
