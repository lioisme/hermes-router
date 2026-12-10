//! Per-user API 密钥端点(FULL_V1 §6,G-AP1;PORTAL_V1 §6.2 可查看与配额)。
//!
//! 契约与前端 `ApiKeysPage.vue` 逐字对齐:
//! * `POST /v1/keys` — 创建;完整明文本响应返回(创建后可经 reveal 回看);
//! * `GET /v1/keys` — 列表 + `{limit, used}` 配额(RHODIUM D6:本人域明文随行直显,
//!   响应 `no-store`;管理员面从不出此路径,不可读他人密钥);
//! * `GET /v1/keys/{id}/reveal` — 本人回看完整明文(PORTAL_V1 D1/D7);
//! * `PUT /v1/keys/{id}` — 改名 +/或 启停(RECTIFY_V3 D1);
//! * `DELETE /v1/keys/{id}` — 硬删(行移除;RECTIFY_V2 D3:撤销语义零兼容退役)。
//!
//! 全部**仅接受 JWT**(`AuthContext`):密钥不得自举创建/删除(D10);
//! 管理员不能回看他人密钥(D1 边界)。明文/密文不入日志(C-6/C-7)。

use axum::extract::{Path, State};
use axum::http::header::CACHE_CONTROL;
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::auth::AuthContext;
use crate::db::{api_keys, settings};
use crate::BusinessState;
use hermes_router_platform::crypto;

/// API Key 敏感操作持久审计(用户安全时间线;失败只记日志,不阻断主流程)。
async fn audit_key(
    app: &BusinessState,
    auth: &AuthContext,
    ip: &hermes_router_http_auth::ClientIp,
    event: &str,
    detail: &str,
) {
    let username: Option<String> = sqlx::query_scalar("SELECT username FROM users WHERE id = ?")
        .bind(&auth.user_id)
        .fetch_optional(&app.pool)
        .await
        .ok()
        .flatten();
    hermes_router_account::store::record_auth_event(
        &app.pool,
        Some(&auth.user_id),
        username.as_deref().unwrap_or(""),
        event,
        &ip.0,
        "",
        detail,
    )
    .await;
}
use hermes_router_platform::error::GatewayError;

#[derive(Debug, Deserialize)]
pub struct CreateKeyRequest {
    pub name: String,
}

fn valid_key_name(name: &str) -> bool {
    let n = name.trim();
    !n.is_empty() && n.chars().count() <= 64
}

/// OSMIUM_V1 D2(业主要求②「列表部分掩码」·不变量 V65):**明文不出列表载荷**。
///
/// 出参只给掩码轨 `{key_prefix}…{key_suffix}`(两列既有:体首 6 辨认 + 尾 4 核对,
/// 生成侧注释「足以辨认,不足以复原」)。完整明文的唯一出口 = 单实体按需
/// `GET /v1/keys/{id}/reveal`(本人域),于是三重外泄面(肩窥 / 截图 / 无障碍树)
/// 与「100 行 = 100 次 AES-GCM 解密」一起从热路径消失。
/// 本函数即本令对 RHODIUM_V1 D6「列表直显完整明文」的改判落点。
fn key_public(row: &api_keys::ApiKeyRow) -> Value {
    let masked = match row.key_suffix.as_deref() {
        Some(suffix) => format!("{}…{}", row.key_prefix, suffix),
        // 存量老行(CRAFT_V1 D12 不回填尾 4)⇒ 只给既有前缀段,禁伪造尾串
        None => format!("{}…", row.key_prefix),
    };
    json!({
        "id": row.id,
        "name": row.name,
        "key_prefix": row.key_prefix,
        // CRAFT_V1 D12 两列保留(掩码由它们派生,零解密零新算)
        "key_suffix": row.key_suffix,
        "key_masked": masked,
        "created_at": row.created_at,
        "last_used_at": row.last_used_at,
        // RECTIFY_V1 D5 启停位;RECTIFY_V2 D3:唯一状态轴(revoke 列已物理删除)
        "is_active": row.is_active != 0,
    })
}

/// 主密钥缺失时统一 503 fail-closed(PORTAL_V2 D2;错误不含密钥信息)。
fn secret_unavailable() -> GatewayError {
    GatewayError::new(
        axum::http::StatusCode::SERVICE_UNAVAILABLE,
        hermes_router_platform::error::ApiError::new(
            "Server master secret is unavailable; key creation and reveal are disabled.",
            hermes_router_platform::error::ERROR_TYPE_SERVER,
        )
        .with_code("secret_unavailable"),
    )
}

