//! 会话生命周期端点(IRIDIUM_V1 D1.5;业主令③)。
//!
//! 设计前提 = **服务端无会话状态**(ADR-IR-01):access/refresh 均自包含,
//! 多端登录天然并存,refresh 长期有效。因此:
//! * `POST /auth/logout` —— **纯客户端动作的确认位**。服务端零状态可清,
//!   只回 204;客户端据此丢弃本地令牌。若需让**其它设备**同时下线,用
//!   `POST /auth/sessions/revoke-all`(账户级全域吊销)。
//! * `POST /auth/sessions/revoke-all` —— `token_version` 自增,全网零滞后
//!   (改密/禁用同闸)。这是「批量管理吊销」的账户级原语;跨用户批量吊销
//!   住管理面(`POST /admin/users/revoke-sessions`)。
//!
//! 不提供「设备列表」:那要求服务端逐会话记账,与令③ 的无状态要求直接冲突。
//! 诚实契约 > 伪造一个看起来完整的界面。

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use hermes_router_account::store;
use serde_json::json;

use crate::state::{require_user, IamResult, IamState};

/// POST /auth/logout:204。无状态服务端无可撤销的会话行。
pub(crate) async fn logout() -> Response {
    StatusCode::NO_CONTENT.into_response()
}

/// POST /auth/sessions/revoke-all:全域吊销(本请求的令牌也随即失效)。
pub(crate) async fn revoke_all(
    State(iam): State<IamState>,
    headers: HeaderMap,
    ip: crate::client_ip::ClientIp,
) -> IamResult<Response> {
    let user = require_user(&iam, &headers).await?;
    store::bump_token_version(&iam.pool, &user.id).await?;
    let token_version = store::find_by_id(&iam.pool, &user.id)
        .await?
        .map(|u| u.token_version)
        .unwrap_or(0);
    let ua = headers
        .get("user-agent")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    store::record_auth_event(
        &iam.pool,
        Some(&user.id),
        &user.username,
        "session_revoked",
        &ip.0,
        ua,
        "all-sessions",
    )
    .await;
    tracing::info!(user_id = %user.id, "user revoked all sessions");
    Ok(Json(json!({
        "ok": true,
        "token_version": token_version,
        // 契约披露:无逐设备吊销面(无状态设计);本调用即全域吊销。
        "scope": "all-sessions",
    }))
    .into_response())
}
