//! Per-session persistence (2026-12-13 owner brief §9).
//!
//! Access and refresh JWTs carry `sid`; refresh tokens additionally carry a
//! rotating `jti`. Revocation is a row update plus an auth-epoch bump so the
//! in-process auth cache drops the entry immediately. Expired rows are pruned
//! by maintenance; revoked rows are kept briefly for audit.

use hermes_router_db::changes::{self, Scope};
use sqlx::SqlitePool;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct SessionRow {
    pub id: String,
    pub user_id: String,
    pub refresh_jti: String,
    pub user_agent: String,
    pub ip: String,
    pub created_at: i64,
    pub last_seen_at: i64,
    pub expires_at: i64,
    pub revoked_at: Option<i64>,
    pub revoked_reason: String,
}

/// UUIDv7 id for a session or refresh jti.
pub fn new_id() -> String {
    uuid::Uuid::now_v7().to_string()
}

const COLS: &str =
    "id, user_id, refresh_jti, user_agent, ip, created_at, last_seen_at, expires_at, revoked_at, revoked_reason";

/// Hard cap per user; the oldest sessions are dropped on login.
const MAX_SESSIONS_PER_USER: i64 = 100;

#[allow(clippy::too_many_arguments)]
pub async fn create(
    pool: &SqlitePool,
    sid: &str,
    user_id: &str,
    jti: &str,
    user_agent: &str,
    ip: &str,
    now: i64,
    expires_at: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO user_sessions (id, user_id, refresh_jti, user_agent, ip, created_at, last_seen_at, expires_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(sid)
    .bind(user_id)
    .bind(jti)
    .bind(user_agent)
    .bind(ip)
    .bind(now)
    .bind(now)
    .bind(expires_at)
    .execute(pool)
    .await?;
    let evicted = sqlx::query_scalar::<_, String>(
        "DELETE FROM user_sessions WHERE id IN (\
            SELECT id FROM user_sessions WHERE user_id = ? \
            ORDER BY last_seen_at DESC, id DESC LIMIT -1 OFFSET ?) RETURNING id",
    )
    .bind(user_id)
    .bind(MAX_SESSIONS_PER_USER)
    .fetch_all(pool)
    .await?;
    for id in evicted {
        changes::notify(pool, Scope::SessionRevoked(id));
    }
    Ok(())
}

pub async fn find(pool: &SqlitePool, sid: &str) -> Result<Option<SessionRow>, sqlx::Error> {
    sqlx::query_as::<_, SessionRow>(&format!("SELECT {COLS} FROM user_sessions WHERE id = ?"))
        .bind(sid)
        .fetch_optional(pool)
        .await
}

pub async fn list(pool: &SqlitePool, user_id: &str) -> Result<Vec<SessionRow>, sqlx::Error> {
    sqlx::query_as::<_, SessionRow>(&format!(
        "SELECT {COLS} FROM user_sessions WHERE user_id = ? ORDER BY last_seen_at DESC, id DESC"
    ))
    .bind(user_id)
    .fetch_all(pool)
    .await
}

/// Rotate the refresh jti and extend the session. Returns false when the old
/// jti no longer matches (replay or a concurrent refresh).
#[allow(clippy::too_many_arguments)]
pub async fn rotate(
    pool: &SqlitePool,
    sid: &str,
    old_jti: &str,
    new_jti: &str,
    user_agent: &str,
    ip: &str,
    now: i64,
    expires_at: i64,
) -> Result<bool, sqlx::Error> {
    let updated = sqlx::query(
        "UPDATE user_sessions SET refresh_jti = ?, user_agent = ?, ip = ?, last_seen_at = ?, expires_at = ? \
         WHERE id = ? AND refresh_jti = ? AND revoked_at IS NULL AND expires_at > ?",
    )
    .bind(new_jti)
    .bind(user_agent)
    .bind(ip)
    .bind(now)
    .bind(expires_at)
    .bind(sid)
    .bind(old_jti)
    .bind(now)
    .execute(pool)
    .await?
    .rows_affected();
    Ok(updated > 0)
}

pub async fn revoke(
    pool: &SqlitePool,
    sid: &str,
    reason: &str,
    now: i64,
) -> Result<bool, sqlx::Error> {
    let updated = sqlx::query(
        "UPDATE user_sessions SET revoked_at = ?, revoked_reason = ? \
         WHERE id = ? AND revoked_at IS NULL",
    )
    .bind(now)
    .bind(reason)
    .bind(sid)
    .execute(pool)
    .await?
    .rows_affected();
    if updated > 0 {
        hermes_core_primitives::auth_epoch::bump();
        changes::notify(pool, Scope::SessionRevoked(sid.to_owned()));
    }
    Ok(updated > 0)
}

pub async fn revoke_owned(
    pool: &SqlitePool,
    user_id: &str,
    sid: &str,
    reason: &str,
    now: i64,
) -> Result<bool, sqlx::Error> {
    let updated = sqlx::query(
        "UPDATE user_sessions SET revoked_at = ?, revoked_reason = ? \
         WHERE id = ? AND user_id = ? AND revoked_at IS NULL",
    )
    .bind(now)
    .bind(reason)
    .bind(sid)
    .bind(user_id)
    .execute(pool)
    .await?
    .rows_affected();
    if updated > 0 {
        hermes_core_primitives::auth_epoch::bump();
        changes::notify(pool, Scope::SessionRevoked(sid.to_owned()));
    }
    Ok(updated > 0)
}

pub async fn revoke_all(
    pool: &SqlitePool,
    user_id: &str,
    reason: &str,
    now: i64,
) -> Result<u64, sqlx::Error> {
    let updated = sqlx::query(
        "UPDATE user_sessions SET revoked_at = ?, revoked_reason = ? \
         WHERE user_id = ? AND revoked_at IS NULL",
    )
    .bind(now)
    .bind(reason)
    .bind(user_id)
    .execute(pool)
    .await?
    .rows_affected();
    hermes_core_primitives::auth_epoch::bump();
    changes::notify(pool, Scope::AccountRevoked(user_id.to_owned()));
    Ok(updated)
}

pub async fn delete_owned(
    pool: &SqlitePool,
    user_id: &str,
    sid: &str,
) -> Result<bool, sqlx::Error> {
    let deleted = sqlx::query("DELETE FROM user_sessions WHERE id = ? AND user_id = ?")
        .bind(sid)
        .bind(user_id)
        .execute(pool)
        .await?
        .rows_affected();
    if deleted > 0 {
        hermes_core_primitives::auth_epoch::bump();
        changes::notify(pool, Scope::SessionRevoked(sid.to_owned()));
    }
    Ok(deleted > 0)
}

/// Drop expired rows and revoked rows older than seven days.
pub async fn prune_expired(pool: &SqlitePool, now: i64) -> Result<u64, sqlx::Error> {
    Ok(sqlx::query(
        "DELETE FROM user_sessions WHERE expires_at <= ? OR (revoked_at IS NOT NULL AND revoked_at <= ?)",
    )
    .bind(now)
    .bind(now - 7 * 86_400)
    .execute(pool)
    .await?
    .rows_affected())
}
