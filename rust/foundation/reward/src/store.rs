//! Promotion storage: gifts, tasks, activities, gift codes, claims and cards.
//!
//! Invariants:
//! * a gift is a decoupled payload (`balance | tokens | subscription`);
//! * an activity references exactly one gift and many tasks;
//! * a claim and its gift issue are inserted in the caller's transaction;
//!   fulfillment (wallet credit or quota card) runs in the same transaction;
//! * quota cards snapshot tokens/expiry/model names, so later gift edits never
//!   change an issued card;
//! * card consumption is idempotent by `request_id`;
//! * this crate only touches its own tables and never joins another domain.

use std::collections::HashMap;

use serde_json::Value;
use sqlx::{Row, SqliteConnection, SqlitePool};

use crate::model::{card_status, RewardError};

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct GiftRow {
    pub id: i64,
    pub code: String,
    pub kind: String,
    pub title: String,
    pub description: String,
    pub amount_micros: Option<i64>,
    pub tokens: Option<i64>,
    pub plan_code: Option<String>,
    pub valid_days: i64,
    pub is_enabled: i64,
    pub deleted_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct TaskRow {
    pub id: i64,
    pub code: String,
    pub task_kind: String,
    pub params: String,
    pub title: String,
    pub description: String,
    pub is_enabled: i64,
    pub deleted_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ActivityRow {
    pub id: i64,
    pub code: String,
    pub title: String,
    pub description: String,
    pub starts_at: Option<i64>,
    pub ends_at: Option<i64>,
    pub daily_limit: Option<i64>,
    pub per_user_limit: Option<i64>,
    pub total_limit: Option<i64>,
    pub popup: i64,
    pub is_enabled: i64,
    pub deleted_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ActivityClaimRow {
    pub id: i64,
    pub claim_uid: String,
    pub user_id: String,
    pub activity_id: i64,
    pub evidence: String,
    pub claimed_at: i64,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct QuotaCardRow {
    pub id: i64,
    pub card_uid: String,
    pub user_id: String,
    pub gift_id: Option<i64>,
    pub claim_id: Option<i64>,
    pub title: String,
    pub tokens_total: i64,
    pub tokens_used: i64,
    pub valid_from: i64,
    pub expires_at: Option<i64>,
    pub revoked_at: Option<i64>,
    pub created_at: i64,
}

impl QuotaCardRow {
    pub fn status(&self, now: i64) -> &'static str {
        card_status(
            self.tokens_used,
            self.tokens_total,
            self.expires_at,
            self.revoked_at,
            now,
        )
    }
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct QuotaCardUsageRow {
    pub id: i64,
    pub card_id: i64,
    pub request_id: String,
    pub virtual_model_id: i64,
    pub tokens: i64,
    pub covered_micros: i64,
    pub created_at: i64,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct GiftCodeBatchRow {
    pub id: i64,
    pub batch_uid: String,
    pub title: String,
    pub memo: String,
    pub quantity: i64,
    pub expires_at: Option<i64>,
    pub is_active: i64,
    pub created_by: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct GiftCodeRow {
    pub id: i64,
    pub batch_id: i64,
    pub code_hash: String,
    pub code_cipher: Option<Vec<u8>>,
    pub code_hint: String,
    pub max_uses: i64,
    pub expires_at: Option<i64>,
    pub is_active: i64,
    pub created_at: i64,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct GiftCodeClaimRow {
    pub id: i64,
    pub code_id: i64,
    pub user_id: String,
    pub redeemed_at: i64,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct GiftIssueRow {
    pub id: i64,
    pub gift_id: i64,
    pub user_id: String,
    pub activity_claim_id: Option<i64>,
    pub code_claim_id: Option<i64>,
    pub status: String,
    pub issued_ref: Option<String>,
    pub error: String,
    pub created_at: i64,
    pub issued_at: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CardPick {
    pub card_id: i64,
    pub remaining: i64,
}

#[derive(Debug, Clone)]
pub struct ClaimIssue {
    pub gift: GiftRow,
    pub issue_id: i64,
}

#[derive(Debug, Clone)]
pub struct ClaimOutcome {
    pub claim_id: i64,
    pub claim_uid: String,
    pub issues: Vec<ClaimIssue>,
}

#[derive(Debug, Clone)]
pub struct RedeemOutcome {
    pub code_claim_id: i64,
    pub issues: Vec<ClaimIssue>,
}

/// A sealed code ready for storage: plaintext never enters this layer.
#[derive(Debug, Clone)]
pub struct SealedGiftCode {
    pub code_hash: String,
    pub code_cipher: Vec<u8>,
    pub code_hint: String,
}

pub struct GiftUpsert<'a> {
    pub code: &'a str,
    pub kind: &'a str,
    pub title: &'a str,
    pub description: &'a str,
    pub amount_micros: Option<i64>,
    pub tokens: Option<i64>,
    pub plan_code: Option<&'a str>,
    pub valid_days: i64,
    pub is_enabled: bool,
    pub model_ids: &'a [i64],
    pub now: i64,
}

pub struct TaskUpsert<'a> {
    pub code: &'a str,
    pub task_kind: &'a str,
    pub params: &'a str,
    pub title: &'a str,
    pub description: &'a str,
    pub is_enabled: bool,
    pub now: i64,
}

pub struct ActivityUpsert<'a> {
    pub code: &'a str,
    pub title: &'a str,
    pub description: &'a str,
    pub gift_ids: &'a [i64],
    pub task_ids: &'a [i64],
    pub starts_at: Option<i64>,
    pub ends_at: Option<i64>,
    pub daily_limit: Option<i64>,
    pub per_user_limit: Option<i64>,
    pub total_limit: Option<i64>,
    pub popup: bool,
    pub is_enabled: bool,
    pub now: i64,
}

pub struct CodeBatchUpsert<'a> {
    pub gift_ids: &'a [i64],
    pub title: &'a str,
    pub memo: &'a str,
    pub expires_at: Option<i64>,
    pub created_by: Option<&'a str>,
    pub now: i64,
}

const GIFT_COLS: &str = "id, code, kind, title, description, amount_micros, tokens, plan_code, valid_days, is_enabled, deleted_at, created_at, updated_at";
const TASK_COLS: &str = "id, code, task_kind, params, title, description, is_enabled, deleted_at, created_at, updated_at";
const ACTIVITY_COLS: &str = "id, code, title, description, starts_at, ends_at, daily_limit, per_user_limit, total_limit, popup, is_enabled, deleted_at, created_at, updated_at";
const CARD_COLS: &str = "id, card_uid, user_id, gift_id, claim_id, title, tokens_total, tokens_used, valid_from, expires_at, revoked_at, created_at";
const BATCH_COLS: &str =
    "id, batch_uid, title, memo, quantity, expires_at, is_active, created_by, created_at";
const CODE_COLS: &str =
    "id, batch_id, code_hash, code_cipher, code_hint, max_uses, expires_at, is_active, created_at";
const ISSUE_COLS: &str = "id, gift_id, user_id, activity_claim_id, code_claim_id, status, issued_ref, error, created_at, issued_at";

fn is_unique(e: &sqlx::Error) -> bool {
    matches!(e, sqlx::Error::Database(d) if d.is_unique_violation())
}

// ─── Gifts ───────────────────────────────────────────────────────────────────

pub async fn create_gift(pool: &SqlitePool, input: &GiftUpsert<'_>) -> Result<i64, RewardError> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO gifts (code, kind, title, description, amount_micros, tokens, plan_code, valid_days, is_enabled, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) RETURNING id",
    )
    .bind(input.code)
    .bind(input.kind)
    .bind(input.title)
    .bind(input.description)
    .bind(input.amount_micros)
    .bind(input.tokens)
    .bind(input.plan_code)
    .bind(input.valid_days)
    .bind(i64::from(input.is_enabled))
    .bind(input.now)
    .bind(input.now)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| if is_unique(&e) { RewardError::CodeConflict } else { RewardError::Sql(e) })?;
    set_gift_models_tx(&mut tx, id, input.model_ids).await?;
    tx.commit().await?;
    Ok(id)
}

pub async fn update_gift(
    pool: &SqlitePool,
    id: i64,
    input: &GiftUpsert<'_>,
) -> Result<(), RewardError> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let updated = sqlx::query(
        "UPDATE gifts SET kind = ?, title = ?, description = ?, amount_micros = ?, tokens = ?, plan_code = ?, valid_days = ?, is_enabled = ?, updated_at = ? \
         WHERE id = ? AND deleted_at IS NULL",
    )
    .bind(input.kind)
    .bind(input.title)
    .bind(input.description)
    .bind(input.amount_micros)
    .bind(input.tokens)
    .bind(input.plan_code)
    .bind(input.valid_days)
    .bind(i64::from(input.is_enabled))
    .bind(input.now)
    .bind(id)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if updated == 0 {
        return Err(RewardError::NotFound);
    }
    set_gift_models_tx(&mut tx, id, input.model_ids).await?;
    tx.commit().await?;
    Ok(())
}

pub async fn set_gift_enabled(
    pool: &SqlitePool,
    id: i64,
    enabled: bool,
    now: i64,
) -> Result<(), RewardError> {
    let n = sqlx::query(
        "UPDATE gifts SET is_enabled = ?, updated_at = ? WHERE id = ? AND deleted_at IS NULL",
    )
    .bind(i64::from(enabled))
    .bind(now)
    .bind(id)
    .execute(pool)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(RewardError::NotFound);
    }
    Ok(())
}

/// Soft-delete a gift inside the caller's transaction.
///
/// A gift is a reusable template, not a ledger owner. Deleting it must never be
/// blocked by live references: linked live activities are disabled and
/// unlinked, linked batches are disabled (their codes stop redeeming), and the
/// caller receives the newly-disabled batch ids so it can release escrow in the
/// same transaction. Claims, issues, cards and wallet rows stay untouched.
pub async fn soft_delete_gift_tx(
    conn: &mut SqliteConnection,
    id: i64,
    now: i64,
) -> Result<Vec<i64>, RewardError> {
    let n = sqlx::query(
        "UPDATE gifts SET deleted_at = ?, is_enabled = 0, updated_at = ? \
         WHERE id = ? AND deleted_at IS NULL",
    )
    .bind(now)
    .bind(now)
    .bind(id)
    .execute(&mut *conn)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(RewardError::NotFound);
    }
    let batch_ids: Vec<i64> = sqlx::query_scalar(
        "SELECT b.id FROM gift_code_batch_gifts bg \
         JOIN gift_code_batches b ON b.id = bg.batch_id \
         WHERE bg.gift_id = ? AND b.deleted_at IS NULL AND b.is_active = 1 \
         ORDER BY b.id",
    )
    .bind(id)
    .fetch_all(&mut *conn)
    .await?;
    sqlx::query(
        "UPDATE activities SET is_enabled = 0, updated_at = ? \
         WHERE deleted_at IS NULL AND id IN \
           (SELECT activity_id FROM activity_gifts WHERE gift_id = ?)",
    )
    .bind(now)
    .bind(id)
    .execute(&mut *conn)
    .await?;
    sqlx::query("DELETE FROM activity_gifts WHERE gift_id = ?")
        .bind(id)
        .execute(&mut *conn)
        .await?;
    sqlx::query(
        "UPDATE gift_code_batches SET is_active = 0 \
         WHERE deleted_at IS NULL AND id IN \
           (SELECT batch_id FROM gift_code_batch_gifts WHERE gift_id = ?)",
    )
    .bind(id)
    .execute(&mut *conn)
    .await?;
    Ok(batch_ids)
}

