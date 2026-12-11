//! 营销/奖励 API(WO-162 建域;WO-165 任务驱动化 + 门槛/投放 + 时间窗)。
//!
//! * 用户面:任务列表(原子条件进度)/ 领取 / 投放列表与领取 / 额度卡 / GitHub 令牌回显;
//! * 管理面:任务、奖励项、门槛、投放 CRUD + 驱动 manifest + 领取台账 + 已发卡;
//! * 任务/门槛判定 = 营销驱动注册表委托(本文件零具体类型分支);
//! * 证据取数住 `db::reward_evidence`(宿主组合);领域/发卡/消费住 `hermes-router-reward`;
//! * 经济:额度卡消费由调用结算代付(commerce `platform_covered_micros`),
//!   本面零钱包写、零流水、零后台任务。

use std::collections::{HashMap, HashSet};

use axum::extract::{Path, Query, State};
use axum::http::{header::CACHE_CONTROL, HeaderValue, StatusCode};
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

use super::params::{parse_numeric_ids, validate_batch, BatchItem, BatchOp, BatchRequest};
use hermes_router_reward::{
    ClaimSource, DropUpsert, GateUpsert, IssueItem, ItemUpsert, RewardGateRow, RewardItemRow,
    TaskUpsert,
};

/// 奖励域错误 → 网关错误(单点映射)。
trait RewardResult<T> {
    fn reward(self) -> Result<T, GatewayError>;
}
impl<T> RewardResult<T> for Result<T, hermes_router_reward::RewardError> {
    fn reward(self) -> Result<T, GatewayError> {
        self.map_err(reward_write_error)
    }
}

// ─── 路由 ────────────────────────────────────────────────────────────────────

pub fn routes() -> Router<BusinessState> {
    Router::new()
        .route("/rewards/tasks", get(list_tasks))
        .route("/rewards/tasks/{id}/claim", post(claim_task))
        .route("/rewards/drops", get(list_drops))
        .route("/rewards/drops/{id}/claim", post(claim_drop))
        .route("/rewards/cards", get(list_cards))
        .route("/rewards/cards/{id}", get(get_card))
        .route("/rewards/binding-token/reveal", post(reveal_binding_token))
}

pub fn admin_routes() -> Router<BusinessState> {
    Router::new()
        .route(
            "/admin/marketing/tasks",
            get(admin_list_tasks).post(admin_create_task),
        )
        .route(
            "/admin/marketing/tasks/{id}",
            patch(admin_update_task).delete(admin_delete_task),
        )
        .route(
            "/admin/marketing/items",
            get(admin_list_items).post(admin_create_item),
        )
        .route(
            "/admin/marketing/items/{id}",
            patch(admin_update_item).delete(admin_delete_item),
        )
        .route(
            "/admin/marketing/gates",
            get(admin_list_gates).post(admin_create_gate),
        )
        .route(
            "/admin/marketing/gates/{id}",
            patch(admin_update_gate).delete(admin_delete_gate),
        )
        .route(
            "/admin/marketing/drops",
            get(admin_list_drops).post(admin_create_drop),
        )
        .route(
            "/admin/marketing/drops/{id}",
            patch(admin_update_drop).delete(admin_delete_drop),
        )
        .route("/admin/marketing/tasks/batch", post(admin_batch_tasks))
        .route("/admin/marketing/items/batch", post(admin_batch_items))
        .route("/admin/marketing/gates/batch", post(admin_batch_gates))
        .route("/admin/marketing/drops/batch", post(admin_batch_drops))
        .route(
            "/admin/marketing/condition-drivers",
            get(admin_condition_drivers),
        )
        .route("/admin/marketing/model-options", get(admin_model_options))
        .route("/admin/marketing/claims", get(admin_list_claims))
        .route("/admin/marketing/cards", get(admin_list_cards))
}

// ─── 错误(码以字符串字面量直写:错误登记簿提取器只认字面量实参)──────────────

fn task_not_found() -> GatewayError {
    GatewayError::new(
        StatusCode::NOT_FOUND,
        ApiError::new("reward task not found", ERROR_TYPE_INVALID_REQUEST)
            .with_code("reward_task_not_found"),
    )
}

fn task_disabled() -> GatewayError {
    GatewayError::new(
        StatusCode::CONFLICT,
        ApiError::new("reward task is disabled", ERROR_TYPE_INVALID_REQUEST)
            .with_code("reward_task_disabled"),
    )
}

fn task_not_started() -> GatewayError {
    GatewayError::new(
        StatusCode::UNPROCESSABLE_ENTITY,
        ApiError::new("reward task has not started", ERROR_TYPE_INVALID_REQUEST)
            .with_code("reward_task_not_started"),
    )
}

fn task_ended() -> GatewayError {
    GatewayError::new(
        StatusCode::UNPROCESSABLE_ENTITY,
        ApiError::new("reward task has ended", ERROR_TYPE_INVALID_REQUEST)
            .with_code("reward_task_ended"),
    )
}

fn drop_not_found() -> GatewayError {
    GatewayError::new(
        StatusCode::NOT_FOUND,
        ApiError::new("reward drop not found", ERROR_TYPE_INVALID_REQUEST)
            .with_code("reward_drop_not_found"),
    )
}

fn drop_disabled() -> GatewayError {
    GatewayError::new(
        StatusCode::CONFLICT,
        ApiError::new("reward drop is disabled", ERROR_TYPE_INVALID_REQUEST)
            .with_code("reward_drop_disabled"),
    )
}

fn drop_not_started() -> GatewayError {
    GatewayError::new(
        StatusCode::UNPROCESSABLE_ENTITY,
        ApiError::new("reward drop has not started", ERROR_TYPE_INVALID_REQUEST)
            .with_code("reward_drop_not_started"),
    )
}

fn drop_ended() -> GatewayError {
    GatewayError::new(
        StatusCode::UNPROCESSABLE_ENTITY,
        ApiError::new("reward drop has ended", ERROR_TYPE_INVALID_REQUEST)
            .with_code("reward_drop_ended"),
    )
}

fn gate_not_met(reason: &str) -> GatewayError {
    GatewayError::new(
        StatusCode::UNPROCESSABLE_ENTITY,
        ApiError::new(
            format!("reward gate not met: {reason}"),
            ERROR_TYPE_INVALID_REQUEST,
        )
        .with_code("reward_gate_not_met"),
    )
}

fn card_not_found() -> GatewayError {
    GatewayError::new(
        StatusCode::NOT_FOUND,
        ApiError::new("quota card not found", ERROR_TYPE_INVALID_REQUEST)
            .with_code("reward_card_not_found"),
    )
}

fn already_claimed() -> GatewayError {
    GatewayError::new(
        StatusCode::CONFLICT,
        ApiError::new("reward already claimed", ERROR_TYPE_INVALID_REQUEST)
            .with_code("reward_already_claimed"),
    )
}

fn reward_out_of_stock() -> GatewayError {
    GatewayError::new(
        StatusCode::CONFLICT,
        ApiError::new("reward item is out of stock", ERROR_TYPE_INVALID_REQUEST)
            .with_code("reward_out_of_stock"),
    )
}

fn reward_daily_limit_reached() -> GatewayError {
    GatewayError::new(
        StatusCode::CONFLICT,
        ApiError::new(
            "reward daily claim limit reached",
            ERROR_TYPE_INVALID_REQUEST,
        )
        .with_code("reward_daily_limit_reached"),
    )
}

fn reward_total_limit_reached() -> GatewayError {
    GatewayError::new(
        StatusCode::CONFLICT,
        ApiError::new(
            "reward total claim limit reached",
            ERROR_TYPE_INVALID_REQUEST,
        )
        .with_code("reward_total_limit_reached"),
    )
}

fn reward_per_user_limit_reached() -> GatewayError {
    GatewayError::new(
        StatusCode::CONFLICT,
        ApiError::new(
            "reward per-user claim limit reached",
            ERROR_TYPE_INVALID_REQUEST,
        )
        .with_code("reward_per_user_limit_reached"),
    )
}

fn not_achieved(reason: &str) -> GatewayError {
    GatewayError::new(
        StatusCode::UNPROCESSABLE_ENTITY,
        ApiError::new(
            format!("reward task not achieved: {reason}"),
            ERROR_TYPE_INVALID_REQUEST,
        )
        .with_code("reward_not_achieved"),
    )
}

fn invalid_config(message: &str) -> GatewayError {
    GatewayError::new(
        StatusCode::UNPROCESSABLE_ENTITY,
        ApiError::new(message, ERROR_TYPE_INVALID_REQUEST).with_code("invalid_reward_config"),
    )
}

fn invalid_config_param(param: &str, message: &str) -> GatewayError {
    GatewayError::new(
        StatusCode::UNPROCESSABLE_ENTITY,
        ApiError::new(message, ERROR_TYPE_INVALID_REQUEST)
            .with_param(param)
            .with_code("invalid_reward_config"),
    )
}

fn item_in_use() -> GatewayError {
    GatewayError::new(
        StatusCode::CONFLICT,
        ApiError::new(
            "reward item is referenced by an active task or drop",
            ERROR_TYPE_INVALID_REQUEST,
        )
        .with_code("reward_item_in_use"),
    )
}

