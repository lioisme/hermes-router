//! 管理端 · 保留用户名(platform 域,TERRA_V1 D2/VM-03;自 `admin_settings.rs` 摘出)。
//!
//! 群组 = 管理维度、名单 = 强制维度(AURUM_V1 D6/D7;统一小写 NOCASE);内置五组
//! 种子逐组一键添加 + 全局恢复,领域实现 = `account::reserved`(目录单源
//! `BUILTIN_GROUPS`)。作用域 = 注册与自助改名,管理员改资料豁免。
//! 端点路径与出参零变更。
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::error::GatewayError;
use crate::PlatformState;
use hermes_router_http_auth::AdminContext;

/// 通用域路由聚合(TERRA_V1 D2/VM-03;`platform::routes()` 单点 merge)。
pub fn routes() -> Router<PlatformState> {
    Router::new()
        .route(
            "/admin/reserved-groups",
            get(list_reserved_groups).post(create_reserved_group),
        )
        .route(
            "/admin/reserved-groups/restore",
            post(restore_reserved_builtin),
        )
        .route(
            "/admin/reserved-groups/{id}",
            patch(rename_reserved_group).delete(delete_reserved_group),
        )
        .route(
            "/admin/reserved-groups/{id}/seed",
            post(seed_reserved_group),
        )
        .route("/admin/reserved-names", post(create_reserved_name))
        .route("/admin/reserved-names/{name}", delete(delete_reserved_name))
}

// ─── 保留用户名群组(AURUM_V1 D6/D7:群组 = 管理维度,名单 = 强制维度)──────

fn public_reserved_name(n: &hermes_router_account::reserved::NameRow) -> Value {
    json!({
        "name": n.name,
        "group_id": n.group_id,
        "source": n.source,
        "reason": n.reason,
        "created_at": n.created_at,
    })
}

fn public_reserved_group(
    g: &hermes_router_account::reserved::GroupRow,
    names: &[hermes_router_account::reserved::NameRow],
) -> Value {
    json!({
        "id": g.id,
        "name": g.name,
        "is_builtin": g.is_builtin != 0,
        "created_at": g.created_at,
        "names": names.iter().map(public_reserved_name).collect::<Vec<_>>(),
    })
}

/// GET /admin/reserved-groups:组 + 名单全量(组按 id 序,组内名按名称序 R8)。
async fn list_reserved_groups(
    State(app): State<PlatformState>,
    _admin: AdminContext,
) -> Result<Json<Value>, GatewayError> {
    let groups = hermes_router_account::reserved::list_groups(&app.pool).await?;
    Ok(Json(json!({
        "groups": groups
            .iter()
            .map(|(g, names)| public_reserved_group(g, names))
            .collect::<Vec<_>>(),
    })))
}

#[derive(Debug, Deserialize)]
struct ReservedGroupRequest {
    name: String,
}

/// POST /admin/reserved-groups:新建组(NOCASE 重名 409)。
async fn create_reserved_group(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Json(body): Json<ReservedGroupRequest>,
) -> Result<Response, GatewayError> {
    let name = body.name.trim();
    if name.is_empty() || name.chars().count() > 64 {
        return Err(GatewayError::bad_request("group name must be 1-64 chars")
            .with_code("invalid_reserved_group"));
    }
    let Some(g) = hermes_router_account::reserved::create_group(&app.pool, name).await? else {
        return Err(GatewayError::conflict("reserved group already exists")
            .with_code("reserved_group_conflict"));
    };
    Ok((
        StatusCode::CREATED,
        Json(json!({ "group": public_reserved_group(&g, &[]) })),
    )
        .into_response())
}