pub async fn get_gift(pool: &SqlitePool, id: i64) -> Result<Option<GiftRow>, RewardError> {
    let sql = format!("SELECT {GIFT_COLS} FROM gifts WHERE id = ?");
    Ok(sqlx::query_as::<_, GiftRow>(&sql)
        .bind(id)
        .fetch_optional(pool)
        .await?)
}

pub async fn list_gifts_admin(
    pool: &SqlitePool,
    q: Option<&str>,
    kind: Option<&str>,
    limit: i64,
    offset: i64,
) -> Result<(Vec<GiftRow>, i64), RewardError> {
    let like = q.map(|v| format!("%{}%", v.replace('%', "\\%").replace('_', "\\_")));
    let mut clauses = vec!["deleted_at IS NULL"];
    if kind.is_some() {
        clauses.push("kind = ?");
    }
    if like.is_some() {
        clauses.push("(code LIKE ? ESCAPE '\\' OR title LIKE ? ESCAPE '\\')");
    }
    let cond = clauses.join(" AND ");
    let total_sql = format!("SELECT COUNT(*) FROM gifts WHERE {cond}");
    let mut total_q = sqlx::query_scalar::<_, i64>(&total_sql);
    if let Some(v) = kind {
        total_q = total_q.bind(v);
    }
    if let Some(v) = &like {
        total_q = total_q.bind(v).bind(v);
    }
    let total = total_q.fetch_one(pool).await?;
    let sql =
        format!("SELECT {GIFT_COLS} FROM gifts WHERE {cond} ORDER BY id DESC LIMIT ? OFFSET ?");
    let mut list_q = sqlx::query_as::<_, GiftRow>(&sql);
    if let Some(v) = kind {
        list_q = list_q.bind(v);
    }
    if let Some(v) = &like {
        list_q = list_q.bind(v).bind(v);
    }
    let rows = list_q.bind(limit).bind(offset).fetch_all(pool).await?;
    Ok((rows, total))
}

pub async fn gift_models(pool: &SqlitePool, gift_id: i64) -> Result<Vec<i64>, RewardError> {
    Ok(sqlx::query_scalar(
        "SELECT virtual_model_id FROM gift_models WHERE gift_id = ? ORDER BY virtual_model_id",
    )
    .bind(gift_id)
    .fetch_all(pool)
    .await?)
}

pub async fn gift_models_tx(
    conn: &mut SqliteConnection,
    gift_id: i64,
) -> Result<Vec<i64>, RewardError> {
    Ok(sqlx::query_scalar(
        "SELECT virtual_model_id FROM gift_models WHERE gift_id = ? ORDER BY virtual_model_id",
    )
    .bind(gift_id)
    .fetch_all(&mut *conn)
    .await?)
}

pub async fn all_gift_models(pool: &SqlitePool) -> Result<HashMap<i64, Vec<i64>>, RewardError> {
    let rows = sqlx::query(
        "SELECT gift_id, virtual_model_id FROM gift_models ORDER BY gift_id, virtual_model_id",
    )
    .fetch_all(pool)
    .await?;
    let mut out: HashMap<i64, Vec<i64>> = HashMap::new();
    for r in rows {
        out.entry(r.get::<i64, _>("gift_id"))
            .or_default()
            .push(r.get("virtual_model_id"));
    }
    Ok(out)
}

async fn set_gift_models_tx(
    conn: &mut SqliteConnection,
    gift_id: i64,
    model_ids: &[i64],
) -> Result<(), RewardError> {
    sqlx::query("DELETE FROM gift_models WHERE gift_id = ?")
        .bind(gift_id)
        .execute(&mut *conn)
        .await?;
    if model_ids.is_empty() {
        return Ok(());
    }
    let mut sql = String::from("INSERT INTO gift_models (gift_id, virtual_model_id) VALUES ");
    for n in 0..model_ids.len() {
        if n > 0 {
            sql.push(',');
        }
        sql.push_str("(?, ?)");
    }
    let mut q = sqlx::query(&sql);
    for id in model_ids {
        q = q.bind(gift_id).bind(id);
    }
    q.execute(&mut *conn).await?;
    Ok(())
}

// ─── Tasks ───────────────────────────────────────────────────────────────────

pub async fn create_task(pool: &SqlitePool, input: &TaskUpsert<'_>) -> Result<i64, RewardError> {
    sqlx::query_scalar(
        "INSERT INTO tasks (code, task_kind, params, title, description, is_enabled, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?) RETURNING id",
    )
    .bind(input.code)
    .bind(input.task_kind)
    .bind(input.params)
    .bind(input.title)
    .bind(input.description)
    .bind(i64::from(input.is_enabled))
    .bind(input.now)
    .bind(input.now)
    .fetch_one(pool)
    .await
    .map_err(|e| if is_unique(&e) { RewardError::CodeConflict } else { RewardError::Sql(e) })
}

pub async fn update_task(
    pool: &SqlitePool,
    id: i64,
    input: &TaskUpsert<'_>,
) -> Result<(), RewardError> {
    let n = sqlx::query(
        "UPDATE tasks SET task_kind = ?, params = ?, title = ?, description = ?, is_enabled = ?, updated_at = ? \
         WHERE id = ? AND deleted_at IS NULL",
    )
    .bind(input.task_kind)
    .bind(input.params)
    .bind(input.title)
    .bind(input.description)
    .bind(i64::from(input.is_enabled))
    .bind(input.now)
    .bind(id)
    .execute(pool)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(RewardError::NotFound);
    }
    Ok(())
}

pub async fn set_task_enabled(
    pool: &SqlitePool,
    id: i64,
    enabled: bool,
    now: i64,
) -> Result<(), RewardError> {
    let n = sqlx::query(
        "UPDATE tasks SET is_enabled = ?, updated_at = ? WHERE id = ? AND deleted_at IS NULL",
    )
    .bind(i64::from(enabled))
    .bind(now)
    .bind(id)
    .execute(pool)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(RewardError::NotFound);
    }
    Ok(())
}

