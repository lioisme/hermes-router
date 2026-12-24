//! 管理端 · 运维面(platform 域,TERRA_V1 D2/VM-03;自 `backup.rs` +
//! `audit_events.rs` 归口)。
//!
//! 备份(`VACUUM INTO` 一致性快照)/ 恢复(三重校验 + 暂存 pending-restore +
//! 启动接管)/ 主密钥轮换(PINNACLE_V1 D0 四域重密封)+ 管理端操作审计
//! (TUNGSTEN_V1 D18 单写点中间件,挂 `/admin` 路由族)。
//!
//! C15 例外在册:本文件是 `api/` 面**唯一**允许内联 SQL 的呈现层文件
//! (备份/恢复需在迁移账本与 `PRAGMA` 上直查,`constitution_audit` 的 C15
//! 豁免名单随本文件搬家改指 `api/platform/ops.rs`)。

use std::path::{Path, PathBuf};

use axum::body::Body;
use axum::extract::Query;
use axum::middleware::Next;
use axum::routing::{get, post};
use axum::Router;
use futures::StreamExt;
use serde::Deserialize;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use tokio::sync::Mutex;

/// 宿主核心表闭集(备份身份判定;**通用运维面里唯一的宿主 schema 知识点**,
/// WO-151 业主令⑤解耦首批常量化)。restore 时校验备份含这三表 = 本系统备份;
/// TH-WP-02 平台套件拆分时,本清单改由宿主装配层注入(基础设施不再认识业务表名)。
const HOST_CORE_TABLES: [&str; 3] = ["users", "channels", "call_logs"];

/// 备份/恢复互斥(进程内;单进程部署形态,多实例部署已登记)
static IO_LOCK: Mutex<()> = Mutex::const_new(());

/// 待恢复文件名(位于 db 同目录;启动期检测)
pub const PENDING_RESTORE_SUFFIX: &str = ".pending-restore";

/// 恢复暂存路径:`{db}.pending-restore`(覆盖旧 pending)。
pub fn pending_restore_path(db_path: &str) -> PathBuf {
    format!("{}{}", db_path.trim(), PENDING_RESTORE_SUFFIX).into()
}

/// 校验一份候选库文件:独立只读连接上
/// 1) `PRAGMA integrity_check` = ok;2) 迁移版本 ≤ 当前最新(**五链分段**:
///    宿主 <1000 / account 1000..1999 / commerce 2000..2999 / invite 3000..3999 /
///    ledger ≥4000 —— PLUTONIUM_V1 压力冒烟整改(P0-03):旧实现把 ≥3000 全归
///    invite,账本链 4000/4001 被误判「新于本部署」⇒ 任何含账本迁移的备份
///    **结构上不可恢复**);3) 必备表存在。
///
/// 通过返回 Ok(());任何失败以稳定 code 说明(零触碰现库)。
pub async fn validate_candidate_db(
    path: &Path,
    schema_generation: i64,
) -> Result<(), (axum::http::StatusCode, String)> {
    use sqlx::Connection as _;
    let url = format!("sqlite://{}?mode=ro", path.to_string_lossy());
    let mut conn = sqlx::SqliteConnection::connect(&url).await.map_err(|e| {
        (
            axum::http::StatusCode::BAD_REQUEST,
            format!("restore_invalid_db: not a readable sqlite database ({e})"),
        )
    })?;
    let integrity: String = sqlx::query_scalar("PRAGMA integrity_check")
        .fetch_one(&mut conn)
        .await
        .map_err(|e| {
            (
                axum::http::StatusCode::BAD_REQUEST,
                format!("restore_invalid_db: integrity check failed ({e})"),
            )
        })?;
    if integrity != "ok" {
        return Err((
            axum::http::StatusCode::BAD_REQUEST,
            format!("restore_invalid_db: integrity_check reported {integrity}"),
        ));
    }
    // UNQUADBIUM_V1 令③:代次严格等值 —— 恢复更旧库 = 下一启动守卫拒启,
    // 恢复更新库 = 降级破坏 schema 假设;只收同代次备份(零迁移世界)。
    let generation: i64 = sqlx::query_scalar("PRAGMA user_version")
        .fetch_one(&mut conn)
        .await
        .map_err(|e| {
            (
                axum::http::StatusCode::BAD_REQUEST,
                format!("restore_invalid_db: generation probe failed ({e})"),
            )
        })?;
    if generation != schema_generation {
        return Err((
            axum::http::StatusCode::BAD_REQUEST,
            format!(
                "restore_generation_mismatch: backup schema generation {generation} != this deployment ({schema_generation}); restore only same-generation backups"
            ),
        ));
    }

    // 必备表存在性(结构最小面;缺失 = 非本系统备份)。
    // WO-151(业主令⑤ 解耦首批):宿主表名**常量单源** —— 这是通用运维面里
    // 唯一的宿主 schema 知识点;TH-WP-02 平台套件拆分时改由宿主装配层注入。
    for table in HOST_CORE_TABLES {
        let n: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?",
        )
        .bind(table)
        .fetch_one(&mut conn)
        .await
        .map_err(|e| {
            (
                axum::http::StatusCode::BAD_REQUEST,
                format!("restore_invalid_db: schema probe failed ({e})"),
            )
        })?;
        if n == 0 {
            return Err((
                axum::http::StatusCode::BAD_REQUEST,
                format!("restore_invalid_db: required table '{table}' missing"),
            ));
        }
    }
    conn.close().await.map_err(|e| {
        (
            axum::http::StatusCode::BAD_REQUEST,
            format!("restore_invalid_db: close failed ({e})"),
        )
    })?;
    Ok(())
}

