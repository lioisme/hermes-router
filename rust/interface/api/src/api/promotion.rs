//! Promotion API (2026-12-13 owner brief): gifts, tasks, activities and gift
//! codes under one marketing surface.
//!
//! * user: activity list/claim, issued cards, gift issues, code redemption,
//!   GitHub binding-token reveal;
//! * admin: gift/task/activity/code CRUD + batch, claims/cards ledgers,
//!   condition-driver catalog and model options;
//! * condition evaluation is delegated to the marketing driver registry; this
//!   file contains no vendor-specific branch;
//! * balance gifts are fulfilled by `hermes-router-commerce` in the same
//!   transaction; token gifts create a quota card; subscriptions fail closed.

use std::collections::{HashMap, HashSet};

use axum::extract::{Path, Query, State};
use axum::http::{header::CACHE_CONTROL, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::db::{reward_evidence, TimeStamp};
use crate::BusinessState;
use hermes_router_http_auth::{AdminContext, AuthContext};
use hermes_router_marketing_drivers::{
    condition_driver, condition_drivers, ConditionDriver, ConditionProgress, DriverError,
};
use hermes_router_platform::batch_results;
use hermes_router_platform::error::{
    ApiError, GatewayError, ERROR_TYPE_INVALID_REQUEST, ERROR_TYPE_SERVER,
};
use sqlx::SqlitePool;

use super::params::{
    batch_response, parse_numeric_ids, validate_batch, BatchItem, BatchOp, BatchRequest,
};
use hermes_router_reward::{
    ActivityRow, ActivityUpsert, CodeBatchUpsert, GiftRow, GiftUpsert, SealedGiftCode, TaskRow,
    TaskUpsert,
};

/// Promotion error → gateway error (single mapping point).
trait PromotionResult<T> {
    fn promotion(self) -> Result<T, GatewayError>;
}
impl<T> PromotionResult<T> for Result<T, hermes_router_reward::RewardError> {
    fn promotion(self) -> Result<T, GatewayError> {
        self.map_err(reward_write_error)
    }
}

// ─── Routes ──────────────────────────────────────────────────────────────────

pub fn routes() -> Router<BusinessState> {
    Router::new()
        .route("/rewards/activities", get(list_activities))
        .route("/rewards/activities/{id}/claim", post(claim_activity))
        .route("/rewards/cards", get(list_cards))
        .route("/rewards/cards/{id}", get(get_card))
        .route("/rewards/issues", get(list_issues))
        .route("/rewards/codes/redeem", post(redeem_code))
        .route("/rewards/binding-token/reveal", post(reveal_binding_token))
}

pub fn admin_routes() -> Router<BusinessState> {
    Router::new()
        .route(
            "/admin/marketing/gifts",
            get(admin_list_gifts).post(admin_create_gift),
        )
        .route(
            "/admin/marketing/gifts/{id}",
            patch(admin_update_gift).delete(admin_delete_gift),
        )
        .route("/admin/marketing/gifts/batch", post(admin_batch_gifts))
        .route(
            "/admin/marketing/tasks",
            get(admin_list_tasks).post(admin_create_task),
        )
        .route(
            "/admin/marketing/tasks/{id}",
            patch(admin_update_task).delete(admin_delete_task),
        )
        .route("/admin/marketing/tasks/batch", post(admin_batch_tasks))
        .route(
            "/admin/marketing/activities",
            get(admin_list_activities).post(admin_create_activity),
        )
        .route(
            "/admin/marketing/activities/{id}",
            patch(admin_update_activity).delete(admin_delete_activity),
        )
        .route(
            "/admin/marketing/activities/batch",
            post(admin_batch_activities),
        )
        .route(
            "/admin/marketing/codes",
            get(admin_list_code_batches).post(admin_create_code_batch),
        )
        .route(
            "/admin/marketing/codes/{id}",
            patch(admin_update_code_batch).delete(admin_delete_code_batch),
        )
        .route(
            "/admin/marketing/codes/{id}/items",
            get(admin_list_batch_codes),
        )
        .route(
            "/admin/marketing/code-items/{id}/reveal",
            get(admin_reveal_code),
        )
        .route(
            "/admin/marketing/code-items/{id}/claims",
            get(admin_code_claims),
        )
        .route(
            "/admin/marketing/condition-drivers",
            get(admin_condition_drivers),
        )
        .route("/admin/marketing/model-options", get(admin_model_options))
        .route("/admin/marketing/claims", get(admin_list_claims))
        .route("/admin/marketing/cards", get(admin_list_cards))
}

// ─── Errors ──────────────────────────────────────────────────────────────────

fn activity_not_found() -> GatewayError {
    GatewayError::new(
        StatusCode::NOT_FOUND,
        ApiError::new("reward activity not found", ERROR_TYPE_INVALID_REQUEST)
            .with_code("reward_activity_not_found"),
    )
}

fn activity_disabled() -> GatewayError {
    GatewayError::new(
        StatusCode::CONFLICT,
        ApiError::new("reward activity is disabled", ERROR_TYPE_INVALID_REQUEST)
            .with_code("reward_activity_disabled"),
    )
}

fn activity_not_started() -> GatewayError {
    GatewayError::new(
        StatusCode::CONFLICT,
        ApiError::new(
            "reward activity has not started",
            ERROR_TYPE_INVALID_REQUEST,
        )
        .with_code("reward_activity_not_started"),
    )
}

fn activity_ended() -> GatewayError {
    GatewayError::new(
        StatusCode::CONFLICT,
        ApiError::new("reward activity has ended", ERROR_TYPE_INVALID_REQUEST)
            .with_code("reward_activity_ended"),
    )
}

fn gift_not_found() -> GatewayError {
    GatewayError::new(
        StatusCode::NOT_FOUND,
        ApiError::new("gift not found", ERROR_TYPE_INVALID_REQUEST).with_code("gift_not_found"),
    )
}

fn gift_disabled() -> GatewayError {
    GatewayError::new(
        StatusCode::CONFLICT,
        ApiError::new("gift is disabled", ERROR_TYPE_INVALID_REQUEST).with_code("gift_disabled"),
    )
}

fn task_not_met(reason: &str) -> GatewayError {
    GatewayError::new(
        StatusCode::UNPROCESSABLE_ENTITY,
        ApiError::new(
            format!("task requirement not met: {reason}"),
            ERROR_TYPE_INVALID_REQUEST,
        )
        .with_code("reward_task_not_met"),
    )
}

fn card_not_found() -> GatewayError {
    GatewayError::new(
        StatusCode::NOT_FOUND,
        ApiError::new("quota card not found", ERROR_TYPE_INVALID_REQUEST)
            .with_code("quota_card_not_found"),
    )
}

fn already_claimed() -> GatewayError {
    GatewayError::new(
        StatusCode::CONFLICT,
        ApiError::new("reward already claimed", ERROR_TYPE_INVALID_REQUEST)
            .with_code("reward_already_claimed"),
    )
}

fn reward_daily_limit_reached() -> GatewayError {
    GatewayError::new(
        StatusCode::CONFLICT,
        ApiError::new("daily claim limit reached", ERROR_TYPE_INVALID_REQUEST)
            .with_code("reward_daily_limit_reached"),
    )
}

fn reward_total_limit_reached() -> GatewayError {
    GatewayError::new(
        StatusCode::CONFLICT,
        ApiError::new("total claim limit reached", ERROR_TYPE_INVALID_REQUEST)
            .with_code("reward_total_limit_reached"),
    )
}

fn reward_per_user_limit_reached() -> GatewayError {
    GatewayError::new(
        StatusCode::CONFLICT,
        ApiError::new("per-user claim limit reached", ERROR_TYPE_INVALID_REQUEST)
            .with_code("reward_per_user_limit_reached"),
    )
}

fn code_used() -> GatewayError {
    GatewayError::new(
        StatusCode::CONFLICT,
        ApiError::new("gift code already used", ERROR_TYPE_INVALID_REQUEST)
            .with_code("redeem_used"),
    )
}

fn code_inactive() -> GatewayError {
    GatewayError::new(
        StatusCode::CONFLICT,
        ApiError::new("gift code is inactive", ERROR_TYPE_INVALID_REQUEST)
            .with_code("redeem_inactive"),
    )
}

fn code_expired() -> GatewayError {
    GatewayError::new(
        StatusCode::CONFLICT,
        ApiError::new("gift code has expired", ERROR_TYPE_INVALID_REQUEST)
            .with_code("redeem_expired"),
    )
}

fn code_invalid() -> GatewayError {
    GatewayError::new(
        StatusCode::NOT_FOUND,
        ApiError::new("invalid gift code", ERROR_TYPE_INVALID_REQUEST).with_code("redeem_invalid"),
    )
}

fn gift_unsupported() -> GatewayError {
    GatewayError::new(
        StatusCode::UNPROCESSABLE_ENTITY,
        ApiError::new(
            "subscription gifts are not implemented yet",
            ERROR_TYPE_INVALID_REQUEST,
        )
        .with_code("gift_kind_unsupported"),
    )
}

fn invalid_config(message: &str) -> GatewayError {
    GatewayError::new(
        StatusCode::BAD_REQUEST,
        ApiError::new(message, ERROR_TYPE_INVALID_REQUEST).with_code("invalid_config"),
    )
}

fn invalid_config_param(param: &str, message: &str) -> GatewayError {
    tracing::debug!(param, message, "invalid promotion config");
    GatewayError::new(
        StatusCode::BAD_REQUEST,
        ApiError::new(message, ERROR_TYPE_INVALID_REQUEST).with_code("invalid_config"),
    )
}

fn invalid_model() -> GatewayError {
    GatewayError::new(
        StatusCode::BAD_REQUEST,
        ApiError::new(
            "one or more models do not exist",
            ERROR_TYPE_INVALID_REQUEST,
        )
        .with_code("invalid_model"),
    )
}

fn token_missing() -> GatewayError {
    GatewayError::new(
        StatusCode::NOT_FOUND,
        ApiError::new("binding token not found", ERROR_TYPE_INVALID_REQUEST)
            .with_code("binding_token_missing"),
    )
}

fn token_unreadable() -> GatewayError {
    GatewayError::new(
        StatusCode::INTERNAL_SERVER_ERROR,
        ApiError::new("binding token cannot be decrypted", ERROR_TYPE_SERVER)
            .with_code("binding_token_unreadable"),
    )
}

/// T3(2026-12-15 令③):驱动的稳定码/状态是错误契约的一部分 —— 旧实现把
/// 「缺令牌 409 / GitHub 502」全压成 400 `invalid_condition`,前端只能显示
/// 「任务条件无效」。此处逐字保留驱动给出的码与态;5xx 用服务端错误型。
fn driver_error(e: DriverError) -> GatewayError {
    let status = StatusCode::from_u16(e.status).unwrap_or(StatusCode::BAD_REQUEST);
    let error_type = if status.is_server_error() {
        ERROR_TYPE_SERVER
    } else {
        ERROR_TYPE_INVALID_REQUEST
    };
    GatewayError::new(
        status,
        ApiError::new(e.message, error_type).with_code(e.code),
    )
}

fn reward_write_error(e: hermes_router_reward::RewardError) -> GatewayError {
    use hermes_router_reward::RewardError;
    match e {
        RewardError::InvalidParams(message) => invalid_config(&message),
        RewardError::CodeConflict => GatewayError::new(
            StatusCode::CONFLICT,
            ApiError::new("marketing code already exists", ERROR_TYPE_INVALID_REQUEST)
                .with_code("marketing_code_conflict"),
        ),
        RewardError::AlreadyClaimed => already_claimed(),
        RewardError::DailyLimitReached => reward_daily_limit_reached(),
        RewardError::TotalLimitReached => reward_total_limit_reached(),
        RewardError::PerUserLimitReached => reward_per_user_limit_reached(),
        RewardError::CodeUsed => code_used(),
        RewardError::CodeInactive => code_inactive(),
        RewardError::CodeExpired => code_expired(),
        RewardError::GiftUnsupported => gift_unsupported(),
        RewardError::NotFound => GatewayError::new(
            StatusCode::NOT_FOUND,
            ApiError::new("marketing object not found", ERROR_TYPE_INVALID_REQUEST)
                .with_code("marketing_not_found"),
        ),
        RewardError::Sql(error) => {
            // MIGRATION_LEDGER_V1:外键冲突(FK 约束)是业务可达状态
            // (引用删除/并发软删),非 500;映射 409。
            let msg = error.to_string();
            if msg.contains("FOREIGN KEY constraint failed") {
                tracing::warn!(error = %error, "promotion foreign key conflict");
                GatewayError::new(
                    StatusCode::CONFLICT,
                    ApiError::new("marketing reference conflict", ERROR_TYPE_INVALID_REQUEST)
                        .with_code("marketing_ref_conflict"),
                )
            } else {
                tracing::error!(error = %error, "promotion storage failed");
                GatewayError::server()
            }
        }
    }
}

// ─── Conditions ──────────────────────────────────────────────────────────────

struct ParsedCondition {
    driver: Option<&'static dyn ConditionDriver>,
    driver_key: String,
    params: Value,
    error: Option<String>,
}

async fn normalize_task(
    app: &BusinessState,
    kind: &str,
    params: &Value,
) -> Result<(&'static str, Value), GatewayError> {
    let driver = condition_driver(kind.trim())
        .ok_or_else(|| invalid_config(&format!("unknown task driver '{kind}'")))?;
    let params = driver.parse(params).map_err(|e| invalid_config(&e))?;
    let catalog = reward_evidence::RewardCatalog { pool: &app.pool };
    driver
        .validate_refs(&catalog, &params)
        .await
        .map_err(driver_error)?;
    Ok((driver.manifest().kind, params))
}

fn validate_window(starts_at: Option<i64>, ends_at: Option<i64>) -> Result<(), GatewayError> {
    if let (Some(start), Some(end)) = (starts_at, ends_at) {
        if end <= start {
            return Err(invalid_config("ends_at must be greater than starts_at"));
        }
    }
    Ok(())
}

fn validate_daily_limit(limit: Option<i64>) -> Result<(), GatewayError> {
    if limit.is_some_and(|n| n < 0) {
        return Err(invalid_config("daily_limit must be >= 0 or null"));
    }
    Ok(())
}

fn validate_limit(limit: Option<i64>, param: &str) -> Result<(), GatewayError> {
    if limit.is_some_and(|n| n <= 0) {
        return Err(invalid_config_param(
            param,
            &format!("{param} must be a positive integer or null"),
        ));
    }
    Ok(())
}

fn in_window(starts_at: Option<i64>, ends_at: Option<i64>, now: i64) -> Result<(), GatewayError> {
    if starts_at.is_some_and(|start| now < start) {
        return Err(activity_not_started());
    }
    if ends_at.is_some_and(|end| now >= end) {
        return Err(activity_ended());
    }
    Ok(())
}

async fn evaluate_condition(
    source: &reward_evidence::RewardFactSource<'_>,
    user_id: &str,
    parsed: &ParsedCondition,
) -> Result<ConditionProgress, GatewayError> {
    let Some(driver) = parsed.driver else {
        return Ok(ConditionProgress::unknown(1, Value::Null));
    };
    if let Some(error) = &parsed.error {
        tracing::warn!(driver = %parsed.driver_key, error = %error, "stored marketing task is invalid");
        return Ok(ConditionProgress::unknown(1, Value::Null));
    }
    driver
        .evaluate(source, user_id, &parsed.params)
        .await
        .map_err(driver_error)
}

struct TaskEval {
    rows: Vec<Value>,
    all_known: bool,
    blocked: bool,
    verification_required: bool,
    passed_count: i64,
}

async fn evaluate_tasks(
    source: &reward_evidence::RewardFactSource<'_>,
    user_id: &str,
    tasks: &[TaskRow],
) -> Result<TaskEval, GatewayError> {
    let mut rows = Vec::with_capacity(tasks.len());
    let mut all_known = true;
    let mut blocked = false;
    let mut verification_required = false;
    let mut passed_count = 0i64;
    for task in tasks {
        let parsed = if task.deleted_at.is_some() || task.is_enabled == 0 {
            ParsedCondition {
                driver: None,
                driver_key: task.task_kind.clone(),
                params: serde_json::from_str(&task.params).unwrap_or(Value::Null),
                error: Some("task is disabled".into()),
            }
        } else {
            let params = serde_json::from_str(&task.params).unwrap_or(Value::Null);
            match condition_driver(&task.task_kind) {
                Some(d) => match d.parse(&params) {
                    Ok(params) => ParsedCondition {
                        driver: Some(d),
                        driver_key: task.task_kind.clone(),
                        params,
                        error: None,
                    },
                    Err(e) => ParsedCondition {
                        driver: Some(d),
                        driver_key: task.task_kind.clone(),
                        params,
                        error: Some(e),
                    },
                },
                None => ParsedCondition {
                    driver: None,
                    driver_key: task.task_kind.clone(),
                    params,
                    error: Some("unknown task driver".into()),
                },
            }
        };
        let progress = evaluate_condition(source, user_id, &parsed).await?;
        if !progress.known {
            all_known = false;
        }
        let needs_binding = parsed.driver.and_then(|d| d.ui_action()) == Some("binding_token");
        let deferred = !progress.known && parsed.error.is_none() && needs_binding;
        let task_blocked = if progress.known {
            !progress.passed()
        } else {
            !deferred
        };
        if task_blocked {
            blocked = true;
        }
        if deferred {
            verification_required = true;
        }
        if progress.passed() {
            passed_count += 1;
        }
        rows.push(json!({
            "id": task.id,
            "code": task.code,
            "title": task.title,
            "description": task.description,
            "kind": task.task_kind,
            "params": parsed.params,
            "action": parsed.driver.and_then(|d| d.ui_action()),
            "progress": {
                "current": progress.current,
                "target": progress.target,
                "known": progress.known,
            },
            "passed": progress.passed(),
            "blocked": task_blocked,
            "verification_required": deferred,
            "error": parsed.error,
        }));
    }
    Ok(TaskEval {
        rows,
        all_known,
        blocked,
        verification_required,
        passed_count,
    })
}

fn failed_task_json(
    task: &TaskRow,
    params: &Value,
    current: i64,
    target: i64,
    known: bool,
) -> Value {
    json!({
        "id": task.id,
        "code": task.code,
        "title": task.title,
        "kind": task.task_kind,
        "params": params,
        "progress": { "current": current, "target": target, "known": known },
        "known": known,
    })
}

fn failed_tasks_response(error: GatewayError, failed_tasks: Vec<Value>) -> Response {
    let mut body = error.error.to_envelope_value();
    body["failed_tasks"] = Value::Array(failed_tasks);
    (error.status, Json(body)).into_response()
}

const BUSINESS_TZ_OFFSET_MINUTES: i64 = 480;

fn reward_day_window(now: i64) -> (i64, i64) {
    hermes_router_reward::business_day_window(now, BUSINESS_TZ_OFFSET_MINUTES)
}

fn reward_next_reset_at(now: i64) -> i64 {
    hermes_router_reward::next_reset_at(now, BUSINESS_TZ_OFFSET_MINUTES)
}

fn claim_period(limit: Option<i64>) -> &'static str {
    if limit.filter(|n| *n > 0).is_some() {
        "daily"
    } else {
        "once"
    }
}