/// Soft-delete a task inside the caller's transaction. Linked live activities
/// are disabled and unlinked so the task can never be stuck in use; historical
/// claims remain intact.
pub async fn soft_delete_task_tx(
    conn: &mut SqliteConnection,
    id: i64,
    now: i64,
) -> Result<(), RewardError> {
    let n = sqlx::query(
        "UPDATE tasks SET deleted_at = ?, is_enabled = 0, updated_at = ? \
         WHERE id = ? AND deleted_at IS NULL",
    )
    .bind(now)
    .bind(now)
    .bind(id)
    .execute(&mut *conn)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(RewardError::NotFound);
    }
    sqlx::query(
        "UPDATE activities SET is_enabled = 0, updated_at = ? \
         WHERE deleted_at IS NULL AND id IN \
           (SELECT activity_id FROM activity_tasks WHERE task_id = ?)",
    )
    .bind(now)
    .bind(id)
    .execute(&mut *conn)
    .await?;
    sqlx::query("DELETE FROM activity_tasks WHERE task_id = ?")
        .bind(id)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

pub async fn get_task(pool: &SqlitePool, id: i64) -> Result<Option<TaskRow>, RewardError> {
    let sql = format!("SELECT {TASK_COLS} FROM tasks WHERE id = ?");
    Ok(sqlx::query_as::<_, TaskRow>(&sql)
        .bind(id)
        .fetch_optional(pool)
        .await?)
}

pub async fn list_tasks_admin(
    pool: &SqlitePool,
    q: Option<&str>,
    kind: Option<&str>,
    limit: i64,
    offset: i64,
) -> Result<(Vec<TaskRow>, i64), RewardError> {
    let like = q.map(|v| format!("%{}%", v.replace('%', "\\%").replace('_', "\\_")));
    let mut clauses = vec!["deleted_at IS NULL"];
    if kind.is_some() {
        clauses.push("task_kind = ?");
    }
    if like.is_some() {
        clauses.push("(code LIKE ? ESCAPE '\\' OR title LIKE ? ESCAPE '\\')");
    }
    let cond = clauses.join(" AND ");
    let total_sql = format!("SELECT COUNT(*) FROM tasks WHERE {cond}");
    let mut total_q = sqlx::query_scalar::<_, i64>(&total_sql);
    if let Some(v) = kind {
        total_q = total_q.bind(v);
    }
    if let Some(v) = &like {
        total_q = total_q.bind(v).bind(v);
    }
    let total = total_q.fetch_one(pool).await?;
    let sql =
        format!("SELECT {TASK_COLS} FROM tasks WHERE {cond} ORDER BY id DESC LIMIT ? OFFSET ?");
    let mut list_q = sqlx::query_as::<_, TaskRow>(&sql);
    if let Some(v) = kind {
        list_q = list_q.bind(v);
    }
    if let Some(v) = &like {
        list_q = list_q.bind(v).bind(v);
    }
    let rows = list_q.bind(limit).bind(offset).fetch_all(pool).await?;
    Ok((rows, total))
}

// ─── Activities ──────────────────────────────────────────────────────────────

pub async fn create_activity(
    pool: &SqlitePool,
    input: &ActivityUpsert<'_>,
) -> Result<i64, RewardError> {
    if input.gift_ids.is_empty() {
        return Err(RewardError::InvalidParams(
            "an activity needs at least one gift".into(),
        ));
    }
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO activities (code, title, description, starts_at, ends_at, daily_limit, per_user_limit, total_limit, popup, is_enabled, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) RETURNING id",
    )
    .bind(input.code)
    .bind(input.title)
    .bind(input.description)
    .bind(input.starts_at)
    .bind(input.ends_at)
    .bind(input.daily_limit)
    .bind(input.per_user_limit)
    .bind(input.total_limit)
    .bind(i64::from(input.popup))
    .bind(i64::from(input.is_enabled))
    .bind(input.now)
    .bind(input.now)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| if is_unique(&e) { RewardError::CodeConflict } else { RewardError::Sql(e) })?;
    set_activity_gifts_tx(&mut tx, id, input.gift_ids).await?;
    set_activity_tasks_tx(&mut tx, id, input.task_ids).await?;
    tx.commit().await?;
    Ok(id)
}

pub async fn update_activity(
    pool: &SqlitePool,
    id: i64,
    input: &ActivityUpsert<'_>,
) -> Result<(), RewardError> {
    if input.gift_ids.is_empty() {
        return Err(RewardError::InvalidParams(
            "an activity needs at least one gift".into(),
        ));
    }
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let n = sqlx::query(
        "UPDATE activities SET title = ?, description = ?, starts_at = ?, ends_at = ?, daily_limit = ?, per_user_limit = ?, total_limit = ?, popup = ?, is_enabled = ?, updated_at = ? \
         WHERE id = ? AND deleted_at IS NULL",
    )
    .bind(input.title)
    .bind(input.description)
    .bind(input.starts_at)
    .bind(input.ends_at)
    .bind(input.daily_limit)
    .bind(input.per_user_limit)
    .bind(input.total_limit)
    .bind(i64::from(input.popup))
    .bind(i64::from(input.is_enabled))
    .bind(input.now)
    .bind(id)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(RewardError::NotFound);
    }
    set_activity_gifts_tx(&mut tx, id, input.gift_ids).await?;
    set_activity_tasks_tx(&mut tx, id, input.task_ids).await?;
    tx.commit().await?;
    Ok(())
}

pub async fn set_activity_enabled(
    pool: &SqlitePool,
    id: i64,
    enabled: bool,
    now: i64,
) -> Result<(), RewardError> {
    let n = sqlx::query(
        "UPDATE activities SET is_enabled = ?, updated_at = ? WHERE id = ? AND deleted_at IS NULL",
    )
    .bind(i64::from(enabled))
    .bind(now)
    .bind(id)
    .execute(pool)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(RewardError::NotFound);
    }
    Ok(())
}

pub async fn soft_delete_activity(pool: &SqlitePool, id: i64, now: i64) -> Result<(), RewardError> {
    let n = sqlx::query(
        "UPDATE activities SET deleted_at = ?, is_enabled = 0, updated_at = ? WHERE id = ? AND deleted_at IS NULL",
    )
    .bind(now)
    .bind(now)
    .bind(id)
    .execute(pool)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(RewardError::NotFound);
    }
    Ok(())
}

pub async fn get_activity(pool: &SqlitePool, id: i64) -> Result<Option<ActivityRow>, RewardError> {
    let sql = format!("SELECT {ACTIVITY_COLS} FROM activities WHERE id = ?");
    Ok(sqlx::query_as::<_, ActivityRow>(&sql)
        .bind(id)
        .fetch_optional(pool)
        .await?)
}

pub async fn list_activities_admin(
    pool: &SqlitePool,
    q: Option<&str>,
    gift_id: Option<i64>,
    limit: i64,
    offset: i64,
) -> Result<(Vec<ActivityRow>, i64), RewardError> {
    let like = q.map(|v| format!("%{}%", v.replace('%', "\\%").replace('_', "\\_")));
    let mut clauses = vec!["deleted_at IS NULL"];
    if gift_id.is_some() {
        clauses.push(
            "EXISTS (SELECT 1 FROM activity_gifts ag WHERE ag.activity_id = activities.id AND ag.gift_id = ?)",
        );
    }
    if like.is_some() {
        clauses.push("(code LIKE ? ESCAPE '\\' OR title LIKE ? ESCAPE '\\')");
    }
    let cond = clauses.join(" AND ");
    let total_sql = format!("SELECT COUNT(*) FROM activities WHERE {cond}");
    let mut total_q = sqlx::query_scalar::<_, i64>(&total_sql);
    if let Some(v) = gift_id {
        total_q = total_q.bind(v);
    }
    if let Some(v) = &like {
        total_q = total_q.bind(v).bind(v);
    }
    let total = total_q.fetch_one(pool).await?;
    let sql = format!(
        "SELECT {ACTIVITY_COLS} FROM activities WHERE {cond} ORDER BY id DESC LIMIT ? OFFSET ?"
    );
    let mut list_q = sqlx::query_as::<_, ActivityRow>(&sql);
    if let Some(v) = gift_id {
        list_q = list_q.bind(v);
    }
    if let Some(v) = &like {
        list_q = list_q.bind(v).bind(v);
    }
    let rows = list_q.bind(limit).bind(offset).fetch_all(pool).await?;
    Ok((rows, total))
}

