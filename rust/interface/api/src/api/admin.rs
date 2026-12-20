//! 管理端点(BP §9.1 全表)。全部经 `AdminContext` 保护(BP §7.3)。
//!
//! **域声明(TERRA_V1 D2/ADR-1)= 业务域**：提供商 / 渠道 / 接入点 / 凭据 / 上游模型 /
//! 平台模型 / 分流规则 / 计划桥(J-2)/ 调用日志与用量 / vendor_config 校验 —— 即「装配链
//! 与推理面」的治理呈现。通用域(用户治理 / 系统设置 / 邮件 / 保留名 / 运维 / 经济 /
//! OAuth / 邀请)一律在 `api/platform/`(单点 merge = `platform::routes()`);二期抽独立
//! platform 项目时以该目录为刀口(审计 ADR-1)。
//!
//! 派生端点(BP §7.2/§10.2 要求但未列入 §9.1 表):
//! * `PUT /admin/users/{id}/password` —— 管理员重置密码(§10.2)
//! * `POST /admin/users/{id}/revoke-sessions` —— 递增 token_version(§7.2)
//!
//! CHANNEL_V1(§3.4/§3.5):驱动降级为只读协议目录(写路径一律 405);
//! 渠道(crud + 连通性测试 + 模型自动同步)是服务商接入实例的管辖端点。

use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use hermes_router_usage_sqlite::UsageSpecExec;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::api::protocols as protocol_guard;
use crate::auth::AdminContext;
use crate::db::{
    self, channel_endpoints, channels, physical_models, route_targets, virtual_models,
};
use crate::BusinessState;
use hermes_router_platform::crypto;
use hermes_router_platform::error::GatewayError;
use hermes_router_usage_sqlite::spec as usage_spec;

use super::params::{
    batch_response, page_window, parse_numeric_ids, validate_batch, BatchId, BatchItem, BatchOp,
    BatchRequest, ListPageQuery,
};
use hermes_router_platform::batch_results;

/// PLUTONIUM_V1 D7：厂商驱动退役开关（false → 410 Gone；存量路由不受影响）。
/// FERRUM_V1 D3（ADR-FR-03/AC-10）：单驱动一元化后本闸无对象 —— 函数与设置键
/// （`legacy_vendor_drivers_enabled`，102 迁移删除）一并退役。
pub fn routes() -> Router<BusinessState> {
    Router::new()
        // FERRUM_V1 D3（ADR-FR-03/11）：`/admin/vendors` 与厂商驱动面整链退役；
        // `POST /admin/channels`（平台创商）与 `PUT /admin/channels/{id}/owner`
        // 物理拆除 —— 用户即唯一供给侧（INV-FR-03），管理端对连接只读+审裁。
        .route("/admin/channels", get(list_channels))
        .route("/admin/channels/batch", post(batch_channels))
        // YTTRIUM_V1 D1.6:腿熔断观测面(进程内快照;运维只读,零副作用;
        // 字面路径先于 {id} 注册,axum 静态段优先)
        .route("/admin/channels/health", get(leg_breaker_health))
        .route(
            "/admin/channels/{id}",
            get(get_channel)
                .patch(update_channel_moderation)
                .delete(delete_channel),
        )
        // 接入点池(RECTIFY_V1 §5.2)
        .route(
            "/admin/channels/{id}/endpoints",
            get(list_channel_endpoints).post(create_channel_endpoint),
        )
        .route(
            "/admin/channels/{id}/endpoints/batch",
            post(batch_create_channel_endpoints),
        )
        .route(
            "/admin/channels/{id}/endpoints/batch-op",
            post(batch_op_channel_endpoints),
        )
        .route(
            "/admin/channels/{id}/endpoints/{endpoint_id}",
            patch(update_channel_endpoint).delete(delete_channel_endpoint),
        )
        // 凭据池(RECTIFY_V1 §5.2;FORGE_V1 D5 增批量端点族)
        .route(
            "/admin/channels/{id}/credentials",
            get(list_channel_credentials).post(create_channel_credential),
        )
        .route(
            "/admin/channels/{id}/credentials/batch",
            post(batch_create_channel_credentials),
        )
        .route(
            "/admin/channels/{id}/credentials/batch-op",
            post(batch_op_channel_credentials),
        )
        .route(
            "/admin/channels/{id}/credentials/{credential_id}",
            patch(update_channel_credential).delete(delete_channel_credential),
        )
        .route(
            "/admin/channels/{id}/credentials/{credential_id}/reveal",
            get(reveal_channel_credential),
        )
        // SAMARIUM_V1 D7(业主要求⑤):余额查询(驱动 query_balance 端口;
        // 能力按 manifest 声明分叉,未实现者 409 balance_unsupported —— 诚实纪律 V192)
        .route(
            "/admin/channels/{id}/credentials/{credential_id}/balance",
            get(channel_credential_balance),
        )
        .route("/admin/channels/{id}/test", post(test_channel))
        .route("/admin/channels/{id}/models", get(channel_models))
        // ZENITH_V1 D7:`/admin/channels/{id}/sync` 退役 —— 上游模型以管理员
        // 手动添加为主,目录获取仅为「拉取 → 勾选 → 导入」的预填数据源
        // (GET /admin/channels/{id}/models 只读不变),一键自动入库语义移除。
        .route(
            "/admin/physical-models",
            get(list_physical_models).post(create_physical_model),
        )
        .route("/admin/physical-models/batch", post(batch_physical_models))
        .route(
            "/admin/physical-models/{id}",
            patch(update_physical_model).delete(delete_physical_model),
        )
        // PINNACLE_V1 D8:级联预检(删除确认 Dialog 数据源,只读零副作用)
        .route(
            "/admin/physical-models/{id}/cascade",
            get(preview_physical_model_cascade),
        )
        // CREST_V1 D2:渠道级联预检(提供商删除确认 Dialog,只读零副作用)
        .route("/admin/channels/{id}/cascade", get(preview_channel_cascade))
        .route(
            "/admin/virtual-models",
            get(list_virtual_models).post(create_virtual_model),
        )
        .route("/admin/virtual-models/batch", post(batch_virtual_models))
        .route(
            "/admin/virtual-models/{id}",
            get(get_virtual_model)
                .patch(update_virtual_model)
                .delete(delete_virtual_model),
        )
        .route(
            "/admin/virtual-models/{id}/routes",
            get(list_routes).post(create_route),
        )
        .route(
            "/admin/virtual-models/{id}/routes/batch",
            post(batch_routes),
        )
        .route(
            "/admin/virtual-models/{id}/routes/{route_id}",
            patch(update_route).delete(delete_route),
        )
        .route(
            "/admin/virtual-models/{id}/routes/{route_id}/health/reset",
            post(reset_route_health),
        )
        // 公共模型标签库(平台模型多选引用;候选集唯一来源)
        .route(
            "/admin/model-tags",
            get(list_model_tags).post(create_model_tag),
        )
        .route(
            "/admin/model-tags/{id}",
            patch(update_model_tag).delete(delete_model_tag),
        )
        // PRASEODYMIUM_V1 D1/D2(ADR-P1):策略注册表 CRUD(路由 + 凭证调度
        // 共一注册表;平台模型/渠道经自身资源挂靠端点绑定)
        .route(
            "/admin/routing-policies",
            get(list_routing_policies).post(create_routing_policy),
        )
        .route(
            "/admin/routing-policies/{id}",
            patch(update_routing_policy).delete(delete_routing_policy),
        )
        // PRASEODYMIUM_V1 D2:渠道凭证调度策略挂靠
        .route(
            "/admin/channels/{id}/attempt-policy",
            patch(set_channel_attempt_policy),
        )
        // PRASEODYMIUM_V1 D1:平台模型路由策略挂靠
        .route(
            "/admin/virtual-models/{id}/routing-policy",
            patch(set_vm_routing_policy),
        )
        // PRASEODYMIUM_V1 D5(ADR-P4):账号窗人工解除(AC-RG4)
        .route(
            "/admin/channels/{id}/account-window/reset",
            post(reset_channel_account_window),
        )
        // PLATINUM_V2 D7:可达性探针(不写熔断/健康;可达 ≠ 鉴权正确)
        .route("/admin/channels/{id}/probe", post(probe_channel))
        // HYDRARGYUM_V1 D5(第七十次业主令① / 审计 V-006):账号禁用窗列表
        // (DB 生效行 + 本实例 TTL 冷却窗,两视图分开如实呈现)
        .route("/admin/account-blocks", get(list_account_blocks))
        // PRASEODYMIUM_V1 D6(ADR-P3):归因规则表 CRUD + 拖拽重排
        .route(
            "/admin/error-rules",
            get(list_error_rules).post(create_error_rule),
        )
        .route("/admin/error-rules/reorder", post(reorder_error_rules))
        // HYDRARGYUM_V1 D6(第七十次业主令③ / 审计 V-009/V-010/V-015):错误契约登记簿
        .route("/admin/error-registry", get(list_error_registry))
        .route("/admin/error-registry/{code}", patch(update_error_registry))
        .route(
            "/admin/error-rules/{id}",
            patch(update_error_rule).delete(delete_error_rule),
        )
        // PRASEODYMIUM_V1 D7(ADR-P6):决策链回放(按 request_id)+ 近期列表
        .route("/admin/routing-decisions", get(list_routing_decisions))
        .route(
            "/admin/routing-decisions/{request_id}",
            get(replay_routing_decisions),
        )
        // UNBIOCTIUM 批5 令⑦:模型数据同步器统一入口(价格同步为其一部分;
        // 旧 /admin/price-sync/* 与 /admin/catalog/sync/models_dev 随批退役)
        .route("/admin/model-sync/status", get(model_sync_status))
        // WO-164 令⑦:隐私政策/服务条款(启用开关 + 五语内容映射)
        .route(
            "/admin/legal",
            get(crate::api::legal::admin_legal_get).patch(crate::api::legal::admin_legal_update),
        )
        // WO-164 令④:目录元数据 → 平台模型(唯一匹配 + 锁 + 错配报告)
        .route(
            "/admin/model-sync/metadata/run",
            post(run_model_metadata_sync),
        )
        .route("/admin/model-sync/{task}/run", post(run_model_sync))
        // PLATINUM_V2 D2/D4:模型目录(事实/源/覆盖;UNBIOCTIUM 批4 令⑥:别名面全链删除)
        .route("/admin/catalog/models", get(list_catalog_models))
        .route("/admin/catalog/sources", get(list_catalog_sources))
        .route(
            "/admin/catalog/sources/{kind}",
            patch(update_catalog_source),
        )
        .route("/admin/catalog/models/import", post(import_catalog_models))
        .route(
            "/admin/catalog/snapshots/{id}/restore",
            post(restore_catalog_snapshot),
        )
        .route(
            "/admin/catalog/models/{id}/overrides",
            post(set_catalog_override).delete(delete_catalog_override),
        )
        .route("/admin/usage/logs", get(admin_usage_logs))
        // MOSCOVIUM_V1 D4(令②):进行时快照 + 撮合轨迹(记录外实时域呈现面)
        .route(
            "/admin/usage/logs/{request_id}/matches",
            get(admin_usage_matches),
        )
        // PLATINUM_V2 D6:速度/首字(精确 + 估算分档;同一 SQL 公式)
        .route("/admin/usage/speed", get(admin_usage_speed))
        // GALLIUM_V1 D6:失败分诊(六值恒六行 + unattributed + protection_rejected)
        .route("/admin/usage/sources", get(admin_usage_sources))
        .route("/admin/usage/summary", get(admin_usage_summary))
        .route("/admin/usage/timeseries", get(admin_usage_timeseries))
        .route("/admin/usage/daily", get(admin_usage_daily))
        // CALL_LEDGER view: request-final settlement counters derived from call facts.
        .route("/admin/settlement", get(admin_settlement_outbox))
        .route(
            "/admin/settlement/{event_id}/replay",
            post(admin_settlement_replay),
        )
        // WO-164 令③:调试模式(设置/状态/报文列表/详情/清理;仅 Admin)
        .route("/admin/debug/status", get(admin_debug_status))
        .route("/admin/debug/settings", patch(admin_debug_settings))
        .route("/admin/debug/captures", get(admin_debug_captures))
        .route("/admin/debug/captures/cleanup", post(admin_debug_cleanup))
        .route(
            "/admin/debug/captures/{request_id}",
            get(admin_debug_capture),
        )
        // COLD_ARCHIVE_V1 + T13: archive watermarks, thresholds, hot counts,
        // recent cold files; run-now triggers one bounded pass immediately.
        .route("/admin/archive", get(admin_archive_status))
        .route("/admin/archive/run", post(admin_archive_run_now))
        // T7(2026-12-15 令⑦):专业归档管理 —— 全量清单(分页/筛选)、
        // 单文件下载、批量删除(文件+行;水位不动)。
        .route("/admin/archive/runs", get(admin_archive_runs))
        .route(
            "/admin/archive/runs/{id}/download",
            get(admin_archive_download),
        )
        .route("/admin/archive/runs/batch", post(admin_archive_batch))
}

// ─── Channels(物理渠道 = 服务商接入实例;CHANNEL_V1 §3.5)──────────────────
// RECTIFY_V1:接入点池/凭据池驻子表(008);slug/vendor 可变(D4);
// 上游模型锚定 vendor_model_id(D4);平台模型可删(D1)。
// VENDOR_V1 D2/D4:请求体 driver → vendor,增 vendor_config/max_concurrency。

/// 创建态凭据行(label 可选;api_key 非空)
#[derive(Debug, Deserialize)]
struct CredentialInput {
    #[serde(default)]
    label: Option<String>,
    api_key: String,
}

/// 管理端渠道(连接)行 JSON(FERRUM_V1 D3:无 vendor 轴 —— 连接直持协议集)。
fn public_channel(c: &channels::ChannelRow, model_count: i64) -> Value {
    json!({
        "id": c.id,
        "slug": c.slug,
        // FERRUM_V1 D3:协议集(JSON 数组文本 → 数组;坏串防御空数组)
        "protocols": c.protocols_set(),
        "user_agent": c.user_agent,
        // RADON_V1 D4：实例驱动名随行（执行腿 → provider_instances 派生）。
        "driver_name": c.resolved_driver_name(),
        "model_count": model_count,
        "is_active": c.is_active != 0,
        "created_at": c.created_at,
        "updated_at": c.updated_at,
    })
}

fn public_endpoint(e: &db::channel_endpoints::ChannelEndpointRow) -> Value {
    // CRAFT_V1 D2:protocols 列存 JSON 数组文本;API 契约输出数组
    // (NULL → null;解析失败防御 → 原样字符串)
    let protocols = e.protocols.as_deref().map(|raw| {
        serde_json::from_str::<Value>(raw).unwrap_or_else(|_| Value::String(raw.into()))
    });
    json!({
        "id": e.id, "channel_id": e.channel_id, "base_url": e.base_url,
        "priority": e.priority, "is_active": e.is_active != 0,
        // CRAFT_V1 D2:内置标记与协议作用域(内置行仅可启停)
        "protocols": protocols,
        "built_in": e.built_in != 0,
        "created_at": e.created_at, "updated_at": e.updated_at,
    })
}

fn builtin_endpoint_last_active() -> GatewayError {
    GatewayError::conflict(
        "at least one enabled endpoint must remain for a built-in vendor channel",
    )
    .with_code("builtin_endpoint_last_active")
}

// PROTACTINIUM_V1 D2(令②):「内置/自建」护栏退役 —— 内置接入点 = 种子数据
// (可改址/可删/可增,与手工行完全一致);唯一保留的行为守卫 = 渠道级「≥1 启用」
// (`builtin_endpoint_last_active`,对任意行生效,防渠道变哑)。错误码机器串沿用
// (键名可留纪律),语义已改判为渠道级。

pub(crate) fn public_credential(k: &db::channel_credentials::ChannelCredentialRow) -> Value {
    json!({
        "id": k.id, "channel_id": k.channel_id, "label": k.label,
        "key_hint": k.key_hint, "is_active": k.is_active != 0,
        "created_at": k.created_at,
        // FOUNDRY_V1 D1:凭据种类与 OAuth 元数据(零密文外泄;V2 出参 RFC3339 派生)
        "kind": k.kind,
        "oauth_provider_id": k.oauth_provider_id,
        "expires_at": k.expires_at.map(hermes_core_data::TimeStamp)
            .map(|t| t.to_rfc3339()),
    })
}

/// 渠道凭据加密封装:主密钥缺失即 fail-closed(D1)。AAD 绑定**凭据行 id**(
/// DUBNIUM D8 域单源同轨 `hermes-router:credential:{id}`;先生成行 id 再封,
/// RADON D7 INV-RD-08);旧渠道域 `hermes-router:channel:{id}` 仅存量重加密钩子
/// 只读消费,生产写面零残留。
pub(crate) fn seal_credential_key(
    master_secret: &std::sync::Arc<parking_lot::RwLock<zeroize::Zeroizing<String>>>,
    credential_id: i64,
    plain: &str,
) -> Result<(Vec<u8>, String), GatewayError> {
    if master_secret.read().clone().is_empty() {
        return Err(GatewayError::bad_request(
            "HERMES_ROUTER_CHANNEL_SECRET is not configured; cannot store channel credentials",
        ));
    }
    let cipher =
        crypto::credential_secret::encrypt(&master_secret.read().clone(), credential_id, plain)
            .map_err(|_| GatewayError::server())?;
    Ok((cipher, crypto::channel_secret::key_hint(plain)))
}

/// 渠道列表项 JSON + 活跃接入点/凭据计数(列表与单查共用;RECTIFY_V1 §5.2)。
/// 单渠道详情拼装(单实体 GET 路径;三次计数点查 —— 单行场景无 N+1 面)。
async fn public_channel_with_counts(
    app: &BusinessState,
    c: &channels::ChannelRow,
) -> Result<Value, GatewayError> {
    let count = channels::count_models(&app.pool, c.id).await?;
    // GRANITE_V1 D4:计数走仓储单源(消除 handler 内联 SQL,C15)
    let endpoint_count = db::channel_endpoints::count_active_for_channel(&app.pool, c.id).await?;
    let credential_count = db::channel_credentials::count_active(&app.pool, c.id).await?;
    let mut v = public_channel(c, count);
    v["endpoint_count"] = json!(endpoint_count);
    v["credential_count"] = json!(credential_count);
    v["has_credential"] = json!(credential_count > 0);
    Ok(v)
}

/// APOGEE_V1 D1.5:渠道页内三计数(模型/活跃接入点/活跃凭据)。
/// 由三个批量原语一次装载后逐行取出 —— 原实现为每行 4-5 次往返。
#[derive(Debug, Default, Clone, Copy)]
struct ChannelCounts {
    models: i64,
    endpoints: i64,
    credentials: i64,
}

/// 列表行拼装(计数由页内批量装载注入;零 IO)。
fn public_channel_with_page_counts(c: &channels::ChannelRow, counts: ChannelCounts) -> Value {
    let mut v = public_channel(c, counts.models);
    v["endpoint_count"] = json!(counts.endpoints);
    v["credential_count"] = json!(counts.credentials);
    v["has_credential"] = json!(counts.credentials > 0);
    v
}

/// 页内批量装载:模型数 / 接入点数 / 凭据数(3 次往返,与页宽无关)。
async fn load_channel_page_counts(
    app: &BusinessState,
    rows: &[channels::ChannelRow],
) -> Result<std::collections::HashMap<i64, ChannelCounts>, GatewayError> {
    let ids: Vec<i64> = rows.iter().map(|c| c.id).collect();
    let models = channels::count_models_for(&app.pool, &ids).await?;
    let endpoints = db::channel_endpoints::count_active_for(&app.pool, &ids).await?;
    let credentials = db::channel_credentials::count_active_for(&app.pool, &ids).await?;
    let mut counts = std::collections::HashMap::with_capacity(ids.len());
    for id in ids {
        counts.insert(
            id,
            ChannelCounts {
                models: models.get(&id).copied().unwrap_or(0),
                endpoints: endpoints.get(&id).copied().unwrap_or(0),
                credentials: credentials.get(&id).copied().unwrap_or(0),
            },
        );
    }
    Ok(counts)
}

/// RADON_V1 D10：渠道列表查询（owner 审裁维随旧模式退役）。
#[derive(Debug, Deserialize)]
struct AdminChannelQuery {
    page: Option<i64>,
    page_size: Option<i64>,
}

async fn list_channels(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Query(q): Query<AdminChannelQuery>,
) -> Result<Json<Value>, GatewayError> {
    let list_q = ListPageQuery {
        page: q.page,
        page_size: q.page_size,
        channel_id: None,
        q: None,
        vendor: None,
    };
    let (limit, offset, page, page_size) = page_window(&app.gateway_settings.load(), &list_q);
    let (rows, total) = channels::list_paged(&app.pool, limit, offset).await?;
    // APOGEE_V1 D1.5:页内批量装载(3 次往返,与页宽无关;原为逐行 4-5 次)
    let mut counts = load_channel_page_counts(&app, &rows).await?;
    let mut out = Vec::with_capacity(rows.len());
    for c in &rows {
        let c2 = counts.remove(&c.id).unwrap_or_default();
        out.push(public_channel_with_page_counts(c, c2));
    }
    Ok(Json(json!({
        "channels": out,
        "total": total,
        "page": page,
        "page_size": page_size,
    })))
}