async fn model_names_tx(
    conn: &mut sqlx::SqliteConnection,
    ids: &[i64],
) -> Result<HashMap<i64, String>, GatewayError> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let mut sql = String::from("SELECT id, name FROM virtual_models WHERE id IN (");
    for n in 0..ids.len() {
        if n > 0 {
            sql.push(',');
        }
        sql.push('?');
    }
    sql.push(')');
    let mut q = sqlx::query(&sql);
    for id in ids {
        q = q.bind(id);
    }
    let rows = q.fetch_all(&mut *conn).await.map_err(|error| {
        tracing::error!(error = %error, "model name query failed");
        GatewayError::server()
    })?;
    use sqlx::Row;
    let mut out = HashMap::new();
    for row in rows {
        out.insert(row.get::<i64, _>("id"), row.get::<String, _>("name"));
    }
    Ok(out)
}

// ─── Serializers ─────────────────────────────────────────────────────────────

fn gift_json(gift: &GiftRow, model_ids: Option<&[i64]>, names: &HashMap<i64, String>) -> Value {
    json!({
        "id": gift.id,
        "code": gift.code,
        "kind": gift.kind,
        "title": gift.title,
        "description": gift.description,
        "amount_micros": gift.amount_micros,
        "tokens": gift.tokens,
        "plan_code": gift.plan_code,
        "valid_days": gift.valid_days,
        "is_enabled": gift.is_enabled != 0,
        "models": model_ids.map(|ids| ids.iter().map(|id| json!({
            "id": id,
            "name": names.get(id).cloned().unwrap_or_default(),
        })).collect::<Vec<_>>()).unwrap_or_default(),
        "created_at": TimeStamp(gift.created_at),
        "updated_at": TimeStamp(gift.updated_at),
    })
}

fn task_json(task: &TaskRow) -> Value {
    json!({
        "id": task.id,
        "code": task.code,
        "kind": task.task_kind,
        "params": serde_json::from_str::<Value>(&task.params).unwrap_or(Value::Null),
        "title": task.title,
        "description": task.description,
        "is_enabled": task.is_enabled != 0,
        "created_at": TimeStamp(task.created_at),
        "updated_at": TimeStamp(task.updated_at),
    })
}