/// POST /v1/keys:创建密钥(完整 sk- 返回;同时落可逆密文供回看)。
/// PORTAL_V2 D2 零兼容:主密钥缺失 → 503 fail-closed,绝不产出不可回看密钥。
pub async fn create_key(
    State(app): State<BusinessState>,
    auth: AuthContext,
    ip: hermes_router_http_auth::ClientIp,
    Json(body): Json<CreateKeyRequest>,
) -> Result<Response, GatewayError> {
    let name = body.name.trim();
    if !valid_key_name(name) {
        return Err(GatewayError::bad_request(
            "key name must be 1-64 characters",
        ));
    }
    let secret_snapshot = app.master_secret.read().clone();
    if secret_snapshot.is_empty() {
        return Err(secret_unavailable());
    }
    // 上限读运行时系统设置(PORTAL_V1 D4:改后立即生效;仅创建时校验,
    // 存量超限密钥不受影响)。DID-V-004:检查与插入收敛到同一 BEGIN IMMEDIATE
    // 事务 —— 旧实现先 count 后插行,并发创建可 TOCTOU 超发上限。
    let limit = settings::max_api_keys_per_user(&app.pool).await?;
    // PORTAL_V3 D10:前缀读运行时设置(默认 sk;仅影响此后生成的密钥,
    // 存量密钥按哈希查表继续有效,与生成前缀无关)。
    let key_prefix = settings::api_key_prefix(&app.pool).await?;
    let (full_key, prefix, suffix) = api_keys::generate_with_prefix(&key_prefix);
    let hash = crypto::sha256_hex(full_key.as_bytes());
    let mut tx = app
        .pool
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(GatewayError::from)?;
    if api_keys::count_for_user(&mut *tx, &auth.user_id).await? >= limit {
        return Err(GatewayError::conflict(&format!(
            "API key limit reached ({limit}). Delete or re-enable unused keys first."
        )));
    }
    let row = api_keys::create_in_tx(
        &mut tx,
        api_keys::NewApiKey {
            user_id: &auth.user_id,
            name,
            key_prefix: &prefix,
            key_suffix: &suffix,
            key_hash: &hash,
            full_key: &full_key,
            master_secret: &secret_snapshot,
            now: crate::db::now_epoch(),
        },
    )
    .await?;
    tx.commit().await?;
    tracing::info!(user_id = %auth.user_id, key_id = row.id, "api key created");
    audit_key(
        &app,
        &auth,
        &ip,
        "api_key_created",
        &format!("key_id={}", row.id),
    )
    .await;
    // V52 快照契约:创建响应必须 ⊇ 列表行形(否则前端 prepend 洗掉列)
    // ⇒ `key_masked` 与列表同源派生;`key` 仅此一份额外承载「创建即一次明文」的
    // 既有语义(PORTAL_V2 D2 创建面),列表腿不再出现该字段(V65)。
    Ok((
        StatusCode::CREATED,
        [(CACHE_CONTROL, HeaderValue::from_static("no-store"))],
        Json(json!({
            "key": {
            "id": row.id,
            "name": row.name,
            "key_prefix": row.key_prefix,
            "key_suffix": row.key_suffix,
            "key_masked": format!("{}…{}", row.key_prefix, suffix),
            "key": full_key,
            "created_at": row.created_at,
            "last_used_at": null,
            "is_active": true,
            },
        })),
    )
        .into_response())
}

/// GET /v1/keys:本人密钥列表(**掩码轨**,V65 明文不出列表)+ 配额。
/// 出参仍含可辨识前缀 ⇒ `no-store`(与静态首页同纪律),不落磁盘缓存。
pub async fn list_keys(
    State(app): State<BusinessState>,
    auth: AuthContext,
) -> Result<Response, GatewayError> {
    let rows = api_keys::list_for_user(&app.pool, &auth.user_id).await?;
    let limit = settings::max_api_keys_per_user(&app.pool).await?;
    let used = api_keys::count_for_user(&app.pool, &auth.user_id).await?;
    Ok((
        [(CACHE_CONTROL, HeaderValue::from_static("no-store"))],
        Json(json!({
            "keys": rows.iter().map(key_public).collect::<Vec<_>>(),
            "limit": limit,
            "used": used,
        })),
    )
        .into_response())
}

