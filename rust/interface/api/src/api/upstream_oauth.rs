//! 上游凭据 OAuth 引擎(RADON_V1 D7 恢复;第八十五次业主令④ / Q-5 A)。
//!
//! **严格分域**:本模块铸造的是「调用上游所需的 access_token」,产物落
//! `channel_credentials`(`kind='oauth'`) + `provider_credentials`(归属侧表);
//! 与身份域 OAuth(用第三方平台登录本系统)零耦合。
//!
//! **状态归属**:在途流持久化落表(`upstream_oauth_flows`,042/068),载荷
//! 密文 + TTL + 单次消费;驱动零共享可变态(C9)。
//!
//! **流绑定实例**:`channel_id` = 实例执行腿;`provider.vendor()` 必须等于
//! `provider_instances.driver_name`。回调是唯一免鉴权入口,权限完全由 state
//! 绑定;令牌以密文暂存行内,铸成凭据必须由已鉴权 complete 触发。
//!
//! **明确不建**(ADR-RD-07):质量分/权重/冷却/状态机/凭证事件表。

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use hermes_core_drivers::{
    upstream_oauth_registrations, UpstreamChannelCtx, UpstreamFlowKind, UpstreamFlowOutcome,
    UpstreamFlowStart, UpstreamOAuthProvider, UpstreamTokens,
};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::auth::{AdminContext, AuthContext};
use crate::db::{
    self, channel_credentials, provider_credentials, provider_instances, upstream_flows,
};
use crate::BusinessState;
use hermes_router_platform::error::GatewayError;

/// 浏览器回跳唯一路径(与 10 家驱动 `redirect_path` 同源)。
pub const UPSTREAM_OAUTH_CALLBACK_PATH: &str = "/upstream-oauth/callback";
/// TENNESSINE_V1:上游强校验回跳路径别名(商汤小浣熊实测:redirect 路径非
/// `/auth/callback` ⇒ 授权页报「授权链接无效」;参考平台本地回调同路径,
/// Lamp-Guide 注册表 `CallbackPath: "/auth/callback"` 同源)。同 handler 同
/// fail-closed 语义(state 绑定/暂存/单次消费),仅路径别名。
pub const UPSTREAM_OAUTH_CALLBACK_ALIAS_PATH: &str = "/auth/callback";

const FLOW_TTL_SECS: i64 = 600;
const DEVICE_TTL_MIN: i64 = 60;
const DEVICE_TTL_MAX: i64 = 3600;

fn now_epoch() -> i64 {
    hermes_core_primitives::time::now_epoch()
}

fn flow_kind_name(kind: UpstreamFlowKind) -> &'static str {
    kind.as_str()
}

/// COPERNICIUM_V1 S06(G7-T3,令⑨):铸造身份材料挖掘单源 —— 各驱动铸造响应的
/// `meta` 身份键异构(cline=email/userId、zcode=user_id/display_name、
/// loomy=userid/phone、trae=uid/nickname、lobsterai=user_id/nickname…),
/// 按稳定优先级取首个非空字符串值;仅作**自动备注名**,不做账号列扩面
/// (`account_key` 仍限 email/uid 既有口径)。
pub fn identity_from_meta(meta: &Value) -> Option<&str> {
    const IDENTITY_KEYS: [&str; 8] = [
        "email",
        "user_id",
        "userid",
        "uid",
        "username",
        "nickname",
        "display_name",
        "phone",
    ];
    IDENTITY_KEYS.iter().find_map(|k| {
        meta.get(*k)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
    })
}

/// 备注三腿同律(令⑨):用户显式填了以用户为准;否则铸造身份材料
/// (OAuth 腿 = `identity_from_meta`;手贴/平台腿 = `account_key` 由调用方
/// 以同形链接入);无任何材料回落腿缺省。
pub fn resolve_credential_label<'a>(
    explicit: Option<&'a str>,
    meta: &'a Value,
    fallback: &'a str,
) -> &'a str {
    explicit
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| identity_from_meta(meta))
        .unwrap_or(fallback)
}

fn flow_start_kind(flow: &UpstreamFlowStart) -> UpstreamFlowKind {
    use UpstreamFlowKind as K;
    match flow {
        UpstreamFlowStart::AuthorizationCode { .. } => K::AuthorizationCode,
        UpstreamFlowStart::DeviceCode { .. } => K::DeviceCode,
        UpstreamFlowStart::Qr { .. } => K::Qr,
        UpstreamFlowStart::Sms { .. } => K::Sms,
        UpstreamFlowStart::DirectToken { .. } => K::DirectToken,
    }
}

fn provider_by_id(id: &str) -> Option<&'static dyn UpstreamOAuthProvider> {
    upstream_oauth_registrations()
        .map(|r| r.provider)
        .find(|p| p.id() == id)
}

fn flow_expired_err() -> GatewayError {
    GatewayError::new(
        StatusCode::NOT_FOUND,
        hermes_router_platform::error::ApiError::new(
            "flow not found or expired",
            hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
        )
        .with_code("upstream_oauth_flow_expired"),
    )
}