/// 启动钩子:检测 `{db}.pending-restore` 并原子接管 db 路径。
/// * 现库存 `.bak-{ts}`(滚动保留最近 3 份);
/// * pending rename 到 db 路径(旧版本库由常规迁移自动升级);
/// * pending 不存在 = 无操作(常规启动路径零开销)。
pub async fn apply_pending_restore(db_path: &str) -> Result<Option<String>, String> {
    let pending = pending_restore_path(db_path);
    if !pending.exists() {
        return Ok(None);
    }
    let db = Path::new(db_path);
    let dir = db
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    // 滚动保留最近 3 份 .bak-*
    let mut baks: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("restore startup hook: read_dir failed ({e})"))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .map(|n| {
                    n.starts_with(&format!(
                        "{}.bak-",
                        db.file_name().unwrap_or_default().to_string_lossy()
                    ))
                })
                .unwrap_or(false)
        })
        .collect();
    baks.sort();
    while baks.len() >= 3 {
        let oldest = baks.remove(0);
        std::fs::remove_file(&oldest).map_err(|e| {
            format!(
                "restore startup hook: prune {} failed ({e})",
                oldest.display()
            )
        })?;
    }
    // TG05/D1:RFC3339 序列化边界走时间单源(format_epoch;文件名不可含冒号)
    let stamp =
        hermes_core_primitives::time::format_epoch(hermes_core_primitives::time::now_epoch())
            .replace(':', "-");
    if db.exists() {
        let bak = dir.join(format!(
            "{}.bak-{}",
            db.file_name().unwrap_or_default().to_string_lossy(),
            stamp
        ));
        std::fs::rename(db, &bak)
            .map_err(|e| format!("restore startup hook: backup current db failed ({e})"))?;
        // WAL/SHM 侧文件随主库一并处置(避免旧 WAL 污染新库)
        for suffix in ["-wal", "-shm"] {
            let side = format!("{}{}", db_path.trim(), suffix);
            let _ = std::fs::remove_file(&side);
        }
    }
    std::fs::rename(&pending, db)
        .map_err(|e| format!("restore startup hook: promote pending failed ({e})"))?;
    let note = format!(
        "pending restore promoted; previous database kept as .bak-{}",
        stamp
    );
    tracing::warn!("{}", note);
    Ok(Some(note))
}

// ─── HTTP 端点(admin JWT;CRAFT_V1 D15)──────────────────────────────────────

/// 上传上限(512MB;DB 体量级别充裕,防滥用兜底)
const RESTORE_MAX_BYTES: usize = 512 * 1024 * 1024;

