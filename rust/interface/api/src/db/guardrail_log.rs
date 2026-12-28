//! Append-only safety guardrail audit events (metadata only).

use hermes_router_db::Pool;
use serde::Serialize;
use sqlx::FromRow;

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct GuardrailEventRow {
    pub id: i64,
    pub schema_version: i64,
    pub request_id: String,
    pub attempt_seq: i64,
    pub provider_instance_id: Option<i64>,
    pub provider_instance_name: String,
    pub upstream_model_id: Option<i64>,
    pub upstream_model_name: String,
    pub stage: String,
    pub action: String,
    pub outcome: String,
    pub policies_json: String,
    pub findings_json: String,
    pub detail: String,
    pub elapsed_us: i64,
    pub created_at: i64,
}

pub struct NewGuardrailEvent<'a> {
    pub request_id: &'a str,
    pub attempt_seq: i64,
    pub provider_instance_id: Option<i64>,
    pub provider_instance_name: &'a str,
    pub upstream_model_id: Option<i64>,
    pub upstream_model_name: &'a str,
    pub stage: &'a str,
    pub action: &'a str,
    pub outcome: &'a str,
    pub policies_json: &'a str,
    pub findings_json: &'a str,
    pub detail: &'a str,
    pub elapsed_us: i64,
    pub created_at: i64,
}

#[allow(clippy::too_many_arguments)]
pub async fn insert_event(pool: &Pool, event: &NewGuardrailEvent<'_>) -> Result<i64, sqlx::Error> {
    let row: (i64,) = sqlx::query_as(
        "INSERT INTO guardrail_events \
         (schema_version, request_id, attempt_seq, provider_instance_id, provider_instance_name, \
          upstream_model_id, upstream_model_name, stage, action, outcome, policies_json, findings_json, \
          detail, elapsed_us, created_at) \
         VALUES (1, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) RETURNING id",
    )
    .bind(event.request_id)
    .bind(event.attempt_seq)
    .bind(event.provider_instance_id)
    .bind(event.provider_instance_name)
    .bind(event.upstream_model_id)
    .bind(event.upstream_model_name)
    .bind(event.stage)
    .bind(event.action)
    .bind(event.outcome)
    .bind(event.policies_json)
    .bind(event.findings_json)
    .bind(event.detail)
    .bind(event.elapsed_us)
    .bind(event.created_at)
    .fetch_one(pool)
    .await?;
    Ok(row.0)
}

#[derive(Debug, Default)]
pub struct EventFilter<'a> {
    pub request_id: Option<&'a str>,
    pub provider_instance_id: Option<i64>,
    pub stage: Option<&'a str>,
    pub action: Option<&'a str>,
    pub from: Option<i64>,
    pub to: Option<i64>,
}

pub async fn list_events(
    pool: &Pool,
    filter: &EventFilter<'_>,
    page: i64,
    page_size: i64,
) -> Result<(Vec<GuardrailEventRow>, i64), sqlx::Error> {
    let where_sql = "WHERE (?1 IS NULL OR request_id = ?1) \
        AND (?2 IS NULL OR provider_instance_id = ?2) \
        AND (?3 IS NULL OR stage = ?3) \
        AND (?4 IS NULL OR action = ?4) \
        AND (?5 IS NULL OR created_at >= ?5) \
        AND (?6 IS NULL OR created_at <= ?6)";
    let total: i64 = sqlx::query_scalar(&format!(
        "SELECT COUNT(*) FROM guardrail_events {where_sql}"
    ))
    .bind(filter.request_id)
    .bind(filter.provider_instance_id)
    .bind(filter.stage)
    .bind(filter.action)
    .bind(filter.from)
    .bind(filter.to)
    .fetch_one(pool)
    .await?;
    let rows = sqlx::query_as(&format!(
        "SELECT * FROM guardrail_events {where_sql} ORDER BY id DESC LIMIT ?7 OFFSET ?8"
    ))
    .bind(filter.request_id)
    .bind(filter.provider_instance_id)
    .bind(filter.stage)
    .bind(filter.action)
    .bind(filter.from)
    .bind(filter.to)
    .bind(page_size)
    .bind((page - 1).max(0) * page_size)
    .fetch_all(pool)
    .await?;
    Ok((rows, total))
}

pub async fn get_event(pool: &Pool, id: i64) -> Result<Option<GuardrailEventRow>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM guardrail_events WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await
}

pub async fn events_for_request(
    pool: &Pool,
    request_id: &str,
) -> Result<Vec<GuardrailEventRow>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM guardrail_events WHERE request_id = ? ORDER BY id ASC")
        .bind(request_id)
        .fetch_all(pool)
        .await
}