/// GET /v1/keys/{id}/reveal:本人回看完整明文。
/// 错误语义(PORTAL_V2 D2 零兼容):非本人/不存在 → 404;主密钥缺失/解密失败
/// → 503 `secret_unavailable`(fail-closed)。409 存量分支已移除:迁移 005
/// 已清除 NULL 密文行,创建路径不再产出不可回看密钥。
pub async fn reveal_key(
    State(app): State<BusinessState>,
    auth: AuthContext,
    ip: hermes_router_http_auth::ClientIp,
    Path(id): Path<i64>,
) -> Result<Json<Value>, GatewayError> {
    let row = api_keys::find_owner_by_id(&app.pool, &auth.user_id, id)
        .await?
        // 统一 404,不区分"他人密钥"与"不存在"(防资源枚举;D1:管理员亦不可回看他人密钥)
        .ok_or_else(|| {
            GatewayError::new(
                axum::http::StatusCode::NOT_FOUND,
                hermes_router_platform::error::ApiError::new(
                    "API key not found.",
                    hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
                ),
            )
        })?;
    // 主密钥缺失 → 503 fail-closed
    let secret_snapshot = app.master_secret.read().clone();
    if secret_snapshot.is_empty() {
        return Err(secret_unavailable());
    }
    let Some(cipher) = row.key_cipher else {
        // 防御分支(迁移 005 已清空存量;正常路径不可达)→ 503 而非 409
        return Err(secret_unavailable());
    };
    let plain = crypto::api_key_secret::decrypt(&secret_snapshot, row.id, &cipher)
        .map_err(|_| secret_unavailable())?;
    tracing::info!(user_id = %auth.user_id, key_id = row.id, "api key revealed");
    // TG06/D5(F2):用户 API key reveal 落持久审计(与用户凭证 reveal 同口径;
    // 对照原形 = provider_credentials.rs user reveal 落 admin_events)
    if let Err(e) = hermes_router_account::admin_events::record(
        &app.pool,
        &auth.user_id,
        "GET",
        &format!("/api/v1/keys/{id}/reveal"),
        &ip.0,
    )
    .await
    {
        tracing::error!(error = %e, key_id = row.id, "api key reveal audit failed");
    }
    audit_key(
        &app,
        &auth,
        &ip,
        "api_key_revealed",
        &format!("key_id={}", row.id),
    )
    .await;
    Ok(Json(json!({
        "id": row.id,
        "name": row.name,
        "key": plain,
        "created_at": row.created_at,
    })))
}

/// DELETE /v1/keys/{id}:硬删(RECTIFY_V1 D5;RECTIFY_V2 D3 处理器更名 delete_key);
/// 不存在/非本人 → 404。账单归因 call_logs.api_key_id 经 FK SET NULL 置空
/// (日志行零丢失)。
pub async fn delete_key(
    State(app): State<BusinessState>,
    auth: AuthContext,
    ip: hermes_router_http_auth::ClientIp,
    Path(id): Path<i64>,
) -> Result<Json<Value>, GatewayError> {
    let deleted = api_keys::hard_delete(&app.pool, &auth.user_id, id).await?;
    if !deleted {
        // 统一 404,不区分"他人密钥"与"不存在"(防资源枚举)
        return Err(GatewayError::new(
            axum::http::StatusCode::NOT_FOUND,
            hermes_router_platform::error::ApiError::new(
                "API key not found.",
                hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
            ),
        ));
    }
    tracing::info!(user_id = %auth.user_id, key_id = id, "api key deleted");
    audit_key(&app, &auth, &ip, "api_key_revoked", &format!("key_id={id}")).await;
    Ok(Json(json!({ "ok": true })))
}

/// `POST /v1/keys/batch`(WO-120 令④:本人密钥表多选管理)。
///
/// 契约 = 全站批量族同形(`action` 闭集 + `ids` 非空去重 ≤ 500):当前仅
/// `delete`(密钥无「停用」批量语义 —— 停用是逐行开关,批量只服务清理场景)。
/// 属主谓词在仓储 SQL 内;返回 `{action, deleted, requested}`。
#[derive(Debug, Deserialize)]
pub struct BatchKeysRequest {
    pub action: String,
    pub ids: Vec<i64>,
}

