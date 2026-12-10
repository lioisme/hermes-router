//! 管理端 · 邮件域(platform 域,TERRA_V1 D2/VM-03;自 `admin_settings.rs` 摘出)。
//!
//! 发件邮箱池(PORTAL_V3 D9:AES-256-GCM 密文入库、AAD `hermes-router:mailsender:{id}`、
//! 写后热重建发送池、同步测试信)+ 邮件素材集与槽位(ORBIT_V1 D3)+ 场景绑定与内置
//! 主题(GRANITE_V1 D6/D7)+ 主题治理(PRISM_V1 D7)。领域实现 = `account::{mailer,
//! templates, senders}`(平台套件),本文件只做呈现与治理。
//! 端点路径、出参形状与稳定码与搬迁前逐字节相同(纯文件归口,零行为变化)。
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::api::params::{
    batch_response, parse_numeric_ids, validate_batch, BatchItem, BatchOp, BatchRequest,
};
use crate::db::{mail_senders, mail_templates};
use crate::error::GatewayError;
use crate::PlatformState;
use hermes_router_http_auth::AdminContext;

/// 通用域路由聚合(TERRA_V1 D2/VM-03;`platform::routes()` 单点 merge)。
pub fn routes() -> Router<PlatformState> {
    Router::new()
        .route("/admin/mail-senders", get(list_senders).post(create_sender))
        .route(
            "/admin/mail-senders/{id}",
            patch(update_sender).delete(delete_sender),
        )
        .route("/admin/mail-senders/batch", post(batch_senders))
        .route("/admin/mail-senders/{id}/test", post(test_sender))
        // TERRA_V1 D3/VM-04:投递记录与死信只读面 + 手动终态清理
        // (载荷密文永不下发 —— 行形状见 mail_outbox::OutboxRow)
        .route("/admin/mail-outbox", get(list_mail_outbox))
        .route("/admin/mail-outbox/purge", delete(purge_mail_outbox))
        // UNTRISEPTIUM_V1 令④:邮箱域名分布(识别管理「邮箱识别」与邮件中心
        // 「邮箱分布」图表同源同数)
        .route("/admin/mail/email-domain-stats", get(email_domain_stats))
        // ORBIT_V1 D3:邮件模板集(快照契约 D3;写后热重建覆盖快照)
        .route(
            "/admin/mail-template-sets",
            get(list_template_sets).post(create_template_set),
        )
        .route(
            "/admin/mail-template-sets/{id}",
            get(get_template_set)
                .patch(update_template_set)
                .delete(delete_template_set),
        )
        .route(
            "/admin/mail-template-sets/{id}/templates",
            patch(upsert_template_slot),
        )
        .route(
            "/admin/mail-template-sets/{id}/preview",
            post(preview_template_set),
        )
        .route(
            "/admin/mail-template-sets/{id}/test",
            post(test_template_set),
        )
        // GRANITE_V1 D7:场景级模板绑定(单活 activate/deactivate 退役)
        .route(
            "/admin/mail-template-bindings",
            get(list_mail_bindings).patch(put_mail_binding),
        )
        // PRISM_V1 D7:一键恢复内置(全场景重绑缺省主题)
        .route(
            "/admin/mail-template-bindings/restore",
            patch(restore_mail_bindings),
        )
        // GRANITE_V1 D6:内置主题库(清单 + 主题预览)
        .route("/admin/mail-themes", get(list_mail_themes))
        .route(
            "/admin/mail-themes/{theme}/preview",
            post(preview_mail_theme),
        )
        // PRISM_V1 D7:内置主题查看(6 槽样例渲染)+ 一键实例化为自定义集
        .route(
            "/admin/mail-themes/{theme}/content",
            get(theme_mail_content),
        )
        .route(
            "/admin/mail-themes/{theme}/instantiate",
            post(instantiate_mail_theme),
        )
        // ZENITH_V1 D6:密钥明文回看(编辑态显示原文;503 fail-closed)
        .route(
            "/admin/mail-senders/{id}/reveal",
            get(reveal_sender_password),
        )
}

// ─── 发件邮箱池 ─────────────────────────────────────────────────────────────

fn sender_public(row: &mail_senders::MailSenderRow) -> Value {
    // 密码不出库:无 hint 字段,仅回显非敏感位
    json!({
        "id": row.id,
        "label": row.label,
        "host": row.host,
        "port": row.port,
        "username": row.username,
        "from_address": row.from_address,
        "tls": row.tls,
        "is_enabled": row.is_enabled != 0,
        "created_at": row.created_at,
        "updated_at": row.updated_at,
    })
}

#[derive(Debug, Deserialize)]
struct SenderRequest {
    /// PINNACLE_V1 D6·F4:PATCH 三态(缺省 = 保留原值;创建态必填项由
    /// `validate(creating)` 强制)—— 行级启停 `{is_enabled}` 单键补丁可达,
    /// 与凭据/平台模型 PATCH 口径收敛(旧「编辑必回发全字段」形态退役)。
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    host: Option<String>,
    #[serde(default)]
    port: Option<u16>,
    #[serde(default)]
    username: Option<String>,
    /// 创建态必填;编辑态缺省/空 = 保留原密文(D9)
    #[serde(default)]
    password: Option<String>,
    #[serde(default)]
    from_address: Option<String>,
    /// "none" | "starttls"(缺省) | "tls"
    #[serde(default)]
    tls: Option<String>,
    #[serde(default)]
    is_enabled: Option<bool>,
}