fn activity_json(activity: &ActivityRow, task_ids: &[i64], gift_ids: &[i64]) -> Value {
    json!({
        "id": activity.id,
        "code": activity.code,
        "title": activity.title,
        "description": activity.description,
        "gift_id": gift_ids.first().copied(),
        "gift_ids": gift_ids,
        "task_ids": task_ids,
        "starts_at": activity.starts_at.map(TimeStamp),
        "ends_at": activity.ends_at.map(TimeStamp),
        "daily_limit": activity.daily_limit,
        "per_user_limit": activity.per_user_limit,
        "total_limit": activity.total_limit,
        "popup": activity.popup != 0,
        "is_enabled": activity.is_enabled != 0,
        "created_at": TimeStamp(activity.created_at),
        "updated_at": TimeStamp(activity.updated_at),
    })
}

fn card_json_basic(card: &hermes_router_reward::QuotaCardRow) -> Value {
    json!({
        "id": card.id,
        "card_uid": card.card_uid,
        "title": card.title,
        "tokens_total": card.tokens_total,
        "tokens_used": card.tokens_used,
        "tokens_remaining": (card.tokens_total - card.tokens_used).max(0),
        "valid_from": TimeStamp(card.valid_from),
        "expires_at": card.expires_at.map(TimeStamp),
        "status": card.status(hermes_core_primitives::time::now_epoch()),
    })
}

fn card_json(
    card: &hermes_router_reward::QuotaCardRow,
    models: Option<&Vec<(i64, String)>>,
    now: i64,
) -> Value {
    let mut v = card_json_basic(card);
    v["user_id"] = json!(card.user_id);
    v["gift_id"] = json!(card.gift_id);
    v["status"] = json!(card.status(now));
    v["models"] = json!(models
        .map(|ms| ms
            .iter()
            .map(|(id, name)| json!({ "id": id, "name": name }))
            .collect::<Vec<_>>())
        .unwrap_or_default());
    v
}

// ─── User: activities ────────────────────────────────────────────────────────

async fn list_activities(
    State(app): State<BusinessState>,
    auth: AuthContext,
) -> Result<Json<Value>, GatewayError> {
    let now = hermes_core_primitives::time::now_epoch();
    let activities = hermes_router_reward::list_activities_user(&app.pool, now)
        .await
        .promotion()?;
    let (day_start, day_end) = reward_day_window(now);
    let claimed_ids: HashSet<i64> =
        hermes_router_reward::claimed_activity_ids(&app.pool, &auth.user_id)
            .await
            .promotion()?
            .into_iter()
            .collect();
    let facts = reward_evidence::load_facts(&app.pool, &auth.user_id, now).await?;
    let secret = app.master_secret.read().clone();
    let source = reward_evidence::RewardFactSource {
        pool: &app.pool,
        http: &app.http,
        oauth: &app.oauth,
        user_id: &auth.user_id,
        master_secret: &secret,
        claim_mode: false,
        facts,
    };
    let all_gifts = hermes_router_reward::all_activity_gifts(&app.pool)
        .await
        .promotion()?;
    let mut gift_ids: Vec<i64> = all_gifts.values().flatten().copied().collect();
    gift_ids.sort_unstable();
    gift_ids.dedup();
    let mut gifts: HashMap<i64, GiftRow> = HashMap::new();
    let mut gift_models_map: HashMap<i64, Vec<i64>> = HashMap::new();
    let mut model_ids = Vec::new();
    for id in &gift_ids {
        if let Some(gift) = hermes_router_reward::get_gift(&app.pool, *id)
            .await
            .promotion()?
        {
            // MIGRATION_LEDGER_V1:显式传播(旧 if let Ok 吞错使缺表时
            // 时报时不报,掩盖结构漂移)。
            let ids = hermes_router_reward::gift_models(&app.pool, *id)
                .await
                .promotion()?;
            model_ids.extend(ids.iter().copied());
            gift_models_map.insert(*id, ids);
            gifts.insert(*id, gift);
        }
    }
    model_ids.sort_unstable();
    model_ids.dedup();
    let names = reward_evidence::model_names(&app.pool, &model_ids).await?;

    let mut data = Vec::with_capacity(activities.len());
    for activity in &activities {
        let task_ids = hermes_router_reward::activity_task_ids(&app.pool, activity.id)
            .await
            .promotion()?;
        let mut tasks = Vec::with_capacity(task_ids.len());
        for id in &task_ids {
            if let Some(task) = hermes_router_reward::get_task(&app.pool, *id)
                .await
                .promotion()?
            {
                tasks.push(task);
            }
        }
        let eval = evaluate_tasks(&source, &auth.user_id, &tasks).await?;
        let per_user =
            hermes_router_reward::user_activity_claim_counts(&app.pool, &auth.user_id, activity.id)
                .await
                .promotion()?;
        let today = hermes_router_reward::user_daily_claim_count(
            &app.pool,
            &auth.user_id,
            activity.id,
            day_start,
            day_end,
        )
        .await
        .promotion()?;
        let total_claimed = hermes_router_reward::count_claims_of_activity(&app.pool, activity.id)
            .await
            .promotion()?;
        let daily_limit = activity.daily_limit.filter(|n| *n > 0);
        let per_user_remaining = activity
            .per_user_limit
            .map(|limit| (limit - per_user).max(0));
        let total_remaining = activity
            .total_limit
            .map(|limit| (limit - total_claimed).max(0));
        let daily_remaining = daily_limit.map(|limit| (limit - today).max(0));
        let claimed = claimed_ids.contains(&activity.id)
            && (per_user_remaining.is_some_and(|r| r == 0)
                || total_remaining.is_some_and(|r| r == 0)
                || (daily_limit.is_some() && daily_remaining.is_some_and(|r| r == 0)));
        let empty: Vec<i64> = Vec::new();
        let linked_ids = all_gifts.get(&activity.id).unwrap_or(&empty);
        let linked: Vec<&GiftRow> = linked_ids.iter().filter_map(|id| gifts.get(id)).collect();
        let gifts_enabled = !linked.is_empty()
            && linked.len() == linked_ids.len()
            && linked
                .iter()
                .all(|g| g.is_enabled != 0 && g.deleted_at.is_none() && g.kind != "subscription");
        data.push(json!({
            "id": activity.id,
            "code": activity.code,
            "title": activity.title,
            "description": activity.description,
            "gift_id": linked.first().map(|g| g.id),
            "gift_ids": linked_ids,
            "gift": linked.first().map(|g| gift_json(
                g,
                gift_models_map.get(&g.id).map(|v| v.as_slice()),
                &names,
            )),
            "gifts": linked.iter().map(|g| gift_json(
                g,
                gift_models_map.get(&g.id).map(|v| v.as_slice()),
                &names,
            )).collect::<Vec<_>>(),
            "gift_models": linked
                .first()
                .and_then(|g| gift_models_map.get(&g.id))
                .cloned(),
            "starts_at": activity.starts_at.map(TimeStamp),
            "ends_at": activity.ends_at.map(TimeStamp),
            "popup": activity.popup != 0,
            "claimed": claimed,
            "claimable": !claimed && !eval.blocked && gifts_enabled,
            "verification_required": eval.verification_required,
            "daily_limit": daily_limit,
            "claimed_today": today,
            "daily_remaining": daily_remaining,
            "per_user_limit": activity.per_user_limit,
            "per_user_claimed": per_user,
            "per_user_remaining": per_user_remaining,
            "total_limit": activity.total_limit,
            "claimed_total": total_claimed,
            "total_remaining": total_remaining,
            "claim_period": claim_period(daily_limit),
            "next_reset_at": TimeStamp(reward_next_reset_at(now)),
            "tasks": eval.rows,
            "progress": {
                "current": eval.passed_count,
                "target": tasks.len() as i64,
                "known": eval.all_known,
            },
        }));
    }
    Ok(Json(json!({
        "object": "list",
        "data": data,
        "total": data.len(),
    })))
}