fn provider_unknown() -> GatewayError {
    GatewayError::new(
        StatusCode::NOT_FOUND,
        hermes_router_platform::error::ApiError::new(
            "unknown upstream oauth provider",
            hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
        )
        .with_code("upstream_oauth_provider_unknown"),
    )
}

fn provider_mismatch(provider: &str, vendor: &str) -> GatewayError {
    GatewayError::new(
        StatusCode::UNPROCESSABLE_ENTITY,
        hermes_router_platform::error::ApiError::new(
            format!("provider '{provider}' cannot mint credentials for driver '{vendor}'"),
            hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
        )
        .with_code("upstream_oauth_provider_mismatch"),
    )
}

fn pending_response() -> Response {
    (StatusCode::OK, Json(json!({ "status": "pending" }))).into_response()
}

/// DUBNIUM_V1 D4:按专业 ID 解实例(Path 换轨后唯一外部寻址)。
async fn instance_by_uid(
    app: &BusinessState,
    uid: &str,
) -> Result<provider_instances::ProviderInstanceRow, GatewayError> {
    provider_instances::find_by_uid(&app.pool, uid)
        .await?
        // DUBNIUM_V1 D4:错误码复用登记簿既有的 provider_instance_not_found
        // (114 播种;单一事实源,禁旁路新码 —— ST-I18N-1 缺集归零)。
        .ok_or_else(super::provider_instances::instance_not_found_public)
}

async fn instance_by_id(
    app: &BusinessState,
    id: i64,
) -> Result<provider_instances::ProviderInstanceRow, GatewayError> {
    provider_instances::find_by_id(&app.pool, id)
        .await?
        .ok_or_else(|| {
            GatewayError::new(
                StatusCode::NOT_FOUND,
                hermes_router_platform::error::ApiError::new(
                    "provider instance not found",
                    hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
                )
                .with_code("provider_instance_not_found"),
            )
        })
}

/// 实例不向当前授权调用者开放。
fn credentials_disabled() -> GatewayError {
    GatewayError::new(
        StatusCode::FORBIDDEN,
        hermes_router_platform::error::ApiError::new(
            "this provider instance is private",
            hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
        ),
    )
    .with_code("instance_private")
}

async fn resolve_provider(
    instance: &provider_instances::ProviderInstanceRow,
    provider_id: &str,
) -> Result<&'static dyn UpstreamOAuthProvider, GatewayError> {
    let provider = provider_by_id(provider_id).ok_or_else(provider_unknown)?;
    if !provider.serves_vendor(&instance.driver_name) {
        return Err(provider_mismatch(provider.id(), &instance.driver_name));
    }
    Ok(provider)
}

/// COPERNICIUM_V1 S06(G7-T1,附录 I F5):流发起 = 声明单源闸 —— `flows()`
/// 未声明的流型拒绝发起(422,与提交面 paste 闸同码),杜绝「休眠腿仍可经
/// API 触达」的声明⇄可达漂移(上游 QR 腿判例:TENNESSINE D8 改判授权码
/// 单值后 start-qr 路由此前仍直通)。
fn require_flow_declared(
    provider: &dyn UpstreamOAuthProvider,
    accepted: &[UpstreamFlowKind],
) -> Result<(), GatewayError> {
    if provider.flows().iter().any(|f| accepted.contains(f)) {
        return Ok(());
    }
    Err(GatewayError::new(
        StatusCode::UNPROCESSABLE_ENTITY,
        hermes_router_platform::error::ApiError::new(
            "this flow kind is not declared by the driver",
            hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
        )
        .with_code("credential_auth_method_unsupported"),
    ))
}

/// COPERNICIUM_V1 S03(G2-T1,令⑧):铸造/刷新上下文 vendor_config 组装单源 ——
/// 实例 config 之上注入门面 `default_config` 声明缺省(区域固化;合并件与
/// serving 侧 invoker 同源 = `apply_default_config`)。manifest 解析走静态
/// 注册表(`registrations()`,与 boot 装配同源),零 app 状态依赖;未注册名
/// 不注入(保持原 config,错误归注册面闸)。
fn ctx_vendor_config(instance: &provider_instances::ProviderInstanceRow) -> Value {
    let mut config = instance.config_json();
    if let Some(m) = upstream_manifest_of(&instance.driver_name) {
        m.apply_default_config(&mut config);
    }
    config
}

fn upstream_manifest_of(name: &str) -> Option<&'static hermes_core_drivers::DriverManifest> {
    hermes_core_drivers::registrations()
        .find(|r| r.manifest.name == name)
        .map(|r| &r.manifest)
}

/// CALIFORNIUM_V1 D7(CF-18①):快照列退役 —— OAuth 上下文基址 = 首个启用接入点
/// 派生(空池 = 空串,与退役前快照缺省同形;上游将显式拒绝,不本地伪造地址)。
async fn channel_ctx(
    pool: &sqlx::SqlitePool,
    instance: &provider_instances::ProviderInstanceRow,
) -> Result<UpstreamChannelCtx, sqlx::Error> {
    let base_url = provider_instances::derived_base_url(pool, instance.channel_id)
        .await?
        .unwrap_or_default();
    Ok(UpstreamChannelCtx {
        base_url,
        vendor_config: ctx_vendor_config(instance),
        oauth_meta: Value::Null,
    })
}