impl SenderRequest {
    /// 形态校验:提供才校验;创建态 label/host/username/from_address/password 必填。
    fn validate(&self, creating: bool) -> Result<(), GatewayError> {
        let missing_on_create =
            |v: &Option<String>| creating && v.as_ref().is_none_or(|s| s.trim().is_empty());
        if missing_on_create(&self.label) {
            return Err(
                GatewayError::bad_request("label is required").with_code("invalid_mail_sender")
            );
        }
        if let Some(label) = self.label.as_deref() {
            if label.trim().is_empty() || label.trim().chars().count() > 64 {
                return Err(GatewayError::bad_request("label must be 1-64 chars")
                    .with_code("invalid_mail_sender"));
            }
        }
        for (field, value) in [
            ("host", &self.host),
            ("username", &self.username),
            ("from_address", &self.from_address),
        ] {
            if missing_on_create(value) {
                return Err(
                    GatewayError::bad_request(&format!("{field} is required on create"))
                        .with_code("invalid_mail_sender"),
                );
            }
            if let Some(v) = value.as_deref() {
                if v.trim().is_empty() {
                    return Err(
                        GatewayError::bad_request(&format!("{field} must not be empty"))
                            .with_code("invalid_mail_sender"),
                    );
                }
            }
        }
        if creating && self.password.as_deref().unwrap_or("").is_empty() {
            return Err(
                GatewayError::bad_request("password is required").with_code("invalid_mail_sender")
            );
        }
        if let Some(tls) = self.tls.as_deref() {
            if hermes_router_account::senders::parse_tls(tls).is_none() {
                return Err(
                    GatewayError::bad_request("tls must be none, starttls or tls")
                        .with_code("invalid_mail_sender"),
                );
            }
        }
        Ok(())
    }
}

/// GET /admin/mail-senders:全部发件账号(密码不出库)。
async fn list_senders(
    State(app): State<PlatformState>,
    _admin: AdminContext,
) -> Result<Json<Value>, GatewayError> {
    let rows = mail_senders::list(&app.pool).await?;
    Ok(Json(json!({
        "senders": rows.iter().map(sender_public).collect::<Vec<_>>(),
    })))
}

/// POST /admin/mail-senders:新增发件账号(密码必填;写后热重建池)。
async fn create_sender(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Json(body): Json<SenderRequest>,
) -> Result<Response, GatewayError> {
    body.validate(true)?;
    let secret_snapshot = app.master_secret.read().clone();
    if secret_snapshot.is_empty() {
        return Err(secret_unavailable());
    }
    let row = mail_senders::create(
        &app.pool,
        body.label.as_deref().unwrap_or_default().trim(),
        body.host.as_deref().unwrap_or_default().trim(),
        body.port.unwrap_or(587) as i64,
        body.username.as_deref().unwrap_or_default().trim(),
        body.password.as_deref().unwrap_or_default(),
        body.from_address.as_deref().unwrap_or_default().trim(),
        body.tls.as_deref().unwrap_or("starttls"),
        body.is_enabled.unwrap_or(true),
        secret_snapshot.as_str(),
        crate::db::now_epoch(),
    )
    .await?;
    drop(secret_snapshot);
    reload_pool_quietly(&app).await;
    tracing::info!(sender_id = row.id, "mail sender created; pool reloaded");
    Ok((
        StatusCode::CREATED,
        Json(json!({ "sender": sender_public(&row) })),
    )
        .into_response())
}

