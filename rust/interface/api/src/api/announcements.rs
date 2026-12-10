//! 公告通知(第一百一十九次业主令②)。
//!
//! **一套事实、多呈现位**:`announcements`(实体)+ `announcement_reads`
//! (阅读事实)—— 消息中心列表、未读角标、主动弹窗全部读同一份数据与同一条
//! 已读记录;不设第二套「通知」表,也不复用短时 Toast。
//!
//! 语义边界:
//! * **浏览 ≠ 已读**:`first_viewed_at`(首次展示,含弹窗)与 `read_at`(明确阅读
//!   确认)分列;弹窗展示绝不自动置已读;
//! * **发布版本**:`version` 随「再发布」自增,阅读记录按版本存 ⇒ 重发后旧已读
//!   不抑制新通知;
//! * **面向登录用户**(未登录不可见);统计口径 = 登录用户,界面如实标注;
//! * 内容恒为纯文本(前端按段落渲染,零 HTML 注入面)。

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::auth::AuthContext;
use crate::db::announcements::{
    self as repo, AnnouncementInsert, AnnouncementPatch, AnnouncementRow,
};
use crate::BusinessState;
use hermes_router_platform::error::GatewayError;

use super::params::{batch_response, validate_batch, BatchItem, BatchOp, BatchRequest};

const CATEGORIES: [&str; 4] = ["notice", "maintenance", "feature", "security"];
const LEVELS: [&str; 3] = ["normal", "important", "critical"];
const PRESENTATIONS: [&str; 2] = ["center", "popup"];

pub fn admin_routes() -> Router<BusinessState> {
    Router::new()
        .route(
            "/admin/announcements",
            get(list_admin).post(create_announcement),
        )
        .route(
            "/admin/announcements/{uid}",
            get(get_admin)
                .patch(update_announcement)
                .delete(delete_announcement),
        )
        .route("/admin/announcements/{uid}/publish", post(publish))
        .route("/admin/announcements/{uid}/withdraw", post(withdraw))
        .route("/admin/announcements/{uid}/stats", get(stats))
        .route("/admin/announcements/batch", post(batch_delete))
}

pub fn user_routes() -> Router<BusinessState> {
    Router::new()
        .route("/announcements", get(list_mine))
        .route("/announcements/read-all", post(read_all))
        .route("/announcements/{uid}/view", post(mark_viewed))
        .route("/announcements/{uid}/read", post(mark_read))
}

fn now() -> i64 {
    hermes_core_primitives::time::now_epoch()
}

fn new_uid() -> String {
    format!("anc_{}", uuid::Uuid::now_v7())
}

fn bad(msg: &str) -> GatewayError {
    GatewayError::bad_request(msg).with_code("invalid_announcement")
}

fn valid_title(t: &str) -> bool {
    let t = t.trim();
    !t.is_empty() && t.chars().count() <= 200 && !t.chars().any(char::is_control)
}

fn valid_body(b: &str) -> bool {
    let b = b.trim();
    !b.is_empty() && b.chars().count() <= 20_000
}

#[derive(Debug, Deserialize)]
struct AnnouncementBody {
    title: String,
    body: String,
    #[serde(default)]
    category: Option<String>,
    #[serde(default)]
    level: Option<String>,
    #[serde(default)]
    presentation: Option<String>,
    #[serde(default)]
    expires_at: Option<i64>,
}

fn validate(body: &AnnouncementBody) -> Result<(), GatewayError> {
    if !valid_title(&body.title) {
        return Err(bad(
            "title must be 1..=200 characters without control chars",
        ));
    }
    if !valid_body(&body.body) {
        return Err(bad("body must be 1..=20000 characters"));
    }
    for (value, set, name) in [
        (&body.category, &CATEGORIES[..], "category"),
        (&body.level, &LEVELS[..], "level"),
        (&body.presentation, &PRESENTATIONS[..], "presentation"),
    ] {
        if let Some(v) = value.as_deref() {
            if !set.contains(&v) {
                return Err(bad(&format!("{name} must be one of {set:?}")));
            }
        }
    }
    if let Some(exp) = body.expires_at {
        if exp <= now() {
            return Err(bad("expires_at must be in the future"));
        }
    }
    Ok(())
}