fn providers_for(instance: &provider_instances::ProviderInstanceRow) -> Vec<Value> {
    upstream_oauth_registrations()
        .map(|r| r.provider)
        .filter(|p| p.serves_vendor(&instance.driver_name))
        .map(|p| {
            json!({
                "id": p.id(),
                "display_name": p.display_name(),
                "flows": p.flows().iter().map(|f| flow_kind_name(*f)).collect::<Vec<_>>(),
                "sms_password_required": p.sms_password_required(),
            })
        })
        .collect()
}

async fn list_providers(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(uid): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    let instance = instance_by_uid(&app, &uid).await?;
    Ok(Json(json!({ "providers": providers_for(&instance) })))
}

async fn list_providers_user(
    State(app): State<BusinessState>,
    _auth: AuthContext,
    Path(uid): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    let instance = instance_by_uid(&app, &uid).await?;
    if !instance.is_active() {
        return Err(GatewayError::new(
            StatusCode::NOT_FOUND,
            hermes_router_platform::error::ApiError::new(
                "provider instance not found",
                hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
            ),
        ));
    }
    Ok(Json(json!({ "providers": providers_for(&instance) })))
}

fn flow_payload(flow: &UpstreamFlowStart) -> serde_json::Map<String, Value> {
    match flow {
        UpstreamFlowStart::AuthorizationCode { url, .. } => serde_json::Map::from_iter([
            ("kind".into(), json!("authorization_code")),
            ("url".into(), json!(url)),
            // TENNESSINE_V1:授权码落地 = 网关回调暂存 + 前端自动监听拾取
            // (SEABORGIUM D6 意图)。envelope 此前缺 interval ⇒ 自动监听从不
            // 启动,回调落地后仍需人工 complete。2s = 本地流行重读,零上游调用。
            ("interval".into(), json!(2)),
        ]),
        UpstreamFlowStart::DeviceCode {
            verification_url,
            user_code,
            poll_credential,
            expires_in,
            interval,
        } => serde_json::Map::from_iter([
            ("kind".into(), json!("device_code")),
            ("verification_url".into(), json!(verification_url)),
            ("user_code".into(), json!(user_code)),
            ("expires_in".into(), json!(expires_in)),
            ("interval".into(), json!(interval)),
            ("poll_credential".into(), json!(poll_credential)),
        ]),
        UpstreamFlowStart::Qr {
            qr_content,
            poll_credential,
            expires_in,
            interval,
        } => serde_json::Map::from_iter([
            ("kind".into(), json!("qr")),
            ("qr_content".into(), json!(qr_content)),
            ("expires_in".into(), json!(expires_in)),
            ("interval".into(), json!(interval)),
            ("poll_credential".into(), json!(poll_credential)),
        ]),
        UpstreamFlowStart::Sms {
            phone_hint,
            poll_credential,
            expires_in,
            interval,
        } => serde_json::Map::from_iter([
            ("kind".into(), json!("sms")),
            ("phone_hint".into(), json!(phone_hint)),
            ("expires_in".into(), json!(expires_in)),
            ("interval".into(), json!(interval)),
            ("poll_credential".into(), json!(poll_credential)),
        ]),
        UpstreamFlowStart::DirectToken { url, .. } => serde_json::Map::from_iter([
            ("kind".into(), json!("direct_token")),
            ("url".into(), json!(url)),
        ]),
    }
}

fn flow_state_and_ttl(flow: &UpstreamFlowStart) -> (Option<String>, i64) {
    match flow {
        UpstreamFlowStart::AuthorizationCode { state, .. } => {
            (Some(state.clone()), now_epoch() + FLOW_TTL_SECS)
        }
        // 直回令牌流:无 CSRF state(防伪靠 flow_id 绑定);TTL 与授权码流同窗
        // (等待用户人工粘贴,非轮询形态)。
        UpstreamFlowStart::DirectToken { .. } => (None, now_epoch() + FLOW_TTL_SECS),
        UpstreamFlowStart::DeviceCode { expires_in, .. }
        | UpstreamFlowStart::Qr { expires_in, .. }
        | UpstreamFlowStart::Sms { expires_in, .. } => (
            None,
            now_epoch() + (*expires_in).clamp(DEVICE_TTL_MIN, DEVICE_TTL_MAX),
        ),
    }
}