/// Visible activities at `now`: enabled, undeleted, in window, and every linked
/// gift is enabled. Ordered by id.
pub async fn list_activities_user(
    pool: &SqlitePool,
    now: i64,
) -> Result<Vec<ActivityRow>, RewardError> {
    let sql = format!(
        "SELECT {ACTIVITY_COLS} FROM activities a \
         WHERE a.is_enabled = 1 AND a.deleted_at IS NULL \
           AND (a.starts_at IS NULL OR a.starts_at <= ?) \
           AND (a.ends_at IS NULL OR a.ends_at >= ?) \
           AND EXISTS (SELECT 1 FROM activity_gifts ag WHERE ag.activity_id = a.id) \
           AND NOT EXISTS (SELECT 1 FROM activity_gifts ag \
                           JOIN gifts g ON g.id = ag.gift_id \
                           WHERE ag.activity_id = a.id \
                             AND (g.is_enabled = 0 OR g.deleted_at IS NOT NULL)) \
         ORDER BY a.id DESC"
    );
    Ok(sqlx::query_as::<_, ActivityRow>(&sql)
        .bind(now)
        .bind(now)
        .fetch_all(pool)
        .await?)
}

pub async fn activity_task_ids(
    pool: &SqlitePool,
    activity_id: i64,
) -> Result<Vec<i64>, RewardError> {
    Ok(sqlx::query_scalar(
        "SELECT task_id FROM activity_tasks WHERE activity_id = ? ORDER BY task_id",
    )
    .bind(activity_id)
    .fetch_all(pool)
    .await?)
}

pub async fn activity_gift_ids(
    pool: &SqlitePool,
    activity_id: i64,
) -> Result<Vec<i64>, RewardError> {
    Ok(sqlx::query_scalar(
        "SELECT gift_id FROM activity_gifts WHERE activity_id = ? ORDER BY gift_id",
    )
    .bind(activity_id)
    .fetch_all(pool)
    .await?)
}

pub async fn all_activity_tasks(pool: &SqlitePool) -> Result<HashMap<i64, Vec<i64>>, RewardError> {
    let rows = sqlx::query(
        "SELECT activity_id, task_id FROM activity_tasks ORDER BY activity_id, task_id",
    )
    .fetch_all(pool)
    .await?;
    let mut out: HashMap<i64, Vec<i64>> = HashMap::new();
    for r in rows {
        out.entry(r.get::<i64, _>("activity_id"))
            .or_default()
            .push(r.get("task_id"));
    }
    Ok(out)
}

pub async fn all_activity_gifts(pool: &SqlitePool) -> Result<HashMap<i64, Vec<i64>>, RewardError> {
    let rows = sqlx::query(
        "SELECT activity_id, gift_id FROM activity_gifts ORDER BY activity_id, gift_id",
    )
    .fetch_all(pool)
    .await?;
    let mut out: HashMap<i64, Vec<i64>> = HashMap::new();
    for r in rows {
        out.entry(r.get::<i64, _>("activity_id"))
            .or_default()
            .push(r.get("gift_id"));
    }
    Ok(out)
}

async fn set_activity_gifts_tx(
    conn: &mut SqliteConnection,
    activity_id: i64,
    gift_ids: &[i64],
) -> Result<(), RewardError> {
    sqlx::query("DELETE FROM activity_gifts WHERE activity_id = ?")
        .bind(activity_id)
        .execute(&mut *conn)
        .await?;
    if gift_ids.is_empty() {
        return Ok(());
    }
    let mut sql = String::from("INSERT INTO activity_gifts (activity_id, gift_id) VALUES ");
    for n in 0..gift_ids.len() {
        if n > 0 {
            sql.push(',');
        }
        sql.push_str("(?, ?)");
    }
    let mut q = sqlx::query(&sql);
    for id in gift_ids {
        q = q.bind(activity_id).bind(id);
    }
    q.execute(&mut *conn).await?;
    Ok(())
}

async fn set_activity_tasks_tx(
    conn: &mut SqliteConnection,
    activity_id: i64,
    task_ids: &[i64],
) -> Result<(), RewardError> {
    sqlx::query("DELETE FROM activity_tasks WHERE activity_id = ?")
        .bind(activity_id)
        .execute(&mut *conn)
        .await?;
    if task_ids.is_empty() {
        return Ok(());
    }
    let mut sql = String::from("INSERT INTO activity_tasks (activity_id, task_id) VALUES ");
    for n in 0..task_ids.len() {
        if n > 0 {
            sql.push(',');
        }
        sql.push_str("(?, ?)");
    }
    let mut q = sqlx::query(&sql);
    for id in task_ids {
        q = q.bind(activity_id).bind(id);
    }
    q.execute(&mut *conn).await?;
    Ok(())
}

// ─── Claims ──────────────────────────────────────────────────────────────────

/// 领取前置限额检查(只读;与 `claim_activity_tx` 同判据的快速预检)。
///
/// 为什么需要:任务证据(尤其 GitHub Star)是外部实查,若先核验再发现
/// 已领完/超限,用户看到的是「授权失效」而不是「已领取/额度用尽」——既
/// 多打一次上游,又误导用户反复重授权。事务内仍保留权威检查。
pub async fn claim_limits_exhausted(
    pool: &SqlitePool,
    user_id: &str,
    activity: &ActivityRow,
    day_start: i64,
    day_end: i64,
) -> Result<Option<RewardError>, sqlx::Error> {
    if let Some(limit) = activity.total_limit {
        let count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM activity_claims WHERE activity_id = ?")
                .bind(activity.id)
                .fetch_one(pool)
                .await?;
        if count >= limit {
            return Ok(Some(RewardError::TotalLimitReached));
        }
    }
    if let Some(limit) = activity.per_user_limit {
        let count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM activity_claims WHERE user_id = ? AND activity_id = ?",
        )
        .bind(user_id)
        .bind(activity.id)
        .fetch_one(pool)
        .await?;
        if count >= limit {
            return Ok(Some(RewardError::PerUserLimitReached));
        }
    }
    if let Some(limit) = activity.daily_limit.filter(|n| *n > 0) {
        let count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM activity_claims \
             WHERE user_id = ? AND activity_id = ? AND claimed_at >= ? AND claimed_at < ?",
        )
        .bind(user_id)
        .bind(activity.id)
        .bind(day_start)
        .bind(day_end)
        .fetch_one(pool)
        .await?;
        if count >= limit {
            return Ok(Some(RewardError::DailyLimitReached));
        }
    }
    Ok(None)
}

/// Claim an activity inside the caller's transaction. One pending `gift_issues`
/// row is inserted per gift; the caller fulfills then marks each issued. Any
/// error rolls the whole transaction back, so no claim survives a failed
/// fulfillment.
#[allow(clippy::too_many_arguments)]
pub async fn claim_activity_tx(
    conn: &mut SqliteConnection,
    user_id: &str,
    activity: &ActivityRow,
    gifts: &[GiftRow],
    evidence: &Value,
    day_start: i64,
    day_end: i64,
    now: i64,
) -> Result<ClaimOutcome, RewardError> {
    if gifts.is_empty() {
        return Err(RewardError::InvalidParams(
            "an activity needs at least one gift".into(),
        ));
    }
    if let Some(limit) = activity.total_limit {
        let count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM activity_claims WHERE activity_id = ?")
                .bind(activity.id)
                .fetch_one(&mut *conn)
                .await?;
        if count >= limit {
            return Err(RewardError::TotalLimitReached);
        }
    }
    let user_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM activity_claims WHERE user_id = ? AND activity_id = ?",
    )
    .bind(user_id)
    .bind(activity.id)
    .fetch_one(&mut *conn)
    .await?;
    if let Some(limit) = activity.per_user_limit {
        if user_count >= limit {
            return Err(RewardError::PerUserLimitReached);
        }
    }
    if let Some(limit) = activity.daily_limit.filter(|n| *n > 0) {
        let count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM activity_claims \
             WHERE user_id = ? AND activity_id = ? AND claimed_at >= ? AND claimed_at < ?",
        )
        .bind(user_id)
        .bind(activity.id)
        .bind(day_start)
        .bind(day_end)
        .fetch_one(&mut *conn)
        .await?;
        if count >= limit {
            return Err(RewardError::DailyLimitReached);
        }
    }
    // Reuse an unfinished claim from a previous attempt (same user + activity).
    let pending: Option<(i64, String)> = sqlx::query_as(
        "SELECT c.id, c.claim_uid FROM activity_claims c \
         JOIN gift_issues i ON i.activity_claim_id = c.id \
         WHERE c.user_id = ? AND c.activity_id = ? AND i.status IN ('pending', 'failed') \
         ORDER BY c.id DESC LIMIT 1",
    )
    .bind(user_id)
    .bind(activity.id)
    .fetch_optional(&mut *conn)
    .await?;
    let (claim_id, claim_uid) = match pending {
        Some((claim_id, claim_uid)) => (claim_id, claim_uid),
        None => {
            let claim_uid = format!("ac_{}", uuid::Uuid::now_v7().simple());
            let claim_id: i64 = sqlx::query_scalar(
                "INSERT INTO activity_claims (claim_uid, user_id, activity_id, evidence, claimed_at) \
                 VALUES (?, ?, ?, ?, ?) RETURNING id",
            )
            .bind(&claim_uid)
            .bind(user_id)
            .bind(activity.id)
            .bind(evidence.to_string())
            .bind(now)
            .fetch_one(&mut *conn)
            .await
            .map_err(|e| {
                if is_unique(&e) {
                    RewardError::AlreadyClaimed
                } else {
                    RewardError::Sql(e)
                }
            })?;
            (claim_id, claim_uid)
        }
    };
    let mut issues = Vec::with_capacity(gifts.len());
    for gift in gifts {
        let existing: Option<(i64, String)> = sqlx::query_as(
            "SELECT id, status FROM gift_issues \
             WHERE activity_claim_id = ? AND gift_id = ? ORDER BY id DESC LIMIT 1",
        )
        .bind(claim_id)
        .bind(gift.id)
        .fetch_optional(&mut *conn)
        .await?;
        let issue_id = match existing {
            Some((_, status)) if status == "issued" => continue,
            Some((id, _)) => id,
            None => sqlx::query_scalar(
                "INSERT INTO gift_issues (gift_id, user_id, activity_claim_id, status, created_at) \
                 VALUES (?, ?, ?, 'pending', ?) RETURNING id",
            )
            .bind(gift.id)
            .bind(user_id)
            .bind(claim_id)
            .bind(now)
            .fetch_one(&mut *conn)
            .await?,
        };
        issues.push(ClaimIssue {
            gift: gift.clone(),
            issue_id,
        });
    }
    if issues.is_empty() {
        return Err(RewardError::AlreadyClaimed);
    }
    Ok(ClaimOutcome {
        claim_id,
        claim_uid,
        issues,
    })
}

