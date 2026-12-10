//! 管理端 · 客户端身份白名单(OPAL_V1 D11,第四十三次业主后令⑪;平台域数据治理)。
//!
//! 客户端识别值域 = 识别注册表(DB active 行 ∪ 内置种子;WO-150 T4 起
//! `client_key` 落账列退役,统计/展示键 = UA 原串事实,名称/图标/颜色经
//! 注册表实时投影):管理维护键(名称/呈现名/UA 锚定模式/优先级/展示色/启停),
//! 端点族
//! 写后热重建注册表(同 OAuthRegistry/senders 范式)—— 改 display_name 无需
//! 重启即见新名。`POST .../reclassify` = 可选全量回填(注册表演进后存量归因
//! 刷新,幂等;默认不自动触发)。
//!
//! 内置种子 40 键(闭集 32 具名 + 8 新增)可一键恢复(幂等 upsert,同
//! reserved-groups `/restore` 语义:缺名补名,已存在不覆盖管理员定制)。
//! 快照契约 = 单实体写端点响应恰一顶层键 `{item}`(ATLAS_V1 D3)。
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::db::client_whitelist::{self, WhitelistRow};
use crate::db::now_epoch;
use crate::error::GatewayError;
use hermes_router_http_auth::AdminContext;

/// 白名单批量请求体(与业务面 `BatchOpRequest` 契约同形:ids 双形态 + op)。
#[derive(Debug, serde::Deserialize)]
pub(crate) struct WhitelistBatchRequest {
    pub(crate) ids: Vec<crate::api::params::BatchId>,
    pub(crate) op: String,
}
use crate::PlatformState;

/// 域路由聚合(`platform::routes()` 单点 merge)。
pub fn routes() -> Router<PlatformState> {
    Router::new()
        .route(
            "/admin/client-whitelist",
            get(list_client_whitelist).post(create_client_whitelist),
        )
        .route(
            "/admin/client-whitelist/restore",
            post(restore_client_whitelist),
        )
        .route(
            "/admin/client-whitelist/batch-op",
            post(batch_op_client_whitelist),
        )
        .route(
            "/admin/client-whitelist/{id}",
            patch(update_client_whitelist).delete(delete_client_whitelist),
        )
}

fn public_item(r: &WhitelistRow) -> Value {
    json!({
        "id": r.id,
        "name": r.name,
        "display_name": r.display_name,
        "ua_pattern": r.ua_pattern,
        "priority": r.priority,
        "is_active": r.is_active != 0,
        "color": r.color,
        "builtin": r.builtin != 0,
        "created_at": r.created_at,
    })
}

/// `ua_pattern` 校验(`contains:…` / `prefix:…`,needle 非空;与注册表快照解析
/// 同源 `client_registry::parse_pattern` 语义,400 `invalid_ua_pattern`)。
/// RUBIDIUM_V1 D6:needle 支持 `|` 分隔多枚备选(`contains:a|b` = 任一命中;
/// 空段非法)。与 `client_registry::parse_pattern` 展开语义同源。
fn validate_pattern(p: &str) -> Result<(), GatewayError> {
    let ok = p.trim().split_once(':').is_some_and(|(m, n)| {
        matches!(m.trim(), "contains" | "prefix")
            && !n.trim().is_empty()
            && n.split('|').all(|seg| !seg.trim().is_empty())
    });
    if ok {
        Ok(())
    } else {
        Err(GatewayError::bad_request(
            "ua_pattern must be `contains:<needle>[|<needle>…]` or `prefix:<needle>[|<needle>…]` with non-empty needles",
        )
        .with_code("invalid_ua_pattern"))
    }
}

/// name 键校验(规则 slug 形态:ASCII 小写连字符 slug;WO-150 T4 起仅作规则
/// 身份,不再落 call_logs)。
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
        .with_code("invalid_client_whitelist_name"))
    }
}

/// GET /admin/client-whitelist(priority 序 = 分类先匹配序)。
async fn list_client_whitelist(
    State(app): State<PlatformState>,
    _admin: AdminContext,
) -> Result<Json<Value>, GatewayError> {
    let rows = client_whitelist::list(&app.pool).await?;
    Ok(Json(json!({
        "items": rows.iter().map(public_item).collect::<Vec<_>>(),
    })))
}

#[derive(Debug, Deserialize)]
struct ClientWhitelistCreate {
    name: String,
    display_name: String,
    ua_pattern: String,
    #[serde(default)]
    priority: Option<i64>,
    #[serde(default)]
    color: Option<String>,
}

/// POST /admin/client-whitelist:新建条目(重名 409;写后热重建)。
async fn create_client_whitelist(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Json(body): Json<ClientWhitelistCreate>,
) -> Result<Response, GatewayError> {
    let name = body.name.trim().to_string();
    validate_name(&name)?;
    let display_name = body.display_name.trim();
    if display_name.is_empty() || display_name.chars().count() > 64 {
        return Err(GatewayError::bad_request("display_name must be 1-64 chars")
            .with_code("invalid_client_whitelist_display"));
    }
    validate_pattern(&body.ua_pattern)?;
    let priority = body.priority.unwrap_or(100).clamp(0, 100_000);
    let color = body.color.and_then(|c| {
        let c = c.trim().to_string();
        (!c.is_empty()).then_some(c)
    });
    let Some(row) = client_whitelist::create(
        &app.pool,
        &name,
        display_name,
        body.ua_pattern.trim(),
        priority,
        color.as_deref(),
        false,
        now_epoch().epoch(),
    )
    .await?
    else {
        return Err(
            GatewayError::conflict("client whitelist name already exists")
                .with_code("client_whitelist_conflict"),
        );
    };
    app.client_registry
        .reload_client_registry(&app.pool)
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "item": public_item(&row) })),
    )
        .into_response())
}

