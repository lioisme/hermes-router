//! Durable settlement intents (CALL_LEDGER_DECOUPLE_V1).
//!
//! The request transaction only enqueues an intent; the economy worker claims
//! it later and posts the wallet/ledger writes in its own transaction. The row
//! is generic on purpose: commerce knows nothing about call_logs or models.

use sqlx::{SqliteConnection, SqlitePool};

/// Delivery attempts before an intent is parked as `dead` for operator replay.
pub const MAX_ATTEMPTS: i64 = 10;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ClaimedIntent {
    pub id: i64,
    pub event_id: String,
    pub event_type: String,
    pub subject_user_id: String,
    pub amount_micros: i64,
    pub payload: String,
    pub attempts: i64,
}

pub struct NewIntent<'a> {
    pub event_id: &'a str,
    pub event_type: &'a str,
    pub subject_user_id: &'a str,
    pub amount_micros: i64,
    pub payload: &'a str,
    pub now: i64,
}

/// Enqueue exactly once per `event_id`. Returns `false` on replay.
pub async fn enqueue_tx(
    conn: &mut SqliteConnection,
    intent: NewIntent<'_>,
) -> Result<bool, sqlx::Error> {
    let inserted = sqlx::query(
        "INSERT OR IGNORE INTO settlement_outbox \
         (event_id, event_type, payload, status, attempts, next_attempt_at, \
          subject_user_id, amount_micros, created_at, updated_at) \
         VALUES (?, ?, ?, 'pending', 0, ?, ?, ?, ?, ?)",
    )
    .bind(intent.event_id)
    .bind(intent.event_type)
    .bind(intent.payload)
    .bind(intent.now)
    .bind(intent.subject_user_id)
    .bind(intent.amount_micros)
    .bind(intent.now)
    .bind(intent.now)
    .execute(conn)
    .await?
    .rows_affected();
    Ok(inserted > 0)
}

/// Claim up to `limit` due intents. `attempts` is incremented at claim time so
/// a crash mid-settlement is counted and eventually parked as `dead`.
pub async fn claim_batch(
    pool: &SqlitePool,
    now: i64,
    limit: i64,
) -> Result<Vec<ClaimedIntent>, sqlx::Error> {
    sqlx::query_as(
        "UPDATE settlement_outbox SET status = 'processing', attempts = attempts + 1, \
             updated_at = ? \
         WHERE id IN (SELECT id FROM settlement_outbox \
                      WHERE status = 'pending' AND next_attempt_at <= ? \
                      ORDER BY id LIMIT ?) \
         RETURNING id, event_id, event_type, subject_user_id, amount_micros, payload, attempts",
    )
    .bind(now)
    .bind(now)
    .bind(limit)
    .fetch_all(pool)
    .await
}

/// Re-claim intents whose economic transaction committed but whose call-log
/// projection has not been written yet. Re-settling is idempotent.
pub async fn claim_unprojected(
    pool: &SqlitePool,
    now: i64,
    limit: i64,
) -> Result<Vec<ClaimedIntent>, sqlx::Error> {
    sqlx::query_as(
        "UPDATE settlement_outbox SET status = 'processing', updated_at = ? \
         WHERE id IN (SELECT id FROM settlement_outbox \
                      WHERE status = 'done' AND projected_at IS NULL \
                      ORDER BY id LIMIT ?) \
         RETURNING id, event_id, event_type, subject_user_id, amount_micros, payload, attempts",
    )
    .bind(now)
    .bind(limit)
    .fetch_all(pool)
    .await
}

/// Mark the economic transaction as committed. Call-log projection is a
/// separate, retriable step (`mark_projected` / `release_unprojected`).
pub async fn complete_tx(tx: &mut SqliteConnection, id: i64, now: i64) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE settlement_outbox SET status = 'done', last_error = NULL, updated_at = ? WHERE id = ?",
    )
    .bind(now)
    .bind(id)
    .execute(tx)
    .await?;
    Ok(())
}

pub async fn mark_projected(pool: &SqlitePool, id: i64, now: i64) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE settlement_outbox SET projected_at = ?, updated_at = ? WHERE id = ?")
        .bind(now)
        .bind(now)
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

/// Projection failed: keep the row `done` so the next pass only retries the
/// projection, never the money movement.
pub async fn release_unprojected(pool: &SqlitePool, id: i64, now: i64) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE settlement_outbox SET status = 'done', updated_at = ? WHERE id = ?")
        .bind(now)
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

/// Schedule a retry with bounded exponential backoff; park as `dead` after
/// [`MAX_ATTEMPTS`].
pub async fn retry(
    pool: &SqlitePool,
    id: i64,
    attempts: i64,
    error: &str,
    now: i64,
) -> Result<&'static str, sqlx::Error> {
    let dead = attempts >= MAX_ATTEMPTS;
    let status = if dead { "dead" } else { "pending" };
    let delay = if dead {
        0
    } else {
        1i64 << attempts.clamp(0, 8)
    };
    sqlx::query(
        "UPDATE settlement_outbox SET status = ?, next_attempt_at = ?, last_error = ?, \
             updated_at = ? WHERE id = ? AND status = 'processing'",
    )
    .bind(status)
    .bind(now + delay)
    .bind(error.chars().take(512).collect::<String>())
    .bind(now)
    .bind(id)
    .execute(pool)
    .await?;
    Ok(status)
}

/// Pending economic reservation for admission gating. Holds and intents
/// describe the same calls, so callers combine them with `max`, not a sum.
pub async fn pending_micros(pool: &SqlitePool, user_id: &str) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COALESCE(SUM(amount_micros), 0) FROM settlement_outbox \
         WHERE subject_user_id = ? AND status IN ('pending', 'processing')",
    )
    .bind(user_id)
    .fetch_one(pool)
    .await
}

pub async fn pending_count(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM settlement_outbox WHERE status IN ('pending', 'processing')",
    )
    .fetch_one(pool)
    .await
}

pub async fn dead_count(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT COUNT(*) FROM settlement_outbox WHERE status = 'dead'")
        .fetch_one(pool)
        .await
}

/// Recover rows left in `processing` by a crashed worker.
pub async fn recover_stuck(
    pool: &SqlitePool,
    stale_before: i64,
    now: i64,
) -> Result<u64, sqlx::Error> {
    let n = sqlx::query(
        "UPDATE settlement_outbox SET status = 'pending', next_attempt_at = ?, updated_at = ? \
         WHERE status = 'processing' AND updated_at < ?",
    )
    .bind(now)
    .bind(now)
    .bind(stale_before)
    .execute(pool)
    .await?
    .rows_affected();
    Ok(n)
}

/// Operator replay for a dead intent.
pub async fn replay_dead(pool: &SqlitePool, event_id: &str, now: i64) -> Result<bool, sqlx::Error> {
    let n = sqlx::query(
        "UPDATE settlement_outbox SET status = 'pending', attempts = 0, next_attempt_at = ?, \
             last_error = NULL, updated_at = ? WHERE event_id = ? AND status = 'dead'",
    )
    .bind(now)
    .bind(now)
    .bind(event_id)
    .execute(pool)
    .await?
    .rows_affected();
    Ok(n > 0)
}
