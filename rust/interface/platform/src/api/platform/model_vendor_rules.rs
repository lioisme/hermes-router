//! 管理端 · 模型厂商识别规则(YTTERBIUM_V1 D3,第六十八次业主令③;
//! 对标 OPAL_V1 D11 `client_whitelist` 形态)。
//!
//! 业主令③「实现模型厂商识别功能,像客户端识别功能一样;每个模型厂商都支持
//! 匹配哪些模型关键字」—— 归类引擎(`shared::modelvendor::classify`)早已在役
//! (归一化链 + 锚定互斥模式表 + 1003 条黄金语料),缺的是**可热改的注册表层**。
//! 本端点族补上与 `client_whitelist` 对等的件:
//!
//! * `GET/POST /admin/model-vendor-rules` —— 列 / 增(自定义 needle);
//! * `PUT/DELETE /admin/model-vendor-rules/{id}` —— 改 / 停启用 / 删
//!   (WO-120 令⑦:内置与用户创建不区分,一切行等价可删);
//! * `POST /admin/usage/reclassify-model-vendors`(既有 OPS 端点,本批复用不另立)
//!   —— 幂等重算存量 `call_logs.model_vendor`
//!   (复用 `LedgerMaintenancePort::reconcile_model_vendor_ext(force=true)`)。
//!
//! 写后**热重建**:规则快照住统计核心(`vendor_registry`),平台零 usage 依赖 ⇒
//! 经 `ClientRegistryPort::reload_vendor_registry`(组合根装配)重建 —— 与
//! `client_whitelist` 写路径同范式:增/改/停用**立即生效**,不待重启、不待再归因。
//! 冷启动/零 active 行回落编译期常量 ⇒ 识别永不空转。
//!
//! wire 契约(match_pattern,与 `vendor_registry::parse_pattern` 同源):
//! `starts:a|b`(起点锚定)/ `dot:c`(任一点段起点)/ `starts:a,dot:b`(同键混合,
//! 编译期 `anthropic` 键即混合形态)⇒ 逗号分段。

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::db::model_vendor_rules::{self, VendorRuleRow};
use crate::db::now_epoch;
use crate::error::GatewayError;
use crate::PlatformState;
use hermes_router_http_auth::AdminContext;

/// 域路由聚合(`platform::routes()` 单点 merge)。
pub fn routes() -> Router<PlatformState> {
    Router::new()
        .route(
            "/admin/model-vendor-rules",
            get(list_model_vendor_rules).post(create_model_vendor_rule),
        )
        .route(
            "/admin/model-vendor-rules/{id}",
            patch(update_model_vendor_rule).delete(delete_model_vendor_rule),
        )
        // BROMINE_V1 D7（令⑧）：批量启停/删除 —— 与 client-whitelist 同律。
        .route(
            "/admin/model-vendor-rules/batch-op",
            post(batch_op_model_vendor_rules),
        )
        // WO-166 令⑥:一键恢复内置种子(与客户端识别同律:缺名补名,不覆盖定制)。
        .route(
            "/admin/model-vendor-rules/restore",
            post(restore_model_vendor_rules),
        )
}

/// `POST /admin/model-vendor-rules/restore` —— 一键恢复内置种子。
///
/// 语义与 `client-whitelist/restore` 逐字同律:幂等 upsert,缺名补名,
/// 已存在(含管理员改名/停用)不覆盖;写后热重建厂商注册表。
async fn restore_model_vendor_rules(
    State(app): State<PlatformState>,
    _admin: AdminContext,
) -> Result<Json<Value>, GatewayError> {
    let mut created = 0u64;
    let base = now_epoch().epoch();
    for (i, (name, display_name, match_pattern)) in
        model_vendor_rules::builtin_seed().into_iter().enumerate()
    {
        let (c, _) = model_vendor_rules::upsert_builtin_pool(
            &app.pool,
            &name,
            &display_name,
            &match_pattern,
            100,
            base + i as i64,
        )
        .await?;
        if c {
            created += 1;
        }
    }
    app.client_registry
        .reload_vendor_registry(&app.pool)
        .await?;
    Ok(Json(json!({ "created": created, "restored": created })))
}

/// 批量请求体（`BatchId` 双形态：数字 / 字符串；`op` ∈ enable|disable|delete）。
#[derive(Debug, Deserialize)]
struct VendorRuleBatchRequest {
    ids: Vec<crate::api::params::BatchId>,
    op: String,
}