pub async fn mark_issue_issued_tx(
    conn: &mut SqliteConnection,
    issue_id: i64,
    issued_ref: &str,
    now: i64,
) -> Result<(), RewardError> {
    let n = sqlx::query(
        "UPDATE gift_issues SET status = 'issued', issued_ref = ?, issued_at = ?, error = '' \
         WHERE id = ? AND status IN ('pending', 'failed')",
    )
    .bind(issued_ref)
    .bind(now)
    .bind(issue_id)
    .execute(&mut *conn)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(RewardError::NotFound);
    }
    Ok(())
}

pub async fn mark_issue_failed(
    pool: &SqlitePool,
    issue_id: i64,
    error: &str,
    now: i64,
) -> Result<(), RewardError> {
    sqlx::query(
        "UPDATE gift_issues SET status = 'failed', error = ?, issued_at = ? \
         WHERE id = ? AND status = 'pending'",
    )
    .bind(error)
    .bind(now)
    .bind(issue_id)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn list_claims_admin(
    pool: &SqlitePool,
    activity_id: Option<i64>,
    limit: i64,
    offset: i64,
) -> Result<(Vec<ActivityClaimRow>, i64), RewardError> {
    let cond = if activity_id.is_some() {
        "WHERE activity_id = ?"
    } else {
        ""
    };
    let total_sql = format!("SELECT COUNT(*) FROM activity_claims {cond}");
    let mut total_q = sqlx::query_scalar::<_, i64>(&total_sql);
    if let Some(id) = activity_id {
        total_q = total_q.bind(id);
    }
    let total = total_q.fetch_one(pool).await?;
    let sql = format!(
        "SELECT id, claim_uid, user_id, activity_id, evidence, claimed_at FROM activity_claims {cond} \
         ORDER BY id DESC LIMIT ? OFFSET ?"
    );
    let mut list_q = sqlx::query_as::<_, ActivityClaimRow>(&sql);
    if let Some(id) = activity_id {
        list_q = list_q.bind(id);
    }
    let rows = list_q.bind(limit).bind(offset).fetch_all(pool).await?;
    Ok((rows, total))
}

pub async fn count_claims_of_activity(
    pool: &SqlitePool,
    activity_id: i64,
) -> Result<i64, RewardError> {
    Ok(
        sqlx::query_scalar("SELECT COUNT(*) FROM activity_claims WHERE activity_id = ?")
            .bind(activity_id)
            .fetch_one(pool)
            .await?,
    )
}

pub async fn claimed_activity_ids(
    pool: &SqlitePool,
    user_id: &str,
) -> Result<Vec<i64>, RewardError> {
    Ok(
        sqlx::query_scalar("SELECT DISTINCT activity_id FROM activity_claims WHERE user_id = ?")
            .bind(user_id)
            .fetch_all(pool)
            .await?,
    )
}

pub async fn user_activity_claim_counts(
    pool: &SqlitePool,
    user_id: &str,
    activity_id: i64,
) -> Result<i64, RewardError> {
    Ok(sqlx::query_scalar(
        "SELECT COUNT(*) FROM activity_claims WHERE user_id = ? AND activity_id = ?",
    )
    .bind(user_id)
    .bind(activity_id)
    .fetch_one(pool)
    .await?)
}

pub async fn list_issues_user(
    pool: &SqlitePool,
    user_id: &str,
    limit: i64,
    offset: i64,
) -> Result<(Vec<GiftIssueRow>, i64), RewardError> {
    let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM gift_issues WHERE user_id = ?")
        .bind(user_id)
        .fetch_one(pool)
        .await?;
    let sql = format!(
        "SELECT {ISSUE_COLS} FROM gift_issues WHERE user_id = ? ORDER BY id DESC LIMIT ? OFFSET ?"
    );
    let rows = sqlx::query_as::<_, GiftIssueRow>(&sql)
        .bind(user_id)
        .bind(limit)
        .bind(offset)
        .fetch_all(pool)
        .await?;
    Ok((rows, total))
}

pub fn business_day_window(now: i64, offset_minutes: i64) -> (i64, i64) {
    let shifted = now + offset_minutes * 60;
    let day = shifted.div_euclid(86_400) * 86_400;
    (
        day - offset_minutes * 60,
        day - offset_minutes * 60 + 86_400,
    )
}

pub fn next_reset_at(now: i64, offset_minutes: i64) -> i64 {
    business_day_window(now, offset_minutes).1
}

// ─── Gift codes ──────────────────────────────────────────────────────────────

pub async fn code_batch_gift_ids(
    pool: &SqlitePool,
    batch_id: i64,
) -> Result<Vec<i64>, RewardError> {
    Ok(sqlx::query_scalar(
        "SELECT gift_id FROM gift_code_batch_gifts WHERE batch_id = ? ORDER BY gift_id",
    )
    .bind(batch_id)
    .fetch_all(pool)
    .await?)
}

async fn code_batch_gift_ids_tx(
    conn: &mut SqliteConnection,
    batch_id: i64,
) -> Result<Vec<i64>, RewardError> {
    Ok(sqlx::query_scalar(
        "SELECT gift_id FROM gift_code_batch_gifts WHERE batch_id = ? ORDER BY gift_id",
    )
    .bind(batch_id)
    .fetch_all(&mut *conn)
    .await?)
}

async fn set_batch_gifts_tx(
    conn: &mut SqliteConnection,
    batch_id: i64,
    gift_ids: &[i64],
) -> Result<(), RewardError> {
    if gift_ids.is_empty() {
        return Err(RewardError::InvalidParams(
            "a code batch needs at least one gift".into(),
        ));
    }
    let mut sql = String::from("INSERT INTO gift_code_batch_gifts (batch_id, gift_id) VALUES ");
    for n in 0..gift_ids.len() {
        if n > 0 {
            sql.push(',');
        }
        sql.push_str("(?, ?)");
    }
    let mut q = sqlx::query(&sql);
    for id in gift_ids {
        q = q.bind(batch_id).bind(id);
    }
    q.execute(&mut *conn).await?;
    Ok(())
}

pub async fn create_code_batch_tx(
    conn: &mut SqliteConnection,
    input: &CodeBatchUpsert<'_>,
    codes: &[SealedGiftCode],
) -> Result<i64, RewardError> {
    if codes.is_empty() {
        return Err(RewardError::InvalidParams("codes cannot be empty".into()));
    }
    if input.gift_ids.is_empty() {
        return Err(RewardError::InvalidParams(
            "a code batch needs at least one gift".into(),
        ));
    }
    let batch_uid = format!("gcb_{}", uuid::Uuid::now_v7().simple());
    let batch_id: i64 = sqlx::query_scalar(
        "INSERT INTO gift_code_batches (batch_uid, title, memo, quantity, expires_at, is_active, created_by, created_at) \
         VALUES (?, ?, ?, ?, ?, 1, ?, ?) RETURNING id",
    )
    .bind(&batch_uid)
    .bind(input.title)
    .bind(input.memo)
    .bind(codes.len() as i64)
    .bind(input.expires_at)
    .bind(input.created_by)
    .bind(input.now)
    .fetch_one(&mut *conn)
    .await?;
    set_batch_gifts_tx(conn, batch_id, input.gift_ids).await?;
    let mut qb = sqlx::QueryBuilder::<sqlx::Sqlite>::new(
        "INSERT INTO gift_codes (batch_id, code_hash, code_cipher, code_hint, max_uses, expires_at, is_active, created_at) ",
    );
    qb.push_values(codes.iter(), |mut b, c| {
        b.push_bind(batch_id)
            .push_bind(&c.code_hash)
            .push_bind(&c.code_cipher)
            .push_bind(&c.code_hint)
            .push_bind(1_i64)
            .push_bind(input.expires_at)
            .push_bind(1_i64)
            .push_bind(input.now);
    });
    qb.build().execute(&mut *conn).await.map_err(|e| {
        if is_unique(&e) {
            RewardError::CodeConflict
        } else {
            RewardError::Sql(e)
        }
    })?;
    Ok(batch_id)
}

pub async fn list_code_batches_admin(
    pool: &SqlitePool,
    q: Option<&str>,
    is_active: Option<bool>,
    limit: i64,
    offset: i64,
) -> Result<(Vec<GiftCodeBatchRow>, i64), RewardError> {
    let like = q.map(|v| format!("%{}%", v.replace('%', "\\%").replace('_', "\\_")));
    let mut clauses = vec!["deleted_at IS NULL"];
    if is_active.is_some() {
        clauses.push("is_active = ?");
    }
    if like.is_some() {
        clauses.push(
            "(title LIKE ? ESCAPE '\\' OR memo LIKE ? ESCAPE '\\' OR batch_uid LIKE ? ESCAPE '\\')",
        );
    }
    let cond = clauses.join(" AND ");
    let total_sql = format!("SELECT COUNT(*) FROM gift_code_batches WHERE {cond}");
    let mut total_q = sqlx::query_scalar::<_, i64>(&total_sql);
    if let Some(v) = is_active {
        total_q = total_q.bind(i64::from(v));
    }
    if let Some(v) = &like {
        total_q = total_q.bind(v).bind(v).bind(v);
    }
    let total = total_q.fetch_one(pool).await?;
    let sql = format!(
        "SELECT {BATCH_COLS} FROM gift_code_batches WHERE {cond} ORDER BY id DESC LIMIT ? OFFSET ?"
    );
    let mut list_q = sqlx::query_as::<_, GiftCodeBatchRow>(&sql);
    if let Some(v) = is_active {
        list_q = list_q.bind(i64::from(v));
    }
    if let Some(v) = &like {
        list_q = list_q.bind(v).bind(v).bind(v);
    }
    let rows = list_q.bind(limit).bind(offset).fetch_all(pool).await?;
    Ok((rows, total))
}

pub async fn get_code_batch(
    pool: &SqlitePool,
    id: i64,
) -> Result<Option<GiftCodeBatchRow>, RewardError> {
    let sql =
        format!("SELECT {BATCH_COLS} FROM gift_code_batches WHERE id = ? AND deleted_at IS NULL");
    Ok(sqlx::query_as::<_, GiftCodeBatchRow>(&sql)
        .bind(id)
        .fetch_optional(pool)
        .await?)
}

pub async fn set_code_batch_active(
    pool: &SqlitePool,
    id: i64,
    active: bool,
) -> Result<(), RewardError> {
    let n = sqlx::query(
        "UPDATE gift_code_batches SET is_active = ? WHERE id = ? AND deleted_at IS NULL",
    )
    .bind(i64::from(active))
    .bind(id)
    .execute(pool)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(RewardError::NotFound);
    }
    Ok(())
}

