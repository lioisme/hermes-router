//! 对外推理线路治理端点(CHROMA_V1 D4,业主要求④「支持管理员添加、启用、停用」)。
//!
//! 自 STRATUM_V1 D8 的 `PUT /admin/settings {ingress_lines: "多行串"}` 整块替换形态
//! 升格为**单实体 CRUD**:一行 = 一条 origin + 启用位 + 备注 ⇒ 逐线启停可表达。
//! 旧 settings 读写臂与键行已物理退役(零双源 = V8 孤儿键纪律;UNQUADBIUM 令③
//! 随迁移体系终局,搬运钩子退役)。
//!
//! 形状校验/上限复用 `db::settings` 的既有纯函数与常量 ⇒ 不在此重写第二套口径。
//! 稳定码:`invalid_ingress_line` / `too_many_ingress_lines`(四语 `errCodes` 已在册)
//! + 新增 `ingress_line_conflict`(origin 重复)。

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::auth::AdminContext;
use crate::db::{self, ingress_lines, settings};
use crate::BusinessState;
use hermes_router_platform::error::GatewayError;

use super::params::{
    batch_response, parse_numeric_ids, validate_batch, BatchItem, BatchOp, BatchRequest,
};

pub fn routes() -> Router<BusinessState> {
    Router::new()
        .route("/admin/ingress-lines", get(list_lines).post(create_line))
        .route("/admin/ingress-lines/order", patch(reorder_lines))
        .route("/admin/ingress-lines/batch", post(batch_lines))
        .route(
            "/admin/ingress-lines/{id}",
            patch(update_line).delete(delete_line),
        )
}

#[derive(Debug, Deserialize)]
struct CreateRequest {
    origin: String,
    /// 展示名(CHROMIUM_V1 D5/业主 R4;空 = 未起名,呈现层回落 origin)。
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    note: Option<String>,
}

#[derive(Debug, Deserialize)]
struct UpdateRequest {
    /// 三态:缺省 = 不动;值 = 改址(仍受形状与唯一性校验)
    origin: Option<String>,
    is_enabled: Option<bool>,
    /// 三态:缺省 = 不动;空串 = 清空(回落 origin);值 = 覆盖
    name: Option<String>,
    note: Option<String>,
}

/// 全量重排载荷(业主 R4「支持排序」)。`ids` 必须是全集,由 [`reorder_lines`] 校验。
#[derive(Debug, Deserialize)]
struct OrderRequest {
    ids: Vec<i64>,
}

/// 校验 + 归一一体(非法即 400 稳定码;合法返回归一后的 origin)。
fn validated(raw: &str) -> Result<String, GatewayError> {
    let origin = ingress_lines::normalize_origin(raw);
    if settings::is_valid_ingress_line(&origin) {
        Ok(origin)
    } else {
        Err(GatewayError::bad_request(
            "ingress line must be an origin like https://host[:port] (no path, no whitespace)",
        )
        .with_code("invalid_ingress_line"))
    }
}

/// 展示名校验(纯展示字段 ⇒ 只限长度与空白;空串合法 = 未起名)。
/// 稳定码 `invalid_ingress_line_name`(与 origin 的形状码分开:两者修的位置不同)。
fn validated_name(raw: &str) -> Result<String, GatewayError> {
    let name = raw.trim();
    if name.chars().count() > settings::INGRESS_LINE_NAME_MAX {
        let msg = format!(
            "ingress line name accepts at most {} characters",
            settings::INGRESS_LINE_NAME_MAX
        );
        return Err(GatewayError::bad_request(&msg).with_code("invalid_ingress_line_name"));
    }
    Ok(name.to_string())
}

/// 唯一冲突 → 409 稳定码(其余错误归 500;零密文/零内部串外泄)。
fn map_err(e: sqlx::Error) -> GatewayError {
    if db::is_unique_violation(&e) {
        return GatewayError::conflict("ingress line already registered")
            .with_code("ingress_line_conflict");
    }
    GatewayError::server()
}

/// GET /admin/ingress-lines —— 全量清单(含停用行;登记面有上限 ⇒ 不分页)。
async fn list_lines(
    _admin: AdminContext,
    State(app): State<BusinessState>,
) -> Result<Json<Value>, GatewayError> {
    let lines = ingress_lines::list(&app.pool)
        .await
        .map_err(|_| GatewayError::server())?;
    Ok(Json(json!({ "lines": lines, "total": lines.len() })))
}