use axum::extract::{Json, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use serde_json::json;

use hermes_router_http_auth::AdminContext;

use crate::error::GatewayError;
use crate::PlatformState;

/// 校验失败 → 稳定 code(`restore_invalid_db` / `restore_version_newer`);
/// 系统性失败 → 500 `restore_failed`(根因仅日志)。
fn restore_error(message: String) -> GatewayError {
    let code = message.split(':').next().unwrap_or("restore_invalid_db");
    GatewayError::new(
        StatusCode::BAD_REQUEST,
        crate::error::ApiError::new(&message, crate::error::ERROR_TYPE_INVALID_REQUEST)
            .with_code(code),
    )
}

/// UNTRISEPTIUM_V1 令⑩:备份属**本地 DB 运维**,失败 = 平台侧 500(`backup_failed`);
/// 旧形误用 502 `bad_gateway` ⇒ 客户端见「上游服务暂时不可用」,真根因(如
/// scratch 容器无 /tmp)被文案掩盖。detail 只进服务端日志(UNBITRIUM D4 同律)。
fn err_backup_failed(detail: &str) -> GatewayError {
    tracing::warn!("backup failed: {detail}");
    GatewayError::new(
        StatusCode::INTERNAL_SERVER_ERROR,
        crate::error::ApiError::new(
            "The database backup could not be completed.",
            crate::error::ERROR_TYPE_SERVER,
        ),
    )
    .with_code("backup_failed")
}

/// 备份临时文件目录 = **DB 同目录**(恢复腿 `{db}.restore.tmp` 同律,ops.rs:344)。
/// `std::env::temp_dir()` 在 scratch 容器(无 /tmp)不可写 ⇒ `VACUUM INTO` 必败,
/// 是「备份并下载」报「上游服务暂时不可用」的第一性根因。
fn backup_tmp_dir(database_url: &str) -> PathBuf {
    let url = database_url.trim();
    if !url.is_empty() && url != ":memory:" {
        if let Some(dir) = Path::new(url)
            .parent()
            .filter(|d| !d.as_os_str().is_empty())
        {
            return dir.to_path_buf();
        }
    }
    PathBuf::from(".")
}

/// `POST /admin/backup`:在线一致性快照 → 字节流下载。
/// 步骤:互斥 → wal_checkpoint(TRUNCATE) → `VACUUM INTO` 临时文件 →
/// 响应(attachment)→ finally 清理;服务全程不停。
pub async fn backup_handler(
    State(app): State<PlatformState>,
    _admin: AdminContext,
) -> Result<Response, GatewayError> {
    let _guard = IO_LOCK.lock().await;
    // TRUNCATE checkpoint:-wal 全量并回主库(快照完整性前提)
    app.deployment
        .checkpoint_wal(&app.pool, 0)
        .await
        .map_err(|e| err_backup_failed(&format!("checkpoint: {e}")))?;
    // TG05/D1:紧凑 UTC 契约字面量单源(format_compact_utc;两处手搓即两处漂移)。
    // UNBIOCTIUM 批2(令⑰):临时名追加 uuid 后缀 —— VACUUM INTO 目标已存在即失败,
    // 秒级戳在同秒连发/残留文件场景碰撞;下载文件名不受影响。
    let stamp =
        hermes_core_primitives::time::format_compact_utc(hermes_core_primitives::time::now_epoch());
    let tmp = backup_tmp_dir(&app.config.database_url).join(format!(
        "hermes-router-backup-{stamp}-{}.db",
        uuid::Uuid::now_v7().simple()
    ));
    let tmp_escaped = tmp.to_string_lossy().replace('\'', "''");
    let result = sqlx::query(&format!("VACUUM INTO '{tmp_escaped}'"))
        .execute(&app.pool)
        .await;
    if let Err(e) = result {
        let _ = tokio::fs::remove_file(&tmp).await;
        return Err(err_backup_failed(&format!("vacuum into: {e}")));
    }
    let bytes = match tokio::fs::read(&tmp).await {
        Ok(b) => b,
        Err(e) => {
            let _ = tokio::fs::remove_file(&tmp).await;
            return Err(err_backup_failed(&format!("read: {e}")));
        }
    };
    let _ = tokio::fs::remove_file(&tmp).await;
    let filename = format!("hermes-router-backup-{stamp}.db");
    let disposition = HeaderValue::from_str(&format!("attachment; filename=\"{filename}\""))
        .map_err(|e| err_backup_failed(&format!("header: {e}")))?;
    Ok((
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/octet-stream")],
        [("content-disposition", disposition)],
        Body::from(bytes),
    )
        .into_response())
}

/// `POST /admin/restore`:上传 .db → 校验 → 暂存 pending → 重启生效。
/// 请求体 = 原始 .db 字节流(`application/octet-stream`;axum 默认 2MB
/// 上限由路由层 DefaultBodyLimit 放宽)。稳定 code:`restore_invalid_db` /
/// `restore_generation_mismatch`(UNQUADBIUM 令③:代次严格等值)。
pub async fn restore_handler(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    body: Body,
) -> Result<axum::Json<serde_json::Value>, GatewayError> {
    let _guard = IO_LOCK.lock().await;
    let db_path = app.config.database_url.trim().to_string();
    let tmp = format!("{db_path}.restore.tmp");
    let pending = pending_restore_path(&db_path);
    let mut file = tokio::fs::File::create(&tmp)
        .await
        .map_err(|e| GatewayError::bad_gateway(&format!("restore staging failed: {e}")))?;
    let mut total = 0usize;
    let mut stream = body.into_data_stream();
    while let Some(chunk) = stream.next().await {
        let chunk =
            chunk.map_err(|e| GatewayError::bad_request(&format!("restore upload failed: {e}")))?;
        total += chunk.len();
        if total > RESTORE_MAX_BYTES {
            let _ = tokio::fs::remove_file(&tmp).await;
            return Err(restore_error(
                "restore_invalid_db: oversized upload (limit 512MB)".into(),
            ));
        }
        file.write_all(&chunk)
            .await
            .map_err(|e| GatewayError::bad_gateway(&format!("restore staging failed: {e}")))?;
    }
    file.flush().await.ok();
    drop(file);
    if total == 0 {
        let _ = tokio::fs::remove_file(&tmp).await;
        return Err(restore_error("restore_invalid_db: empty upload".into()));
    }
    let mut head = [0u8; 16];
    let mut probe = tokio::fs::File::open(&tmp)
        .await
        .map_err(|e| GatewayError::bad_gateway(&format!("restore staging failed: {e}")))?;
    let n = probe.read(&mut head).await.unwrap_or(0);
    if n < 16 || &head != b"SQLite format 3\0" {
        let _ = tokio::fs::remove_file(&tmp).await;
        return Err(restore_error(
            "restore_invalid_db: not a sqlite database file".into(),
        ));
    }
    let validated =
        validate_candidate_db(Path::new(&tmp), app.deployment.schema_generation()).await;
    if let Err((status, message)) = validated {
        let _ = tokio::fs::remove_file(&tmp).await;
        return Err(GatewayError::new(
            status,
            crate::error::ApiError::new(&message, crate::error::ERROR_TYPE_INVALID_REQUEST)
                .with_code(message.split(':').next().unwrap_or("restore_invalid_db")),
        ));
    }
    if let Err(e) = tokio::fs::rename(&tmp, &pending).await {
        let _ = tokio::fs::remove_file(&tmp).await;
        return Err(GatewayError::bad_gateway(&format!(
            "restore stash failed: {e}"
        )));
    }
    Ok(axum::Json(json!({
        "status": "pending_offline_restore",
        "note": "restore staged; stop the service and run `hermes-router restore`",
    })))
}

/// 运维面路由聚合(TERRA_V1 D2/VM-03:备份 / 恢复 / 主密钥轮换 / 管理审计查询;
/// 15D D08:模型厂商再归因)。
pub fn routes() -> Router<PlatformState> {
    Router::new()
        .route("/admin/backup", post(backup_handler))
        .route(
            "/admin/restore",
            post(restore_handler).layer(axum::extract::DefaultBodyLimit::max(RESTORE_MAX_BYTES)),
        )
        .route("/admin/rotate-secret", post(rotate_secret_handler))
        .route("/admin/audit-events", get(list_events))
}

/// PINNACLE_V1 D0:主密钥轮换请求体(新旧双密钥显式提交;旧钥仅摘要比对,不落日志)。
#[derive(serde::Deserialize)]
struct RotateSecretRequest {
    old_secret: String,
    new_secret: String,
}

/// 主密钥形态:64 位小写 hex(与 `generate_hex_secret` 同形态,直取 32B 密钥路径)。
fn valid_master_secret(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && hex::decode(s).map(|v| v.len() == 32).unwrap_or(false)
}

/// SHA-256 摘要(密钥比对的定长化,避免按字节早退的时序信号;非秘密用途哈希)。
fn secret_digest(s: &str) -> String {
    crate::crypto::sha256_hex(s.trim().as_bytes())
}

/// `POST /admin/rotate-secret`(PINNACLE_V1 D0):主密钥轮换 = 五表六列密文
/// (`channel_credentials` / `payment_providers` 两列 / `upstream_oauth_flows` /
/// `mail_outbox` / `gift_codes`)事务内重密封 → 内存热换 →
/// OAuth/SenderPool 热装载 → 密钥文件同步。
///
/// 守卫矩阵:仅**初始管理员**(全局最高危操作,ORBIT D6 同源);
/// `old_secret` 必须与本进程装载密钥一致(摘要比对;防多实例密钥漂移下
/// 误轮引发不可逆损坏);`new_secret` 必须为 64 位小写 hex 且 ≠ 旧钥。
/// 纪律:任一行解密失败整事务回滚(零半迁移态);日志与响应零密钥材料;
/// 与备份/恢复共用 `IO_LOCK` 互斥(轮换中不得产生跨密钥快照)。
async fn rotate_secret_handler(
    State(app): State<PlatformState>,
    admin: AdminContext,
    Json(body): Json<RotateSecretRequest>,
) -> Result<axum::Json<serde_json::Value>, GatewayError> {
    let _guard = IO_LOCK.lock().await;
    // 1) 初始管理员守卫(任何操作者含其他管理员 → 403)
    let me = hermes_router_account::store::find_by_id(&app.pool, &admin.0.user_id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    if me.is_initial_admin == 0 {
        return Err(GatewayError::forbidden(
            "master key rotation requires the initial admin account",
        )
        .with_code("initial_admin_required"));
    }
    // 2) 本进程必须已装载主密钥(无密钥实例无存量密文域可轮,fail-closed)
    let current = app.master_secret.read().clone();
    if current.is_empty() {
        return Err(GatewayError::service_unavailable(
            "master secret is not configured on this instance",
        )
        .with_code("secret_unavailable"));
    }
    // 3) 旧钥校验:不符 = 调用方预期密钥 ≠ 装载密钥(环境漂移)→ 拒绝
    if body.old_secret.trim().is_empty()
        || secret_digest(&body.old_secret) != secret_digest(&current)
    {
        return Err(
            GatewayError::bad_request("old master secret does not match the loaded key")
                .with_code("old_secret_mismatch"),
        );
    }
    // 4) 新钥形态 + 差异性校验(同钥重密封无意义且会误导「已轮换」)
    let new_secret = body.new_secret.trim().to_string();
    if !valid_master_secret(&new_secret) {
        return Err(GatewayError::bad_request(
            "new master secret must be 64 lowercase hex characters (32-byte key)",
        )
        .with_code("invalid_new_secret"));
    }
    if secret_digest(&new_secret) == secret_digest(&current) {
        return Err(GatewayError::bad_request(
            "new master secret must differ from the current one",
        )
        .with_code("invalid_new_secret"));
    }
    // 5) 事务内四域重密封(任一行失败 = 回滚零变化)
    let mut tx = app.pool.begin_with("BEGIN IMMEDIATE").await?;
    let report = crate::db::secrets::rotate_all(
        app.oauth.secret_box().as_ref(),
        &mut tx,
        &current,
        &new_secret,
    )
    .await
    .map_err(|e| match e {
        crate::db::secrets::RotateError::Sql(e) => GatewayError::from(e),
        other => GatewayError::conflict(&other.to_string()).with_code("secret_rotation_failed"),
    })?;
    tx.commit().await?;
    // 6) 内存热换(唯一写点,commit 之后)+ 派生态热装载
    *app.master_secret.write() = zeroize::Zeroizing::new(new_secret.clone());
    app.oauth.set_master_key(new_secret.clone());
    if let Err(e) = app.oauth.reload(&app.pool).await {
        tracing::error!(error = %e, "oauth registry reload after key rotation failed");
    }
    {
        let secret_snapshot = app.master_secret.read().clone();
        if let Err(e) = hermes_router_account::senders::reload_pool(
            &app.pool,
            &secret_snapshot,
            &app.sender_pool,
        )
        .await
        {
            tracing::error!(error = %e, "sender pool reload after key rotation failed");
        }
    }
    // 7) 密钥文件同步:仅当派生路径的文件内容 == 旧钥(文件形态部署)才覆写;
    //    env/配置文件注入形态无文件或不匹配 → 不动文件,响应附运维提示。
    let mut file_synced = false;
    if let Some(path) = crate::config::master_secret_path(&app.config.database_url) {
        match std::fs::read_to_string(&path) {
            Ok(existing) if secret_digest(&existing) == secret_digest(&body.old_secret) => {
                match std::fs::write(&path, &new_secret) {
                    Ok(()) => file_synced = true,
                    Err(e) => tracing::error!(
                        error = %e,
                        "master secret file rewrite failed; restart would reload the stale key"
                    ),
                }
            }
            Ok(_) => tracing::warn!(
                "master secret file exists but differs from the presented old key; left untouched"
            ),
            Err(_) => {}
        }
    }
    tracing::info!(
        channel_credentials = report.channel_credentials,
        api_keys = report.api_keys,
        mail_senders = report.mail_senders,
        oauth_providers = report.oauth_providers,
        upstream_oauth_flows = report.upstream_oauth_flows,
        mail_outbox = report.mail_outbox,
        gift_codes = report.gift_codes,
        oauth_binding_tokens = report.oauth_binding_tokens,
        file_synced,
        "master secret rotated (zero secret material logged)"
    );
    Ok(axum::Json(json!({
        "ok": true,
        // DARMSTADTIUM D6/D7:三新域计数扩位(出参契约扩位;deploy/README 注记随批)
        "rotated": {
            "channel_credentials": report.channel_credentials,
            "api_keys": report.api_keys,
            "mail_senders": report.mail_senders,
            "oauth_providers": report.oauth_providers,
            "payment_providers": report.payment_providers,
            "upstream_oauth_flows": report.upstream_oauth_flows,
            "mail_outbox": report.mail_outbox,
            "gift_codes": report.gift_codes,
            "oauth_binding_tokens": report.oauth_binding_tokens,
        },
        "file_synced": file_synced,
        "note": if file_synced {
            "restart-safe: key file rewritten with the new secret"
        } else {
            "update HERMES_ROUTER_CHANNEL_SECRET / config file to the new secret before restart"
        },
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn pending_restore_absent_is_noop() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("t.db");
        assert!(apply_pending_restore(db.to_str().unwrap())
            .await
            .unwrap()
            .is_none());
    }

    #[tokio::test]
    async fn pending_restore_promotes_and_keeps_bak() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("t.db");
        std::fs::write(&db, b"old").unwrap();
        std::fs::write(pending_restore_path(db.to_str().unwrap()), b"new").unwrap();
        let note = apply_pending_restore(db.to_str().unwrap())
            .await
            .unwrap()
            .expect("pending promoted");
        assert!(note.contains(".bak-"));
        assert_eq!(std::fs::read(&db).unwrap(), b"new");
        // bak 恰好一份
        let baks: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains(".bak-"))
            .collect();
        assert_eq!(baks.len(), 1);
    }

    #[tokio::test]
    async fn bak_prune_keeps_three() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("t.db");
        // 预置 3 份历史 bak + 现库 + pending
        for i in 0..3 {
            std::fs::write(dir.path().join(format!("t.db.bak-old{i}")), b"x").unwrap();
        }
        std::fs::write(&db, b"old").unwrap();
        std::fs::write(pending_restore_path(db.to_str().unwrap()), b"new").unwrap();
        apply_pending_restore(db.to_str().unwrap()).await.unwrap();
        let baks: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains(".bak-"))
            .collect();
        assert_eq!(baks.len(), 3, "滚动保留 3 份");
        assert_eq!(std::fs::read(&db).unwrap(), b"new");
    }

    #[tokio::test]
    async fn validate_rejects_non_sqlite_file() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("fake.db");
        std::fs::write(&f, b"definitely not sqlite").unwrap();
        let err = validate_candidate_db(&f, 1).await.unwrap_err();
        assert!(err.1.starts_with("restore_invalid_db"), "{}", err.1);
    }

    #[tokio::test]
    async fn validate_rejects_generation_mismatch() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("gen.db");
        let pool = sqlx::SqlitePool::connect(&format!("sqlite://{}?mode=rwc", f.to_string_lossy()))
            .await
            .unwrap();
        sqlx::query("CREATE TABLE users (id TEXT)")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("CREATE TABLE channels (id INTEGER)")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("CREATE TABLE call_logs (id INTEGER)")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("PRAGMA user_version = 99")
            .execute(&pool)
            .await
            .unwrap();
        pool.close().await;
        // 更新代次备份 → 拒(降级恢复会破坏 schema 假设)
        let err = validate_candidate_db(&f, 1).await.unwrap_err();
        assert!(
            err.1
                .starts_with("restore_generation_mismatch: backup schema generation 99"),
            "{}",
            err.1
        );
        // 更旧代次备份 → 同样拒(零迁移世界,旧代库无法被本二进制守卫放行)
        sqlx::query("PRAGMA user_version = 0")
            .fetch_one(
                &sqlx::SqlitePool::connect(&format!("sqlite://{}?mode=rw", f.to_string_lossy()))
                    .await
                    .unwrap(),
            )
            .await
            .ok();
        let err = validate_candidate_db(&f, 1).await.unwrap_err();
        assert!(
            err.1.starts_with("restore_generation_mismatch"),
            "{}",
            err.1
        );
    }
}

