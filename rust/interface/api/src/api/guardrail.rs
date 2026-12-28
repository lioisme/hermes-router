//! Admin guardrail policy library.
//!
//! Policies are reusable rule combinations; provider instances bind one or more
//! policies through `/admin/provider-instances`. Built-in policies are immutable.

use axum::extract::{Path, Query, State};
use axum::routing::post;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::BusinessState;
use hermes_router_http_auth::AdminContext;
use hermes_router_platform::error::GatewayError;

use crate::db::guardrail::{self, GuardrailPolicyRow};
use crate::db::guardrail_log::{self, EventFilter, GuardrailEventRow};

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
        .route("/admin/guardrail-logs", axum::routing::get(list_logs))
        .route("/admin/guardrail-logs/{id}", axum::routing::get(get_log))
        .route(
            "/admin/guardrail-logs/replay/{request_id}",
            axum::routing::get(replay_logs),
        )
}

#[derive(Debug, Deserialize)]
struct LogQuery {
    request_id: Option<String>,
    provider_instance_id: Option<i64>,
    stage: Option<String>,
    action: Option<String>,
    from: Option<i64>,
    to: Option<i64>,
    #[serde(default = "default_page")]
    page: i64,
    #[serde(default = "default_page_size")]
    page_size: i64,
}

fn default_page() -> i64 {
    1
}

fn default_page_size() -> i64 {
    20
}

fn event_json(row: &GuardrailEventRow) -> Value {
    json!({
        "id": row.id,
        "schema_version": row.schema_version,
        "request_id": row.request_id,
        "attempt_seq": row.attempt_seq,
        "provider_instance_id": row.provider_instance_id,
        "provider_instance_name": row.provider_instance_name,
        "upstream_model_id": row.upstream_model_id,
        "upstream_model_name": row.upstream_model_name,
        "stage": row.stage,
        "action": row.action,
        "outcome": row.outcome,
        "policies": serde_json::from_str::<Value>(&row.policies_json).unwrap_or_else(|_| json!([])),
        "findings": serde_json::from_str::<Value>(&row.findings_json).unwrap_or_else(|_| json!([])),
        "detail": row.detail,
        "elapsed_us": row.elapsed_us,
        "created_at": row.created_at,
    })
}

async fn list_logs(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Query(query): Query<LogQuery>,
) -> Result<Json<Value>, GatewayError> {
    let page_size = query.page_size.clamp(1, 100);
    let (rows, total) = guardrail_log::list_events(
        &app.pool,
        &EventFilter {
            request_id: query.request_id.as_deref().filter(|s| !s.is_empty()),
            provider_instance_id: query.provider_instance_id,
            stage: query.stage.as_deref().filter(|s| !s.is_empty()),
            action: query.action.as_deref().filter(|s| !s.is_empty()),
            from: query.from,
            to: query.to,
        },
        query.page.max(1),
        page_size,
    )
    .await?;
    Ok(Json(json!({
        "object": "list",
        "data": rows.iter().map(event_json).collect::<Vec<_>>(),
        "total": total,
        "page": query.page.max(1),
        "page_size": page_size,
    })))
}

async fn get_log(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
) -> Result<Json<Value>, GatewayError> {
    let row = guardrail_log::get_event(&app.pool, id)
        .await?
        .ok_or_else(|| {
            GatewayError::not_found(hermes_router_platform::error::ApiError::new(
                "guardrail log event not found",
                hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
            ))
        })?;
    Ok(Json(json!({ "guardrail_log": event_json(&row) })))
}

async fn replay_logs(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(request_id): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    let rows = guardrail_log::events_for_request(&app.pool, &request_id).await?;
    let decisions = crate::db::routing_policies::decisions_for_request(&app.pool, &request_id)
        .await
        .unwrap_or_default();
    Ok(Json(json!({
        "request_id": request_id,
        "events": rows.iter().map(event_json).collect::<Vec<_>>(),
        "routing_decisions": decisions,
    })))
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
            GatewayError::bad_request("built-in guardrail policy cannot be deleted")
                .with_code("invalid_config"),
        );
    }
    if guardrail::policy_instance_references(&app.pool, id).await? > 0 {
        return Err(GatewayError::bad_request(
            "guardrail policy is selected by a provider instance",
        )
        .with_code("invalid_config"));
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
