//! Guardrail policy storage.
//!
//! Policies are reusable rule combinations; provider instances select one or
//! more policies. Built-in policies are read-only seeds; custom policies carry
//! a monotonically increasing revision so in-flight decisions stay explainable.

use hermes_router_db::Pool;
use serde::Serialize;
use sqlx::FromRow;

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct GuardrailPolicyRow {
    pub id: i64,
    pub policy_key: Option<String>,
    pub name: String,
    pub description: String,
    pub builtin: i64,
    pub config_json: String,
    pub revision: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

pub async fn list_policies(pool: &Pool) -> Result<Vec<GuardrailPolicyRow>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM guardrail_policies ORDER BY builtin DESC, id ASC")
        .fetch_all(pool)
        .await
}

pub async fn get_policy(pool: &Pool, id: i64) -> Result<Option<GuardrailPolicyRow>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM guardrail_policies WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await
}

pub async fn get_policy_by_key(
    pool: &Pool,
    key: &str,
) -> Result<Option<GuardrailPolicyRow>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM guardrail_policies WHERE policy_key = ?")
        .bind(key)
        .fetch_optional(pool)
        .await
}

pub async fn create_policy(
    pool: &Pool,
    name: &str,
    description: &str,
    config_json: &str,
    now: i64,
) -> Result<GuardrailPolicyRow, sqlx::Error> {
    sqlx::query_as(
        "INSERT INTO guardrail_policies (name, description, builtin, config_json, revision, created_at, updated_at) \
         VALUES (?, ?, 0, ?, 1, ?, ?) RETURNING *",
    )
    .bind(name)
    .bind(description)
    .bind(config_json)
    .bind(now)
    .bind(now)
    .fetch_one(pool)
    .await
}

pub async fn create_builtin_policy(
    pool: &Pool,
    key: &str,
    name: &str,
    description: &str,
    config_json: &str,
    now: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO guardrail_policies (policy_key, name, description, builtin, config_json, revision, created_at, updated_at) \
         VALUES (?, ?, ?, 1, ?, 1, ?, ?) ON CONFLICT(policy_key) DO NOTHING",
    )
    .bind(key)
    .bind(name)
    .bind(description)
    .bind(config_json)
    .bind(now)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn update_policy(
    pool: &Pool,
    id: i64,
    name: &str,
    description: &str,
    config_json: &str,
    now: i64,
) -> Result<Option<GuardrailPolicyRow>, sqlx::Error> {
    sqlx::query_as(
        "UPDATE guardrail_policies SET name = ?, description = ?, config_json = ?, \
         revision = revision + 1, updated_at = ? WHERE id = ? AND builtin = 0 RETURNING *",
    )
    .bind(name)
    .bind(description)
    .bind(config_json)
    .bind(now)
    .bind(id)
    .fetch_optional(pool)
    .await
}

pub async fn delete_policy(pool: &Pool, id: i64) -> Result<bool, sqlx::Error> {
    let n = sqlx::query("DELETE FROM guardrail_policies WHERE id = ? AND builtin = 0")
        .bind(id)
        .execute(pool)
        .await?
        .rows_affected();
    Ok(n > 0)
}

pub async fn policy_instance_references(pool: &Pool, id: i64) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM provider_instance_guardrail_policies WHERE policy_id = ?",
    )
    .bind(id)
    .fetch_one(pool)
    .await
}

pub async fn instance_policy_ids(pool: &Pool, instance_id: i64) -> Result<Vec<i64>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT policy_id FROM provider_instance_guardrail_policies \
         WHERE provider_instance_id = ? ORDER BY policy_id",
    )
    .bind(instance_id)
    .fetch_all(pool)
    .await
}

pub async fn set_instance_policies(
    pool: &Pool,
    instance_id: i64,
    policy_ids: &[i64],
) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM provider_instance_guardrail_policies WHERE provider_instance_id = ?")
        .bind(instance_id)
        .execute(pool)
        .await?;
    for id in policy_ids {
        sqlx::query(
            "INSERT OR IGNORE INTO provider_instance_guardrail_policies (provider_instance_id, policy_id) VALUES (?, ?)",
        )
        .bind(instance_id)
        .bind(id)
        .execute(pool)
        .await?;
    }
    Ok(())
}

/// Policies selected by every provider instance reachable from a platform model.
pub async fn selected_policies_for_model(
    pool: &Pool,
    model_name: &str,
) -> Result<Vec<GuardrailPolicyRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT DISTINCT gp.* FROM guardrail_policies gp \
         JOIN provider_instance_guardrail_policies b ON b.policy_id = gp.id \
         JOIN provider_instances pi ON pi.id = b.provider_instance_id \
         JOIN channels c ON c.id = pi.channel_id \
         JOIN physical_models pm ON pm.channel_id = pi.channel_id \
         JOIN virtual_model_routes r ON r.physical_model_id = pm.id \
         JOIN virtual_models vm ON vm.id = r.virtual_model_id \
         WHERE vm.name = ? AND c.is_active = 1 AND pm.is_active = 1 AND r.is_active = 1 \
         ORDER BY gp.id",
    )
    .bind(model_name)
    .fetch_all(pool)
    .await
}