/// GET /admin/channels/{id}:单查(内嵌 endpoints[]/credentials[] 明细,编辑页数据源)。
async fn get_channel(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
) -> Result<Json<Value>, GatewayError> {
    let c = channels::find_by_id(&app.pool, id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    let endpoints = db::channel_endpoints::list_for_channel(&app.pool, c.id).await?;
    let credentials = db::channel_credentials::list_for_channel(&app.pool, c.id).await?;
    let mut v = public_channel_with_counts(&app, &c).await?;
    v["endpoints"] = json!(endpoints.iter().map(public_endpoint).collect::<Vec<_>>());
    v["credentials"] = json!(credentials
        .iter()
        .map(public_credential)
        .collect::<Vec<_>>());
    Ok(Json(json!({ "channel": v })))
}

/// FERRUM_V1 D3：单条写面只留**审裁**（启停）。供给语义写面
/// （厂商/slug/owner/base_url）物理退役 —— 用户即唯一供给侧（ADR-FR-03/11）。
/// 业主令（2026-12-11 第二批）：启停自由，末腿守卫退役。
#[derive(Debug, Deserialize)]
struct ChannelModerationRequest {
    is_active: bool,
}

async fn update_channel_moderation(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
    Json(body): Json<ChannelModerationRequest>,
) -> Result<Json<Value>, GatewayError> {
    channels::find_by_id(&app.pool, id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    // 业主令（2026-12-11 第二批）：启停自由，末腿守卫退役。
    channels::set_active(&app.pool, id, body.is_active).await?;
    let c = channels::find_by_id(&app.pool, id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    let endpoints = db::channel_endpoints::list_for_channel(&app.pool, c.id).await?;
    let credentials = db::channel_credentials::list_for_channel(&app.pool, c.id).await?;
    let mut v = public_channel_with_counts(&app, &c).await?;
    v["endpoints"] = json!(endpoints.iter().map(public_endpoint).collect::<Vec<_>>());
    v["credentials"] = json!(credentials
        .iter()
        .map(public_credential)
        .collect::<Vec<_>>());
    Ok(Json(json!({ "channel": v })))
}

/// YTTRIUM_V1 D1.6(V231 观测半边):腿熔断器非 Closed 快照 ——
/// `{legs: [{channel_id, endpoint_id, credential_id, state, streak, until_epoch}]}`,
/// 进程内读(RouterContext 单实例在册)。Until epoch = Open 到期 Unix 秒。
async fn leg_breaker_health(State(app): State<BusinessState>, _admin: AdminContext) -> Json<Value> {
    let legs = app.invoker.leg_health_snapshot();
    Json(json!({ "object": "list", "legs": legs }))
}

async fn delete_channel(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
) -> Result<Json<Value>, GatewayError> {
    // CREST_V1 D2(业主要求②):提供商无限制级联删除 —— 旧 409
    // `channel_has_physical_models` 删除保护退役。级联 = 渠道名下上游模型删除
    // → 其路由腿删除(平台模型保留);接入点/凭据 FK CASCADE;调用日志经
    // 029 SET NULL 归因置空(用量零丢失不变量)。前端删除前经
    // GET /admin/channels/{id}/cascade 预检呈现清单(P5 拍板:不静默连坐)。
    let (found, report) = channels::delete_cascade(&app.pool, id).await?;
    if !found {
        return Err(GatewayError::admin_not_found());
    }
    // YTTRIUM_V1 D1.7(ROUTING P8 收编):进程内 Key 轮询游标随渠道同亡
    // (旧形只增不删,每渠道 usize 级残留)。
    app.invoker.reset_key_cursor(id);
    Ok(Json(json!({ "ok": true, "cascade": report })))
}

/// CREST_V1 D2:渠道级联预检(确认 Dialog 数据源,只读零副作用)。
async fn preview_channel_cascade(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
) -> Result<Json<db::channels::ChannelCascadeReport>, GatewayError> {
    channels::find_by_id(&app.pool, id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    Ok(Json(channels::preview_cascade(&app.pool, id).await?))
}

// ─── 渠道子资源:接入点池 / 凭据池(RECTIFY_V1 §5.2)──────────────────────────

#[derive(Debug, Deserialize)]
struct EndpointRequest {
    /// RECTIFY_V2 D4:可选补丁(None = 保留原值,仅改 priority/is_active);
    /// create 路径必须显式提供(由处理器校验)。
    #[serde(default)]
    base_url: Option<String>,
    #[serde(default)]
    priority: Option<i64>,
    #[serde(default)]
    is_active: Option<bool>,
    /// NOVA_V1 D6:协议作用域(None = 保留/缺省不限;Some = 整体替换,
    /// 闭集校验 400 invalid_protocol)。同一渠道按协议分址多主机(如
    /// openai 腿 /v1 根 + anthropic 腿根域)。
    #[serde(default)]
    protocols: Option<Vec<String>>,
}

async fn list_channel_endpoints(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
) -> Result<Json<Value>, GatewayError> {
    channels::find_by_id(&app.pool, id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    let rows = db::channel_endpoints::list_for_channel(&app.pool, id).await?;
    Ok(Json(json!({
        "channel_id": id,
        "endpoints": rows.iter().map(public_endpoint).collect::<Vec<_>>(),
    })))
}

async fn create_channel_endpoint(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
    Json(body): Json<EndpointRequest>,
) -> Result<Response, GatewayError> {
    channels::find_by_id(&app.pool, id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    // PROTACTINIUM_V1 D2(令②):接入点创建无「内置/自建」之分(护栏退役)
    let url = body
        .base_url
        .as_deref()
        .map(|u| u.trim().trim_end_matches('/'))
        .filter(|s| !s.is_empty())
        .ok_or_else(|| GatewayError::bad_request("base_url is required to create an endpoint"))?;
    let priority = body.priority.unwrap_or(100).clamp(0, 10_000);
    let protocols_json = endpoint_protocols_json(&body.protocols)?;
    let row = db::channel_endpoints::create_with_protocols(
        &app.pool,
        id,
        url,
        priority,
        body.is_active.unwrap_or(true),
        protocols_json.as_deref(),
    )
    .await
    .map_err(|e| {
        if db::is_unique_violation(&e) {
            GatewayError::conflict("endpoint already exists for this channel")
        } else {
            GatewayError::from(e)
        }
    })?;
    // IODINE_V1 D7：池写入后收敛唯一 pair（无凭据 = 暂不建）。
    Ok((
        StatusCode::CREATED,
        Json(json!({ "endpoint": public_endpoint(&row) })),
    )
        .into_response())
}

async fn update_channel_endpoint(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path((id, endpoint_id)): Path<(i64, i64)>,
    Json(body): Json<EndpointRequest>,
) -> Result<Json<Value>, GatewayError> {
    // PROTACTINIUM_V1 D2(令②):内置行与手工行同权(整字段可维护,护栏退役);
    // 启停后仍须 ≥1 条启用接入点(渠道级 409 保底,见下方校验)。
    // RECTIFY_V2 D4:base_url 可省(None = COALESCE 保留原值,仅改优先级/启停);
    // MERIDIAN_V1 D1:提供时仅尾斜杠归一(scheme/私网校验退役)。
    // UNIQUE(channel_id, base_url) 冲突 → 409。
    let url = body
        .base_url
        .as_deref()
        .map(|u| u.trim().trim_end_matches('/'))
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    // NOVA_V1 D6:protocols 整体替换(None = 保留);闭集校验
    let protocols_json = endpoint_protocols_json(&body.protocols)?;
    let row = db::channel_endpoints::update_with_protocols(
        &app.pool,
        id,
        endpoint_id,
        url.as_deref(),
        body.priority.map(|p| p.clamp(0, 10_000)),
        body.is_active,
        protocols_json.as_deref(),
    )
    .await
    .map_err(|e| {
        if db::is_unique_violation(&e) {
            GatewayError::conflict("endpoint already exists for this channel")
        } else {
            GatewayError::from(e)
        }
    })?
    .ok_or_else(GatewayError::admin_not_found)?;
    // PROTACTINIUM_V1 D2(令②):渠道级「≥1 启用」守卫(对全部驱动与任意行生效;
    // 否则「停用全部」可绕过,渠道将回落 fallback_base_url 静默打默认接入点)
    if body.is_active == Some(false) {
        channels::find_by_id(&app.pool, id)
            .await?
            .ok_or_else(GatewayError::admin_not_found)?;
        if db::channel_endpoints::count_active_for_channel(&app.pool, id).await? == 0 {
            return Err(builtin_endpoint_last_active());
        }
    }
    Ok(Json(json!({ "endpoint": public_endpoint(&row) })))
}

async fn delete_channel_endpoint(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path((id, endpoint_id)): Path<(i64, i64)>,
) -> Result<Json<Value>, GatewayError> {
    channels::find_by_id(&app.pool, id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    // PROTACTINIUM_V1 D2(令②):删除无「内置/自建」之分(护栏退役)
    let removed = db::channel_endpoints::delete(&app.pool, id, endpoint_id).await?;
    if removed == 0 {
        return Err(GatewayError::admin_not_found());
    }
    Ok(Json(json!({ "ok": true })))
}

// ─── FORGE_V1 D5:接入点池/凭据池批量管理(FG-4 原子整批;FG-6 接入点同族)────
// 契约:`POST …/batch` = 原子创建(任一行失败整批回滚,400 稳定码 + param 行号);
// `POST …/batch-op` = ids 启停/删除(原子)。上限复用 settings `batch_limit`
// (DEV-F4:批量上限单源)。快照契约(ATLAS D3):create 返回 {rows:[PublicDto]}。

/// 批量行失败 → 整批 400(param = 失败行下标列表,信封保持官方四字段)。
fn batch_row_error(code: &'static str, what: &str, rows: &[(usize, String)]) -> GatewayError {
    let indices = rows
        .iter()
        .map(|(i, _)| i.to_string())
        .collect::<Vec<_>>()
        .join(",");
    let mut e = GatewayError::bad_request(&format!(
        "batch rejected: {what} failed at row(s) [{indices}]"
    ))
    .with_code(code);
    e.error = Box::new(e.error.with_param(indices));
    e
}

#[derive(Debug, Deserialize)]
struct EndpointBatchItem {
    base_url: String,
    #[serde(default)]
    priority: Option<i64>,
    #[serde(default)]
    is_active: Option<bool>,
    #[serde(default)]
    protocols: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
struct EndpointBatchRequest {
    endpoints: Vec<EndpointBatchItem>,
}

async fn batch_create_channel_endpoints(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
    Json(body): Json<EndpointBatchRequest>,
) -> Result<Response, GatewayError> {
    channels::find_by_id(&app.pool, id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    // PROTACTINIUM_V1 D2(令②):批量创建无「内置/自建」之分(护栏退役)
    let limit = app.gateway_settings.load().batch_limit as usize;
    if body.endpoints.is_empty() || body.endpoints.len() > limit {
        return Err(GatewayError::bad_request(&format!(
            "endpoints batch must contain between 1 and {limit} entries"
        ))
        .with_code("endpoint_batch_rejected"));
    }
    // 逐行归一与校验(收集全部失败行后一次性拒绝,原子语义)
    let mut rows: Vec<(String, i64, bool, Option<String>)> =
        Vec::with_capacity(body.endpoints.len());
    let mut failures: Vec<(usize, String)> = Vec::new();
    for (i, item) in body.endpoints.iter().enumerate() {
        let url = item.base_url.trim().trim_end_matches('/');
        if url.is_empty() {
            failures.push((i, "base_url is required".into()));
            continue;
        }
        let protocols_json = match endpoint_protocols_json(&item.protocols) {
            Ok(v) => v,
            Err(e) => {
                failures.push((i, e.error.message));
                continue;
            }
        };
        rows.push((
            url.to_string(),
            item.priority.unwrap_or(100).clamp(0, 10_000),
            item.is_active.unwrap_or(true),
            protocols_json,
        ));
    }
    // 批内重复(归一后同 URL)→ 失败行
    for i in 0..rows.len() {
        for j in (i + 1)..rows.len() {
            if rows[i].0 == rows[j].0 && !failures.iter().any(|(fi, _)| *fi == j) {
                failures.push((j, "duplicate base_url within batch".into()));
            }
        }
    }
    if !failures.is_empty() {
        return Err(batch_row_error(
            "endpoint_batch_rejected",
            "endpoint row(s)",
            &failures,
        ));
    }
    // 原子整批:任一行 UNIQUE 冲突 → 整体回滚
    let mut tx = app.pool.begin_with("BEGIN IMMEDIATE").await?;
    let mut out = Vec::with_capacity(rows.len());
    for (i, (url, priority, is_active, protocols)) in rows.iter().enumerate() {
        match db::channel_endpoints::create_with_protocols(
            &mut *tx,
            id,
            url,
            *priority,
            *is_active,
            protocols.as_deref(),
        )
        .await
        {
            Ok(row) => out.push(public_endpoint(&row)),
            Err(e) if db::is_unique_violation(&e) => {
                return Err(batch_row_error(
                    "endpoint_batch_rejected",
                    "endpoint row(s)",
                    &[(i, "endpoint already exists for this channel".into())],
                ));
            }
            Err(e) => return Err(GatewayError::from(e)),
        }
    }
    tx.commit().await?;
    tracing::info!(
        channel_id = id,
        count = out.len(),
        "channel endpoints batch added"
    );
    Ok((StatusCode::CREATED, Json(json!({ "endpoints": out }))).into_response())
}

/// 批量启停/删除请求(FG-4/FG-6;op 闭集,ids 非空且 ≤ `batch_limit`)。
/// STRONTIUM_V1 D10:升格 `pub(crate)` 供 platform 域 client-whitelist batch-op
/// 复用(单源;两域契约逐字同形)。
#[derive(Debug, Deserialize)]
pub(crate) struct BatchOpRequest {
    pub(crate) ids: Vec<i64>,
    pub(crate) op: String,
}

impl BatchOpRequest {
    pub(crate) fn validate(&self, limit: usize) -> Result<(), GatewayError> {
        if self.ids.is_empty() || self.ids.len() > limit {
            return Err(GatewayError::bad_request(&format!(
                "ids must contain between 1 and {limit} entries"
            ))
            .with_code("batch_op_rejected"));
        }
        if !matches!(self.op.as_str(), "enable" | "disable" | "delete") {
            return Err(
                GatewayError::bad_request("op must be one of enable|disable|delete")
                    .with_code("batch_op_rejected"),
            );
        }
        Ok(())
    }
}

async fn batch_op_channel_endpoints(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
    Json(body): Json<BatchOpRequest>,
) -> Result<Json<Value>, GatewayError> {
    let limit = app.gateway_settings.load().batch_limit as usize;
    body.validate(limit)?;
    // 归属校验先行(事务持写锁期间禁用连接池并发读,SQLite busy 陷阱)。
    // PROTACTINIUM_V1 D2(令②):增删改无「内置/自建」之分(护栏退役)。
    channels::find_by_id(&app.pool, id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    // 原子:逐行执行 → 渠道级停用保底
    let mut tx = app.pool.begin_with("BEGIN IMMEDIATE").await?;
    let mut out = Vec::with_capacity(body.ids.len());
    for endpoint_id in &body.ids {
        match body.op.as_str() {
            "enable" | "disable" => {
                let is_active = body.op == "enable";
                let updated = db::channel_endpoints::update_with_protocols(
                    &mut *tx,
                    id,
                    *endpoint_id,
                    None,
                    None,
                    Some(is_active),
                    None,
                )
                .await?
                .ok_or_else(GatewayError::admin_not_found)?;
                out.push(public_endpoint(&updated));
            }
            "delete" => {
                db::channel_endpoints::delete_exec(&mut *tx, id, *endpoint_id).await?;
            }
            _ => unreachable!("op validated"),
        }
    }
    // PROTACTINIUM_V1 D2(令②):渠道级「≥1 启用」守卫(原子回滚;对全部驱动生效)
    if body.op == "disable" && db::channel_endpoints::count_active_exec(&mut *tx, id).await? == 0 {
        return Err(builtin_endpoint_last_active());
    }
    tx.commit().await?;
    if body.op == "delete" {
        return Ok(Json(json!({ "ok": true, "deleted": body.ids.len() })));
    }
    Ok(Json(json!({ "endpoints": out })))
}

/// RADON_V1 D4:渠道 → 实例驱动 manifest(未知驱动回落 custom;创建路径另行 422)。
fn manifest_for_channel(
    app: &BusinessState,
    channel: &channels::ChannelRow,
) -> Result<&'static hermes_core_drivers::DriverManifest, GatewayError> {
    // UNQUADBIUM_V1 令⑬:不变量破坏(custom 驱动恒在册;双缺失 = 注册表配置事故)
    // 由 panic 改判稳定码 502 driver_unavailable(fail-closed,禁崩进程)。
    app.registry
        .manifest_of(channel.resolved_driver_name())
        .or_else(|| app.registry.manifest_of("custom"))
        .ok_or_else(|| {
            GatewayError::bad_gateway("driver unavailable").with_code("driver_unavailable")
        })
}

#[derive(Debug, Deserialize)]
struct CredentialRequest {
    #[serde(default)]
    label: Option<String>,
    /// 只写:非空 = 重写;创建必填
    #[serde(default)]
    api_key: Option<String>,
    #[serde(default)]
    is_active: Option<bool>,
}

fn valid_label(label: &str) -> bool {
    label.chars().count() <= 64
}

async fn list_channel_credentials(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
) -> Result<Json<Value>, GatewayError> {
    channels::find_by_id(&app.pool, id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    let rows = db::channel_credentials::list_for_channel(&app.pool, id).await?;
    Ok(Json(json!({
        "channel_id": id,
        "credentials": rows.iter().map(public_credential).collect::<Vec<_>>(),
    })))
}

/// MOLYBDENUM_V1 D9(V-MB2 / ADR-MB6):手贴凭据写路径的**声明护栏** —— 渠道 vendor
/// 的 `credential_acquisition` 方法集不含手贴类(`ApiKey|Token`)时拒写
/// (400 `credential_kind_not_allowed`)。此前声明只被呈现层消费 ⇒ API 可绕过 UI
/// 直塞(审计 A-02);本闸把「声明 = 规则」落到写路径 —— 仅授权铸造的厂商、以及
/// 内嵌凭据(方法集为空)的厂商,均在此拒收手贴体。
/// FERRUM_V1 D3:单驱动 —— 声明取自唯一注册驱动。
async fn ensure_paste_credential_allowed(
    app: &BusinessState,
    channel: &channels::ChannelRow,
) -> Result<(), GatewayError> {
    if manifest_for_channel(app, channel)?.accepts_paste_credentials() {
        return Ok(());
    }
    Err(
        GatewayError::bad_request("this vendor does not accept pasted credentials")
            .with_code("credential_kind_not_allowed"),
    )
}

async fn create_channel_credential(
    State(app): State<BusinessState>,
    admin: AdminContext,
    Path(id): Path<i64>,
    Json(body): Json<CredentialRequest>,
) -> Result<Response, GatewayError> {
    // 连接存在性前置(404);驱动声明取自实例驱动。
    let channel = channels::find_by_id(&app.pool, id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    // 业主令（2026-12-11 第二批）：凭证仅对提供商实例负责；渠道旁路也必须
    // 落在实例归属上，禁止产生 ownerless 凭证。
    let instance = db::provider_instances::find_by_channel(&app.pool, id)
        .await?
        .ok_or_else(|| {
            GatewayError::bad_request("channel credentials must belong to a provider instance")
                .with_code("channel_credential_requires_instance")
        })?;
    ensure_paste_credential_allowed(&app, &channel).await?;
    let key = body.api_key.as_deref().map(str::trim).unwrap_or("");
    if key.is_empty() {
        return Err(GatewayError::bad_request("api_key is required"));
    }
    let label = body.label.as_deref().map(str::trim).unwrap_or("");
    if !valid_label(label) {
        return Err(GatewayError::bad_request(
            "label must be at most 64 characters",
        ));
    }
    // TELLURIUM_V1(业主令③):创建即真实校验;无实例/无接入点 = 明确拒绝。
    crate::api::provider_credentials::validate_channel_secret(&app, id, key).await?;
    // DUBNIUM D8 域单源:先落行占位,再以返回行 id 为 AAD 同事务重封
    // (一写锁窗口;seal 失败即回滚零半开,主密钥缺失 fail-closed 400 语义不变;
    // 写回经 db 仓储 reseal,handler 零内联 SQL = C15)
    let mut tx = app.pool.begin_with("BEGIN IMMEDIATE").await?;
    let mut row = db::channel_credentials::create(&mut *tx, id, label, b"", "••••").await?;
    let (cipher, hint) = seal_credential_key(&app.master_secret, row.id, key)?;
    db::channel_credentials::reseal(&mut *tx, id, row.id, &cipher, &hint).await?;
    db::provider_credentials::attach_ownership_tx(
        &mut tx,
        instance.id,
        row.id,
        &admin.0.user_id,
        "api_key",
        "public",
    )
    .await?;
    row.key_cipher = cipher;
    row.key_hint = hint;
    tx.commit().await?;
    tracing::info!(
        channel_id = id,
        credential_id = row.id,
        "channel credential added"
    );
    Ok((
        StatusCode::CREATED,
        Json(json!({ "credential": public_credential(&row) })),
    )
        .into_response())
}

async fn update_channel_credential(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path((id, credential_id)): Path<(i64, i64)>,
    Json(body): Json<CredentialRequest>,
) -> Result<Json<Value>, GatewayError> {
    if let Some(label) = body.label.as_deref().map(str::trim) {
        if !valid_label(label) {
            return Err(GatewayError::bad_request(
                "label must be at most 64 characters",
            ));
        }
    }
    // TELLURIUM_V1(业主令③):启用既有 Key 先真实校验;轮换走新 Key 校验。
    if body
        .api_key
        .as_deref()
        .map(str::trim)
        .is_none_or(str::is_empty)
        && body.is_active == Some(true)
    {
        crate::api::provider_credentials::validate_channel_credential(&app, id, credential_id)
            .await?;
    }
    let (cipher, hint) = match body.api_key.as_deref().map(str::trim) {
        Some(k) if !k.is_empty() => {
            // MOLYBDENUM_V1 D9:改写密钥 = 手贴写入,同受声明护栏(纯 label/启停补丁不拦)。
            let channel = channels::find_by_id(&app.pool, id)
                .await?
                .ok_or_else(GatewayError::admin_not_found)?;
            ensure_paste_credential_allowed(&app, &channel).await?;
            crate::api::provider_credentials::validate_channel_secret(&app, id, k).await?;
            // DUBNIUM D8:改写走 credential 域(AAD 绑定既有凭据行 id,原地重封)
            let (c, h) = seal_credential_key(&app.master_secret, credential_id, k)?;
            (Some(c), Some(h))
        }
        _ => (None, None),
    };
    let label: Option<&str> = body.label.as_deref().map(str::trim);
    let row = db::channel_credentials::update(
        &app.pool,
        id,
        credential_id,
        label,
        cipher.as_deref(),
        hint.as_deref(),
        body.is_active,
    )
    .await?
    .ok_or_else(GatewayError::admin_not_found)?;
    Ok(Json(json!({ "credential": public_credential(&row) })))
}

/// DELETE 凭据:无限制随意删除(PINNACLE_V1 D8,业主要求⑧ —— 旧
/// 「至少保留 1 条活跃」409 守卫退役(旧码物理清除);渠道可零
/// Key = 匿名/免凭据调用通道,custom 无默认接入点时调用期 409
/// `credential_not_set` 既有语义兜底)。
async fn delete_channel_credential(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path((id, credential_id)): Path<(i64, i64)>,
) -> Result<Json<Value>, GatewayError> {
    channels::find_by_id(&app.pool, id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    db::channel_credentials::find_by_id(&app.pool, id, credential_id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    db::channel_credentials::delete(&app.pool, id, credential_id).await?;
    Ok(Json(json!({ "ok": true })))
}

/// FORGE_V1 D5(REQ-04,业主要求④):既有渠道**批量添加凭据**(FG-4 原子整批:
/// 任一行校验/落库失败 → 整体回滚 400 `credential_batch_rejected` + param 行号)。
#[derive(Debug, Deserialize)]
struct CredentialBatchRequest {
    credentials: Vec<CredentialInput>,
}

async fn batch_create_channel_credentials(
    State(app): State<BusinessState>,
    admin: AdminContext,
    Path(id): Path<i64>,
    Json(body): Json<CredentialBatchRequest>,
) -> Result<Response, GatewayError> {
    channels::find_by_id(&app.pool, id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    // 业主令（2026-12-11 第二批）：渠道旁路凭证同样必须归属实例。
    let instance = db::provider_instances::find_by_channel(&app.pool, id)
        .await?
        .ok_or_else(|| {
            GatewayError::bad_request("channel credentials must belong to a provider instance")
                .with_code("channel_credential_requires_instance")
        })?;
    let limit = app.gateway_settings.load().batch_limit as usize;
    if body.credentials.is_empty() || body.credentials.len() > limit {
        return Err(GatewayError::bad_request(&format!(
            "credentials batch must contain between 1 and {limit} entries"
        ))
        .with_code("credential_batch_rejected"));
    }
    // 前置整批拒:主密钥缺失即 400(FG-4 全批语义;占位落行后 seal 失败同事务回滚)
    if app.master_secret.read().clone().is_empty() {
        return Err(GatewayError::bad_request(
            "HERMES_ROUTER_CHANNEL_SECRET is not configured; cannot store channel credentials",
        ));
    }
    // 逐行校验(收集全部失败行后一次性拒绝;api_key 必填非空,label ≤64)
    let mut validated: Vec<(usize, String, String)> = Vec::with_capacity(body.credentials.len());
    let mut failures: Vec<(usize, String)> = Vec::new();
    for (i, item) in body.credentials.iter().enumerate() {
        let key = item.api_key.trim();
        let label = item.label.as_deref().map(str::trim).unwrap_or("");
        if key.is_empty() {
            failures.push((i, "api_key is required".into()));
            continue;
        }
        if !valid_label(label) {
            failures.push((i, "label must be at most 64 characters".into()));
            continue;
        }
        validated.push((i, label.to_string(), key.to_string()));
    }
    if !failures.is_empty() {
        return Err(batch_row_error(
            "credential_batch_rejected",
            "credential row(s)",
            &failures,
        ));
    }
    // TELLURIUM_V1(业主令③):整批真实校验;任一行失败 = 整批拒绝(原子语义)。
    for (i, _label, key) in &validated {
        if let Err(error) =
            crate::api::provider_credentials::validate_channel_secret(&app, id, key).await
        {
            failures.push((*i, format!("validation failed: {}", error.error.message)));
        }
    }
    if !failures.is_empty() {
        return Err(batch_row_error(
            "credential_batch_rejected",
            "credential row(s)",
            &failures,
        ));
    }
    // 原子整批落库(DUBNIUM D8 域单源:占位落行 → 以返回行 id 为 AAD 同事务重封;
    // 密文/提示单源 seal_credential_key;写回经 db 仓储 reseal,handler 零内联 SQL)
    let mut tx = app.pool.begin_with("BEGIN IMMEDIATE").await?;
    let mut out = Vec::with_capacity(validated.len());
    for (_i, label, key) in &validated {
        let mut row = db::channel_credentials::create(&mut *tx, id, label, b"", "••••").await?;
        let (cipher, hint) = seal_credential_key(&app.master_secret, row.id, key)?;
        db::channel_credentials::reseal(&mut *tx, id, row.id, &cipher, &hint).await?;
        db::provider_credentials::attach_ownership_tx(
            &mut tx,
            instance.id,
            row.id,
            &admin.0.user_id,
            "api_key",
            "public",
        )
        .await?;
        row.key_cipher = cipher;
        row.key_hint = hint;
        out.push(public_credential(&row));
    }
    tx.commit().await?;
    tracing::info!(
        channel_id = id,
        count = out.len(),
        "channel credentials batch added"
    );
    Ok((StatusCode::CREATED, Json(json!({ "credentials": out }))).into_response())
}

/// FORGE_V1 D5:凭据批量启停/删除(原子;删除的 rollup 解绑随提交后逐 id 执行,
/// 与单条 delete 的 APOGEE D1.3 矩阵一致)。
async fn batch_op_channel_credentials(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
    Json(body): Json<BatchOpRequest>,
) -> Result<Json<Value>, GatewayError> {
    let limit = app.gateway_settings.load().batch_limit as usize;
    body.validate(limit)?;
    channels::find_by_id(&app.pool, id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    // 归属校验先行(事务持写锁期间禁用连接池并发读,SQLite busy 陷阱)
    for credential_id in &body.ids {
        db::channel_credentials::find_by_id(&app.pool, id, *credential_id)
            .await?
            .ok_or_else(GatewayError::admin_not_found)?;
    }
    // TELLURIUM_V1(业主令③):批量启用逐条真实校验;任一失败整批拒绝。
    if body.op == "enable" {
        for credential_id in &body.ids {
            crate::api::provider_credentials::validate_channel_credential(&app, id, *credential_id)
                .await?;
        }
    }
    let mut tx = app.pool.begin_with("BEGIN IMMEDIATE").await?;
    let mut out = Vec::with_capacity(body.ids.len());
    for credential_id in &body.ids {
        match body.op.as_str() {
            "enable" | "disable" => {
                let updated = db::channel_credentials::update(
                    &mut *tx,
                    id,
                    *credential_id,
                    None,
                    None,
                    None,
                    Some(body.op == "enable"),
                )
                .await?
                .ok_or_else(GatewayError::admin_not_found)?;
                out.push(public_credential(&updated));
            }
            "delete" => {
                db::channel_credentials::delete_exec(&mut *tx, id, *credential_id).await?;
                // CURIUM D5(CU-12):归因同步并入批量事务(提交后另起事务留崩溃窗)
                hermes_router_usage_sqlite::call_logs::unbind_rollup_dim_tx(
                    &mut tx,
                    hermes_router_usage_sqlite::call_logs::UnbindDim::Credential,
                    *credential_id,
                )
                .await?;
            }
            _ => unreachable!("op validated"),
        }
    }
    tx.commit().await?;
    if body.op == "delete" {
        return Ok(Json(json!({ "ok": true, "deleted": body.ids.len() })));
    }
    Ok(Json(json!({ "credentials": out })))
}

/// GET /admin/channels/{id}/credentials/{cid}/reveal:管理员回看指定凭据明文
/// (RECTIFY_V1 §5.2;替代单凭据时代的 /key 端点)。解密可达点之二(C-5);
/// 主密钥缺失/密文损坏 → 503 fail-closed。明文不入日志(C-6)。
async fn reveal_channel_credential(
    State(app): State<BusinessState>,
    admin: AdminContext,
    ip: hermes_router_http_auth::ClientIp,
    Path((id, credential_id)): Path<(i64, i64)>,
) -> Result<Json<Value>, GatewayError> {
    channels::find_by_id(&app.pool, id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    let row = db::channel_credentials::find_by_id(&app.pool, id, credential_id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    if app.master_secret.read().clone().is_empty() {
        return Err(secret_unavailable_error());
    }
    let plain = crypto::credential_secret::decrypt(
        &app.master_secret.read().clone(),
        credential_id,
        &row.key_cipher,
    )
    .map_err(|_| secret_unavailable_error())?;
    tracing::info!(
        channel_id = id,
        credential_id = row.id,
        "channel credential revealed"
    );
    // TG06/D5(F1):GET 型 reveal 落持久审计(中间件只覆盖非 GET;同 provider_credentials 口径)
    if let Err(e) = hermes_router_account::admin_events::record(
        &app.pool,
        &admin.0.user_id,
        "GET",
        &format!("/admin/channels/{id}/credentials/{credential_id}/reveal"),
        &ip.0,
    )
    .await
    {
        tracing::error!(error = %e, credential_id = row.id, "channel credential reveal audit failed");
    }
    Ok(Json(
        json!({ "id": row.id, "channel_id": id, "key": plain }),
    ))
}

/// SAMARIUM_V1 D7:`GET /admin/channels/{id}/credentials/{cid}/balance` ——
/// 渠道凭据余额查询。凭据解密与 invoker 同源(主密钥 + prepare_credential 装配),
/// 归一出口 = [`hermes_core_drivers::DriverBalance`];未实现余额面的驱动
/// 409 `balance_unsupported`(诚实纪律:前端按 capabilities.query_balance
/// 分叉渲染按钮,本守卫为纵深防御)。
async fn channel_credential_balance(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path((id, credential_id)): Path<(i64, i64)>,
) -> Result<Json<Value>, GatewayError> {
    let channel = channels::find_by_id(&app.pool, id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    let row = db::channel_credentials::find_by_id(&app.pool, id, credential_id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    if app.master_secret.read().clone().is_empty() {
        return Err(secret_unavailable_error());
    }
    let plain = crypto::credential_secret::decrypt(
        &app.master_secret.read().clone(),
        row.id,
        &row.key_cipher,
    )
    .map_err(|_| secret_unavailable_error())?;
    // 驱动(与 invoker 同源:RADON_V1 D4 按实例驱动解析)
    let driver = app
        .registry
        .get(channel.resolved_driver_name())
        .or_else(|| app.registry.get("custom"))
        .ok_or_else(|| {
            GatewayError::bad_gateway("driver unavailable").with_code("driver_unavailable")
        })?;
    if !driver.capabilities().query_balance {
        return Err(
            GatewayError::conflict("this vendor does not implement balance query")
                .with_code("balance_unsupported"),
        );
    }
    // 活跃接入点首行作 base_url(invoker 同源;零接入点 = 显式 409)
    let endpoints = db::channel_endpoints::list_for_channel(&app.pool, id).await?;
    let base_url = endpoints
        .iter()
        .find(|e| e.is_active())
        .map(|e| e.base_url.clone())
        .ok_or_else(|| {
            GatewayError::conflict("this channel has no active endpoint")
                .with_code("endpoint_leg_unavailable")
        })?;
    let mut cred = hermes_core_drivers::ChannelCredential {
        proxy_url: None,
        base_url,
        api_key: plain,
        user_agent: channel.user_agent.clone(),
        vendor_config: serde_json::Value::Null,
        signing: None,
        envelope: None,
        response_envelope: None,
    };
    driver.manifest().prepare_credential(&mut cred);
    let balance = driver
        .query_balance(&cred, &hermes_core_drivers::OutboundPolicy::default())
        .await
        .map_err(|e| match e {
            hermes_core_drivers::DriverError::Unsupported(m) => {
                GatewayError::conflict(&m.to_string()).with_code("balance_unsupported")
            }
            hermes_core_drivers::DriverError::Upstream {
                status, message, ..
            } => GatewayError::bad_gateway(&format!("balance query failed ({status}): {message}")),
            other => GatewayError::bad_gateway(&other.to_string()),
        })?;
    tracing::info!(
        channel_id = id,
        credential_id = row.id,
        "channel balance queried"
    );
    Ok(Json(serde_json::json!({
        "channel_id": id,
        "credential_id": row.id,
        "balance": balance,
    })))
}

/// 主密钥缺失/解密失败统一 503 fail-closed(PORTAL_V1 D7;不泄露密钥信息)。
pub(crate) fn secret_unavailable_error() -> GatewayError {
    GatewayError::new(
        axum::http::StatusCode::SERVICE_UNAVAILABLE,
        hermes_router_platform::error::ApiError::new(
            "Server master secret is not configured or the credential cannot be decrypted.",
            hermes_router_platform::error::ERROR_TYPE_SERVER,
        )
        .with_code("secret_unavailable"),
    )
}

/// POST /admin/channels/{id}/test:连通性探测(模型目录拉取成功即健康)。
/// 经 invoker 通道:注册表可达性与凭据解密均收敛在路由层(§3.6)。
async fn test_channel(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
) -> Result<Json<Value>, GatewayError> {
    let channel = channels::find_by_id(&app.pool, id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    let models = app.invoker.list_channel_models(&channel).await?;
    Ok(Json(json!({
        "ok": true,
        "model_count": models.len(),
        "models": models.iter().map(|m| m.name.clone()).collect::<Vec<_>>(),
    })))
}

/// GET /admin/channels/{id}/models:上游模型只读目录(POLISH_V1 D1/R1)。
/// 提供商自动派生 ID 的选择与校验数据源(管理员不再手填模型 ID);
/// 渠道停用 409;其余错误**原样透传**(FERMIUM_V1 D2 令②:旧「非 409 一律
/// 折叠 503」退役 —— 上游 401/403/404 经 map_driver_error 目录分桶如实上行,
/// 409 `catalog_unsupported` / 503 `catalog_no_endpoint` / 分桶码各自归域,
/// 禁把「凭证无权/无目录接口/配置缺陷」折叠成「暂不可用」)。
async fn channel_models(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
) -> Result<Json<Value>, GatewayError> {
    let channel = channels::find_by_id(&app.pool, id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    if !channel.is_active() {
        return Err(GatewayError::conflict("channel is disabled"));
    }
    let remote = app
        .invoker
        .list_channel_models(&channel)
        .await
        .inspect_err(|e| {
            tracing::warn!(error = %e.error, "upstream model catalog fetch failed");
        })?;
    // SUMMIT_V1 D8(业主要求⑧,修 C3 降维):目录出口结构化 —— 条目携带
    // 上游元数据(模态/上下文/最大输出/成本参考;缺省字段 = 未声明不下发);
    // 名称 NOCASE 序(R8 精神:前端分组前已是稳定序)
    let mut models: Vec<hermes_core_drivers::UpstreamModel> = remote;
    models.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.name.cmp(&b.name))
    });
    let models = serde_json::to_value(&models).unwrap_or_else(|_| json!([]));
    let total = models.as_array().map_or(0, |a| a.len());
    Ok(Json(json!({
        "channel_id": channel.id,
        "models": models,
        "total": total,
    })))
}

// ─── Physical models(挂靠渠道;CHANNEL_V1 §3.5)─────────────────────────────

#[derive(Debug, Deserialize)]
struct PhysicalModelRequest {
    /// 挂靠渠道(AURUM_V1 D11:update 缺省 = 保留原值,行内启停 `{is_active}`
    /// 补丁体可达;create 缺失 → 400 `channel_id_required`)
    #[serde(default)]
    channel_id: Option<i64>,
    /// 显示名字段退役(PINNACLE_V1 D4,业主要求④):实体身份 = vendor_model_id
    /// wire 锚;携带即 400 拒写(对仗 NOVA protocol 退役先例,防静默忽略)
    #[serde(default)]
    name: Option<String>,
    /// 上游 wire 模型 ID(实体唯一身份:创建必填,创建后不可变)
    #[serde(default)]
    vendor_model_id: Option<String>,
    /// 价格字段退役(RECTIFY_V1 D2;CALIBER_V1 D2 含 cache_price;image_price 已删列
    /// 但保留在请求契约中拒写):写 → 400 physical_model_pricing_readonly
    #[serde(default)]
    input_price: Option<f64>,
    #[serde(default)]
    output_price: Option<f64>,
    #[serde(default)]
    image_price: Option<f64>,
    #[serde(default)]
    cache_price: Option<f64>,
    #[serde(default)]
    config: Option<Value>,
    #[serde(default)]
    is_active: Option<bool>,
    // NOVA_V1 D4:出口协议字段退役 —— 携带即 400(协议集跟随提供商有效集)
    #[serde(default)]
    protocol: Option<String>,
    // NOBELIUM_V1 D3(第九十九次业主令②):上游模型零参数 —— 展示名/上下文/
    // 最大输出/能力声明随迁移 131 退役;保留拒写位(携带即 400,零静默忽略)。
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    context_window: Option<i64>,
    #[serde(default)]
    max_output_tokens: Option<i64>,
    #[serde(default)]
    supports_image: Option<bool>,
    #[serde(default)]
    reasoning: Option<bool>,
}

async fn list_physical_models(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Query(q): Query<crate::api::params::PhysicalModelsQuery>,
) -> Result<Json<Value>, GatewayError> {
    let list_q = ListPageQuery {
        page: q.page,
        page_size: q.page_size,
        channel_id: q.channel_id,
        q: q.q,
        vendor: None,
    };
    let (limit, offset, page, page_size) = page_window(&app.gateway_settings.load(), &list_q);
    let (rows, total) = physical_models::list_paged(
        &app.pool,
        list_q.channel_id,
        list_q.q.as_deref(),
        limit,
        offset,
    )
    .await?;
    // NOVA_V1 D4:协议集 = 提供商有效集 —— 渠道/厂商映射一次装载,行内零 N+1
    let channel_by_id: std::collections::HashMap<i64, channels::ChannelRow> =
        channels::list(&app.pool)
            .await?
            .into_iter()
            .map(|c| (c.id, c))
            .collect();
    // RADON_V1 D4:图标键按行内实例驱动解析(零映射表)。
    // YTTRIUM_V1 D4.4(V241):`stats=1` ⇒ 行内嵌近 30 天用量(单条分组 SQL,
    // page ≤ 100 零 N+1;前端 UpstreamModelsPage 自此零第二聚合请求)。
    let stats_on = matches!(q.stats.as_deref(), Some("1") | Some("true"));
    let stats_by_id = if stats_on {
        let ids: Vec<i64> = rows.iter().map(|r| r.id).collect();
        crate::db::physical_models::page_stats(
            &app.pool,
            &ids,
            crate::db::now_epoch().epoch() - 30 * hermes_core_primitives::time::DAY_SECS,
        )
        .await?
    } else {
        std::collections::HashMap::new()
    };
    let mut out: Vec<Value> = Vec::with_capacity(rows.len());
    // 批量专业 ID:列表页一次 IN 查询,消除逐行 uid_of N+1。
    let row_ids: Vec<i64> = rows.iter().map(|r| r.id).collect();
    let uids = physical_models::uids_of(&app.pool, &row_ids)
        .await
        .unwrap_or_default();
    for r in &rows {
        let ch = channel_by_id.get(&r.channel_id);
        let protocols = ch.map_or_else(Vec::new, |ch| effective_protocols_for(&app, "", ch));
        // RUTHENIUM_V1 D3:列表行与单实体写响应同源组装(`public_physical`)
        // ⇒ 归属列随行自带,且价格单位两轨合一(APOGEE D3.2 出参除回,旧列表
        // 轨遗留 micros 原样直出 = 在册零消费,随本令对齐)。
        let icon = match ch {
            Some(c) => manifest_for_channel(&app, c)?.icon_key.map(str::to_string),
            None => None,
        };
        let mut v = public_physical_with_uid(
            r,
            uids.get(&r.id).map(String::as_str).unwrap_or_default(),
            protocols,
            ch,
            icon.as_deref(),
        );
        if let Some((calls, ok, prompt, completion, cached, client, protection, billing)) =
            stats_by_id.get(&r.id)
        {
            // UNBITRIUM_V1 D5(业主令⑨):分母同尺(client/protection/billing 扣除)。
            // UNTRITRIUM 批4:分母 0 ⇒ null(报表轨同判;ZENITH D3 退役)。
            // UNHEXHEXIUM_V1 W7(令③):`calls` 出参 = 有效调用(噪音不入统计)。
            let denom = calls - client - protection - billing;
            v["stats"] = json!({
                "calls": denom.max(0),
                "total_tokens": prompt + completion,
                "prompt_tokens": prompt,
                "completion_tokens": completion,
                "cached_tokens": cached,
                "success_rate": if denom > 0 {
                    Some(*ok as f64 / denom as f64)
                } else {
                    None
                },
            });
        }
        out.push(v);
    }
    Ok(Json(json!({
        "physical_models": out,
        "total": total,
        "page": page,
        "page_size": page_size,
    })))
}

/// 价格列退役(RECTIFY_V1 D2;CALIBER_V1 D2 扩至 cache_price;image_price 已删列
/// 但请求契约保留拒写,防静默忽略):任一提供即 400,防误改计费无关字段。
fn reject_physical_pricing(
    input: Option<f64>,
    output: Option<f64>,
    image: Option<f64>,
    cache: Option<f64>,
) -> Result<(), GatewayError> {
    if input.is_some() || output.is_some() || image.is_some() || cache.is_some() {
        return Err(GatewayError::new(
            axum::http::StatusCode::BAD_REQUEST,
            hermes_router_platform::error::ApiError::new(
                "physical model pricing is read-only cost reference; set prices on the \
                 platform (virtual) model instead.",
                hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
            )
            .with_code("physical_model_pricing_readonly"),
        ));
    }
    Ok(())
}

/// 出口协议退役(NOVA_V1 D4):模型协议集 = 提供商有效集(运行时派生),
/// 请求携带 protocol 即 400(对仗 physical_model_pricing_readonly,防静默忽略)。
fn reject_physical_protocol(protocol: &Option<String>) -> Result<(), GatewayError> {
    if protocol.is_some() {
        return Err(GatewayError::new(
            axum::http::StatusCode::BAD_REQUEST,
            hermes_router_platform::error::ApiError::new(
                "physical model egress protocol is derived from the vendor's effective set; \
                 the per-model protocol field is retired (NOVA_V1 D4).",
                hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
            )
            .with_code("physical_model_protocol_readonly"),
        ));
    }
    Ok(())
}

/// NOBELIUM_V1 D3(令②):上游模型零参数 —— 展示名/上下文/最大输出/能力声明
/// 随迁移 131 退役;请求携带任一即 400 `physical_model_metadata_readonly`
/// (对仗 pricing/protocol/name 退役先例,零静默忽略)。
fn reject_physical_metadata(
    display_name: &Option<String>,
    context_window: &Option<i64>,
    max_output_tokens: &Option<i64>,
    supports_image: &Option<bool>,
    reasoning: &Option<bool>,
) -> Result<(), GatewayError> {
    if display_name.is_some()
        || context_window.is_some()
        || max_output_tokens.is_some()
        || supports_image.is_some()
        || reasoning.is_some()
    {
        return Err(GatewayError::new(
            axum::http::StatusCode::BAD_REQUEST,
            hermes_router_platform::error::ApiError::new(
                "upstream models are technical identities only; display name, context window, \
                 output limit and capability flags are retired (NOBELIUM_V1 D3). Set them on \
                 the platform model instead.",
                hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
            )
            .with_code("physical_model_metadata_readonly"),
        ));
    }
    Ok(())
}

/// PINNACLE_V1 D4(业主要求④):上游模型显示名退役 —— 实体身份 = wire 锚
/// (`vendor_model_id`),排序/搜索/唯一性均按锚;请求携带 `name` 即 400 拒写
/// (对仗 protocol/pricing 退役先例,零静默忽略)。
fn reject_physical_name(name: &Option<String>) -> Result<(), GatewayError> {
    if name.as_deref().is_some_and(|n| !n.trim().is_empty()) {
        return Err(GatewayError::new(
            axum::http::StatusCode::BAD_REQUEST,
            hermes_router_platform::error::ApiError::new(
                "physical models are identified by vendor_model_id; the display name field \
                 is retired (PINNACLE_V1 D4).",
                hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
            )
            .with_code("physical_model_name_readonly"),
        ));
    }
    Ok(())
}

/// NOVA_V1 D4:模型协议集出参 = 提供商有效集(manifest ∩ 渠道 vendor_config
/// 收窄,`protocol_guard` 单源派生;manifest 经注册表,注册表可达性不在此校验)。
fn effective_protocols_for(
    app: &BusinessState,
    _manifest_name: &str,
    channel: &channels::ChannelRow,
) -> Vec<String> {
    let manifest = match manifest_for_channel(app, channel) {
        Ok(m) => m,
        // 注册表配置事故的不可能路径:回落渠道自报协议(只读呈现,零写副作用)
        Err(_) => return channel.protocols_set(),
    };
    protocol_guard::effective_protocols(manifest, &channel.protocols_set())
        .into_iter()
        .map(|p| p.as_str().to_string())
        .collect()
}

async fn create_physical_model(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Json(body): Json<PhysicalModelRequest>,
) -> Result<Response, GatewayError> {
    reject_physical_pricing(
        body.input_price,
        body.output_price,
        body.image_price,
        body.cache_price,
    )?;
    let vendor = body.vendor_model_id.as_deref().map(str::trim).unwrap_or("");
    if vendor.is_empty() || vendor.chars().any(char::is_whitespace) || vendor.len() > 256 {
        return Err(GatewayError::bad_request(
            "vendor_model_id is required (<=256 chars, no whitespace)",
        ));
    }
    // PINNACLE_V1 D4:显示名退役 —— 携带即 400(身份 = wire 锚)
    reject_physical_name(&body.name)?;
    // AURUM_V1 D11:create 必填(反序列化层不再强制,显式 400 稳定 code)
    let Some(channel_id) = body.channel_id else {
        return Err(
            GatewayError::bad_request("channel_id is required").with_code("channel_id_required")
        );
    };
    let channel = validate_physical(&app, channel_id).await?;
    // NOVA_V1 D4:出口协议字段退役 —— 携带即 400;模型协议集 = 提供商有效集
    // (运行时派生,出参 `protocols`),不再逐模型选择。
    reject_physical_protocol(&body.protocol)?;
    // NOBELIUM_V1 D3:上游零参数 —— 展示/长度/能力字段携带即 400。
    reject_physical_metadata(
        &body.display_name,
        &body.context_window,
        &body.max_output_tokens,
        &body.supports_image,
        &body.reasoning,
    )?;
    let row = physical_models::create(
        &app.pool,
        channel_id,
        vendor,
        &body.config.unwrap_or(json!({})),
        body.is_active.unwrap_or(true),
    )
    .await
    .map_err(|e| {
        if db::is_unique_violation(&e) {
            referring_resources_conflict(
                "physical model already exists in this channel",
                "physical_model_anchor_conflict",
            )
        } else {
            GatewayError::from(e)
        }
    })?;
    let protocols = physical_protocols_out(&app, &channel).await;
    let icon = channel_vendor_icon_out(&app, &channel).await;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "physical_model": public_physical(&app.pool, &row, protocols, Some(&channel), icon.as_deref()).await })),
    )
        .into_response())
}

async fn update_physical_model(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(uid): Path<String>,
    Json(body): Json<PhysicalModelRequest>,
) -> Result<Json<Value>, GatewayError> {
    reject_physical_pricing(
        body.input_price,
        body.output_price,
        body.image_price,
        body.cache_price,
    )?;
    // DUBNIUM D4:Path 收专业 ID(uid 解行;后续 update 走行内 int id)。
    let existing = physical_models::find_by_uid(&app.pool, &uid)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    // vendor_model_id 不可变(RECTIFY_V1 D4):wire 锚(目录校验/同步对账/上游调用)
    if let Some(v) = body
        .vendor_model_id
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        if v != existing.vendor_model_id {
            return Err(GatewayError::new(
                axum::http::StatusCode::BAD_REQUEST,
                hermes_router_platform::error::ApiError::new(
                    "vendor_model_id is immutable; deactivate it and create a new one",
                    hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
                )
                .with_code("physical_model_vendor_id_immutable"),
            ));
        }
    }
    // PINNACLE_V1 D4:显示名退役 —— 携带即 400(身份 = wire 锚)
    reject_physical_name(&body.name)?;
    // AURUM_V1 D11:update 缺省 = 保留原挂靠渠道(行内启停补丁体可达);
    // 显式传入且不同 = 换挂。
    let target_channel_id = body.channel_id.unwrap_or(existing.channel_id);
    // 业主令（2026-12-11 第二批）：停上游模型自由，末腿守卫退役。
    validate_physical(&app, target_channel_id).await?;
    // 换挂渠道 = 换提供商:目标渠道须存在(VENDOR_V1 D6:目录校验退役,不再 400/503)
    if target_channel_id != existing.channel_id {
        channels::find_by_id(&app.pool, target_channel_id)
            .await?
            .ok_or_else(|| GatewayError::bad_request("channel_id not found"))?;
    }
    // 出口协议字段退役(NOVA_V1 D4):携带即 400;协议集 = 提供商有效集。
    reject_physical_protocol(&body.protocol)?;
    // NOBELIUM_V1 D3:上游零参数 —— 展示/长度/能力字段携带即 400。
    reject_physical_metadata(
        &body.display_name,
        &body.context_window,
        &body.max_output_tokens,
        &body.supports_image,
        &body.reasoning,
    )?;
    let row = physical_models::update(
        &app.pool,
        existing.id,
        target_channel_id,
        &body.config.unwrap_or(existing.config_json()),
        body.is_active.unwrap_or(existing.is_active != 0),
    )
    .await
    .map_err(|e| {
        if db::is_unique_violation(&e) {
            referring_resources_conflict(
                "physical model anchor already exists in this channel",
                "physical_model_anchor_conflict",
            )
        } else {
            GatewayError::from(e)
        }
    })?
    .ok_or_else(GatewayError::admin_not_found)?;
    let channel = channels::find_by_id(&app.pool, target_channel_id)
        .await?
        .ok_or_else(|| GatewayError::bad_request("channel_id not found"))?;
    let protocols = physical_protocols_out(&app, &channel).await;
    let icon = channel_vendor_icon_out(&app, &channel).await;
    Ok(Json(
        json!({ "physical_model": public_physical(&app.pool, &row, protocols, Some(&channel), icon.as_deref()).await }),
    ))
}

async fn delete_physical_model(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(uid): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    // PINNACLE_V1 D8(语义经 CREST_V1 D2 收窄,业主要求②):上游模型无限制
    // 删除 —— 旧双引用守卫(路由引用与计费日志引用)退役;级联 = 命中该模型
    // 的路由腿删除,平台模型保留(可继续挂其余路由腿;call_logs 行保留、
    // 双归因 SET NULL = 用量零丢失不变量,029)。前端删除前经 GET /cascade
    // 预检呈现受影响平台模型清单(P5 拍板:不静默连坐)。
    // DUBNIUM D4:Path 收专业 ID(uid 解行;后续删除走行内 int id)。
    let existing = physical_models::find_by_uid(&app.pool, &uid)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    let (found, report) = physical_models::delete_cascade_pool(&app.pool, existing.id).await?;
    if !found {
        return Err(GatewayError::admin_not_found());
    }
    Ok(Json(json!({ "ok": true, "cascade": report })))
}

/// CREST_V1 D2:级联预检(确认 Dialog 数据源)——「删此上游模型将连带删除
/// 多少路由腿、哪些平台模型失去该腿(存续)」。只读,零副作用。
async fn preview_physical_model_cascade(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(uid): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    // DUBNIUM D4:Path 收专业 ID(uid 解行;出参 physical_model_id 同轨 uid)。
    let existing = physical_models::find_by_uid(&app.pool, &uid)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    let virtual_models = physical_models::cascade_targets(&app.pool, existing.id).await?;
    let deleted_routes =
        db::route_targets::count_routes_for_physical(&app.pool, existing.id).await?;
    Ok(Json(json!({
        "physical_model_id": uid,
        "virtual_models": virtual_models,
        "deleted_routes": deleted_routes,
    })))
}

/// 引用保护 409 统一构造:稳定 code 供前端本地化(HARDEN_V1 T2.1)。
fn referring_resources_conflict(message: &str, code: &'static str) -> GatewayError {
    GatewayError::new(
        axum::http::StatusCode::CONFLICT,
        hermes_router_platform::error::ApiError::new(
            message.to_string(),
            hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
        )
        .with_code(code),
    )
}

/// 创建/更新上游模型的归属与形态校验:渠道存在且启用(或显式停用)、
/// config.base_url 的厂商门禁(MERIDIAN_V1 D5)。PINNACLE_V1 D4:显示名禁空
/// 校验随 name 列退役;RECTIFY_V1 D4:wire 锚格式校验在 create 入口单点。
async fn validate_physical(
    app: &BusinessState,
    channel_id: i64,
) -> Result<channels::ChannelRow, GatewayError> {
    // 业主令（2026-12-11 第二批）：实例启停不拦截上游模型创建/换挂/路由关联；
    // 启停只在选路期生效。
    channels::find_by_id(&app.pool, channel_id)
        .await?
        .ok_or_else(|| GatewayError::bad_request("channel_id not found"))
}

async fn public_physical(
    pool: &sqlx::SqlitePool,
    r: &physical_models::PhysicalModelRow,
    protocols: Vec<String>,
    channel: Option<&channels::ChannelRow>,
    channel_vendor_icon: Option<&str>,
) -> Value {
    let uid = physical_models::uid_of(pool, r.id)
        .await
        .unwrap_or_default();
    public_physical_with_uid(r, &uid, protocols, channel, channel_vendor_icon)
}

fn public_physical_with_uid(
    r: &physical_models::PhysicalModelRow,
    uid: &str,
    protocols: Vec<String>,
    channel: Option<&channels::ChannelRow>,
    channel_vendor_icon: Option<&str>,
) -> Value {
    // XENON_V1 D10/V257(业主第四十次后令⑥):**模型厂商归因随行自带** —— 由上游
    // wire 锚经 `shared::modelvendor` 闭集分类器**单源**派生(纯函数,零 DB 往返
    // ⇒ 列表路径天然零 N+1)。呈现层「声明优先」:模型图标与「谁是作者」都吃这两枚,
    // 不再各自实现一套识别规则(R-07「同一事实两处实现」的根治面)。
    //  * `model_vendor` = 闭集键(= lobe 池基名,前端可直接当图标键);
    //  * `model_vendor_name` = 权威展示名;哨兵键(other/unknown)名恒空串 ⇒ 前端按
    //    i18n 键投影(与 `vendorSentinelLabelOf` 同律)。
    // WO-120 令⑨:归因只吃识别管理白名单(注册表格);常量分类器退役
    let (model_vendor, model_vendor_name) =
        hermes_router_usage_sqlite::vendor_registry::classify_with_name(&r.vendor_model_id);
    json!({
        // DUBNIUM D4(令④):`id` 出参 = 专业 ID(`mdl_<uuidv7>`);int 行 id 退役于 DTO。
        "id": uid,
        "channel_id": r.channel_id,
        "vendor_model_id": r.vendor_model_id,
        "config": r.config_json(), "is_active": r.is_active != 0,
        // NOVA_V1 D4:模型协议集 = 提供商有效集(运行时派生;调用期门禁为权威)
        "protocols": protocols,
        // RUTHENIUM_V1 D3/V91(业主要求④):归属**随行自带**(渠道 slug + 启停位)——
        // 展示位禁再以「截断分页字典」反查(CAESIUM D9 同类回潮的根治面);
        // 渠道缺失(级联竞态防御)= 不可路由语义(slug 空 + inactive)。
        "channel_slug": channel.map(|c| c.slug.clone()).unwrap_or_default(),
        "channel_is_active": channel.map(|c| c.is_active()).unwrap_or(false),
        // THALLIUM_V1 D6.1(V248 呈现律「厂商身份处必挂 DriverIcon」):厂商图标键
        // 随行自带(与 channel_slug 同一富化范式,前端零字典反查);无声明 = null。
        "channel_vendor_icon": channel_vendor_icon,
        // XENON_V1 D10/V257:模型厂商归因(见上方注释;与 channel_vendor_icon 同范式)
        "model_vendor": model_vendor.as_ref(),
        "model_vendor_name": model_vendor_name,
    })
}

/// NOVA_V1 D6:端点协议作用域入参归一 —— 闭集校验(400 invalid_protocol)、
/// 空数组拒绝(作用域为空 = 不服务任何协议,无意义);JSON 数组文本落库。
fn endpoint_protocols_json(
    protocols: &Option<Vec<String>>,
) -> Result<Option<String>, GatewayError> {
    let Some(list) = protocols else {
        return Ok(None);
    };
    if list.is_empty() {
        return Err(GatewayError::bad_request(
            "endpoint protocols scope must not be empty; omit the field for no restriction",
        )
        .with_code("invalid_protocol"));
    }
    let mut out = Vec::with_capacity(list.len());
    for raw in list {
        let p = protocol_guard::parse_protocol(raw.trim())?;
        out.push(p.as_str().to_string());
    }
    Ok(Some(serde_json::to_string(&out).unwrap_or_default()))
}

/// NOVA_V1 D4:单实体路径的协议集出参(渠道 → 厂商 → 有效集派生)。
async fn physical_protocols_out(
    app: &BusinessState,
    channel: &channels::ChannelRow,
) -> Vec<String> {
    effective_protocols_for(app, "", channel)
}

/// THALLIUM_V1 D6.1(V248):厂商图标键出参(渠道 → 厂商 → manifest 声明)。
/// 与 `physical_protocols_out` 同构的派生腿;列表路径由调用方批量预解析(零 N+1)。
async fn channel_vendor_icon_out(
    app: &BusinessState,
    channel: &channels::ChannelRow,
) -> Option<String> {
    match manifest_for_channel(app, channel) {
        Ok(m) => m.icon_key.map(str::to_string),
        Err(_) => None,
    }
}

/// 虚拟模型对外 JSON:is_active 归一为布尔(BP §4 INTEGER → 契约 boolean,
/// 与 physical_models 的 public_physical 同一纪律);RECTIFY_V1 D2 增平台三价;
/// CALIBER_V1:三价改 USD/1M 口径(input/output/cache)+ 模态声明;
/// PRISM_V1 D1:price_multiplier(有效价 = 单价 × 倍率,计费唯一口径)。
/// APOGEE D3.2:存储 micro-USD/1M 整数 + 千分比倍率,出参边界除回
/// (契约 = USD/1M 十进制与倍率十进制,零变化)。
fn public_virtual(r: &virtual_models::VirtualModelRow) -> Value {
    // LAWRENCIUM_V1 D5(令⑧):出参三分 —— 基准价(可编辑)/ 双倍率 / 有效价(计算值)。
    // `input_price` 等保留「基准价」语义 = 编辑表单回填源;消费者目录另出有效售价。
    let sale = r.effective_sale_rates();
    let purchase = r.effective_purchase_rates();
    // WO-141 令⑬:厂商归因 = 名称派生(识别单源 = vendor_registry 白名单,
    // 与目录面 vendor_key 同源;前端厂商筛选与图标单源取此)。
    let (derived_key, derived_name) =
        hermes_router_usage_sqlite::vendor_registry::classify_with_name(&r.name);
    let (vendor_key, vendor_display_name) = match r
        .vendor_key
        .as_deref()
        .map(str::trim)
        .filter(|k| !k.is_empty())
    {
        Some(key) => (
            Some(key.to_string()),
            if derived_key.as_ref() == key {
                derived_name
            } else {
                key.to_string()
            },
        ),
        None => {
            let key = derived_key.to_string();
            ((!key.is_empty()).then_some(key), derived_name)
        }
    };
    let list = |raw: &str| -> Value {
        serde_json::from_str::<Vec<String>>(raw)
            .unwrap_or_default()
            .into()
    };
    let opt_list = |raw: &Option<String>| -> Value {
        raw.as_deref()
            .and_then(|s| serde_json::from_str::<Vec<String>>(s).ok())
            .unwrap_or_default()
            .into()
    };
    json!({
        "id": r.id, "name": r.name, "description": r.description,
        "vendor_key": vendor_key,
        "vendor_display_name": vendor_display_name,
        "input_price": db::money::micros_to_usd(r.input_price),
        "output_price": db::money::micros_to_usd(r.output_price),
        "cache_price": db::money::micros_to_usd(r.cache_price),
        // URANIUM D5(业主第九十一次令⑥):缓存写价出参(094 落库)
        "cache_write_price": db::money::micros_to_usd(r.cache_write_price),
        // LAWRENCIUM D5:双倍率(十进制;1.0 = 1×)+ 原始 ppm(机读;TG05/D3 走 ppm_to_ratio 单点)
        "sale_multiplier": hermes_router_commerce::billing::ppm_to_ratio(r.sale_multiplier_ppm),
        "purchase_multiplier": hermes_router_commerce::billing::ppm_to_ratio(r.purchase_multiplier_ppm),
        "sale_multiplier_ppm": r.sale_multiplier_ppm,
        "purchase_multiplier_ppm": r.purchase_multiplier_ppm,
        // 有效价(基准 × 倍率;呈现/对账用,不参与编辑回填)
        "sale_input_price": db::money::micros_to_usd(sale.input_per_mtok),
        "sale_output_price": db::money::micros_to_usd(sale.output_per_mtok),
        "sale_cache_price": db::money::micros_to_usd(sale.cache_per_mtok),
        "sale_cache_write_price": db::money::micros_to_usd(sale.cache_write_per_mtok),
        "sale_price_per_request": db::money::micros_to_usd(sale.price_per_request_micros),
        "purchase_input_price": db::money::micros_to_usd(purchase.input_per_mtok),
        "purchase_output_price": db::money::micros_to_usd(purchase.output_per_mtok),
        "purchase_cache_price": db::money::micros_to_usd(purchase.cache_per_mtok),
        "purchase_cache_write_price": db::money::micros_to_usd(purchase.cache_write_per_mtok),
        "purchase_price_per_request": db::money::micros_to_usd(
            purchase.price_per_request_micros,
        ),
        // 15D D02:双计价(模式 + 按次单价 USD/call)
        "pricing_mode": r.pricing_mode,
        "price_per_request": db::money::micros_to_usd(r.price_per_request_micros),
        // PLUTONIUM_V1 D4：备注元数据（上下文/最大输出不参与路由/计费）
        "context_window": r.context_window,
        "max_output_tokens": r.max_output_tokens,
        // WO-164 令④⑤:同步模态 + 自由标签 + 同步锁
        "input_modalities": opt_list(&r.input_modalities),
        "output_modalities": opt_list(&r.output_modalities),
        "tags": list(&r.tags),
        "metadata_sync_locked": r.metadata_sync_locked != 0,
        "metadata_synced_at": r.metadata_synced_at,
        // COBALT_V1 D14(V355):档位(普通/测试/免费)+ D12(V352):同步锁
        "model_tier": r.model_tier,
        "price_sync_locked": r.price_sync_locked != 0,
        "is_active": r.is_active != 0,
        // WO-154 令⑤:策略挂靠回显(缺省 NULL = 跟随 priority_weight)。旧列
        // `routing_strategy` 已物理退役,编辑表单以本键为唯一回填源。
        "routing_policy_id": r.routing_policy_id,
        "created_at": r.created_at,
    })
}

/// APOGEE D3.2 API 边界换算单源(USD/1M 十进制 → micro-USD/1M 整数;
/// 上界保险丝 = 1_000_000 USD/1M,越界 400 `invalid_price`)。
/// 三价(USD/1M tokens)→ micro-USD 整数。域 = 有限 ∧ 0 ≤ v ≤ 1e6;越界 400
/// `invalid_price`。**负值必须拒绝而非静默钳 0**(DID-V-008):负数单价属录入
/// 事故,静默转「免费模型」会直接造成计费面收入泄漏,且与文档负例口径冲突。
fn vm_price_to_micros(v: f64) -> Result<i64, GatewayError> {
    const MAX_USD_PER_M: f64 = 1_000_000.0;
    if !v.is_finite() || v < 0.0 {
        return Err(GatewayError::bad_request(
            "price must be a finite non-negative number (USD per 1M tokens)",
        )
        .with_code("invalid_price"));
    }
    if v > MAX_USD_PER_M {
        return Err(GatewayError::bad_request(&format!(
            "price must not exceed {MAX_USD_PER_M} USD per 1M tokens"
        ))
        .with_code("invalid_price"));
    }
    Ok(db::money::usd_to_micros(v))
}

/// PLUTONIUM_V1 D4：可选正整数备注域（空 = 保留/不设；0/负 = 400）。
fn optional_positive(v: Option<i64>, field: &str) -> Result<Option<i64>, GatewayError> {
    match v {
        None => Ok(None),
        Some(n) if n > 0 => Ok(Some(n)),
        Some(_) => Err(GatewayError::bad_request(&format!("{field} must be > 0"))
            .with_code("invalid_marketplace_meta")),
    }
}

/// PLUTONIUM_V1 D4：平台模型备注元数据（上下文/最大输出）。
/// FERRUM_V1 D5：倍率槽位随订阅倍率域退役（101 迁移）；仅剩两枚备注列。
type VmMarketplaceMeta = (Option<i64>, Option<i64>);

/// PLUTONIUM_V1 D4：平台模型备注解析。
fn resolve_vm_marketplace_meta(
    body: &VirtualModelRequest,
    _create: bool,
) -> Result<VmMarketplaceMeta, GatewayError> {
    Ok((
        optional_positive(body.context_window, "context_window")?,
        optional_positive(body.max_output_tokens, "max_output_tokens")?,
    ))
}

/// api_base 指向私网/环回/链路本地地址的 SSRF 守卫族已退役(MERIDIAN_V1 D1:
/// Base URL 零限制 —— 守卫 fail-open 且存在 DNS-TOCTOU 缺口,渠道配置仅管理员
/// 可达,自部署内网对接为一等场景;所有者拍板完全移除)。

// ─── Virtual models ──────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
struct VirtualModelRequest {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    description: Option<String>,
    /// 平台定价(CALIBER_V1:USD/1M 三价 input/output/cache;缺省保留/创建缺省 0)
    #[serde(default)]
    input_price: Option<f64>,
    #[serde(default)]
    output_price: Option<f64>,
    #[serde(default)]
    cache_price: Option<f64>,
    /// LAWRENCIUM_V1 D5(令⑧):**出售倍率 / 收购倍率**(十进制;1.0 = 1×)。
    /// ROENTGENIUM TG07:缺省分档 = 创建 normal 1.0 / free·test 0.0,更新保留;
    /// `purchase_multiplier ≤ sale_multiplier`(违反 400 `purchase_price_exceeds_sale`);
    /// free 档售出倍率仅 0(违反 400 `free_multiplier_must_be_zero`)。
    #[serde(default)]
    sale_multiplier: Option<f64>,
    #[serde(default)]
    purchase_multiplier: Option<f64>,
    /// 档位(COBALT_V1 D14 / V355):`normal|test|free`;缺省保留/创建缺省 normal。
    /// 写路径按档位自动补名后缀(`:test`/`:free`);ROENTGENIUM TG07 起**类型与
    /// 价格/计价模式彻底解耦**(指标禁改写价格;免费/测试由售出倍率实现最终价,
    /// 缺省 0;档位仅派生 payer 与可见性)。
    #[serde(default)]
    model_tier: Option<String>,
    /// 最大并发数(VENDOR_V1 D7 → FERRUM_V1 D5 退役):请求体携带即被 serde
    /// 忽略(限额域零残留;字段留着只作历史识别,不再有写路径)。
    /// 15D D02:计价模式 `per_token|per_request`(缺省保留/创建缺省 per_token)。
    /// 非法值 400 `invalid_pricing_mode`;`per_request` 时三价为观测值,按次价计费。
    #[serde(default)]
    pricing_mode: Option<String>,
    /// 15D D02:按次单价(USD/call;`per_request` 模式下的应付恒值;0 = 免费按次)。
    /// 仅当模式显式切到 per_request 时消费;越界(非有限/负)400 `invalid_price`。
    #[serde(default)]
    price_per_request: Option<f64>,
    /// 兼容保留：倍率输入已退役（计划删除；服务端忽略）。
    /// PLUTONIUM_V1 D4：上下文窗口（备注，不参与路由/校验/计费）。
    #[serde(default)]
    context_window: Option<i64>,
    /// PLUTONIUM_V1 D4：最大输出（备注，不参与路由/校验/计费）。
    #[serde(default)]
    max_output_tokens: Option<i64>,
    /// 模态声明(闭集 text/image/audio/video/pdf;同步未覆盖时手工配置)。
    #[serde(default)]
    input_modalities: Option<Vec<String>>,
    #[serde(default)]
    output_modalities: Option<Vec<String>>,
    /// 显式厂商键(空 = 回落按名派生)。
    #[serde(default)]
    vendor_key: Option<String>,
    #[serde(default)]
    is_active: Option<bool>,
    /// COBALT_V1 D12(V352):价格同步锁(1 = 同步不覆写本行三价)。缺省 = 保留。
    #[serde(default)]
    price_sync_locked: Option<bool>,
    /// WO-164 令⑤:平台模型自由标签(最多 16 个、每个 ≤32 字符;去重)。
    #[serde(default)]
    tags: Option<Vec<String>>,
    /// WO-164 令④:元数据同步锁(1 = 同步不覆写上下文/模态)。缺省 = 保留。
    #[serde(default)]
    metadata_sync_locked: Option<bool>,
    // VERTEX_V1 D5(REQ-09):行级公开位与其旁路写通道整体退役(032 删列);
    // VANTAGE_V1 D10 进一步移除目录访问位 —— 平台模型既无「公开/私有」二态,
    // 也无「是否对外可见」的全局开关,可见性唯一由订阅计划挂靠决定(V16)。
    // COBALT_V1 D12(V352):`price_multiplier` 与旧原价锁定位两字段随
    // 「第二价格轨」整体退役 —— 携带即被 serde 忽略(零兼容;业主「没有两种价格」)。
}

/// `GET /admin/model-sync/status` —— 模型数据同步器统一状态(UNBIOCTIUM 批5 令⑦)。
///
/// 一个入口呈现全部同步任务面:目录同步(models.dev 元数据/上下文窗/模态/推理)
/// ＋价格同步三源(**价格同步是数据同步器的一部分**)+ 两轨自动同步开关/间隔
/// ＋近期运行史(目录腿与价格腿共用 `price_sync_runs`,source 前缀区分)。
async fn model_sync_status(
    State(app): State<BusinessState>,
    _admin: AdminContext,
) -> Result<Json<Value>, GatewayError> {
    use crate::price_sync::PriceSourceKind;
    let st = crate::price_sync::status(&app.pool).await?;
    let sources = crate::db::catalog::list_sources(&app.pool).await?;
    let runs = crate::db::catalog::recent_runs(&app.pool, None, 10).await?;
    let runs: Vec<Value> = runs
        .iter()
        .map(|r| {
            json!({
                // AX6:出参键禁用退役词「source」——运行史的任务标识出参名 = task
                "task": r.source,
                "started_at": r.started_at,
                "finished_at": r.finished_at,
                "duration_ms": r.duration_ms,
                "fetched": r.fetched,
                "updated": r.updated,
                "skipped_locked": r.skipped_locked,
                "unmatched": r.unmatched,
                "error": r.error,
            })
        })
        .collect();
    Ok(Json(json!({
        "price": {
            "total": st.total,
            "synced": st.synced,
            "locked": st.locked,
            // YTTERBIUM_V1 D5(令⑤):源清单携带口径元数据 —— 前端不再写死换算假设
            // 单源:models.dev(业主 2026-12-03;其余价格源已移除)。
            "sources": [
                { "id": PriceSourceKind::ModelsDev.as_str(), "url": PriceSourceKind::ModelsDev.url(), "unit": PriceSourceKind::ModelsDev.unit().as_str() },
            ],
        },
        "catalog": {
            "sources": sources.iter().map(crate::api::catalog::source_json).collect::<Vec<_>>(),
        },
        "auto_sync": {
            "price_enabled": db::settings::price_auto_sync_enabled(&app.pool).await?,
            "price_interval_hours": db::settings::price_sync_interval_hours(&app.pool).await?,
            "catalog_enabled": db::settings::catalog_auto_sync_enabled(&app.pool).await?,
            "catalog_interval_hours": db::settings::catalog_sync_interval_hours(&app.pool).await?,
        },
        "recent_runs": runs,
    })))
}

/// 502 fail-closed(库零写入)—— 价格同步腿(沿用既有码,零新增登记)。
fn price_sync_error(e: impl std::fmt::Display) -> GatewayError {
    GatewayError::new(
        StatusCode::BAD_GATEWAY,
        hermes_router_platform::error::ApiError::new(
            format!("price sync failed: {e}"),
            hermes_router_platform::error::ERROR_TYPE_SERVER,
        )
        .with_code("price_sync_failed"),
    )
}

/// 502 fail-closed(库零写入)—— 目录同步腿(沿用既有码,零新增登记)。
fn catalog_sync_error(e: impl std::fmt::Display) -> GatewayError {
    GatewayError::new(
        StatusCode::BAD_GATEWAY,
        hermes_router_platform::error::ApiError::new(
            format!("catalog sync failed: {e}"),
            hermes_router_platform::error::ERROR_TYPE_SERVER,
        )
        .with_code("catalog_sync_failed"),
    )
}

/// `POST /admin/model-sync/{task}/run` —— 显式触发一个同步任务(令⑦统一入口)。
///
/// task ∈ `catalog|models_dev`:catalog = models.dev 目录同步(元数据/上下文窗/
/// 模态/推理/参考价);models_dev = models.dev 价格同步。出站经 `AppState.http`
/// 单源(V304);抓取/解析失败 ⇒ 502 fail-closed,库零写入。其余任务已移除(404)。
/// POST /admin/model-sync/metadata/run:目录元数据 → 平台模型(WO-164 令④)。
async fn run_model_metadata_sync(
    State(app): State<BusinessState>,
    _admin: AdminContext,
) -> Result<Json<Value>, GatewayError> {
    Ok(Json(crate::catalog::metadata_sync::run(&app.pool).await?))
}

async fn run_model_sync(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(task): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    if task == "catalog" {
        return match crate::catalog::sync::sync_models_dev(&app.pool, &app.http, true).await {
            Ok(updated) => {
                app.metrics.record_catalog_sync("models_dev", true);
                Ok(Json(crate::api::catalog::sync_result_json(
                    "models_dev",
                    updated,
                )))
            }
            Err(e) => {
                app.metrics.record_catalog_sync("models_dev", false);
                Err(catalog_sync_error(e))
            }
        };
    }
    use crate::price_sync::PriceSourceKind;
    if task != "models_dev" && task != "models.dev" {
        return Err(GatewayError::admin_not_found());
    }
    let kind = PriceSourceKind::ModelsDev;
    match crate::price_sync::run_sync(&app.pool, &app.http, kind).await {
        Ok(o) => {
            app.metrics.record_catalog_sync(kind.as_str(), true);
            Ok(Json(json!({
                "price_source": kind.as_str(),
                // YTTERBIUM_V1 D5(令⑤):出参补 partial 两轴 —— 源内部分价缺失条数与
                // 「只写了 input/cache」的命中数,使「通用、准确」可被测量。
                "unit": kind.unit().as_str(),
                "fetched": o.fetched,
                "updated": o.updated,
                "skipped_locked": o.skipped_locked,
                "unmatched": o.unmatched,
                "partial_source": o.partial_source,
                "partial_hit": o.partial_hit,
            })))
        }
        Err(e) => {
            app.metrics.record_catalog_sync(kind.as_str(), false);
            Err(price_sync_error(e))
        }
    }
}

/// `POST /admin/channels/{id}/probe` —— 只探可达性(任意 HTTP 响应即可达),
/// 计时到响应头(TTFB);**不触碰熔断器/健康表**(职责分离)。
async fn probe_channel(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
) -> Result<Json<Value>, GatewayError> {
    let endpoints = channel_endpoints::list_for_channel(&app.pool, id).await?;
    let Some(ep) = endpoints
        .iter()
        .find(|e| e.is_active())
        .or_else(|| endpoints.first())
    else {
        return Err(
            GatewayError::bad_request("channel has no endpoint to probe")
                .with_code("probe_no_endpoint"),
        );
    };
    let started = std::time::Instant::now();
    let result = app
        .http
        .get(&ep.base_url)
        .timeout(std::time::Duration::from_secs(8))
        .send()
        .await;
    let latency_ms = started.elapsed().as_millis() as i64;
    Ok(Json(match result {
        Ok(resp) => json!({
            "reachable": true,
            "status": resp.status().as_u16(),
            "latency_ms": latency_ms,
            "degraded": latency_ms > 6000,
            "base_url": ep.base_url,
            "probe": "reachability_only",
        }),
        Err(e) => json!({
            "reachable": false,
            "status": Value::Null,
            "latency_ms": latency_ms,
            "degraded": false,
            "base_url": ep.base_url,
            "error": if e.is_timeout() { "timeout" } else if e.is_connect() { "connect" } else { "network" },
            "probe": "reachability_only",
        }),
    }))
}

// ─── PLATINUM_V2 D2/D4:模型目录管理面 ────────────────────────────────────────

/// `GET /admin/usage/speed` —— 速度与首字中位数(PLATINUM_V2 D6)。
///
/// 精确档:代理行、有首字、completion ≥ 100、生成期(latency−ttft) ≥ 100ms;
/// 估算档:会话导入行、completion ≥ 200、latency ≥ 1000ms(分母含首字等待)。
/// 速度 = 分子分母和除,不是逐条平均;首字取中位数(长尾抗性)。
/// UNBIOCTIUM 批5 令⑧:统计口径随筛选器 —— `user_id|virtual_model|channel_id|from|to`
/// 与 summary 同名同义;窗口缺省仍近 7 天,显式 from/to 即随筛选器。
#[derive(Debug, Default, Deserialize)]
struct SpeedQuery {
    /// SELENIUM_V1 D6(V178):UTC epoch 整数秒(`to` 排他)
    #[serde(default)]
    from: Option<String>,
    #[serde(default)]
    to: Option<String>,
    #[serde(default)]
    tz_offset_minutes: Option<i32>,
    /// DA-04:切换点日程(升序 `epoch:offset` 逗号串;缺省 = 恒定偏移)
    #[serde(default)]
    tz_transitions: Option<String>,
    #[serde(default)]
    user_id: Option<String>,
    /// ZENITH D9:username 模糊筛(与 summary 同尺,LIKE + ESCAPE 转义)
    #[serde(default)]
    username: Option<String>,
    #[serde(default)]
    virtual_model: Option<String>,
    #[serde(default)]
    channel_id: Option<i64>,
}

async fn admin_usage_speed(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Query(q): Query<SpeedQuery>,
) -> Result<Json<Value>, GatewayError> {
    let range = super::reports::normalize_range(
        &q.from,
        &q.to,
        q.tz_offset_minutes,
        q.tz_transitions.as_deref(),
        Some(7),
        app.gateway_settings.load().usage_max_range_days,
    )?;
    let (from, to, _tz) = range.as_tuple();
    let from = from.unwrap_or(0);
    let to = to.unwrap_or_else(|| crate::db::now_epoch().epoch());
    let vm_id = resolve_vm_id_global(&app, q.virtual_model.as_deref()).await?;
    // UNQUADUNIUM_V1 令⑫:单用户搜索框 → UUID/邮箱命中升级为 user_id 精确筛选
    let (user_id, username) =
        resolve_usage_user(&app.pool, q.user_id.clone(), q.username.clone()).await;
    let filter = hermes_router_usage_sqlite::call_logs::SpeedFilter {
        user_id,
        username,
        virtual_model_id: vm_id,
        channel_id: q.channel_id,
    };
    let agg = hermes_router_usage_sqlite::call_logs::speed_aggregate(&app.pool, from, to, &filter)
        .await?;
    let median = |rows: Vec<Option<i64>>| -> Option<f64> {
        let mut vals: Vec<i64> = rows.into_iter().flatten().filter(|v| *v >= 0).collect();
        if vals.is_empty() {
            return None;
        }
        vals.sort_unstable();
        let mid = vals.len() / 2;
        Some(if vals.len().is_multiple_of(2) {
            (vals[mid - 1] as f64 + vals[mid] as f64) / 2.0
        } else {
            vals[mid] as f64
        })
    };
    let exact_ttft =
        hermes_router_usage_sqlite::call_logs::ttft_samples(&app.pool, from, to, false, &filter)
            .await?;
    let est_ttft =
        hermes_router_usage_sqlite::call_logs::ttft_samples(&app.pool, from, to, true, &filter)
            .await?;
    let tps = |out: i64, ms: i64| -> Option<f64> {
        (out > 0 && ms > 0).then_some(out as f64 / (ms as f64 / 1000.0))
    };
    Ok(Json(json!({
        "from": from,
        "to": to,
        "exact": {
            "samples": agg.exact_samples,
            "output_tokens": agg.exact_output_tokens,
            "generation_ms": agg.exact_generation_ms,
            "tokens_per_second": tps(agg.exact_output_tokens, agg.exact_generation_ms),
            "first_token_samples": agg.exact_ttft_samples,
            "first_token_median_ms": median(exact_ttft),
        },
        "estimated": {
            "samples": agg.estimated_samples,
            "output_tokens": agg.estimated_output_tokens,
            "duration_ms": agg.estimated_duration_ms,
            "tokens_per_second": tps(agg.estimated_output_tokens, agg.estimated_duration_ms),
            "first_token_samples": agg.estimated_ttft_samples,
            "first_token_median_ms": median(est_ttft),
        },
        "formula": "Σ output_tokens / (Σ generation_ms / 1000); first_token = median(ttft_ms)",
    })))
}

async fn list_catalog_models(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Query(q): Query<ListPageQuery>,
) -> Result<Json<Value>, GatewayError> {
    let (limit, offset, page, page_size) = page_window(&app.gateway_settings.load(), &q);
    let rows = crate::db::catalog::list_entries(&app.pool, q.q.as_deref(), limit, offset).await?;
    let data: Vec<Value> = rows.iter().map(crate::api::catalog::entry_json).collect();
    Ok(Json(json!({
        "data": data,
        "page": page,
        "page_size": page_size,
    })))
}

async fn list_catalog_sources(
    State(app): State<BusinessState>,
    _admin: AdminContext,
) -> Result<Json<Value>, GatewayError> {
    let rows = crate::db::catalog::list_sources(&app.pool).await?;
    Ok(Json(json!({
        "data": rows.iter().map(crate::api::catalog::source_json).collect::<Vec<_>>()
    })))
}

#[derive(Debug, Deserialize)]
struct CatalogSourceUpdate {
    enabled: Option<bool>,
    priority: Option<i64>,
    url: Option<String>,
}

async fn update_catalog_source(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(kind): Path<String>,
    Json(body): Json<CatalogSourceUpdate>,
) -> Result<Json<Value>, GatewayError> {
    let ok = crate::db::catalog::update_source(
        &app.pool,
        &kind,
        body.enabled,
        body.priority,
        body.url.as_deref(),
    )
    .await?;
    if !ok {
        return Err(GatewayError::bad_request("unknown catalog source"));
    }
    Ok(Json(json!({ "updated": true })))
}

#[derive(Debug, Deserialize)]
struct CatalogImportQuery {
    channel_id: Option<i64>,
}

async fn import_catalog_models(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Query(q): Query<CatalogImportQuery>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, GatewayError> {
    let channel_id = q.channel_id.unwrap_or(0);
    match crate::catalog::sync::apply_provider_catalog(&app.pool, &body, channel_id, 50).await {
        Ok(report) => Ok(Json(json!({
            "updated": report.changed,
            "added": report.added,
            "fields": report.fields,
        }))),
        Err(e) => Err(GatewayError::bad_request(&e).with_code("catalog_import_failed")),
    }
}

/// POST /admin/catalog/snapshots/{id}/restore —— 快照回退(ROENTGENIUM TG08 D5;
/// 失败回退面:把快照条目走**合并路径**重放,人工覆盖恒胜、幂等;运行史
/// `catalog:restore:{id}` 留证,admin_events 中间件自动记账)。
async fn restore_catalog_snapshot(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
) -> Result<Json<Value>, GatewayError> {
    let rows = crate::db::catalog::get_snapshot_payload(&app.pool, id)
        .await
        .map_err(GatewayError::from)?
        .ok_or_else(GatewayError::admin_not_found)?;
    // 行 → 记录往返:快照载荷即 CatalogEntryRow 的 JSON 形,字段一一对应。
    let now = hermes_core_primitives::time::now_epoch();
    let records: Vec<crate::catalog::CatalogRecord> = rows
        .iter()
        .map(|row| crate::catalog::CatalogRecord {
            normalized_id: row.normalized_id.clone(),
            canonical_id: row.canonical_id.clone(),
            display_name: row.display_name.clone(),
            vendor_key: row.vendor_key.clone(),
            family_key: row.family_key.clone(),
            context_window: row.context_window,
            max_output_tokens: row.max_output_tokens,
            input_modalities: row
                .input_modalities
                .as_ref()
                .and_then(|v| serde_json::from_str::<Vec<String>>(v).ok()),
            output_modalities: row
                .output_modalities
                .as_ref()
                .and_then(|v| serde_json::from_str::<Vec<String>>(v).ok()),
            reasoning: row.reasoning.map(|v| v != 0),
            reasoning_efforts: row
                .reasoning_efforts
                .as_ref()
                .and_then(|v| serde_json::from_str::<Vec<String>>(v).ok()),
            release_date: row.release_date.clone(),
            deprecated: row.deprecated != 0,
            source: row.source.clone(),
            source_ref: row.source_ref.clone(),
            source_priority: row.source_priority,
            confidence: row.confidence,
            fetched_at: row.fetched_at,
            ref_input_price: row.ref_input_price,
            ref_output_price: row.ref_output_price,
            ref_cache_read_price: row.ref_cache_read_price,
            ref_cache_write_price: row.ref_cache_write_price,
        })
        .collect();
    let ids: Vec<String> = records.iter().map(|r| r.normalized_id.clone()).collect();
    let overrides = crate::db::catalog::load_overrides_batch(&app.pool, &ids)
        .await
        .map_err(GatewayError::from)?;
    let report = crate::catalog::apply_records(&app.pool, &records, &overrides, now)
        .await
        .map_err(GatewayError::from)?;
    // 回退运行史留证(append-only;fail-open 不阻断)
    let _ = crate::db::catalog::insert_run(
        &app.pool,
        &crate::db::catalog::SyncRun {
            source: format!("catalog:restore:{id}"),
            started_at: now,
            finished_at: Some(hermes_core_primitives::time::now_epoch()),
            updated: report.changed as i64,
            detail_json: Some(
                json!({ "restored_from": id, "added": report.added, "fields": report.fields })
                    .to_string(),
            ),
            ..crate::db::catalog::SyncRun::default()
        },
    )
    .await;
    app.metrics.record_catalog_sync("models_dev", true);
    Ok(Json(json!({
        "restored_from": id,
        "updated": report.changed,
        "added": report.added,
    })))
}

#[derive(Debug, Deserialize)]
struct CatalogOverrideBody {
    field: String,
    value: Value,
}

async fn set_catalog_override(
    State(app): State<BusinessState>,
    admin: AdminContext,
    Path(id): Path<String>,
    Json(body): Json<CatalogOverrideBody>,
) -> Result<Json<Value>, GatewayError> {
    const FIELDS: &[&str] = &[
        "context_window",
        "max_output_tokens",
        "input_modalities",
        "output_modalities",
        "reasoning",
        "reasoning_efforts",
        "display_name",
        "release_date",
        "deprecated",
        "canonical_id",
    ];
    if !FIELDS.contains(&body.field.as_str()) {
        return Err(GatewayError::bad_request("unknown catalog override field")
            .with_code("invalid_override_field"));
    }
    let actor = admin.0.user_id.clone();
    crate::db::catalog::set_override(&app.pool, &id, &body.field, &body.value, Some(&actor))
        .await?;
    Ok(Json(json!({ "updated": true })))
}

#[derive(Debug, Deserialize)]
struct FieldQuery {
    field: String,
}

async fn delete_catalog_override(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<String>,
    Query(q): Query<FieldQuery>,
) -> Result<Json<Value>, GatewayError> {
    let deleted = crate::db::catalog::delete_override(&app.pool, &id, &q.field).await?;
    Ok(Json(json!({ "deleted": deleted })))
}

async fn list_virtual_models(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Query(q): Query<ListPageQuery>,
) -> Result<Json<Value>, GatewayError> {
    let (limit, offset, page, page_size) = page_window(&app.gateway_settings.load(), &q);
    // ORION_V1 D6:平台模型列表支持 name 模糊搜索(与上游模型页同范式)。
    // WO-141 令⑬:厂商筛选 = 名称派生归因(vendor_registry 白名单单源);
    // 过滤后内存分页(平台模型量级有界;total = 过滤后计数,与 SQL 分页同形,
    // 排序同 `list` 的 name 序)。
    let vendor_filter = q.vendor.as_deref().filter(|s| !s.is_empty() && *s != "all");
    let (rows, total) = match vendor_filter {
        Some(vk) => {
            let all = virtual_models::list(&app.pool).await?;
            let matched: Vec<virtual_models::VirtualModelRow> = all
                .into_iter()
                .filter(|r| q.q.as_deref().is_none_or(|qq| r.name.contains(qq)))
                .filter(|r| {
                    hermes_router_usage_sqlite::vendor_registry::classify(&r.name).as_ref() == vk
                })
                .collect();
            let total = matched.len() as i64;
            (
                matched
                    .into_iter()
                    .skip(offset.max(0) as usize)
                    .take(limit.max(0) as usize)
                    .collect(),
                total,
            )
        }
        None => virtual_models::list_paged(&app.pool, q.q.as_deref(), limit, offset).await?,
    };
    // CADMIUM_V1 R9b(AC-17 运营面):每模型**此刻可服务腿数**(R2 同源谓词,
    // V140 一谓词第三消费点)。列表面派生观测列 —— 可服务腿 < 2 ⇒ 策略与权重
    // 是死配置,前端据此显「failover 未生效」徽标;详情/写响应不带此键
    // (非契约键,缺省 = 前端不出提示而非猜 0)。
    let legs = route_targets::routable_leg_counts(&app.pool).await?;
    // GERMANIUM_V1 D6(业主令③「可用率」):分子分母同表两聚合一并派生 ——
    // 可服务腿 / 登记腿。判据仍只出自 ROUTABLE_WHERE 一处(CD-14c 禁手写启停尺)。
    let registered = route_targets::registered_leg_counts(&app.pool).await?;
    // WO-154 令⑤:策略列呈现 = 生效策略 kind(NULL 挂靠 = 缺省 priority_weight)。
    // 一次全量读注册表(行数有界),禁按行 N+1 查询。
    let policy_kinds: std::collections::HashMap<i64, String> =
        db::routing_policies::list_policies(&app.pool)
            .await?
            .into_iter()
            .map(|p| (p.id, p.kind))
            .collect();
    let items: Vec<Value> = rows
        .iter()
        .map(|r| {
            let mut v = public_virtual(r);
            v["routable_legs"] = json!(legs.get(&r.id).copied().unwrap_or(0));
            v["registered_legs"] = json!(registered.get(&r.id).copied().unwrap_or(0));
            v["routing_policy_kind"] = json!(r
                .routing_policy_id
                .and_then(|id| policy_kinds.get(&id).cloned()));
            v
        })
        .collect();
    // WO-141 令⑬:厂商选项 = 全量去重(不受筛选影响 ⇒ 选项稳定、筛选自洽);
    // 展示名 = 白名单 display_name,空回落键名;other/unknown 哨兵不出选项。
    let mut seen = std::collections::BTreeMap::new();
    for r in virtual_models::list(&app.pool).await? {
        let (k, n) = hermes_router_usage_sqlite::vendor_registry::classify_with_name(&r.name);
        seen.entry(k).or_insert(n);
    }
    let vendors: Vec<Value> = seen
        .into_iter()
        .filter(|(k, _)| k.as_ref() != "other" && k.as_ref() != "unknown")
        .map(|(k, n)| json!({ "key": k, "label": if n.is_empty() { k.to_string() } else { n } }))
        .collect();
    Ok(Json(json!({
        "virtual_models": items,
        "total": total,
        "page": page,
        "page_size": page_size,
        "vendors": vendors,
    })))
}

/// 15D D02:计价模式 + 按次单价解析(闭集 + 域校验;与 `resolve_tier` 同批消费)。
///
/// LAWRENCIUM_V1 D6(令⑩):**类型不影响价格** —— free/test 档可自由设价;
/// 类型只决定 payer(平台代付),不再强制按次价 0。
fn resolve_pricing(
    pricing_mode: &str,
    price_per_request: f64,
) -> Result<(&'static str, i64), GatewayError> {
    use hermes_router_commerce::billing::PricingMode;
    let mode = PricingMode::parse(pricing_mode).ok_or_else(|| {
        GatewayError::bad_request("pricing_mode must be one of: per_token, per_request")
            .with_code("invalid_pricing_mode")
    })?;
    let micros = vm_price_to_micros(price_per_request)?;
    Ok((mode.as_str(), micros))
}

async fn create_virtual_model(
    State(app): State<BusinessState>,
    admin: AdminContext,
    Json(body): Json<VirtualModelRequest>,
) -> Result<Response, GatewayError> {
    let (context_window, max_output_tokens) = resolve_vm_marketplace_meta(&body, true)?;
    let name = body.name.unwrap_or_default().trim().to_string();
    if name.is_empty() || name.chars().any(char::is_whitespace) {
        return Err(GatewayError::bad_request(
            "virtual model name is required, no whitespace",
        ));
    }
    // VERTEX_V1 D1:平台模型模态声明随列与门禁一并退役(V9 能力无关)
    // FERRUM_V1 D5:max_concurrency 随限额域退役(101 迁移;请求体不再消费)。
    // COBALT_V1 D14(V355):档位(创建缺省 normal)+ 名后缀归一。
    // (DUBNIUM D8 修准已被 ROENTGENIUM TG07 再改判:类型与价格彻底解耦 ——
    //  零价 normal 合法,档位/售价不再约束映射与创建;免费/测试的最终价由
    //  售出倍率实现(缺省 0),不通过改写价格。)
    // COBALT_V1 D12(V352):计价倍率整体退役 —— 三价即最终价(无第二轨)。
    let tier = body.model_tier.as_deref().unwrap_or("normal");
    let (norm_name, input_price, output_price, cache_price) = resolve_tier(
        &name,
        tier,
        vm_price_to_micros(body.input_price.unwrap_or(0.0))?,
        vm_price_to_micros(body.output_price.unwrap_or(0.0))?,
        vm_price_to_micros(body.cache_price.unwrap_or(0.0))?,
    )?;
    // 15D D02:双计价(创建缺省 per_token / 按次价 0 = 免费按次)
    // ROENTGENIUM TG07:计价模式与价格自由配置,档位不参与解析。
    let (pricing_mode, per_request_micros) = resolve_pricing(
        body.pricing_mode.as_deref().unwrap_or("per_token"),
        body.price_per_request.unwrap_or(0.0),
    )?;
    // LAWRENCIUM_V1 D5(令⑧):价格书双倍率(基准价 = 上方三价/按次价)。
    // ROENTGENIUM TG07:缺省分档(normal 1.0 / free·test 0.0 —— 免费/测试由
    // 售出倍率实现最终价,不由价格改写);free 档售出倍率仅 0。
    let tier_default_multiplier = if tier == "normal" { 1.0 } else { 0.0 };
    let sale_multiplier_ppm =
        vm_multiplier_to_ppm(body.sale_multiplier.unwrap_or(tier_default_multiplier))?;
    let purchase_multiplier_ppm = enforce_tier_multipliers(
        tier,
        sale_multiplier_ppm,
        body.purchase_multiplier,
        vm_multiplier_to_ppm(body.purchase_multiplier.unwrap_or(tier_default_multiplier))?,
    )?;
    validate_multipliers(sale_multiplier_ppm, purchase_multiplier_ppm)?;
    let row = virtual_models::create(
        &app.pool,
        &norm_name,
        body.description.unwrap_or_default().trim(),
        input_price,
        output_price,
        cache_price,
        tier,
        body.is_active.unwrap_or(true),
    )
    .await
    .map_err(vm_conflict_from)?;
    // 15D D02:按次列随建(第二写避免动 create 签名 = 全仓 10+ 测试构造点零扰动)
    virtual_models::set_pricing(&app.pool, row.id, pricing_mode, per_request_micros).await?;
    virtual_models::set_multipliers(
        &app.pool,
        row.id,
        sale_multiplier_ppm,
        purchase_multiplier_ppm,
    )
    .await?;
    virtual_models::set_marketplace_meta(&app.pool, row.id, context_window, max_output_tokens)
        .await?;
    // 创建路径必须消费全部元数据(WO-164 令④⑤):标签/模态/同步锁/显式厂商。
    if let Some(tags) = body.tags.as_deref() {
        let tags = normalize_model_tags(&app.pool, tags).await?;
        virtual_models::set_tags(
            &app.pool,
            row.id,
            &serde_json::to_string(&tags).unwrap_or_default(),
        )
        .await?;
    }
    if let Some(locked) = body.metadata_sync_locked {
        virtual_models::set_metadata_lock(&app.pool, row.id, locked).await?;
    }
    if body.input_modalities.is_some() || body.output_modalities.is_some() {
        let input = body
            .input_modalities
            .as_deref()
            .map(normalize_modalities)
            .transpose()?
            .map(|v| serde_json::to_string(&v).unwrap_or_default());
        let output = body
            .output_modalities
            .as_deref()
            .map(normalize_modalities)
            .transpose()?
            .map(|v| serde_json::to_string(&v).unwrap_or_default());
        virtual_models::set_modalities(&app.pool, row.id, input.as_deref(), output.as_deref())
            .await?;
    }
    if let Some(vendor_key) = body.vendor_key.as_deref() {
        virtual_models::set_vendor_key(&app.pool, row.id, Some(vendor_key)).await?;
    }
    // LAWRENCIUM_V1 D8(令⑪):改价即版本(调用冻结引用)
    virtual_models::record_price_version(&app.pool, row.id, Some(&admin.0.user_id), "create")
        .await?;
    let row = virtual_models::find_by_id(&app.pool, row.id)
        .await?
        .unwrap_or(row);
    Ok((
        StatusCode::CREATED,
        Json(json!({ "virtual_model": public_virtual(&row) })),
    )
        .into_response())
}

/// 档位归一单源(COBALT_V1 D14 / V355;ROENTGENIUM TG07 终局改判):闭集校验 + 名后缀归一。
///
/// 返回 `(归一后名, 三价)`。**类型与价格彻底解耦**(价格/计价模式自由配置且
/// 不被档位隐式改写;免费/测试的最终价由售出倍率实现,见 `enforce_tier_multiplier` /
/// `settlement_payer`)。名后缀(剥旧补新)由
/// `db::virtual_models::normalize_tier_name` 单源承担(切档即改名,文档化)。
fn resolve_tier(
    raw_name: &str,
    tier: &str,
    input: i64,
    output: i64,
    cache: i64,
) -> Result<(String, i64, i64, i64), GatewayError> {
    if !virtual_models::is_valid_tier(tier) {
        return Err(
            GatewayError::bad_request("model_tier must be one of: normal, test, free")
                .with_code("invalid_model_tier"),
        );
    }
    Ok((
        virtual_models::normalize_tier_name(raw_name, tier),
        input,
        output,
        cache,
    ))
}

/// LAWRENCIUM_V1 D5(令⑧):十进制倍率 → 整数 ppm。
/// 域 = 有限 ∧ 0 ≤ v ≤ 1000(1000× 上界);越界 400 `invalid_price`(稳定码复用)。
fn vm_multiplier_to_ppm(v: f64) -> Result<i64, GatewayError> {
    const MAX_MULTIPLIER: f64 = 1000.0;
    // NaN 也落 false ⇒ 取反即拒绝(区间判据覆盖有限性)
    if !(0.0..=MAX_MULTIPLIER).contains(&v) {
        return Err(
            GatewayError::bad_request("multiplier must be a finite number in [0, 1000]")
                .with_code("invalid_price"),
        );
    }
    Ok(hermes_router_commerce::billing::ratio_to_ppm(v))
}

/// LAWRENCIUM_V1 D5(令⑧):收购倍率 ≤ 出售倍率 —— 平台毛利非负的结构保证
/// (DB CHECK 同尺;违规是录入事故:400 显式拒绝,禁静默钳制)。
/// 稳定码复用 `purchase_price_exceeds_sale`(语义等价,免新增登记簿码)。
fn validate_multipliers(
    sale_multiplier_ppm: i64,
    purchase_multiplier_ppm: i64,
) -> Result<(), GatewayError> {
    if purchase_multiplier_ppm > sale_multiplier_ppm {
        return Err(GatewayError::bad_request(
            "purchase multiplier must not exceed sale multiplier",
        )
        .with_code("purchase_price_exceeds_sale"));
    }
    Ok(())
}

/// ROENTGENIUM TG07(第一百零八次业主令):**免费档双倍率仅 0**。
///
/// 免费/测试的最终价由售出倍率实现(缺省 0),不通过改写价格;`free` 档倍率
/// 只能为 0(档位倍率约束,非价格约束 —— 基准价仍自由设置)。判据三路:
/// ① 售出非 0 → 400 `free_multiplier_must_be_zero`(显式给值或切档保留均拒);
/// ② 收购显式给非 0 → 同码拒绝(显式矛盾不留钳制暗门);
/// ③ 收购缺省(未给值)在 free 档**结构性归 0** —— `purchase ≤ sale=0` 的
///    唯一可行值(132 迁移 DB CHECK 不变量),非静默改写:该值域内本就只有 0。
/// 返回落库用的收购倍率(free 档归 0,其余原样)。测试档倍率可随意,不设限。
fn enforce_tier_multipliers(
    tier: &str,
    sale_multiplier_ppm: i64,
    purchase_given: Option<f64>,
    purchase_multiplier_ppm: i64,
) -> Result<i64, GatewayError> {
    if tier != "free" {
        return Ok(purchase_multiplier_ppm);
    }
    if sale_multiplier_ppm != 0 {
        return Err(GatewayError::bad_request(
            "free tier sale multiplier must be 0; free is realized by the sale multiplier, not by price rewriting",
        )
        .with_code("free_multiplier_must_be_zero"));
    }
    if purchase_given.is_some_and(|v| v != 0.0) {
        return Err(GatewayError::bad_request(
            "free tier purchase multiplier must be 0; free multipliers are locked to zero",
        )
        .with_code("free_multiplier_must_be_zero"));
    }
    Ok(0)
}

fn vm_conflict_from(e: sqlx::Error) -> GatewayError {
    if db::is_unique_violation(&e) {
        GatewayError::new(
            axum::http::StatusCode::CONFLICT,
            hermes_router_platform::error::ApiError::new(
                "virtual model name already exists",
                hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
            )
            .with_code("virtual_model_name_conflict"),
        )
    } else {
        GatewayError::from(e)
    }
}

#[derive(Deserialize)]
struct ModelTagRequest {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    color: Option<String>,
    #[serde(default)]
    sort_order: Option<i64>,
    #[serde(default)]
    is_active: Option<bool>,
}

fn public_model_tag(r: &db::model_tags::ModelTagRow) -> Value {
    json!({
        "id": r.id,
        "name": r.name,
        "color": r.color,
        "sort_order": r.sort_order,
        "is_active": r.is_active != 0,
        "created_at": r.created_at,
    })
}

async fn list_model_tags(
    State(app): State<BusinessState>,
    _admin: AdminContext,
) -> Result<Json<Value>, GatewayError> {
    let rows = db::model_tags::list(&app.pool).await?;
    Ok(Json(json!({
        "model_tags": rows.iter().map(public_model_tag).collect::<Vec<_>>()
    })))
}

async fn create_model_tag(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Json(body): Json<ModelTagRequest>,
) -> Result<Response, GatewayError> {
    let name = body.name.unwrap_or_default().trim().to_string();
    if name.is_empty() || name.chars().count() > 32 || name.chars().any(char::is_control) {
        return Err(
            GatewayError::bad_request("model tag name must be 1-32 printable characters")
                .with_code("invalid_request"),
        );
    }
    let row = db::model_tags::create(
        &app.pool,
        &name,
        body.color.as_deref(),
        body.sort_order.unwrap_or(0),
        body.is_active.unwrap_or(true),
        hermes_core_primitives::time::now_epoch(),
    )
    .await
    .map_err(|e| {
        if db::is_unique_violation(&e) {
            GatewayError::bad_request(&format!("model tag '{name}' already exists"))
                .with_code("invalid_request")
        } else {
            GatewayError::from(e)
        }
    })?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "model_tag": public_model_tag(&row) })),
    )
        .into_response())
}

async fn update_model_tag(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
    Json(body): Json<ModelTagRequest>,
) -> Result<Json<Value>, GatewayError> {
    let existing = db::model_tags::find_by_id(&app.pool, id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    let row = db::model_tags::update(
        &app.pool,
        id,
        body.color.as_deref().or(existing.color.as_deref()),
        body.sort_order.unwrap_or(existing.sort_order),
        body.is_active.unwrap_or(existing.is_active != 0),
    )
    .await?
    .ok_or_else(GatewayError::admin_not_found)?;
    Ok(Json(json!({ "model_tag": public_model_tag(&row) })))
}

async fn delete_model_tag(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
) -> Result<StatusCode, GatewayError> {
    if db::model_tags::delete_if_unused(&app.pool, id).await? {
        return Ok(StatusCode::NO_CONTENT);
    }
    match db::model_tags::find_by_id(&app.pool, id).await? {
        None => Err(GatewayError::admin_not_found()),
        Some(_) => Err(
            GatewayError::bad_request("model tag is still used by a platform model")
                .with_code("invalid_request"),
        ),
    }
}

/// 公共标签库校验:每个标签必须是库内**启用**项(NOCASE),返回库内规范名。
async fn normalize_model_tags(
    pool: &sqlx::SqlitePool,
    raw: &[String],
) -> Result<Vec<String>, GatewayError> {
    let mut out: Vec<String> = Vec::new();
    for tag in raw {
        let t = tag.trim();
        if t.is_empty() {
            continue;
        }
        if t.chars().count() > 32 || t.chars().any(char::is_control) {
            return Err(
                GatewayError::bad_request("model tags must be 1-32 printable characters")
                    .with_code("invalid_request"),
            );
        }
        if out.iter().any(|e| e.eq_ignore_ascii_case(t)) {
            continue;
        }
        let resolved = db::model_tags::resolve_name(pool, t).await?;
        match resolved {
            Some((name, true)) => out.push(name),
            Some((_, false)) => {
                return Err(GatewayError::bad_request(&format!(
                    "model tag '{t}' is disabled in the tag library"
                ))
                .with_code("invalid_request"))
            }
            None => {
                return Err(GatewayError::bad_request(&format!(
                    "model tag '{t}' is not in the tag library"
                ))
                .with_code("invalid_request"))
            }
        }
    }
    if out.len() > 16 {
        return Err(
            GatewayError::bad_request("a model may have at most 16 tags")
                .with_code("invalid_request"),
        );
    }
    Ok(out)
}

/// 模态闭集归一(magpie/models.dev 交集;小写去重)。
fn normalize_modalities(raw: &[String]) -> Result<Vec<String>, GatewayError> {
    const ALLOWED: [&str; 5] = ["text", "image", "audio", "video", "pdf"];
    let mut out: Vec<String> = Vec::new();
    for item in raw {
        let m = item.trim().to_ascii_lowercase();
        if m.is_empty() {
            continue;
        }
        if !ALLOWED.contains(&m.as_str()) {
            return Err(
                GatewayError::bad_request(&format!("unsupported modality '{m}'"))
                    .with_code("invalid_request"),
            );
        }
        if !out.contains(&m) {
            out.push(m);
        }
    }
    Ok(out)
}

async fn update_virtual_model(
    State(app): State<BusinessState>,
    admin: AdminContext,
    Path(id): Path<i64>,
    Json(body): Json<VirtualModelRequest>,
) -> Result<Json<Value>, GatewayError> {
    let existing = virtual_models::find_by_id(&app.pool, id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    let (context_window, max_output_tokens) = resolve_vm_marketplace_meta(&body, false)?;
    // COBALT_V1 D12(V352):价格同步锁(缺省 = 保留)。先写 ⇒ 下方 update 返回的行含新锁态。
    if let Some(locked) = body.price_sync_locked {
        virtual_models::set_price_sync_locked(&app.pool, id, locked).await?;
    }
    let raw_name = body
        .name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .unwrap_or(&existing.name)
        .to_string();
    if raw_name.chars().any(char::is_whitespace) {
        return Err(GatewayError::bad_request(
            "virtual model name must not contain whitespace",
        ));
    }
    // FERRUM_V1 D5:max_concurrency 随限额域退役(None/请求体字段一并退役)。
    // COBALT_V1 D14(V355):档位(None = 保留)+ 名后缀归一。
    // (ROENTGENIUM TG07:类型与价格解耦 —— 档位切换不约束/不改写价格与倍率,
    //  唯一例外 = free 档售出倍率仅 0 的档位倍率约束。)
    // COBALT_V1 D12(V352):计价倍率整体退役(三价即最终价)。
    let tier = body
        .model_tier
        .clone()
        .unwrap_or_else(|| existing.model_tier.clone());
    let (name, input_price, output_price, cache_price) = resolve_tier(
        &raw_name,
        &tier,
        vm_price_to_micros(
            body.input_price
                .unwrap_or(db::money::micros_to_usd(existing.input_price)),
        )?,
        vm_price_to_micros(
            body.output_price
                .unwrap_or(db::money::micros_to_usd(existing.output_price)),
        )?,
        vm_price_to_micros(
            body.cache_price
                .unwrap_or(db::money::micros_to_usd(existing.cache_price)),
        )?,
    )?;
    // 15D D02:计价模式 / 按次单价(先解析后写;写完重取行 ⇒ 快照即时含新计价格)
    let (pricing_mode, per_request_micros) = resolve_pricing(
        body.pricing_mode
            .as_deref()
            .unwrap_or(&existing.pricing_mode),
        body.price_per_request
            .unwrap_or(db::money::micros_to_usd(existing.price_per_request_micros)),
    )?;
    // LAWRENCIUM_V1 D5(令⑧):双倍率(None = 保留现值)+ 「收购 ≤ 出售」闸。
    // ROENTGENIUM TG07:free 档售出倍率仅 0(切档保留非 0 同律拒绝)。
    let sale_multiplier_ppm = match body.sale_multiplier {
        Some(v) => vm_multiplier_to_ppm(v)?,
        None => existing.sale_multiplier_ppm,
    };
    let purchase_multiplier_ppm = match body.purchase_multiplier {
        Some(v) => vm_multiplier_to_ppm(v)?,
        None => existing.purchase_multiplier_ppm,
    };
    let purchase_multiplier_ppm = enforce_tier_multipliers(
        &tier,
        sale_multiplier_ppm,
        body.purchase_multiplier,
        purchase_multiplier_ppm,
    )?;
    validate_multipliers(sale_multiplier_ppm, purchase_multiplier_ppm)?;
    let row = virtual_models::update(
        &app.pool,
        id,
        &name,
        body.description.unwrap_or(existing.description).trim(),
        input_price,
        output_price,
        cache_price,
        &tier,
        body.is_active.unwrap_or(existing.is_active != 0),
    )
    .await
    .map_err(vm_conflict_from)?
    .ok_or_else(GatewayError::admin_not_found)?;
    virtual_models::set_pricing(&app.pool, id, pricing_mode, per_request_micros).await?;
    virtual_models::set_multipliers(&app.pool, id, sale_multiplier_ppm, purchase_multiplier_ppm)
        .await?;
    // WO-164 令④⑤:标签(去重/限长)与元数据同步锁(缺省保留)
    if let Some(tags) = body.tags.as_deref() {
        let tags = normalize_model_tags(&app.pool, tags).await?;
        virtual_models::set_tags(
            &app.pool,
            id,
            &serde_json::to_string(&tags).unwrap_or_default(),
        )
        .await?;
    }
    if let Some(locked) = body.metadata_sync_locked {
        virtual_models::set_metadata_lock(&app.pool, id, locked).await?;
    }
    if body.input_modalities.is_some() || body.output_modalities.is_some() {
        let input = body
            .input_modalities
            .as_deref()
            .map(normalize_modalities)
            .transpose()?
            .map(|v| serde_json::to_string(&v).unwrap_or_default());
        let output = body
            .output_modalities
            .as_deref()
            .map(normalize_modalities)
            .transpose()?
            .map(|v| serde_json::to_string(&v).unwrap_or_default());
        virtual_models::set_modalities(&app.pool, id, input.as_deref(), output.as_deref()).await?;
    }
    if let Some(vendor_key) = body.vendor_key.as_deref() {
        virtual_models::set_vendor_key(&app.pool, id, Some(vendor_key)).await?;
    }
    // 写完重取行 ⇒ 快照带新计价格；响应与落库同真。
    let row = virtual_models::find_by_id(&app.pool, id)
        .await?
        .unwrap_or(row);
    virtual_models::set_marketplace_meta(&app.pool, id, context_window, max_output_tokens).await?;
    // LAWRENCIUM_V1 D8(令⑪):改价即版本(调用冻结引用)
    virtual_models::record_price_version(&app.pool, id, Some(&admin.0.user_id), "update").await?;
    let row = virtual_models::find_by_id(&app.pool, id)
        .await?
        .unwrap_or(row);
    // VENDOR_V1 D7:并发闸写路径刷新(即时生效)
    Ok(Json(json!({ "virtual_model": public_virtual(&row) })))
}

/// DELETE 平台模型(RECTIFY_V1 D1):物理删除,预检全撤 ——
/// call_logs.virtual_model_id ON DELETE SET NULL(011)承接历史;
/// 日志行零丢失。(旧计划挂靠表 plan_virtual_models 已随订阅退役于迁移 101 DROP)
async fn delete_virtual_model(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
) -> Result<Json<Value>, GatewayError> {
    virtual_models::find_by_id(&app.pool, id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    virtual_models::delete(&app.pool, id).await?;
    Ok(Json(json!({ "ok": true })))
}

// ─── Routes ──────────────────────────────────────────────────────────────────

/// GET /admin/virtual-models/{id}:单查(FULL_V1 G-2)。
async fn get_virtual_model(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
) -> Result<Json<Value>, GatewayError> {
    let vm = virtual_models::find_by_id(&app.pool, id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    let mut model = public_virtual(&vm);
    model["capacity_limit"] = json!(route_targets::model_capacity_limit(&app.pool, id).await?);
    Ok(Json(json!({ "virtual_model": model })))
}

#[derive(Debug, Deserialize)]
struct RouteRequest {
    /// 目标一(既有模型直选,专业 ID `mdl_<uuidv7>`):与自定义输入
    /// (channel_id + vendor_model_id)二选一,双填/双空/半填 400
    /// `route_target_ambiguous`(PRISM_V1 D9)。DUBNIUM_V1 D4:入参换 TEXT。
    #[serde(default)]
    physical_model_uid: Option<String>,
    /// 自定义输入目标渠道(须与 vendor_model_id 成对)
    #[serde(default)]
    channel_id: Option<i64>,
    /// 自定义输入 wire 锚(≤256 字符无空白;事务内自动创建 manual 物理模型)
    #[serde(default)]
    vendor_model_id: Option<String>,
    #[serde(default)]
    weight: Option<i64>,
    #[serde(default)]
    priority: Option<i64>,
    #[serde(default)]
    is_active: Option<bool>,
}

/// FULL_V1 G-5:route 行 is_active 归一为契约布尔(DB 仍 INTEGER)。
/// DUBNIUM_V1 D4:裸形回落只在不联通的极端竞态出现 —— `physical_model_id`
/// 引用位以空串出(行快照本体已不存在,引用无实体可指),不另起异步点查。
fn public_route(r: &virtual_models::RouteRow) -> Value {
    json!({
        "id": r.id,
        "virtual_model_id": r.virtual_model_id,
        "physical_model_id": "",
        "weight": r.weight,
        "priority": r.priority,
        "is_active": r.is_active != 0,
    })
}

/// APEX_V1 D11:路由写响应快照 = 富化行形(routes 桥接 JOIN 可解析时);
/// 极端竞态(快照读不到)回落裸形 —— 读模型不可用不阻断写路径成功事实。
async fn route_snapshot(
    pool: &sqlx::SqlitePool,
    row: &virtual_models::RouteRow,
    invoker: &crate::router::ModelInvoker,
) -> Result<Value, GatewayError> {
    let enriched = route_targets::get_route_with_target(pool, row.id)
        .await
        .map_err(GatewayError::from)?;
    Ok(match enriched {
        Some(r) => public_route_target(pool, &r, invoker).await,
        None => public_route(row),
    })
}

/// Known route-leg availability for the admin surface: process-local instance
/// headroom plus the short upstream-busy marker. It is a snapshot, never a probe.
async fn route_capacity_payload(
    pool: &sqlx::SqlitePool,
    r: &route_targets::RouteTargetRow,
    invoker: &crate::router::ModelInvoker,
) -> Value {
    let instance = crate::db::provider_instances::find_by_channel(pool, r.channel_id)
        .await
        .ok()
        .flatten();
    let limits = match instance.as_ref() {
        Some(row) => {
            let config: serde_json::Value =
                serde_json::from_str(&row.config).unwrap_or(Value::Null);
            crate::router::capacity::capacity_limits(&config).unwrap_or_default()
        }
        None => hermes_core_routing::capacity::CapacityLimits::default(),
    };
    // Capacity identity must match admission (`provider_instances.id`), not the
    // channel id; the fallback mirrors `resolve_channel_attempts`.
    let instance_id = instance.as_ref().map_or(-r.channel_id, |row| row.id);
    let headroom = invoker.headroom(instance_id, &[], limits);
    let now = hermes_core_primitives::time::now_epoch();
    let busy = invoker.busy_models(now).contains(&r.physical_model_id);
    let available =
        !busy && r.pm_is_active != 0 && r.channel_is_active != 0 && headroom.instance_free;
    json!({
        "available": available,
        "busy": busy,
        "inflight": headroom.instance_inflight,
        "limit": headroom.instance_limit,
        "instance_free": headroom.instance_free,
    })
}

/// 路由健康只读视图：复用同一进程内 LegHealth 快照（无持久健康表）。
fn route_health_for_channel(
    invoker: &crate::router::ModelInvoker,
    channel_id: i64,
) -> Option<crate::db::virtual_model_route_health::RouteHealthSnapshot> {
    use crate::db::virtual_model_route_health::RouteHealthSnapshot;
    let mut worst: Option<(u8, hermes_core_routing::LegHealthRow)> = None;
    for leg in invoker.leg_health_snapshot() {
        if leg.channel_id != channel_id {
            continue;
        }
        let rank = match leg.state.as_str() {
            "open" => 2,
            "half_open" => 1,
            _ => continue,
        };
        if worst
            .as_ref()
            .is_none_or(|(r, row)| rank > *r || (rank == *r && leg.streak > row.streak))
        {
            worst = Some((rank, leg));
        }
    }
    worst.map(|(rank, leg)| RouteHealthSnapshot {
        state: if rank == 2 { "open" } else { "cooling" }.to_string(),
        reason: if rank == 2 { "cooldown" } else { "half_open" }.to_string(),
        cooldown_until: (rank == 2).then_some(leg.until_epoch),
        failure_streak: i64::from(leg.streak),
        cooldown_count: 0,
        open_count: 0,
        last_success_at: None,
        last_failure_at: None,
        updated_at: hermes_core_primitives::time::now_epoch(),
    })
}

/// ORION_V1 D5:路由 + 上游模型归属出参(渠道 id/slug、wire 锚;编辑态换绑 =
/// 渠道锁定 + 渠道内重选)。APEX_V1 D11:写路径(create/update)
/// 一律经 [`route_targets::get_route_with_target`] 取同形富化快照 ——
/// 「单实体写响应 ⊇ 列表行形」契约自此达成,行级快照不再洗掉增量列。
/// PINNACLE_V1 D4:桥接 `physical_model_name` 随显示名列退役(前端零消费实证)。
async fn public_route_target(
    pool: &sqlx::SqlitePool,
    r: &route_targets::RouteTargetRow,
    invoker: &crate::router::ModelInvoker,
) -> Value {
    let health = route_health_for_channel(invoker, r.channel_id);
    let capacity = route_capacity_payload(pool, r, invoker).await;
    json!({
        "id": r.id,
        "virtual_model_id": r.virtual_model_id,
        // DUBNIUM_V1 D4:上游模型引用 = 专业 ID(`mdl_<uuidv7>`;行级点查,
        // 路由列表行数级,禁用于其他循环面)。
        "physical_model_id": physical_models::uid_of(pool, r.physical_model_id)
            .await
            .unwrap_or_default(),
        "weight": r.weight,
        "priority": r.priority,
        "is_active": r.is_active != 0,
        "channel_id": r.channel_id,
        "vendor_model_id": r.vendor_model_id,
        "channel_slug": r.channel_slug,
        // CAESIUM_V1 D9(业主要求⑨):调用期候选筛除的三条依据之一(上游模型/渠道启停)
        // 随行自带 ⇒ 管理台可呈现「开着却不会被调用」,不再靠猜(不变量 V52)。
        "physical_model_is_active": r.pm_is_active != 0,
        "channel_is_active": r.channel_is_active != 0,
        "capacity": capacity,
        "health": {
            "state": health.as_ref().map(|h| h.state.as_str()).unwrap_or("active"),
            "reason": health.as_ref().map(|h| h.reason.as_str()).unwrap_or(""),
            "cooldown_until": health.as_ref().and_then(|h| h.cooldown_until),
            "failure_streak": health.as_ref().map(|h| h.failure_streak).unwrap_or(0),
            "cooldown_count": health.as_ref().map(|h| h.cooldown_count).unwrap_or(0),
            "open_count": health.as_ref().map(|h| h.open_count).unwrap_or(0),
            "last_success_at": health.as_ref().and_then(|h| h.last_success_at),
        },
    })
}

async fn reset_route_health(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path((vm_id, route_id)): Path<(i64, i64)>,
) -> Result<Json<Value>, GatewayError> {
    let channel_id: Option<i64> = sqlx::query_scalar(
        "SELECT channel_id FROM virtual_model_routes WHERE id = ? AND virtual_model_id = ?",
    )
    .bind(route_id)
    .bind(vm_id)
    .fetch_optional(&app.pool)
    .await?;
    let Some(channel_id) = channel_id else {
        return Err(GatewayError::admin_not_found());
    };
    app.invoker.reset_channel_health(channel_id);
    Ok(Json(json!({
        "reset": true,
        "route_id": route_id,
        "health": { "state": "active" },
    })))
}

async fn list_routes(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(vm_id): Path<i64>,
) -> Result<Json<Value>, GatewayError> {
    virtual_models::find_by_id(&app.pool, vm_id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    // ORION_V1 D5:列表走归属 JOIN(编辑态锁定渠道);序 = 优先级序不变
    let rows = route_targets::list_routes_with_target(&app.pool, vm_id).await?;
    let mut routes = Vec::with_capacity(rows.len());
    for r in &rows {
        routes.push(public_route_target(&app.pool, r, &app.invoker).await);
    }
    Ok(Json(json!({
        "virtual_model_id": vm_id,
        "routes": routes,
    })))
}

async fn create_route(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(vm_id): Path<i64>,
    Json(body): Json<RouteRequest>,
) -> Result<Response, GatewayError> {
    // 平台模型必须存在(404 哨兵)。
    // ROENTGENIUM TG07(业主令):上游模型映射不得校验或改写平台售价 —— 旧
    // LAWRENCIUM D8「normal 零价 + 活跃腿 = 400 invalid_price」闸整体退役
    // (前端把该码渲染为「价格不能为负数」,0 价加映射即误报;映射与平台
    // 档位/售价完全解耦,零价 normal 合法)。行读取仅作 404 哨兵,零档位/售价读取。
    virtual_models::find_by_id(&app.pool, vm_id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    // 目标恰一(PRISM_V1 D9):physical_model_id XOR (channel_id + vendor_model_id)
    // 校验阶段一律池读(事务开启期间禁止池读 —— 池连接耗尽会死锁)
    enum Prepared {
        Existing {
            pm: physical_models::PhysicalModelRow,
        },
        Custom {
            channel_id: i64,
            vendor_model_id: String,
        },
    }
    // DUBNIUM_V1 D4:专业 ID 解行(find_by_uid;入参 uid 闭集)。
    let physical_model_id = match body.physical_model_uid.as_deref() {
        Some(u) => Some(
            physical_models::find_by_uid(&app.pool, u)
                .await?
                .ok_or_else(|| GatewayError::bad_request("physical_model_id not found"))?
                .id,
        ),
        None => None,
    };
    let prepared = match (
        physical_model_id,
        body.channel_id,
        body.vendor_model_id.as_deref().map(str::trim),
    ) {
        (Some(pm_id), None, None) => {
            // 业主令（2026-12-11 第二批）：关联建立不受上游模型/实例启停态拦截；
            // 启停只在选路期生效。
            let pm = physical_models::find_by_id(&app.pool, pm_id)
                .await?
                .ok_or_else(|| GatewayError::bad_request("physical_model_id not found"))?;
            Prepared::Existing { pm }
        }
        (None, Some(channel_id), Some(vendor_model_id)) => {
            validate_custom_route_input(&app, channel_id, vendor_model_id).await?;
            Prepared::Custom {
                channel_id,
                vendor_model_id: vendor_model_id.to_string(),
            }
        }
        _ => {
            return Err(GatewayError::bad_request(
                "route target must be exactly one of physical_model_id or (channel_id + vendor_model_id)",
            )
            .with_code("route_target_ambiguous"));
        }
    };
    // 事务阶段:自动建模型(可选)+ 建路由,失败整体回滚零残留
    let mut tx = app.pool.begin_with("BEGIN IMMEDIATE").await?;
    let (physical_model_id, created_pm) = match prepared {
        Prepared::Existing { pm } => (pm.id, None),
        Prepared::Custom {
            channel_id,
            vendor_model_id,
        } => {
            let pm =
                physical_models::create(&mut *tx, channel_id, &vendor_model_id, &json!({}), true)
                    .await
                    .map_err(|e| {
                        if db::is_unique_violation(&e) {
                            GatewayError::new(
                                axum::http::StatusCode::CONFLICT,
                                hermes_router_platform::error::ApiError::new(
                                    "physical model already exists in this channel",
                                    hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
                                )
                                .with_code("physical_model_anchor_conflict"),
                            )
                        } else {
                            GatewayError::from(e)
                        }
                    })?;
            (pm.id, Some(pm))
        }
    };
    let row = virtual_models::create_route(
        &mut *tx,
        vm_id,
        physical_model_id,
        body.weight.unwrap_or(100).clamp(0, 10_000),
        body.priority.unwrap_or(0).max(0),
        body.is_active.unwrap_or(true),
    )
    .await
    .map_err(|e| {
        if db::is_unique_violation(&e) {
            GatewayError::conflict("physical model already routed for this virtual model")
                .with_code("route_duplicate")
        } else {
            GatewayError::from(e)
        }
    })?;
    tx.commit().await?;
    // 响应 = 富化路由快照(APEX_V1 D11,与列表行形一致);自定义输入路径附
    // `physical_model` 快照(前端提示「已自动创建」)
    let mut payload = route_snapshot(&app.pool, &row, &app.invoker).await?;
    if let Some(pm) = &created_pm {
        // NOVA_V1 D4:快照附提供商有效集协议集
        match channels::find_by_id(&app.pool, pm.channel_id).await? {
            Some(ch) => {
                let protocols = physical_protocols_out(&app, &ch).await;
                let icon = channel_vendor_icon_out(&app, &ch).await;
                payload["physical_model"] =
                    public_physical(&app.pool, pm, protocols, Some(&ch), icon.as_deref()).await;
            }
            None => {
                payload["physical_model"] =
                    public_physical(&app.pool, pm, Vec::new(), None, None).await
            }
        }
    }
    Ok((StatusCode::CREATED, Json(json!({ "route": payload }))).into_response())
}

/// 路由自定义输入校验(PRISM_V1 D9,池读阶段):wire 锚形态 + 渠道存在且
/// 启用。NOVA_V1 D4:协议不再逐模型指定(模型协议集 = 提供商有效集)。
async fn validate_custom_route_input(
    app: &BusinessState,
    channel_id: i64,
    vendor_model_id: &str,
) -> Result<channels::ChannelRow, GatewayError> {
    if vendor_model_id.is_empty()
        || vendor_model_id.chars().any(char::is_whitespace)
        || vendor_model_id.len() > 256
    {
        return Err(GatewayError::bad_request(
            "vendor_model_id is required (<=256 chars, no whitespace)",
        ));
    }
    // 渠道存在（缺失 400）；启停态不拦截关联建立。
    // NOVA_V1 D4:协议不再逐模型指定(模型协议集 = 提供商有效集,无需 manifest)
    channels::find_by_id(&app.pool, channel_id)
        .await?
        .ok_or_else(|| GatewayError::bad_request("channel_id not found"))?;
    let channel = validate_physical(app, channel_id).await?;
    Ok(channel)
}

async fn delete_route(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path((vm_id, route_id)): Path<(i64, i64)>,
) -> Result<Json<Value>, GatewayError> {
    let route = virtual_models::find_route(&app.pool, route_id)
        .await?
        .filter(|r| r.virtual_model_id == vm_id)
        .ok_or_else(GatewayError::admin_not_found)?;
    // 业主令（2026-12-11 第二批）：路由删除自由，末腿守卫退役。
    virtual_models::delete_route(&app.pool, route.id).await?;
    Ok(Json(json!({ "ok": true })))
}

/// POST /admin/virtual-models/{id}/routes/batch:原生批量启停/删除。
/// 部分成功契约;最后可服务腿守卫按**本批全集**判定(逐条判断会漏报)。
async fn batch_routes(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(vm_id): Path<i64>,
    Json(body): Json<BatchRequest>,
) -> Result<Json<Value>, GatewayError> {
    let (ids, op) = validate_batch(&body, app.gateway_settings.load().batch_limit)?;
    let numeric = parse_numeric_ids(ids)?;
    let found = db::virtual_models::existing_route_ids(&app.pool, vm_id, &numeric).await?;
    // 业主令（2026-12-11 第二批）：批量删/停自由，末腿守卫退役。
    let op_str = match op {
        BatchOp::Delete => "delete",
        BatchOp::Enable => "enable",
        BatchOp::Disable => "disable",
    };
    db::virtual_models::batch_apply_routes(&app.pool, vm_id, &numeric, op_str).await?;
    let results = numeric
        .into_iter()
        .map(|id| {
            let ok = found.contains(&id);
            BatchItem {
                id: id.to_string(),
                ok,
                error: (!ok).then(|| "not found".to_string()),
            }
        })
        .collect();
    Ok(batch_response(results))
}

#[derive(Debug, Deserialize)]
struct UpdateRouteRequest {
    /// DUBNIUM_V1 D4:目标换专业 ID(`mdl_<uuidv7>`)。
    #[serde(default)]
    physical_model_uid: Option<String>,
    #[serde(default)]
    weight: Option<i64>,
    #[serde(default)]
    priority: Option<i64>,
    #[serde(default)]
    is_active: Option<bool>,
}

/// PUT /admin/virtual-models/{id}/routes/{route_id}:路由编辑(PORTAL_V2 D10)。
/// PATCH 语义复用 PUT:仅更新显式字段;越权(route 不属于该 vm)→ 404。
/// RECTIFY_V3 G-V2a:支持换绑上游模型(编辑回显后可直接修改),校验与 create 同语义。
async fn update_route(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path((vm_id, route_id)): Path<(i64, i64)>,
    Json(body): Json<UpdateRouteRequest>,
) -> Result<Json<Value>, GatewayError> {
    // 存在性哨兵(VERTEX_V1 D1:换绑模态相容守卫退役后不再消费行数据;
    // 路由必须归属该平台模型 = 404 语义维持)
    virtual_models::find_by_id(&app.pool, vm_id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    virtual_models::find_route(&app.pool, route_id)
        .await?
        .filter(|r| r.virtual_model_id == vm_id)
        .ok_or_else(GatewayError::admin_not_found)?;
    if let Some(w) = body.weight {
        if !(0..=10_000).contains(&w) {
            return Err(GatewayError::bad_request(
                "weight must be between 0 and 10000",
            ));
        }
    }
    if let Some(p) = body.priority {
        if p < 0 {
            return Err(GatewayError::bad_request("priority must be >= 0"));
        }
    }
    // DUBNIUM_V1 D4:专业 ID 解行。
    let physical_model_id = match body.physical_model_uid.as_deref() {
        Some(u) => Some(
            physical_models::find_by_uid(&app.pool, u)
                .await?
                .ok_or_else(|| GatewayError::bad_request("physical_model_id not found"))?
                .id,
        ),
        None => None,
    };
    if let Some(pm_id) = physical_model_id {
        // 与 create_route 同语义：目标只需存在，启停态不拦截关联。
        physical_models::find_by_id(&app.pool, pm_id)
            .await?
            .ok_or_else(|| GatewayError::bad_request("physical_model_id not found"))?;
    }
    // 业主令（2026-12-11 第二批）：行内停用自由，末腿守卫退役。
    let row = virtual_models::update_route(
        &app.pool,
        route_id,
        physical_model_id,
        body.weight,
        body.priority,
        body.is_active,
    )
    .await
    .map_err(|e| {
        // 换绑命中 UNIQUE(virtual_model_id, physical_model_id) → 409
        if db::is_unique_violation(&e) {
            GatewayError::conflict("physical model already routed for this virtual model")
                .with_code("route_duplicate")
        } else {
            GatewayError::from(e)
        }
    })?
    .ok_or_else(GatewayError::admin_not_found)?;
    // APEX_V1 D11:写响应 = 富化快照(⊇ 列表行形),行级启停零丢列
    Ok(Json(
        json!({ "route": route_snapshot(&app.pool, &row, &app.invoker).await? }),
    ))
}

/// 渠道单项执行:启停直改 is_active;删除仍受"有挂靠物理模型"引用保护。
async fn batch_one_channel(pool: &sqlx::SqlitePool, id: i64, op: BatchOp) -> Result<(), String> {
    channels::find_by_id(pool, id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "resource not found".to_string())?;
    match op {
        BatchOp::Enable => {
            channels::set_active(pool, id, true)
                .await
                .map_err(|e| e.to_string())?;
        }
        BatchOp::Disable => {
            // 业主令（2026-12-11 第二批）：批量停用自由，末腿守卫退役。
            channels::set_active(pool, id, false)
                .await
                .map_err(|e| e.to_string())?;
        }
        BatchOp::Delete => {
            // CREST_V1 D2:无限制级联删除(与单删同径;旧 count_models 409 退役)
            channels::delete_cascade(pool, id)
                .await
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// 上游模型单项执行:删除受"仍被路由引用"保护。
/// DUBNIUM_D4:入参 = 专业 ID(uid 解行;库内走行 id),与 DTO 出参同轨。
/// 签名收 `&str`:部分成功契约由调用方逐项循环承载(String id 不可按值
/// 移入共享宏 `batch_results!`,i64 资源保持宏形态零扰动)。
async fn batch_one_physical_model(
    pool: &sqlx::SqlitePool,
    uid: &str,
    op: BatchOp,
) -> Result<(), String> {
    let row = physical_models::find_by_uid(pool, uid)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "resource not found".to_string())?;
    let id = row.id;
    match op {
        BatchOp::Enable => {
            physical_models::set_active(pool, id, true)
                .await
                .map_err(|e| e.to_string())?;
        }
        BatchOp::Disable => {
            // 业主令（2026-12-11 第二批）：批量停用自由，末腿守卫退役。
            physical_models::set_active(pool, id, false)
                .await
                .map_err(|e| e.to_string())?;
        }
        BatchOp::Delete => {
            // CREST_V1 D2:与单删同一实现 —— 级联 = 删路由腿、平台模型保留
            let (found, _) = physical_models::delete_cascade_pool(pool, id)
                .await
                .map_err(|e| e.to_string())?;
            if !found {
                return Err("resource not found".to_string());
            }
        }
    }
    Ok(())
}

/// 平台模型单项执行(RECTIFY_V1 D1):删除直接物理删(日志 SET NULL 承接,
/// 计划 CASCADE 解绑)。
async fn batch_one_virtual_model(
    pool: &sqlx::SqlitePool,
    id: i64,
    op: BatchOp,
) -> Result<(), String> {
    virtual_models::find_by_id(pool, id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "resource not found".to_string())?;
    match op {
        BatchOp::Enable => {
            virtual_models::set_active(pool, id, true)
                .await
                .map_err(|e| e.to_string())?;
        }
        BatchOp::Disable => {
            virtual_models::set_active(pool, id, false)
                .await
                .map_err(|e| e.to_string())?;
        }
        BatchOp::Delete => {
            virtual_models::delete(pool, id)
                .await
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// 批量响应组装(逐项执行,收集 ok/error)。
/// 数字资源宏:runner 接收 i64;响应 id 以字符串承载(users 为 UUIDv7 文本,
/// 其余资源为数字文本 —— RECTIFY_V3 P6 统一批量契约)。
/// POST /admin/channels/batch:渠道批量启停/删除(删除仍受引用保护)。
async fn batch_channels(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Json(body): Json<BatchRequest>,
) -> Result<Json<Value>, GatewayError> {
    let (ids, op) = validate_batch(&body, app.gateway_settings.load().batch_limit)?;
    let ids = parse_numeric_ids(ids)?;
    Ok(batch_results!(&app.pool, ids, op, batch_one_channel))
}

/// POST /admin/physical-models/batch:上游模型批量启停/删除(删除受路由保护);
/// ORION_V1 D4:op=create 批量创建(发现模型分组导入)—— 单事务原子。
async fn batch_physical_models(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Json(body): Json<PhysicalModelBatchRequest>,
) -> Result<Json<Value>, GatewayError> {
    if body.op == "create" {
        let created = batch_create_physical_models(&app, body.items).await?;
        return Ok(Json(json!({ "models": created })));
    }
    // DUBNIUM_D4:ids = 专业 ID 轨(uid);逐项解行承载部分成功契约(String id
    // 不可按值移入共享宏 `batch_results!`,i64 资源保持宏形态零扰动)
    let (ids, op) = validate_batch(
        &BatchRequest {
            ids: body.ids,
            op: body.op,
        },
        app.gateway_settings.load().batch_limit,
    )?;
    let mut results: Vec<BatchItem> = Vec::with_capacity(ids.len());
    for uid in &ids {
        match batch_one_physical_model(&app.pool, uid, op).await {
            Ok(()) => results.push(BatchItem {
                id: uid.clone(),
                ok: true,
                error: None,
            }),
            Err(msg) => results.push(BatchItem {
                id: uid.clone(),
                ok: false,
                error: Some(msg),
            }),
        }
    }
    Ok(batch_response(results))
}

/// ORION_V1 D4:发现模型批量导入请求项(wire 锚必填;显示名缺省 = 锚点;
/// SUMMIT_V1 D8(业主要求⑧):条目可选携带模态/context/max-out/上游成本参考;
/// APEX_V1 D9:「有元数据 = synced」的 source 升格语义随列退役;NOVA_V1 D4:
/// 协议集 = 提供商有效集,protocol 字段退役携带即 400)。
#[derive(Debug, Deserialize)]
struct PhysicalModelBatchItem {
    channel_id: i64,
    vendor_model_id: String,
    // PINNACLE_V1 D4:显示名退役 —— 批量项携带即 400(与单实体同口径)
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    protocol: Option<String>,
    #[serde(default)]
    is_active: Option<bool>,
    // NOBELIUM_V1 D3:上游零参数 —— 价格/展示/长度/能力字段携带即 400
    // (与单实体同口径;批量机器通道不再写价格)。
    #[serde(default)]
    input_price: Option<f64>,
    #[serde(default)]
    output_price: Option<f64>,
    #[serde(default)]
    cache_price: Option<f64>,
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    context_window: Option<i64>,
    #[serde(default)]
    max_output_tokens: Option<i64>,
    #[serde(default)]
    supports_image: Option<bool>,
    #[serde(default)]
    reasoning: Option<bool>,
}

/// POST /admin/physical-models/batch 请求体:ids + op(enable/disable/delete
/// 既有契约)∨ op=create + items(ORION_V1 D4)。
#[derive(Debug, Deserialize)]
struct PhysicalModelBatchRequest {
    #[serde(default)]
    ids: Vec<BatchId>,
    op: String,
    #[serde(default)]
    items: Vec<PhysicalModelBatchItem>,
}

/// ORION_V1 D4:发现模型批量导入 —— 单事务原子(任一项失败整批回滚)。
/// 校验语义与单实体 create 逐条对齐:
/// * 锚点格式(trim 非空/无空白/≤256)400;渠道缺失或停用 400(同单实体文案);
/// * 协议非法串 400 `invalid_protocol`,越集 400 `protocol_not_supported_by_vendor`,
///   有效集空 400 `protocol_not_supported_by_vendor`(同单实体);
/// * 池内已有锚点(同渠道)→ 静默过滤(导入幂等);批内同渠道重复锚点去重保首项;
/// * PINNACLE_V1 D4:显示名退役,批量项 `name` 携带即 400;撞 UNIQUE
///   (channel_id, vendor_model_id) → 整批回滚 409 `physical_model_anchor_conflict`。
async fn batch_create_physical_models(
    app: &BusinessState,
    items: Vec<PhysicalModelBatchItem>,
) -> Result<Vec<Value>, GatewayError> {
    if items.is_empty() {
        return Err(GatewayError::bad_request("items must not be empty"));
    }
    // APOGEE_V1 D6.1:批量上限 = settings `batch_limit`(域 10..=2000;原硬编码 500)
    let batch_limit = app.gateway_settings.load().batch_limit;
    if items.len() as i64 > batch_limit {
        return Err(GatewayError::new(
            axum::http::StatusCode::BAD_REQUEST,
            hermes_router_platform::error::ApiError::new(
                format!("batch limit exceeded: at most {batch_limit} items per request"),
                hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
            )
            .with_code("batch_limit_exceeded"),
        ));
    }
    // 渠道上下文缓存:同渠道多锚点只解析一次(渠道行/有效集/已有锚点集)
    let mut ctx_cache: std::collections::HashMap<i64, std::sync::Arc<ChannelCreateCtx>> =
        std::collections::HashMap::new();
    // 批内去重(同渠道同锚点保首项;锚点先归一)
    let mut deduped: Vec<PhysicalModelBatchItem> = Vec::with_capacity(items.len());
    let mut seen: std::collections::HashSet<(i64, String)> = Default::default();
    for item in items {
        // NOVA_V1 D4:协议字段退役 —— 批量项携带即 400(与单实体同口径)
        reject_physical_protocol(&item.protocol)?;
        // PINNACLE_V1 D4:显示名退役 —— 批量项携带即 400(同单实体)
        reject_physical_name(&item.name)?;
        // NOBELIUM_V1 D3:上游零参数 —— 价格/展示/长度/能力字段携带即 400
        reject_physical_pricing(item.input_price, item.output_price, None, item.cache_price)?;
        reject_physical_metadata(
            &item.display_name,
            &item.context_window,
            &item.max_output_tokens,
            &item.supports_image,
            &item.reasoning,
        )?;
        let anchor = item.vendor_model_id.trim().to_string();
        if anchor.is_empty() || anchor.chars().any(char::is_whitespace) || anchor.len() > 256 {
            return Err(GatewayError::bad_request(
                "vendor_model_id is required (<=256 chars, no whitespace)",
            ));
        }
        let key = (item.channel_id, anchor.clone());
        if seen.insert(key) {
            deduped.push(PhysicalModelBatchItem {
                vendor_model_id: anchor,
                ..item
            });
        }
    }
    // 逐项校验(池读,全部通过才进入事务;SUMMIT D8:模态/元数据在此解析,
    // prepared 携 resolved 避免事务阶段重复校验)
    /// 校验-落库两阶段间的批量行(池读解析一次,事务阶段零重复计算)
    struct PreparedBatch {
        ctx: std::sync::Arc<ChannelCreateCtx>,
        item: PhysicalModelBatchItem,
    }
    let mut prepared: Vec<PreparedBatch> = Vec::with_capacity(deduped.len());
    for item in deduped {
        let ctx = match ctx_cache.get(&item.channel_id) {
            Some(c) => std::sync::Arc::clone(c),
            None => {
                let ctx = std::sync::Arc::new(load_channel_create_ctx(app, item.channel_id).await?);
                ctx_cache.insert(item.channel_id, std::sync::Arc::clone(&ctx));
                ctx
            }
        };
        // 有效集内已有锚点 → 幂等过滤
        if ctx.existing.contains(&item.vendor_model_id) {
            continue;
        }
        prepared.push(PreparedBatch { ctx, item });
    }
    if prepared.is_empty() {
        return Ok(Vec::new());
    }
    // 单事务原子落库:撞 UNIQUE → 整批回滚 409
    let mut tx = app.pool.begin_with("BEGIN IMMEDIATE").await?;
    let mut created: Vec<Value> = Vec::with_capacity(prepared.len());
    for p in &prepared {
        // APEX_V1 D9:source 列退役 —— 导入项与单实体创建同权,无「机器/手动」标签
        let row = physical_models::create(
            &mut *tx,
            p.ctx.channel.id,
            &p.item.vendor_model_id,
            &json!({}),
            p.item.is_active.unwrap_or(true),
        )
        .await
        .map_err(|e| {
            if db::is_unique_violation(&e) {
                GatewayError::new(
                    axum::http::StatusCode::CONFLICT,
                    hermes_router_platform::error::ApiError::new(
                        "physical model already exists in this channel",
                        hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
                    )
                    .with_code("physical_model_anchor_conflict"),
                )
            } else {
                GatewayError::from(e)
            }
        })?;
        created.push(
            public_physical(
                &app.pool,
                &row,
                effective_protocols_for(app, "", &p.ctx.channel),
                Some(&p.ctx.channel),
                manifest_for_channel(app, &p.ctx.channel)?.icon_key,
            )
            .await,
        );
    }
    tx.commit().await?;
    Ok(created)
}

/// ORION_V1 D4:批量导入的渠道上下文(渠道行 + 已有锚点集;
/// FERRUM_V1 D3:vendor 名随单驱动退役)。
struct ChannelCreateCtx {
    channel: channels::ChannelRow,
    existing: std::collections::HashSet<String>,
}

/// ORION_V1 D4:装载渠道上下文(缺失/停用渠道 400,与单实体口径一致)。
async fn load_channel_create_ctx(
    app: &BusinessState,
    channel_id: i64,
) -> Result<ChannelCreateCtx, GatewayError> {
    let channel = channels::find_by_id(&app.pool, channel_id)
        .await?
        .filter(|c| c.is_active())
        .ok_or_else(|| GatewayError::bad_request("channel_id not found"))?;
    let existing = physical_models::list_for_channel(&app.pool, channel_id)
        .await?
        .into_iter()
        .map(|r| r.vendor_model_id)
        .collect();
    Ok(ChannelCreateCtx { channel, existing })
}

/// POST /admin/virtual-models/batch:平台模型批量启停/删除(删除受套餐挂靠保护)。
async fn batch_virtual_models(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Json(body): Json<BatchRequest>,
) -> Result<Json<Value>, GatewayError> {
    let (ids, op) = validate_batch(&body, app.gateway_settings.load().batch_limit)?;
    let ids = parse_numeric_ids(ids)?;
    Ok(batch_results!(&app.pool, ids, op, batch_one_virtual_model))
}

// ─── Usage(BP §8.3 管理端)──────────────────────────────────────────────────

#[derive(Debug, Default, Deserialize)]
struct AdminUsageQuery {
    user_id: Option<String>,
    page: Option<u32>,
    page_size: Option<u32>,
    // FULL_V1 G-4:与 /v1/usage/logs 对齐的筛选维度
    #[serde(default)]
    /// SELENIUM_V1 D6(V178):UTC epoch 整数秒(`to` 排他)
    from: Option<String>,
    #[serde(default)]
    to: Option<String>,
    #[serde(default)]
    virtual_model: Option<String>,
    // UTC_UI_V1 W4/W5:日期按偏移后本地日切界;username 模糊筛选(管理端)
    #[serde(default)]
    tz_offset_minutes: Option<i32>,
    /// DA-04:切换点日程(升序 `epoch:offset` 逗号串;缺省 = 恒定偏移 = 旧契约不变)
    #[serde(default)]
    tz_transitions: Option<String>,
    #[serde(default)]
    username: Option<String>,
    // status 闭集筛选(ZENITH_V1 D9:DB 层既有,端点暴露)
    #[serde(default)]
    status: Option<String>,
    // 上游归因筛选(PRISM_V1 D5;None = 不筛)
    #[serde(default)]
    channel_id: Option<i64>,
    #[serde(default)]
    physical_model_id: Option<i64>,
    #[serde(default)]
    credential_id: Option<i64>,
    /// CADMIUM_V1 R4(V141):主责域闭集筛选(仅明细轨;校验在 handler,非法 400)
    #[serde(default)]
    error_source: Option<String>,
    /// **ZINC_V1 D2b（第八十一次业主令②；ADR-ZN-02 / Q-3 A）**:`consumed` |
    /// `produced` | `all`(缺省 = 全量,存量行为逐字节不变) —— 全局用量台账的
    /// 方向轴 = **行属性**「该行有没有生产收入腿」(`producer_user_id IS NOT NULL`)。
    /// 非法值 400 `invalid_direction`(不猜)。
    #[serde(default)]
    direction: Option<String>,
    /// CURIUM CU-26(令⑤):append-only 游标分页(`id < after_id`;响应出 next_after_id)
    #[serde(default)]
    after_id: Option<i64>,
    /// WO-141 令⑫:模型档位筛选(类型;normal/test/free;非法值 = 空集诚实呈现)
    #[serde(default)]
    model_tier: Option<String>,
}

/// virtual_model 名称 → id(管理端全局解析,未知名称 404;ZENITH_V1 D9 抽取共用)。
async fn resolve_vm_id_global(
    app: &BusinessState,
    name: Option<&str>,
) -> Result<Option<i64>, GatewayError> {
    match name {
        Some(name) => Ok(Some(
            virtual_models::find_by_name(&app.pool, name)
                .await?
                .filter(|vm| vm.is_active != 0)
                .map(|vm| vm.id)
                .ok_or_else(|| {
                    GatewayError::new(
                        axum::http::StatusCode::NOT_FOUND,
                        hermes_router_platform::error::err_model_not_found(name),
                    )
                })?,
        )),
        None => Ok(None),
    }
}

/// UNQUADUNIUM_V1 令⑫:管理端「单一用户搜索框」的唯一解析点。
///
/// 入参 = 前端一个框的原文(挂在 `username` 上)。命中规则:
///  * UUID / 邮箱**精确**命中 ⇒ 升级为 `user_id` 精确筛选;
///  * id/username/email 全列 LIKE **唯一**命中 ⇒ 同上;
///  * 其余 ⇒ 保留 `username` LIKE(既有行为)。
///
/// 用户表读失败 = 回落 LIKE(fail-open:筛选降级不得打断报表)。
async fn resolve_usage_user(
    pool: &sqlx::SqlitePool,
    user_id: Option<String>,
    username: Option<String>,
) -> (Option<String>, Option<String>) {
    if user_id.is_some() {
        return (user_id, username);
    }
    let Some(raw) = username else {
        return (None, None);
    };
    // SQL 归账户域(C15):UUID/邮箱精确或全列唯一命中 ⇒ user_id 精确筛选
    match hermes_router_account::store::resolve_identifier(pool, &raw).await {
        Ok(Some(id)) => (Some(id), None),
        _ => (None, Some(raw.trim().to_string())),
    }
}

/// 管理域明细 wire 行(WO-147 D-T6 单次序列化):全列 `CallLogRow` flatten
/// 加 6 个派生键(multiplier/direction/paid/received/unbilled/counterparty,
/// 与旧 `to_value`+insert 同名同位 —— flatten 在前、显式在后 = 同覆盖语义);
/// `Json` 直写 wire,不再经 `Vec<Value>` 中间树。
#[derive(serde::Serialize)]
struct AdminCallLogWire {
    #[serde(flatten)]
    row: hermes_router_usage_sqlite::call_logs::CallLogRow,
    multiplier: f64,
    direction: &'static str,
    paid: Option<f64>,
    received: Option<f64>,
    unbilled: f64,
    counterparty: &'static str,
}

type AdminUsageLogsEnvelope = super::gateway::UsageLogsEnvelope<AdminCallLogWire>;

async fn admin_usage_logs(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Query(q): Query<AdminUsageQuery>,
) -> Result<Json<AdminUsageLogsEnvelope>, GatewayError> {
    let tz = super::reports::validate_tz(q.tz_offset_minutes, q.tz_transitions.as_deref())?;
    let status = super::reports::validate_status(&q.status)?;
    // CADMIUM_V1 R4(V141):按主责域筛失败行 —— 运维第一问「这是谁的错」从此可查,
    // 不再靠 LIKE 错误文本猜。非法值 400(静默当「不筛」= 把打错值读成「没有这类失败」)。
    let error_source = match q
        .error_source
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        // 闭集单源 = `GatewayError::ERROR_SOURCES`(与写侧落库同源)
        Some(v) => Some(
            GatewayError::ERROR_SOURCES
                .into_iter()
                .find(|s| *s == v)
                .ok_or_else(|| {
                    GatewayError::bad_request(
                        "error_source must be one of client|offer|routing|driver|upstream|platform",
                    )
                    .with_code("invalid_usage_source")
                })?,
        ),
        None => None,
    };
    let page = q.page.unwrap_or(1).max(1) as i64;
    let page_size = app
        .gateway_settings
        .load()
        .clamp_page_size(q.page_size.map(i64::from));
    let vm_id = resolve_vm_id_global(&app, q.virtual_model.as_deref()).await?;
    // ZINC_V1 D2b（令②；ADR-ZN-02 / Q-3 A）：方向轴 = 行属性（有没有生产收入腿）；
    // 不设 = 全量（存量行为逐字节不变）。解析走与用户面同源的闭集尺。
    let direction = super::gateway::parse_direction_all_default(q.direction.as_deref())?;
    // APOGEE D2:唯一查询门面(明细轨;SELENIUM_V1 D6/V178:界 = epoch 整数秒直供)
    let (user_id, username) =
        resolve_usage_user(&app.pool, q.user_id.clone(), q.username.clone()).await;
    let spec = usage_spec::UsageSpec::new(
        usage_spec::UsageScope::Admin,
        user_id,
        username,
        vm_id,
        status,
        q.channel_id,
        q.physical_model_id,
        q.credential_id,
        usage_spec::UsageSpec::range_from(
            super::reports::parse_epoch_bound(&q.from)?,
            super::reports::parse_epoch_bound(&q.to)?,
        ),
        tz,
    )
    .with_error_source(error_source)
    .with_direction(direction)
    .with_after_id(q.after_id)
    .with_tier(q.model_tier.clone())
    // 明细列表默认包含失败调用;汇总/成功率仍走 Effective 口径。
    .with_outcome_scope(usage_spec::OutcomeScope::All);
    let mut snapshot = app.pool.begin().await?;
    let (mut rows, total) = spec
        .logs_tx(
            &mut snapshot,
            hermes_core_data::PageWindow {
                limit: page_size,
                offset: (page.clamp(1, hermes_core_data::MAX_PAGE_DEPTH as i64) - 1) * page_size,
            },
        )
        .await?;
    // THALLIUM_V1 D6.1(V248):行级厂商图标键注入(渠道 slug → vendor 目录 →
    // manifest 声明;图标键 = 编译期声明事实,预解析成 slug 键 Map,页宽无关零 N+1)。
    let slug_icon: std::collections::HashMap<String, Option<String>> = app
        .registry
        .names()
        .into_iter()
        .map(|n| {
            (
                n.clone(),
                app.registry
                    .manifest_of(&n)
                    .and_then(|m| m.icon_key)
                    .map(str::to_string),
            )
        })
        .collect();
    for r in &mut rows {
        r.channel_vendor_icon = r
            .channel_slug
            .as_deref()
            .and_then(|slug| slug_icon.get(slug).cloned().flatten());
    }
    // FLEROVIUM D4(令①④):方向 = 记录类型直派生(两页同尺);资金事实由钱包域
    // 只读投影按页批量取(金额不在调用记录表 —— 令⑤分域)。
    let request_ids: Vec<String> = rows
        .iter()
        .filter_map(|r| r.settlement_ref.clone())
        .collect();
    let money =
        hermes_router_commerce::wallet::call_money_facts_tx(&mut snapshot, &request_ids).await?;
    snapshot.commit().await?;
    // CURIUM CU-26:游标出口(取行集最后一条 id;与 ORDER BY 同序)
    let next_after_id = rows.last().map(|r| r.id);
    let data: Vec<AdminCallLogWire> = rows
        .into_iter()
        .map(|r| {
            let direction = if r.record_type == "production" {
                "produced"
            } else if r.credential_ownership == "own" {
                "called"
            } else {
                "consumed"
            };
            let user_id = r.user_id.clone().unwrap_or_default();
            let is_production = r.record_type == "production";
            let paid = (!is_production
                && r.status.is_some()
                && r.settlement_status != "unsettled"
                && r.settlement_status != "zero_value")
                .then(|| money.paid(r.settlement_ref.as_deref().unwrap_or(""), &user_id))
                .flatten()
                .or_else(|| (!is_production && r.settlement_status == "zero_value").then_some(0));
            let received = (is_production
                && r.status.is_some()
                && r.settlement_status != "unsettled"
                && r.settlement_status != "zero_value")
                .then(|| money.received(r.settlement_ref.as_deref().unwrap_or(""), &user_id))
                .flatten()
                .or_else(|| (is_production && r.settlement_status == "zero_value").then_some(0));
            let unbilled = if is_production {
                0
            } else {
                money.unbilled(r.settlement_ref.as_deref().unwrap_or(""), &user_id)
            };
            AdminCallLogWire {
                multiplier: hermes_router_commerce::billing::ppm_to_ratio(r.multiplier_ppm),
                direction,
                paid: paid.map(db::money::micros_to_usd),
                received: received.map(db::money::micros_to_usd),
                unbilled: db::money::micros_to_usd(unbilled),
                // 令③:所有用户只与平台交易(呈现证据)
                counterparty: "platform",
                row: r,
            }
        })
        .collect();
    Ok(Json(AdminUsageLogsEnvelope {
        object: "list",
        direction: direction.as_str(),
        data,
        total,
        page,
        page_size,
        next_after_id,
    }))
}

/// GET /admin/usage/sources:失败分诊聚合(GALLIUM_V1 D6;ADR-G3 明细轨 COUNT,
/// 零迁移)。六值 `error_source` 恒六行含零值行(V151)+ `unattributed`
/// (045 前存量失败行,不可回填,R-07)+ `protection_rejected`(D10/ADR-G2:
/// M-P 分母的扣除量必须可见,否则扣除 = 隐账)。筛选族与明细同源
/// (`UsageSpec::sources` 单面;`error_source` 维强制清零 —— 分诊本身按源拆分)。
async fn admin_usage_sources(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Query(q): Query<AdminUsageQuery>,
) -> Result<Json<Value>, GatewayError> {
    let tz = super::reports::validate_tz(q.tz_offset_minutes, q.tz_transitions.as_deref())?;
    let status = super::reports::validate_status(&q.status)?;
    let vm_id = resolve_vm_id_global(&app, q.virtual_model.as_deref()).await?;
    let (user_id, username) =
        resolve_usage_user(&app.pool, q.user_id.clone(), q.username.clone()).await;
    let spec = usage_spec::UsageSpec::new(
        usage_spec::UsageScope::Admin,
        user_id,
        username,
        vm_id,
        status,
        q.channel_id,
        q.physical_model_id,
        q.credential_id,
        usage_spec::UsageSpec::range_from(
            super::reports::parse_epoch_bound(&q.from)?,
            super::reports::parse_epoch_bound(&q.to)?,
        ),
        tz,
    )
    .with_tier(q.model_tier.clone());
    let out = spec.sources(&app.pool).await?;
    Ok(Json(json!({
        "object": "list",
        "sources": out.sources,
        "unattributed": out.unattributed,
        "protection_rejected": out.protection_rejected,
        // UNBITRIUM_V1 D5(业主令⑨):billing 扣除量可见性。
        "provider_billing": out.provider_billing,
    })))
}

/// GET /admin/usage/timeseries:粒度桶时间序列(APOGEE D2.4:统一形态
/// `from/to + granularity=day|hour + 全套筛选维度`;FULL_V1 `days`
/// 兼容形态物理退役;`tz_offset_minutes` 本地日界,缺省 0=UTC)。
/// (字段平铺声明:Query 提取器对 serde flatten 的 URL 反序列化不可靠)
#[derive(Debug, Default, Deserialize)]
struct TimeseriesQuery {
    #[serde(default)]
    user_id: Option<String>,
    #[serde(default)]
    tz_offset_minutes: Option<i32>,
    /// DA-04:切换点日程(升序 `epoch:offset` 逗号串;缺省 = 恒定偏移 = 旧契约不变)
    #[serde(default)]
    tz_transitions: Option<String>,
    #[serde(default)]
    /// SELENIUM_V1 D6(V178):UTC epoch 整数秒(`to` 排他)
    from: Option<String>,
    #[serde(default)]
    to: Option<String>,
    #[serde(default)]
    granularity: Option<String>,
    #[serde(default)]
    username: Option<String>,
    #[serde(default)]
    virtual_model: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    channel_id: Option<i64>,
    #[serde(default)]
    physical_model_id: Option<i64>,
    #[serde(default)]
    credential_id: Option<i64>,
    /// ASTATINE_V1 D8：趋势与 KPI/明细同界（缺省 all）。
    #[serde(default)]
    direction: Option<String>,
    /// WO-141 令⑨:趋势分组维(现支持 `model`;缺省 = 不分组,单值轨不变)。
    #[serde(default)]
    group_by: Option<String>,
    /// WO-141 令⑫:模型档位筛选(类型;normal/test/free)。
    #[serde(default)]
    model_tier: Option<String>,
}

async fn admin_usage_timeseries(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Query(q): Query<TimeseriesQuery>,
) -> Result<Json<Value>, GatewayError> {
    // FLEROVIUM D4:趋势聚合缺省 = 消费;显式 `all` 无单一混合量 ⇒ 400。
    let direction = super::gateway::parse_direction(q.direction.as_deref())?;
    let range_q = super::reports::RangeQuery {
        from: q.from,
        to: q.to,
        tz_offset_minutes: q.tz_offset_minutes,
        tz_transitions: q.tz_transitions,
        granularity: q.granularity,
        virtual_model: q.virtual_model,
        status: q.status,
        direction: q.direction,
    };
    let granularity = super::reports::granularity_of(&range_q)?;
    // 分组维闭集:非 model 不静默忽略(与 summary 的越集同码 400)
    let group_by = super::reports::timeseries_group_by(q.group_by.as_deref())?;
    // STRATUM_V1 D2(业主要求②):管理端「无日期」= 有界全期,与 logs/summary 同界。
    // SELENIUM_V1 D6(V178):tz 解析一次;`admin_open_range` 直产 epoch 界,
    // 喂 `normalize_range_values`(旧形态回喂字符串再二次解析 = 同一事实两把尺)。
    let tz =
        super::reports::validate_tz(range_q.tz_offset_minutes, range_q.tz_transitions.as_deref())?;
    let (dfrom, dto) =
        super::reports::admin_open_range(&app.pool, &range_q.from, &range_q.to, &tz).await?;
    let range = super::reports::normalize_range_values(
        dfrom,
        dto,
        tz,
        None,
        app.gateway_settings.load().usage_max_range_days,
    )?;
    let (from, to, tz) = range.as_tuple();
    // WO-153 令①(与用户面同尺):管理端趋势同样受桶数预算约束,
    // hour × 长区间必须 fail-closed,不能只靠前端不向前端承诺。
    super::reports::ensure_bucket_budget(
        from,
        to,
        super::reports::granularity_bucket_secs(&range_q.granularity),
        crate::db::now_epoch().epoch(),
    )?;
    let status = super::reports::validate_status(&range_q.status)?;
    let vm_id = resolve_vm_id_global(&app, range_q.virtual_model.as_deref()).await?;
    let (user_id, username) =
        resolve_usage_user(&app.pool, q.user_id.clone(), q.username.clone()).await;
    let spec = usage_spec::UsageSpec::new(
        usage_spec::UsageScope::Admin,
        user_id,
        username,
        vm_id,
        status,
        q.channel_id,
        q.physical_model_id,
        q.credential_id,
        usage_spec::UsageSpec::range_from(from, to),
        tz,
    )
    .with_direction(direction)
    .with_tier(q.model_tier.clone());
    let grain = match granularity {
        "hour" => usage_spec::Grain::Hour,
        _ => usage_spec::Grain::Day,
    };
    // WO-141 令⑨:group_by=model ⇒ 桶×模型两维聚合(复用 grouped_series 单源,
    // 与市场观测/公开榜同一条 SQL 面;后端按 Token 排序并在上限处并入哨兵,
    // 前端 Top5+其它按当前 metric 重算 —— 契约各半,非「同一份清单」)。
    if group_by == Some("model") {
        let bucket_div = match grain {
            usage_spec::Grain::Hour => 3600,
            usage_spec::Grain::Day => hermes_core_primitives::time::DAY_SECS,
        };
        let cells = spec
            .grouped_series(&app.pool, usage_spec::GroupDim::Model, bucket_div)
            .await?;
        return Ok(Json(super::reports::series_payload_grouped(
            cells,
            &range,
            granularity,
        )));
    }
    let rows = spec.series(&app.pool, grain).await?;
    Ok(Json(super::reports::series_payload(
        rows,
        &range,
        granularity,
    )))
}

#[derive(Debug, Default, Deserialize)]
struct AdminSummaryQuery {
    #[serde(default)]
    /// SELENIUM_V1 D6(V178):UTC epoch 整数秒(`to` 排他)
    from: Option<String>,
    #[serde(default)]
    to: Option<String>,
    #[serde(default)]
    tz_offset_minutes: Option<i32>,
    /// DA-04:切换点日程(升序 `epoch:offset` 逗号串;缺省 = 恒定偏移 = 旧契约不变)
    #[serde(default)]
    tz_transitions: Option<String>,
    #[serde(default)]
    user_id: Option<String>,
    // ZENITH_V1 D9:筛选全维度 —— KPI 与明细同界(summary 吃同一筛选集)
    #[serde(default)]
    username: Option<String>,
    #[serde(default)]
    virtual_model: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    channel_id: Option<i64>,
    #[serde(default)]
    physical_model_id: Option<i64>,
    #[serde(default)]
    credential_id: Option<i64>,
    /// 方向维（ASTATINE_V1 D8）：consumed|produced|all；缺省 all（存量零变化）。
    /// 一份账单两向 KPI 必须能分别查看，不能只筛明细、不筛汇总。
    #[serde(default)]
    direction: Option<String>,
    /// WO-141 令⑫:模型档位筛选(类型;normal/test/free)。
    #[serde(default)]
    model_tier: Option<String>,
    /// 聚合维度(PRISM_V1 D5 起五维 → INDIUM_V1 D10 扩至 **11 维**;
    /// ZIRCONIUM_V1 D14 修正文档漂移:实际闭集 = `GroupDim::ALL` 全量 ——
    /// vendor|channel|physical_model|credential|api_key|model|user|client|
    /// endpoint|stream|error_code;缺省 = 现行 by_model 行为不变。
    /// 用户面白名单另有收窄(model|client|endpoint,见 `gateway.rs`)。
    #[serde(default)]
    group_by: Option<String>,
    /// RADON_V1 D8(AC-26):凭证提交者筛选(仅 group_by=credential 有意义)。
    #[serde(default)]
    submitter_user_id: Option<String>,
}

async fn admin_usage_summary(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Query(q): Query<AdminSummaryQuery>,
) -> Result<Json<Value>, GatewayError> {
    let range = super::reports::normalize_range(
        &q.from,
        &q.to,
        q.tz_offset_minutes,
        q.tz_transitions.as_deref(),
        None,
        app.gateway_settings.load().usage_max_range_days,
    )?;
    let (from, to, tz) = range.as_tuple();
    let status = super::reports::validate_status(&q.status)?;
    // FLEROVIUM D4:聚合缺省 = 消费口径(聚合是消费量)。
    // WO-151(业主令②):缺省改判全量(parse_direction 统一);series 的
    // `all` 走明细轨单查(不再 400 invalid_direction,趋势含 own)。
    let direction = super::gateway::parse_direction(q.direction.as_deref())?;
    let vm_id = resolve_vm_id_global(&app, q.virtual_model.as_deref()).await?;
    let (user_id, username) =
        resolve_usage_user(&app.pool, q.user_id.clone(), q.username.clone()).await;
    let spec = usage_spec::UsageSpec::new(
        usage_spec::UsageScope::Admin,
        user_id,
        username,
        vm_id,
        status,
        q.channel_id,
        q.physical_model_id,
        q.credential_id,
        usage_spec::UsageSpec::range_from(from, to),
        tz,
    )
    .with_direction(direction)
    .with_tier(q.model_tier.clone())
    .with_credential_submitter(q.submitter_user_id);
    // FLEROVIUM D4:合一档 = 各向各取单源 summary(消费 = rollup;生产/调用模型
    // = 明细),零跨向算术 —— 与 `/v1/usage/summary` 同一信封形态。
    // WO-151(业主令②):补 `called` 腿对齐用户面三向分解(WO-150 T2) ——
    // own 行不入 rollup、也不是生产行,两向分解漏调用模型调用。
    if q.group_by.is_none() && direction == usage_spec::Direction::All {
        let consumed = spec
            .clone()
            .with_direction(usage_spec::Direction::Consumed)
            .summary(&app.pool)
            .await?;
        let produced = spec
            .clone()
            .with_direction(usage_spec::Direction::Produced)
            .summary(&app.pool)
            .await?;
        let called = spec
            .clone()
            .with_direction(usage_spec::Direction::Called)
            .summary(&app.pool)
            .await?;
        // WO-151(业主令②):`total` = 调用侧全量单形(消费 + own;生产行不计
        // 防双计) —— 看板 KPI 统计口径单源,前端零合成。
        let total = spec.call_side_if_all().summary(&app.pool).await?;
        return Ok(Json(json!({
            "object": "summary",
            "direction": "all",
            "consumed": serde_json::to_value(consumed).map_err(|_| GatewayError::server())?,
            "produced": serde_json::to_value(produced).map_err(|_| GatewayError::server())?,
            "called": serde_json::to_value(called).map_err(|_| GatewayError::server())?,
            "total": serde_json::to_value(total).map_err(|_| GatewayError::server())?,
        })));
    }
    match q.group_by.as_deref() {
        None => {
            let s = spec.summary(&app.pool).await?;
            Ok(Json(
                serde_json::to_value(s).map_err(|_| GatewayError::server())?,
            ))
        }
        Some(dim) => {
            let Some(parsed) = usage_spec::GroupDim::parse(dim) else {
                let hint = usage_spec::GroupDim::names_joined();
                return Err(
                    GatewayError::bad_request(&format!("group_by must be one of: {hint}"))
                        .with_code("invalid_usage_group_by"),
                );
            };
            // FLEROVIUM D4:分组显式 `all` = 多向分组信封(消费/生产/调用模型
            // 各一组,零跨向算术);缺省(消费)与显式 produced/called = 单列表。
            // WO-151(业主令②):补 `called` 腿,三向对齐 summary 分解。
            if direction == usage_spec::Direction::All {
                let consumed = spec
                    .clone()
                    .with_direction(usage_spec::Direction::Consumed)
                    .grouped(&app.pool, parsed)
                    .await?;
                let produced = spec
                    .clone()
                    .with_direction(usage_spec::Direction::Produced)
                    .grouped(&app.pool, parsed)
                    .await?;
                let called = spec
                    .with_direction(usage_spec::Direction::Called)
                    .grouped(&app.pool, parsed)
                    .await?;
                return Ok(Json(json!({
                    "object": "list",
                    "group_by": parsed.as_str(),
                    "direction": "all",
                    "consumed": consumed,
                    "produced": produced,
                    "called": called,
                })));
            }
            let groups = spec.grouped(&app.pool, parsed).await?;
            Ok(Json(
                json!({ "object": "list", "group_by": parsed.as_str(), "groups": groups }),
            ))
        }
    }
}

/// GET /admin/usage/daily:日粒度用量明细(PORTAL_V1 §8.1,管理端镜像,
/// `user_id` 可选 = 全局;STRATUM_V1 D2:不设日期 = 有界全期,与台账同界)。
async fn admin_usage_daily(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Query(q): Query<super::reports::AdminRangeQuery>,
) -> Result<Json<Value>, GatewayError> {
    let tz = super::reports::validate_tz(q.tz_offset_minutes, q.tz_transitions.as_deref())?;
    let (dfrom, dto) = super::reports::admin_open_range(&app.pool, &q.from, &q.to, &tz).await?;
    let range = super::reports::normalize_range_values(
        dfrom,
        dto,
        tz,
        None,
        app.gateway_settings.load().usage_max_range_days,
    )?;
    let (from, to, tz) = range.as_tuple();
    let status = super::reports::validate_status(&q.status)?;
    // FLEROVIUM D4:聚合缺省 = 消费口径(聚合是消费量)。
    // WO-151(业主令②):缺省改判全量(parse_direction 统一);series 的
    // `all` 走明细轨单查(不再 400 invalid_direction,趋势含 own)。
    let direction = super::gateway::parse_direction(q.direction.as_deref())?;
    let vm_id = resolve_vm_id_global(&app, q.virtual_model.as_deref()).await?;
    let (user_id, username) =
        resolve_usage_user(&app.pool, q.user_id.clone(), q.username.clone()).await;
    let spec = usage_spec::UsageSpec::new(
        usage_spec::UsageScope::Admin,
        user_id,
        username,
        vm_id,
        status,
        q.channel_id,
        q.physical_model_id,
        q.credential_id,
        usage_spec::UsageSpec::range_from(from, to),
        tz,
    )
    .with_direction(direction)
    .with_tier(q.model_tier.clone());
    let rows = spec.series(&app.pool, usage_spec::Grain::Day).await?;
    Ok(Json(super::reports::daily_payload(rows, &range)))
}

/// GET /admin/debug/status:调试模式设置 + 已存报文用量(WO-164 令③)。
#[derive(Debug, Deserialize)]
struct DebugSettingsBody {
    #[serde(default)]
    enabled: Option<bool>,
    #[serde(default)]
    limit: Option<i64>,
    #[serde(default)]
    body_max_kb: Option<i64>,
    #[serde(default)]
    total_mb: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct CaptureListQuery {
    #[serde(default)]
    limit: Option<i64>,
    #[serde(default)]
    before_id: Option<i64>,
}

async fn admin_debug_status(
    State(app): State<BusinessState>,
    _admin: AdminContext,
) -> Result<Json<Value>, GatewayError> {
    let snap = app.gateway_settings.load();
    let (count, bytes) = crate::debug_capture::status(&app.pool).await?;
    Ok(Json(json!({
        "enabled": snap.debug_capture_enabled,
        "limit": snap.debug_capture_limit,
        "body_max_kb": snap.debug_capture_body_max_kb,
        "total_mb": snap.debug_capture_total_mb,
        "count": count,
        "bytes": bytes,
    })))
}

async fn admin_debug_settings(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Json(body): Json<DebugSettingsBody>,
) -> Result<Json<Value>, GatewayError> {
    if let Some(v) = body.limit {
        if !(1..=5000).contains(&v) {
            return Err(
                GatewayError::bad_request("limit must be between 1 and 5000")
                    .with_code("invalid_setting_range"),
            );
        }
    }
    if let Some(v) = body.body_max_kb {
        if !(16..=8192).contains(&v) {
            return Err(
                GatewayError::bad_request("body_max_kb must be between 16 and 8192")
                    .with_code("invalid_setting_range"),
            );
        }
    }
    if let Some(v) = body.total_mb {
        if !(16..=4096).contains(&v) {
            return Err(
                GatewayError::bad_request("total_mb must be between 16 and 4096")
                    .with_code("invalid_setting_range"),
            );
        }
    }
    crate::debug_capture::write_settings(
        &app.pool,
        body.enabled,
        body.limit,
        body.body_max_kb,
        body.total_mb,
    )
    .await?;
    crate::debug_capture::reload_snapshot(&app).await?;
    let snap = app.gateway_settings.load();
    let (count, bytes) = crate::debug_capture::status(&app.pool).await?;
    Ok(Json(json!({
        "enabled": snap.debug_capture_enabled,
        "limit": snap.debug_capture_limit,
        "body_max_kb": snap.debug_capture_body_max_kb,
        "total_mb": snap.debug_capture_total_mb,
        "count": count,
        "bytes": bytes,
    })))
}

async fn admin_debug_captures(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Query(q): Query<CaptureListQuery>,
) -> Result<Json<Value>, GatewayError> {
    let limit = q.limit.unwrap_or(50).clamp(1, 200);
    let rows = crate::debug_capture::list(&app.pool, limit, q.before_id).await?;
    let (count, bytes) = crate::debug_capture::status(&app.pool).await?;
    Ok(Json(
        json!({ "data": rows, "total": count, "bytes": bytes }),
    ))
}

async fn admin_debug_capture(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(request_id): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    crate::debug_capture::detail(&app.pool, &request_id)
        .await?
        .map(Json)
        .ok_or_else(GatewayError::admin_not_found)
}

async fn admin_debug_cleanup(
    State(app): State<BusinessState>,
    _admin: AdminContext,
) -> Result<Json<Value>, GatewayError> {
    let deleted = crate::debug_capture::cleanup(&app.pool).await?;
    Ok(Json(json!({ "ok": true, "deleted": deleted })))
}

/// GET /admin/usage/logs/{request_id}/matches:请求撮合轨迹全量(`call_matches`;
/// 归因位管理面放行,与明细行同律)。
async fn admin_usage_matches(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(request_id): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    let rows =
        hermes_router_usage_sqlite::call_matches::for_request(&app.pool, &request_id).await?;
    let attempts: Vec<Value> = rows
        .iter()
        .map(|m| {
            json!({
                "attempt_no": m.attempt_no,
                "outcome": m.outcome,
                "virtual_model_id": m.virtual_model_id,
                "physical_model_id": m.physical_model_id,
                "channel_id": m.channel_id,
                "endpoint_id": m.endpoint_id,
                "credential_id": m.credential_id,
                "producer_user_id": m.producer_user_id,
                "upstream_status": m.upstream_status,
                "failure_class": m.failure_class,
                "error_detail": m.error_detail,
                "started_at": hermes_core_primitives::time::format_epoch(m.started_at),
                "elapsed_ms": m.elapsed_ms,
            })
        })
        .collect();
    Ok(Json(json!({
        "request_id": request_id,
        "attempts": attempts,
        "total": attempts.len(),
    })))
}

/// 结算终态只读视图：从不可变调用事实派生，无 outbox/重放存储。
async fn admin_settlement_outbox(
    State(app): State<BusinessState>,
    _admin: AdminContext,
) -> Result<Json<Value>, GatewayError> {
    let counts: Vec<(String, i64)> = sqlx::query_as(
        "SELECT settlement_status, COUNT(*) FROM call_logs GROUP BY settlement_status",
    )
    .fetch_all(&app.pool)
    .await
    .map_err(GatewayError::from)?;
    let count_of = |wanted: &str| {
        counts
            .iter()
            .find(|(status, _)| status == wanted)
            .map_or(0, |(_, n)| *n)
    };
    let done: i64 = counts
        .iter()
        .filter(|(status, _)| status != "unsettled")
        .map(|(_, n)| *n)
        .sum();
    Ok(Json(json!({
        "pending": count_of("unsettled"),
        "processing": 0,
        "done": done,
        "dead": 0,
        "dead_items": [],
    })))
}

/// 请求终态同步结算天然幂等；存在调用事实即视作已结算，无重复扣款路径。
async fn admin_settlement_replay(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(event_id): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    let exists: i64 = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM call_logs WHERE request_id = ? OR settlement_ref = ?)",
    )
    .bind(&event_id)
    .bind(&event_id)
    .fetch_one(&app.pool)
    .await?;
    if exists == 0 {
        return Err(GatewayError::admin_not_found());
    }
    Ok(Json(json!({
        "ok": true,
        "event_id": event_id,
        "already_settled": true,
    })))
}

/// COLD_ARCHIVE_V1: archive watermarks + the latest cold files.
type ArchiveStateRow = (String, i64, i64, i64, i64);
type ArchiveRunRow = (i64, String, String, i64, i64, i64, i64, String, i64);

async fn admin_archive_status(
    State(app): State<BusinessState>,
    _admin: AdminContext,
) -> Result<Json<Value>, GatewayError> {
    let states: Vec<ArchiveStateRow> = sqlx::query_as(
        "SELECT table_name, watermark_id, watermark_created_at, archived_rows, updated_at \
         FROM archive_state ORDER BY table_name",
    )
    .fetch_all(&app.pool)
    .await
    .map_err(GatewayError::from)?;
    let runs: Vec<ArchiveRunRow> = sqlx::query_as(
        "SELECT id, table_name, file_path, min_id, max_id, rows, bytes, status, created_at \
         FROM archive_runs ORDER BY id DESC LIMIT 20",
    )
    .fetch_all(&app.pool)
    .await
    .map_err(GatewayError::from)?;
    // T13:每表阈值(settings 热层)/可删标记/当前热行数一次读齐。
    let (thresholds, low_water, batch) = crate::db::settings::archive_thresholds(&app.pool)
        .await
        .map_err(GatewayError::from)?;
    // T13:热行数 = 存档表清单的 live COUNT(管理面即时事实,非缓存)。
    let mut hot_counts: Vec<(String, i64)> = Vec::new();
    for spec in crate::db::archive::ARCHIVE_TABLES {
        let n: i64 = sqlx::query_scalar(&format!("SELECT COUNT(*) FROM {}", spec.table))
            .fetch_one(&app.pool)
            .await
            .map_err(GatewayError::from)?;
        hot_counts.push((spec.table.to_string(), n));
    }
    let call_logs_hot: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM call_logs")
        .fetch_one(&app.pool)
        .await
        .map_err(GatewayError::from)?;
    let call_logs_threshold = crate::db::archive::call_logs_threshold(&app.pool)
        .await
        .map_err(GatewayError::from)?;
    let specs: Vec<Value> = crate::db::archive::ARCHIVE_TABLES
        .iter()
        .map(|spec| json!({
            "table": spec.table,
            "settings_key": spec.settings_key,
            "threshold": thresholds.get(spec.settings_key).copied().unwrap_or(spec.default_rows),
            "hot_rows": hot_counts.iter().find(|(t, _)| t == spec.table).map(|(_, n)| *n).unwrap_or(0),
            "deletable": spec.deletable,
        }))
        .collect();
    Ok(Json(json!({
        "low_water_pct": low_water,
        "batch_rows": batch,
        "call_logs_hot_rows": call_logs_hot,
        "call_logs_threshold": call_logs_threshold,
        "tables": specs,
        "states": states.into_iter().map(|(table, watermark_id, watermark_created_at, archived_rows, updated_at)| json!({
            "table": table,
            "watermark_id": watermark_id,
            "watermark_created_at": watermark_created_at,
            "archived_rows": archived_rows,
            "updated_at": updated_at,
        })).collect::<Vec<_>>(),
        "runs": runs.into_iter().map(|(id, table, path, min_id, max_id, rows, bytes, status, created_at)| json!({
            "id": id,
            "table": table,
            "file": path,
            "min_id": min_id,
            "max_id": max_id,
            "rows": rows,
            "bytes": bytes,
            "status": status,
            "created_at": created_at,
        })).collect::<Vec<_>>(),
    })))
}

/// `POST /admin/archive/run`(T13):管理面立即触发一趟有界归档(不等待小时闸)。
/// 返回逐表结果(未超阈值表 = skipped);失败表逐项报告不阻断其它表。
async fn admin_archive_run_now(
    State(app): State<BusinessState>,
    _admin: AdminContext,
) -> Result<Json<Value>, GatewayError> {
    let now = hermes_core_primitives::time::now_epoch();
    let (_, low_water, batch) = crate::db::settings::archive_thresholds(&app.pool)
        .await
        .map_err(GatewayError::from)?;
    let database_url = app.config.database_url.clone();
    let mut results: Vec<Value> = Vec::new();
    // call_logs 沿用既有一趟(含 call_matches 配对)。
    match crate::db::archive::run_with(
        &app.pool,
        &database_url,
        now,
        crate::db::archive::call_logs_threshold(&app.pool)
            .await
            .map_err(GatewayError::from)?,
        low_water,
        batch,
    )
    .await
    {
        Ok(Some(r)) => results.push(json!({
            "table": "call_logs", "rows": r.rows, "max_id": r.max_id,
            "file": r.path.to_string_lossy(),
        })),
        Ok(None) => results.push(json!({ "table": "call_logs", "skipped": true })),
        Err(e) => results.push(json!({ "table": "call_logs", "error": e.to_string() })),
    }
    for spec in crate::db::archive::ARCHIVE_TABLES {
        let threshold = crate::db::settings::archive_thresholds(&app.pool)
            .await
            .map_err(GatewayError::from)?
            .0
            .get(spec.settings_key)
            .copied()
            .unwrap_or(spec.default_rows);
        match crate::db::archive::run_one_table(
            &app.pool,
            &database_url,
            now,
            spec,
            threshold,
            low_water,
            batch,
        )
        .await
        {
            Ok(Some(r)) => results.push(json!({
                "table": spec.table, "rows": r.rows, "max_id": r.max_id,
                "file": r.path.to_string_lossy(), "deletable": spec.deletable,
            })),
            Ok(None) => results.push(json!({ "table": spec.table, "skipped": true })),
            Err(e) => results.push(json!({ "table": spec.table, "error": e.to_string() })),
        }
    }
    Ok(Json(json!({ "ran_at": now, "results": results })))
}

// ─── T7:归档文件管理 ────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
struct ArchiveRunsQuery {
    #[serde(default)]
    page: Option<i64>,
    #[serde(default)]
    page_size: Option<i64>,
    #[serde(default)]
    table: Option<String>,
    #[serde(default)]
    status: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ArchiveDownloadQuery {
    /// primary(缺省)= 主文件;companion = call_matches 伴生文件。
    #[serde(default)]
    part: Option<String>,
}

fn archive_filters(q: &ArchiveRunsQuery) -> (Option<String>, Option<String>) {
    let norm = |v: &Option<String>| {
        v.as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != "all")
            .map(str::to_string)
    };
    (norm(&q.table), norm(&q.status))
}

/// 路径边界:冷文件 canonical 后必须位于归档根内(禁穿越/软链逃逸)。
fn archive_path_in_root(root: &std::path::Path, raw: &str) -> Option<std::path::PathBuf> {
    let root = std::fs::canonicalize(root).ok()?;
    let path = std::fs::canonicalize(raw).ok()?;
    path.starts_with(&root).then_some(path)
}

/// T7:归档清单行(id, table, file, min, max, rows, bytes, status, created,
/// finished, checksum, companion)。
type ArchiveRunListRow = (
    i64,
    String,
    String,
    i64,
    i64,
    i64,
    i64,
    String,
    i64,
    Option<i64>,
    Option<String>,
    Option<String>,
);

/// `GET /admin/archive/runs`:全量归档清单(分页 + 表/状态筛选;文件在场性)。
async fn admin_archive_runs(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Query(q): Query<ArchiveRunsQuery>,
) -> Result<Json<Value>, GatewayError> {
    let list_q = ListPageQuery {
        page: q.page,
        page_size: q.page_size,
        ..ListPageQuery::default()
    };
    let (limit, offset, page, page_size) = page_window(&app.gateway_settings.load(), &list_q);
    let (table, status) = archive_filters(&q);
    let total: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM archive_runs \
         WHERE (? IS NULL OR table_name = ?) AND (? IS NULL OR status = ?)",
    )
    .bind(&table)
    .bind(&table)
    .bind(&status)
    .bind(&status)
    .fetch_one(&app.pool)
    .await?;
    let rows: Vec<ArchiveRunListRow> = sqlx::query_as(
        "SELECT id, table_name, file_path, min_id, max_id, rows, bytes, status, \
         created_at, finished_at, checksum, companion_path \
         FROM archive_runs \
         WHERE (? IS NULL OR table_name = ?) AND (? IS NULL OR status = ?) \
         ORDER BY id DESC LIMIT ? OFFSET ?",
    )
    .bind(&table)
    .bind(&table)
    .bind(&status)
    .bind(&status)
    .bind(limit)
    .bind(offset)
    .fetch_all(&app.pool)
    .await?;
    let data: Vec<Value> = rows
        .into_iter()
        .map(
            |(
                id,
                table_name,
                file,
                min_id,
                max_id,
                rows,
                bytes,
                status,
                created_at,
                finished_at,
                checksum,
                companion_path,
            )| {
                json!({
                    "id": id,
                    "table": table_name,
                    "file": file,
                    "filename": std::path::Path::new(&file)
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default(),
                    "file_exists": std::path::Path::new(&file).exists(),
                    "companion_path": companion_path,
                    "companion_exists": companion_path
                        .as_deref()
                        .is_some_and(|p| std::path::Path::new(p).exists()),
                    "min_id": min_id,
                    "max_id": max_id,
                    "rows": rows,
                    "bytes": bytes,
                    "checksum": checksum,
                    "status": status,
                    "created_at": created_at,
                    "finished_at": finished_at,
                })
            },
        )
        .collect();
    Ok(Json(json!({
        "object": "list",
        "data": data,
        "total": total,
        "page": page,
        "page_size": page_size,
    })))
}

/// `GET /admin/archive/runs/{id}/download`:单文件下载(attachment;根内校验)。
async fn admin_archive_download(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
    Query(q): Query<ArchiveDownloadQuery>,
) -> Result<Response, GatewayError> {
    let row: Option<(String, Option<String>)> =
        sqlx::query_as("SELECT file_path, companion_path FROM archive_runs WHERE id = ?")
            .bind(id)
            .fetch_optional(&app.pool)
            .await?;
    let Some((primary, companion)) = row else {
        return Err(GatewayError::admin_not_found());
    };
    let raw = if q.part.as_deref() == Some("companion") {
        companion.ok_or_else(GatewayError::admin_not_found)?
    } else {
        primary
    };
    let root = crate::db::archive::archive_root(&app.config.database_url);
    let path = archive_path_in_root(&root, &raw).ok_or_else(GatewayError::admin_not_found)?;
    let bytes = tokio::fs::read(&path)
        .await
        .map_err(|_| GatewayError::admin_not_found())?;
    let filename = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| format!("archive-{id}.ndjson.gz"));
    let disposition = HeaderValue::from_str(&format!("attachment; filename=\"{filename}\""))
        .map_err(|_| GatewayError::server())?;
    Ok((
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/gzip")],
        [("content-disposition", disposition)],
        Body::from(bytes),
    )
        .into_response())
}

/// `POST /admin/archive/runs/batch` `{ids, op:"delete"}`:删文件(主+伴生)+ 行;
/// 不动 `archive_state` 水位(已归档事实保留)。逐项部分成功契约。
async fn admin_archive_batch(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Json(body): Json<BatchRequest>,
) -> Result<Json<Value>, GatewayError> {
    let (ids, op) = validate_batch(&body, app.gateway_settings.load().batch_limit)?;
    if op != BatchOp::Delete {
        return Err(
            GatewayError::bad_request("archive batch supports op=delete only")
                .with_code("batch_op_rejected"),
        );
    }
    let ids = parse_numeric_ids(ids)?;
    let root = crate::db::archive::archive_root(&app.config.database_url);
    let mut results: Vec<BatchItem> = Vec::with_capacity(ids.len());
    for id in ids {
        let row: Option<(String, Option<String>)> =
            sqlx::query_as("SELECT file_path, companion_path FROM archive_runs WHERE id = ?")
                .bind(id)
                .fetch_optional(&app.pool)
                .await?;
        let Some((primary, companion)) = row else {
            results.push(BatchItem {
                id: id.to_string(),
                ok: false,
                error: Some("archive run not found".into()),
            });
            continue;
        };
        for raw in std::iter::once(Some(primary))
            .chain(std::iter::once(companion))
            .flatten()
        {
            if let Some(path) = archive_path_in_root(&root, &raw) {
                if let Err(e) = tokio::fs::remove_file(&path).await {
                    tracing::warn!(id, path = %path.display(), error = %e, "archive file delete failed");
                }
            }
        }
        match sqlx::query("DELETE FROM archive_runs WHERE id = ?")
            .bind(id)
            .execute(&app.pool)
            .await
        {
            Ok(_) => results.push(BatchItem {
                id: id.to_string(),
                ok: true,
                error: None,
            }),
            Err(e) => results.push(BatchItem {
                id: id.to_string(),
                ok: false,
                error: Some(e.to_string()),
            }),
        }
    }
    Ok(batch_response(results))
}

// ═══ PRASEODYMIUM_V1:路由策略体系管理面(D1/D2/D5/D6/D7;ADR-P1/P3/P4/P6)════
fn public_routing_policy(r: &db::routing_policies::RoutingPolicyRow) -> Value {
    json!({
        "id": r.id,
        "name": r.name,
        "kind": r.kind,
        "params": serde_json::from_str::<Value>(&r.params_json).unwrap_or(Value::Null),
        "is_active": r.is_active != 0,
        "created_at": r.created_at,
    })
}

async fn list_routing_policies(
    State(app): State<BusinessState>,
    _admin: AdminContext,
) -> Result<Json<Value>, GatewayError> {
    let rows = db::routing_policies::list_policies(&app.pool).await?;
    Ok(Json(json!({
        "object": "list",
        "items": rows.iter().map(public_routing_policy).collect::<Vec<_>>(),
    })))
}

#[derive(Debug, Deserialize)]
struct RoutingPolicyRequest {
    name: String,
    kind: String,
    #[serde(default)]
    params: Option<Value>,
    #[serde(default)]
    is_active: Option<bool>,
}

async fn create_routing_policy(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Json(body): Json<RoutingPolicyRequest>,
) -> Result<Response, GatewayError> {
    let name = body.name.trim();
    if name.is_empty() {
        return Err(GatewayError::bad_request("policy name is required"));
    }
    // kind 合法性 = 注册表词表单源(核心 RoutePolicyKind ∪ AttemptPolicyKind 解析
    // 回缺省的口径不允许出现在管理面 —— 管理面必须显式拒绝未知 kind)
    let known = hermes_core_routing::ROUTE_POLICY_KINDS
        .iter()
        .any(|k| k.as_str() == body.kind)
        || hermes_core_routing::ATTEMPT_POLICY_KINDS
            .iter()
            .any(|k| k.as_str() == body.kind);
    if !known {
        return Err(
            GatewayError::bad_request(&format!("unknown policy kind '{}'", body.kind))
                .with_code("invalid_policy_kind"),
        );
    }
    let params_json = body
        .params
        .unwrap_or(Value::Object(Default::default()))
        .to_string();
    let row = db::routing_policies::create_policy(
        &app.pool,
        name,
        &body.kind,
        &params_json,
        body.is_active.unwrap_or(true),
    )
    .await
    .map_err(|e| {
        if e.as_database_error()
            .is_some_and(|d| d.is_unique_violation())
        {
            GatewayError::conflict("policy name already exists")
                .with_code("routing_policy_conflict")
        } else {
            GatewayError::from(e)
        }
    })?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "routing_policy": public_routing_policy(&row) })),
    )
        .into_response())
}

async fn update_routing_policy(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
    Json(body): Json<RoutingPolicyRequest>,
) -> Result<Json<Value>, GatewayError> {
    let name = body.name.trim();
    if name.is_empty() {
        return Err(GatewayError::bad_request("policy name is required"));
    }
    let known = hermes_core_routing::ROUTE_POLICY_KINDS
        .iter()
        .any(|k| k.as_str() == body.kind)
        || hermes_core_routing::ATTEMPT_POLICY_KINDS
            .iter()
            .any(|k| k.as_str() == body.kind);
    if !known {
        return Err(
            GatewayError::bad_request(&format!("unknown policy kind '{}'", body.kind))
                .with_code("invalid_policy_kind"),
        );
    }
    let params_json = body
        .params
        .unwrap_or(Value::Object(Default::default()))
        .to_string();
    let row = db::routing_policies::update_policy(
        &app.pool,
        id,
        db::routing_policies::PolicyPatch {
            name: Some(name.to_string()),
            kind: Some(body.kind.clone()),
            params_json: Some(params_json),
            is_active: body.is_active,
        },
    )
    .await?
    .ok_or_else(GatewayError::admin_not_found)?;
    Ok(Json(
        json!({ "routing_policy": public_routing_policy(&row) }),
    ))
}

async fn delete_routing_policy(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
) -> Result<Json<Value>, GatewayError> {
    let n = db::routing_policies::delete_policy(&app.pool, id).await?;
    if n == 0 {
        return Err(GatewayError::admin_not_found());
    }
    // ON DELETE SET NULL 已把挂靠解绑(平台模型回旧列 / 渠道回 credential_major)
    Ok(Json(json!({ "deleted": n })))
}

/// PUT /admin/channels/{id}/attempt-policy(ADR-P1):挂靠/解绑凭证调度策略。
/// body `{"routing_policy_id": number|null}`;null = credential_major(现状)。
async fn set_channel_attempt_policy(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, GatewayError> {
    let policy_id = body.get("routing_policy_id").and_then(Value::as_i64);
    if let Some(pid) = policy_id {
        db::routing_policies::find_policy(&app.pool, pid)
            .await?
            .ok_or_else(GatewayError::admin_not_found)?;
    }
    db::channels::set_attempt_policy(&app.pool, id, policy_id).await?;
    Ok(Json(json!({ "attempt_policy_id": policy_id })))
}

/// PUT /admin/virtual-models/{id}/routing-policy(ADR-P1):挂靠/解绑路由策略。
/// body `{"routing_policy_id": number|null}`;null = 跟随旧列(绞杀者回滚位)。
async fn set_vm_routing_policy(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, GatewayError> {
    let policy_id = body.get("routing_policy_id").and_then(Value::as_i64);
    if let Some(pid) = policy_id {
        db::routing_policies::find_policy(&app.pool, pid)
            .await?
            .ok_or_else(GatewayError::admin_not_found)?;
    }
    db::virtual_models::set_routing_policy(&app.pool, id, policy_id).await?;
    Ok(Json(json!({ "routing_policy_id": policy_id })))
}

/// POST /admin/channels/{id}/account-window/reset(AC-RG4):账号窗人工解除。
/// body `{"account_key": "..."}`;无窗 = 幂等成功(`reset: false`)。
/// HYDRARGYUM_V1 D5:同批解内存缓存 + DB 生效行(解除人落 `resolved_by`)。
async fn reset_channel_account_window(
    State(app): State<BusinessState>,
    admin: AdminContext,
    Path(id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, GatewayError> {
    let key = body
        .get("account_key")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|k| !k.is_empty())
        .ok_or_else(|| {
            GatewayError::bad_request("account_key is required").with_code("invalid_account_key")
        })?;
    let reset = app
        .invoker
        .reset_account_window(id, key, &admin.0.user_id)
        .await?;
    Ok(Json(json!({ "reset": reset })))
}

/// GET /admin/account-blocks(HYDRARGYUM_V1 D5 / 审计 V-006):账号禁用窗列表。
///
/// 两个视图**分开如实呈现**,禁混成一个「窗列表」:
/// * `blocks` = DB 生效行(跨重启;`blocked_until` NULL = 永久窗,人工解除唯一出口);
/// * `cooling` = **本实例** TTL 冷却窗(进程内瞬态,重启即清 —— 如实标注,
///   把原先不可见的运行时状态变成可见事实 = INV-2 最低要求)。
async fn list_account_blocks(
    State(app): State<BusinessState>,
    _admin: AdminContext,
) -> Result<Json<Value>, GatewayError> {
    let blocks = app.invoker.account_blocks().await?;
    let cooling: Vec<Value> = app
        .invoker
        .account_cooling_windows()
        .into_iter()
        .map(|(channel_id, account_key)| {
            json!({ "channel_id": channel_id, "account_key": account_key })
        })
        .collect();
    Ok(Json(json!({
        "blocks": blocks,
        "cooling": cooling,
        // 口径披露:瞬态窗不是跨重启事实,前端不得据此判定「永久」
        "cooling_scope": "instance",
    })))
}

/// GET /admin/error-registry(HYDRARGYUM_V1 D6 / 审计 V-009/V-010/V-015):
/// 错误契约登记簿全量(含未生效行)+ 主责域闭集单源(与写侧校验同源)。
async fn list_error_registry(
    State(app): State<BusinessState>,
    _admin: AdminContext,
) -> Result<Json<Value>, GatewayError> {
    let rows = hermes_router_platform::db::error_registry::list(&app.pool).await?;
    Ok(Json(json!({
        "items": rows,
        // 闭集单源 = `GatewayError::ERROR_SOURCES`(写侧校验与前端下拉同吃这一份)
        "sources": GatewayError::ERROR_SOURCES,
        "total": rows.len(),
    })))
}

/// 登记簿单码改写请求体(全字段可选 = 局部更新;缺省 = 不改)。
#[derive(Debug, Deserialize)]
struct ErrorRegistryPatch {
    /// 空串 = 清空模板(回落既有渲染轨)
    #[serde(default)]
    message_template: Option<String>,
    /// 允许责任域集合(**闭集校验**;空数组 = 400,禁「配成空 = 永不匹配」的隐性封禁)
    #[serde(default)]
    allowed_sources: Option<Vec<String>>,
    #[serde(default)]
    is_active: Option<bool>,
}

/// PUT /admin/error-registry/{code}:单码改写(文案模板 / 允许责任域集合 / 启停)。
/// 令⑨:上游透传位退役(`IntoResponse` 恒发网关信封,客户端永不见上游原文)。
///
/// 未知码 = 404(不许「写进空气里」);允许域集合越出闭集 = 400 `invalid_allowed_source`
/// (AC-16 的配置域校验:把 `model_not_found` 收窄成只含 `client` 必须**配得进**,
/// 配错值必须**报得出**)。写后热重建 ⇒ 下一请求即生效(不发版)。
async fn update_error_registry(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(code): Path<String>,
    Json(body): Json<ErrorRegistryPatch>,
) -> Result<Json<Value>, GatewayError> {
    let allowed = match &body.allowed_sources {
        Some(list) => {
            let mut seen: Vec<String> = Vec::new();
            for s in list {
                if !GatewayError::ERROR_SOURCES.contains(&s.as_str()) {
                    return Err(GatewayError::bad_request(&format!(
                        "allowed_sources must be a subset of {}",
                        GatewayError::ERROR_SOURCES.join("|")
                    ))
                    .with_code("invalid_allowed_source"));
                }
                if !seen.iter().any(|k| k == s) {
                    seen.push(s.clone());
                }
            }
            if seen.is_empty() {
                return Err(
                    GatewayError::bad_request("allowed_sources must not be empty")
                        .with_code("invalid_allowed_source"),
                );
            }
            Some(seen.join(","))
        }
        None => None,
    };
    let template = body.message_template.as_ref().map(|raw| {
        let t = raw.trim();
        if t.is_empty() {
            None
        } else {
            Some(t)
        }
    });
    let ok = hermes_router_platform::db::error_registry::update(
        &app.pool,
        &code,
        template,
        allowed.as_deref(),
        body.is_active,
    )
    .await?;
    if !ok {
        return Err(GatewayError::admin_not_found());
    }
    // 写后热重建:下一请求即生效(与 settings / 发送池同范式)
    reload_after_write(&app).await;
    Ok(Json(json!({ "updated": true, "code": code })))
}

/// 错误契约/归因规则写后重载热快照(失败只留痕,不回滚已提交写)。
async fn reload_after_write(app: &BusinessState) {
    if let Err(e) = crate::debug_capture::reload_snapshot(app).await {
        tracing::error!(error = %e, "gateway snapshot reload after error-rule write failed");
    }
}

fn public_error_rule(r: &db::routing_policies::ErrorRuleRow) -> Value {
    json!({
        "id": r.id,
        "name": r.name,
        "priority": r.priority,
        "match_status": r.match_status,
        "match_code": r.match_code,
        "match_keyword": r.match_keyword,
        "failure_class": r.failure_class,
        // HYDRARGYUM_V1 D6d:三输出列(null = 沿用现行为 = 回滚位)
        "stable_code": r.stable_code,
        "message_override": r.message_override,
        "client_visible": r.client_visible.map(|v| v != 0),
        "is_active": r.is_active != 0,
        "hit_count": r.hit_count,
        "created_at": r.created_at,
        "updated_at": r.updated_at,
    })
}

async fn list_error_rules(
    State(app): State<BusinessState>,
    _admin: AdminContext,
) -> Result<Json<Value>, GatewayError> {
    let rows = db::routing_policies::list_error_rules(&app.pool).await?;
    Ok(Json(json!({
        "object": "list",
        "items": rows.iter().map(public_error_rule).collect::<Vec<_>>(),
    })))
}

/// 归因类别词表(管理面校验单源 = `FailureClass::as_str` 闭集)。
fn is_valid_failure_class(s: &str) -> bool {
    use hermes_core_drivers::fault::FailureClass as F;
    [
        F::Credential,
        F::Quota,
        F::Capacity,
        F::ModelUnavailable,
        F::UnsupportedParam,
        F::InvalidPayload,
        F::UpstreamServerError,
        F::Transport,
        F::Parse,
        F::BuildRequest,
        F::Unsupported,
        F::EnvelopeUnrecognized,
        // UNBITRIUM_V1 D4:闭集收口(未知退役;billing/upstream_rejected 入册)。
        F::Billing,
        F::UpstreamRejected,
    ]
    .iter()
    .any(|c| c.as_str() == s)
}

#[derive(Debug, Deserialize)]
struct ErrorRuleRequest {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    priority: Option<i64>,
    #[serde(default)]
    match_status: Option<Option<i64>>,
    #[serde(default)]
    match_code: Option<Option<String>>,
    #[serde(default)]
    match_keyword: Option<Option<String>>,
    failure_class: String,
    // HYDRARGYUM_V1 D6d(令③ / 审计 V-009/V-015):三输出列(同 match_code 的
    // 保留/清除/覆写三态语义;缺省 = 不改)。
    #[serde(default)]
    stable_code: Option<Option<String>>,
    #[serde(default)]
    message_override: Option<Option<String>>,
    #[serde(default)]
    client_visible: Option<Option<bool>>,
    #[serde(default)]
    is_active: Option<bool>,
}

/// HYDRARGYUM_V1 D6d(令③ / 审计 V-009):归一目标必须是**登记簿在册码**。
///
/// 为什么必须闭集:若允许把上游原码归一到任意串,台账的码面会重新变成开放集 ——
/// 那正是本批要治的病(V-009)。空/缺省 = 不归一(回滚位),不校验。
async fn validate_stable_code(app: &BusinessState, code: &str) -> Result<(), GatewayError> {
    let code = code.trim();
    if code.is_empty() {
        return Ok(());
    }
    // C15:api 层禁内联 SQL ⇒ 在册判定住仓储(`db::error_registry::is_active_code`)
    let registered =
        hermes_router_platform::db::error_registry::is_active_code(&app.pool, code).await?;
    if !registered {
        return Err(GatewayError::bad_request(&format!(
            "stable_code '{code}' is not a registered error code"
        ))
        .with_code("invalid_stable_code"));
    }
    Ok(())
}

async fn create_error_rule(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Json(body): Json<ErrorRuleRequest>,
) -> Result<Response, GatewayError> {
    if !is_valid_failure_class(&body.failure_class) {
        return Err(GatewayError::bad_request(&format!(
            "unknown failure_class '{}'",
            body.failure_class
        ))
        .with_code("invalid_failure_class"));
    }
    if let Some(Some(code)) = body.stable_code.as_ref() {
        validate_stable_code(&app, code).await?;
    }
    let row = db::routing_policies::create_error_rule(
        &app.pool,
        body.name.as_deref().unwrap_or("").trim(),
        body.priority.unwrap_or(100).clamp(0, 100_000),
        body.match_status.unwrap_or(None),
        body.match_code
            .unwrap_or(None)
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty()),
        body.match_keyword
            .unwrap_or(None)
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty()),
        &body.failure_class,
        body.is_active.unwrap_or(true),
        body.stable_code
            .clone()
            .unwrap_or(None)
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty()),
        body.message_override
            .clone()
            .unwrap_or(None)
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty()),
        body.client_visible.unwrap_or(None),
    )
    .await?;
    reload_after_write(&app).await;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "error_rule": public_error_rule(&row) })),
    )
        .into_response())
}

async fn update_error_rule(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
    Json(body): Json<ErrorRuleRequest>,
) -> Result<Json<Value>, GatewayError> {
    if !is_valid_failure_class(&body.failure_class) {
        return Err(GatewayError::bad_request(&format!(
            "unknown failure_class '{}'",
            body.failure_class
        ))
        .with_code("invalid_failure_class"));
    }
    if let Some(Some(code)) = body.stable_code.as_ref() {
        validate_stable_code(&app, code).await?;
    }
    let row = db::routing_policies::update_error_rule(
        &app.pool,
        id,
        db::routing_policies::ErrorRulePatch {
            name: body.name.clone().map(|n| n.trim().to_string()),
            priority: body.priority.map(|p| p.clamp(0, 100_000)),
            match_status: body.match_status,
            match_code: body
                .match_code
                .map(|opt| opt.map(|c| c.trim().to_string()).filter(|c| !c.is_empty())),
            match_keyword: body
                .match_keyword
                .map(|opt| opt.map(|k| k.trim().to_string()).filter(|k| !k.is_empty())),
            failure_class: Some(body.failure_class.clone()),
            stable_code: body
                .stable_code
                .clone()
                .map(|opt| opt.map(|c| c.trim().to_string()).filter(|c| !c.is_empty())),
            message_override: body
                .message_override
                .clone()
                .map(|opt| opt.map(|m| m.trim().to_string()).filter(|m| !m.is_empty())),
            client_visible: body.client_visible,
            is_active: body.is_active,
        },
    )
    .await?
    .ok_or_else(GatewayError::admin_not_found)?;
    reload_after_write(&app).await;
    Ok(Json(json!({ "error_rule": public_error_rule(&row) })))
}

async fn delete_error_rule(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
) -> Result<Json<Value>, GatewayError> {
    let n = db::routing_policies::delete_error_rule(&app.pool, id).await?;
    if n == 0 {
        return Err(GatewayError::admin_not_found());
    }
    reload_after_write(&app).await;
    Ok(Json(json!({ "deleted": n })))
}

/// POST /admin/error-rules/reorder:优先级拖拽重排(body `{"ordered_ids": [...]}`,
/// client_whitelist 先例;数组序 = priority 升序目标态)。
async fn reorder_error_rules(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Json(body): Json<Value>,
) -> Result<Json<Value>, GatewayError> {
    let ids: Vec<i64> = body
        .get("ordered_ids")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_i64).collect())
        .ok_or_else(|| {
            GatewayError::bad_request("ordered_ids is required").with_code("invalid_request")
        })?;
    if ids.len() > 100 {
        return Err(
            GatewayError::bad_request("ordered_ids must be at most 100 entries")
                .with_code("invalid_request"),
        );
    }
    db::routing_policies::reorder_error_rules(&app.pool, &ids).await?;
    reload_after_write(&app).await;
    Ok(Json(json!({ "reordered": ids.len() })))
}

fn public_decision(r: &db::routing_policies::DecisionRow) -> Value {
    json!({
        "id": r.id,
        "request_id": r.request_id,
        "virtual_model_id": r.virtual_model_id,
        "layer": r.layer,
        "route_id": r.route_id,
        "channel_id": r.channel_id,
        "endpoint_id": r.endpoint_id,
        "credential_id": r.credential_id,
        "action": r.action,
        "failure_class": r.failure_class,
        "rule_id": r.rule_id,
        "detail": r.detail,
        "elapsed_ms": r.elapsed_ms,
        "created_at": r.created_at,
    })
}

/// GET /admin/routing-decisions?limit=50:近期决策(管理端列表)。
async fn list_routing_decisions(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Query(q): Query<ListPageQuery>,
) -> Result<Json<Value>, GatewayError> {
    let limit = q.page_size.unwrap_or(50).clamp(1, 200);
    let rows = db::routing_policies::recent_decisions(&app.pool, limit).await?;
    Ok(Json(json!({
        "object": "list",
        "items": rows.iter().map(public_decision).collect::<Vec<_>>(),
    })))
}

/// GET /admin/routing-decisions/{request_id}(AC-RG6):按请求回放完整决策链。
async fn replay_routing_decisions(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(request_id): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    let rows = db::routing_policies::decisions_for_request(&app.pool, &request_id).await?;
    Ok(Json(json!({
        "object": "list",
        "request_id": request_id,
        "items": rows.iter().map(public_decision).collect::<Vec<_>>(),
    })))
}

#[cfg(test)]
mod lawrencium_pricing_tests {
    use super::{validate_multipliers, vm_multiplier_to_ppm};

    /// LAWRENCIUM_V1 D5(令⑧):双倍率写入口闸 ——
    /// 收购倍率 ≤ 出售倍率;十进制 → ppm 半进位;越界 400 稳定码。
    #[test]
    fn multiplier_bounds_and_ordering() {
        // 十进制 → ppm(1.0 = 1_000_000;1.25 = 1_250_000;0.9 = 900_000)
        assert_eq!(vm_multiplier_to_ppm(1.0).unwrap(), 1_000_000);
        assert_eq!(vm_multiplier_to_ppm(1.25).unwrap(), 1_250_000);
        assert_eq!(vm_multiplier_to_ppm(0.9).unwrap(), 900_000);
        assert_eq!(vm_multiplier_to_ppm(0.0).unwrap(), 0);
        // 域:负 / 非有限 / 超上界 400 `invalid_price`
        assert!(vm_multiplier_to_ppm(-0.1).is_err());
        assert!(vm_multiplier_to_ppm(f64::NAN).is_err());
        assert!(vm_multiplier_to_ppm(1001.0).is_err());
        // 等值合法(毛利 0)
        assert!(validate_multipliers(1_000_000, 1_000_000).is_ok());
        // 收购 < 出售合法
        assert!(validate_multipliers(1_500_000, 900_000).is_ok());
        // 收购 > 出售拒(错误码稳定)
        let err = validate_multipliers(900_000, 1_000_000).unwrap_err();
        assert!(format!("{err:?}").contains("purchase_price_exceeds_sale"));
    }
}