/// 管理面行投影(全列;统计另取)。
fn row_json(r: &AnnouncementRow) -> Value {
    json!({
        "id": r.uid,
        "title": r.title,
        "body": r.body,
        "category": r.category,
        "level": r.level,
        "presentation": r.presentation,
        "status": r.status,
        "version": r.version,
        "published_at": r.published_at.map(hermes_core_primitives::time::format_epoch),
        "expires_at": r.expires_at.map(hermes_core_primitives::time::format_epoch),
        "created_at": hermes_core_primitives::time::format_epoch(r.created_at),
        "updated_at": hermes_core_primitives::time::format_epoch(r.updated_at),
    })
}

async fn find(pool: &sqlx::SqlitePool, uid: &str) -> Result<AnnouncementRow, GatewayError> {
    repo::find(pool, uid)
        .await?
        .ok_or_else(GatewayError::admin_not_found)
}

async fn list_admin(
    State(app): State<BusinessState>,
    _admin: crate::auth::AdminContext,
) -> Result<Json<Value>, GatewayError> {
    let rows = repo::list_admin(&app.pool, 500).await?;
    Ok(Json(json!({
        "object": "list",
        "data": rows.iter().map(row_json).collect::<Vec<_>>(),
    })))
}

async fn get_admin(
    State(app): State<BusinessState>,
    _admin: crate::auth::AdminContext,
    Path(uid): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    let row = find(&app.pool, &uid).await?;
    Ok(Json(json!({ "announcement": row_json(&row) })))
}

async fn create_announcement(
    State(app): State<BusinessState>,
    admin: crate::auth::AdminContext,
    Json(body): Json<AnnouncementBody>,
) -> Result<Response, GatewayError> {
    validate(&body)?;
    let uid = new_uid();
    let ts = now();
    repo::insert(
        &app.pool,
        AnnouncementInsert {
            uid: &uid,
            title: body.title.trim(),
            body: body.body.trim(),
            category: body.category.as_deref().unwrap_or("notice"),
            level: body.level.as_deref().unwrap_or("normal"),
            presentation: body.presentation.as_deref().unwrap_or("center"),
            created_by: admin.0.user_id.as_str(),
            now: ts,
        },
    )
    .await?;
    let row = find(&app.pool, &uid).await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "announcement": row_json(&row) })),
    )
        .into_response())
}

async fn update_announcement(
    State(app): State<BusinessState>,
    _admin: crate::auth::AdminContext,
    Path(uid): Path<String>,
    Json(body): Json<AnnouncementBody>,
) -> Result<Json<Value>, GatewayError> {
    validate(&body)?;
    let row = find(&app.pool, &uid).await?;
    // 已发布公告的内容修改 = 新版本(旧版本已读不抑制新通知)
    repo::update(
        &app.pool,
        row.id,
        AnnouncementPatch {
            title: body.title.trim(),
            body: body.body.trim(),
            category: body.category.as_deref().unwrap_or(&row.category),
            level: body.level.as_deref().unwrap_or(&row.level),
            presentation: body.presentation.as_deref().unwrap_or(&row.presentation),
            expires_at: body.expires_at.or(row.expires_at),
            bump_version: row.status == "published",
            now: now(),
        },
    )
    .await?;
    let row = find(&app.pool, &uid).await?;
    Ok(Json(json!({ "announcement": row_json(&row) })))
}

async fn publish(
    State(app): State<BusinessState>,
    _admin: crate::auth::AdminContext,
    Path(uid): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    let row = find(&app.pool, &uid).await?;
    if row.status == "published" {
        return Err(GatewayError::conflict("announcement already published")
            .with_code("announcement_already_published"));
    }
    // 撤回后再发布 = 新版本(重新通知;已读记录按版本存)
    repo::set_status(
        &app.pool,
        row.id,
        "published",
        row.status == "withdrawn",
        Some(now()),
        now(),
    )
    .await?;
    let row = find(&app.pool, &uid).await?;
    Ok(Json(json!({ "announcement": row_json(&row) })))
}

async fn withdraw(
    State(app): State<BusinessState>,
    _admin: crate::auth::AdminContext,
    Path(uid): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    let row = find(&app.pool, &uid).await?;
    if row.status != "published" {
        return Err(GatewayError::conflict("announcement is not published")
            .with_code("announcement_not_published"));
    }
    repo::set_status(&app.pool, row.id, "withdrawn", false, None, now()).await?;
    let row = find(&app.pool, &uid).await?;
    Ok(Json(json!({ "announcement": row_json(&row) })))
}

async fn delete_announcement(
    State(app): State<BusinessState>,
    _admin: crate::auth::AdminContext,
    Path(uid): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    let row = find(&app.pool, &uid).await?;
    repo::delete(&app.pool, row.id).await?;
    Ok(Json(json!({ "deleted": true })))
}