/// PUT /admin/mail-senders/{id}:编辑(密码缺省/空 = 保留原密文;写后热重建池)。
async fn update_sender(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
    Json(body): Json<SenderRequest>,
) -> Result<Json<Value>, GatewayError> {
    let update_secret_snapshot = app.master_secret.read().clone();
    body.validate(false)?;
    let existing = mail_senders::get(&app.pool, id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    let row = mail_senders::update(
        &app.pool,
        id,
        // PATCH 缺省 = 保留原值(单键 `{is_enabled}` 启停补丁体可达;F4 收敛)
        body.label
            .as_deref()
            .map(str::trim)
            .unwrap_or(&existing.label),
        body.host
            .as_deref()
            .map(str::trim)
            .unwrap_or(&existing.host),
        body.port.unwrap_or(existing.port as u16) as i64,
        body.username
            .as_deref()
            .map(str::trim)
            .unwrap_or(&existing.username),
        // 密码语义:Some(非空) = 重写加密;None/空 = 保留原密文(D9)
        body.password.as_deref().filter(|p| !p.is_empty()),
        body.from_address
            .as_deref()
            .map(str::trim)
            .unwrap_or(&existing.from_address),
        body.tls.as_deref().unwrap_or(&existing.tls),
        body.is_enabled.unwrap_or(existing.is_enabled != 0),
        &update_secret_snapshot,
        crate::db::now_epoch(),
    )
    .await?
    .ok_or_else(GatewayError::admin_not_found)?;
    reload_pool_quietly(&app).await;
    tracing::info!(sender_id = id, "mail sender updated; pool reloaded");
    Ok(Json(json!({ "sender": sender_public(&row) })))
}

/// GET /admin/mail-senders/{id}/reveal:密码明文回看(ZENITH_V1 D6:编辑态
/// 显示原文;主密钥缺失/解密失败 503 fail-closed,与渠道凭据 reveal 同款)。
async fn reveal_sender_password(
    State(app): State<PlatformState>,
    admin: AdminContext,
    ip: hermes_router_http_auth::ClientIp,
    Path(id): Path<i64>,
) -> Result<Json<Value>, GatewayError> {
    let row = mail_senders::get(&app.pool, id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    let Some(password) = mail_senders::reveal_password(&row, &app.master_secret.read().clone())
    else {
        return Err(GatewayError::service_unavailable(
            "mail sender password cannot be decrypted (master secret missing or changed)",
        )
        .with_code("secret_unavailable"));
    };
    tracing::info!(sender_id = id, "mail sender password revealed (admin)");
    // TG06/D5(F1):GET 型 reveal 落持久审计(中间件只覆盖非 GET;同 provider_credentials 口径)
    if let Err(e) = hermes_router_account::admin_events::record(
        &app.pool,
        &admin.0.user_id,
        "GET",
        &format!("/admin/mail-senders/{id}/reveal"),
        &ip.0,
    )
    .await
    {
        tracing::error!(error = %e, sender_id = id, "mail sender reveal audit failed");
    }
    Ok(Json(json!({ "password": password })))
}

/// DELETE /admin/mail-senders/{id}:删除(池可空 = 邮件功能 503 非错误态;
/// 写后热重建池)。
async fn delete_sender(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
) -> Result<Json<Value>, GatewayError> {
    let deleted = mail_senders::delete(&app.pool, id).await?;
    if !deleted {
        return Err(GatewayError::admin_not_found());
    }
    reload_pool_quietly(&app).await;
    tracing::info!(sender_id = id, "mail sender deleted; pool reloaded");
    Ok(Json(json!({ "ok": true })))
}

/// POST /admin/mail-senders/batch:原生批量启停/删除(集合语句,单次池重载)。
/// 部分成功契约与 `params::{BatchRequest,BatchItem}` 同源;缺失 id 逐项报 not found。
async fn batch_senders(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Json(body): Json<BatchRequest>,
) -> Result<Json<Value>, GatewayError> {
    let (ids, op) = validate_batch(&body, crate::db::settings::batch_limit(&app.pool).await?)?;
    let numeric = parse_numeric_ids(ids)?;
    let op_str = match op {
        BatchOp::Delete => "delete",
        BatchOp::Enable => "enable",
        BatchOp::Disable => "disable",
    };
    let existing = crate::db::mail_senders_batch::existing_ids(&app.pool, &numeric).await?;
    crate::db::mail_senders_batch::apply(&app.pool, &numeric, op_str).await?;
    if op == BatchOp::Delete && numeric.iter().any(|id| existing.contains(id)) {
        reload_pool_quietly(&app).await;
        tracing::info!(
            count = numeric.len(),
            "mail senders batch-deleted; pool reloaded"
        );
    }
    let results = numeric
        .into_iter()
        .map(|id| BatchItem {
            id: id.to_string(),
            ok: existing.contains(&id),
            error: (!existing.contains(&id)).then(|| "not found".to_string()),
        })
        .collect();
    Ok(batch_response(results))
}

/// POST /admin/mail-senders/{id}/test:同步发测试信(`?to=` 可选,缺省自发自收)。
/// 失败 → 502 `email_send_failed` + 上游摘要(不含密码/收件人)。
async fn test_sender(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
    axum::extract::Query(q): axum::extract::Query<TestSenderQuery>,
) -> Result<Json<Value>, GatewayError> {
    let row = mail_senders::get(&app.pool, id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    let Some(account) = mail_senders::row_to_account(&row, &app.master_secret.read().clone())
    else {
        return Err(GatewayError::service_unavailable(
            "mail sender credentials cannot be decrypted (master secret missing or changed)",
        )
        .with_code("secret_unavailable"));
    };
    let to =
        q.to.filter(|t| !t.trim().is_empty())
            .unwrap_or_else(|| row.from_address.clone());
    // PINNACLE_V1 D1:品牌参数化;OBSIDIAN_V1 D5:预置不可读 = 500(旧
    // `unwrap_or(BRAND_NAME_DEFAULT)` 兜底已删,与 924/973/1097 同纪律)
    let brand = crate::db::settings::brand_name(&app.pool).await?;
    let mail = hermes_router_mailer::test_mail(to.trim(), &brand);
    let pool = hermes_router_mailer::SenderPool::empty();
    pool.rebuild(vec![account]).await;
    match pool.send(mail).await {
        Ok(via) => {
            tracing::info!(sender_id = id, "mail sender test ok");
            Ok(Json(json!({ "ok": true, "via": via.sender_label })))
        }
        Err(e) => {
            tracing::warn!(sender_id = id, error = %e, "mail sender test failed");
            Err(GatewayError::bad_gateway(&truncate_err(&e.to_string()))
                .with_code("email_send_failed"))
        }
    }
}

#[derive(Debug, Deserialize, Default)]
struct TestSenderQuery {
    #[serde(default)]
    to: Option<String>,
}

/// MENDELEVIUM_V1 D6(MD-33):字符截断单源 = [`crate::utils::truncate`]
/// (平台侧唯一实现;此处只固定业务上限 200)。
fn truncate_err(s: &str) -> String {
    crate::utils::truncate(s, 200)
}

/// 主密钥缺失统一 503 fail-closed(与 keys::secret_unavailable 同语义域)。
fn secret_unavailable() -> GatewayError {
    GatewayError::new(
        axum::http::StatusCode::SERVICE_UNAVAILABLE,
        crate::error::ApiError::new(
            "Server master secret is unavailable; mail sender credentials cannot be stored.",
            crate::error::ERROR_TYPE_SERVER,
        )
        .with_code("secret_unavailable"),
    )
}

// ─── 投递记录与死信(TERRA_V1 D3/VM-04;mail_outbox 的只读管理面)────────────

/// outbox 仓储错误 → 网关错误:DB 腿走通用 500 映射,其余(载荷/配置)不外泄细节。
fn outbox_error(e: hermes_router_account::AccountError) -> GatewayError {
    match e {
        hermes_router_account::AccountError::Db(e) => GatewayError::from(e),
        _ => GatewayError::server(),
    }
}

#[derive(Debug, Deserialize)]
struct OutboxQuery {
    /// 闭集 `queued|sent|dead`(越集 400,禁把用户串拼进 SQL)
    status: Option<String>,
    page: Option<i64>,
    page_size: Option<i64>,
}

/// `GET /admin/mail-outbox` —— 投递记录分页(倒序 = 新问题先行)+ 三态计数。
/// 零载荷字段:验证码明文只在密文里,本面不解密。
async fn list_mail_outbox(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Query(q): Query<OutboxQuery>,
) -> Result<Json<Value>, GatewayError> {
    if let Some(st) = q.status.as_deref() {
        if !hermes_router_account::mail_outbox::STATUSES.contains(&st) {
            return Err(
                GatewayError::bad_request("status must be queued, sent or dead")
                    .with_code("invalid_mail_outbox_status"),
            );
        }
    }
    let page = hermes_core_data::clamp_page_depth(q.page.unwrap_or(1));
    let page_size = crate::db::settings::clamp_page_size(&app.pool, q.page_size).await?;
    let (rows, total) = hermes_router_account::mail_outbox::list_paged(
        &app.pool,
        q.status.as_deref(),
        page_size,
        (page - 1) * page_size,
    )
    .await
    .map_err(outbox_error)?;
    let counts: Vec<Value> = hermes_router_account::mail_outbox::counts(&app.pool)
        .await
        .map_err(outbox_error)?
        .into_iter()
        .map(|(status, n)| json!({ "status": status, "count": n }))
        .collect();
    // V2:行内时间是 epoch 整数列,**出参必须经序列化边界派生 RFC3339**
    // (`OutboxRow` 故意不派生 Serialize —— 行形状一旦可直接序列化,
    //  加一个裸列就等于把它塞进出参;派生在这里逐字段显式写)
    // UNTRISEPTIUM_V1 令⑤:+ to_addr/from_addr(明文运维元数据;旧行 NULL)。
    let outbox: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            json!({
                "id": r.id,
                "status": r.status,
                "attempts": r.attempts,
                "last_error": r.last_error,
                "created_at": hermes_core_primitives::time::format_epoch(r.created_at),
                "next_attempt_at": hermes_core_primitives::time::format_epoch(r.next_attempt_at),
                "sent_at": r.sent_at.map(hermes_core_primitives::time::format_epoch),
                "to_addr": r.to_addr,
                "from_addr": r.from_addr,
            })
        })
        .collect();
    Ok(Json(json!({
        "outbox": outbox,
        "counts": counts,
        "total": total,
        "page": page,
        "page_size": page_size,
        "retain_secs": hermes_router_account::mail_outbox::TERMINAL_RETAIN_SECS,
    })))
}

/// `DELETE /admin/mail-outbox/purge` —— 手动清理超出保留窗的终态行
/// (与小时级维护闸同径同常量 `TERMINAL_RETAIN_SECS`;窗内死信仍可见)。
async fn purge_mail_outbox(
    State(app): State<PlatformState>,
    _admin: AdminContext,
) -> Result<Json<Value>, GatewayError> {
    let purged = hermes_router_account::mail_outbox::purge_terminal(
        &app.pool,
        hermes_core_primitives::time::now_epoch(),
        hermes_router_account::mail_outbox::TERMINAL_RETAIN_SECS,
    )
    .await
    .map_err(outbox_error)?;
    Ok(Json(json!({ "ok": true, "purged": purged })))
}

async fn reload_pool_quietly(app: &PlatformState) {
    let secret_snapshot = app.master_secret.read().clone();
    if let Err(e) =
        hermes_router_account::senders::reload_pool(&app.pool, &secret_snapshot, &app.sender_pool)
            .await
    {
        tracing::error!(error = %e, "failed to reload mail sender pool after admin write");
    }
}

// ─── 邮件模板集(ORBIT_V1 D3)────────────────────────────────────────────────

fn set_public(
    row: &mail_templates::TemplateSetRow,
    slots: i64,
    bound_purposes: Vec<String>,
) -> Value {
    json!({
        "id": row.id,
        "name": row.name,
        "description": row.description,
        // GRANITE_V1 D7:单活 is_active 退役,改为场景绑定派生列
        "bound_purposes": bound_purposes,
        "slot_count": slots,
        "created_at": row.created_at,
        "updated_at": row.updated_at,
    })
}

/// 完整快照(单实体写端点快照契约 `{set: ...}`;含槽位明文内容)。
async fn set_snapshot(
    app: &PlatformState,
    row: mail_templates::TemplateSetRow,
) -> Result<Value, GatewayError> {
    let slots = mail_templates::slot_count(&app.pool, row.id).await?;
    let bound = mail_templates::bound_purposes_for_set(&app.pool, row.id).await?;
    let templates = mail_templates::list_slots(&app.pool, row.id)
        .await?
        .iter()
        .map(|s| {
            json!({
                "purpose": s.purpose,
                "locale": s.locale,
                "subject": s.subject,
                "html": s.html,
                "txt": s.txt,
            })
        })
        .collect::<Vec<_>>();
    let mut set = set_public(&row, slots, bound);
    set["templates"] = Value::Array(templates);
    Ok(json!({ "set": set }))
}

async fn require_set(
    app: &PlatformState,
    id: i64,
) -> Result<mail_templates::TemplateSetRow, GatewayError> {
    mail_templates::get_set(&app.pool, id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)
}

async fn reload_overlay_quietly(app: &PlatformState) {
    if let Err(e) =
        hermes_router_account::templates::reload_overlay(&app.pool, &app.template_overlay).await
    {
        tracing::error!(error = %e, "failed to reload mail template overlay after admin write");
    }
}

fn invalid_slot(field: &str, message: &str) -> GatewayError {
    GatewayError::bad_request(&format!("{field}: {message}")).with_code("invalid_mail_template")
}

/// GET /admin/mail-template-sets:全部集合(名称序 R8;槽位计数 + 绑定场景)。
async fn list_template_sets(
    State(app): State<PlatformState>,
    _admin: AdminContext,
) -> Result<Json<Value>, GatewayError> {
    let rows = mail_templates::list_sets(&app.pool).await?;
    let mut sets = Vec::with_capacity(rows.len());
    for row in &rows {
        let slots = mail_templates::slot_count(&app.pool, row.id).await?;
        let bound = mail_templates::bound_purposes_for_set(&app.pool, row.id).await?;
        sets.push(set_public(row, slots, bound));
    }
    Ok(Json(json!({ "sets": sets })))
}

#[derive(Debug, Deserialize)]
struct TemplateSetRequest {
    name: String,
    #[serde(default)]
    description: Option<String>,
}

fn validate_set_request(body: &TemplateSetRequest) -> Result<(), GatewayError> {
    let n = body.name.trim().chars().count();
    if n == 0 || n > 64 {
        return Err(GatewayError::bad_request("name must be 1-64 chars")
            .with_code("invalid_mail_template_set"));
    }
    if body
        .description
        .as_deref()
        .map(str::chars)
        .map(|c| c.count())
        .unwrap_or(0)
        > 256
    {
        return Err(GatewayError::bad_request("description must be ≤256 chars")
            .with_code("invalid_mail_template_set"));
    }
    Ok(())
}

/// POST /admin/mail-template-sets:创建(非生效态;201 快照)。
async fn create_template_set(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Json(body): Json<TemplateSetRequest>,
) -> Result<Response, GatewayError> {
    validate_set_request(&body)?;
    let row = mail_templates::create_set(
        &app.pool,
        body.name.trim(),
        body.description.as_deref().unwrap_or(""),
        crate::db::now_epoch(),
    )
    .await
    .map_err(|e| {
        if crate::db::is_unique_violation(&e) {
            GatewayError::conflict("mail template set name already exists")
                .with_code("mail_template_set_conflict")
        } else {
            GatewayError::from(e)
        }
    })?;
    tracing::info!(set_id = row.id, "mail template set created");
    Ok((StatusCode::CREATED, Json(set_snapshot(&app, row).await?)).into_response())
}

/// GET /admin/mail-template-sets/{id}:完整快照(含槽位明文)。
async fn get_template_set(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
) -> Result<Json<Value>, GatewayError> {
    let row = require_set(&app, id).await?;
    Ok(Json(set_snapshot(&app, row).await?))
}

/// PUT /admin/mail-template-sets/{id}:改名/改描述(快照契约)。
async fn update_template_set(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
    Json(body): Json<TemplateSetRequest>,
) -> Result<Json<Value>, GatewayError> {
    validate_set_request(&body)?;
    let row = mail_templates::update_set(
        &app.pool,
        id,
        body.name.trim(),
        body.description.as_deref().unwrap_or(""),
        crate::db::now_epoch(),
    )
    .await?
    .ok_or_else(GatewayError::admin_not_found)?;
    tracing::info!(set_id = id, "mail template set updated");
    Ok(Json(set_snapshot(&app, row).await?))
}

/// DELETE /admin/mail-template-sets/{id}:删除(删除生效集 = 回落纯内置;
/// 写后热重建)。
async fn delete_template_set(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
) -> Result<Json<Value>, GatewayError> {
    let deleted = mail_templates::delete_set(&app.pool, id).await?;
    if !deleted {
        return Err(GatewayError::admin_not_found());
    }
    reload_overlay_quietly(&app).await;
    tracing::info!(set_id = id, "mail template set deleted; overlay reloaded");
    Ok(Json(json!({ "ok": true })))
}

#[derive(Debug, Deserialize)]
struct TemplateSlotRequest {
    purpose: String,
    locale: String,
    /// 三字段独立可空;缺省/显式 null/空白串 = 清除该字段(回落内置默认)
    #[serde(default)]
    subject: Option<String>,
    #[serde(default)]
    html: Option<String>,
    #[serde(default)]
    txt: Option<String>,
}

/// 归一覆盖字段:None / 空白串 → None(清除,回落内置)。
fn normalize_slot_field(v: Option<String>) -> Option<String> {
    v.filter(|s| !s.trim().is_empty())
}

/// PUT /admin/mail-template-sets/{id}/templates:整槽 upsert(快照契约)。
/// 保存期编译校验与装载期同源;写后热重建。
async fn upsert_template_slot(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
    Json(body): Json<TemplateSlotRequest>,
) -> Result<Json<Value>, GatewayError> {
    let purpose = mail_templates::parse_purpose(body.purpose.trim()).ok_or_else(|| {
        GatewayError::bad_request("purpose must be register, rebind_email or password_reset")
            .with_code("invalid_mail_purpose")
    })?;
    let locale = mail_templates::parse_locale(body.locale.trim()).ok_or_else(|| {
        GatewayError::bad_request("locale must be zh or en").with_code("invalid_mail_locale")
    })?;
    require_set(&app, id).await?;
    let subject = normalize_slot_field(body.subject);
    let html = normalize_slot_field(body.html);
    let txt = normalize_slot_field(body.txt);
    // 保存期编译校验(与装载期同一编译函数,杜绝「保存过、装载败」漂移)
    mail_templates::validate_slot_sources(subject.as_deref(), html.as_deref(), txt.as_deref())
        .map_err(|(field, msg)| invalid_slot(&field, &msg))?;
    mail_templates::upsert_slot(
        &app.pool,
        id,
        purpose.as_str(),
        locale.as_code(),
        subject.as_deref(),
        html.as_deref(),
        txt.as_deref(),
    )
    .await?;
    reload_overlay_quietly(&app).await;
    let row = require_set(&app, id).await?;
    tracing::info!(
        set_id = id,
        purpose = purpose.as_str(),
        locale = locale.as_code(),
        "mail template slot saved; overlay reloaded"
    );
    Ok(Json(set_snapshot(&app, row).await?))
}

// ─── 场景绑定与内置主题(GRANITE_V1 D6/D7)───────────────────────────────────

/// GET /admin/mail-template-bindings:三场景绑定清单(缺绑定的场景回落 classic)。
async fn list_mail_bindings(
    State(app): State<PlatformState>,
    _admin: AdminContext,
) -> Result<Json<Value>, GatewayError> {
    let bindings = mail_templates::list_bindings(&app.pool).await?;
    Ok(Json(json!({ "bindings": bindings })))
}

#[derive(Debug, Deserialize)]
struct MailBindingRequest {
    purpose: String,
    /// target.kind = 'builtin'(value = 主题 id)| 'set'(value = 集合 id 字符串)
    target: MailBindingTarget,
}

#[derive(Debug, Deserialize)]
struct MailBindingTarget {
    kind: String,
    value: String,
}

/// PUT /admin/mail-template-bindings:写入场景绑定(快照契约;写后热重建)。
async fn put_mail_binding(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Json(body): Json<MailBindingRequest>,
) -> Result<Json<Value>, GatewayError> {
    let purpose = mail_templates::parse_purpose(body.purpose.trim()).ok_or_else(|| {
        GatewayError::bad_request("purpose must be register, rebind_email or password_reset")
            .with_code("invalid_mail_purpose")
    })?;
    let binding = match body.target.kind.as_str() {
        "builtin" => {
            let theme = body.target.value.trim();
            if !mail_templates::is_builtin_theme(theme) {
                return Err(GatewayError::bad_request("unknown builtin theme")
                    .with_code("invalid_mail_theme"));
            }
            (None, Some(theme.to_string()))
        }
        "set" => {
            let set_id: i64 = body.target.value.trim().parse().map_err(|_| {
                GatewayError::bad_request("set id must be numeric").with_code("invalid_mail_theme")
            })?;
            require_set(&app, set_id).await?;
            (Some(set_id), None)
        }
        _ => {
            return Err(
                GatewayError::bad_request("target.kind must be builtin or set")
                    .with_code("invalid_mail_theme"),
            )
        }
    };
    mail_templates::set_binding(&app.pool, purpose.as_str(), binding.0, binding.1.as_deref())
        .await?;
    reload_overlay_quietly(&app).await;
    tracing::info!(purpose = purpose.as_str(), "mail template binding updated");
    let bindings = mail_templates::list_bindings(&app.pool).await?;
    let view = bindings
        .into_iter()
        .find(|b| b.purpose == purpose.as_str())
        .ok_or_else(GatewayError::server)?;
    Ok(Json(json!({ "binding": view })))
}

/// GET /admin/mail-themes:内置主题清单(单源 BUILTIN_THEMES)。
async fn list_mail_themes(_admin: AdminContext) -> Json<Value> {
    Json(json!({ "themes": mail_templates::BUILTIN_THEMES }))
}

/// POST /admin/mail-themes/{theme}/preview:主题样例渲染(不落库不发送)。
async fn preview_mail_theme(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Path(theme): Path<String>,
    Json(body): Json<PreviewRequest>,
) -> Result<Json<Value>, GatewayError> {
    if !mail_templates::is_builtin_theme(theme.trim()) {
        return Err(GatewayError::admin_not_found());
    }
    let purpose = mail_templates::parse_purpose(body.purpose.trim()).ok_or_else(|| {
        GatewayError::bad_request("purpose must be register, rebind_email or password_reset")
            .with_code("invalid_mail_purpose")
    })?;
    let locale = mail_templates::parse_locale(body.locale.trim()).ok_or_else(|| {
        GatewayError::bad_request("locale must be zh or en").with_code("invalid_mail_locale")
    })?;
    let policy = hermes_router_account::settings::verification_policy(&app.pool).await?;
    let code = body
        .code
        .as_deref()
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .unwrap_or(&sample_code(policy.code_length))
        .to_string();
    let brand = crate::db::settings::brand_name(&app.pool).await?;
    // RUTHENIUM_V1 D4/V90:预览与实发同链吃品牌色(空 = 出厂色,读法与实发同源)
    let brand_color = hermes_router_account::settings::brand_color(&app.pool)
        .await
        .unwrap_or_default();
    let mail = hermes_router_account::mailer::compose_code_mail(
        "preview@example.invalid",
        &code,
        purpose,
        locale,
        body.username
            .as_deref()
            .map(str::trim)
            .filter(|u| !u.is_empty()),
        &brand,
        None,
        theme.trim(),
        policy.ttl_secs,
        &brand_color,
    );
    Ok(Json(json!({
        "subject": mail.subject,
        "html": mail.html,
        "text": mail.text,
    })))
}

/// 样例验证码(`length` = settings `verification_code_length`;预览/试发均非
/// 真实消费码,不入库)。PALLADIUM_V1 D7′:长度必须由策略派生 —— 旧实现恒 6 位,
/// 于是管理员把长度配成 4 或 10 时,预览里是永远不会出现的码形,正文里的
/// 「N 分钟」同理(见 V76 注记)。
fn sample_code(length: usize) -> String {
    let modulus = 10u32.pow(length as u32);
    format!(
        "{:0width$}",
        rand::random::<u32>() % modulus,
        width = length
    )
}

// ─── 内置主题治理(PRISM_V1 D7:查看 / 实例化 / 一键恢复)────────────────────

fn theme_not_found() -> GatewayError {
    GatewayError::new(
        axum::http::StatusCode::NOT_FOUND,
        crate::error::ApiError::new(
            "unknown builtin theme",
            crate::error::ERROR_TYPE_INVALID_REQUEST,
        )
        .with_code("theme_not_found"),
    )
}

/// 主题 6 槽样例渲染(查看面;部署品牌 + 当前有效期注入,与真实发信同形)。
async fn theme_slot_samples(
    app: &PlatformState,
    theme: &str,
) -> Result<Vec<hermes_router_account::mailer::ThemeSlotSample>, GatewayError> {
    if !mail_templates::is_builtin_theme(theme) {
        return Err(theme_not_found());
    }
    let brand = crate::db::settings::brand_name(&app.pool).await?;
    let policy = hermes_router_account::settings::verification_policy(&app.pool).await?;
    let brand_color = hermes_router_account::settings::brand_color(&app.pool)
        .await
        .unwrap_or_default();
    hermes_router_account::mailer::render_theme_slots(theme, &brand, policy.ttl_secs, &brand_color)
        .ok_or_else(theme_not_found)
}

/// GET /admin/mail-themes/{theme}/content:内置主题查看(6 槽样例渲染;
/// subject 品牌已替换、html = 完整文档、txt = 完整文本;内置本体编译期
/// 嵌入不可变,本端点为只读面)。
async fn theme_mail_content(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Path(theme): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    let theme = theme.trim();
    let slots = theme_slot_samples(&app, theme).await?;
    Ok(Json(json!({
        "theme": theme,
        "slots": slots
            .iter()
            .map(|s| {
                json!({
                    "purpose": s.purpose,
                    "locale": s.locale,
                    "subject": s.subject,
                    "html": s.html,
                    "txt": s.txt,
                })
            })
            .collect::<Vec<_>>(),
    })))
}

/// POST /admin/mail-themes/{theme}/instantiate:一键实例化(PRISM_V1 D7)
/// —— 以主题的**模板源文本**种入新建自定义集(6 槽全覆盖,创建即可编辑/发送),
/// 名称 `{theme}-copy` 冲突 `-2/-3` 消歧;201 `{set}` 快照(ATLAS_V1 D3 契约)。
///
/// PALLADIUM_V1 D7′:种入的是**源文本**而非渲染结果。旧实现与「查看」共用
/// 渲染产物 ⇒ 演示语境被永久烘焙进自定义集 —— 验证码位变成字面量 `123456`、
/// 有效期与品牌名冻结在种入那一刻。该集一旦绑定生效,发出的邮件**永不含真实
/// 验证码**,用户侧表现为「收不到可用码」(功能级坏,而非文案不美观)。
async fn instantiate_mail_theme(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Path(theme): Path<String>,
) -> Result<Response, GatewayError> {
    let theme = theme.trim();
    // 源文本而非渲染结果(V79 注见 `mailer::theme_slot_sources`);未知主题 404
    let slots =
        hermes_router_account::mailer::theme_slot_sources(theme).ok_or_else(theme_not_found)?;
    // 名称消歧(UNIQUE NOCASE 重名冲突重试;上限防理论风暴)
    let mut name = format!("{theme}-copy");
    let mut attempt = 1usize;
    let row = loop {
        match mail_templates::create_set(
            &app.pool,
            &name,
            &format!("Instantiated from built-in theme '{theme}'"),
            crate::db::now_epoch(),
        )
        .await
        {
            Ok(r) => break r,
            Err(e) if crate::db::is_unique_violation(&e) => {
                attempt += 1;
                if attempt > 99 {
                    return Err(GatewayError::conflict("cannot derive a free set name")
                        .with_code("mail_template_set_conflict"));
                }
                name = format!("{theme}-copy-{attempt}");
            }
            Err(e) => return Err(e.into()),
        }
    };
    for s in &slots {
        // 种入内容过保存期编译校验(与装载期同源;源文本含 minijinja 占位符,
        // 编译失败 = 内置模板自身坏了,fail-closed 直接暴露)
        mail_templates::validate_slot_sources(Some(&s.subject), Some(&s.html), Some(&s.txt))
            .map_err(|(field, msg)| invalid_slot(&field, &msg))?;
        mail_templates::upsert_slot(
            &app.pool,
            row.id,
            s.purpose,
            s.locale,
            Some(&s.subject),
            Some(&s.html),
            Some(&s.txt),
        )
        .await?;
    }
    reload_overlay_quietly(&app).await;
    tracing::info!(
        set_id = row.id,
        theme,
        "mail theme instantiated into custom set"
    );
    Ok((StatusCode::CREATED, Json(set_snapshot(&app, row).await?)).into_response())
}

/// PUT /admin/mail-template-bindings/restore:一键恢复内置(PRISM_V1 D7)
/// —— 全场景重绑缺省主题(classic),写后热重建;响应 = 恢复后绑定清单。
async fn restore_mail_bindings(
    State(app): State<PlatformState>,
    _admin: AdminContext,
) -> Result<Json<Value>, GatewayError> {
    for purpose in ["register", "rebind_email", "password_reset"] {
        mail_templates::set_binding(
            &app.pool,
            purpose,
            None,
            Some(mail_templates::DEFAULT_THEME),
        )
        .await?;
    }
    reload_overlay_quietly(&app).await;
    tracing::info!("mail template bindings restored to builtin theme");
    let bindings = mail_templates::list_bindings(&app.pool).await?;
    Ok(Json(json!({ "bindings": bindings })))
}

/// 以指定集合的覆盖槽位组装样例邮件(预览/试发共用;合并内置默认)。
///
/// 主题维度 = 该集自身槽位(编辑面语义,不看场景绑定);有效期与码长吃**当前
/// 生效策略**(V76/V77 同纪律:管理台里所见必须等于发出去所得)。
async fn compose_with_set(
    app: &PlatformState,
    set_id: i64,
    purpose: hermes_router_account::verification::CodePurpose,
    locale: hermes_router_account::mailer::Locale,
    code: &str,
    username: Option<&str>,
) -> Result<hermes_router_mailer::OutgoingMail, GatewayError> {
    let overlay_map = mail_templates::load_set_overlay(&app.pool, set_id).await?;
    let slot = overlay_map.get(purpose, locale);
    let brand = crate::db::settings::brand_name(&app.pool).await?;
    let policy = hermes_router_account::settings::verification_policy(&app.pool).await?;
    let brand_color = hermes_router_account::settings::brand_color(&app.pool)
        .await
        .unwrap_or_default();
    Ok(hermes_router_account::mailer::compose_code_mail(
        "preview@example.invalid",
        code,
        purpose,
        locale,
        username,
        &brand,
        slot,
        mail_templates::DEFAULT_THEME,
        policy.ttl_secs,
        &brand_color,
    ))
}

#[derive(Debug, Deserialize)]
struct PreviewRequest {
    purpose: String,
    locale: String,
    /// 样例验证码(缺省随机、位数 = settings `verification_code_length`;
    /// 不入库不消费)
    #[serde(default)]
    code: Option<String>,
    #[serde(default)]
    username: Option<String>,
}

/// POST /admin/mail-template-sets/{id}/preview:样例渲染(不落库不发送;
/// 覆盖字段 + 内置回退合并结果)。
async fn preview_template_set(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
    Json(body): Json<PreviewRequest>,
) -> Result<Json<Value>, GatewayError> {
    require_set(&app, id).await?;
    let purpose = mail_templates::parse_purpose(body.purpose.trim()).ok_or_else(|| {
        GatewayError::bad_request("purpose must be register, rebind_email or password_reset")
            .with_code("invalid_mail_purpose")
    })?;
    let locale = mail_templates::parse_locale(body.locale.trim()).ok_or_else(|| {
        GatewayError::bad_request("locale must be zh or en").with_code("invalid_mail_locale")
    })?;
    let code = body
        .code
        .as_deref()
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .unwrap_or(&sample_code(
            hermes_router_account::settings::verification_policy(&app.pool)
                .await?
                .code_length,
        ))
        .to_string();
    let mail = compose_with_set(
        &app,
        id,
        purpose,
        locale,
        &code,
        body.username
            .as_deref()
            .map(str::trim)
            .filter(|u| !u.is_empty()),
    )
    .await?;
    Ok(Json(json!({
        "subject": mail.subject,
        "html": mail.html,
        "text": mail.text,
    })))
}

#[derive(Debug, Deserialize)]
struct TestSendRequest {
    purpose: String,
    locale: String,
    /// 缺省自发自收(沿 mail-senders test 口径)
    #[serde(default)]
    to: Option<String>,
}

/// POST /admin/mail-template-sets/{id}/test:真实试发(该集合合并模板 +
/// 样例码;门禁与失败码沿 mail-senders test)。
async fn test_template_set(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
    Json(body): Json<TestSendRequest>,
) -> Result<Json<Value>, GatewayError> {
    require_set(&app, id).await?;
    let purpose = mail_templates::parse_purpose(body.purpose.trim()).ok_or_else(|| {
        GatewayError::bad_request("purpose must be register, rebind_email or password_reset")
            .with_code("invalid_mail_purpose")
    })?;
    let locale = mail_templates::parse_locale(body.locale.trim()).ok_or_else(|| {
        GatewayError::bad_request("locale must be zh or en").with_code("invalid_mail_locale")
    })?;
    // 发码路径统一门禁(PORTAL_V3 D5 口径):总开关关 → 503 email_disabled
    if !crate::db::settings::email_enabled(&app.pool).await? {
        return Err(
            GatewayError::service_unavailable("email capability is disabled")
                .with_code("email_disabled"),
        );
    }
    if app.sender_pool.is_empty().await {
        return Err(
            GatewayError::service_unavailable("no mail sender configured")
                .with_code("email_not_configured"),
        );
    }
    let code = sample_code(
        hermes_router_account::settings::verification_policy(&app.pool)
            .await?
            .code_length,
    );
    let mut mail = compose_with_set(&app, id, purpose, locale, &code, None).await?;
    // PALLADIUM_V1 D7′(不变量 V79「界面承诺必须真兑现」):缺省收件人 = **首个
    // 可用发件条目的 from_address**(与发送池装载序 `is_enabled=1 ORDER BY id`
    // 同尺,解密不可得的行同样跳过),即界面所写的「留空 = 自发自收」。
    // 旧实现落 `test@example.invalid` —— `.invalid` 是 RFC 2606 永久保留域,
    // 该地址按定义不可投递:门禁全绿却永远发不到任何东西。
    let to = body
        .to
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_string)
        .or({
            let secret_snapshot = app.master_secret.read().clone();
            mail_senders::first_usable_from_address(&app.pool, &secret_snapshot).await?
        })
        .ok_or_else(|| {
            GatewayError::service_unavailable(
                "no usable mail sender to self-send to (all credentials undecryptable)",
            )
            .with_code("secret_unavailable")
        })?;
    mail.to = to.clone();
    match app.sender_pool.send(mail).await {
        Ok(via) => {
            tracing::info!(set_id = id, "mail template set test ok");
            Ok(Json(
                json!({ "ok": true, "via": via.sender_label, "recipient": to }),
            ))
        }
        Err(e) => {
            tracing::warn!(set_id = id, error = %e, "mail template set test failed");
            Err(GatewayError::bad_gateway(&truncate_err(&e.to_string()))
                .with_code("email_send_failed"))
        }
    }
}