/// POST /admin/ingress-lines —— 登记一条线路(写完即生效,无需重启)。
async fn create_line(
    _admin: AdminContext,
    State(app): State<BusinessState>,
    Json(body): Json<CreateRequest>,
) -> Result<Response, GatewayError> {
    let origin = validated(&body.origin)?;
    // 上限先查后插:超限整条拒绝,不落「插进去再回滚」的半态。
    let existing = ingress_lines::count(&app.pool)
        .await
        .map_err(|_| GatewayError::server())?;
    // HYDRARGYUM_V1 D4(令① / 审计 L-16):上限从代码常量升为设置键(管理员可管;
    // 超限由「保存失败」改为带上限值的显式拒绝)。
    let max_lines = settings::ingress_lines_max(&app.pool)
        .await
        .map_err(|_| GatewayError::server())?;
    if existing >= max_lines {
        let msg = format!("ingress lines accept at most {max_lines} entries");
        return Err(GatewayError::bad_request(&msg).with_code("too_many_ingress_lines"));
    }
    let name = validated_name(body.name.as_deref().unwrap_or_default())?;
    let note = body.note.unwrap_or_default().trim().to_string();
    let line = ingress_lines::insert(&app.pool, &origin, &name, &note)
        .await
        .map_err(map_err)?;
    app.public_config.invalidate().await;
    Ok((StatusCode::CREATED, Json(json!({ "line": line }))).into_response())
}

/// PUT /admin/ingress-lines/{id} —— 单实体补丁(缺省 = 保留;快照契约 `{line}`)。
async fn update_line(
    _admin: AdminContext,
    State(app): State<BusinessState>,
    Path(id): Path<i64>,
    Json(body): Json<UpdateRequest>,
) -> Result<Json<Value>, GatewayError> {
    let origin = body.origin.as_deref().map(validated).transpose()?;
    let name = body.name.as_deref().map(validated_name).transpose()?;
    let line = ingress_lines::update(
        &app.pool,
        id,
        origin.as_deref(),
        body.is_enabled,
        name.as_deref(),
        body.note.as_deref().map(str::trim),
    )
    .await
    .map_err(map_err)?
    .ok_or_else(GatewayError::admin_not_found)?;
    app.public_config.invalidate().await;
    Ok(Json(json!({ "line": line })))
}

/// PUT /admin/ingress-lines/order —— 全量重排(CHROMIUM_V1 D5,业主 R4「支持排序」)。
///
/// 全集语义:`ids` 必须与现有序号集合**逐一对应**(越集/重复/缺项一律 400)。
/// 为什么不接受「把某条挪一位」的增量:增量在并发下要先读后写,两条请求会互相覆盖;
/// 全集一次事务写完,要么整序生效、要么一条不改。
async fn reorder_lines(
    _admin: AdminContext,
    State(app): State<BusinessState>,
    Json(body): Json<OrderRequest>,
) -> Result<Json<Value>, GatewayError> {
    let current = ingress_lines::list(&app.pool)
        .await
        .map_err(|_| GatewayError::server())?;
    let mut want: Vec<i64> = body.ids.clone();
    want.sort_unstable();
    let mut have: Vec<i64> = current.iter().map(|l| l.id).collect();
    have.sort_unstable();
    if want != have || want.len() != body.ids.len() {
        return Err(GatewayError::bad_request(
            "ingress line order must be a permutation of the existing ids",
        )
        .with_code("invalid_ingress_line_order"));
    }
    let lines = ingress_lines::reorder(&app.pool, &body.ids)
        .await
        .map_err(|_| GatewayError::server())?;
    app.public_config.invalidate().await;
    Ok(Json(json!({ "lines": lines, "total": lines.len() })))
}

/// DELETE /admin/ingress-lines/{id} —— 注销线路(登记面无历史归因 ⇒ 不设守卫)。
async fn delete_line(
    _admin: AdminContext,
    State(app): State<BusinessState>,
    Path(id): Path<i64>,
) -> Result<Json<Value>, GatewayError> {
    if !ingress_lines::delete(&app.pool, id)
        .await
        .map_err(|_| GatewayError::server())?
    {
        return Err(GatewayError::admin_not_found());
    }
    app.public_config.invalidate().await;
    Ok(Json(json!({ "ok": true })))
}

/// POST /admin/ingress-lines/batch:原生批量启停/删除(集合语句;部分成功契约)。
async fn batch_lines(
    _admin: AdminContext,
    State(app): State<BusinessState>,
    Json(body): Json<BatchRequest>,
) -> Result<Json<Value>, GatewayError> {
    let (ids, op) = validate_batch(&body, app.gateway_settings.load().batch_limit)?;
    let numeric = parse_numeric_ids(ids)?;
    let existing = ingress_lines::existing_ids(&app.pool, &numeric).await?;
    let op_str = match op {
        BatchOp::Delete => "delete",
        BatchOp::Enable => "enable",
        BatchOp::Disable => "disable",
    };
    ingress_lines::batch_apply(&app.pool, &numeric, op_str).await?;
    app.public_config.invalidate().await;
    let results = numeric
        .into_iter()
        .map(|id| {
            let ok = existing.contains(&id);
            BatchItem {
                id: id.to_string(),
                ok,
                error: (!ok).then(|| "not found".to_string()),
            }
        })
        .collect();
    Ok(batch_response(results))
}