pub async fn set_code_batch_active_tx(
    conn: &mut SqliteConnection,
    id: i64,
    active: bool,
) -> Result<(), RewardError> {
    let n = sqlx::query(
        "UPDATE gift_code_batches SET is_active = ? WHERE id = ? AND deleted_at IS NULL",
    )
    .bind(i64::from(active))
    .bind(id)
    .execute(&mut *conn)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(RewardError::NotFound);
    }
    Ok(())
}

/// Archive a batch inside the caller's transaction. Codes, claims, issues and
/// wallet anchors stay intact; only future redemptions stop.
pub async fn delete_code_batch_tx(
    conn: &mut SqliteConnection,
    id: i64,
    now: i64,
) -> Result<(), RewardError> {
    let n = sqlx::query(
        "UPDATE gift_code_batches SET is_active = 0, deleted_at = ? \
         WHERE id = ? AND deleted_at IS NULL",
    )
    .bind(now)
    .bind(id)
    .execute(&mut *conn)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(RewardError::NotFound);
    }
    Ok(())
}

pub async fn list_codes_batch(
    pool: &SqlitePool,
    batch_id: i64,
    limit: i64,
    offset: i64,
) -> Result<(Vec<GiftCodeRow>, i64), RewardError> {
    let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM gift_codes WHERE batch_id = ?")
        .bind(batch_id)
        .fetch_one(pool)
        .await?;
    let sql = format!(
        "SELECT {CODE_COLS} FROM gift_codes WHERE batch_id = ? ORDER BY id ASC LIMIT ? OFFSET ?"
    );
    let rows = sqlx::query_as::<_, GiftCodeRow>(&sql)
        .bind(batch_id)
        .bind(limit)
        .bind(offset)
        .fetch_all(pool)
        .await?;
    Ok((rows, total))
}

pub async fn get_code(pool: &SqlitePool, id: i64) -> Result<Option<GiftCodeRow>, RewardError> {
    let sql = format!("SELECT {CODE_COLS} FROM gift_codes WHERE id = ?");
    Ok(sqlx::query_as::<_, GiftCodeRow>(&sql)
        .bind(id)
        .fetch_optional(pool)
        .await?)
}

pub async fn list_code_claims(
    pool: &SqlitePool,
    code_id: i64,
    limit: i64,
    offset: i64,
) -> Result<(Vec<GiftCodeClaimRow>, i64), RewardError> {
    let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM gift_code_claims WHERE code_id = ?")
        .bind(code_id)
        .fetch_one(pool)
        .await?;
    let rows = sqlx::query_as::<_, GiftCodeClaimRow>(
        "SELECT id, code_id, user_id, redeemed_at FROM gift_code_claims \
         WHERE code_id = ? ORDER BY id ASC LIMIT ? OFFSET ?",
    )
    .bind(code_id)
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?;
    Ok((rows, total))
}

/// Redeem a code inside the caller's transaction. Inserts the code claim and
/// the pending gift issue; fulfillment happens in the same transaction.
pub async fn redeem_code_tx(
    conn: &mut SqliteConnection,
    user_id: &str,
    code_hash: &str,
    now: i64,
) -> Result<RedeemOutcome, RewardError> {
    let row = sqlx::query(
        "SELECT c.id AS code_id, c.max_uses, c.expires_at AS code_expires, c.is_active AS code_active, \
                b.id AS batch_id, b.is_active AS batch_active \
         FROM gift_codes c JOIN gift_code_batches b ON b.id = c.batch_id \
         WHERE c.code_hash = ? AND b.deleted_at IS NULL",
    )
    .bind(code_hash)
    .fetch_optional(&mut *conn)
    .await?;
    let Some(row) = row else {
        return Err(RewardError::NotFound);
    };
    let code_id: i64 = row.get("code_id");
    let batch_id: i64 = row.get("batch_id");
    let max_uses: i64 = row.get("max_uses");
    let code_expires: Option<i64> = row.get("code_expires");
    let code_active: i64 = row.get("code_active");
    let batch_active: i64 = row.get("batch_active");
    if code_active == 0 || batch_active == 0 {
        return Err(RewardError::CodeInactive);
    }
    if code_expires.is_some_and(|e| e <= now) {
        return Err(RewardError::CodeExpired);
    }
    let already: Option<i64> =
        sqlx::query_scalar("SELECT 1 FROM gift_code_claims WHERE code_id = ? AND user_id = ?")
            .bind(code_id)
            .bind(user_id)
            .fetch_optional(&mut *conn)
            .await?;
    if already.is_some() {
        return Err(RewardError::AlreadyClaimed);
    }
    let used: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM gift_code_claims WHERE code_id = ?")
        .bind(code_id)
        .fetch_one(&mut *conn)
        .await?;
    if used >= max_uses {
        return Err(RewardError::CodeUsed);
    }
    let gift_ids = code_batch_gift_ids_tx(&mut *conn, batch_id).await?;
    if gift_ids.is_empty() {
        return Err(RewardError::InvalidParams(
            "a code batch needs at least one gift".into(),
        ));
    }
    let mut gifts = Vec::with_capacity(gift_ids.len());
    for gift_id in &gift_ids {
        let gift = get_gift_tx(&mut *conn, *gift_id)
            .await?
            .ok_or(RewardError::NotFound)?;
        if gift.deleted_at.is_some() || gift.is_enabled == 0 {
            return Err(RewardError::CodeInactive);
        }
        gifts.push(gift);
    }
    let claim_id: i64 = sqlx::query_scalar(
        "INSERT INTO gift_code_claims (code_id, user_id, redeemed_at) VALUES (?, ?, ?) RETURNING id",
    )
    .bind(code_id)
    .bind(user_id)
    .bind(now)
    .fetch_one(&mut *conn)
    .await
    .map_err(|e| {
        if is_unique(&e) {
            RewardError::AlreadyClaimed
        } else {
            RewardError::Sql(e)
        }
    })?;
    let mut issues = Vec::with_capacity(gifts.len());
    for gift in gifts {
        let issue_id: i64 = sqlx::query_scalar(
            "INSERT INTO gift_issues (gift_id, user_id, code_claim_id, status, created_at) \
             VALUES (?, ?, ?, 'pending', ?) RETURNING id",
        )
        .bind(gift.id)
        .bind(user_id)
        .bind(claim_id)
        .bind(now)
        .fetch_one(&mut *conn)
        .await?;
        issues.push(ClaimIssue { gift, issue_id });
    }
    Ok(RedeemOutcome {
        code_claim_id: claim_id,
        issues,
    })
}