async fn claim_activity(
    State(app): State<BusinessState>,
    auth: AuthContext,
    Path(activity_id): Path<i64>,
) -> Result<Response, GatewayError> {
    let now = hermes_core_primitives::time::now_epoch();
    let activity = hermes_router_reward::get_activity(&app.pool, activity_id)
        .await
        .promotion()?
        .ok_or_else(activity_not_found)?;
    if activity.is_enabled == 0 || activity.deleted_at.is_some() {
        return Err(activity_disabled());
    }
    in_window(activity.starts_at, activity.ends_at, now)?;
    let gift_ids = hermes_router_reward::activity_gift_ids(&app.pool, activity.id)
        .await
        .promotion()?;
    if gift_ids.is_empty() {
        return Err(gift_not_found());
    }
    let mut gifts = Vec::with_capacity(gift_ids.len());
    for id in &gift_ids {
        let gift = hermes_router_reward::get_gift(&app.pool, *id)
            .await
            .promotion()?
            .ok_or_else(gift_not_found)?;
        if gift.is_enabled == 0 || gift.deleted_at.is_some() {
            return Err(gift_disabled());
        }
        if gift.kind == "subscription" {
            return Err(gift_unsupported());
        }
        gifts.push(gift);
    }
    let task_ids = hermes_router_reward::activity_task_ids(&app.pool, activity.id)
        .await
        .promotion()?;
    let mut tasks = Vec::with_capacity(task_ids.len());
    for id in &task_ids {
        if let Some(task) = hermes_router_reward::get_task(&app.pool, *id)
            .await
            .promotion()?
        {
            tasks.push(task);
        }
    }
    // 先查限额再核验任务证据:已领完/超限时返回额度错误,不再打 GitHub
    // (旧顺序会把「已领取」伪装成「授权失效」,诱使用户反复重授权)。
    let (day_start, day_end) = reward_day_window(now);
    let refused = hermes_router_reward::claim_limits_exhausted(
        &app.pool,
        &auth.user_id,
        &activity,
        day_start,
        day_end,
    )
    .await
    .map_err(|e| {
        tracing::error!(error = %e, activity_id = activity.id, "claim limit preflight failed");
        GatewayError::server()
    })?;
    if let Some(refused) = refused {
        return Err(reward_write_error(refused));
    }
    let facts = reward_evidence::load_facts(&app.pool, &auth.user_id, now).await?;
    let secret = app.master_secret.read().clone();
    let source = reward_evidence::RewardFactSource {
        pool: &app.pool,
        http: &app.http,
        oauth: &app.oauth,
        user_id: &auth.user_id,
        master_secret: &secret,
        claim_mode: true,
        facts,
    };
    let mut evidence = Vec::with_capacity(tasks.len());
    let mut failures = Vec::new();
    for task in &tasks {
        let params = serde_json::from_str(&task.params).unwrap_or(Value::Null);
        if task.deleted_at.is_some() || task.is_enabled == 0 {
            failures.push(failed_task_json(task, &params, 0, 1, false));
            continue;
        }
        let Some(driver) = condition_driver(&task.task_kind) else {
            return Err(invalid_config(&format!(
                "unknown task driver '{}'",
                task.task_kind
            )));
        };
        let params = driver
            .parse(&params)
            .map_err(|e| invalid_config_param("task_ids", &e))?;
        let progress = driver
            .evaluate(&source, &auth.user_id, &params)
            .await
            .map_err(driver_error)?;
        if !progress.passed() {
            failures.push(failed_task_json(
                task,
                &params,
                progress.current,
                progress.target,
                progress.known,
            ));
        }
        evidence.push(json!({
            "task": task.task_kind,
            "params": params,
            "progress": {
                "current": progress.current,
                "target": progress.target,
                "known": progress.known,
            },
        }));
    }
    if !failures.is_empty() {
        return Ok(failed_tasks_response(
            task_not_met("task requirements not met"),
            failures,
        ));
    }
    let mut token_models: HashMap<i64, Vec<(i64, String)>> = HashMap::new();
    for gift in &gifts {
        if gift.kind != "tokens" {
            continue;
        }
        let ids = hermes_router_reward::gift_models(&app.pool, gift.id)
            .await
            .promotion()?;
        if ids.is_empty() {
            return Err(invalid_config("token gift has no model"));
        }
        let names = reward_evidence::model_names(&app.pool, &ids).await?;
        if names.len() != ids.len() {
            return Err(invalid_model());
        }
        token_models.insert(
            gift.id,
            ids.into_iter()
                .map(|id| (id, names.get(&id).cloned().unwrap_or_default()))
                .collect(),
        );
    }
    let (day_start, day_end) = reward_day_window(now);
    let mut tx = app.pool.begin_with("BEGIN IMMEDIATE").await?;
    let out = hermes_router_reward::claim_activity_tx(
        &mut tx,
        &auth.user_id,
        &activity,
        &gifts,
        &json!({ "tasks": evidence }),
        day_start,
        day_end,
        now,
    )
    .await
    .map_err(reward_write_error)?;
    let mut cards = Vec::new();
    let mut deliveries = Vec::with_capacity(out.issues.len());
    let mut balance_micros: Option<i64> = None;
    for issue in &out.issues {
        let gift = &issue.gift;
        let mut delivery_cards = Vec::new();
        let mut delivery_balance = None;
        match gift.kind.as_str() {
            "balance" => {
                let amount = gift
                    .amount_micros
                    .ok_or_else(|| invalid_config("balance gift has no amount"))?;
                let reference = hermes_router_commerce::wallet::grant_gift_tx(
                    &mut tx,
                    &auth.user_id,
                    amount,
                    "PLATFORM_EQUITY",
                    issue.issue_id,
                    &format!("gift:{}", gift.code),
                    TimeStamp(now),
                )
                .await
                .map_err(|error| {
                    tracing::error!(error = %error, "balance gift credit failed");
                    GatewayError::server()
                })?;
                if let Some(reference) = reference {
                    hermes_router_reward::mark_issue_issued_tx(
                        &mut tx,
                        issue.issue_id,
                        &reference,
                        now,
                    )
                    .await
                    .map_err(reward_write_error)?;
                }
                balance_micros = Some(
                    balance_micros
                        .unwrap_or(0)
                        .checked_add(amount)
                        .ok_or_else(|| invalid_config("balance total overflow"))?,
                );
                delivery_balance = Some(amount);
            }
            "tokens" => {
                let models = token_models
                    .get(&gift.id)
                    .ok_or_else(|| invalid_config("token gift has no model"))?;
                let card = hermes_router_reward::issue_token_card_tx(
                    &mut tx,
                    &auth.user_id,
                    gift,
                    Some(out.claim_id),
                    issue.issue_id,
                    models,
                    now,
                )
                .await
                .map_err(reward_write_error)?;
                delivery_cards.push(card_json(&card, Some(models), now));
                cards.push(card_json(&card, Some(models), now));
            }
            _ => return Err(gift_unsupported()),
        }
        deliveries.push(json!({
            "gift": gift_json(gift, None, &HashMap::new()),
            "cards": delivery_cards,
            "balance_micros": delivery_balance,
        }));
    }
    tx.commit().await?;
    if balance_micros.is_some_and(|amount| amount > 0) {
        hermes_router_db::changes::wallet(&app.pool, &auth.user_id);
    }
    Ok(Json(json!({
        "claim": {
            "claim_uid": out.claim_uid,
            "activity_id": activity.id,
            "claimed_at": TimeStamp(now),
        },
        "gift": gifts.first().map(|g| gift_json(g, None, &HashMap::new())),
        "gifts": gifts.iter().map(|g| gift_json(g, None, &HashMap::new())).collect::<Vec<_>>(),
        "deliveries": deliveries,
        "cards": cards,
        "balance_micros": balance_micros,
    }))
    .into_response())
}

// ─── User: codes ─────────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
struct RedeemCodeBody {
    code: String,
}

async fn redeem_code(
    State(app): State<BusinessState>,
    auth: AuthContext,
    headers: HeaderMap,
    _ip: crate::client_ip::ClientIp,
    Json(body): Json<RedeemCodeBody>,
) -> Result<Response, GatewayError> {
    let normalized = hermes_core_primitives::crockford::normalize(&body.code);
    if normalized.len() != 20 {
        return Err(code_invalid());
    }
    let hash = hermes_router_platform::crypto::sha256_hex(normalized.as_bytes());
    let now = hermes_core_primitives::time::now_epoch();
    // Financial write: an Idempotency-Key replay returns the first response and
    // must not consume the code twice.
    let key = crate::db::idempotency::IdempotencyKey::from_parts(
        headers.get("idempotency-key").and_then(|v| v.to_str().ok()),
        "POST",
        "rewards/codes/redeem",
        &json!({ "code": normalized }).to_string(),
    )
    .map_err(|code| {
        GatewayError::bad_request("idempotency key must be at most 200 chars").with_code(code)
    })?;
    let mut tx = app.pool.begin_with("BEGIN IMMEDIATE").await?;
    if let Some(guard) = &key {
        match crate::db::idempotency::begin(
            &mut tx,
            &auth.user_id,
            crate::db::idempotency::SCOPE_REDEEM,
            guard.key(),
            guard.request_fingerprint(),
            TimeStamp(now),
        )
        .await?
        {
            crate::db::idempotency::BeginOutcome::Replay { status, body } => {
                tx.commit().await?;
                return Ok(crate::utils::idempotency_replayed(status, body));
            }
            crate::db::idempotency::BeginOutcome::Conflict => {
                return Err(GatewayError::conflict(
                    "this Idempotency-Key was already used with a different request",
                )
                .with_code("idempotency_key_conflict"));
            }
            crate::db::idempotency::BeginOutcome::Fresh => {}
        }
    }
    let out = hermes_router_reward::redeem_code_tx(&mut tx, &auth.user_id, &hash, now)
        .await
        .map_err(|error| match error {
            hermes_router_reward::RewardError::NotFound => code_invalid(),
            other => reward_write_error(other),
        })?;
    let mut cards = Vec::new();
    let mut deliveries = Vec::with_capacity(out.issues.len());
    let mut balance_micros: Option<i64> = None;
    for issue in &out.issues {
        let gift = &issue.gift;
        let mut delivery_cards = Vec::new();
        let mut delivery_balance = None;
        match gift.kind.as_str() {
            "balance" => {
                let amount = gift
                    .amount_micros
                    .ok_or_else(|| invalid_config("balance gift has no amount"))?;
                let reference = hermes_router_commerce::wallet::grant_gift_tx(
                    &mut tx,
                    &auth.user_id,
                    amount,
                    "PLATFORM_REDEEM_ESCROW",
                    issue.issue_id,
                    &format!("gift:{}", gift.code),
                    TimeStamp(now),
                )
                .await
                .map_err(|error| {
                    tracing::error!(error = %error, "gift code credit failed");
                    GatewayError::server()
                })?;
                if let Some(reference) = reference {
                    hermes_router_reward::mark_issue_issued_tx(
                        &mut tx,
                        issue.issue_id,
                        &reference,
                        now,
                    )
                    .await
                    .map_err(reward_write_error)?;
                }
                balance_micros = Some(
                    balance_micros
                        .unwrap_or(0)
                        .checked_add(amount)
                        .ok_or_else(|| invalid_config("balance total overflow"))?,
                );
                delivery_balance = Some(amount);
            }
            "tokens" => {
                let ids = hermes_router_reward::gift_models_tx(&mut tx, gift.id)
                    .await
                    .map_err(reward_write_error)?;
                if ids.is_empty() {
                    return Err(invalid_config("token gift has no model"));
                }
                let names = model_names_tx(&mut tx, &ids).await?;
                if names.len() != ids.len() {
                    return Err(invalid_model());
                }
                let models: Vec<(i64, String)> = ids
                    .into_iter()
                    .map(|id| (id, names.get(&id).cloned().unwrap_or_default()))
                    .collect();
                let card = hermes_router_reward::issue_token_card_tx(
                    &mut tx,
                    &auth.user_id,
                    gift,
                    None,
                    issue.issue_id,
                    &models,
                    now,
                )
                .await
                .map_err(reward_write_error)?;
                delivery_cards.push(card_json(&card, Some(&models), now));
                cards.push(card_json(&card, Some(&models), now));
            }
            _ => return Err(gift_unsupported()),
        }
        deliveries.push(json!({
            "gift": gift_json(gift, None, &HashMap::new()),
            "cards": delivery_cards,
            "balance_micros": delivery_balance,
        }));
    }
    let snapshot = json!({
        "gift": out.issues.first().map(|issue| gift_json(&issue.gift, None, &HashMap::new())),
        "gifts": out.issues.iter().map(|issue| gift_json(&issue.gift, None, &HashMap::new())).collect::<Vec<_>>(),
        "deliveries": deliveries,
        "cards": cards,
        "balance_micros": balance_micros,
    });
    if let Some(guard) = &key {
        crate::db::idempotency::complete(
            &mut tx,
            &auth.user_id,
            crate::db::idempotency::SCOPE_REDEEM,
            guard.key(),
            200,
            &snapshot,
        )
        .await?;
    }
    tx.commit().await?;
    if balance_micros.is_some_and(|amount| amount > 0) {
        hermes_router_db::changes::wallet(&app.pool, &auth.user_id);
    }
    Ok(Json(snapshot).into_response())
}

