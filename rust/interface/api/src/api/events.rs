//! A stream owns only three passive watches and a deadline. Dropping the body unsubscribes.
use crate::{auth::AdminContext, db::provider_instances, BusinessState, GatewayError};
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use hermes_core_primitives::time::now_epoch_millis;
use hermes_router_db::changes::{subscribe, Scope, Topic};
use hermes_router_http_auth::core::{authenticate_bound, bearer_from_headers};
use hermes_router_platform::error::err_invalid_api_key;
use std::convert::Infallible;
use std::time::Duration;
use tokio::sync::Semaphore;

static CONNECTIONS: Semaphore = Semaphore::const_new(4096);

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Filter {
    instance_uid: Option<String>,
}

pub(crate) async fn listen<const ADMIN: bool>(
    State(app): State<BusinessState>,
    headers: HeaderMap,
    Path(topic): Path<String>,
    Query(filter): Query<Filter>,
) -> Result<Response, GatewayError> {
    let denied = || GatewayError::unauthorized(err_invalid_api_key("session"));
    let token = bearer_from_headers(&headers).ok_or_else(denied)?;
    let permit = CONNECTIONS.try_acquire().map_err(|_| {
        GatewayError::rate_limit_requests_msg("Too many event streams".to_string(), 5)
    })?;
    let pool = &app.pool;
    let (user, expires, (mut account, mut session)) =
        authenticate_bound(&app.auth, token, |id, sid| {
            (
                subscribe(pool, Scope::AccountRevoked(id.to_owned())),
                subscribe(pool, Scope::SessionRevoked(sid.to_owned())),
            )
        })
        .await?;
    if ADMIN {
        AdminContext::check(&user)?;
    }
    let topic = match topic.as_str() {
        "calls" => Topic::Calls,
        "wallet" => Topic::Wallet,
        "credentials" => Topic::Credentials,
        _ => return Err(GatewayError::bad_request("unknown event topic")),
    };
    let scope = match filter.instance_uid {
        Some(uid) if ADMIN && topic == Topic::Credentials => {
            let instance = provider_instances::find_by_uid(pool, &uid)
                .await?
                .ok_or_else(super::provider_credentials::instance_not_found)?;
            Scope::Instance(instance.id)
        }
        Some(_) => return Err(GatewayError::bad_request("unexpected instance_uid")),
        None if ADMIN => Scope::Admin(topic),
        None => Scope::User(topic, user.id.clone()),
    };
    let mut list = subscribe(pool, scope);
    let until = expires.saturating_mul(1000);
    let remaining = until.saturating_sub(now_epoch_millis());
    if remaining <= 0 || account.pending() || session.pending() {
        return Err(denied());
    }
    let deadline = tokio::time::sleep(Duration::from_millis(remaining as u64));
    let closed = pool.close_event();
    let stream = async_stream::stream! {
        let _permit = permit;
        tokio::pin!(deadline, closed);
        let mut ready = true;
        loop {
            tokio::select! {
                biased;
                _ = &mut closed => break,
                _ = &mut deadline => break,
                _ = account.changed() => break,
                _ = session.changed() => break,
                _ = async { if !ready { list.changed().await; } } => {}
            }
            if now_epoch_millis() >= until || account.pending() || session.pending() {
                break;
            }
            let name = if ready { "ready" } else { "change" };
            ready = false;
            yield Ok::<_, Infallible>(Event::default().event(name).data("{}"));
        }
    };
    Ok((
        [
            ("x-accel-buffering", "no"),
            ("cache-control", "no-store, no-transform"),
        ],
        Sse::new(stream).keep_alive(KeepAlive::default()),
    )
        .into_response())
}