/// PUT /admin/reserved-groups/{id}:改组名(404 / NOCASE 冲突 409;快照契约)。
async fn rename_reserved_group(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
    Json(body): Json<ReservedGroupRequest>,
) -> Result<Json<Value>, GatewayError> {
    let name = body.name.trim();
    if name.is_empty() || name.chars().count() > 64 {
        return Err(GatewayError::bad_request("group name must be 1-64 chars")
            .with_code("invalid_reserved_group"));
    }
    match hermes_router_account::reserved::rename_group(&app.pool, id, name).await {
        Ok(Some(g)) => Ok(Json(json!({ "group": public_reserved_group(&g, &[]) }))),
        Ok(None) => Err(GatewayError::admin_not_found()),
        Err(e) if crate::db::is_unique_violation(&e) => {
            Err(GatewayError::conflict("reserved group already exists")
                .with_code("reserved_group_conflict"))
        }
        Err(e) => Err(e.into()),
    }
}

/// DELETE /admin/reserved-groups/{id}:删组(级联删名;内置组可删,可经 restore 重现)。
async fn delete_reserved_group(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
) -> Result<Json<Value>, GatewayError> {
    if !hermes_router_account::reserved::delete_group(&app.pool, id).await? {
        return Err(GatewayError::admin_not_found());
    }
    Ok(Json(json!({ "ok": true })))
}

/// POST /admin/reserved-groups/{id}/seed:逐组「一键添加内置」
/// (按组名定位目录成员,幂等补缺失名;非目录组恒 0)。
async fn seed_reserved_group(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
) -> Result<Json<Value>, GatewayError> {
    let exists = hermes_router_account::reserved::list_groups(&app.pool)
        .await?
        .iter()
        .any(|(g, _)| g.id == id);
    if !exists {
        return Err(GatewayError::admin_not_found());
    }
    let added = hermes_router_account::reserved::seed_group(&app.pool, id).await?;
    Ok(Json(json!({ "added": added })))
}

/// POST /admin/reserved-groups/restore:全局「一键恢复内置」
/// (幂等重播目录:缺组建组、缺名补名,已删名重现)。
async fn restore_reserved_builtin(
    State(app): State<PlatformState>,
    _admin: AdminContext,
) -> Result<Json<Value>, GatewayError> {
    let (groups_created, names_added) =
        hermes_router_account::reserved::restore_builtin_pool(&app.pool).await?;
    Ok(Json(
        json!({ "groups_created": groups_created, "names_added": names_added }),
    ))
}

#[derive(Debug, Deserialize)]
struct ReservedNameRequest {
    name: String,
    group_id: i64,
    #[serde(default)]
    reason: Option<String>,
}

/// POST /admin/reserved-names:新增名(归一小写;404 组不存在 / 409 冲突)。
async fn create_reserved_name(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Json(body): Json<ReservedNameRequest>,
) -> Result<Response, GatewayError> {
    let name = body.name.trim();
    if !hermes_router_account::validation::valid_username(name) {
        return Err(
            GatewayError::bad_request("username must be 1-64 chars, no whitespace or '@'")
                .with_code("invalid_username"),
        );
    }
    let group_exists = hermes_router_account::reserved::list_groups(&app.pool)
        .await?
        .iter()
        .any(|(g, _)| g.id == body.group_id);
    if !group_exists {
        return Err(GatewayError::admin_not_found());
    }
    let added = hermes_router_account::reserved::add_name(
        &app.pool,
        name,
        body.group_id,
        body.reason.as_deref().unwrap_or(""),
    )
    .await?;
    if !added {
        return Err(
            GatewayError::conflict("username already reserved").with_code("reserved_name_conflict")
        );
    }
    Ok((StatusCode::CREATED, Json(json!({ "ok": true }))).into_response())
}

/// DELETE /admin/reserved-names/{name}:删除(404 防枚举不适用,管理端)。
async fn delete_reserved_name(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Path(name): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    let removed = hermes_router_account::reserved::remove_name(&app.pool, &name).await?;
    if !removed {
        return Err(GatewayError::admin_not_found());
    }
    Ok(Json(json!({ "ok": true })))
}