async fn list_issues(
    State(app): State<BusinessState>,
    auth: AuthContext,
    Query(q): Query<crate::api::params::ListPageQuery>,
) -> Result<Json<Value>, GatewayError> {
    let (limit, offset, page, page_size) =
        crate::api::params::page_window(&app.gateway_settings.load(), &q);
    let (rows, total) =
        hermes_router_reward::list_issues_user(&app.pool, &auth.user_id, limit, offset)
            .await
            .promotion()?;
    // User-facing gift identity: a numeric primary key is an internal detail.
    let mut gifts: HashMap<i64, (String, String)> = HashMap::new();
    for id in rows.iter().map(|row| row.gift_id).collect::<HashSet<_>>() {
        if let Some(gift) = hermes_router_reward::get_gift(&app.pool, id)
            .await
            .promotion()?
        {
            gifts.insert(id, (gift.title, gift.code));
        }
    }
    Ok(Json(json!({
        "object": "list",
        "data": rows.iter().map(|row| {
            let (gift_title, gift_code) = gifts.get(&row.gift_id).cloned().unwrap_or_default();
            json!({
            "id": row.id,
            "gift_id": row.gift_id,
            "gift_title": gift_title,
            "gift_code": gift_code,
            "source": if row.activity_claim_id.is_some() { "activity" } else { "code" },
            "status": row.status,
            "issued_ref": row.issued_ref,
            "created_at": TimeStamp(row.created_at),
            "issued_at": row.issued_at.map(TimeStamp),
            })
        }).collect::<Vec<_>>(),
        "total": total,
        "page": page,
        "page_size": page_size,
    })))
}

// ─── User: cards / binding token ─────────────────────────────────────────────

async fn list_cards(
    State(app): State<BusinessState>,
    auth: AuthContext,
    Query(q): Query<crate::api::params::ListPageQuery>,
) -> Result<Json<Value>, GatewayError> {
    let (limit, offset, page, page_size) =
        crate::api::params::page_window(&app.gateway_settings.load(), &q);
    let (rows, total) =
        hermes_router_reward::list_cards_user(&app.pool, &auth.user_id, limit, offset)
            .await
            .promotion()?;
    let ids: Vec<i64> = rows.iter().map(|c| c.id).collect();
    let models = hermes_router_reward::card_models(&app.pool, &ids)
        .await
        .promotion()?;
    let now = hermes_core_primitives::time::now_epoch();
    Ok(Json(json!({
        "object": "list",
        "data": rows.iter().map(|c| card_json(c, models.get(&c.id), now)).collect::<Vec<_>>(),
        "total": total,
        "page": page,
        "page_size": page_size,
    })))
}

async fn get_card(
    State(app): State<BusinessState>,
    auth: AuthContext,
    Path(card_id): Path<i64>,
) -> Result<Json<Value>, GatewayError> {
    let card = hermes_router_reward::get_card_user(&app.pool, &auth.user_id, card_id)
        .await
        .promotion()?
        .ok_or_else(card_not_found)?;
    let models = hermes_router_reward::card_models(&app.pool, &[card.id])
        .await
        .promotion()?;
    let (usage, usage_total) = hermes_router_reward::card_usage_paged(&app.pool, card.id, 50, 0)
        .await
        .promotion()?;
    let now = hermes_core_primitives::time::now_epoch();
    Ok(Json(json!({
        "card": card_json(&card, models.get(&card.id), now),
        "usage": usage.iter().map(|u| json!({
            "request_id": u.request_id,
            "virtual_model_id": u.virtual_model_id,
            "tokens": u.tokens,
            "covered_micros": u.covered_micros,
            "created_at": TimeStamp(u.created_at),
        })).collect::<Vec<_>>(),
        "usage_total": usage_total,
    })))
}

async fn reveal_binding_token(
    State(app): State<BusinessState>,
    auth: AuthContext,
    ip: crate::client_ip::ClientIp,
) -> Result<Response, GatewayError> {
    let secret = app.master_secret.read().clone();
    let token = hermes_router_oauth::binding_token::load(
        &app.pool,
        &auth.user_id,
        crate::repo_stats::BINDING_PROVIDER,
        &secret,
    )
    .await
    .map_err(|e| {
        tracing::error!(error = %e, user_id = %auth.user_id, "binding token reveal failed");
        match e {
            hermes_router_oauth::binding_token::BindingTokenError::Crypto(_) => token_unreadable(),
            _ => GatewayError::server(),
        }
    })?
    .ok_or_else(token_missing)?;
    if let Err(e) = hermes_router_account::admin_events::record(
        &app.pool,
        &auth.user_id,
        "POST",
        "/rewards/binding-token/reveal",
        &ip.0,
    )
    .await
    {
        tracing::error!(error = %e, user_id = %auth.user_id, "binding token reveal audit failed");
    }
    Ok((
        [(CACHE_CONTROL, HeaderValue::from_static("no-store"))],
        Json(json!({
            "provider": crate::repo_stats::BINDING_PROVIDER,
            "token": token.access_token,
            "provider_account_id": token.provider_account_id,
            "expires_at": token.expires_at,
            "scope": token.scope,
            "refreshable": token.refresh_token.is_some(),
        })),
    )
        .into_response())
}

// ─── Admin: gifts ────────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
struct GiftBody {
    kind: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    amount_micros: Option<i64>,
    #[serde(default)]
    tokens: Option<i64>,
    #[serde(default)]
    plan_code: Option<String>,
    #[serde(default)]
    valid_days: i64,
    #[serde(default = "default_true")]
    is_enabled: bool,
    #[serde(default)]
    model_ids: Vec<i64>,
}

fn default_true() -> bool {
    true
}

async fn validate_models(app: &BusinessState, ids: &[i64]) -> Result<(), GatewayError> {
    if ids.is_empty() {
        return Ok(());
    }
    let names = reward_evidence::model_names(&app.pool, ids).await?;
    if names.len() != ids.len() {
        return Err(invalid_model());
    }
    Ok(())
}