async fn get_gift_tx(conn: &mut SqliteConnection, id: i64) -> Result<Option<GiftRow>, RewardError> {
    let sql = format!("SELECT {GIFT_COLS} FROM gifts WHERE id = ?");
    Ok(sqlx::query_as::<_, GiftRow>(&sql)
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?)
}

pub async fn user_daily_claim_count(
    pool: &SqlitePool,
    user_id: &str,
    activity_id: i64,
    day_start: i64,
    day_end: i64,
) -> Result<i64, RewardError> {
    Ok(sqlx::query_scalar(
        "SELECT COUNT(*) FROM activity_claims \
         WHERE user_id = ? AND activity_id = ? AND claimed_at >= ? AND claimed_at < ?",
    )
    .bind(user_id)
    .bind(activity_id)
    .bind(day_start)
    .bind(day_end)
    .fetch_one(pool)
    .await?)
}

pub async fn batch_claim_count(pool: &SqlitePool, batch_id: i64) -> Result<i64, RewardError> {
    Ok(sqlx::query_scalar(
        "SELECT COUNT(*) FROM gift_code_claims cl \
         JOIN gift_codes c ON c.id = cl.code_id WHERE c.batch_id = ?",
    )
    .bind(batch_id)
    .fetch_one(pool)
    .await?)
}

/// Unredeemed escrow for a batch, in micros, regardless of the batch active flag.
pub async fn code_batch_unredeemed(pool: &SqlitePool, batch_id: i64) -> Result<i64, RewardError> {
    let outstanding: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM((c.max_uses - \
             (SELECT COUNT(*) FROM gift_code_claims cl WHERE cl.code_id = c.id)) * g.amount_micros), 0) \
         FROM gift_codes c \
         JOIN gift_code_batch_gifts bg ON bg.batch_id = c.batch_id \
         JOIN gifts g ON g.id = bg.gift_id \
         WHERE c.batch_id = ? AND c.is_active = 1 AND g.kind = 'balance' AND g.amount_micros IS NOT NULL",
    )
    .bind(batch_id)
    .fetch_one(pool)
    .await?;
    Ok(outstanding)
}

/// Same as `code_batch_unredeemed`, inside the caller's transaction.
pub async fn code_batch_unredeemed_tx(
    conn: &mut SqliteConnection,
    batch_id: i64,
) -> Result<i64, RewardError> {
    let outstanding: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM((c.max_uses - \
             (SELECT COUNT(*) FROM gift_code_claims cl WHERE cl.code_id = c.id)) * g.amount_micros), 0) \
         FROM gift_codes c \
         JOIN gift_code_batch_gifts bg ON bg.batch_id = c.batch_id \
         JOIN gifts g ON g.id = bg.gift_id \
         WHERE c.batch_id = ? AND c.is_active = 1 AND g.kind = 'balance' AND g.amount_micros IS NOT NULL",
    )
    .bind(batch_id)
    .fetch_one(&mut *conn)
    .await?;
    Ok(outstanding)
}

// ─── Quota cards ─────────────────────────────────────────────────────────────

/// Issue a token card inside the caller's transaction. The issue row is marked
/// issued here, so card + status commit together.
#[allow(clippy::too_many_arguments)]
pub async fn issue_token_card_tx(
    conn: &mut SqliteConnection,
    user_id: &str,
    gift: &GiftRow,
    claim_id: Option<i64>,
    issue_id: i64,
    models: &[(i64, String)],
    now: i64,
) -> Result<QuotaCardRow, RewardError> {
    let tokens = gift
        .tokens
        .ok_or_else(|| RewardError::InvalidParams("gift is not a token gift".into()))?;
    let card_uid = format!("qc_{}", uuid::Uuid::now_v7().simple());
    let expires_at = if gift.valid_days > 0 {
        Some(now + gift.valid_days * 86_400)
    } else {
        None
    };
    let card_id: i64 = sqlx::query_scalar(
        "INSERT INTO quota_cards (card_uid, user_id, gift_id, claim_id, title, tokens_total, tokens_used, valid_from, expires_at, created_at) \
         VALUES (?, ?, ?, ?, ?, ?, 0, ?, ?, ?) RETURNING id",
    )
    .bind(&card_uid)
    .bind(user_id)
    .bind(gift.id)
    .bind(claim_id)
    .bind(&gift.title)
    .bind(tokens)
    .bind(now)
    .bind(expires_at)
    .bind(now)
    .fetch_one(&mut *conn)
    .await?;
    if !models.is_empty() {
        let mut sql = String::from(
            "INSERT INTO quota_card_models (card_id, virtual_model_id, name_snapshot) VALUES ",
        );
        for n in 0..models.len() {
            if n > 0 {
                sql.push(',');
            }
            sql.push_str("(?, ?, ?)");
        }
        let mut q = sqlx::query(&sql);
        for (model_id, name) in models {
            q = q.bind(card_id).bind(model_id).bind(name);
        }
        q.execute(&mut *conn).await?;
    }
    mark_issue_issued_tx(&mut *conn, issue_id, &format!("card:{card_id}"), now).await?;
    Ok(QuotaCardRow {
        id: card_id,
        card_uid,
        user_id: user_id.to_string(),
        gift_id: Some(gift.id),
        claim_id,
        title: gift.title.clone(),
        tokens_total: tokens,
        tokens_used: 0,
        valid_from: now,
        expires_at,
        revoked_at: None,
        created_at: now,
    })
}

pub async fn list_cards_user(
    pool: &SqlitePool,
    user_id: &str,
    limit: i64,
    offset: i64,
) -> Result<(Vec<QuotaCardRow>, i64), RewardError> {
    let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM quota_cards WHERE user_id = ?")
        .bind(user_id)
        .fetch_one(pool)
        .await?;
    let sql = format!(
        "SELECT {CARD_COLS} FROM quota_cards WHERE user_id = ? ORDER BY id DESC LIMIT ? OFFSET ?"
    );
    let rows = sqlx::query_as::<_, QuotaCardRow>(&sql)
        .bind(user_id)
        .bind(limit)
        .bind(offset)
        .fetch_all(pool)
        .await?;
    Ok((rows, total))
}

pub async fn get_card_user(
    pool: &SqlitePool,
    user_id: &str,
    card_id: i64,
) -> Result<Option<QuotaCardRow>, RewardError> {
    let sql = format!("SELECT {CARD_COLS} FROM quota_cards WHERE id = ? AND user_id = ?");
    Ok(sqlx::query_as::<_, QuotaCardRow>(&sql)
        .bind(card_id)
        .bind(user_id)
        .fetch_optional(pool)
        .await?)
}

pub async fn list_cards_admin(
    pool: &SqlitePool,
    limit: i64,
    offset: i64,
) -> Result<(Vec<QuotaCardRow>, i64), RewardError> {
    let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM quota_cards")
        .fetch_one(pool)
        .await?;
    let sql = format!("SELECT {CARD_COLS} FROM quota_cards ORDER BY id DESC LIMIT ? OFFSET ?");
    let rows = sqlx::query_as::<_, QuotaCardRow>(&sql)
        .bind(limit)
        .bind(offset)
        .fetch_all(pool)
        .await?;
    Ok((rows, total))
}

pub async fn card_models(
    pool: &SqlitePool,
    card_ids: &[i64],
) -> Result<HashMap<i64, Vec<(i64, String)>>, RewardError> {
    if card_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let mut sql = String::from(
        "SELECT card_id, virtual_model_id, name_snapshot FROM quota_card_models WHERE card_id IN (",
    );
    for n in 0..card_ids.len() {
        if n > 0 {
            sql.push(',');
        }
        sql.push('?');
    }
    sql.push_str(") ORDER BY card_id, virtual_model_id");
    let mut q = sqlx::query(&sql);
    for id in card_ids {
        q = q.bind(id);
    }
    let rows = q.fetch_all(pool).await?;
    let mut out: HashMap<i64, Vec<(i64, String)>> = HashMap::new();
    for r in rows {
        out.entry(r.get::<i64, _>("card_id"))
            .or_default()
            .push((r.get("virtual_model_id"), r.get("name_snapshot")));
    }
    Ok(out)
}