// ─── UNQUADUNIUM_V1 令④:邮箱识别(规则匹配;域名清单 = 数据,不硬编码)──────────

/// `GET /admin/mail/email-domain-stats` —— 用户邮箱域名分布。
/// 归类 = `email_domain_rules` 按 priority 序现场匹配(未命中 = `other`);
/// 识别管理「邮箱识别」Tab 与「分布数据」图表**同源同数**。
async fn email_domain_stats(
    State(app): State<PlatformState>,
    _admin: AdminContext,
) -> Result<Json<Value>, GatewayError> {
    let rules = crate::db::email_domain_rules::list_active(&app.pool).await?;
    let by_domain = crate::db::users::email_domain_counts(&app.pool).await?;
    let with_email: i64 = by_domain.iter().map(|(_, n)| n).sum();
    // MAGNESIUM_V1 D5(业主令⑤):分母 = **全量用户**;未绑定邮箱也作为一类进图。
    let total = crate::db::user_analytics::total_users(&app.pool).await?;
    let no_email = (total - with_email).max(0);
    // provider 键 → (展示名, 计数);展示名取规则行(管理员可改)
    let mut by_provider: std::collections::HashMap<String, (String, i64)> =
        std::collections::HashMap::new();
    let mut domains: Vec<Value> = by_domain
        .iter()
        .map(|(d, n)| {
            let (provider, label) = match crate::db::email_domain_rules::classify(&rules, d) {
                Some(rule) => (rule.name.clone(), rule.display_name.clone()),
                None => ("other".to_string(), String::new()),
            };
            by_provider
                .entry(provider.clone())
                .or_insert_with(|| (label.clone(), 0))
                .1 += n;
            json!({
                "domain": d,
                "provider": provider,
                "label": label,
                "count": n,
                "ratio": if total > 0 { *n as f64 / total as f64 } else { 0.0 },
            })
        })
        .collect();
    // 计数降序、同数按域名稳定序(前端直接呈现,免二次排序)
    domains.sort_by(|a, b| {
        b["count"]
            .as_i64()
            .unwrap_or(0)
            .cmp(&a["count"].as_i64().unwrap_or(0))
            .then_with(|| {
                a["domain"]
                    .as_str()
                    .unwrap_or("")
                    .cmp(b["domain"].as_str().unwrap_or(""))
            })
    });
    // 图表分段 = 提供商聚合(仅保留有量的段;降序)
    let mut providers: Vec<Value> = by_provider
        .into_iter()
        .map(|(provider, (label, n))| {
            json!({
                "provider": provider,
                "label": label,
                "count": n,
                "ratio": if total > 0 { n as f64 / total as f64 } else { 0.0 },
            })
        })
        .collect();
    providers.sort_by(|a, b| {
        b["count"]
            .as_i64()
            .unwrap_or(0)
            .cmp(&a["count"].as_i64().unwrap_or(0))
    });
    Ok(Json(json!({
        "total": total,
        "no_email": no_email,
        "domains": domains,
        "providers": providers,
    })))
}

#[cfg(test)]
mod domain_matching_tests {
    use crate::db::email_domain_rules::rule_matches;

    /// 种子规则逐条命中旧闭集的关键域名(回归:识别结果与硬编码时代等值)。
    #[test]
    fn seeded_rules_keep_legacy_classification() {
        assert!(rule_matches("exact:gmail.com|googlemail.com", "gmail.com"));
        assert!(rule_matches("exact:qq.com|foxmail.com", "foxmail.com"));
        assert!(rule_matches(
            "exact:outlook.com|hotmail.com|live.com|live.cn|msn.com",
            "outlook.com"
        ));
        assert!(rule_matches(
            "exact:163.com|126.com|netease.com|yeah.net",
            "163.com"
        ));
        assert!(rule_matches(
            "exact:icloud.com|me.com|mac.com",
            "icloud.com"
        ));
        assert!(!rule_matches("exact:gmail.com", "example.com"));
    }
}
