//! 管理端 · 邮箱域名识别规则(UNQUADUNIUM_V1 令④;对标 `model_vendor_rules`)。
//!
//! 业主令④「邮箱识别仅仅负责像客户端、模型厂商一样的规则匹配,不负责具体的有哪些
//! 邮箱」—— 本端点族把域名→提供商从编译期 `match` 闭集改成**可热改的数据规则**;
//! 分布统计(`GET /admin/mail/email-domain-stats`)每次按 priority 序现场匹配。
//!
//! * `GET/POST /admin/email-domain-rules` —— 列 / 增;
//! * `PUT/DELETE /admin/email-domain-rules/{id}` —— 改 / 启停 / 删(一切行等价);
//! * `POST /admin/email-domain-rules/batch-op` —— 批量启停/删除;
//! * `POST /admin/email-domain-rules/restore` —— 补种内置规则(缺名补名)。
//!
//! wire 契约(`match_pattern`):`exact:a.com|b.com` / `suffix:edu.cn` /
//! `contains:mail.`,`,` 分段可混模式,`|` = 多备选。

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::db::email_domain_rules::{self, EmailDomainRuleRow};
use crate::db::now_epoch;
use crate::error::GatewayError;
use crate::PlatformState;
use hermes_router_http_auth::AdminContext;

pub fn routes() -> Router<PlatformState> {
    Router::new()
        .route(
            "/admin/email-domain-rules",
            get(list_rules).post(create_rule),
        )
        .route(
            "/admin/email-domain-rules/{id}",
            patch(update_rule).delete(delete_rule),
        )
        .route("/admin/email-domain-rules/batch-op", post(batch_op_rules))
        .route("/admin/email-domain-rules/restore", post(restore_rules))
}

#[derive(Debug, Deserialize)]
struct RuleBatchRequest {
    ids: Vec<crate::api::params::BatchId>,
    op: String,
}

async fn batch_op_rules(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Json(body): Json<RuleBatchRequest>,
) -> Result<Json<Value>, GatewayError> {
    let limit = crate::db::settings::batch_limit(&app.pool).await?;
    let req = crate::api::params::BatchRequest {
        ids: body.ids,
        op: body.op,
    };
    let (ids, op) = crate::api::params::validate_batch(&req, limit)?;
    use crate::api::params::BatchOp;

    let mut present: Vec<(String, i64)> = Vec::with_capacity(ids.len());
    let mut items: Vec<Value> = Vec::with_capacity(ids.len());
    for id in &ids {
        match id.parse::<i64>() {
            Ok(n) => match email_domain_rules::get(&app.pool, n).await? {
                Some(row) => present.push((id.clone(), row.id)),
                None => items.push(
                    json!({"id": id.to_string(), "ok": false, "error": "resource not found"}),
                ),
            },
            Err(_) => items.push(json!({"id": id.to_string(), "ok": false, "error": "invalid id"})),
        }
    }
    let numeric: Vec<i64> = present.iter().map(|(_, n)| *n).collect();
    let affected = match op {
        BatchOp::Delete => email_domain_rules::delete_many(&app.pool, &numeric).await?,
        BatchOp::Enable | BatchOp::Disable => {
            email_domain_rules::set_active_many(&app.pool, &numeric, op == BatchOp::Enable).await?
        }
    };
    for (id, _) in &present {
        items.push(json!({"id": id, "ok": true}));
    }
    Ok(Json(json!({ "items": items, "affected": affected })))
}

fn public_item(r: &EmailDomainRuleRow) -> Value {
    json!({
        "id": r.id,
        "name": r.name,
        "display_name": r.display_name,
        "match_pattern": r.match_pattern,
        "priority": r.priority,
        "is_active": r.is_active != 0,
        "color": r.color,
        "builtin": r.builtin != 0,
        "created_at": r.created_at,
    })
}

fn validate_pattern(p: &str) -> Result<(), GatewayError> {
    let ok = !p.trim().is_empty()
        && p.trim().split(',').all(|seg| {
            seg.split_once(':').is_some_and(|(m, n)| {
                matches!(m.trim(), "exact" | "suffix" | "contains")
                    && !n.trim().is_empty()
                    && n.split('|').all(|needle| !needle.trim().is_empty())
            })
        });
    if ok {
        Ok(())
    } else {
        Err(GatewayError::bad_request(
            "match_pattern must be comma-separated `exact:<domain>[|<domain>…]` / `suffix:<domain>` / `contains:<needle>` segments",
        )
        .with_code("invalid_email_rule_pattern"))
    }
}