pub async fn batch_keys(
    State(app): State<BusinessState>,
    auth: AuthContext,
    ip: hermes_router_http_auth::ClientIp,
    Json(body): Json<BatchKeysRequest>,
) -> Result<Json<Value>, GatewayError> {
    const BATCH_LIMIT: usize = 500;
    let mut ids = body.ids;
    ids.sort_unstable();
    ids.dedup();
    if ids.is_empty() {
        return Err(
            GatewayError::bad_request("ids must not be empty").with_code("invalid_key_batch")
        );
    }
    if ids.len() > BATCH_LIMIT {
        return Err(
            GatewayError::bad_request(&format!("ids exceeds batch limit ({BATCH_LIMIT})"))
                .with_code("invalid_key_batch"),
        );
    }
    match body.action.as_str() {
        "delete" => {
            let deleted = api_keys::hard_delete_many(&app.pool, &auth.user_id, &ids).await?;
            tracing::info!(user_id = %auth.user_id, requested = ids.len(), deleted, "api keys batch deleted");
            audit_key(
                &app,
                &auth,
                &ip,
                "api_key_revoked",
                &format!("batch requested={} deleted={deleted}", ids.len()),
            )
            .await;
            Ok(Json(json!({
                "action": "delete",
                "deleted": deleted,
                "requested": ids.len(),
            })))
        }
        other => Err(GatewayError::bad_request(&format!(
            "unknown action '{other}' (expected delete)"
        ))
        .with_code("invalid_key_batch")),
    }
}

#[derive(Debug, Deserialize)]
pub struct UpdateKeyStatusRequest {
    pub is_active: bool,
}

/// RECTIFY_V3 D1:PUT /v1/keys/{id} 请求体 —— name 与 is_active 均可选,
/// 二者至少提供一个(由 handler 联合处理;兼容旧 {is_active} 单字段调用方)。
#[derive(Debug, Deserialize)]
pub struct UpdateKeyRequest {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub is_active: Option<bool>,
}

/// PUT /v1/keys/{id}:改名 + / 或启停(RECTIFY_V3 D1;RECTIFY_V1 D5)。
/// 非本人/不存在 → 404;name 非法 → 400。
pub async fn update_key(
    State(app): State<BusinessState>,
    auth: AuthContext,
    ip: hermes_router_http_auth::ClientIp,
    Path(id): Path<i64>,
    Json(body): Json<UpdateKeyRequest>,
) -> Result<Json<Value>, GatewayError> {
    if body.name.is_none() && body.is_active.is_none() {
        return Err(GatewayError::bad_request(
            "name or is_active must be provided",
        ));
    }
    let mut renamed = false;
    let mut active: Option<bool> = None;
    if let Some(name) = &body.name {
        let name = name.trim();
        if !valid_key_name(name) {
            return Err(GatewayError::bad_request("invalid API key name"));
        }
        renamed = api_keys::rename(&app.pool, &auth.user_id, id, name).await?;
    }
    if let Some(v) = body.is_active {
        let updated = api_keys::set_active(&app.pool, &auth.user_id, id, v).await?;
        if updated {
            active = Some(v);
        } else if !renamed {
            return Err(not_found_key());
        }
    }
    if !renamed && active.is_none() {
        return Err(not_found_key());
    }
    // ATLAS_V1 D3(G-V3d)单实体写端点快照契约:响应回传实体 PublicDto,
    // 前端行级就地更新,不再整表 refetch("ok" 兼容位保留)。
    let row = api_keys::find_owner_by_id(&app.pool, &auth.user_id, id)
        .await?
        .ok_or_else(not_found_key)?;
    tracing::info!(
        user_id = %auth.user_id,
        key_id = id,
        renamed,
        is_active = ?active,
        "api key updated"
    );
    audit_key(
        &app,
        &auth,
        &ip,
        "api_key_updated",
        &format!("key_id={id} renamed={renamed} active={active:?}"),
    )
    .await;
    Ok(Json(json!({ "key": key_public(&row) })))
}

fn not_found_key() -> GatewayError {
    GatewayError::new(
        axum::http::StatusCode::NOT_FOUND,
        hermes_router_platform::error::ApiError::new(
            "API key not found.",
            hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
        ),
    )
}