async fn record_flow(
    app: &BusinessState,
    instance: &provider_instances::ProviderInstanceRow,
    provider_id: &str,
    submitter_user_id: &str,
    flow: UpstreamFlowStart,
) -> Result<Json<Value>, GatewayError> {
    let mut payload = flow_payload(&flow);
    payload.insert(
        "start".into(),
        serde_json::to_value(&flow).unwrap_or(Value::Null),
    );
    payload.insert("submitter_user_id".into(), json!(submitter_user_id));
    let (state, ttl) = flow_state_and_ttl(&flow);
    let master = app.master_secret.read().clone();
    let flow_id = upstream_flows::insert(
        &app.pool,
        &master,
        upstream_flows::UpstreamFlowInsert {
            channel_id: instance.channel_id,
            provider_id,
            kind: flow_start_kind(&flow).as_str(),
            state: state.as_deref(),
            payload_json: &Value::Object(payload.clone()),
            expires_at: ttl,
        },
    )
    .await?;
    payload.insert("flow_id".into(), json!(flow_id));
    payload.insert("expires_at".into(), json!(ttl));
    Ok(Json(Value::Object(payload)))
}

fn redirect_uri(
    app: &BusinessState,
    headers: &axum::http::HeaderMap,
    peer: bool,
) -> Option<String> {
    hermes_router_iam::resolve_oauth_base(app.config.public_base_url.as_deref(), headers, peer).map(
        |(base, _)| {
            format!(
                "{}{}",
                base.trim_end_matches('/'),
                UPSTREAM_OAUTH_CALLBACK_PATH
            )
        },
    )
}

#[derive(Debug, Deserialize)]
struct StartBody {
    provider_id: String,
}

async fn start(
    State(app): State<BusinessState>,
    admin: AdminContext,
    headers: axum::http::HeaderMap,
    peer: crate::client_ip::TrustedPeer,
    Path(uid): Path<String>,
    Json(body): Json<StartBody>,
) -> Result<Json<Value>, GatewayError> {
    let instance = instance_by_uid(&app, &uid).await?;
    let provider = resolve_provider(&instance, &body.provider_id).await?;
    require_flow_declared(
        provider,
        &[
            UpstreamFlowKind::AuthorizationCode,
            UpstreamFlowKind::DeviceCode,
            UpstreamFlowKind::DirectToken,
        ],
    )?;
    let flow = provider
        .start(
            &app.http,
            redirect_uri(&app, &headers, peer.0).as_deref(),
            &channel_ctx(&app.pool, &instance).await?,
        )
        .await
        .map_err(|e| GatewayError::bad_gateway(&format!("upstream oauth start failed: {e}")))?;
    record_flow(&app, &instance, provider.id(), &admin.0.user_id, flow).await
}

async fn start_user(
    State(app): State<BusinessState>,
    auth: AuthContext,
    headers: axum::http::HeaderMap,
    peer: crate::client_ip::TrustedPeer,
    Path(uid): Path<String>,
    Json(body): Json<StartBody>,
) -> Result<Json<Value>, GatewayError> {
    let instance = instance_by_uid(&app, &uid).await?;
    if !instance.is_active() {
        return Err(GatewayError::new(
            StatusCode::NOT_FOUND,
            hermes_router_platform::error::ApiError::new(
                "provider instance not found",
                hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
            ),
        ));
    }
    if !provider_instances::channel_accepts_submission(
        &app.pool,
        instance.channel_id,
        &auth.user_id,
    )
    .await?
    {
        return Err(credentials_disabled());
    }
    let provider = resolve_provider(&instance, &body.provider_id).await?;
    require_flow_declared(
        provider,
        &[
            UpstreamFlowKind::AuthorizationCode,
            UpstreamFlowKind::DeviceCode,
            UpstreamFlowKind::DirectToken,
        ],
    )?;
    let flow = provider
        .start(
            &app.http,
            redirect_uri(&app, &headers, peer.0).as_deref(),
            &channel_ctx(&app.pool, &instance).await?,
        )
        .await
        .map_err(|e| GatewayError::bad_gateway(&format!("upstream oauth start failed: {e}")))?;
    record_flow(&app, &instance, provider.id(), &auth.user_id, flow).await
}

#[derive(Debug, Deserialize)]
struct StartSmsBody {
    provider_id: String,
    phone: String,
    /// 业主令 2026-12-11 第二批：声明需要密码的提供方（`sms_password_required`）必填；
    /// 仅经本次流的密封 `poll_credential` 透传给驱动，宿主不日志不落明文库。
    #[serde(default)]
    password: Option<String>,
}

async fn start_qr(
    State(app): State<BusinessState>,
    admin: AdminContext,
    Path(uid): Path<String>,
    Json(body): Json<StartBody>,
) -> Result<Json<Value>, GatewayError> {
    let instance = instance_by_uid(&app, &uid).await?;
    let provider = resolve_provider(&instance, &body.provider_id).await?;
    require_flow_declared(provider, &[UpstreamFlowKind::Qr])?;
    let flow = provider
        .start_qr(&app.http, &channel_ctx(&app.pool, &instance).await?)
        .await
        .map_err(|e| GatewayError::bad_gateway(&format!("upstream qr start failed: {e}")))?;
    record_flow(&app, &instance, provider.id(), &admin.0.user_id, flow).await
}