/// `POST /admin/model-vendor-rules/batch-op` —— 批量启停/删除。
///
/// 契约（§9.2）：上限 = settings `batch_limit`；空 ids / 非法 op → 400
/// `batch_op_rejected`；逐项执行、单项失败不中断(WO-120 令⑦ 后内置行无删除闸)。
/// 写后与单条端点同律热重建厂商注册表。
async fn batch_op_model_vendor_rules(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Json(body): Json<VendorRuleBatchRequest>,
) -> Result<Json<Value>, GatewayError> {
    let limit = crate::db::settings::batch_limit(&app.pool).await?;
    let req = crate::api::params::BatchRequest {
        ids: body.ids,
        op: body.op,
    };
    let (ids, op) = crate::api::params::validate_batch(&req, limit)?;
    use crate::api::params::BatchOp;

    // WO-120 令⑦:内置行保护退役 —— 一切行等价,批量删除无 409 前置闸。

    // MOSCOVIUM_V1 D8(令⑧):逐项诚实契约(不存在/非数字 id = ok:false;
    // 旧形静默丢弃仍回 ok:true ⇒ 前端假成功)。
    let mut present: Vec<(String, i64)> = Vec::with_capacity(ids.len());
    let mut items: Vec<Value> = Vec::with_capacity(ids.len());
    for id in &ids {
        match id.parse::<i64>() {
            Ok(n) => match model_vendor_rules::get(&app.pool, n).await? {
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
        BatchOp::Delete => model_vendor_rules::delete_many(&app.pool, &numeric).await?,
        BatchOp::Enable | BatchOp::Disable => {
            model_vendor_rules::set_active_many(&app.pool, &numeric, op == BatchOp::Enable).await?
        }
    };
    app.client_registry
        .reload_vendor_registry(&app.pool)
        .await?;
    for (id, _) in &present {
        items.push(json!({"id": id, "ok": true}));
    }
    Ok(Json(json!({
        "items": items,
        "affected": affected,
    })))
}

fn public_item(r: &VendorRuleRow) -> Value {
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

/// `match_pattern` 校验(与 `vendor_registry::parse_pattern` 同源语义,逐段
/// `{mode}:{needle1[|needle2…]}`;`,` 分段支持同键混合锚定)。
fn validate_pattern(p: &str) -> Result<(), GatewayError> {
    let segs: Vec<&str> = p.trim().split(',').collect();
    let ok = !segs.is_empty()
        && segs.iter().all(|seg| {
            seg.split_once(':').is_some_and(|(m, n)| {
                matches!(m.trim(), "starts" | "dot")
                    && !n.trim().is_empty()
                    && n.split('|').all(|seg| !seg.trim().is_empty())
            })
        });
    if ok {
        Ok(())
    } else {
        Err(GatewayError::bad_request(
            "match_pattern must be comma-separated `starts:<needle>[|<needle>…]` / `dot:<needle>[|<needle>…]` segments",
        )
        .with_code("invalid_match_pattern"))
    }
}

/// name 键校验(`call_logs.model_vendor` 落值形态 = ModelVendor 闭集键:
/// ASCII 小写 + 连字符 slug)。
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
        .with_code("invalid_vendor_rule_name"))
    }
}

/// GET /admin/model-vendor-rules(priority 序 = 分类先匹配序)。
async fn list_model_vendor_rules(
    State(app): State<PlatformState>,
    _admin: AdminContext,
) -> Result<Json<Value>, GatewayError> {
    let rows = model_vendor_rules::list(&app.pool).await?;
    Ok(Json(json!({
        "items": rows.iter().map(public_item).collect::<Vec<_>>(),
    })))
}

#[derive(Debug, Deserialize)]
struct VendorRuleCreate {
    name: String,
    display_name: String,
    match_pattern: String,
    #[serde(default)]
    priority: Option<i64>,
    #[serde(default)]
    color: Option<String>,
}

/// POST /admin/model-vendor-rules:新建自定义规则(重名 409)。
async fn create_model_vendor_rule(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Json(body): Json<VendorRuleCreate>,
) -> Result<Response, GatewayError> {
    let name = body.name.trim().to_string();
    validate_name(&name)?;
    let display_name = body.display_name.trim();
    if display_name.is_empty() || display_name.chars().count() > 64 {
        return Err(GatewayError::bad_request("display_name must be 1-64 chars")
            .with_code("invalid_vendor_rule_display"));
    }
    validate_pattern(&body.match_pattern)?;
    let priority = body.priority.unwrap_or(100).clamp(0, 100_000);
    let color = body.color.and_then(|c| {
        let c = c.trim().to_string();
        (!c.is_empty()).then_some(c)
    });
    let Some(row) = model_vendor_rules::create(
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
            GatewayError::conflict("model vendor rule name already exists")
                .with_code("model_vendor_rule_conflict"),
        );
    };
    app.client_registry
        .reload_vendor_registry(&app.pool)
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "item": public_item(&row) })),
    )
        .into_response())
}

#[derive(Debug, Deserialize)]
struct VendorRulePatch {
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    match_pattern: Option<String>,
    #[serde(default)]
    priority: Option<i64>,
    /// 显式 null = 清色;缺省 = 保留。
    #[serde(default)]
    color: Option<Option<String>>,
    #[serde(default)]
    is_active: Option<bool>,
}

/// PUT /admin/model-vendor-rules/{id}:单实体补丁(全字段可选;缺省 = 保留;
/// `is_active` = 行级启停;停用即该 needle 不再命中)。
async fn update_model_vendor_rule(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
    Json(body): Json<VendorRulePatch>,
) -> Result<Json<Value>, GatewayError> {
    let display_name = body
        .display_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| {
            if s.chars().count() > 64 {
                Err(GatewayError::bad_request("display_name must be 1-64 chars")
                    .with_code("invalid_vendor_rule_display"))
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
    let Some(row) = model_vendor_rules::update(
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
    app.client_registry
        .reload_vendor_registry(&app.pool)
        .await?;
    Ok(Json(json!({ "item": public_item(&row) })))
}

/// DELETE /admin/model-vendor-rules/{id}(WO-120 令⑦:内置与用户创建不区分)。
///
/// 判据改判:识别白名单一切行等价可删(种子只在表为空时初始化,删了不会自动
/// 重现);旧形 409 `model_vendor_rule_builtin` 保护退役。
async fn delete_model_vendor_rule(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
) -> Result<Json<Value>, GatewayError> {
    if model_vendor_rules::get(&app.pool, id).await?.is_none() {
        return Err(GatewayError::admin_not_found());
    }
    if !model_vendor_rules::delete(&app.pool, id).await? {
        return Err(GatewayError::admin_not_found());
    }
    app.client_registry
        .reload_vendor_registry(&app.pool)
        .await?;
    Ok(Json(json!({ "ok": true })))
}