fn gate_in_use() -> GatewayError {
    GatewayError::new(
        StatusCode::CONFLICT,
        ApiError::new(
            "reward gate is referenced by an active task or drop",
            ERROR_TYPE_INVALID_REQUEST,
        )
        .with_code("reward_gate_in_use"),
    )
}

fn invalid_model() -> GatewayError {
    GatewayError::new(
        StatusCode::UNPROCESSABLE_ENTITY,
        ApiError::new(
            "reward item model does not exist",
            ERROR_TYPE_INVALID_REQUEST,
        )
        .with_code("invalid_reward_model"),
    )
}

fn token_missing() -> GatewayError {
    GatewayError::new(
        StatusCode::CONFLICT,
        ApiError::new(
            "GitHub binding token missing; sign in with GitHub again to enable star checks",
            ERROR_TYPE_INVALID_REQUEST,
        )
        .with_code("oauth_binding_token_missing"),
    )
}

fn token_unreadable() -> GatewayError {
    GatewayError::new(
        StatusCode::SERVICE_UNAVAILABLE,
        ApiError::new(
            "binding token cannot be decrypted with the current master key",
            ERROR_TYPE_SERVER,
        )
        .with_code("oauth_binding_token_unreadable"),
    )
}

fn driver_error(e: DriverError) -> GatewayError {
    let status = StatusCode::from_u16(e.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    GatewayError::new(
        status,
        ApiError::new(e.message, ERROR_TYPE_INVALID_REQUEST).with_code(e.code),
    )
}

fn reward_write_error(e: hermes_router_reward::RewardError) -> GatewayError {
    match e {
        hermes_router_reward::RewardError::InvalidParams(msg) => invalid_config(&msg),
        hermes_router_reward::RewardError::CodeConflict => GatewayError::new(
            StatusCode::CONFLICT,
            ApiError::new(
                "reward task or item code already exists",
                ERROR_TYPE_INVALID_REQUEST,
            )
            .with_code("reward_code_conflict"),
        ),
        hermes_router_reward::RewardError::NotFound => task_not_found(),
        hermes_router_reward::RewardError::AlreadyClaimed => already_claimed(),
        hermes_router_reward::RewardError::OutOfStock => reward_out_of_stock(),
        hermes_router_reward::RewardError::DailyLimitReached => reward_daily_limit_reached(),
        hermes_router_reward::RewardError::TotalLimitReached => reward_total_limit_reached(),
        hermes_router_reward::RewardError::PerUserLimitReached => reward_per_user_limit_reached(),
        hermes_router_reward::RewardError::NoRewards => {
            invalid_config("reward task has no enabled reward item")
        }
        other => {
            tracing::error!(error = %other, "reward write failed");
            GatewayError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                ApiError::new("reward write failed", ERROR_TYPE_SERVER),
            )
        }
    }
}

// ─── 条件解析/规范化/判定 ────────────────────────────────────────────────────

struct ParsedCondition {
    driver: Option<&'static dyn ConditionDriver>,
    driver_key: String,
    params: Value,
    error: Option<String>,
}

async fn normalize_gate(
    app: &BusinessState,
    kind: &str,
    params: &Value,
) -> Result<(&'static str, Value), GatewayError> {
    let driver = condition_driver(kind.trim())
        .ok_or_else(|| invalid_config(&format!("unknown gate driver '{kind}'")))?;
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

/// v25:`total_limit`/`per_user_limit` = NULL 不限;0 无意义 ⇒ 写入拒绝。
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
        return Err(task_not_started());
    }
    if ends_at.is_some_and(|end| now >= end) {
        return Err(task_ended());
    }
    Ok(())
}

fn drop_in_window(
    starts_at: Option<i64>,
    ends_at: Option<i64>,
    now: i64,
) -> Result<(), GatewayError> {
    if starts_at.is_some_and(|start| now < start) {
        return Err(drop_not_started());
    }
    if ends_at.is_some_and(|end| now >= end) {
        return Err(drop_ended());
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
        tracing::warn!(driver = %parsed.driver_key, error = %error, "stored reward condition is invalid");
        return Ok(ConditionProgress::unknown(1, Value::Null));
    }
    driver
        .evaluate(source, user_id, &parsed.params)
        .await
        .map_err(driver_error)
}

// ─── 用户面:任务 ─────────────────────────────────────────────────────────────

struct GateEval {
    rows: Vec<Value>,
    all_known: bool,
    /// 任一门槛确定不可达（已知未通过 / 配置错误 / 缺绑定令牌）= 领取按钮禁用。
    blocked: bool,
    /// 仅剩「视图模式未上站校验」的门槛：允许点击，领取时由 claim 模式做最终校验。
    verification_required: bool,
    passed_count: i64,
}

/// 任务/投放共用:门槛进度行(含停用/软删 fail-closed;未知驱动 = 不通过)。
async fn evaluate_gates(
    source: &reward_evidence::RewardFactSource<'_>,
    user_id: &str,
    gates: &[RewardGateRow],
    has_binding_token: bool,
) -> Result<GateEval, GatewayError> {
    let mut rows = Vec::with_capacity(gates.len());
    let mut all_known = true;
    let mut blocked = false;
    let mut verification_required = false;
    let mut passed_count = 0i64;
    for gate in gates {
        let parsed = if gate.deleted_at.is_some() || gate.is_enabled == 0 {
            ParsedCondition {
                driver: None,
                driver_key: gate.gate_kind.clone(),
                params: serde_json::from_str(&gate.params).unwrap_or(Value::Null),
                error: Some("gate is disabled".into()),
            }
        } else {
            let params = serde_json::from_str(&gate.params).unwrap_or(Value::Null);
            match condition_driver(&gate.gate_kind) {
                Some(d) => match d.parse(&params) {
                    Ok(params) => ParsedCondition {
                        driver: Some(d),
                        driver_key: gate.gate_kind.clone(),
                        params,
                        error: None,
                    },
                    Err(e) => ParsedCondition {
                        driver: Some(d),
                        driver_key: gate.gate_kind.clone(),
                        params,
                        error: Some(e),
                    },
                },
                None => ParsedCondition {
                    driver: None,
                    driver_key: gate.gate_kind.clone(),
                    params,
                    error: Some("unknown gate driver".into()),
                },
            }
        };
        let progress = evaluate_condition(source, user_id, &parsed).await?;
        if !progress.known {
            all_known = false;
        }
        let needs_binding = parsed.driver.and_then(|d| d.ui_action()) == Some("binding_token");
        // 视图模式对外部事实（GitHub Star）不做上站校验：有绑定令牌 = 领取时再校验，
        // 不得用「未知」永久禁用领取按钮；无令牌 / 配置错误 / 已知未通过 = 阻塞。
        let deferred =
            !progress.known && parsed.error.is_none() && needs_binding && has_binding_token;
        let gate_blocked = if progress.known {
            !progress.passed()
        } else {
            !deferred
        };
        if gate_blocked {
            blocked = true;
        }
        if deferred {
            verification_required = true;
        }
        if progress.passed() {
            passed_count += 1;
        }
        rows.push(json!({
            "id": gate.id,
            "code": gate.code,
            "title": gate.title,
            "description": gate.description,
            "kind": gate.gate_kind,
            "params": parsed.params,
            "action": parsed.driver.and_then(|d| d.ui_action()),
            "progress": {
                "current": progress.current,
                "target": progress.target,
                "known": progress.known,
            },
            "passed": progress.passed(),
            "blocked": gate_blocked,
            "verification_required": deferred,
            "error": parsed.error,
        }));
    }
    Ok(GateEval {
        rows,
        all_known,
        blocked,
        verification_required,
        passed_count,
    })
}

/// 未达成门槛的结构化行(领取 422 的 `failed_gates` 成员)。
fn failed_gate_json(
    gate: &RewardGateRow,
    params: &Value,
    current: i64,
    target: i64,
    known: bool,
) -> Value {
    json!({
        "id": gate.id,
        "code": gate.code,
        "title": gate.title,
        "kind": gate.gate_kind,
        "params": params,
        "progress": {
            "current": current,
            "target": target,
            "known": known,
        },
        "known": known,
    })
}

/// 保留旧错误码/文案;在同一 422 信封上追加结构化 `failed_gates`。
fn failed_gates_response(error: GatewayError, failed_gates: Vec<Value>) -> Response {
    let mut body = error.error.to_envelope_value();
    body["failed_gates"] = Value::Array(failed_gates);
    (error.status, Json(body)).into_response()
}

/// 业务日界(业主令②:服务端统一业务时区,默认 UTC+8)。
/// 奖励域不自算 UTC 日;日窗/重置时间由本单源派生。
const BUSINESS_TZ_OFFSET_MINUTES: i64 = 480;

fn reward_day_window(now: i64) -> (i64, i64) {
    hermes_router_reward::business_day_window(now, BUSINESS_TZ_OFFSET_MINUTES)
}

fn reward_next_reset_at(now: i64) -> i64 {
    hermes_router_reward::next_reset_at(now, BUSINESS_TZ_OFFSET_MINUTES)
}

/// 任务:NULL/0 = 终身一次;N>0 = 每日 N 次(历史语义)。
fn task_daily_limit(raw: Option<i64>) -> Option<i64> {
    raw.filter(|n| *n > 0)
}

