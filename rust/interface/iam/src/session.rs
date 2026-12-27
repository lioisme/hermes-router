//! Session lifecycle endpoints (2026-12-13 owner brief §9).
//!
//! Every login creates a `user_sessions` row; access/refresh JWTs carry `sid`.
//! Logout revokes the current row. Users can list, revoke or delete their own
//! sessions; `revoke-all` bumps `token_version` and revokes every row.

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use hermes_router_account::store;
use hermes_router_identity_types::session_store;
use serde::Deserialize;
use serde_json::json;

use crate::state::{require_user, IamResult, IamState};

/// POST /auth/logout: revoke the current session.
pub(crate) async fn logout(State(iam): State<IamState>, headers: HeaderMap) -> IamResult<Response> {
    let user = require_user(&iam, &headers).await?;
    let now = hermes_core_primitives::time::now_epoch();
    if let Some(sid) = current_sid(&iam, &headers) {
        let _ = session_store::revoke_owned(&iam.pool, &user.id, &sid, "logout", now).await;
        store::record_auth_event(
            &iam.pool,
            Some(&user.id),
            &user.username,
            "session_revoked",
            "",
            "",
            "logout",
        )
        .await;
    }
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// POST /auth/sessions/revoke-all: account-wide revocation.
pub(crate) async fn revoke_all(
    State(iam): State<IamState>,
    headers: HeaderMap,
    ip: crate::client_ip::ClientIp,
) -> IamResult<Response> {
    let user = require_user(&iam, &headers).await?;
    let now = hermes_core_primitives::time::now_epoch();
    store::bump_token_version(&iam.pool, &user.id).await?;
    let revoked = session_store::revoke_all(&iam.pool, &user.id, "revoke_all", now).await?;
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
    tracing::info!(user_id = %user.id, revoked, "user revoked all sessions");
    Ok(Json(json!({
        "ok": true,
        "token_version": token_version,
        "scope": "all-sessions",
        "revoked": revoked,
    }))
    .into_response())
}

/// GET /auth/sessions: the caller's sessions, newest first.
pub(crate) async fn list_sessions(
    State(iam): State<IamState>,
    headers: HeaderMap,
) -> IamResult<Json<serde_json::Value>> {
    let user = require_user(&iam, &headers).await?;
    let current = current_sid(&iam, &headers);
    let rows = session_store::list(&iam.pool, &user.id).await?;
    let now = hermes_core_primitives::time::now_epoch();
    Ok(Json(json!({
        "object": "list",
        "data": rows.iter().map(|row| {
            let is_current = current.as_deref() == Some(row.id.as_str());
            let status = if row.revoked_at.is_some() {
                "revoked"
            } else if row.expires_at <= now {
                "expired"
            } else if is_current {
                "current"
            } else {
                "active"
            };
            json!({
                "id": row.id,
                "user_agent": row.user_agent,
                "ip": row.ip,
                "created_at": row.created_at,
                "last_seen_at": row.last_seen_at,
                "expires_at": row.expires_at,
                "revoked_at": row.revoked_at,
                "revoked_reason": row.revoked_reason,
                "current": is_current,
                "active": row.revoked_at.is_none() && row.expires_at > now,
                "status": status,
            })
        }).collect::<Vec<_>>(),
        "total": rows.len(),
    })))
}

#[derive(Debug, Deserialize)]
pub(crate) struct SessionBatchRequest {
    ids: Vec<String>,
    /// `revoke` (keep the row, block it) or `delete` (remove the row).
    op: String,
}

/// POST /auth/sessions/batch: partial-success revoke/delete of owned rows.
pub(crate) async fn batch_sessions(
    State(iam): State<IamState>,
    headers: HeaderMap,
    ip: crate::client_ip::ClientIp,
    Json(body): Json<SessionBatchRequest>,
) -> IamResult<Json<serde_json::Value>> {
    let user = require_user(&iam, &headers).await?;
    let op = match body.op.as_str() {
        "revoke" | "delete" => body.op.as_str(),
        _ => {
            return Err(crate::state::err(
                StatusCode::BAD_REQUEST,
                "batch_op_rejected",
                "op must be revoke or delete",
            ))
        }
    };
    if body.ids.is_empty() || body.ids.len() > 100 {
        return Err(crate::state::err(
            StatusCode::BAD_REQUEST,
            "batch_invalid_ids",
            "ids must contain 1..100 session ids",
        ));
    }
    let now = hermes_core_primitives::time::now_epoch();
    let mut results = Vec::with_capacity(body.ids.len());
    for id in &body.ids {
        let ok = if op == "delete" {
            session_store::delete_owned(&iam.pool, &user.id, id).await?
        } else {
            session_store::revoke_owned(&iam.pool, &user.id, id, "manual", now).await?
        };
        results.push(json!({ "id": id, "ok": ok }));
    }
    let ua = headers
        .get("user-agent")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let succeeded = results.iter().filter(|r| r["ok"] == json!(true)).count();
    store::record_auth_event(
        &iam.pool,
        Some(&user.id),
        &user.username,
        "session_revoked",
        &ip.0,
        ua,
        &format!("{op}:{succeeded}/{}", body.ids.len()),
    )
    .await;
    Ok(Json(json!({
        "results": results,
        "succeeded": succeeded,
        "failed": body.ids.len() - succeeded,
    })))
}

fn current_sid(iam: &IamState, headers: &HeaderMap) -> Option<String> {
    let token = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(str::trim)
        .filter(|v| !v.is_empty())?;
    iam.jwt.verify_access(token).ok().map(|claims| claims.sid)
}