/// `/admin` 面审计旁路(仅非 GET 且 2xx)。
///
/// actor 解析:中间件先于 handler 提取器运行,`ResolvedUser` 扩展此时尚未
/// 注入 ⇒ 经鉴权关节单实现 [`core::authenticate`] 二次解析(与 AdminContext
/// 同源同强度;管理面写低频,双读代价可忽略)。
pub async fn admin_audit_middleware<S>(
    State(app): State<S>,
    ip: hermes_router_http_auth::ClientIp,
    req: axum::http::Request<axum::body::Body>,
    next: Next,
) -> Response
where
    // GADOLINIUM_V1 D3:管理审计 = 平台治理域;泛型化使其可挂两域聚合
    // (业务 /admin/* 与平台 /admin/* 各挂一次,逻辑单源)。
    hermes_router_http_auth::HttpAuth: axum::extract::FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    let method = req.method().as_str().to_string();
    let path = req.uri().path().to_string();
    let is_write = !matches!(method.as_str(), "GET" | "HEAD" | "OPTIONS");
    let bearer = if is_write {
        req.headers()
            .get(axum::http::header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .map(str::to_string)
    } else {
        None
    };
    let resp = next.run(req).await;
    // CALL_LEDGER_DECOUPLE_V1: only admin mutations belong in admin_events;
    // self-service auth writes have their own semantic auth_events. Failed
    // mutations are audited too (status is part of the detail).
    if is_write && path.starts_with("/api/v1/admin") {
        // 鉴权关节自持 pool(单源;FromRef 泛型提取,两域聚合各挂一次)
        let auth = <hermes_router_http_auth::HttpAuth as axum::extract::FromRef<S>>::from_ref(&app);
        let actor = match bearer {
            Some(token) => match hermes_router_http_auth::core::authenticate(&auth, &token).await {
                Ok(user) => user.id.clone(),
                Err(_) => String::new(),
            },
            None => String::new(),
        };
        let detail = serde_json::json!({ "status": resp.status().as_u16() }).to_string();
        if let Err(e) = hermes_router_account::admin_events::record_with_detail(
            &auth.pool, &actor, &method, &path, &detail, &ip.0,
        )
        .await
        {
            tracing::error!(error = %e, actor = %actor, path = %path, "admin audit record failed (bypass)");
        }
    }
    resp
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct ListQuery {
    actor_id: Option<String>,
    method: Option<String>,
    page: Option<u64>,
    page_size: Option<u64>,
}

/// `GET /admin/audit-events` —— 管理端操作审计分页(时间倒序;actor/method 过滤)。
async fn list_events(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Query(q): Query<ListQuery>,
) -> Result<Json<serde_json::Value>, GatewayError> {
    let page = hermes_core_data::PageQuery {
        page: q.page,
        page_size: q.page_size,
    };
    let result = hermes_router_account::admin_events::list(
        &app.pool,
        q.actor_id.as_deref(),
        q.method.as_deref(),
        page,
    )
    .await
    .map_err(|e| {
        GatewayError::new(
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            crate::error::ApiError::new(e.to_string(), "api_error"),
        )
    })?;
    Ok(Json(json!({
        "events": result.items,
        "total": result.meta.total,
        "page": result.meta.page,
        "page_size": result.meta.page_size,
    })))
}