/// 投放:NULL = 每日一次(存量意图;旧实现误当终身一次);0 = 终身一次;
/// N>0 = 每日 N 次(业主令①:次日必须恢复可领)。
fn drop_daily_limit(raw: Option<i64>) -> Option<i64> {
    match raw {
        Some(0) => None,
        Some(n) if n > 0 => Some(n),
        _ => Some(1),
    }
}

fn claim_period(limit: Option<i64>) -> &'static str {
    if limit.is_some() {
        "daily"
    } else {
        "once"
    }
}

async fn list_tasks(
    State(app): State<BusinessState>,
    auth: AuthContext,
) -> Result<Json<Value>, GatewayError> {
    let now = hermes_core_primitives::time::now_epoch();
    let tasks = hermes_router_reward::list_tasks_for_user(&app.pool, now)
        .await
        .reward()?;
    let claimed: HashSet<i64> = hermes_router_reward::claimed_task_ids(&app.pool, &auth.user_id)
        .await
        .reward()?
        .into_iter()
        .collect();
    let (day_start, _) = reward_day_window(now);
    let claimed_today =
        hermes_router_reward::claimed_today_counts(&app.pool, &auth.user_id, day_start)
            .await
            .reward()?;
    let claimed_totals = hermes_router_reward::task_claimed_totals(&app.pool)
        .await
        .reward()?;
    let per_user_claims = hermes_router_reward::user_task_claim_counts(&app.pool, &auth.user_id)
        .await
        .reward()?;
    let facts = reward_evidence::load_facts(&app.pool, &auth.user_id, now).await?;
    let secret = app.master_secret.read().clone();
    let source = reward_evidence::RewardFactSource {
        pool: &app.pool,
        http: &app.http,
        user_id: &auth.user_id,
        master_secret: &secret,
        claim_mode: false,
        facts,
    };
    let grants = hermes_router_reward::all_task_grants(&app.pool)
        .await
        .reward()?;
    let (items, _) = hermes_router_reward::list_items_admin(&app.pool, 500, 0, None)
        .await
        .reward()?;
    let items_by_id: HashMap<i64, &RewardItemRow> = items.iter().map(|i| (i.id, i)).collect();
    let item_models = hermes_router_reward::all_item_models(&app.pool)
        .await
        .reward()?;
    let mut all_model_ids: Vec<i64> = item_models.values().flatten().copied().collect();
    all_model_ids.sort_unstable();
    all_model_ids.dedup();
    let model_names = reward_evidence::model_names(&app.pool, &all_model_ids).await?;
    let secret = app.master_secret.read().clone();
    let has_binding_token = matches!(
        hermes_router_oauth::binding_token::status(
            &app.pool,
            &auth.user_id,
            crate::repo_stats::BINDING_PROVIDER,
            &secret,
        )
        .await?,
        hermes_router_oauth::binding_token::BindingTokenState::Valid
    );

    let mut data = Vec::with_capacity(tasks.len());
    for task in &tasks {
        let gates = hermes_router_reward::gates_for_task(&app.pool, task.id)
            .await
            .reward()?;
        let gate_eval = evaluate_gates(&source, &auth.user_id, &gates, has_binding_token).await?;
        let aggregate = json!({
            "current": gate_eval.passed_count,
            "target": gates.len() as i64,
            "known": gate_eval.all_known,
        });
        let task_items: Vec<Value> = grants
            .get(&task.id)
            .map(|ids| {
                ids.iter()
                    .filter_map(|id| items_by_id.get(id).copied())
                    .map(|i| {
                        item_json(
                            i,
                            item_models.get(&i.id).map(|v| v.as_slice()),
                            &model_names,
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        let is_claimed = claimed.contains(&task.id);
        let daily_limit = task_daily_limit(task.daily_limit);
        let today = claimed_today.get(&task.id).copied().unwrap_or(0);
        let daily_remaining = daily_limit.map(|limit| (limit - today).max(0));
        let total_claimed = claimed_totals.get(&task.id).copied().unwrap_or(0);
        let per_user_claimed = per_user_claims.get(&task.id).copied().unwrap_or(0);
        let total_remaining = task.total_limit.map(|limit| (limit - total_claimed).max(0));
        let per_user_remaining = task
            .per_user_limit
            .map(|limit| (limit - per_user_claimed).max(0));
        let daily_claimed =
            daily_remaining.map_or(task.per_user_limit.is_none() && is_claimed, |r| r == 0);
        let claimed_flag =
            daily_claimed || total_remaining == Some(0) || per_user_remaining == Some(0);
        let stock_ok = grants.get(&task.id).is_some_and(|ids| {
            ids.iter().all(|id| match items_by_id.get(id) {
                Some(i) => match i.stock_total {
                    Some(total) => i.stock_used < total,
                    None => true,
                },
                None => false,
            })
        });
        data.push(json!({
            "id": task.id,
            "code": task.code,
            "title": task.title,
            "description": task.description,
            "starts_at": task.starts_at.map(TimeStamp),
            "ends_at": task.ends_at.map(TimeStamp),
            "claimed": claimed_flag,
            "claimable": !claimed_flag && !gate_eval.blocked && stock_ok,
            "verification_required": gate_eval.verification_required,
            "daily_limit": daily_limit,
            "claimed_today": today,
            "daily_remaining": daily_remaining,
            "total_limit": task.total_limit,
            "per_user_limit": task.per_user_limit,
            "claimed_total": total_claimed,
            "per_user_claimed": per_user_claimed,
            "total_remaining": total_remaining,
            "per_user_remaining": per_user_remaining,
            "claim_period": claim_period(daily_limit),
            "next_reset_at": TimeStamp(reward_next_reset_at(now)),
            "stock_ok": stock_ok,
            "gates": gate_eval.rows,
            "progress": aggregate,
            "rewards": task_items,
        }));
    }
    Ok(Json(json!({
        "object": "list",
        "data": data,
        "total": tasks.len(),
    })))
}

async fn claim_task(
    State(app): State<BusinessState>,
    auth: AuthContext,
    Path(task_id): Path<i64>,
) -> Result<Response, GatewayError> {
    let now = hermes_core_primitives::time::now_epoch();
    let task = hermes_router_reward::get_task(&app.pool, task_id)
        .await
        .reward()?
        .ok_or_else(task_not_found)?;
    if task.is_enabled == 0 {
        return Err(task_disabled());
    }
    in_window(task.starts_at, task.ends_at, now)?;
    if task.per_user_limit.is_none()
        && task_daily_limit(task.daily_limit).is_none()
        && hermes_router_reward::claim_of_task(&app.pool, &auth.user_id, task_id)
            .await
            .reward()?
            .is_some()
    {
        return Err(already_claimed());
    }
    let gates = hermes_router_reward::gates_for_task(&app.pool, task_id)
        .await
        .reward()?;
    if gates.is_empty() {
        return Err(invalid_config_param("gate_ids", "task has no gate"));
    }
    let facts = reward_evidence::load_facts(&app.pool, &auth.user_id, now).await?;
    let secret = app.master_secret.read().clone();
    let source = reward_evidence::RewardFactSource {
        pool: &app.pool,
        http: &app.http,
        user_id: &auth.user_id,
        master_secret: &secret,
        claim_mode: true,
        facts,
    };
    let mut evidence = Vec::with_capacity(gates.len());
    let mut failures = Vec::new();
    for gate in &gates {
        let params = serde_json::from_str(&gate.params).unwrap_or(Value::Null);
        if gate.deleted_at.is_some() || gate.is_enabled == 0 {
            failures.push(failed_gate_json(gate, &params, 0, 1, false));
            continue;
        }
        let Some(driver) = condition_driver(&gate.gate_kind) else {
            return Err(invalid_config(&format!(
                "unknown gate driver '{}'",
                gate.gate_kind
            )));
        };
        let params = driver
            .parse(&params)
            .map_err(|e| invalid_config_param("gate_ids", &e))?;
        let progress = driver
            .evaluate(&source, &auth.user_id, &params)
            .await
            .map_err(driver_error)?;
        if !progress.passed() {
            failures.push(failed_gate_json(
                gate,
                &params,
                progress.current,
                progress.target,
                progress.known,
            ));
        }
        evidence.push(json!({
            "gate": gate.gate_kind,
            "params": params,
            "progress": {
                "current": progress.current,
                "target": progress.target,
                "known": progress.known,
            },
        }));
    }
    if !failures.is_empty() {
        return Ok(failed_gates_response(
            not_achieved("gates not met"),
            failures,
        ));
    }
    let grants = hermes_router_reward::grants_for_task(&app.pool, task_id)
        .await
        .reward()?;
    if grants.is_empty() {
        return Err(invalid_config_param(
            "item_ids",
            "reward task has no enabled reward item",
        ));
    }
    let issues = build_issues(&app, &grants).await?;
    let (day_start, day_end) = reward_day_window(now);
    let out = hermes_router_reward::claim_and_issue(
        &app.pool,
        &auth.user_id,
        ClaimSource::Task(task_id),
        &issues,
        &json!({ "gates": evidence }),
        task.total_limit,
        task.per_user_limit,
        task_daily_limit(task.daily_limit),
        day_start,
        day_end,
        now,
    )
    .await
    .map_err(|e| match e {
        hermes_router_reward::RewardError::AlreadyClaimed => already_claimed(),
        hermes_router_reward::RewardError::OutOfStock => reward_out_of_stock(),
        hermes_router_reward::RewardError::DailyLimitReached => reward_daily_limit_reached(),
        hermes_router_reward::RewardError::TotalLimitReached => reward_total_limit_reached(),
        hermes_router_reward::RewardError::PerUserLimitReached => reward_per_user_limit_reached(),
        other => {
            tracing::error!(error = %other, task_id, "reward claim failed");
            GatewayError::server()
        }
    })?;
    Ok(Json(json!({
        "claim": {
            "claim_uid": out.claim_uid,
            "task_id": task_id,
            "claimed_at": TimeStamp(now),
        },
        "cards": out.cards.iter().map(card_json_basic).collect::<Vec<_>>(),
    }))
    .into_response())
}

// ─── 用户面:投放 ─────────────────────────────────────────────────────────────

async fn list_drops(
    State(app): State<BusinessState>,
    auth: AuthContext,
) -> Result<Json<Value>, GatewayError> {
    let now = hermes_core_primitives::time::now_epoch();
    let drops = hermes_router_reward::list_drops_for_user(&app.pool, now)
        .await
        .reward()?;
    let claimed: HashSet<i64> = hermes_router_reward::claimed_drop_ids(&app.pool, &auth.user_id)
        .await
        .reward()?
        .into_iter()
        .collect();
    let (day_start, _) = reward_day_window(now);
    let claimed_today =
        hermes_router_reward::claimed_today_drop_counts(&app.pool, &auth.user_id, day_start)
            .await
            .reward()?;
    let claimed_totals = hermes_router_reward::drop_claimed_totals(&app.pool)
        .await
        .reward()?;
    let per_user_claims = hermes_router_reward::user_drop_claim_counts(&app.pool, &auth.user_id)
        .await
        .reward()?;
    let facts = reward_evidence::load_facts(&app.pool, &auth.user_id, now).await?;
    let secret = app.master_secret.read().clone();
    let source = reward_evidence::RewardFactSource {
        pool: &app.pool,
        http: &app.http,
        user_id: &auth.user_id,
        master_secret: &secret,
        claim_mode: false,
        facts,
    };
    let grants = hermes_router_reward::all_drop_grants(&app.pool)
        .await
        .reward()?;
    let (items, _) = hermes_router_reward::list_items_admin(&app.pool, 500, 0, None)
        .await
        .reward()?;
    let items_by_id: HashMap<i64, &RewardItemRow> = items.iter().map(|i| (i.id, i)).collect();
    let item_models = hermes_router_reward::all_item_models(&app.pool)
        .await
        .reward()?;
    let mut all_model_ids: Vec<i64> = item_models.values().flatten().copied().collect();
    all_model_ids.sort_unstable();
    all_model_ids.dedup();
    let model_names = reward_evidence::model_names(&app.pool, &all_model_ids).await?;
    let secret = app.master_secret.read().clone();
    let has_binding_token = matches!(
        hermes_router_oauth::binding_token::status(
            &app.pool,
            &auth.user_id,
            crate::repo_stats::BINDING_PROVIDER,
            &secret,
        )
        .await?,
        hermes_router_oauth::binding_token::BindingTokenState::Valid
    );

    let mut data = Vec::with_capacity(drops.len());
    for drop in &drops {
        let gates = hermes_router_reward::gates_for_drop(&app.pool, drop.id)
            .await
            .reward()?;
        let gate_eval = evaluate_gates(&source, &auth.user_id, &gates, has_binding_token).await?;
        let drop_items: Vec<Value> = grants
            .get(&drop.id)
            .map(|ids| {
                ids.iter()
                    .filter_map(|id| items_by_id.get(id).copied())
                    .map(|i| {
                        item_json(
                            i,
                            item_models.get(&i.id).map(|v| v.as_slice()),
                            &model_names,
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        let is_claimed = claimed.contains(&drop.id);
        let daily_limit = drop_daily_limit(drop.daily_limit);
        let today = claimed_today.get(&drop.id).copied().unwrap_or(0);
        let daily_remaining = daily_limit.map(|limit| (limit - today).max(0));
        let total_claimed = claimed_totals.get(&drop.id).copied().unwrap_or(0);
        let per_user_claimed = per_user_claims.get(&drop.id).copied().unwrap_or(0);
        let total_remaining = drop.total_limit.map(|limit| (limit - total_claimed).max(0));
        let per_user_remaining = drop
            .per_user_limit
            .map(|limit| (limit - per_user_claimed).max(0));
        let daily_claimed =
            daily_remaining.map_or(drop.per_user_limit.is_none() && is_claimed, |r| r == 0);
        let claimed_flag =
            daily_claimed || total_remaining == Some(0) || per_user_remaining == Some(0);
        let stock_ok = grants.get(&drop.id).is_some_and(|ids| {
            ids.iter().all(|id| match items_by_id.get(id) {
                Some(i) => match i.stock_total {
                    Some(total) => i.stock_used < total,
                    None => true,
                },
                None => false,
            })
        });
        data.push(json!({
            "id": drop.id,
            "code": drop.code,
            "title": drop.title,
            "description": drop.description,
            "starts_at": drop.starts_at.map(TimeStamp),
            "ends_at": drop.ends_at.map(TimeStamp),
            "claimed": claimed_flag,
            "claimable": !claimed_flag && !gate_eval.blocked && stock_ok,
            "verification_required": gate_eval.verification_required,
            "daily_limit": daily_limit,
            "claimed_today": today,
            "daily_remaining": daily_remaining,
            "total_limit": drop.total_limit,
            "per_user_limit": drop.per_user_limit,
            "claimed_total": total_claimed,
            "per_user_claimed": per_user_claimed,
            "total_remaining": total_remaining,
            "per_user_remaining": per_user_remaining,
            "claim_period": claim_period(daily_limit),
            "next_reset_at": TimeStamp(reward_next_reset_at(now)),
            "stock_ok": stock_ok,
            "gates": gate_eval.rows,
            "rewards": drop_items,
        }));
    }
    Ok(Json(json!({
        "object": "list",
        "data": data,
        "total": drops.len(),
    })))
}

async fn claim_drop(
    State(app): State<BusinessState>,
    auth: AuthContext,
    Path(drop_id): Path<i64>,
) -> Result<Response, GatewayError> {
    let now = hermes_core_primitives::time::now_epoch();
    let drop = hermes_router_reward::get_drop(&app.pool, drop_id)
        .await
        .reward()?
        .ok_or_else(drop_not_found)?;
    if drop.is_enabled == 0 {
        return Err(drop_disabled());
    }
    drop_in_window(drop.starts_at, drop.ends_at, now)?;
    if drop.per_user_limit.is_none()
        && drop_daily_limit(drop.daily_limit).is_none()
        && hermes_router_reward::claim_of_drop(&app.pool, &auth.user_id, drop_id)
            .await
            .reward()?
            .is_some()
    {
        return Err(already_claimed());
    }
    let gates = hermes_router_reward::gates_for_drop(&app.pool, drop_id)
        .await
        .reward()?;
    let facts = reward_evidence::load_facts(&app.pool, &auth.user_id, now).await?;
    let secret = app.master_secret.read().clone();
    let source = reward_evidence::RewardFactSource {
        pool: &app.pool,
        http: &app.http,
        user_id: &auth.user_id,
        master_secret: &secret,
        claim_mode: true,
        facts,
    };
    let mut evidence = Vec::with_capacity(gates.len());
    let mut failures = Vec::new();
    for gate in &gates {
        let params = serde_json::from_str(&gate.params).unwrap_or(Value::Null);
        if gate.deleted_at.is_some() || gate.is_enabled == 0 {
            failures.push(failed_gate_json(gate, &params, 0, 1, false));
            continue;
        }
        let Some(driver) = condition_driver(&gate.gate_kind) else {
            return Err(invalid_config(&format!(
                "unknown gate driver '{}'",
                gate.gate_kind
            )));
        };
        let params = driver
            .parse(&params)
            .map_err(|e| invalid_config_param("gate_ids", &e))?;
        let progress = driver
            .evaluate(&source, &auth.user_id, &params)
            .await
            .map_err(driver_error)?;
        if !progress.passed() {
            failures.push(failed_gate_json(
                gate,
                &params,
                progress.current,
                progress.target,
                progress.known,
            ));
        }
        evidence.push(json!({
            "gate": gate.gate_kind,
            "params": params,
            "progress": {
                "current": progress.current,
                "target": progress.target,
                "known": progress.known,
            },
        }));
    }
    if !failures.is_empty() {
        return Ok(failed_gates_response(
            gate_not_met("gates not met"),
            failures,
        ));
    }
    let grants = hermes_router_reward::grants_for_drop(&app.pool, drop_id)
        .await
        .reward()?;
    if grants.is_empty() {
        return Err(invalid_config_param(
            "item_ids",
            "reward drop has no enabled reward item",
        ));
    }
    let issues = build_issues(&app, &grants).await?;
    let (day_start, day_end) = reward_day_window(now);
    let out = hermes_router_reward::claim_and_issue(
        &app.pool,
        &auth.user_id,
        ClaimSource::Drop(drop_id),
        &issues,
        &json!({ "gates": evidence }),
        drop.total_limit,
        drop.per_user_limit,
        drop_daily_limit(drop.daily_limit),
        day_start,
        day_end,
        now,
    )
    .await
    .map_err(|e| match e {
        hermes_router_reward::RewardError::AlreadyClaimed => already_claimed(),
        hermes_router_reward::RewardError::OutOfStock => reward_out_of_stock(),
        hermes_router_reward::RewardError::DailyLimitReached => reward_daily_limit_reached(),
        hermes_router_reward::RewardError::TotalLimitReached => reward_total_limit_reached(),
        hermes_router_reward::RewardError::PerUserLimitReached => reward_per_user_limit_reached(),
        other => {
            tracing::error!(error = %other, drop_id, "reward drop claim failed");
            GatewayError::server()
        }
    })?;
    Ok(Json(json!({
        "claim": {
            "claim_uid": out.claim_uid,
            "drop_id": drop_id,
            "claimed_at": TimeStamp(now),
        },
        "cards": out.cards.iter().map(card_json_basic).collect::<Vec<_>>(),
    }))
    .into_response())
}

// ─── 用户面:额度卡 / 令牌 ───────────────────────────────────────────────────

async fn list_cards(
    State(app): State<BusinessState>,
    auth: AuthContext,
    Query(q): Query<crate::api::params::ListPageQuery>,
) -> Result<Json<Value>, GatewayError> {
    let (limit, offset, page, page_size) = crate::api::params::page_window(&app.pool, &q).await?;
    let (rows, total) =
        hermes_router_reward::list_cards_user(&app.pool, &auth.user_id, limit, offset)
            .await
            .reward()?;
    let ids: Vec<i64> = rows.iter().map(|c| c.id).collect();
    let models = hermes_router_reward::card_models(&app.pool, &ids)
        .await
        .reward()?;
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
        .reward()?
        .ok_or_else(card_not_found)?;
    let models = hermes_router_reward::card_models(&app.pool, &[card.id])
        .await
        .reward()?;
    let (usage, usage_total) = hermes_router_reward::card_usage_paged(&app.pool, card.id, 50, 0)
        .await
        .reward()?;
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

#[cfg(test)]
mod tests {
    use super::{claim_period, drop_daily_limit, task_daily_limit};

    /// 业主令①:投放 NULL = 每日一次(修“次日仍已领取”);0 = 终身一次;N = 每日 N。
    #[test]
    fn drop_limit_null_is_daily_once() {
        assert_eq!(drop_daily_limit(None), Some(1));
        assert_eq!(drop_daily_limit(Some(0)), None);
        assert_eq!(drop_daily_limit(Some(3)), Some(3));
        assert_eq!(claim_period(Some(1)), "daily");
        assert_eq!(claim_period(None), "once");
    }

    /// 任务保留历史语义:NULL/0 = 终身一次;N>0 = 每日 N。
    #[test]
    fn task_limit_keeps_legacy_semantics() {
        assert_eq!(task_daily_limit(None), None);
        assert_eq!(task_daily_limit(Some(0)), None);
        assert_eq!(task_daily_limit(Some(2)), Some(2));
    }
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
        Json(json!({ "provider": crate::repo_stats::BINDING_PROVIDER, "token": token })),
    )
        .into_response())
}

// ─── 发放装配 ────────────────────────────────────────────────────────────────

async fn build_issues(
    app: &BusinessState,
    grants: &[RewardItemRow],
) -> Result<Vec<IssueItem>, GatewayError> {
    let mut issues = Vec::with_capacity(grants.len());
    for item in grants {
        let ids = hermes_router_reward::item_models(&app.pool, item.id)
            .await
            .reward()?;
        if ids.is_empty() {
            return Err(invalid_config("reward item has no model"));
        }
        let names = reward_evidence::model_names(&app.pool, &ids).await?;
        if names.len() != ids.len() {
            return Err(invalid_model());
        }
        let models = ids
            .into_iter()
            .map(|id| (id, names.get(&id).cloned().unwrap_or_default()))
            .collect();
        issues.push(IssueItem {
            item_id: item.id,
            title: item.title.clone(),
            tokens: item.tokens,
            valid_days: item.valid_days,
            models,
        });
    }
    Ok(issues)
}

// ─── 管理面:任务 ─────────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
struct TaskBody {
    #[serde(default)]
    gate_ids: Vec<i64>,
    #[serde(default)]
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default = "default_true")]
    is_enabled: bool,
    #[serde(default)]
    daily_limit: Option<i64>,
    #[serde(default)]
    total_limit: Option<i64>,
    #[serde(default)]
    per_user_limit: Option<i64>,
    #[serde(default)]
    starts_at: Option<i64>,
    #[serde(default)]
    ends_at: Option<i64>,
    #[serde(default)]
    item_ids: Vec<i64>,
}

#[derive(Debug, Deserialize)]
struct ItemBody {
    #[serde(default)]
    title: String,
    tokens: i64,
    #[serde(default)]
    valid_days: i64,
    #[serde(default = "default_true")]
    is_enabled: bool,
    #[serde(default)]
    stock_total: Option<i64>,
    #[serde(default)]
    model_ids: Vec<i64>,
}

#[derive(Debug, Deserialize)]
struct GateBody {
    #[serde(default)]
    title: String,
    #[serde(default)]
    description: String,
    kind: String,
    #[serde(default)]
    params: Value,
    #[serde(default = "default_true")]
    is_enabled: bool,
}

#[derive(Debug, Deserialize)]
struct DropBody {
    #[serde(default)]
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    starts_at: Option<i64>,
    #[serde(default)]
    ends_at: Option<i64>,
    #[serde(default)]
    daily_limit: Option<i64>,
    #[serde(default)]
    total_limit: Option<i64>,
    #[serde(default)]
    per_user_limit: Option<i64>,
    #[serde(default = "default_true")]
    is_enabled: bool,
    #[serde(default)]
    item_ids: Vec<i64>,
    #[serde(default)]
    gate_ids: Vec<i64>,
}

fn default_true() -> bool {
    true
}

async fn admin_condition_drivers(_admin: AdminContext) -> Json<Value> {
    let data: Vec<Value> = condition_drivers()
        .iter()
        .map(|d| serde_json::to_value(d.manifest()).unwrap_or(Value::Null))
        .collect();
    Json(json!({ "object": "list", "data": data, "total": data.len() }))
}

async fn admin_list_tasks(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Query(q): Query<crate::api::params::ListPageQuery>,
) -> Result<Json<Value>, GatewayError> {
    let (limit, offset, page, page_size) = crate::api::params::page_window(&app.pool, &q).await?;
    let (rows, total) =
        hermes_router_reward::list_tasks_admin(&app.pool, limit, offset, q.q.as_deref())
            .await
            .reward()?;
    let grants = hermes_router_reward::all_task_grants(&app.pool)
        .await
        .reward()?;
    let gate_links = hermes_router_reward::all_task_gates(&app.pool)
        .await
        .reward()?;
    let (gates, _) = hermes_router_reward::list_gates_admin(&app.pool, 500, 0, None)
        .await
        .reward()?;
    let gates_by_id: HashMap<i64, &RewardGateRow> = gates.iter().map(|g| (g.id, g)).collect();
    let (items, _) = hermes_router_reward::list_items_admin(&app.pool, 500, 0, None)
        .await
        .reward()?;
    let items_by_id: HashMap<i64, &RewardItemRow> = items.iter().map(|i| (i.id, i)).collect();
    let item_models = hermes_router_reward::all_item_models(&app.pool)
        .await
        .reward()?;
    let mut model_ids: Vec<i64> = item_models.values().flatten().copied().collect();
    model_ids.sort_unstable();
    model_ids.dedup();
    let model_names = reward_evidence::model_names(&app.pool, &model_ids).await?;
    let claimed_totals = hermes_router_reward::task_claimed_totals(&app.pool)
        .await
        .reward()?;
    let data: Vec<Value> = rows
        .iter()
        .map(|t| {
            let gate_ids = gate_links.get(&t.id).cloned().unwrap_or_default();
            let gate_rows: Vec<Value> = gate_ids
                .iter()
                .filter_map(|id| gates_by_id.get(id).copied())
                .map(gate_json)
                .collect();
            let item_ids = grants.get(&t.id).cloned().unwrap_or_default();
            let item_rows: Vec<Value> = item_ids
                .iter()
                .filter_map(|id| items_by_id.get(id).copied())
                .map(|i| {
                    item_json(
                        i,
                        item_models.get(&i.id).map(|v| v.as_slice()),
                        &model_names,
                    )
                })
                .collect();
            json!({
                "id": t.id,
                "code": t.code,
                "gate_ids": gate_ids,
                "gates": gate_rows,
                "title": t.title,
                "description": t.description,
                "starts_at": t.starts_at.map(TimeStamp),
                "ends_at": t.ends_at.map(TimeStamp),
                "daily_limit": t.daily_limit,
                "total_limit": t.total_limit,
                "per_user_limit": t.per_user_limit,
                "claimed_total": claimed_totals.get(&t.id).copied().unwrap_or(0),
                "is_enabled": t.is_enabled != 0,
                "item_ids": item_ids,
                "items": item_rows,
                "created_at": TimeStamp(t.created_at),
                "updated_at": TimeStamp(t.updated_at),
            })
        })
        .collect();
    Ok(Json(json!({
        "object": "list",
        "data": data,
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
    validate_window(body.starts_at, body.ends_at)?;
    validate_daily_limit(body.daily_limit)?;
    validate_limit(body.total_limit, "total_limit")?;
    validate_limit(body.per_user_limit, "per_user_limit")?;
    if body.title.trim().is_empty() {
        return Err(invalid_config_param(
            "title",
            "task title must not be empty",
        ));
    }
    if body.gate_ids.is_empty() {
        return Err(invalid_config_param(
            "gate_ids",
            "at least one enabled gate is required",
        ));
    }
    if body.item_ids.is_empty() {
        return Err(invalid_config_param(
            "item_ids",
            "at least one enabled reward item is required",
        ));
    }
    validate_gate_ids(&app, &body.gate_ids).await?;
    validate_item_ids(&app, &body.item_ids).await?;
    let code = format!("tk_{}", uuid::Uuid::now_v7().simple());
    let id = hermes_router_reward::create_task(
        &app.pool,
        &TaskUpsert {
            code: &code,
            gate_ids: &body.gate_ids,
            title: body.title.trim(),
            description: body.description.trim(),
            starts_at: body.starts_at,
            ends_at: body.ends_at,
            is_enabled: body.is_enabled,
            daily_limit: body.daily_limit,
            total_limit: body.total_limit,
            per_user_limit: body.per_user_limit,
            item_ids: &body.item_ids,
            now: hermes_core_primitives::time::now_epoch(),
        },
    )
    .await
    .map_err(reward_write_error)?;
    Ok(Json(json!({ "task": { "id": id } })))
}

async fn admin_update_task(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
    Json(body): Json<TaskBody>,
) -> Result<Json<Value>, GatewayError> {
    let existing = hermes_router_reward::get_task(&app.pool, id)
        .await
        .reward()?
        .ok_or_else(task_not_found)?;
    validate_window(body.starts_at, body.ends_at)?;
    validate_daily_limit(body.daily_limit)?;
    validate_limit(body.total_limit, "total_limit")?;
    validate_limit(body.per_user_limit, "per_user_limit")?;
    if body.title.trim().is_empty() {
        return Err(invalid_config_param(
            "title",
            "task title must not be empty",
        ));
    }
    if body.gate_ids.is_empty() {
        return Err(invalid_config_param(
            "gate_ids",
            "at least one enabled gate is required",
        ));
    }
    if body.item_ids.is_empty() {
        return Err(invalid_config_param(
            "item_ids",
            "at least one enabled reward item is required",
        ));
    }
    validate_gate_ids(&app, &body.gate_ids).await?;
    validate_item_ids(&app, &body.item_ids).await?;
    hermes_router_reward::update_task(
        &app.pool,
        id,
        &TaskUpsert {
            code: &existing.code,
            gate_ids: &body.gate_ids,
            title: body.title.trim(),
            description: body.description.trim(),
            starts_at: body.starts_at,
            ends_at: body.ends_at,
            is_enabled: body.is_enabled,
            daily_limit: body.daily_limit,
            total_limit: body.total_limit,
            per_user_limit: body.per_user_limit,
            item_ids: &body.item_ids,
            now: hermes_core_primitives::time::now_epoch(),
        },
    )
    .await
    .map_err(reward_write_error)?;
    Ok(Json(json!({ "ok": true })))
}

async fn admin_delete_task(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
) -> Result<Json<Value>, GatewayError> {
    hermes_router_reward::soft_delete_task(
        &app.pool,
        id,
        hermes_core_primitives::time::now_epoch(),
    )
    .await
    .map_err(reward_write_error)?;
    Ok(Json(json!({ "ok": true })))
}

// ─── 管理面:批量启停/软删(四域共用平台批量件) ─────────────────────────────

async fn admin_batch_tasks(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Json(body): Json<BatchRequest>,
) -> Result<Json<Value>, GatewayError> {
    let (ids, op) = validate_batch(&body, crate::db::settings::batch_limit(&app.pool).await?)?;
    let ids = parse_numeric_ids(ids)?;
    Ok(batch_results!(&app.pool, ids, op, batch_one_task))
}

async fn admin_batch_items(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Json(body): Json<BatchRequest>,
) -> Result<Json<Value>, GatewayError> {
    let (ids, op) = validate_batch(&body, crate::db::settings::batch_limit(&app.pool).await?)?;
    let ids = parse_numeric_ids(ids)?;
    Ok(batch_results!(&app.pool, ids, op, batch_one_item))
}

async fn admin_batch_gates(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Json(body): Json<BatchRequest>,
) -> Result<Json<Value>, GatewayError> {
    let (ids, op) = validate_batch(&body, crate::db::settings::batch_limit(&app.pool).await?)?;
    let ids = parse_numeric_ids(ids)?;
    Ok(batch_results!(&app.pool, ids, op, batch_one_gate))
}

async fn admin_batch_drops(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Json(body): Json<BatchRequest>,
) -> Result<Json<Value>, GatewayError> {
    let (ids, op) = validate_batch(&body, crate::db::settings::batch_limit(&app.pool).await?)?;
    let ids = parse_numeric_ids(ids)?;
    Ok(batch_results!(&app.pool, ids, op, batch_one_drop))
}

async fn batch_one_task(pool: &SqlitePool, id: i64, op: BatchOp) -> Result<(), String> {
    let now = hermes_core_primitives::time::now_epoch();
    match op {
        BatchOp::Enable => hermes_router_reward::set_task_enabled(pool, id, true, now).await,
        BatchOp::Disable => hermes_router_reward::set_task_enabled(pool, id, false, now).await,
        BatchOp::Delete => hermes_router_reward::soft_delete_task(pool, id, now).await,
    }
    .map_err(|e| e.to_string())
}

async fn batch_one_item(pool: &SqlitePool, id: i64, op: BatchOp) -> Result<(), String> {
    let now = hermes_core_primitives::time::now_epoch();
    match op {
        BatchOp::Enable => hermes_router_reward::set_item_enabled(pool, id, true, now).await,
        BatchOp::Disable => hermes_router_reward::set_item_enabled(pool, id, false, now).await,
        BatchOp::Delete => {
            // WO-166 令③:被未软删任务/投放引用的物品禁删(防静默断发卡)。
            if hermes_router_reward::item_in_use(pool, id)
                .await
                .map_err(|e| e.to_string())?
            {
                return Err("reward_item_in_use".into());
            }
            hermes_router_reward::soft_delete_item(pool, id, now).await
        }
    }
    .map_err(|e| e.to_string())
}

async fn batch_one_gate(pool: &SqlitePool, id: i64, op: BatchOp) -> Result<(), String> {
    let now = hermes_core_primitives::time::now_epoch();
    match op {
        BatchOp::Enable => hermes_router_reward::set_gate_enabled(pool, id, true, now).await,
        BatchOp::Disable => hermes_router_reward::set_gate_enabled(pool, id, false, now).await,
        BatchOp::Delete => {
            // WO-166 令③:被未软删任务/投放引用的门槛禁删(防静默放宽/收紧)。
            if hermes_router_reward::gate_in_use(pool, id)
                .await
                .map_err(|e| e.to_string())?
            {
                return Err("reward_gate_in_use".into());
            }
            hermes_router_reward::soft_delete_gate(pool, id, now).await
        }
    }
    .map_err(|e| e.to_string())
}

async fn batch_one_drop(pool: &SqlitePool, id: i64, op: BatchOp) -> Result<(), String> {
    let now = hermes_core_primitives::time::now_epoch();
    match op {
        BatchOp::Enable => hermes_router_reward::set_drop_enabled(pool, id, true, now).await,
        BatchOp::Disable => hermes_router_reward::set_drop_enabled(pool, id, false, now).await,
        BatchOp::Delete => hermes_router_reward::soft_delete_drop(pool, id, now).await,
    }
    .map_err(|e| e.to_string())
}

// ─── 管理面:奖励项 ───────────────────────────────────────────────────────────

async fn admin_list_items(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Query(q): Query<crate::api::params::ListPageQuery>,
) -> Result<Json<Value>, GatewayError> {
    let (limit, offset, page, page_size) = crate::api::params::page_window(&app.pool, &q).await?;
    let (rows, total) =
        hermes_router_reward::list_items_admin(&app.pool, limit, offset, q.q.as_deref())
            .await
            .reward()?;
    let item_models = hermes_router_reward::all_item_models(&app.pool)
        .await
        .reward()?;
    let mut model_ids: Vec<i64> = item_models.values().flatten().copied().collect();
    model_ids.sort_unstable();
    model_ids.dedup();
    let names = reward_evidence::model_names(&app.pool, &model_ids).await?;
    let data: Vec<Value> = rows
        .iter()
        .map(|i| item_json(i, item_models.get(&i.id).map(|v| v.as_slice()), &names))
        .collect();
    Ok(Json(json!({
        "object": "list",
        "data": data,
        "total": total,
        "page": page,
        "page_size": page_size,
    })))
}

async fn admin_create_item(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Json(body): Json<ItemBody>,
) -> Result<Json<Value>, GatewayError> {
    validate_models(&app, &body.model_ids).await?;
    let code = format!("ri_{}", uuid::Uuid::now_v7().simple());
    let id = hermes_router_reward::create_item(
        &app.pool,
        &ItemUpsert {
            code: &code,
            title: body.title.trim(),
            tokens: body.tokens,
            valid_days: body.valid_days,
            is_enabled: body.is_enabled,
            stock_total: body.stock_total,
            model_ids: &body.model_ids,
            now: hermes_core_primitives::time::now_epoch(),
        },
    )
    .await
    .map_err(reward_write_error)?;
    Ok(Json(json!({ "item": { "id": id } })))
}

async fn admin_update_item(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
    Json(body): Json<ItemBody>,
) -> Result<Json<Value>, GatewayError> {
    let existing = hermes_router_reward::get_item(&app.pool, id)
        .await
        .reward()?
        .ok_or_else(|| invalid_config("reward item not found"))?;
    validate_models(&app, &body.model_ids).await?;
    hermes_router_reward::update_item(
        &app.pool,
        id,
        &ItemUpsert {
            code: &existing.code,
            title: body.title.trim(),
            tokens: body.tokens,
            valid_days: body.valid_days,
            is_enabled: body.is_enabled,
            stock_total: body.stock_total,
            model_ids: &body.model_ids,
            now: hermes_core_primitives::time::now_epoch(),
        },
    )
    .await
    .map_err(reward_write_error)?;
    Ok(Json(json!({ "ok": true })))
}

async fn admin_delete_item(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
) -> Result<Json<Value>, GatewayError> {
    if hermes_router_reward::item_in_use(&app.pool, id)
        .await
        .reward()?
    {
        return Err(item_in_use());
    }
    hermes_router_reward::soft_delete_item(
        &app.pool,
        id,
        hermes_core_primitives::time::now_epoch(),
    )
    .await
    .map_err(reward_write_error)?;
    Ok(Json(json!({ "ok": true })))
}

async fn validate_item_ids(app: &BusinessState, ids: &[i64]) -> Result<(), GatewayError> {
    for id in ids {
        let Some(item) = hermes_router_reward::get_item(&app.pool, *id)
            .await
            .reward()?
        else {
            return Err(invalid_config_param(
                "item_ids",
                &format!("reward item {id} does not exist or is deleted"),
            ));
        };
        if item.is_enabled == 0 {
            return Err(invalid_config_param(
                "item_ids",
                &format!("item '{}' is disabled", item.code),
            ));
        }
    }
    Ok(())
}

async fn validate_models(app: &BusinessState, ids: &[i64]) -> Result<(), GatewayError> {
    if ids.is_empty() {
        return Err(invalid_config("at least one model is required"));
    }
    let names = reward_evidence::model_names(&app.pool, ids).await?;
    if names.len() != ids.len() {
        return Err(invalid_model());
    }
    Ok(())
}

async fn admin_model_options(
    State(app): State<BusinessState>,
    _admin: AdminContext,
) -> Result<Json<Value>, GatewayError> {
    let data: Vec<Value> = reward_evidence::model_options(&app.pool)
        .await?
        .into_iter()
        .map(|(id, name, model_tier)| json!({ "id": id, "name": name, "model_tier": model_tier }))
        .collect();
    Ok(Json(
        json!({ "object": "list", "data": data, "total": data.len() }),
    ))
}

// ─── 管理面:门槛 ─────────────────────────────────────────────────────────────

fn gate_json(gate: &RewardGateRow) -> Value {
    json!({
        "id": gate.id,
        "code": gate.code,
        "title": gate.title,
        "description": gate.description,
        "kind": gate.gate_kind,
        "params": serde_json::from_str::<Value>(&gate.params).unwrap_or(Value::Null),
        "is_enabled": gate.is_enabled != 0,
        "created_at": TimeStamp(gate.created_at),
        "updated_at": TimeStamp(gate.updated_at),
    })
}

async fn admin_list_gates(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Query(q): Query<crate::api::params::ListPageQuery>,
) -> Result<Json<Value>, GatewayError> {
    let (limit, offset, page, page_size) = crate::api::params::page_window(&app.pool, &q).await?;
    let (rows, total) =
        hermes_router_reward::list_gates_admin(&app.pool, limit, offset, q.q.as_deref())
            .await
            .reward()?;
    let data: Vec<Value> = rows.iter().map(gate_json).collect();
    Ok(Json(json!({
        "object": "list",
        "data": data,
        "total": total,
        "page": page,
        "page_size": page_size,
    })))
}

async fn admin_create_gate(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Json(body): Json<GateBody>,
) -> Result<Json<Value>, GatewayError> {
    if body.title.trim().is_empty() {
        return Err(invalid_config_param(
            "title",
            "gate title must not be empty",
        ));
    }
    if body.description.trim().is_empty() {
        return Err(invalid_config_param(
            "description",
            "gate description must not be empty",
        ));
    }
    let (kind, params) = normalize_gate(&app, &body.kind, &body.params).await?;
    let code = format!("gt_{}", uuid::Uuid::now_v7().simple());
    let id = hermes_router_reward::create_gate(
        &app.pool,
        &GateUpsert {
            code: &code,
            kind,
            params: &params.to_string(),
            title: body.title.trim(),
            description: body.description.trim(),
            is_enabled: body.is_enabled,
            now: hermes_core_primitives::time::now_epoch(),
        },
    )
    .await
    .map_err(reward_write_error)?;
    Ok(Json(json!({ "gate": { "id": id } })))
}

async fn admin_update_gate(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
    Json(body): Json<GateBody>,
) -> Result<Json<Value>, GatewayError> {
    let existing = hermes_router_reward::get_gate(&app.pool, id)
        .await
        .reward()?
        .ok_or_else(|| invalid_config("reward gate not found"))?;
    if body.title.trim().is_empty() {
        return Err(invalid_config_param(
            "title",
            "gate title must not be empty",
        ));
    }
    if body.description.trim().is_empty() {
        return Err(invalid_config_param(
            "description",
            "gate description must not be empty",
        ));
    }
    let (kind, params) = normalize_gate(&app, &body.kind, &body.params).await?;
    hermes_router_reward::update_gate(
        &app.pool,
        id,
        &GateUpsert {
            code: &existing.code,
            kind,
            params: &params.to_string(),
            title: body.title.trim(),
            description: body.description.trim(),
            is_enabled: body.is_enabled,
            now: hermes_core_primitives::time::now_epoch(),
        },
    )
    .await
    .map_err(reward_write_error)?;
    Ok(Json(json!({ "ok": true })))
}

async fn admin_delete_gate(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
) -> Result<Json<Value>, GatewayError> {
    if hermes_router_reward::gate_in_use(&app.pool, id)
        .await
        .reward()?
    {
        return Err(gate_in_use());
    }
    hermes_router_reward::soft_delete_gate(
        &app.pool,
        id,
        hermes_core_primitives::time::now_epoch(),
    )
    .await
    .map_err(reward_write_error)?;
    Ok(Json(json!({ "ok": true })))
}

// ─── 管理面:投放 ─────────────────────────────────────────────────────────────

async fn admin_list_drops(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Query(q): Query<crate::api::params::ListPageQuery>,
) -> Result<Json<Value>, GatewayError> {
    let (limit, offset, page, page_size) = crate::api::params::page_window(&app.pool, &q).await?;
    let (rows, total) =
        hermes_router_reward::list_drops_admin(&app.pool, limit, offset, q.q.as_deref())
            .await
            .reward()?;
    let item_grants = hermes_router_reward::all_drop_grants(&app.pool)
        .await
        .reward()?;
    let gate_grants = hermes_router_reward::all_drop_gates(&app.pool)
        .await
        .reward()?;
    let (items, _) = hermes_router_reward::list_items_admin(&app.pool, 500, 0, None)
        .await
        .reward()?;
    let items_by_id: HashMap<i64, &RewardItemRow> = items.iter().map(|i| (i.id, i)).collect();
    let (gates, _) = hermes_router_reward::list_gates_admin(&app.pool, 500, 0, None)
        .await
        .reward()?;
    let gates_by_id: HashMap<i64, &RewardGateRow> = gates.iter().map(|g| (g.id, g)).collect();
    let item_models = hermes_router_reward::all_item_models(&app.pool)
        .await
        .reward()?;
    let mut model_ids: Vec<i64> = item_models.values().flatten().copied().collect();
    model_ids.sort_unstable();
    model_ids.dedup();
    let model_names = reward_evidence::model_names(&app.pool, &model_ids).await?;
    let claimed_totals = hermes_router_reward::drop_claimed_totals(&app.pool)
        .await
        .reward()?;
    let data: Vec<Value> = rows
        .iter()
        .map(|d| {
            let item_ids = item_grants.get(&d.id).cloned().unwrap_or_default();
            let gate_ids = gate_grants.get(&d.id).cloned().unwrap_or_default();
            let item_rows: Vec<Value> = item_ids
                .iter()
                .filter_map(|id| items_by_id.get(id).copied())
                .map(|i| {
                    item_json(
                        i,
                        item_models.get(&i.id).map(|v| v.as_slice()),
                        &model_names,
                    )
                })
                .collect();
            let gate_rows: Vec<Value> = gate_ids
                .iter()
                .filter_map(|id| gates_by_id.get(id).copied())
                .map(gate_json)
                .collect();
            json!({
                "id": d.id,
                "code": d.code,
                "title": d.title,
                "description": d.description,
                "starts_at": d.starts_at.map(TimeStamp),
                "ends_at": d.ends_at.map(TimeStamp),
                "daily_limit": d.daily_limit,
                "total_limit": d.total_limit,
                "per_user_limit": d.per_user_limit,
                "claimed_total": claimed_totals.get(&d.id).copied().unwrap_or(0),
                "is_enabled": d.is_enabled != 0,
                "item_ids": item_ids,
                "gate_ids": gate_ids,
                "items": item_rows,
                "gates": gate_rows,
                "created_at": TimeStamp(d.created_at),
                "updated_at": TimeStamp(d.updated_at),
            })
        })
        .collect();
    Ok(Json(json!({
        "object": "list",
        "data": data,
        "total": total,
        "page": page,
        "page_size": page_size,
    })))
}

async fn validate_gate_ids(app: &BusinessState, ids: &[i64]) -> Result<(), GatewayError> {
    for id in ids {
        let Some(gate) = hermes_router_reward::get_gate(&app.pool, *id)
            .await
            .reward()?
        else {
            return Err(invalid_config_param(
                "gate_ids",
                &format!("reward gate {id} does not exist or is deleted"),
            ));
        };
        if gate.is_enabled == 0 {
            return Err(invalid_config_param(
                "gate_ids",
                &format!("gate '{}' is disabled", gate.code),
            ));
        }
    }
    Ok(())
}

async fn admin_create_drop(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Json(body): Json<DropBody>,
) -> Result<Json<Value>, GatewayError> {
    validate_window(body.starts_at, body.ends_at)?;
    validate_daily_limit(body.daily_limit)?;
    validate_limit(body.total_limit, "total_limit")?;
    validate_limit(body.per_user_limit, "per_user_limit")?;
    if body.item_ids.is_empty() {
        return Err(invalid_config_param(
            "item_ids",
            "at least one enabled reward item is required",
        ));
    }
    validate_item_ids(&app, &body.item_ids).await?;
    validate_gate_ids(&app, &body.gate_ids).await?;
    let code = format!("dp_{}", uuid::Uuid::now_v7().simple());
    let id = hermes_router_reward::create_drop(
        &app.pool,
        &DropUpsert {
            code: &code,
            title: body.title.trim(),
            description: body.description.trim(),
            starts_at: body.starts_at,
            ends_at: body.ends_at,
            daily_limit: body.daily_limit,
            total_limit: body.total_limit,
            per_user_limit: body.per_user_limit,
            is_enabled: body.is_enabled,
            item_ids: &body.item_ids,
            gate_ids: &body.gate_ids,
            now: hermes_core_primitives::time::now_epoch(),
        },
    )
    .await
    .map_err(reward_write_error)?;
    Ok(Json(json!({ "drop": { "id": id } })))
}

async fn admin_update_drop(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
    Json(body): Json<DropBody>,
) -> Result<Json<Value>, GatewayError> {
    let existing = hermes_router_reward::get_drop(&app.pool, id)
        .await
        .reward()?
        .ok_or_else(drop_not_found)?;
    validate_window(body.starts_at, body.ends_at)?;
    validate_daily_limit(body.daily_limit)?;
    validate_limit(body.total_limit, "total_limit")?;
    validate_limit(body.per_user_limit, "per_user_limit")?;
    if body.item_ids.is_empty() {
        return Err(invalid_config_param(
            "item_ids",
            "at least one enabled reward item is required",
        ));
    }
    validate_item_ids(&app, &body.item_ids).await?;
    validate_gate_ids(&app, &body.gate_ids).await?;
    hermes_router_reward::update_drop(
        &app.pool,
        id,
        &DropUpsert {
            code: &existing.code,
            title: body.title.trim(),
            description: body.description.trim(),
            starts_at: body.starts_at,
            ends_at: body.ends_at,
            daily_limit: body.daily_limit,
            total_limit: body.total_limit,
            per_user_limit: body.per_user_limit,
            is_enabled: body.is_enabled,
            item_ids: &body.item_ids,
            gate_ids: &body.gate_ids,
            now: hermes_core_primitives::time::now_epoch(),
        },
    )
    .await
    .map_err(reward_write_error)?;
    Ok(Json(json!({ "ok": true })))
}

async fn admin_delete_drop(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
) -> Result<Json<Value>, GatewayError> {
    hermes_router_reward::soft_delete_drop(
        &app.pool,
        id,
        hermes_core_primitives::time::now_epoch(),
    )
    .await
    .map_err(reward_write_error)?;
    Ok(Json(json!({ "ok": true })))
}

// ─── 管理面:台账 ─────────────────────────────────────────────────────────────

async fn admin_list_claims(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Query(q): Query<crate::api::params::ListPageQuery>,
) -> Result<Json<Value>, GatewayError> {
    let (limit, offset, page, page_size) = crate::api::params::page_window(&app.pool, &q).await?;
    let (rows, total) = hermes_router_reward::list_claims_admin(&app.pool, limit, offset)
        .await
        .reward()?;
    let (tasks, _) = hermes_router_reward::list_tasks_admin(&app.pool, 500, 0, None)
        .await
        .reward()?;
    let task_map: HashMap<i64, (String, String)> = tasks
        .into_iter()
        .map(|t| (t.id, (t.code, t.title)))
        .collect();
    let (drops, _) = hermes_router_reward::list_drops_admin(&app.pool, 500, 0, None)
        .await
        .reward()?;
    let drop_map: HashMap<i64, (String, String)> = drops
        .into_iter()
        .map(|d| (d.id, (d.code, d.title)))
        .collect();
    let user_ids: Vec<String> = rows.iter().map(|c| c.user_id.clone()).collect();
    let names = hermes_router_account::store::usernames_for_ids(&app.pool, &user_ids).await?;
    let data: Vec<Value> = rows
        .iter()
        .map(|c| {
            let (source_kind, source_code, source_title) = match (c.task_id, c.drop_id) {
                (Some(id), None) => {
                    let (code, title) = task_map.get(&id).cloned().unwrap_or_default();
                    ("task", Some(code), Some(title))
                }
                (None, Some(id)) => {
                    let (code, title) = drop_map.get(&id).cloned().unwrap_or_default();
                    ("drop", Some(code), Some(title))
                }
                _ => ("unknown", None, None),
            };
            json!({
                "claim_uid": c.claim_uid,
                "user_id": c.user_id,
                "username": names.get(&c.user_id),
                "source_kind": source_kind,
                "task_id": c.task_id,
                "drop_id": c.drop_id,
                "source_code": source_code,
                "source_title": source_title,
                "evidence": serde_json::from_str::<Value>(&c.evidence).unwrap_or(Value::Null),
                "claimed_at": TimeStamp(c.claimed_at),
            })
        })
        .collect();
    Ok(Json(json!({
        "object": "list",
        "data": data,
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
    let (limit, offset, page, page_size) = crate::api::params::page_window(&app.pool, &q).await?;
    let (rows, total) = hermes_router_reward::list_cards_admin(&app.pool, limit, offset)
        .await
        .reward()?;
    let ids: Vec<i64> = rows.iter().map(|c| c.id).collect();
    let models = hermes_router_reward::card_models(&app.pool, &ids)
        .await
        .reward()?;
    let user_ids: Vec<String> = rows.iter().map(|c| c.user_id.clone()).collect();
    let names = hermes_router_account::store::usernames_for_ids(&app.pool, &user_ids).await?;
    let now = hermes_core_primitives::time::now_epoch();
    let data: Vec<Value> = rows
        .iter()
        .map(|c| {
            let mut v = card_json(c, models.get(&c.id), now);
            v["username"] = json!(names.get(&c.user_id));
            v
        })
        .collect();
    Ok(Json(json!({
        "object": "list",
        "data": data,
        "total": total,
        "page": page,
        "page_size": page_size,
    })))
}

// ─── 序列化助手 ──────────────────────────────────────────────────────────────

fn item_json(item: &RewardItemRow, models: Option<&[i64]>, names: &HashMap<i64, String>) -> Value {
    json!({
        "id": item.id,
        "code": item.code,
        "kind": item.item_kind,
        "title": item.title,
        "tokens": item.tokens,
        "valid_days": item.valid_days,
        "stock_total": item.stock_total,
        "stock_used": item.stock_used,
        "stock_remaining": item.stock_total.map(|t| (t - item.stock_used).max(0)),
        "is_enabled": item.is_enabled != 0,
        "models": models.map(|ids| ids.iter().map(|id| json!({
            "id": id,
            "name": names.get(id).cloned().unwrap_or_default(),
        })).collect::<Vec<_>>()).unwrap_or_default(),
        "created_at": TimeStamp(item.created_at),
        "updated_at": TimeStamp(item.updated_at),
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
    v["status"] = json!(card.status(now));
    v["models"] = json!(models
        .map(|ms| ms
            .iter()
            .map(|(id, name)| json!({ "id": id, "name": name }))
            .collect::<Vec<_>>())
        .unwrap_or_default());
    v
}