fn validate_name(name: &str) -> Result<(), GatewayError> {
    let ok = (1..=64).contains(&name.len())
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if ok {
        Ok(())
    } else {
        Err(GatewayError::bad_request(
            "name must be 1-64 chars of lowercase ascii letters, digits or '-'",
        )
        .with_code("invalid_email_rule_name"))
    }
}

async fn list_rules(
    State(app): State<PlatformState>,
    _admin: AdminContext,
) -> Result<Json<Value>, GatewayError> {
    let rows = email_domain_rules::list(&app.pool).await?;
    Ok(Json(json!({
        "items": rows.iter().map(public_item).collect::<Vec<_>>(),
    })))
}

#[derive(Debug, Deserialize)]
struct RuleCreate {
    name: String,
    display_name: String,
    match_pattern: String,
    #[serde(default)]
    priority: Option<i64>,
    #[serde(default)]
    color: Option<String>,
}

async fn create_rule(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Json(body): Json<RuleCreate>,
) -> Result<Response, GatewayError> {
    let name = body.name.trim().to_string();
    validate_name(&name)?;
    let display_name = body.display_name.trim();
    if display_name.is_empty() || display_name.chars().count() > 64 {
        return Err(GatewayError::bad_request("display_name must be 1-64 chars")
            .with_code("invalid_email_rule_display"));
    }
    validate_pattern(&body.match_pattern)?;
    let priority = body.priority.unwrap_or(100).clamp(0, 100_000);
    let color = body.color.and_then(|c| {
        let c = c.trim().to_string();
        (!c.is_empty()).then_some(c)
    });
    let Some(row) = email_domain_rules::create(
        &app.pool,
        &name,
        display_name,
        body.match_pattern.trim(),
        priority,
        color.as_deref(),
        false,
        now_epoch().epoch(),
    )
    .await?
    else {
        return Err(
            GatewayError::conflict("email domain rule name already exists")
                .with_code("email_domain_rule_conflict"),
        );
    };
    Ok((
        StatusCode::CREATED,
        Json(json!({ "item": public_item(&row) })),
    )
        .into_response())
}

#[derive(Debug, Deserialize)]
struct RulePatch {
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    match_pattern: Option<String>,
    #[serde(default)]
    priority: Option<i64>,
    #[serde(default)]
    color: Option<Option<String>>,
    #[serde(default)]
    is_active: Option<bool>,
}

async fn update_rule(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
    Json(body): Json<RulePatch>,
) -> Result<Json<Value>, GatewayError> {
    let display_name = body
        .display_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| {
            if s.chars().count() > 64 {
                Err(GatewayError::bad_request("display_name must be 1-64 chars")
                    .with_code("invalid_email_rule_display"))
            } else {
                Ok(s.to_string())
            }
        })
        .transpose()?;
    if let Some(p) = &body.match_pattern {
        validate_pattern(p)?;
    }
    let match_pattern = body.match_pattern.as_deref().map(str::trim);
    let color = body
        .color
        .map(|c| c.map(|c| c.trim().to_string()).filter(|c| !c.is_empty()));
    let Some(row) = email_domain_rules::update(
        &app.pool,
        id,
        display_name.as_deref(),
        match_pattern,
        body.priority.map(|p| p.clamp(0, 100_000)),
        color.as_ref().map(|c| c.as_deref()),
        body.is_active,
    )
    .await?
    else {
        return Err(GatewayError::admin_not_found());
    };
    Ok(Json(json!({ "item": public_item(&row) })))
}

async fn delete_rule(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
) -> Result<Json<Value>, GatewayError> {
    if !email_domain_rules::delete(&app.pool, id).await? {
        return Err(GatewayError::admin_not_found());
    }
    Ok(Json(json!({ "ok": true })))
}

/// POST /admin/email-domain-rules/restore —— 补种内置规则(缺名补名;不覆盖定制)。
async fn restore_rules(
    State(app): State<PlatformState>,
    _admin: AdminContext,
) -> Result<Json<Value>, GatewayError> {
    let created = email_domain_rules::restore_builtins(&app.pool, now_epoch().epoch()).await?;
    Ok(Json(json!({ "created": created })))
}