async fn start_qr_user(
    State(app): State<BusinessState>,
    auth: AuthContext,
    Path(uid): Path<String>,
    Json(body): Json<StartBody>,
) -> Result<Json<Value>, GatewayError> {
    let instance = instance_by_uid(&app, &uid).await?;
    if !instance.is_active() {
        return Err(GatewayError::new(
            StatusCode::NOT_FOUND,
            hermes_router_platform::error::ApiError::new(
                "provider instance not found",
                hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
            ),
        ));
    }
    if !provider_instances::channel_accepts_submission(
        &app.pool,
        instance.channel_id,
        &auth.user_id,
    )
    .await?
    {
        return Err(credentials_disabled());
    }
    let provider = resolve_provider(&instance, &body.provider_id).await?;
    require_flow_declared(provider, &[UpstreamFlowKind::Qr])?;
    let flow = provider
        .start_qr(&app.http, &channel_ctx(&app.pool, &instance).await?)
        .await
        .map_err(|e| GatewayError::bad_gateway(&format!("upstream qr start failed: {e}")))?;
    record_flow(&app, &instance, provider.id(), &auth.user_id, flow).await
}

async fn start_sms(
    State(app): State<BusinessState>,
    admin: AdminContext,
    Path(uid): Path<String>,
    Json(body): Json<StartSmsBody>,
) -> Result<Json<Value>, GatewayError> {
    let phone = body.phone.trim();
    if phone.is_empty() {
        return Err(
            GatewayError::bad_request("phone is required for the sms flow")
                .with_code("upstream_oauth_sms_phone_required"),
        );
    }
    let instance = instance_by_uid(&app, &uid).await?;
    let provider = resolve_provider(&instance, &body.provider_id).await?;
    require_flow_declared(provider, &[UpstreamFlowKind::Sms])?;
    let secret = body
        .password
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if provider.sms_password_required() && secret.is_none() {
        return Err(
            GatewayError::bad_request("password is required for this sms provider")
                .with_code("upstream_oauth_sms_password_required"),
        );
    }
    let flow = provider
        .start_sms_with_secret(
            &app.http,
            phone,
            secret,
            &channel_ctx(&app.pool, &instance).await?,
        )
        .await
        .map_err(|e| GatewayError::bad_gateway(&format!("upstream sms start failed: {e}")))?;
    record_flow(&app, &instance, provider.id(), &admin.0.user_id, flow).await
}

async fn start_sms_user(
    State(app): State<BusinessState>,
    auth: AuthContext,
    Path(uid): Path<String>,
    Json(body): Json<StartSmsBody>,
) -> Result<Json<Value>, GatewayError> {
    let phone = body.phone.trim();
    if phone.is_empty() {
        return Err(
            GatewayError::bad_request("phone is required for the sms flow")
                .with_code("upstream_oauth_sms_phone_required"),
        );
    }
    let instance = instance_by_uid(&app, &uid).await?;
    if !instance.is_active() {
        return Err(GatewayError::new(
            StatusCode::NOT_FOUND,
            hermes_router_platform::error::ApiError::new(
                "provider instance not found",
                hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
            ),
        ));
    }
    if !provider_instances::channel_accepts_submission(
        &app.pool,
        instance.channel_id,
        &auth.user_id,
    )
    .await?
    {
        return Err(credentials_disabled());
    }
    let provider = resolve_provider(&instance, &body.provider_id).await?;
    require_flow_declared(provider, &[UpstreamFlowKind::Sms])?;
    let secret = body
        .password
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if provider.sms_password_required() && secret.is_none() {
        return Err(
            GatewayError::bad_request("password is required for this sms provider")
                .with_code("upstream_oauth_sms_password_required"),
        );
    }
    let flow = provider
        .start_sms_with_secret(
            &app.http,
            phone,
            secret,
            &channel_ctx(&app.pool, &instance).await?,
        )
        .await
        .map_err(|e| GatewayError::bad_gateway(&format!("upstream sms start failed: {e}")))?;
    record_flow(&app, &instance, provider.id(), &auth.user_id, flow).await
}

#[derive(Debug, Deserialize)]
struct CompleteBody {
    flow_id: String,
    #[serde(default)]
    code: Option<String>,
    #[serde(default)]
    poll_credential: Option<Value>,
    #[serde(default)]
    label: Option<String>,
}

async fn exchange_flow(
    app: &BusinessState,
    provider: &'static dyn UpstreamOAuthProvider,
    flow_row: &upstream_flows::UpstreamFlowRow,
    code: Option<&str>,
    poll_credential: Option<&Value>,
) -> Result<Option<UpstreamTokens>, GatewayError> {
    if let Some(t) = flow_row.payload.get("pending_tokens") {
        return serde_json::from_value::<UpstreamTokens>(t.clone())
            .map(Some)
            .map_err(|_| flow_expired_err());
    }
    let flow: UpstreamFlowStart = serde_json::from_value(
        flow_row
            .payload
            .get("start")
            .cloned()
            .unwrap_or(Value::Null),
    )
    .map_err(|_| flow_expired_err())?;
    let outcome = match code {
        Some(code) => {
            provider
                .complete(&app.http, &flow, Some(code), poll_credential)
                .await
        }
        None => match poll_credential {
            Some(pc) => provider.poll(&app.http, &flow, pc).await,
            None => provider.complete(&app.http, &flow, None, None).await,
        },
    }
    .map_err(|e| GatewayError::bad_gateway(&format!("upstream oauth exchange failed: {e}")))?;
    Ok(match outcome {
        UpstreamFlowOutcome::Pending => None,
        UpstreamFlowOutcome::Tokens(t) => Some(t),
    })
}