/// POST /admin/announcements/batch:原生批量删除(集合语句;部分成功契约)。
/// 公告 id 是文本 `uid`;不存在/已删的 uid 逐项报 not found,不因单项失败中断整批。
async fn batch_delete(
    State(app): State<BusinessState>,
    _admin: crate::auth::AdminContext,
    Json(body): Json<BatchRequest>,
) -> Result<Json<Value>, GatewayError> {
    let (ids, op) = validate_batch(&body, crate::db::settings::batch_limit(&app.pool).await?)?;
    if op != BatchOp::Delete {
        return Err(GatewayError::bad_request("op must be delete").with_code("batch_op_rejected"));
    }
    let found = repo::ids_by_uids(&app.pool, &ids).await?;
    let found_ids: Vec<i64> = found.iter().map(|(id, _)| *id).collect();
    repo::delete_many(&app.pool, &found_ids).await?;
    let present: std::collections::HashSet<&str> =
        found.iter().map(|(_, uid)| uid.as_str()).collect();
    let results = ids
        .into_iter()
        .map(|uid| {
            let ok = present.contains(uid.as_str());
            BatchItem {
                id: uid.clone(),
                ok,
                error: (!ok).then(|| "not found".to_string()),
            }
        })
        .collect();
    Ok(batch_response(results))
}

/// GET /admin/announcements/{uid}/stats:浏览/阅读情况(登录用户口径)。
async fn stats(
    State(app): State<BusinessState>,
    _admin: crate::auth::AdminContext,
    Path(uid): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    let row = find(&app.pool, &uid).await?;
    let (viewed, read) = repo::stats(&app.pool, row.id, row.version).await?;
    let total_users = repo::user_total(&app.pool).await?;
    Ok(Json(json!({
        // 统计口径 = 登录用户(匿名浏览不落库,不虚报)
        "audience_total": total_users,
        "viewed_users": viewed,
        "read_users": read,
        "version": row.version,
    })))
}

#[derive(Debug, Deserialize)]
struct FeedQuery {
    #[serde(default)]
    limit: Option<i64>,
}

/// 用户可见公告(登录:全部公开 + 登录域;已读标记按当前版本)。
async fn list_mine(
    State(app): State<BusinessState>,
    auth: AuthContext,
    Query(q): Query<FeedQuery>,
) -> Result<Json<Value>, GatewayError> {
    let limit = q.limit.unwrap_or(50).clamp(1, 100);
    let rows = repo::feed(&app.pool, now(), limit).await?;
    let reads = repo::reads_of(&app.pool, auth.user_id.as_str()).await?;
    let read_map: std::collections::HashMap<i64, (i64, Option<i64>)> =
        reads.into_iter().map(|(id, v, at)| (id, (v, at))).collect();
    let mut unread = 0i64;
    let data: Vec<Value> = rows
        .iter()
        .map(|r| {
            let state = read_map.get(&r.id);
            let read = state.is_some_and(|(v, at)| *v == r.version && at.is_some());
            if !read {
                unread += 1;
            }
            json!({
                "id": r.uid,
                "title": r.title,
                "body": r.body,
                "category": r.category,
                "level": r.level,
                "presentation": r.presentation,
                        "version": r.version,
                "published_at": r.published_at.map(hermes_core_primitives::time::format_epoch),
                "expires_at": r.expires_at.map(hermes_core_primitives::time::format_epoch),
                "read": read,
            })
        })
        .collect();
    Ok(Json(json!({
        "object": "list",
        "data": data,
        "unread_count": unread,
        // 统计口径声明:匿名无稳定身份,已读只存设备本地(不参与本计数)
        "counted": "authenticated_users",
    })))
}

/// 首次展示(浏览)事实 —— 幂等;不置已读。
async fn mark_viewed(
    State(app): State<BusinessState>,
    auth: AuthContext,
    Path(uid): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    let row = find(&app.pool, &uid).await?;
    repo::mark_viewed(&app.pool, row.id, auth.user_id.as_str(), row.version, now()).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn mark_read(
    State(app): State<BusinessState>,
    auth: AuthContext,
    Path(uid): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    let row = find(&app.pool, &uid).await?;
    repo::mark_read(&app.pool, row.id, auth.user_id.as_str(), row.version, now()).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn read_all(
    State(app): State<BusinessState>,
    auth: AuthContext,
) -> Result<Json<Value>, GatewayError> {
    let n = repo::read_all(&app.pool, auth.user_id.as_str(), now()).await?;
    Ok(Json(json!({ "marked": n })))
}