pub async fn card_usage_paged(
    pool: &SqlitePool,
    card_id: i64,
    limit: i64,
    offset: i64,
) -> Result<(Vec<QuotaCardUsageRow>, i64), RewardError> {
    let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM quota_card_usage WHERE card_id = ?")
        .bind(card_id)
        .fetch_one(pool)
        .await?;
    let rows = sqlx::query_as::<_, QuotaCardUsageRow>(
        "SELECT id, card_id, request_id, virtual_model_id, tokens, covered_micros, created_at \
         FROM quota_card_usage WHERE card_id = ? ORDER BY id DESC LIMIT ? OFFSET ?",
    )
    .bind(card_id)
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?;
    Ok((rows, total))
}

pub async fn eligible_card_tx(
    conn: &mut SqliteConnection,
    user_id: &str,
    virtual_model_id: i64,
    now: i64,
) -> Result<Option<CardPick>, sqlx::Error> {
    let row: Option<(i64, i64)> = sqlx::query_as(
        "SELECT c.id, c.tokens_total - c.tokens_used AS remaining \
         FROM quota_cards c JOIN quota_card_models m ON m.card_id = c.id \
         WHERE c.user_id = ?1 AND m.virtual_model_id = ?2 \
           AND c.revoked_at IS NULL AND c.tokens_used < c.tokens_total \
           AND c.valid_from <= ?3 AND (c.expires_at IS NULL OR c.expires_at > ?3) \
         ORDER BY COALESCE(c.expires_at, 9223372036854775807) ASC, c.id ASC LIMIT 1",
    )
    .bind(user_id)
    .bind(virtual_model_id)
    .bind(now)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(row.map(|(card_id, remaining)| CardPick { card_id, remaining }))
}

pub async fn eligible_card(
    pool: &SqlitePool,
    user_id: &str,
    virtual_model_id: i64,
    now: i64,
) -> Result<Option<CardPick>, sqlx::Error> {
    let mut conn = pool.acquire().await?;
    eligible_card_tx(&mut conn, user_id, virtual_model_id, now).await
}

/// Same-transaction card consumption. `tokens` is clamped to `remaining`; a
/// conditional UPDATE guards the upper bound and `request_id` makes it idempotent.
pub async fn consume_tx(
    conn: &mut SqliteConnection,
    pick: CardPick,
    request_id: &str,
    virtual_model_id: i64,
    tokens: i64,
    covered_micros: i64,
    now: i64,
) -> Result<bool, sqlx::Error> {
    if tokens <= 0 || covered_micros <= 0 {
        return Ok(false);
    }
    let seen: Option<i64> =
        sqlx::query_scalar("SELECT 1 FROM quota_card_usage WHERE request_id = ?")
            .bind(request_id)
            .fetch_optional(&mut *conn)
            .await?;
    if seen.is_some() {
        return Ok(false);
    }
    let tokens = tokens.min(pick.remaining).max(0);
    if tokens == 0 {
        return Ok(false);
    }
    let updated = sqlx::query(
        "UPDATE quota_cards SET tokens_used = tokens_used + ?1 \
         WHERE id = ?2 AND revoked_at IS NULL AND tokens_used + ?1 <= tokens_total",
    )
    .bind(tokens)
    .bind(pick.card_id)
    .execute(&mut *conn)
    .await?
    .rows_affected();
    if updated == 0 {
        return Ok(false);
    }
    sqlx::query(
        "INSERT INTO quota_card_usage (card_id, request_id, virtual_model_id, tokens, covered_micros, created_at) \
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(pick.card_id)
    .bind(request_id)
    .bind(virtual_model_id)
    .bind(tokens)
    .bind(covered_micros)
    .bind(now)
    .execute(&mut *conn)
    .await?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::sqlite::SqliteConnectOptions;
    use sqlx::Connection;

    async fn setup() -> (SqlitePool, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.db");
        let options = SqliteConnectOptions::new()
            .filename(&path)
            .create_if_missing(true)
            .foreign_keys(true);
        {
            let mut conn = sqlx::SqliteConnection::connect_with(&options)
                .await
                .unwrap();
            sqlx::raw_sql(include_str!("../../../db/schema_baseline.sql"))
                .execute(&mut conn)
                .await
                .unwrap();
            conn.close().await.unwrap();
        }
        let pool = sqlx::SqlitePool::connect_with(options).await.unwrap();
        sqlx::query(
            "INSERT INTO users (id, username, password_hash, created_at, updated_at) \
             VALUES ('u1','alice','x',1000,1000), ('u2','bob','x',1000,1000)",
        )
        .execute(&pool)
        .await
        .unwrap();
        (pool, dir)
    }

    async fn seed_gift(pool: &SqlitePool, tokens: i64) -> i64 {
        create_gift(
            pool,
            &GiftUpsert {
                code: &format!("g{tokens}"),
                kind: "tokens",
                title: "tokens",
                description: "",
                amount_micros: None,
                tokens: Some(tokens),
                plan_code: None,
                valid_days: 30,
                is_enabled: true,
                model_ids: &[7],
                now: 1000,
            },
        )
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn claim_issues_one_card_and_is_limit_bound() {
        let (pool, _dir) = setup().await;
        let gift = seed_gift(&pool, 100).await;
        let task = create_task(
            &pool,
            &TaskUpsert {
                code: "t1",
                task_kind: "email_bound",
                params: r#"{"verified":true}"#,
                title: "",
                description: "",
                is_enabled: true,
                now: 1000,
            },
        )
        .await
        .unwrap();
        let activity = create_activity(
            &pool,
            &ActivityUpsert {
                code: "a1",
                title: "A",
                description: "",
                gift_ids: &[gift],
                task_ids: &[task],
                starts_at: None,
                ends_at: None,
                daily_limit: None,
                per_user_limit: Some(1),
                total_limit: None,
                popup: false,
                is_enabled: true,
                now: 1000,
            },
        )
        .await
        .unwrap();
        let act = get_activity(&pool, activity).await.unwrap().unwrap();
        let g = get_gift(&pool, gift).await.unwrap().unwrap();
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
        let out = claim_activity_tx(
            &mut tx,
            "u1",
            &act,
            std::slice::from_ref(&g),
            &serde_json::json!({"ok": true}),
            0,
            86_400,
            2000,
        )
        .await
        .unwrap();
        let card = issue_token_card_tx(
            &mut tx,
            "u1",
            &g,
            Some(out.claim_id),
            out.issues[0].issue_id,
            &[(7, "m7".into())],
            2000,
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(card.tokens_total, 100);
        assert_eq!(card.gift_id, Some(gift));
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
        let again = claim_activity_tx(
            &mut tx,
            "u1",
            &act,
            std::slice::from_ref(&g),
            &serde_json::json!({}),
            0,
            86_400,
            2001,
        )
        .await;
        assert!(matches!(again, Err(RewardError::PerUserLimitReached)));
        drop(tx);
    }

    #[tokio::test]
    async fn code_batch_redeems_once_per_user_and_honours_expiry() {
        let (pool, _dir) = setup().await;
        let gift = create_gift(
            &pool,
            &GiftUpsert {
                code: "balance",
                kind: "balance",
                title: "balance",
                description: "",
                amount_micros: Some(1_000_000),
                tokens: None,
                plan_code: None,
                valid_days: 0,
                is_enabled: true,
                model_ids: &[],
                now: 1000,
            },
        )
        .await
        .unwrap();
        let sealed = vec![SealedGiftCode {
            code_hash: "hash-1".into(),
            code_cipher: vec![1, 2, 3],
            code_hint: "hint".into(),
        }];
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
        create_code_batch_tx(
            &mut tx,
            &CodeBatchUpsert {
                gift_ids: &[gift],
                title: "batch",
                memo: "",
                expires_at: Some(3000),
                created_by: Some("u1"),
                now: 1000,
            },
            &sealed,
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
        let out = redeem_code_tx(&mut tx, "u1", "hash-1", 2000).await.unwrap();
        assert_eq!(out.issues[0].gift.kind, "balance");
        tx.commit().await.unwrap();
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
        assert!(matches!(
            redeem_code_tx(&mut tx, "u1", "hash-1", 2001).await,
            Err(RewardError::AlreadyClaimed)
        ));
        drop(tx);
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
        assert!(matches!(
            redeem_code_tx(&mut tx, "u2", "hash-1", 3001).await,
            Err(RewardError::CodeExpired)
        ));
    }
}