async fn complete_common(
    app: &BusinessState,
    instance_id: i64,
    submitter_user_id: &str,
    body: CompleteBody,
) -> Result<Response, GatewayError> {
    let instance = instance_by_id(app, instance_id).await?;
    // WO-126 D2-1:铸造完成 = 写侧新提交,吃严判(无 owner 通道)。
    if !provider_instances::channel_accepts_submission(
        &app.pool,
        instance.channel_id,
        submitter_user_id,
    )
    .await?
    {
        return Err(credentials_disabled());
    }
    let master = app.master_secret.read().clone();
    let flow_row = upstream_flows::find_live(&app.pool, &body.flow_id, &master, now_epoch())
        .await?
        .ok_or_else(flow_expired_err)?;
    if flow_row.channel_id != instance.channel_id {
        return Err(flow_expired_err());
    }
    let flow_submitter = flow_row
        .payload
        .get("submitter_user_id")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if flow_submitter != submitter_user_id {
        return Err(flow_expired_err());
    }
    let provider = provider_by_id(&flow_row.provider_id).ok_or_else(provider_unknown)?;
    if !provider.serves_vendor(&instance.driver_name) {
        return Err(provider_mismatch(provider.id(), &instance.driver_name));
    }
    let Some(tokens) = exchange_flow(
        app,
        provider,
        &flow_row,
        body.code.as_deref(),
        body.poll_credential.as_ref(),
    )
    .await?
    else {
        return Ok(pending_response());
    };
    // 单次消费:成功交换即摘流(重复 complete = 404)。
    upstream_flows::consume(&app.pool, &body.flow_id).await?;
    // S06(G7-T3,令⑨):自动备注 = 显式输入 > 铸造身份材料 > 提供方展示名。
    let label =
        resolve_credential_label(body.label.as_deref(), &tokens.meta, provider.display_name());
    let account_key = tokens
        .meta
        .get("email")
        .or_else(|| tokens.meta.get("uid"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let master = app.master_secret.read().clone();
    let now = db::now_epoch();
    let row = provider_credentials::create(
        &app.pool,
        &provider_credentials::ProviderCredentialInsert {
            instance_id,
            channel_id: instance.channel_id,
            submitter_user_id,
            label,
            auth_method: "oauth",
            // UNQUADPENTIUM_V1 令③:OAuth 铸造凭证缺省平台开放(现行为不变)。
            visibility: "public",
            account_key: account_key.as_deref(),
            secret: &tokens.access_token,
            oauth_provider_id: Some(provider.id()),
            refresh_secret: tokens.refresh_token.as_deref(),
            expires_at: tokens.expires_in.map(|s| now_epoch() + s),
            oauth_meta: &tokens.meta.to_string(),
            validated_at: Some(now.epoch()),
            master_secret: &master,
        },
    )
    .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "status": "created",
            "provider_credential": {
                // S06(G7-T3,附录 I F4):出参 = 专业 ID 轨(DUBNIUM D4),
                // 与提交面 credential_view_payload 同律;裸 int 行 id 退役。
                "id": row.credential_uid,
                "instance_id": instance.instance_uid,
                "label": row.label,
                "auth_method": row.auth_method,
                "validated_at": row.validated_at,
            }
        })),
    )
        .into_response())
}

async fn complete(
    State(app): State<BusinessState>,
    admin: AdminContext,
    Path(uid): Path<String>,
    Json(body): Json<CompleteBody>,
) -> Result<Response, GatewayError> {
    let instance = instance_by_uid(&app, &uid).await?;
    complete_common(&app, instance.id, &admin.0.user_id, body).await
}

async fn complete_user(
    State(app): State<BusinessState>,
    auth: AuthContext,
    Path(uid): Path<String>,
    Json(body): Json<CompleteBody>,
) -> Result<Response, GatewayError> {
    let instance = instance_by_uid(&app, &uid).await?;
    complete_common(&app, instance.id, &auth.user_id, body).await
}

