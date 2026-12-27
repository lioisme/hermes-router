//! Admin guardrail policy library.
//!
//! Policies are reusable rule combinations; provider instances bind one or more
//! policies through `/admin/provider-instances`. Built-in policies are immutable.

use axum::extract::{Path, State};
use axum::routing::post;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::BusinessState;
use hermes_router_http_auth::AdminContext;
use hermes_router_platform::error::GatewayError;

use crate::db::guardrail::{self, GuardrailPolicyRow};

const MAX_CONFIG_BYTES: usize = 65_536;

pub fn admin_routes() -> Router<BusinessState> {
    Router::new()
        .route(
            "/admin/guardrail-policies",
            axum::routing::get(list_policies).post(create_policy),
        )
        .route(
            "/admin/guardrail-policies/{id}",
            axum::routing::get(get_policy)
                .patch(update_policy)
                .delete(delete_policy),
        )
        .route(
            "/admin/guardrail-policies/{id}/duplicate",
            post(duplicate_policy),
        )
}

fn invalid(message: &str) -> GatewayError {
    GatewayError::bad_request(message).with_code("invalid_config")
}

fn policy_json(row: &GuardrailPolicyRow) -> Value {
    let config: Value = serde_json::from_str(&row.config_json).unwrap_or(Value::Null);
    json!({
        "id": row.id,
        "policy_key": row.policy_key,
        "name": row.name,
        "description": row.description,
        "builtin": row.builtin != 0,
        "config": config,
        "revision": row.revision,
        "created_at": row.created_at,
        "updated_at": row.updated_at,
    })
}

fn validate_config(config: &Value) -> Result<String, GatewayError> {
    if !config.is_object() {
        return Err(invalid("guardrail policy config must be an object"));
    }
    let mut value = config.clone();
    if value.get("id").is_none_or(Value::is_null) {
        value["id"] = Value::String("policy".to_string());
    }
    let spec: hermes_core_guardrail::PolicySpec = serde_json::from_value(value.clone())
        .map_err(|_| invalid("guardrail config does not match policy schema"))?;
    hermes_core_guardrail::CompiledPolicy::compile(&spec)
        .map_err(|_| invalid("guardrail policy failed validation"))?;
    let raw = serde_json::to_string(&value).map_err(|_| invalid("invalid guardrail config"))?;
    if raw.len() > MAX_CONFIG_BYTES {
        return Err(invalid("guardrail policy config is too large"));
    }
    Ok(raw)
}

async fn list_policies(
    State(app): State<BusinessState>,
    _admin: AdminContext,
) -> Result<Json<Value>, GatewayError> {
    let rows = guardrail::list_policies(&app.pool).await?;
    Ok(Json(json!({
        "object": "list",
        "data": rows.iter().map(policy_json).collect::<Vec<_>>(),
        "total": rows.len(),
    })))
}

async fn get_policy(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
) -> Result<Json<Value>, GatewayError> {
    let row = guardrail::get_policy(&app.pool, id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    Ok(Json(json!({ "guardrail_policy": policy_json(&row) })))
}

#[derive(Debug, Deserialize)]
struct PolicyBody {
    name: String,
    #[serde(default)]
    description: String,
    config: Value,
}

async fn create_policy(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Json(body): Json<PolicyBody>,
) -> Result<Json<Value>, GatewayError> {
    let name = body.name.trim();
    if name.is_empty() || name.chars().count() > 128 {
        return Err(invalid("policy name is required (<=128 chars)"));
    }
    let config = validate_config(&body.config)?;
    let row = guardrail::create_policy(
        &app.pool,
        name,
        body.description.trim(),
        &config,
        hermes_core_primitives::time::now_epoch(),
    )
    .await?;
    Ok(Json(json!({ "guardrail_policy": policy_json(&row) })))
}

async fn update_policy(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
    Json(body): Json<PolicyBody>,
) -> Result<Json<Value>, GatewayError> {
    let name = body.name.trim();
    if name.is_empty() || name.chars().count() > 128 {
        return Err(invalid("policy name is required (<=128 chars)"));
    }
    let config = validate_config(&body.config)?;
    let row = guardrail::update_policy(
        &app.pool,
        id,
        name,
        body.description.trim(),
        &config,
        hermes_core_primitives::time::now_epoch(),
    )
    .await?
    .ok_or_else(GatewayError::admin_not_found)?;
    Ok(Json(json!({ "guardrail_policy": policy_json(&row) })))
}

async fn delete_policy(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
) -> Result<Json<Value>, GatewayError> {
    let row = guardrail::get_policy(&app.pool, id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    if row.builtin != 0 {
        return Err(
            GatewayError::conflict("built-in guardrail policy cannot be deleted")
                .with_code("invalid_config"),
        );
    }
    if guardrail::policy_instance_references(&app.pool, id).await? > 0 {
        return Err(
            GatewayError::conflict("guardrail policy is selected by a provider instance")
                .with_code("invalid_config"),
        );
    }
    if !guardrail::delete_policy(&app.pool, id).await? {
        return Err(GatewayError::admin_not_found());
    }
    Ok(Json(json!({ "ok": true })))
}

async fn duplicate_policy(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
) -> Result<Json<Value>, GatewayError> {
    let row = guardrail::get_policy(&app.pool, id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    let name: String = format!("{} (copy)", row.name).chars().take(128).collect();
    let created = guardrail::create_policy(
        &app.pool,
        &name,
        &row.description,
        &row.config_json,
        hermes_core_primitives::time::now_epoch(),
    )
    .await?;
    Ok(Json(json!({ "guardrail_policy": policy_json(&created) })))
}