#[derive(Debug, Deserialize)]
struct ClientWhitelistPatch {
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    ua_pattern: Option<String>,
    #[serde(default)]
    priority: Option<i64>,
    /// 显式 null = 清色;缺省 = 保留。
    #[serde(default)]
    color: Option<Option<String>>,
    #[serde(default)]
    is_active: Option<bool>,
}

/// PUT /admin/client-whitelist/{id}:单实体补丁(全字段可选;缺省 = 保留;
/// `is_active` = 行级启停)。快照响应 `{item}`(ATLAS_V1 D3)。
async fn update_client_whitelist(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
    Json(body): Json<ClientWhitelistPatch>,
) -> Result<Json<Value>, GatewayError> {
    let display_name = body
        .display_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| {
            if s.chars().count() > 64 {
                Err(GatewayError::bad_request("display_name must be 1-64 chars")
                    .with_code("invalid_client_whitelist_display"))
            } else {
                Ok(s.to_string())
            }
        })
        .transpose()?;
    if let Some(p) = &body.ua_pattern {
        validate_pattern(p)?;
    }
    let ua_pattern = body.ua_pattern.as_deref().map(str::trim);
    let color = body
        .color
        .map(|c| c.map(|c| c.trim().to_string()).filter(|c| !c.is_empty()));
    let Some(row) = client_whitelist::update(
        &app.pool,
        id,
        display_name.as_deref(),
        ua_pattern,
        body.priority.map(|p| p.clamp(0, 100_000)),
        color.as_ref().map(|c| c.as_deref()),
        body.is_active,
    )
    .await?
    else {
        return Err(GatewayError::admin_not_found());
    };
    app.client_registry
        .reload_client_registry(&app.pool)
        .await?;
    Ok(Json(json!({ "item": public_item(&row) })))
}

/// DELETE /admin/client-whitelist/{id}:删除(内置行同律可删,restore 重现)。
async fn delete_client_whitelist(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
) -> Result<Json<Value>, GatewayError> {
    if !client_whitelist::delete(&app.pool, id).await? {
        return Err(GatewayError::admin_not_found());
    }
    app.client_registry
        .reload_client_registry(&app.pool)
        .await?;
    Ok(Json(json!({ "ok": true })))
}

/// STRONTIUM_V1 D10(V368,业主令⑱):批量启停/删除
/// (`POST /admin/client-whitelist/batch-op`;`BatchOpRequest` 基建同源
/// `admin.rs`,ids ≤ settings `batch_limit`)。部分成功契约与 endpoints 族同形:
/// 逐项执行、单项失败不中断;WO-120 令⑦ 后内置行无删除闸(一切行等价,
/// 种子只在表为空时初始化);写后热重建注册表。响应 = `{items, affected}`。
async fn batch_op_client_whitelist(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Json(body): Json<WhitelistBatchRequest>,
) -> Result<Json<Value>, GatewayError> {
    let limit = crate::db::settings::batch_limit(&app.pool).await?;
    // 归一 + 上限校验单源(与业务面 validate_batch 同一函数;BatchRequest 同形)
    let req = crate::api::params::BatchRequest {
        ids: body.ids,
        op: body.op,
    };
    let (ids, op) = crate::api::params::validate_batch(&req, limit)?;
    use crate::api::params::BatchOp;

    // WO-120 令⑦:内置行保护退役 —— 一切行等价,批量删除无 409 前置闸。

    // MOSCOVIUM_V1 D8(令⑧):逐项**诚实**契约 —— 不存在/非数字 id 逐项
    // `ok=false`(旧形 filter_map 静默丢弃仍回 ok=true ⇒ 前端假成功并本地删行)。
    // 存在性预检一次(批量 ≤ batch_limit,逐点 get 可承受;失败项不进 bulk SQL)。
    let mut present: Vec<(String, i64)> = Vec::with_capacity(ids.len());
    let mut items: Vec<Value> = Vec::with_capacity(ids.len());
    for id in &ids {
        match id.parse::<i64>() {
            Ok(n) => match client_whitelist::get(&app.pool, n).await? {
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
        BatchOp::Delete => client_whitelist::delete_many(&app.pool, &numeric).await?,
        BatchOp::Enable | BatchOp::Disable => {
            client_whitelist::set_active_many(&app.pool, &numeric, op == BatchOp::Enable).await?
        }
    };
    // 写后热重建(与单条写端点同律)
    app.client_registry
        .reload_client_registry(&app.pool)
        .await?;
    for (id, _) in &present {
        items.push(json!({"id": id.to_string(), "ok": true}));
    }
    Ok(Json(json!({
        "items": items,
        "affected": affected,
    })))
}

/// POST /admin/client-whitelist/restore:一键恢复内置种子
/// (幂等 upsert,同 reserved-groups `/restore` 语义:缺名补名,已存在不覆盖)。
async fn restore_client_whitelist(
    State(app): State<PlatformState>,
    _admin: AdminContext,
) -> Result<Json<Value>, GatewayError> {
    let mut created = 0u64;
    let base = now_epoch().epoch();
    for (i, (name, display_name, ua_pattern)) in
        client_whitelist::builtin_seed().into_iter().enumerate()
    {
        // created_at 单调(同批插入同秒可区分,排序稳定)
        let now = base + i as i64;
        let (c, _) = client_whitelist::upsert_builtin_pool(
            &app.pool,
            &name,
            &display_name,
            &ua_pattern,
            100,
            now,
        )
        .await?;
        if c {
            created += 1;
        }
    }
    app.client_registry
        .reload_client_registry(&app.pool)
        .await?;
    Ok(Json(json!({ "created": created, "restored": created })))
}