async fn refresh_credential_row(
    app: &BusinessState,
    view: &provider_credentials::ProviderCredentialView,
) -> Result<Value, GatewayError> {
    let cc = provider_credentials::channel_credential(&app.pool, view.channel_credential_id)
        .await?
        .ok_or_else(|| {
            GatewayError::new(
                StatusCode::NOT_FOUND,
                hermes_router_platform::error::ApiError::new(
                    "credential not found",
                    hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
                ),
            )
        })?;
    if cc.kind != "oauth" {
        return Err(GatewayError::bad_request("credential is not oauth-minted")
            .with_code("credential_not_oauth"));
    }
    let provider_id = cc.oauth_provider_id.clone().ok_or_else(|| {
        GatewayError::bad_request("credential lacks oauth provider id")
            .with_code("credential_not_oauth")
    })?;
    let provider = provider_by_id(&provider_id).ok_or_else(provider_unknown)?;
    let Some(refresh_cipher) = cc.refresh_token_cipher.as_deref() else {
        return Err(GatewayError::conflict(
            "upstream issued no refresh token; re-authorize this credential",
        )
        .with_code("upstream_oauth_refresh_unsupported"));
    };
    let master = app.master_secret.read().clone();
    let refresh_token =
        hermes_router_platform::crypto::credential_secret::decrypt(&master, cc.id, refresh_cipher)
            .map_err(|_| GatewayError::bad_gateway("credential decryption failed"))?;
    let instance = instance_by_id(app, view.instance_id).await?;
    let ctx = UpstreamChannelCtx {
        // CALIFORNIUM_V1 D7:快照列退役 —— 刷新上下文基址 = 接入点派生
        base_url: provider_instances::derived_base_url(&app.pool, instance.channel_id)
            .await?
            .unwrap_or_default(),
        // COPERNICIUM_V1 S03(G2-T1):门面区域固化随行(与 channel_ctx 同件)
        vendor_config: ctx_vendor_config(&instance),
        oauth_meta: serde_json::from_str(&cc.oauth_meta).unwrap_or_default(),
    };
    let Some(tokens) = provider
        .refresh(&app.http, &refresh_token, &ctx)
        .await
        .map_err(|e| GatewayError::bad_gateway(&format!("upstream oauth refresh: {e}")))?
    else {
        return Err(GatewayError::conflict(
            "upstream rejected the refresh token; re-authorize this credential",
        )
        .with_code("upstream_oauth_refresh_rejected"));
    };
    let access_cipher = hermes_router_platform::crypto::credential_secret::encrypt(
        &master,
        cc.id,
        &tokens.access_token,
    )
    .map_err(|_| GatewayError::bad_gateway("credential encryption failed"))?;
    let refresh_cipher = match tokens.refresh_token.as_deref() {
        Some(secret) => Some(
            hermes_router_platform::crypto::credential_secret::encrypt(&master, cc.id, secret)
                .map_err(|_| GatewayError::bad_gateway("credential encryption failed"))?,
        ),
        None => None,
    };
    let hint = hermes_router_platform::crypto::channel_secret::key_hint(&tokens.access_token);
    channel_credentials::apply_oauth_tokens(
        &app.pool,
        cc.channel_id,
        cc.id,
        &access_cipher,
        &hint,
        refresh_cipher.as_deref(),
        tokens.expires_in.map(|s| now_epoch() + s),
    )
    .await?;
    // S06(G7-T3,附录 I F4):出参 = 专业 ID 轨(同 complete 腿)。
    Ok(json!({ "refreshed": true, "credential_id": view.credential_uid }))
}

async fn refresh_mine(
    State(app): State<BusinessState>,
    auth: AuthContext,
    Path(uid): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    let view = provider_credentials::find_mine_by_uid(&app.pool, &uid, &auth.user_id)
        .await?
        .ok_or_else(|| {
            GatewayError::new(
                StatusCode::NOT_FOUND,
                hermes_router_platform::error::ApiError::new(
                    "credential not found",
                    hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
                ),
            )
        })?;
    Ok(Json(refresh_credential_row(&app, &view).await?))
}

async fn refresh_admin(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(uid): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    let view = provider_credentials::find_admin_by_uid(&app.pool, &uid)
        .await?
        .ok_or_else(|| {
            GatewayError::new(
                StatusCode::NOT_FOUND,
                hermes_router_platform::error::ApiError::new(
                    "credential not found",
                    hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
                ),
            )
        })?;
    Ok(Json(refresh_credential_row(&app, &view).await?))
}

#[derive(Debug, Deserialize)]
struct CallbackQuery {
    #[serde(default)]
    code: Option<String>,
    // 上游授权页 redirect 分支追加的参数名是 `authorization_code`
    // （上游授权封装一手真值:`authorization_code` or `code`)。
    #[serde(default)]
    authorization_code: Option<String>,
    #[serde(default)]
    state: Option<String>,
    #[serde(default)]
    error: Option<String>,
}