fn gift_fields(body: &GiftBody) -> Result<(), GatewayError> {
    match body.kind.as_str() {
        "balance" => {
            if body.amount_micros.is_none_or(|v| v <= 0)
                || body.tokens.is_some()
                || body.plan_code.is_some()
            {
                return Err(invalid_config(
                    "balance gift requires amount_micros > 0 and no tokens/plan_code",
                ));
            }
        }
        "tokens" => {
            if body.tokens.is_none_or(|v| v <= 0)
                || body.amount_micros.is_some()
                || body.plan_code.is_some()
                || body.model_ids.is_empty()
            {
                return Err(invalid_config(
                    "token gift requires tokens > 0, at least one model and no amount/plan_code",
                ));
            }
        }
        "subscription" => return Err(gift_unsupported()),
        _ => return Err(invalid_config("kind must be balance|tokens|subscription")),
    }
    if body.valid_days < 0 {
        return Err(invalid_config("valid_days must be >= 0"));
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
struct MarketingKindQuery {
    #[serde(default)]
    page: Option<i64>,
    #[serde(default)]
    page_size: Option<i64>,
    #[serde(default)]
    q: Option<String>,
    #[serde(default)]
    kind: Option<String>,
}

impl MarketingKindQuery {
    fn base(&self) -> crate::api::params::ListPageQuery {
        crate::api::params::ListPageQuery {
            page: self.page,
            page_size: self.page_size,
            channel_id: None,
            q: self.q.clone(),
            vendor: None,
        }
    }
}

async fn admin_list_gifts(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Query(q): Query<MarketingKindQuery>,
) -> Result<Json<Value>, GatewayError> {
    let base = q.base();
    let (limit, offset, page, page_size) =
        crate::api::params::page_window(&app.gateway_settings.load(), &base);
    let (rows, total) = hermes_router_reward::list_gifts_admin(
        &app.pool,
        base.q.as_deref(),
        q.kind.as_deref(),
        limit,
        offset,
    )
    .await
    .promotion()?;
    let all_models = hermes_router_reward::all_gift_models(&app.pool)
        .await
        .promotion()?;
    let mut ids: Vec<i64> = all_models.values().flatten().copied().collect();
    ids.sort_unstable();
    ids.dedup();
    let names = reward_evidence::model_names(&app.pool, &ids).await?;
    Ok(Json(json!({
        "object": "list",
        "data": rows.iter().map(|gift| gift_json(
            gift,
            all_models.get(&gift.id).map(|v| v.as_slice()),
            &names,
        )).collect::<Vec<_>>(),
        "total": total,
        "page": page,
        "page_size": page_size,
    })))
}

async fn admin_create_gift(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Json(body): Json<GiftBody>,
) -> Result<Json<Value>, GatewayError> {
    gift_fields(&body)?;
    validate_models(&app, &body.model_ids).await?;
    let now = hermes_core_primitives::time::now_epoch();
    let id = hermes_router_reward::create_gift(
        &app.pool,
        &GiftUpsert {
            code: &format!("gift_{}", uuid::Uuid::now_v7().simple()),
            kind: &body.kind,
            title: &body.title,
            description: &body.description,
            amount_micros: body.amount_micros,
            tokens: body.tokens,
            plan_code: body.plan_code.as_deref(),
            valid_days: body.valid_days,
            is_enabled: body.is_enabled,
            model_ids: &body.model_ids,
            now,
        },
    )
    .await
    .promotion()?;
    Ok(Json(json!({ "id": id })))
}

async fn admin_update_gift(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
    Json(body): Json<GiftBody>,
) -> Result<Json<Value>, GatewayError> {
    gift_fields(&body)?;
    validate_models(&app, &body.model_ids).await?;
    let now = hermes_core_primitives::time::now_epoch();
    let code = hermes_router_reward::get_gift(&app.pool, id)
        .await
        .promotion()?
        .ok_or_else(gift_not_found)?
        .code;
    hermes_router_reward::update_gift(
        &app.pool,
        id,
        &GiftUpsert {
            code: &code,
            kind: &body.kind,
            title: &body.title,
            description: &body.description,
            amount_micros: body.amount_micros,
            tokens: body.tokens,
            plan_code: body.plan_code.as_deref(),
            valid_days: body.valid_days,
            is_enabled: body.is_enabled,
            model_ids: &body.model_ids,
            now,
        },
    )
    .await
    .promotion()?;
    Ok(Json(json!({ "ok": true })))
}

async fn delete_gift_with_cleanup(
    app: &BusinessState,
    id: i64,
    now: i64,
) -> Result<(), GatewayError> {
    let mut tx = app.pool.begin_with("BEGIN IMMEDIATE").await?;
    let batches = hermes_router_reward::soft_delete_gift_tx(&mut tx, id, now)
        .await
        .promotion()?;
    for batch_id in batches {
        let outstanding = hermes_router_reward::code_batch_unredeemed_tx(&mut tx, batch_id)
            .await
            .promotion()?;
        if outstanding > 0 {
            hermes_router_commerce::redeem_escrow::release_escrow_tx(
                &mut tx,
                batch_id,
                outstanding,
                TimeStamp(now),
            )
            .await
            .map_err(|error| {
                tracing::error!(error = %error, batch_id, "gift code escrow release failed");
                GatewayError::server()
            })?;
        }
    }
    tx.commit().await?;
    Ok(())
}

async fn admin_delete_gift(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
) -> Result<Json<Value>, GatewayError> {
    delete_gift_with_cleanup(&app, id, hermes_core_primitives::time::now_epoch()).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn admin_batch_gifts(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Json(body): Json<BatchRequest>,
) -> Result<Json<Value>, GatewayError> {
    let (ids, op) = validate_batch(&body, app.gateway_settings.load().batch_limit)?;
    let ids = parse_numeric_ids(ids)?;
    if op != BatchOp::Delete {
        return Ok(batch_results!(&app.pool, ids, op, batch_one_gift));
    }
    let now = hermes_core_primitives::time::now_epoch();
    let mut results = Vec::with_capacity(ids.len());
    for id in ids {
        match delete_gift_with_cleanup(&app, id, now).await {
            Ok(()) => results.push(BatchItem {
                id: id.to_string(),
                ok: true,
                error: None,
            }),
            Err(error) => results.push(BatchItem {
                id: id.to_string(),
                ok: false,
                error: error
                    .error
                    .code
                    .clone()
                    .or_else(|| Some("delete_failed".into())),
            }),
        }
    }
    Ok(batch_response(results))
}

async fn batch_one_gift(pool: &SqlitePool, id: i64, op: BatchOp) -> Result<(), String> {
    let now = hermes_core_primitives::time::now_epoch();
    match op {
        BatchOp::Enable => hermes_router_reward::set_gift_enabled(pool, id, true, now).await,
        BatchOp::Disable => hermes_router_reward::set_gift_enabled(pool, id, false, now).await,
        BatchOp::Delete => return Err("gift delete requires cleanup path".into()),
    }
    .map_err(|e| e.to_string())
}

// ─── Admin: tasks ────────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
struct TaskBody {
    kind: String,
    #[serde(default)]
    params: Value,
    #[serde(default)]
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default = "default_true")]
    is_enabled: bool,
}

async fn admin_list_tasks(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Query(q): Query<MarketingKindQuery>,
) -> Result<Json<Value>, GatewayError> {
    let base = q.base();
    let (limit, offset, page, page_size) =
        crate::api::params::page_window(&app.gateway_settings.load(), &base);
    let (rows, total) = hermes_router_reward::list_tasks_admin(
        &app.pool,
        base.q.as_deref(),
        q.kind.as_deref(),
        limit,
        offset,
    )
    .await
    .promotion()?;
    Ok(Json(json!({
        "object": "list",
        "data": rows.iter().map(task_json).collect::<Vec<_>>(),
        "total": total,
        "page": page,
        "page_size": page_size,
    })))
}

async fn admin_create_task(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Json(body): Json<TaskBody>,
) -> Result<Json<Value>, GatewayError> {
    let (kind, params) = normalize_task(&app, &body.kind, &body.params).await?;
    let now = hermes_core_primitives::time::now_epoch();
    let id = hermes_router_reward::create_task(
        &app.pool,
        &TaskUpsert {
            code: &format!("task_{}", uuid::Uuid::now_v7().simple()),
            task_kind: kind,
            params: &params.to_string(),
            title: &body.title,
            description: &body.description,
            is_enabled: body.is_enabled,
            now,
        },
    )
    .await
    .promotion()?;
    Ok(Json(json!({ "id": id })))
}

async fn admin_update_task(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
    Json(body): Json<TaskBody>,
) -> Result<Json<Value>, GatewayError> {
    let (kind, params) = normalize_task(&app, &body.kind, &body.params).await?;
    let now = hermes_core_primitives::time::now_epoch();
    let code = hermes_router_reward::get_task(&app.pool, id)
        .await
        .promotion()?
        .ok_or_else(|| invalid_config("task not found"))?
        .code;
    hermes_router_reward::update_task(
        &app.pool,
        id,
        &TaskUpsert {
            code: &code,
            task_kind: kind,
            params: &params.to_string(),
            title: &body.title,
            description: &body.description,
            is_enabled: body.is_enabled,
            now,
        },
    )
    .await
    .promotion()?;
    Ok(Json(json!({ "ok": true })))
}

async fn delete_task_with_cleanup(
    app: &BusinessState,
    id: i64,
    now: i64,
) -> Result<(), GatewayError> {
    let mut tx = app.pool.begin_with("BEGIN IMMEDIATE").await?;
    hermes_router_reward::soft_delete_task_tx(&mut tx, id, now)
        .await
        .promotion()?;
    tx.commit().await?;
    Ok(())
}

async fn admin_delete_task(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
) -> Result<Json<Value>, GatewayError> {
    delete_task_with_cleanup(&app, id, hermes_core_primitives::time::now_epoch()).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn admin_batch_tasks(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Json(body): Json<BatchRequest>,
) -> Result<Json<Value>, GatewayError> {
    let (ids, op) = validate_batch(&body, app.gateway_settings.load().batch_limit)?;
    let ids = parse_numeric_ids(ids)?;
    if op != BatchOp::Delete {
        return Ok(batch_results!(&app.pool, ids, op, batch_one_task));
    }
    let now = hermes_core_primitives::time::now_epoch();
    let mut results = Vec::with_capacity(ids.len());
    for id in ids {
        match delete_task_with_cleanup(&app, id, now).await {
            Ok(()) => results.push(BatchItem {
                id: id.to_string(),
                ok: true,
                error: None,
            }),
            Err(error) => results.push(BatchItem {
                id: id.to_string(),
                ok: false,
                error: error
                    .error
                    .code
                    .clone()
                    .or_else(|| Some("delete_failed".into())),
            }),
        }
    }
    Ok(batch_response(results))
}

async fn batch_one_task(pool: &SqlitePool, id: i64, op: BatchOp) -> Result<(), String> {
    let now = hermes_core_primitives::time::now_epoch();
    match op {
        BatchOp::Enable => hermes_router_reward::set_task_enabled(pool, id, true, now).await,
        BatchOp::Disable => hermes_router_reward::set_task_enabled(pool, id, false, now).await,
        BatchOp::Delete => return Err("task delete requires cleanup path".into()),
    }
    .map_err(|e| e.to_string())
}

// ─── Admin: activities ───────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
struct ActivityBody {
    #[serde(default)]
    title: String,
    #[serde(default)]
    description: String,
    /// Many gifts per activity; `gift_id` remains accepted as a legacy alias.
    #[serde(default)]
    gift_ids: Vec<i64>,
    #[serde(default)]
    gift_id: Option<i64>,
    #[serde(default)]
    task_ids: Vec<i64>,
    #[serde(default)]
    starts_at: Option<i64>,
    #[serde(default)]
    ends_at: Option<i64>,
    #[serde(default)]
    daily_limit: Option<i64>,
    #[serde(default)]
    per_user_limit: Option<i64>,
    #[serde(default)]
    total_limit: Option<i64>,
    #[serde(default)]
    popup: bool,
    #[serde(default = "default_true")]
    is_enabled: bool,
}

/// Normalises `gift_ids`/`gift_id` and rejects conflicting or empty sets.
fn resolve_gift_ids(gift_ids: &[i64], gift_id: Option<i64>) -> Result<Vec<i64>, GatewayError> {
    if !gift_ids.is_empty() && gift_id.is_some_and(|id| gift_ids.len() != 1 || gift_ids[0] != id) {
        return Err(invalid_config(
            "gift_ids conflicts with the legacy gift_id field",
        ));
    }
    let mut out = if gift_ids.is_empty() {
        gift_id.into_iter().collect()
    } else {
        gift_ids.to_vec()
    };
    out.sort_unstable();
    out.dedup();
    if out.is_empty() {
        return Err(invalid_config_param(
            "gift_ids",
            "at least one gift is required",
        ));
    }
    Ok(out)
}

async fn validate_activity_body(
    app: &BusinessState,
    body: &ActivityBody,
    gift_ids: &[i64],
) -> Result<(), GatewayError> {
    if body.title.trim().is_empty() {
        return Err(invalid_config_param("title", "title is required"));
    }
    validate_window(body.starts_at, body.ends_at)?;
    validate_daily_limit(body.daily_limit)?;
    validate_limit(body.total_limit, "total_limit")?;
    validate_limit(body.per_user_limit, "per_user_limit")?;
    for id in gift_ids {
        let gift = hermes_router_reward::get_gift(&app.pool, *id)
            .await
            .promotion()?
            .ok_or_else(gift_not_found)?;
        if gift.deleted_at.is_some() || gift.is_enabled == 0 {
            return Err(gift_disabled());
        }
        if gift.kind == "subscription" {
            return Err(gift_unsupported());
        }
    }
    if body.task_ids.is_empty() {
        return Err(invalid_config_param(
            "task_ids",
            "activity needs at least one task",
        ));
    }
    for id in &body.task_ids {
        let task = hermes_router_reward::get_task(&app.pool, *id)
            .await
            .promotion()?
            .ok_or_else(|| invalid_config_param("task_ids", "task not found"))?;
        if task.deleted_at.is_some() || task.is_enabled == 0 {
            return Err(invalid_config_param("task_ids", "task is disabled"));
        }
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
struct MarketingActivityQuery {
    #[serde(default)]
    page: Option<i64>,
    #[serde(default)]
    page_size: Option<i64>,
    #[serde(default)]
    q: Option<String>,
    #[serde(default)]
    gift_id: Option<i64>,
}

impl MarketingActivityQuery {
    fn base(&self) -> crate::api::params::ListPageQuery {
        crate::api::params::ListPageQuery {
            page: self.page,
            page_size: self.page_size,
            channel_id: None,
            q: self.q.clone(),
            vendor: None,
        }
    }
}

async fn admin_list_activities(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Query(q): Query<MarketingActivityQuery>,
) -> Result<Json<Value>, GatewayError> {
    let base = q.base();
    let (limit, offset, page, page_size) =
        crate::api::params::page_window(&app.gateway_settings.load(), &base);
    let (rows, total) = hermes_router_reward::list_activities_admin(
        &app.pool,
        base.q.as_deref(),
        q.gift_id,
        limit,
        offset,
    )
    .await
    .promotion()?;
    let all_tasks = hermes_router_reward::all_activity_tasks(&app.pool)
        .await
        .promotion()?;
    let all_gifts = hermes_router_reward::all_activity_gifts(&app.pool)
        .await
        .promotion()?;
    let mut gift_ids: Vec<i64> = all_gifts.values().flatten().copied().collect();
    gift_ids.sort_unstable();
    gift_ids.dedup();
    let mut gift_map: HashMap<i64, GiftRow> = HashMap::new();
    for id in &gift_ids {
        if let Some(gift) = hermes_router_reward::get_gift(&app.pool, *id)
            .await
            .promotion()?
        {
            gift_map.insert(*id, gift);
        }
    }
    let mut data = Vec::with_capacity(rows.len());
    for activity in &rows {
        let empty: Vec<i64> = Vec::new();
        let linked = all_gifts.get(&activity.id).unwrap_or(&empty);
        let mut value = activity_json(
            activity,
            all_tasks
                .get(&activity.id)
                .map(|v| v.as_slice())
                .unwrap_or(&[]),
            linked,
        );
        value["claimed_delivery"] = json!(hermes_router_reward::count_claims_of_activity(
            &app.pool,
            activity.id
        )
        .await
        .promotion()?);
        value["gifts"] = json!(linked
            .iter()
            .filter_map(|id| gift_map.get(id))
            .map(|g| gift_json(g, None, &HashMap::new()))
            .collect::<Vec<_>>());
        value["gift"] = linked
            .first()
            .and_then(|id| gift_map.get(id))
            .map(|g| gift_json(g, None, &HashMap::new()))
            .unwrap_or(Value::Null);
        data.push(value);
    }
    Ok(Json(json!({
        "object": "list",
        "data": data,
        "total": total,
        "page": page,
        "page_size": page_size,
    })))
}

async fn admin_create_activity(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Json(body): Json<ActivityBody>,
) -> Result<Json<Value>, GatewayError> {
    let gift_ids = resolve_gift_ids(&body.gift_ids, body.gift_id)?;
    validate_activity_body(&app, &body, &gift_ids).await?;
    let now = hermes_core_primitives::time::now_epoch();
    let id = hermes_router_reward::create_activity(
        &app.pool,
        &ActivityUpsert {
            code: &format!("activity_{}", uuid::Uuid::now_v7().simple()),
            title: &body.title,
            description: &body.description,
            gift_ids: &gift_ids,
            task_ids: &body.task_ids,
            starts_at: body.starts_at,
            ends_at: body.ends_at,
            daily_limit: body.daily_limit,
            per_user_limit: body.per_user_limit,
            total_limit: body.total_limit,
            popup: body.popup,
            is_enabled: body.is_enabled,
            now,
        },
    )
    .await
    .promotion()?;
    Ok(Json(json!({ "id": id })))
}

async fn admin_update_activity(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
    Json(body): Json<ActivityBody>,
) -> Result<Json<Value>, GatewayError> {
    let gift_ids = resolve_gift_ids(&body.gift_ids, body.gift_id)?;
    validate_activity_body(&app, &body, &gift_ids).await?;
    let now = hermes_core_primitives::time::now_epoch();
    let code = hermes_router_reward::get_activity(&app.pool, id)
        .await
        .promotion()?
        .ok_or_else(activity_not_found)?
        .code;
    hermes_router_reward::update_activity(
        &app.pool,
        id,
        &ActivityUpsert {
            code: &code,
            title: &body.title,
            description: &body.description,
            gift_ids: &gift_ids,
            task_ids: &body.task_ids,
            starts_at: body.starts_at,
            ends_at: body.ends_at,
            daily_limit: body.daily_limit,
            per_user_limit: body.per_user_limit,
            total_limit: body.total_limit,
            popup: body.popup,
            is_enabled: body.is_enabled,
            now,
        },
    )
    .await
    .promotion()?;
    Ok(Json(json!({ "ok": true })))
}

async fn admin_delete_activity(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
) -> Result<Json<Value>, GatewayError> {
    hermes_router_reward::soft_delete_activity(
        &app.pool,
        id,
        hermes_core_primitives::time::now_epoch(),
    )
    .await
    .promotion()?;
    Ok(Json(json!({ "ok": true })))
}

async fn admin_batch_activities(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Json(body): Json<BatchRequest>,
) -> Result<Json<Value>, GatewayError> {
    let (ids, op) = validate_batch(&body, app.gateway_settings.load().batch_limit)?;
    let ids = parse_numeric_ids(ids)?;
    Ok(batch_results!(&app.pool, ids, op, batch_one_activity))
}

async fn batch_one_activity(pool: &SqlitePool, id: i64, op: BatchOp) -> Result<(), String> {
    let now = hermes_core_primitives::time::now_epoch();
    match op {
        BatchOp::Enable => hermes_router_reward::set_activity_enabled(pool, id, true, now).await,
        BatchOp::Disable => hermes_router_reward::set_activity_enabled(pool, id, false, now).await,
        BatchOp::Delete => hermes_router_reward::soft_delete_activity(pool, id, now).await,
    }
    .map_err(|e| e.to_string())
}

// ─── Admin: codes ────────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
struct CodeBatchBody {
    /// Many gifts per batch; `gift_id` remains accepted as a legacy alias.
    #[serde(default)]
    gift_ids: Vec<i64>,
    #[serde(default)]
    gift_id: Option<i64>,
    #[serde(default)]
    title: String,
    #[serde(default)]
    memo: String,
    quantity: i64,
    #[serde(default)]
    expires_at: Option<i64>,
}

fn seal_codes(master: &str, quantity: i64) -> Result<Vec<(String, SealedGiftCode)>, GatewayError> {
    let mut out = Vec::with_capacity(quantity as usize);
    for _ in 0..quantity {
        let code = hermes_core_primitives::crockford::generate(20);
        let hash = hermes_router_platform::crypto::sha256_hex(code.as_bytes());
        let cipher = hermes_router_platform::crypto::redeem_secret::encrypt(master, &hash, &code)
            .map_err(|_| GatewayError::server())?;
        let hint = hermes_router_commerce::redeem_code::code_hint(&code);
        out.push((
            code,
            SealedGiftCode {
                code_hash: hash,
                code_cipher: cipher,
                code_hint: hint,
            },
        ));
    }
    Ok(out)
}

async fn admin_create_code_batch(
    State(app): State<BusinessState>,
    admin: AdminContext,
    Json(body): Json<CodeBatchBody>,
) -> Result<Json<Value>, GatewayError> {
    if body.quantity <= 0 {
        return Err(invalid_config_param(
            "quantity",
            "quantity must be positive",
        ));
    }
    let limit = app.gateway_settings.load().batch_limit;
    if body.quantity > limit {
        return Err(invalid_config_param(
            "quantity",
            "quantity exceeds batch limit",
        ));
    }
    let gift_ids = resolve_gift_ids(&body.gift_ids, body.gift_id)?;
    let mut gifts = Vec::with_capacity(gift_ids.len());
    for id in &gift_ids {
        let gift = hermes_router_reward::get_gift(&app.pool, *id)
            .await
            .promotion()?
            .ok_or_else(gift_not_found)?;
        if gift.deleted_at.is_some() || gift.is_enabled == 0 {
            return Err(gift_disabled());
        }
        if gift.kind == "subscription" {
            return Err(gift_unsupported());
        }
        gifts.push(gift);
    }
    let mut escrow_total = 0_i64;
    for gift in &gifts {
        if gift.kind == "balance" {
            let amount = gift.amount_micros.unwrap_or(0);
            let total = amount
                .checked_mul(body.quantity)
                .ok_or_else(|| invalid_config("escrow total overflow"))?;
            escrow_total = escrow_total
                .checked_add(total)
                .ok_or_else(|| invalid_config("escrow total overflow"))?;
        }
    }
    let now = hermes_core_primitives::time::now_epoch();
    let master = app.master_secret.read().clone();
    let mut last_error = None;
    for _ in 0..3 {
        let sealed = seal_codes(&master, body.quantity)?;
        let codes: Vec<SealedGiftCode> = sealed.iter().map(|(_, c)| c.clone()).collect();
        let mut tx = app.pool.begin_with("BEGIN IMMEDIATE").await?;
        let created = hermes_router_reward::create_code_batch_tx(
            &mut tx,
            &CodeBatchUpsert {
                gift_ids: &gift_ids,
                title: &body.title,
                memo: &body.memo,
                expires_at: body.expires_at,
                created_by: Some(&admin.0.user_id),
                now,
            },
            &codes,
        )
        .await;
        match created {
            Ok(batch_id) => {
                if escrow_total > 0 {
                    hermes_router_commerce::redeem_escrow::freeze_escrow_tx(
                        &mut tx,
                        escrow_total,
                        TimeStamp(now),
                    )
                    .await
                    .map_err(|error| {
                        tracing::error!(error = %error, "gift code escrow freeze failed");
                        GatewayError::server()
                    })?;
                }
                tx.commit().await?;
                return Ok(Json(json!({
                    "id": batch_id,
                    "codes": sealed.iter().map(|(code, _)| code).collect::<Vec<_>>(),
                })));
            }
            Err(error) => {
                drop(tx);
                last_error = Some(error);
            }
        }
    }
    Err(reward_write_error(last_error.unwrap()))
}

#[derive(Debug, Deserialize)]
struct MarketingCodeQuery {
    #[serde(default)]
    page: Option<i64>,
    #[serde(default)]
    page_size: Option<i64>,
    #[serde(default)]
    q: Option<String>,
    #[serde(default)]
    is_active: Option<bool>,
}

impl MarketingCodeQuery {
    fn base(&self) -> crate::api::params::ListPageQuery {
        crate::api::params::ListPageQuery {
            page: self.page,
            page_size: self.page_size,
            channel_id: None,
            q: self.q.clone(),
            vendor: None,
        }
    }
}

async fn admin_list_code_batches(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Query(q): Query<MarketingCodeQuery>,
) -> Result<Json<Value>, GatewayError> {
    let base = q.base();
    let (limit, offset, page, page_size) =
        crate::api::params::page_window(&app.gateway_settings.load(), &base);
    let (rows, total) = hermes_router_reward::list_code_batches_admin(
        &app.pool,
        base.q.as_deref(),
        q.is_active,
        limit,
        offset,
    )
    .await
    .promotion()?;
    let mut data = Vec::with_capacity(rows.len());
    for batch in &rows {
        let gift_ids = hermes_router_reward::code_batch_gift_ids(&app.pool, batch.id)
            .await
            .promotion()?;
        let mut gifts = Vec::with_capacity(gift_ids.len());
        for id in &gift_ids {
            if let Some(gift) = hermes_router_reward::get_gift(&app.pool, *id)
                .await
                .promotion()?
            {
                gifts.push(gift);
            }
        }
        data.push(json!({
            "id": batch.id,
            "batch_uid": batch.batch_uid,
            "gift_id": gift_ids.first().copied(),
            "gift_ids": gift_ids,
            "gift": gifts.first().map(|g| gift_json(g, None, &HashMap::new())),
            "gifts": gifts.iter().map(|g| gift_json(g, None, &HashMap::new())).collect::<Vec<_>>(),
            "title": batch.title,
            "memo": batch.memo,
            "quantity": batch.quantity,
            "redeemed": hermes_router_reward::batch_claim_count(&app.pool, batch.id)
                .await
                .promotion()?,
            "expires_at": batch.expires_at.map(TimeStamp),
            "is_active": batch.is_active != 0,
            "created_at": TimeStamp(batch.created_at),
        }));
    }
    Ok(Json(json!({
        "object": "list",
        "data": data,
        "total": total,
        "page": page,
        "page_size": page_size,
    })))
}

async fn set_batch_active(app: &BusinessState, id: i64, active: bool) -> Result<(), GatewayError> {
    let now = hermes_core_primitives::time::now_epoch();
    let batch = hermes_router_reward::get_code_batch(&app.pool, id)
        .await
        .promotion()?
        .ok_or_else(|| invalid_config("code batch not found"))?;
    if batch.is_active != 0 && !active {
        let outstanding = hermes_router_reward::code_batch_unredeemed(&app.pool, id)
            .await
            .promotion()?;
        if outstanding > 0 {
            let mut tx = app.pool.begin_with("BEGIN IMMEDIATE").await?;
            hermes_router_commerce::redeem_escrow::release_escrow_tx(
                &mut tx,
                id,
                outstanding,
                TimeStamp(now),
            )
            .await
            .map_err(|error| {
                tracing::error!(error = %error, "gift code escrow release failed");
                GatewayError::server()
            })?;
            hermes_router_reward::set_code_batch_active_tx(&mut tx, id, false)
                .await
                .promotion()?;
            tx.commit().await?;
            return Ok(());
        }
    }
    if batch.is_active == 0 && active {
        let outstanding = hermes_router_reward::code_batch_unredeemed(&app.pool, id)
            .await
            .promotion()?;
        if outstanding > 0 {
            let mut tx = app.pool.begin_with("BEGIN IMMEDIATE").await?;
            hermes_router_commerce::redeem_escrow::freeze_escrow_tx(
                &mut tx,
                outstanding,
                TimeStamp(now),
            )
            .await
            .map_err(|error| {
                tracing::error!(error = %error, "gift code escrow refreeze failed");
                GatewayError::server()
            })?;
            hermes_router_reward::set_code_batch_active_tx(&mut tx, id, true)
                .await
                .promotion()?;
            tx.commit().await?;
            return Ok(());
        }
    }
    hermes_router_reward::set_code_batch_active(&app.pool, id, active)
        .await
        .promotion()?;
    Ok(())
}

#[derive(Debug, Deserialize)]
struct CodeBatchPatch {
    is_active: bool,
}

async fn admin_update_code_batch(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
    Json(body): Json<CodeBatchPatch>,
) -> Result<Json<Value>, GatewayError> {
    set_batch_active(&app, id, body.is_active).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn admin_delete_code_batch(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
) -> Result<Json<Value>, GatewayError> {
    let now = hermes_core_primitives::time::now_epoch();
    let batch = hermes_router_reward::get_code_batch(&app.pool, id)
        .await
        .promotion()?
        .ok_or_else(|| invalid_config("code batch not found"))?;
    let mut tx = app.pool.begin_with("BEGIN IMMEDIATE").await?;
    let outstanding = if batch.is_active != 0 {
        hermes_router_reward::code_batch_unredeemed_tx(&mut tx, id)
            .await
            .promotion()?
    } else {
        0
    };
    if outstanding > 0 {
        hermes_router_commerce::redeem_escrow::release_escrow_tx(
            &mut tx,
            id,
            outstanding,
            TimeStamp(now),
        )
        .await
        .map_err(|error| {
            tracing::error!(error = %error, "gift code escrow release failed");
            GatewayError::server()
        })?;
    }
    hermes_router_reward::delete_code_batch_tx(&mut tx, id, now)
        .await
        .promotion()?;
    tx.commit().await?;
    Ok(Json(json!({ "ok": true })))
}

async fn admin_list_batch_codes(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
    Query(q): Query<crate::api::params::ListPageQuery>,
) -> Result<Json<Value>, GatewayError> {
    let (limit, offset, page, page_size) =
        crate::api::params::page_window(&app.gateway_settings.load(), &q);
    let (rows, total) = hermes_router_reward::list_codes_batch(&app.pool, id, limit, offset)
        .await
        .promotion()?;
    let mut codes = Vec::with_capacity(rows.len());
    for code in &rows {
        // MIGRATION_LEDGER_V1:显式传播(旧 unwrap_or(0) 吞错)。
        let (_, redeemed) = hermes_router_reward::list_code_claims(&app.pool, code.id, 1, 0)
            .await
            .promotion()?;
        codes.push(json!({
            "id": code.id,
            "code_hint": code.code_hint,
            "max_uses": code.max_uses,
            "redeemed": redeemed,
            "expires_at": code.expires_at.map(TimeStamp),
            "is_active": code.is_active != 0,
            "created_at": TimeStamp(code.created_at),
        }));
    }
    Ok(Json(json!({
        "object": "list",
        "data": codes,
        "total": total,
        "page": page,
        "page_size": page_size,
    })))
}

async fn admin_reveal_code(
    State(app): State<BusinessState>,
    admin: AdminContext,
    ip: crate::client_ip::ClientIp,
    Path(id): Path<i64>,
) -> Result<Response, GatewayError> {
    let code = hermes_router_reward::get_code(&app.pool, id)
        .await
        .promotion()?
        .ok_or_else(|| invalid_config("gift code not found"))?;
    let cipher = code.code_cipher.ok_or_else(token_missing)?;
    let master = app.master_secret.read().clone();
    let plain =
        hermes_router_platform::crypto::redeem_secret::decrypt(&master, &code.code_hash, &cipher)
            .map_err(|_| token_unreadable())?;
    if let Err(error) = hermes_router_account::admin_events::record(
        &app.pool,
        &admin.0.user_id,
        "GET",
        "/admin/marketing/code-items/reveal",
        &ip.0,
    )
    .await
    {
        tracing::warn!(error = %error, "gift code reveal audit failed");
    }
    Ok((
        [(CACHE_CONTROL, HeaderValue::from_static("no-store"))],
        Json(json!({ "code": plain, "hint": code.code_hint })),
    )
        .into_response())
}

async fn admin_code_claims(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
    Query(q): Query<crate::api::params::ListPageQuery>,
) -> Result<Json<Value>, GatewayError> {
    let (limit, offset, page, page_size) =
        crate::api::params::page_window(&app.gateway_settings.load(), &q);
    let (rows, total) = hermes_router_reward::list_code_claims(&app.pool, id, limit, offset)
        .await
        .promotion()?;
    let user_ids: Vec<String> = rows.iter().map(|row| row.user_id.clone()).collect();
    let usernames = hermes_router_account::store::usernames_for_ids(&app.pool, &user_ids).await?;
    Ok(Json(json!({
        "object": "list",
        "data": rows.iter().map(|row| json!({
            "id": row.id,
            "user_id": row.user_id,
            "username": usernames.get(&row.user_id),
            "redeemed_at": TimeStamp(row.redeemed_at),
        })).collect::<Vec<_>>(),
        "total": total,
        "page": page,
        "page_size": page_size,
    })))
}

// ─── Admin: ledgers / options ────────────────────────────────────────────────

async fn admin_condition_drivers(_admin: AdminContext) -> Json<Value> {
    let data: Vec<Value> = condition_drivers()
        .iter()
        .map(|driver| serde_json::to_value(driver.manifest()).unwrap_or(Value::Null))
        .collect();
    Json(json!({ "object": "list", "data": data, "total": data.len() }))
}

async fn admin_model_options(
    State(app): State<BusinessState>,
    _admin: AdminContext,
) -> Result<Json<Value>, GatewayError> {
    let rows = sqlx::query_as::<_, (i64, String)>(
        "SELECT id, name FROM virtual_models WHERE is_active = 1 ORDER BY name",
    )
    .fetch_all(&app.pool)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "model options query failed");
        GatewayError::server()
    })?;
    Ok(Json(json!({
        "data": rows.into_iter().map(|(id, name)| json!({ "id": id, "name": name })).collect::<Vec<_>>(),
    })))
}

async fn admin_list_claims(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Query(q): Query<crate::api::params::ListPageQuery>,
) -> Result<Json<Value>, GatewayError> {
    let (limit, offset, page, page_size) =
        crate::api::params::page_window(&app.gateway_settings.load(), &q);
    let (rows, total) = hermes_router_reward::list_claims_admin(&app.pool, None, limit, offset)
        .await
        .promotion()?;
    let user_ids: Vec<String> = rows.iter().map(|row| row.user_id.clone()).collect();
    let usernames = hermes_router_account::store::usernames_for_ids(&app.pool, &user_ids).await?;
    Ok(Json(json!({
        "object": "list",
        "data": rows.iter().map(|row| json!({
            "id": row.id,
            "claim_uid": row.claim_uid,
            "user_id": row.user_id,
            "username": usernames.get(&row.user_id),
            "activity_id": row.activity_id,
            "evidence": serde_json::from_str::<Value>(&row.evidence).unwrap_or(Value::Null),
            "claimed_at": TimeStamp(row.claimed_at),
        })).collect::<Vec<_>>(),
        "total": total,
        "page": page,
        "page_size": page_size,
    })))
}

async fn admin_list_cards(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Query(q): Query<crate::api::params::ListPageQuery>,
) -> Result<Json<Value>, GatewayError> {
    let (limit, offset, page, page_size) =
        crate::api::params::page_window(&app.gateway_settings.load(), &q);
    let (rows, total) = hermes_router_reward::list_cards_admin(&app.pool, limit, offset)
        .await
        .promotion()?;
    let ids: Vec<i64> = rows.iter().map(|c| c.id).collect();
    let models = hermes_router_reward::card_models(&app.pool, &ids)
        .await
        .promotion()?;
    let now = hermes_core_primitives::time::now_epoch();
    Ok(Json(json!({
        "object": "list",
        "data": rows.iter().map(|c| card_json(c, models.get(&c.id), now)).collect::<Vec<_>>(),
        "total": total,
        "page": page,
        "page_size": page_size,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// T3(2026-12-15 令③):驱动稳定码/状态必须原样上行 —— 旧实现全部压成
    /// 400 `invalid_condition`,Star 任务因此永远显示「任务条件无效」。
    #[test]
    fn driver_error_preserves_code_and_status() {
        let reauth = driver_error(DriverError::new(
            "oauth_binding_reauth_required",
            409,
            "GitHub authorization is stale",
        ));
        assert_eq!(reauth.status, StatusCode::CONFLICT);
        assert_eq!(
            reauth.error.code.as_deref(),
            Some("oauth_binding_reauth_required")
        );

        let upstream = driver_error(DriverError::new(
            "reward_star_check_failed",
            502,
            "GitHub star check failed",
        ));
        assert_eq!(upstream.status, StatusCode::BAD_GATEWAY);
        assert_eq!(
            upstream.error.code.as_deref(),
            Some("reward_star_check_failed")
        );

        let config = driver_error(DriverError::new(
            "invalid_reward_config",
            422,
            "bad task params",
        ));
        assert_eq!(config.status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(config.error.code.as_deref(), Some("invalid_reward_config"));
    }
}