/// 免鉴权浏览器回调:权限完全由 state 绑定;令牌以密文暂存行内,
/// 铸成凭据必须由已鉴权 complete 认领。
async fn callback(
    State(app): State<BusinessState>,
    Query(q): Query<CallbackQuery>,
) -> Result<Html<String>, GatewayError> {
    if let Some(err) = q.error.as_deref() {
        return Err(
            GatewayError::bad_request(&format!("upstream oauth reported error: {err}"))
                .with_code("upstream_oauth_denied"),
        );
    }
    let state = q.state.filter(|s| !s.trim().is_empty()).ok_or_else(|| {
        GatewayError::new(
            StatusCode::FORBIDDEN,
            hermes_router_platform::error::ApiError::new(
                "missing state",
                hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
            )
            .with_code("upstream_oauth_state_invalid"),
        )
    })?;
    let master = app.master_secret.read().clone();
    let flow_row = upstream_flows::find_by_state(&app.pool, &state, &master, now_epoch())
        .await?
        .ok_or_else(|| {
            GatewayError::new(
                StatusCode::FORBIDDEN,
                hermes_router_platform::error::ApiError::new(
                    "unknown or expired state",
                    hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
                )
                .with_code("upstream_oauth_state_invalid"),
            )
        })?;
    let code = q
        .authorization_code
        .or(q.code)
        .filter(|c| !c.trim().is_empty())
        .ok_or_else(|| {
            GatewayError::bad_request("missing authorization code")
                .with_code("upstream_oauth_denied")
        })?;
    let provider = provider_by_id(&flow_row.provider_id).ok_or_else(provider_unknown)?;
    let flow: UpstreamFlowStart = serde_json::from_value(
        flow_row
            .payload
            .get("start")
            .cloned()
            .unwrap_or(Value::Null),
    )
    .map_err(|_| flow_expired_err())?;
    match provider
        .complete(&app.http, &flow, Some(&code), None)
        .await
        .map_err(|e| GatewayError::bad_gateway(&format!("upstream oauth exchange: {e}")))?
    {
        UpstreamFlowOutcome::Tokens(t) => {
            upstream_flows::store_pending_tokens(
                &app.pool,
                &flow_row.id,
                &serde_json::to_value(&t).map_err(|_| flow_expired_err())?,
                &master,
            )
            .await?;
            let brand = db::settings::brand_name(&app.pool)
                .await
                .unwrap_or_default();
            Ok(Html(format!(
                "<!doctype html><meta charset=utf-8><title>{brand}</title>\
                 <p>Authorization received. Return to the console to finish."
            )))
        }
        UpstreamFlowOutcome::Pending => Err(GatewayError::new(
            StatusCode::FORBIDDEN,
            hermes_router_platform::error::ApiError::new(
                "code not accepted",
                hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
            )
            .with_code("upstream_oauth_state_invalid"),
        )),
    }
}

const RENEW_HORIZON_SECS: i64 = 300;

/// 周期性 OAuth 续期(装配层 60s 维护闸调用)。失败只告警不改 `is_active`。
pub async fn sweep_expiring_oauth(app: &BusinessState) {
    let rows =
        match channel_credentials::list_expiring_oauth(&app.pool, now_epoch() + RENEW_HORIZON_SECS)
            .await
        {
            Ok(rows) => rows,
            Err(e) => {
                tracing::error!(error = %e, "upstream oauth renew query failed");
                return;
            }
        };
    for row in rows {
        let view = match provider_credentials::find_by_channel_credential(&app.pool, row.id).await {
            Ok(Some(view)) => view,
            Ok(None) => continue,
            Err(e) => {
                tracing::error!(error = %e, credential = row.id, "upstream oauth renew lookup failed");
                continue;
            }
        };
        match refresh_credential_row(app, &view).await {
            Ok(_) => tracing::info!(credential = row.id, "upstream oauth credential renewed"),
            Err(e) => tracing::warn!(
                credential = row.id,
                error = ?e,
                "upstream oauth renew failed; credential stays out of rotation until re-authorized"
            ),
        }
    }
}

pub fn admin_routes() -> Router<BusinessState> {
    Router::new()
        .route(
            "/admin/provider-instances/{id}/oauth-providers",
            get(list_providers),
        )
        .route("/admin/provider-instances/{id}/oauth/start", post(start))
        .route(
            "/admin/provider-instances/{id}/oauth/start-qr",
            post(start_qr),
        )
        .route(
            "/admin/provider-instances/{id}/oauth/start-sms",
            post(start_sms),
        )
        .route(
            "/admin/provider-instances/{id}/oauth/complete",
            post(complete),
        )
        .route(
            "/admin/provider-credentials/{id}/oauth/refresh",
            post(refresh_admin),
        )
}

pub fn user_routes() -> Router<BusinessState> {
    Router::new()
        .route(
            "/provider-instances/{id}/oauth-providers",
            get(list_providers_user),
        )
        .route("/provider-instances/{id}/oauth/start", post(start_user))
        .route(
            "/provider-instances/{id}/oauth/start-qr",
            post(start_qr_user),
        )
        .route(
            "/provider-instances/{id}/oauth/start-sms",
            post(start_sms_user),
        )
        .route(
            "/provider-instances/{id}/oauth/complete",
            post(complete_user),
        )
        .route(
            "/provider-credentials/{id}/oauth/refresh",
            post(refresh_mine),
        )
}

pub fn public_routes() -> Router<BusinessState> {
    Router::new()
        .route(UPSTREAM_OAUTH_CALLBACK_PATH, get(callback))
        .route(UPSTREAM_OAUTH_CALLBACK_ALIAS_PATH, get(callback))
}
