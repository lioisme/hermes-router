//! 用户实例凭证面(RADON_V1 D7/D8;第八十五次业主令④⑤)。
//!
//! **归属 = `provider_credentials.submitter_user_id`**:跨属主一律 404(不泄露
//! 存在性),reveal 仅本人/管理员且 `no-store` + 审计。**UNQUADUNIUM_V1 令⑭**:
//! 凭据一律归属真实用户(管理员代提交也记在管理员名下),不存在「平台所有」形态。
//!
//! 提交校验 = `driver.validate`(默认 `list_models`);失败 422
//! `credential_validation_failed` 且不落行。`Idempotency-Key` 与业务写同事务
//! (预留 + 完成同提交),重复返回同一 `provider_credential_id`。

use axum::extract::{Path, Query, State};
use axum::http::{header::CACHE_CONTROL, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::auth::{AdminContext, AuthContext};
use crate::db::{self, provider_credentials, provider_instances};
use crate::BusinessState;
use hermes_router_platform::error::GatewayError;

pub fn user_routes() -> Router<BusinessState> {
    Router::new()
        .route(
            "/provider-instances/{id}/credentials",
            get(list_my_credentials).post(submit_credential),
        )
        .route("/provider-credentials", get(list_all_my_credentials))
        // 静态段先于 `{id}`(matchit 静态优先;此处显式排序保持可读)
        .route("/provider-credentials/metrics", get(my_metrics))
        .route("/provider-credentials/batch", post(batch_my_credentials))
        .route(
            "/provider-credentials/{id}",
            get(get_my_credential)
                .patch(update_my_credential)
                .delete(delete_my_credential),
        )
        .route(
            "/provider-credentials/{id}/validate",
            post(validate_my_credential),
        )
        .route(
            "/provider-credentials/{id}/reveal",
            post(reveal_my_credential),
        )
        .route(
            "/provider-credentials/{id}/metrics",
            get(credential_metrics),
        )
        // THORIUM D9(令⑪):用户面逐凭证余额(本人 only;跨属主 404;
        // 能力未声明 409 balance_unsupported —— 诚实纪律 V192 与管理端同源)。
        .route(
            "/provider-credentials/{id}/balance",
            get(my_credential_balance),
        )
        // UNQUADNILIUM_V1 令②:用户面领取额度(本人 only;能力未声明 409
        // claim_unsupported;机器特征按凭证 uid 确定性派生,同机仅可领一次)。
        .route(
            "/provider-credentials/{id}/claim",
            post(my_credential_claim),
        )
        // UNQUADNILIUM_V1 令④追补:领取人机验证风控配置(前端据此弹/不弹
        // 阿里云滑块窗口)。
        .route(
            "/provider-credentials/{id}/claim/captcha-config",
            get(my_credential_claim_captcha_config),
        )
}

pub fn admin_routes() -> Router<BusinessState> {
    Router::new()
        .route(
            "/admin/provider-instances/{id}/credentials",
            // CALIFORNIUM_V1 D2(CF-06):GET = 实例凭证清单;POST = 管理员代提交
            // (归属 = 操作管理员;UNQUADUNIUM_V1 令⑭ 去平台所有权形态)
            get(list_instance_credentials).post(admin_create_platform_credential),
        )
        .route("/admin/provider-credentials", get(list_all_credentials))
        // WO-118 令④:管理端凭证批量启停/删除(契约镜像用户端 batch;无属主谓词)
        .route(
            "/admin/provider-credentials/batch",
            post(admin_batch_credentials),
        )
        .route(
            "/admin/provider-credentials/{id}",
            patch(admin_update_credential).delete(admin_delete_credential),
        )
        .route(
            "/admin/provider-credentials/{id}/reveal",
            post(admin_reveal_credential),
        )
        // CALIFORNIUM_V1 D2(CF-06):admin validate + 逐凭证指标
        .route(
            "/admin/provider-credentials/{id}/validate",
            post(admin_validate_credential),
        )
        // TELLURIUM_V1:人工解除冷却/熔断(不代校验;启用仍走 PATCH is_active=true)。
        .route(
            "/admin/provider-credentials/{id}/health/reset",
            post(admin_reset_credential_health),
        )
        .route(
            "/admin/provider-credentials/{id}/metrics",
            get(admin_credential_metrics),
        )
        // UNQUADNILIUM_V1 令②:管理面领取额度(无归属限制;不要求实例在役,
        // 与 admin validate 同动线)。
        .route(
            "/admin/provider-credentials/{id}/claim",
            post(admin_credential_claim),
        )
        // UNQUADNILIUM_V1 令④追补:管理面领取人机验证风控配置(平台引导凭证
        // 在用户面不可见 ⇒ 控制台走本面)。
        .route(
            "/admin/provider-credentials/{id}/claim/captcha-config",
            get(admin_credential_claim_captcha_config),
        )
}

/// DUBNIUM_V1 D4:实例行 id → 专业 ID(出参引用位;单查,凭证 DTO 仅两处出点)。
async fn instance_uid_of(app: &BusinessState, instance_id: i64) -> String {
    crate::db::provider_instances::uid_of(&app.pool, instance_id)
        .await
        .unwrap_or_default()
}

/// DUBNIUM_V1 D4:凭证出参 id 语义位 = 专业 ID(列表/详情共享成型)。
/// `id` → `crd_` uid、`instance_id` → `pi_` uid(载体均由 join 投影,零 N+1);
/// 载体字段剥出,内部行 id 不出参。
fn credential_view_payload(
    app: &BusinessState,
    v: &provider_credentials::ProviderCredentialView,
    configs: &std::collections::HashMap<i64, Value>,
    health: &std::collections::HashMap<i64, crate::db::provider_credential_health::HealthSnapshot>,
) -> Value {
    let mut m = serde_json::to_value(v).expect("ProviderCredentialView 可序列化");
    let _ = (app, configs, health);
    if let Some(obj) = m.as_object_mut() {
        obj.insert("id".into(), json!(v.credential_uid));
        obj.insert("instance_id".into(), json!(v.instance_uid));
        obj.remove("credential_uid");
        obj.remove("instance_uid");
    }
    m
}

async fn credential_health_map(
    app: &BusinessState,
    rows: &[provider_credentials::ProviderCredentialView],
) -> Result<
    std::collections::HashMap<i64, crate::db::provider_credential_health::HealthSnapshot>,
    GatewayError,
> {
    use crate::db::provider_credential_health::HealthSnapshot;
    let ids: std::collections::HashSet<i64> =
        rows.iter().map(|row| row.channel_credential_id).collect();
    let mut out: std::collections::HashMap<i64, HealthSnapshot> = std::collections::HashMap::new();
    let now = db::now_epoch().epoch();
    for leg in app.invoker.leg_health_snapshot() {
        let Some(cid) = leg.credential_id else {
            continue;
        };
        if !ids.contains(&cid) {
            continue;
        }
        let (state, reason) = match leg.state.as_str() {
            "open" => ("open", "cooldown"),
            "half_open" => ("cooling", "half_open"),
            _ => continue,
        };
        let replace = out.get(&cid).is_none_or(|current| {
            (state == "open" && current.state != "open")
                || (state == current.state && leg.streak as i64 > current.failure_streak)
        });
        if replace {
            out.insert(
                cid,
                HealthSnapshot {
                    state: state.to_string(),
                    reason: reason.to_string(),
                    cooldown_until: (state == "open").then_some(leg.until_epoch),
                    failure_streak: i64::from(leg.streak),
                    cooldown_count: 0,
                    open_count: 0,
                    last_success_at: None,
                    last_failure_at: None,
                    updated_at: now,
                },
            );
        }
    }
    Ok(out)
}

async fn credential_capacity_configs(
    app: &BusinessState,
    rows: &[provider_credentials::ProviderCredentialView],
) -> Result<std::collections::HashMap<i64, Value>, GatewayError> {
    if rows.is_empty() {
        return Ok(std::collections::HashMap::new());
    }
    let ids: Vec<i64> = rows.iter().map(|row| row.instance_id).collect();
    provider_instances::configs_for_instances(&app.pool, &ids)
        .await
        .map_err(Into::into)
}

fn credential_not_found() -> GatewayError {
    GatewayError::new(
        StatusCode::NOT_FOUND,
        hermes_router_platform::error::ApiError::new(
            "credential not found",
            hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
        )
        .with_code("credential_not_found"),
    )
}

pub(super) fn instance_not_found() -> GatewayError {
    GatewayError::new(
        StatusCode::NOT_FOUND,
        hermes_router_platform::error::ApiError::new(
            "provider instance not found",
            hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
        )
        .with_code("provider_instance_not_found"),
    )
}

fn validation_failed(detail: impl std::fmt::Display) -> GatewayError {
    GatewayError::new(
        StatusCode::UNPROCESSABLE_ENTITY,
        hermes_router_platform::error::ApiError::new(
            format!("credential validation failed: {detail}"),
            hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
        )
        .with_code("credential_validation_failed"),
    )
}

async fn active_instance(
    app: &BusinessState,
    id: i64,
) -> Result<provider_instances::ProviderInstanceRow, GatewayError> {
    provider_instances::find_by_id(&app.pool, id)
        .await?
        .filter(|row| row.is_active())
        .ok_or_else(instance_not_found)
}

/// 实例不向当前调用者开放。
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

/// 按实例驱动构造可校验凭据(单点;提交与复验同源)。
async fn build_channel_credential(
    app: &BusinessState,
    instance: &provider_instances::ProviderInstanceRow,
    secret: &str,
    oauth_meta: &str,
) -> Result<hermes_core_drivers::ChannelCredential, GatewayError> {
    let manifest = app.registry.manifest_of(&instance.driver_name);
    // PROTACTINIUM_V1 D1(令①):与调用期同一条合成律 —— 凭证 oauth_meta 中
    // 声明的凭证字段提升到 vendor_config 根(凭证值优先于遗留 config 同名值)。
    let mut vendor_config = instance.config_json();
    if let (Some(obj), Ok(meta)) = (
        vendor_config.as_object_mut(),
        serde_json::from_str::<serde_json::Value>(oauth_meta.trim()),
    ) {
        if meta.is_object() {
            if let Some(m) = &manifest {
                for key in m.credential_field_keys() {
                    if let Some(v) = meta.get(key) {
                        obj.insert(key.to_string(), v.clone());
                    }
                }
            }
        }
    }
    let base_url = crate::db::provider_instances::derived_base_url(&app.pool, instance.channel_id)
        .await?
        .unwrap_or_default();
    // issue #15 根因：校验链必须与调用链共用实例 UA 解析，不能写死空串。
    let user_agent = manifest.map_or_else(String::new, |m| {
        let strategy = hermes_core_drivers::UaStrategy::parse(&instance.user_agent_strategy)
            .unwrap_or_else(|| m.default_ua_strategy());
        m.resolve_instance_user_agent(strategy, &instance.user_agent, "")
    });
    let mut cred = hermes_core_drivers::ChannelCredential {
        proxy_url: None,
        // CALIFORNIUM_V1 D7:快照列退役 —— 验证基址 = 首个启用接入点派生
        base_url,
        api_key: secret.to_string(),
        user_agent,
        vendor_config,
        signing: None,
        envelope: None,
        response_envelope: None,
    };
    // URL 模板占位按合成结果解析(种入期配置缺值 ⇒ 占位保留到此刻)
    if cred.base_url.contains('{') {
        cred.base_url =
            hermes_core_drivers::resolve_url_template(&cred.base_url, &cred.vendor_config);
    }
    if let Some(m) = &manifest {
        m.prepare_credential(&mut cred);
    }
    Ok(cred)
}

fn credential_driver(
    app: &BusinessState,
    instance: &provider_instances::ProviderInstanceRow,
) -> Result<std::sync::Arc<dyn hermes_core_drivers::Driver>, GatewayError> {
    app.registry
        .driver_for_instance(&instance.driver_name, instance.tls_verify())
        .ok_or_else(|| {
            GatewayError::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                hermes_router_platform::error::ApiError::new(
                    format!("driver '{}' is not registered", instance.driver_name),
                    hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
                )
                .with_code("instance_driver_unknown"),
            )
        })
}

pub(crate) async fn validate_secret(
    app: &BusinessState,
    instance: &provider_instances::ProviderInstanceRow,
    secret: &str,
    fields_json: &str,
) -> Result<(), GatewayError> {
    let driver = credential_driver(app, instance)?;
    let cred = build_channel_credential(app, instance, secret, fields_json).await?;
    driver
        .validate(&cred, &hermes_core_drivers::OutboundPolicy::default())
        .await
        .map_err(validation_failed)
}

/// 平台渠道凭据创建/轮换的真实校验:渠道必须已有 provider instance(驱动/接入点);
/// 否则无法校验,明确拒绝而不是静默入库。
pub(crate) async fn validate_channel_secret(
    app: &BusinessState,
    channel_id: i64,
    secret: &str,
) -> Result<(), GatewayError> {
    let Some(instance) = provider_instances::find_by_channel(&app.pool, channel_id).await? else {
        return Err(GatewayError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            hermes_router_platform::error::ApiError::new(
                "channel has no provider instance; configure one before adding credentials",
                hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
            )
            .with_code("credential_validation_failed"),
        ));
    };
    validate_secret(app, &instance, secret, "{}").await
}

/// 既有渠道凭据的启用/轮换前校验(解密后走同一 `driver.validate`)。
pub(crate) async fn validate_channel_credential(
    app: &BusinessState,
    channel_id: i64,
    credential_id: i64,
) -> Result<(), GatewayError> {
    let cc = crate::db::channel_credentials::find_by_id(&app.pool, channel_id, credential_id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    let master = app.master_secret.read().clone();
    let secret =
        hermes_router_platform::crypto::credential_secret::decrypt(&master, cc.id, &cc.key_cipher)
            .map_err(|_| GatewayError::bad_gateway("credential decryption failed"))?;
    validate_channel_secret(app, channel_id, &secret).await
}

/// 单条凭证真实校验(提交/启用/重新校验共用):解密 → 驱动 validate。
async fn validate_credential_material(
    app: &BusinessState,
    instance_id: i64,
    channel_credential_id: i64,
) -> Result<(), GatewayError> {
    let instance = provider_instances::find_by_id(&app.pool, instance_id)
        .await?
        .ok_or_else(instance_not_found)?;
    let cc = provider_credentials::channel_credential(&app.pool, channel_credential_id)
        .await?
        .ok_or_else(credential_not_found)?;
    let master = app.master_secret.read().clone();
    let secret =
        hermes_router_platform::crypto::credential_secret::decrypt(&master, cc.id, &cc.key_cipher)
            .map_err(|_| GatewayError::bad_gateway("credential decryption failed"))?;
    validate_secret(app, &instance, &secret, &cc.oauth_meta).await?;
    // A successful material validation is a validation pass. When the row
    // already exists (enable / batch enable / manual validate), record it.
    provider_credentials::mark_validated_by_channel(&app.pool, cc.id).await?;
    Ok(())
}

#[derive(Debug, Serialize, Deserialize)]
struct SubmitCredentialRequest {
    #[serde(default)]
    label: Option<String>,
    /// 主密钥材料(API Key / Token / 账号密码 JSON)。别名 `secret` 兼容旧客户端。
    #[serde(default, alias = "secret")]
    api_key: Option<String>,
    #[serde(default)]
    account_key: Option<String>,
    #[serde(default)]
    auth_method: Option<String>,
    /// UNQUADPENTIUM_V1 令③:可见性('private' = 仅权利人可被撮合 / 'public' =
    /// 平台开放供他人调用;缺省 'public' = 现行为)。
    #[serde(default)]
    visibility: Option<String>,
    /// PROTACTINIUM_V1 D1(令①):凭证字段(驱动 `credential_schema` 声明的
    /// 身份材料,如 provider-specific `account_id`)—— 与主密钥同随凭证行走,按用户
    /// 隔离;校验 = 声明闭集 + 必填 + 类型,答案并入凭据行 `oauth_meta`。
    #[serde(default)]
    fields: Option<serde_json::Value>,
}

/// PROTACTINIUM_V1 D1(令①):凭证字段声明校验(三面分治的写路径闸)。
///
/// 判据与 `validate_config` 同族:未知键 400 `credential_field_unknown`、必填缺
/// 400 `credential_field_required`、类型不符 400 `credential_field_invalid`;
/// 驱动声明为空集时禁止携带任何字段(配置/凭证边界 = 声明即全部)。
/// 答案 = 仅声明的键(声明序无关,落 `oauth_meta` 结构化位)。
fn validate_credential_fields(
    manifest: &hermes_core_drivers::DriverManifest,
    fields: Option<&serde_json::Value>,
) -> Result<String, GatewayError> {
    let empty = serde_json::json!({});
    let fields = fields.unwrap_or(&empty);
    let Some(obj) = fields.as_object() else {
        return Err(GatewayError::bad_request("fields must be a JSON object")
            .with_code("credential_field_invalid"));
    };
    let declared = &manifest.credential_schema;
    for key in obj.keys() {
        if !declared.iter().any(|f| f.key == key) {
            return Err(GatewayError::bad_request(&format!(
                "credential field '{key}' is not declared by driver '{}'",
                manifest.name
            ))
            .with_code("credential_field_unknown"));
        }
    }
    for spec in declared.iter() {
        let value = obj.get(spec.key);
        match value {
            None | Some(serde_json::Value::Null) => {
                if spec.required {
                    return Err(GatewayError::bad_request(&format!(
                        "credential field '{}' is required",
                        spec.key
                    ))
                    .with_code("credential_field_required"));
                }
            }
            Some(v) => {
                let ok = match spec.kind {
                    hermes_core_drivers::FieldKind::Text => {
                        v.as_str().is_some_and(|s| !s.trim().is_empty())
                    }
                    // TG06/D8(F5):oauth_meta = 明文 JSON 结构化位 —— 密码类材料
                    // 唯一去处 = 单密文槽(key_cipher);fail-closed 拒绝(当前零
                    // 驱动声明该类型,结构缺口在声明面闭合;DRIVER_CONTRACT 同批注记)
                    hermes_core_drivers::FieldKind::Password => {
                        return Err(GatewayError::bad_request(&format!(
                            "credential field '{}' is password-kind; secret material must \
                             go through the single cipher slot, never oauth_meta",
                            spec.key
                        ))
                        .with_code("credential_field_invalid"));
                    }
                    hermes_core_drivers::FieldKind::Number => v.is_number(),
                    hermes_core_drivers::FieldKind::Switch => v.is_boolean(),
                    hermes_core_drivers::FieldKind::Select => v
                        .as_str()
                        .is_some_and(|s| spec.options.iter().any(|(val, _)| *val == s)),
                    hermes_core_drivers::FieldKind::MultiSelect => {
                        v.as_array().is_some_and(|items| {
                            !items.is_empty()
                                && items.iter().all(|i| {
                                    i.as_str().is_some_and(|s| {
                                        spec.options.iter().any(|(val, _)| *val == s)
                                    })
                                })
                        })
                    }
                };
                if !ok {
                    return Err(GatewayError::bad_request(&format!(
                        "credential field '{}' has an invalid value",
                        spec.key
                    ))
                    .with_code("credential_field_invalid"));
                }
            }
        }
    }
    // 答案收敛 = 仅声明的键(零原样透传)
    let out: serde_json::Map<String, serde_json::Value> = declared
        .iter()
        .filter_map(|f| obj.get(f.key).map(|v| (f.key.to_string(), v.clone())))
        .collect();
    Ok(serde_json::Value::Object(out).to_string())
}

async fn list_my_credentials(
    State(app): State<BusinessState>,
    auth: AuthContext,
    Path(instance_uid): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    let instance = provider_instances::find_by_uid(&app.pool, &instance_uid)
        .await?
        .filter(|r| r.is_active())
        .ok_or_else(credential_not_found)?;
    let instance_id = instance.id;
    active_instance(&app, instance_id).await?;
    let rows =
        provider_credentials::list_mine_for_instance(&app.pool, instance_id, &auth.user_id).await?;
    let configs = credential_capacity_configs(&app, &rows).await?;
    let health = credential_health_map(&app, &rows).await?;
    Ok(Json(json!({
        "provider_credentials": rows.iter().map(|row| credential_view_payload(&app, row, &configs, &health)).collect::<Vec<_>>(),
        "total": rows.len(),
    })))
}

async fn submit_credential(
    State(app): State<BusinessState>,
    auth: AuthContext,
    Path(instance_uid): Path<String>,
    headers: HeaderMap,
    Json(body): Json<SubmitCredentialRequest>,
) -> Result<Response, GatewayError> {
    let inst_row = provider_instances::find_by_uid(&app.pool, &instance_uid)
        .await?
        .filter(|r| r.is_active())
        .ok_or_else(credential_not_found)?;
    let instance_id = inst_row.id;
    let instance = active_instance(&app, instance_id).await?;
    if !provider_instances::channel_accepts_submission(
        &app.pool,
        instance.channel_id,
        &auth.user_id,
    )
    .await?
    {
        return Err(credentials_disabled());
    }
    let manifest = app
        .registry
        .manifest_of(&instance.driver_name)
        .ok_or_else(|| {
            GatewayError::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                hermes_router_platform::error::ApiError::new(
                    format!("driver '{}' is not registered", instance.driver_name),
                    hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
                )
                .with_code("instance_driver_unknown"),
            )
        })?;
    if !manifest.accepts_paste_credentials() {
        return Err(GatewayError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            hermes_router_platform::error::ApiError::new(
                "this instance only accepts credentials minted by an upstream authorization flow",
                hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
            )
            .with_code("credential_auth_method_unsupported"),
        ));
    }
    let secret = body
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            GatewayError::bad_request("api_key is required").with_code("credential_secret_required")
        })?;
    if secret.chars().count() > 8192 {
        return Err(GatewayError::bad_request("api_key is too long")
            .with_code("credential_secret_required"));
    }
    // S06(G7-T3,令⑨):自动备注 = 显式输入 > 账密材料(account_key)> 腿缺省。
    let label = body
        .label
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            body.account_key
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
        .unwrap_or("credential");
    if label.chars().count() > 128 {
        return Err(GatewayError::bad_request("label is too long (<=128 chars)")
            .with_code("credential_field_invalid"));
    }
    let auth_method = body
        .auth_method
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("api_key");
    let allowed: Vec<&str> = manifest
        .credential_acquisition
        .iter()
        .filter(|a| a.is_paste())
        .map(|a| a.kind())
        .collect();
    if !allowed.contains(&auth_method) {
        return Err(GatewayError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            hermes_router_platform::error::ApiError::new(
                format!(
                    "auth_method '{auth_method}' is not supported by driver '{}'",
                    instance.driver_name
                ),
                hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
            )
            .with_code("credential_auth_method_unsupported"),
        ));
    }
    // PROTACTINIUM_V1 D1(令①):凭证字段按驱动声明校验(声明闭集 + 必填 + 类型;
    // 先于 validate_secret —— 验证链需要合成后的字段解析 URL 模板)
    let fields_json = validate_credential_fields(manifest, body.fields.as_ref())?;
    // 外部 IO 在写事务之前完成(写事务内只做 DB 动作 —— database is locked 纪律)。
    validate_secret(&app, &instance, secret, &fields_json).await?;

    let guard = hermes_router_commerce::idempotency::IdempotencyKey::from_parts(
        headers.get("idempotency-key").and_then(|v| v.to_str().ok()),
        "POST",
        &format!("/provider-instances/{instance_id}/credentials"),
        &serde_json::to_string(&body).unwrap_or_default(),
    )
    .map_err(|code| GatewayError::bad_request("invalid Idempotency-Key").with_code(code))?;
    let master = app.master_secret.read().clone();
    let now = db::now_epoch();
    let mut tx = app.pool.begin_with("BEGIN IMMEDIATE").await?;
    let mut idem_key = None;
    if let Some(key) = guard {
        match hermes_router_commerce::idempotency::begin(
            &mut tx,
            &auth.user_id,
            hermes_router_commerce::idempotency::SCOPE_CREDENTIAL_SUBMIT,
            key.key(),
            key.request_fingerprint(),
            now,
        )
        .await?
        {
            hermes_router_commerce::idempotency::BeginOutcome::Replay { status, body } => {
                tx.rollback().await?;
                return Ok((
                    // OGANESSON_V1 T3.4:回放不是创建事件 —— 非法状态回落 200。
                    StatusCode::from_u16(status).unwrap_or(StatusCode::OK),
                    Json(body),
                )
                    .into_response());
            }
            hermes_router_commerce::idempotency::BeginOutcome::Conflict => {
                tx.rollback().await?;
                return Err(GatewayError::conflict(
                    "this Idempotency-Key was already used with a different request",
                )
                .with_code("idempotency_key_conflict"));
            }
            hermes_router_commerce::idempotency::BeginOutcome::Fresh => {
                idem_key = Some(key);
            }
        }
    }
    let row = provider_credentials::create_tx(
        &mut tx,
        &provider_credentials::ProviderCredentialInsert {
            instance_id,
            channel_id: instance.channel_id,
            submitter_user_id: &auth.user_id,
            label,
            auth_method,
            visibility: validate_visibility(body.visibility.as_deref())?.unwrap_or("public"),
            account_key: body.account_key.as_deref(),
            secret,
            oauth_provider_id: None,
            refresh_secret: None,
            expires_at: None,
            // PROTACTINIUM_V1 D1(令①):凭证字段(声明闭集答案)随行落 oauth_meta
            oauth_meta: &fields_json,
            validated_at: Some(now.epoch()),
            master_secret: &master,
        },
    )
    .await?;
    let payload = json!({
        "provider_credential": {
            // DUBNIUM_V1 D4(令④):`id` 值 = 专业 ID(`crd_<uuidv7>`)。
            "id": row.credential_uid,
            // DUBNIUM_V1 D4:实例引用同轨换专业 ID；复用事务前已读取的实例，不再占第二连接。
            "instance_id": instance.instance_uid,
            "label": row.label,
            "auth_method": row.auth_method,
            "account_key": row.account_key,
            "is_active": row.is_active != 0,
            "validated_at": row.validated_at,
        }
    });
    if let Some(key) = &idem_key {
        hermes_router_commerce::idempotency::complete(
            &mut tx,
            &auth.user_id,
            hermes_router_commerce::idempotency::SCOPE_CREDENTIAL_SUBMIT,
            key.key(),
            201,
            &payload,
        )
        .await?;
    }
    tx.commit().await?;
    row.changed(&app.pool);
    Ok((StatusCode::CREATED, Json(payload)).into_response())
}

async fn get_my_credential(
    State(app): State<BusinessState>,
    auth: AuthContext,
    Path(uid): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    let view = provider_credentials::find_mine_by_uid(&app.pool, &uid, &auth.user_id)
        .await?
        .ok_or_else(credential_not_found)?;
    let configs = credential_capacity_configs(&app, std::slice::from_ref(&view)).await?;
    let health = credential_health_map(&app, std::slice::from_ref(&view)).await?;
    Ok(Json(
        json!({ "provider_credential": credential_view_payload(&app, &view, &configs, &health) }),
    ))
}

#[derive(Debug, Deserialize)]
struct UpdateCredentialRequest {
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    is_active: Option<bool>,
    /// UNQUADPENTIUM_V1 令③:可见性('private'/'public';None = 保留现值)。
    #[serde(default)]
    visibility: Option<String>,
}

/// UNQUADPENTIUM_V1 令③:可见性闭集校验(None = 不改;写路径统一 400 灭非法值)。
fn validate_visibility(v: Option<&str>) -> Result<Option<&str>, GatewayError> {
    match v {
        None => Ok(None),
        Some(s) if s == "private" || s == "public" => Ok(Some(s)),
        Some(_) => Err(
            GatewayError::bad_request("visibility must be 'private' or 'public'")
                .with_code("credential_field_invalid"),
        ),
    }
}

async fn update_my_credential(
    State(app): State<BusinessState>,
    auth: AuthContext,
    Path(uid): Path<String>,
    Json(body): Json<UpdateCredentialRequest>,
) -> Result<Json<Value>, GatewayError> {
    let label = body.label.as_deref().map(str::trim);
    if label.is_some_and(|l| l.chars().count() > 128) {
        return Err(GatewayError::bad_request("label is too long (<=128 chars)")
            .with_code("credential_field_invalid"));
    }
    let visibility = validate_visibility(body.visibility.as_deref())?;
    // 启用先校验(业主令③):失效 Key 不得被重新打开;校验成功同时清健康计数。
    if body.is_active == Some(true) {
        let view = provider_credentials::find_mine_by_uid(&app.pool, &uid, &auth.user_id)
            .await?
            .ok_or_else(credential_not_found)?;
        validate_credential_material(&app, view.instance_id, view.channel_credential_id).await?;
        crate::db::provider_credential_health::reset(
            &app.pool,
            view.channel_credential_id,
            db::now_epoch().epoch(),
        )
        .await?;
    }
    let row = provider_credentials::update_mine_by_uid(
        &app.pool,
        &uid,
        &auth.user_id,
        label,
        body.is_active,
        visibility,
    )
    .await?
    .ok_or_else(credential_not_found)?;
    if body.is_active == Some(false) {
        crate::db::provider_credential_health::retire(
            &app.pool,
            row.channel_credential_id,
            db::now_epoch().epoch(),
            "manual",
        )
        .await?;
    }
    Ok(Json(json!({
        "provider_credential": {
            "id": row.credential_uid,
            "label": row.label,
            "is_active": row.is_active != 0,
            "visibility": row.visibility,
            "updated_at": row.updated_at,
        }
    })))
}

/// `POST /v1/provider-credentials/batch`(FERMIUM_V1 D6 业主令⑦):
/// 用户凭证批量启停/删除 —— set-based 单事务(`IN` 一次成型,消 N 次独立写锁
/// 窗口);所有权谓词随语句(跨属主/平台引导行零触碰,`skipped_not_owned`
/// 只报计数不报存在性);契约镜像 `/admin/instance-models/batch`(闭集 action
/// + 去重 ≤ 500)。
#[derive(Debug, Deserialize)]
struct BatchMyCredentialsRequest {
    /// `enable` | `disable` | `delete`(闭集)
    action: String,
    /// 目标 id 集(专业 ID `crd_<uuidv7>`;非空;去重后 ≤ 500)
    ids: Vec<String>,
}

async fn batch_my_credentials(
    State(app): State<BusinessState>,
    auth: AuthContext,
    Json(body): Json<BatchMyCredentialsRequest>,
) -> Result<Json<Value>, GatewayError> {
    const BATCH_LIMIT: usize = 500;
    // DUBNIUM_V1 D4:uid 集 → 行 id 集(单查 set-based;未命中 uid 静默剔除,
    // 计数口径与旧「跨属主不计」一致)。
    let mut ids: Vec<i64> = provider_credentials::ids_for_uids(&app.pool, &body.ids).await?;
    ids.sort_unstable();
    ids.dedup();
    if ids.is_empty() {
        return Err(GatewayError::bad_request("ids must not be empty")
            .with_code("invalid_credential_batch"));
    }
    if ids.len() > BATCH_LIMIT {
        return Err(
            GatewayError::bad_request(&format!("ids exceeds batch limit ({BATCH_LIMIT})"))
                .with_code("invalid_credential_batch"),
        );
    }
    match body.action.as_str() {
        "enable" => {
            // 启用必须真实校验:逐条 validate,失败的保持停用并计数。
            let health_now = db::now_epoch().epoch();
            let mut valid: Vec<i64> = Vec::with_capacity(ids.len());
            let mut skipped = 0usize;
            let mut validation_failed = 0usize;
            for id in &ids {
                if provider_credentials::find_mine(&app.pool, *id, &auth.user_id)
                    .await?
                    .is_none()
                {
                    skipped += 1;
                    continue;
                }
                let Some((instance_id, channel_credential_id, _)) =
                    provider_credentials::resolve_owner(&app.pool, *id).await?
                else {
                    skipped += 1;
                    continue;
                };
                match validate_credential_material(&app, instance_id, channel_credential_id).await {
                    Ok(()) => {
                        crate::db::provider_credential_health::reset(
                            &app.pool,
                            channel_credential_id,
                            health_now,
                        )
                        .await?;
                        valid.push(*id);
                    }
                    Err(error) => {
                        tracing::info!(credential_id = id, error = ?error, "batch enable validation failed");
                        validation_failed += 1;
                    }
                }
            }
            let updated =
                provider_credentials::batch_set_active_mine(&app.pool, &valid, &auth.user_id, true)
                    .await?;
            Ok(Json(json!({
                "action": body.action,
                "updated": updated,
                "requested": ids.len(),
                "skipped_not_owned": skipped,
                "validation_failed": validation_failed,
            })))
        }
        "disable" => {
            // 复用单条 PATCH 的健康状态机：批量禁用同样落 `retired(manual)`，
            // 避免出现 `is_active=0` 但 health 仍 active/cooling 的双真相。
            let health_now = db::now_epoch().epoch();
            for id in &ids {
                if provider_credentials::find_mine(&app.pool, *id, &auth.user_id)
                    .await?
                    .is_none()
                {
                    continue;
                }
                let Some((_, channel_credential_id, _)) =
                    provider_credentials::resolve_owner(&app.pool, *id).await?
                else {
                    continue;
                };
                if let Err(error) = crate::db::provider_credential_health::retire(
                    &app.pool,
                    channel_credential_id,
                    health_now,
                    "manual",
                )
                .await
                {
                    tracing::warn!(
                        %error,
                        credential_id = id,
                        "batch disable health retire failed (is_active still disabled)"
                    );
                }
            }
            let updated =
                provider_credentials::batch_set_active_mine(&app.pool, &ids, &auth.user_id, false)
                    .await?;
            Ok(Json(json!({
                "action": body.action,
                "updated": updated,
                "requested": ids.len(),
                "skipped_not_owned": ids.len() - updated as usize,
            })))
        }
        "delete" => {
            let deleted =
                provider_credentials::batch_delete_mine(&app.pool, &ids, &auth.user_id).await?;
            Ok(Json(json!({
                "action": body.action,
                "deleted": deleted,
                "requested": ids.len(),
                "skipped_not_owned": ids.len() - deleted as usize,
            })))
        }
        other => Err(GatewayError::bad_request(&format!(
            "unknown action '{other}' (expected enable | disable | delete)"
        ))
        .with_code("invalid_credential_batch")),
    }
}

async fn delete_my_credential(
    State(app): State<BusinessState>,
    auth: AuthContext,
    Path(uid): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    let Some(row) = provider_credentials::find_mine_by_uid(&app.pool, &uid, &auth.user_id).await?
    else {
        return Err(credential_not_found());
    };
    let id = row.id;
    let deleted = provider_credentials::delete_mine(&app.pool, id, &auth.user_id).await?;
    if !deleted {
        return Err(credential_not_found());
    }
    Ok(Json(json!({ "deleted": true })))
}

/// 业主令（2026-12-11 第二批）：管理端单条凭证删除（与批量删除同一级联单源）。
async fn admin_delete_credential(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(uid): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    let ids = provider_credentials::ids_for_uids(&app.pool, &[uid]).await?;
    let Some(id) = ids.first().copied() else {
        return Err(credential_not_found());
    };
    let deleted = provider_credentials::batch_delete_admin(&app.pool, &[id]).await?;
    if deleted == 0 {
        return Err(credential_not_found());
    }
    Ok(Json(json!({ "deleted": true })))
}

/// THORIUM D9(令⑪):`GET /v1/provider-credentials/{id}/balance` —— 本人凭证余额。
/// 归一出口 = `DriverBalance`(币种 + 十进制串);能力未声明 409;跨属主 404。
async fn my_credential_balance(
    State(app): State<BusinessState>,
    auth: AuthContext,
    Path(uid): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    // DUBNIUM_V1 D4:uid 解行(属主谓词随语句)→ 行内 int 走既有实现。
    let mine = provider_credentials::find_mine_by_uid(&app.pool, &uid, &auth.user_id)
        .await?
        .ok_or_else(credential_not_found)?;
    let id = mine.id;
    let (instance_id, channel_credential_id, _) =
        provider_credentials::resolve_owner(&app.pool, id)
            .await?
            .ok_or_else(credential_not_found)?;
    let instance = active_instance(&app, instance_id).await?;
    // 归属:本人 only(跨属主 404,不泄露存在性)
    provider_credentials::find_mine(&app.pool, id, &auth.user_id)
        .await?
        .ok_or_else(credential_not_found)?;
    let cc = provider_credentials::channel_credential(&app.pool, channel_credential_id)
        .await?
        .ok_or_else(credential_not_found)?;
    let master = app.master_secret.read().clone();
    if master.is_empty() {
        return Err(GatewayError::bad_gateway("credential decryption failed"));
    }
    let secret =
        hermes_router_platform::crypto::credential_secret::decrypt(&master, cc.id, &cc.key_cipher)
            .map_err(|_| GatewayError::bad_gateway("credential decryption failed"))?;
    let driver = credential_driver(&app, &instance)?;
    if !driver.capabilities().query_balance {
        return Err(
            GatewayError::conflict("this vendor does not implement balance query")
                .with_code("balance_unsupported"),
        );
    }
    let cred = build_channel_credential(&app, &instance, &secret, &cc.oauth_meta).await?;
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
    Ok(Json(json!({
        "currency": balance.currency,
        "balance": balance.balance,
        "total_used": balance.total_used,
        // UNTRIOCTIUM T3:总额度(进度条分母;上游未给 = 省略)
        "total": balance.total,
        // UNQUADNILIUM_V1 令②:领取能力位(前端「领取额度」按钮显隐单源;
        // 用户面无驱动目录面 ⇒ 随余额响应同帧下发,禁前端按驱动 id 特判)
        "claimable": driver.supports_claim(),
    })))
}

/// UNQUADNILIUM_V1 令④追补:领取请求体(全部可选)—— `plan_id` 缺省 = 驱动
/// 自探取最优;`captcha_verify_param`/`captcha_region` = 前端过阿里云滑块后
/// 的验证参数(上游 3007 = 领取动作逐次强制人机验证,真机实证)。
#[derive(Debug, Default, serde::Deserialize)]
struct CredentialClaimRequest {
    #[serde(default)]
    plan_id: Option<String>,
    #[serde(default)]
    captcha_verify_param: Option<String>,
    #[serde(default)]
    captcha_region: Option<String>,
}

/// UNQUADNILIUM_V1 令④追补:领取链公共装配(用户面/管理面同一条路)——
/// 解密凭据 + 注入激活身份位 + 驱动领取。激活身份位(`oauth_meta.user_id`)
/// 注入 vendor_config 供驱动上报激活事件(资格前置),**不走凭证 schema**
/// (控制台表单面零扩张)。
async fn run_credential_claim(
    app: &BusinessState,
    instance: &provider_instances::ProviderInstanceRow,
    channel_credential_id: i64,
    uid: &str,
    body: &CredentialClaimRequest,
) -> Result<Json<Value>, GatewayError> {
    let cc = provider_credentials::channel_credential(&app.pool, channel_credential_id)
        .await?
        .ok_or_else(credential_not_found)?;
    let master = app.master_secret.read().clone();
    if master.is_empty() {
        return Err(GatewayError::bad_gateway("credential decryption failed"));
    }
    let secret =
        hermes_router_platform::crypto::credential_secret::decrypt(&master, cc.id, &cc.key_cipher)
            .map_err(|_| GatewayError::bad_gateway("credential decryption failed"))?;
    let driver = credential_driver(app, instance)?;
    if !driver.supports_claim() {
        return Err(
            GatewayError::conflict("this vendor does not implement quota claim")
                .with_code("claim_unsupported"),
        );
    }
    let mut cred = build_channel_credential(app, instance, &secret, &cc.oauth_meta).await?;
    if let (Some(obj), Ok(meta)) = (
        cred.vendor_config.as_object_mut(),
        serde_json::from_str::<serde_json::Value>(cc.oauth_meta.trim()),
    ) {
        if let Some(user_id) = meta.get("user_id") {
            obj.insert("user_id".to_string(), user_id.clone());
        }
    }
    let captcha = body
        .captcha_verify_param
        .as_deref()
        .map(|p| hermes_core_drivers::ClaimCaptcha {
            verify_param: p,
            region: body.captcha_region.as_deref(),
        });
    let outcome = driver
        .claim_quota(
            &cred,
            uid,
            body.plan_id.as_deref(),
            captcha.as_ref(),
            &hermes_core_drivers::OutboundPolicy::default(),
        )
        .await
        .map_err(map_claim_error)?;
    Ok(Json(json!({
        "claimed": !outcome.claimed_plan_ids.is_empty(),
        "claimed_plan_ids": outcome.claimed_plan_ids,
        "already_claimed": outcome.already_claimed,
        "message": outcome.message,
    })))
}

/// UNQUADNILIUM_V1 令④追补:领取人机验证风控配置出参(前端初始化阿里云
/// 滑块 SDK 的要素;`enabled:false` = 不弹窗直接领取)。
fn claim_captcha_config_json(
    config: Option<hermes_core_drivers::ClaimCaptchaConfig>,
) -> Json<Value> {
    match config {
        Some(c) => Json(json!({
            "enabled": c.enabled,
            "prefix": c.prefix,
            "sceneId": c.scene_id,
            "region": c.region,
        })),
        None => Json(json!({ "enabled": false })),
    }
}

/// UNQUADNILIUM_V1 令④追补:领取人机验证风控配置装配(解密凭据 → 驱动;
/// 用户面/管理面同一条路)。
async fn run_credential_claim_captcha_config(
    app: &BusinessState,
    instance: &provider_instances::ProviderInstanceRow,
    channel_credential_id: i64,
) -> Result<Json<Value>, GatewayError> {
    let cc = provider_credentials::channel_credential(&app.pool, channel_credential_id)
        .await?
        .ok_or_else(credential_not_found)?;
    let master = app.master_secret.read().clone();
    if master.is_empty() {
        return Err(GatewayError::bad_gateway("credential decryption failed"));
    }
    let secret =
        hermes_router_platform::crypto::credential_secret::decrypt(&master, cc.id, &cc.key_cipher)
            .map_err(|_| GatewayError::bad_gateway("credential decryption failed"))?;
    let driver = credential_driver(app, instance)?;
    let cred = build_channel_credential(app, instance, &secret, &cc.oauth_meta).await?;
    let config = driver
        .claim_captcha_config(&cred)
        .await
        .map_err(map_claim_error)?;
    Ok(claim_captcha_config_json(config))
}

/// UNQUADNILIUM_V1 令②:`POST /v1/provider-credentials/{id}/claim` —— 本人凭证
/// 领取额度。能力未声明 409 `claim_unsupported`;跨属主 404。机器特征 =
/// 驱动按凭证 uid(`crd_*`)确定性派生(上游公式),「同机仅可领一次」以此判重。
async fn my_credential_claim(
    State(app): State<BusinessState>,
    auth: AuthContext,
    Path(uid): Path<String>,
    body: Option<Json<CredentialClaimRequest>>,
) -> Result<Json<Value>, GatewayError> {
    // DUBNIUM_V1 D4:uid 解行(属主谓词随语句)→ 行内 int 走既有实现。
    let mine = provider_credentials::find_mine_by_uid(&app.pool, &uid, &auth.user_id)
        .await?
        .ok_or_else(credential_not_found)?;
    let id = mine.id;
    let (instance_id, channel_credential_id, _) =
        provider_credentials::resolve_owner(&app.pool, id)
            .await?
            .ok_or_else(credential_not_found)?;
    let instance = active_instance(&app, instance_id).await?;
    // 归属:本人 only(跨属主 404,不泄露存在性)
    provider_credentials::find_mine(&app.pool, id, &auth.user_id)
        .await?
        .ok_or_else(credential_not_found)?;
    let body = body.map(|Json(b)| b).unwrap_or_default();
    run_credential_claim(&app, &instance, channel_credential_id, &uid, &body).await
}

/// UNQUADNILIUM_V1 令④追补:`GET /v1/provider-credentials/{id}/claim/captcha-config`
/// —— 本人凭证的领取人机验证风控配置。
async fn my_credential_claim_captcha_config(
    State(app): State<BusinessState>,
    auth: AuthContext,
    Path(uid): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    let mine = provider_credentials::find_mine_by_uid(&app.pool, &uid, &auth.user_id)
        .await?
        .ok_or_else(credential_not_found)?;
    let (instance_id, channel_credential_id, _) =
        provider_credentials::resolve_owner(&app.pool, mine.id)
            .await?
            .ok_or_else(credential_not_found)?;
    let instance = active_instance(&app, instance_id).await?;
    provider_credentials::find_mine(&app.pool, mine.id, &auth.user_id)
        .await?
        .ok_or_else(credential_not_found)?;
    run_credential_claim_captcha_config(&app, &instance, channel_credential_id).await
}

/// UNQUADNILIUM_V1 令②:领取腿错误归域(Unsupported → 409 能力位;上游业务码
/// → 502 透传细节,与余额腿同律)。
fn map_claim_error(e: hermes_core_drivers::DriverError) -> GatewayError {
    match e {
        hermes_core_drivers::DriverError::Unsupported(m) => {
            GatewayError::conflict(&m.to_string()).with_code("claim_unsupported")
        }
        hermes_core_drivers::DriverError::Upstream {
            status, message, ..
        } => GatewayError::bad_gateway(&format!("quota claim failed ({status}): {message}")),
        other => GatewayError::bad_gateway(&other.to_string()),
    }
}

async fn validate_my_credential(
    State(app): State<BusinessState>,
    auth: AuthContext,
    Path(uid): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    let mine = provider_credentials::find_mine_by_uid(&app.pool, &uid, &auth.user_id)
        .await?
        .ok_or_else(credential_not_found)?;
    let id = mine.id;
    let (instance_id, channel_credential_id, _) =
        provider_credentials::resolve_owner(&app.pool, id)
            .await?
            .ok_or_else(credential_not_found)?;
    validate_credential_material(&app, instance_id, channel_credential_id).await?;
    provider_credentials::mark_validated(&app.pool, id).await?;
    let now = db::now_epoch();
    app.invoker.reset_credential_health(channel_credential_id);
    crate::db::provider_credential_health::reset(&app.pool, channel_credential_id, now.epoch())
        .await?;
    Ok(Json(json!({ "valid": true, "validated_at": now })))
}

async fn reveal_my_credential(
    State(app): State<BusinessState>,
    auth: AuthContext,
    ip: crate::client_ip::ClientIp,
    Path(uid): Path<String>,
) -> Result<Response, GatewayError> {
    let mine = provider_credentials::find_mine_by_uid(&app.pool, &uid, &auth.user_id)
        .await?
        .ok_or_else(credential_not_found)?;
    let id = mine.id;
    let (_, channel_credential_id, _) = provider_credentials::resolve_owner(&app.pool, id)
        .await?
        .ok_or_else(credential_not_found)?;
    provider_credentials::find_mine(&app.pool, id, &auth.user_id)
        .await?
        .ok_or_else(credential_not_found)?;
    let cc = provider_credentials::channel_credential(&app.pool, channel_credential_id)
        .await?
        .ok_or_else(credential_not_found)?;
    let master = app.master_secret.read().clone();
    let secret =
        hermes_router_platform::crypto::credential_secret::decrypt(&master, cc.id, &cc.key_cipher)
            .map_err(|_| GatewayError::bad_gateway("credential decryption failed"))?;
    if let Err(e) = hermes_router_account::admin_events::record(
        &app.pool,
        &auth.user_id,
        "POST",
        &format!("/provider-credentials/{uid}/reveal"),
        &ip.0,
    )
    .await
    {
        tracing::error!(error = %e, credential = id, "credential reveal audit failed");
    }
    Ok((
        [(CACHE_CONTROL, HeaderValue::from_static("no-store"))],
        // TG06/D8(F6):出参 id = 专业 ID(crd_;DUBNIUM 口径)—— 内部 int 行 id 禁出线
        Json(json!({
            "provider_credential": {
                "id": uid,
                "secret": secret,
                "key_hint": cc.key_hint,
            }
        })),
    )
        .into_response())
}

#[derive(Debug, Deserialize)]
struct AdminCredentialsQuery {
    /// DUBNIUM_V1 D4:实例专业 ID(Query 同轨换 TEXT)。
    #[serde(default)]
    instance_uid: Option<String>,
    /// 2026-12-12 业主令⑦:提交者筛选 = 用户名 / 邮箱 / UUID(单一输入框,
    /// 与用户管理搜索同语义;解析单源 = 身份域 `resolve_identifier`)。
    #[serde(default)]
    submitter: Option<String>,
    /// WO-123 令⑨:分页(用户/管理端列表同轨;缺省 page=1、page_size=20)。
    #[serde(default)]
    page: Option<i64>,
    #[serde(default)]
    page_size: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct MyCredentialsQuery {
    /// 用户面按实例筛选(专业 ID;None = 全部)。
    #[serde(default)]
    instance_uid: Option<String>,
    /// 业主令 2026-12-11 第二批：备注/掩码搜索。
    #[serde(default)]
    q: Option<String>,
    #[serde(default)]
    page: Option<i64>,
    #[serde(default)]
    page_size: Option<i64>,
}

/// WO-123 令⑨:列表分页窗口解析(page 深钳制 + page_size 走 settings 单源)。
fn cred_page_window(
    snapshot: &crate::db::settings::GatewaySnapshot,
    page: Option<i64>,
    page_size: Option<i64>,
) -> Result<(i64, i64), GatewayError> {
    let page = hermes_core_data::clamp_page_depth(page.unwrap_or(1));
    let page_size = snapshot.clamp_page_size(page_size);
    Ok((page_size, (page - 1) * page_size))
}

async fn list_all_credentials(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Query(q): Query<AdminCredentialsQuery>,
) -> Result<Json<Value>, GatewayError> {
    let instance_row_id = match q.instance_uid.as_deref() {
        Some(u) => Some(
            provider_instances::find_by_uid(&app.pool, u)
                .await?
                .ok_or_else(instance_not_found)?
                .id,
        ),
        None => None,
    };
    let submitter_id = match q
        .submitter
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => {
            match hermes_router_account::store::resolve_identifier(&app.pool, raw).await? {
                Some(id) => Some(id),
                // 未知用户 = 空集，不退化为「不筛选」。
                None => {
                    return Ok(Json(json!({
                        "provider_credentials": [],
                        "total": 0,
                    })))
                }
            }
        }
        None => None,
    };
    let (page_size, offset) = cred_page_window(&app.gateway_settings.load(), q.page, q.page_size)?;
    let (rows, total) = provider_credentials::list_admin_filtered_paged(
        &app.pool,
        instance_row_id,
        submitter_id.as_deref(),
        page_size,
        offset,
    )
    .await?;
    let configs = credential_capacity_configs(&app, &rows).await?;
    let health = credential_health_map(&app, &rows).await?;
    Ok(Json(json!({
        "provider_credentials": rows.iter().map(|row| credential_view_payload(&app, row, &configs, &health)).collect::<Vec<_>>(),
        "total": total,
    })))
}

async fn list_all_my_credentials(
    State(app): State<BusinessState>,
    auth: AuthContext,
    Query(q): Query<MyCredentialsQuery>,
) -> Result<Json<Value>, GatewayError> {
    // 用户面实例筛选:专业 ID → 行 id(None = 全部;未知 uid = 空集语义经 id=None 退化为全量,
    // 与筛选框只出用户已见实例的 UI 闭环一致)。
    let instance_row_id = match q.instance_uid.as_deref() {
        Some(u) => Some(
            provider_instances::find_by_uid(&app.pool, u)
                .await?
                .ok_or_else(instance_not_found)?
                .id,
        ),
        None => None,
    };
    let (page_size, offset) = cred_page_window(&app.gateway_settings.load(), q.page, q.page_size)?;
    let (rows, total) = provider_credentials::list_mine_paged(
        &app.pool,
        &auth.user_id,
        instance_row_id,
        q.q.as_deref(),
        page_size,
        offset,
    )
    .await?;
    let configs = credential_capacity_configs(&app, &rows).await?;
    let health = credential_health_map(&app, &rows).await?;
    Ok(Json(json!({
        "provider_credentials": rows.iter().map(|row| credential_view_payload(&app, row, &configs, &health)).collect::<Vec<_>>(),
        "total": total,
    })))
}

async fn list_instance_credentials(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(instance_uid): Path<String>,
    Query(q): Query<AdminCredentialsQuery>,
) -> Result<Json<Value>, GatewayError> {
    let inst = provider_instances::find_by_uid(&app.pool, &instance_uid)
        .await?
        .ok_or_else(instance_not_found)?;
    let instance_id = inst.id;
    let (page_size, offset) = cred_page_window(&app.gateway_settings.load(), q.page, q.page_size)?;
    let (rows, total) =
        provider_credentials::list_for_instance_paged(&app.pool, instance_id, page_size, offset)
            .await?;
    let configs = credential_capacity_configs(&app, &rows).await?;
    let health = credential_health_map(&app, &rows).await?;
    Ok(Json(json!({
        "provider_credentials": rows.iter().map(|row| credential_view_payload(&app, row, &configs, &health)).collect::<Vec<_>>(),
        "total": total,
    })))
}

#[derive(Debug, Deserialize)]
struct AdminUpdateCredentialRequest {
    #[serde(default)]
    is_active: Option<bool>,
    #[serde(default)]
    label: Option<String>,
    /// UNQUADPENTIUM_V1 令③:可见性('private'/'public';None = 保留现值)。
    #[serde(default)]
    visibility: Option<String>,
    /// CALIFORNIUM_V1 D2(CF-06):轮换主密钥材料(原位重密封,AAD 域不变零跨行
    /// 重加密风暴);轮换即清 `validated_at` —— 旧验证对新密钥失效,须重新 validate。
    #[serde(default)]
    secret: Option<String>,
    /// OGANESSON_V1 T3.5:凭证调度三事实(对应 channel_credentials 的同名列)。
    /// priority 越大越先;weight = `weighted` 层内份额(负值 400);position = 稳定序。
    #[serde(default)]
    priority: Option<i64>,
    #[serde(default)]
    weight: Option<i64>,
    #[serde(default)]
    position: Option<i64>,
    /// 单凭证限额：0 = 不限（并发 / 每分钟请求 / 每分钟 token）。
    #[serde(default)]
    max_concurrency: Option<i64>,
    #[serde(default)]
    rpm: Option<i64>,
    #[serde(default)]
    tpm: Option<i64>,
}

/// `POST /admin/provider-credentials/batch`(WO-118 令④):管理端凭证批量启停/删除
/// —— 契约镜像 `/v1/provider-credentials/batch`(闭集 action + 非空 + 去重 ≤ 500
/// + skipped 计数);无属主谓词(管理员全域,平台引导行同面);set-based 单事务。
#[derive(Debug, Deserialize)]
struct AdminBatchCredentialsRequest {
    /// `enable` | `disable` | `delete`(闭集)
    action: String,
    /// 目标 id 集(专业 ID `crd_<uuidv7>`;非空;去重后 ≤ 500)
    ids: Vec<String>,
}

async fn admin_batch_credentials(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Json(body): Json<AdminBatchCredentialsRequest>,
) -> Result<Json<Value>, GatewayError> {
    const BATCH_LIMIT: usize = 500;
    let mut ids: Vec<i64> = provider_credentials::ids_for_uids(&app.pool, &body.ids).await?;
    ids.sort_unstable();
    ids.dedup();
    if ids.is_empty() {
        return Err(GatewayError::bad_request("ids must not be empty")
            .with_code("invalid_credential_batch"));
    }
    if ids.len() > BATCH_LIMIT {
        return Err(
            GatewayError::bad_request(&format!("ids exceeds batch limit ({BATCH_LIMIT})"))
                .with_code("invalid_credential_batch"),
        );
    }
    match body.action.as_str() {
        "enable" => {
            let health_now = db::now_epoch().epoch();
            let mut valid: Vec<i64> = Vec::with_capacity(ids.len());
            let mut validation_failed = 0usize;
            for id in &ids {
                let Some((instance_id, channel_credential_id, _)) =
                    provider_credentials::resolve_owner(&app.pool, *id).await?
                else {
                    validation_failed += 1;
                    continue;
                };
                match validate_credential_material(&app, instance_id, channel_credential_id).await {
                    Ok(()) => {
                        crate::db::provider_credential_health::reset(
                            &app.pool,
                            channel_credential_id,
                            health_now,
                        )
                        .await?;
                        valid.push(*id);
                    }
                    Err(error) => {
                        tracing::info!(credential_id = id, error = ?error, "admin batch enable validation failed");
                        validation_failed += 1;
                    }
                }
            }
            let updated =
                provider_credentials::batch_set_active_admin(&app.pool, &valid, true).await?;
            Ok(Json(json!({
                "action": body.action,
                "updated": updated,
                "requested": ids.len(),
                "validation_failed": validation_failed,
            })))
        }
        "disable" => {
            let updated =
                provider_credentials::batch_set_active_admin(&app.pool, &ids, false).await?;
            Ok(Json(json!({
                "action": body.action,
                "updated": updated,
                "requested": ids.len(),
            })))
        }
        "delete" => {
            let deleted = provider_credentials::batch_delete_admin(&app.pool, &ids).await?;
            Ok(Json(json!({
                "action": body.action,
                "deleted": deleted,
                "requested": ids.len(),
            })))
        }
        other => Err(GatewayError::bad_request(&format!(
            "unknown action '{other}' (expected enable | disable | delete)"
        ))
        .with_code("invalid_credential_batch")),
    }
}

/// `PATCH /admin/provider-credentials/{id}`(RADON D3 启停;
/// CALIFORNIUM_V1 D2 扩 label 改名与 secret 轮换 —— 管理员此前只能删了重建)。
async fn admin_update_credential(
    State(app): State<BusinessState>,
    admin: AdminContext,
    ip: crate::client_ip::ClientIp,
    Path(uid): Path<String>,
    Json(body): Json<AdminUpdateCredentialRequest>,
) -> Result<Json<Value>, GatewayError> {
    // DUBNIUM_V1 D4:uid 解行 → 行内 int 走既有实现(admin_rotate/set_active_admin)。
    let Some(resolved) = provider_credentials::find_admin_by_uid(&app.pool, &uid).await? else {
        return Err(credential_not_found());
    };
    let id = resolved.id;
    let label = body
        .label
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if label.is_some_and(|l| l.chars().count() > 128) {
        return Err(GatewayError::bad_request("label is too long (<=128 chars)")
            .with_code("credential_field_invalid"));
    }
    let secret = body
        .secret
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if secret.is_some_and(|s| s.chars().count() > 8192) {
        return Err(GatewayError::bad_request(
            "secret is too long (<=8192 chars)",
        ));
    }
    let visibility = validate_visibility(body.visibility.as_deref())?;
    if body.weight.is_some_and(|w| w < 0) {
        return Err(GatewayError::bad_request("credential weight must be >= 0")
            .with_code("invalid_credential_weight"));
    }
    if [body.max_concurrency, body.rpm, body.tpm]
        .into_iter()
        .flatten()
        .any(|v| v < 0)
    {
        return Err(
            GatewayError::bad_request("credential limits must be >= 0").with_code("invalid_config")
        );
    }
    let has_scheduling = body.priority.is_some()
        || body.weight.is_some()
        || body.position.is_some()
        || body.max_concurrency.is_some()
        || body.rpm.is_some()
        || body.tpm.is_some();
    if body.is_active.is_none()
        && label.is_none()
        && secret.is_none()
        && visibility.is_none()
        && !has_scheduling
    {
        return Err(GatewayError::bad_request(
            "nothing to update (provide is_active, label, secret, visibility or scheduling)",
        ));
    }
    let mut row = None;
    let mut scheduling_result = None;
    if label.is_some() || secret.is_some() {
        let master = app.master_secret.read().clone();
        row = Some(
            provider_credentials::admin_rotate(&app.pool, id, label, secret, &master)
                .await?
                .ok_or_else(credential_not_found)?,
        );
        if secret.is_some() {
            // 轮换属敏感动作:审计留痕(admin_events;失败只记日志不阻断)
            if let Err(e) = hermes_router_account::admin_events::record(
                &app.pool,
                &admin.0.user_id,
                "PATCH",
                &format!("/admin/provider-credentials/{id} (secret rotation)"),
                &ip.0,
            )
            .await
            {
                tracing::error!(error = %e, credential = id, "credential rotation audit failed");
            }
        }
    }
    if let Some(active) = body.is_active {
        // 启用先校验(业主令③):失效 Key 不得被重新打开;成功同时清健康计数。
        if active {
            let (instance_id, channel_credential_id, _) =
                provider_credentials::resolve_owner(&app.pool, id)
                    .await?
                    .ok_or_else(credential_not_found)?;
            if let Err(error) =
                validate_credential_material(&app, instance_id, channel_credential_id).await
            {
                // 轮换/启用同请求:校验失败必须回落停用,不能让新密钥以 active 态出站。
                let _ = provider_credentials::set_active_admin(&app.pool, id, false).await;
                return Err(error);
            }
            crate::db::provider_credential_health::reset(
                &app.pool,
                channel_credential_id,
                db::now_epoch().epoch(),
            )
            .await?;
        } else {
            let (_, channel_credential_id, _) = provider_credentials::resolve_owner(&app.pool, id)
                .await?
                .ok_or_else(credential_not_found)?;
            crate::db::provider_credential_health::retire(
                &app.pool,
                channel_credential_id,
                db::now_epoch().epoch(),
                "manual",
            )
            .await?;
        }
        row = Some(
            provider_credentials::set_active_admin(&app.pool, id, active)
                .await?
                .ok_or_else(credential_not_found)?,
        );
    }
    if let Some(vis) = visibility {
        // UNQUADPENTIUM_V1 令③:管理端可改任意凭证可见性(private = 仅权利人可被撮合)。
        row = Some(
            provider_credentials::set_visibility_admin_by_uid(&app.pool, &uid, vis)
                .await?
                .ok_or_else(credential_not_found)?,
        );
    }
    if has_scheduling {
        let (_, channel_credential_id, _) = provider_credentials::resolve_owner(&app.pool, id)
            .await?
            .ok_or_else(credential_not_found)?;
        let updated = crate::db::channel_credentials::set_scheduling(
            &app.pool,
            channel_credential_id,
            crate::db::channel_credentials::CredentialScheduling {
                priority: body.priority,
                weight: body.weight,
                position: body.position,
                max_concurrency: body.max_concurrency,
                rpm: body.rpm,
                tpm: body.tpm,
            },
        )
        .await?
        .ok_or_else(credential_not_found)?;
        hermes_router_db::changes::credentials(
            &app.pool,
            &resolved.submitter_user_id,
            resolved.instance_id,
        );
        if row.is_none() {
            return Ok(Json(json!({
                "provider_credential": {
                    "id": resolved.credential_uid,
                    "label": updated.label,
                    "is_active": updated.is_active != 0,
                    "visibility": resolved.visibility,
                    "validated_at": resolved.validated_at,
                    "updated_at": resolved.updated_at,
                    "priority": updated.priority,
                    "weight": updated.weight,
                    "position": updated.position,
                    "max_concurrency": updated.max_concurrency,
                    "rpm": updated.rpm,
                    "tpm": updated.tpm,
                }
            })));
        }
        scheduling_result = Some(updated);
    }
    let row = row.expect("at least one field present (guarded above)");
    Ok(Json(json!({
        "provider_credential": {
            "id": row.credential_uid,
            "label": row.label,
            "is_active": row.is_active != 0,
            "visibility": row.visibility,
            "validated_at": row.validated_at,
            "updated_at": row.updated_at,
            "priority": scheduling_result.as_ref().map(|c| c.priority).unwrap_or(resolved.priority),
            "weight": scheduling_result.as_ref().map(|c| c.weight).unwrap_or(resolved.weight),
            "position": scheduling_result.as_ref().map(|c| c.position).unwrap_or(resolved.position),
            "max_concurrency": scheduling_result.as_ref().map(|c| c.max_concurrency).unwrap_or(0),
            "rpm": scheduling_result.as_ref().map(|c| c.rpm).unwrap_or(0),
            "tpm": scheduling_result.as_ref().map(|c| c.tpm).unwrap_or(0),
        }
    })))
}

/// `POST /admin/provider-credentials/{id}/validate`(CALIFORNIUM_V1 D2 / CF-06):
/// 管理员侧连通性验证 —— 复用用户面验证引擎与错误码面;无归属限制
/// (管理员可验任意凭据),且**不要求实例在役**(停用实例排障先验证再启用的动线)。
async fn admin_validate_credential(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(uid): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    let Some(resolved) = provider_credentials::find_admin_by_uid(&app.pool, &uid).await? else {
        return Err(credential_not_found());
    };
    let id = resolved.id;
    let (instance_id, channel_credential_id, _) =
        provider_credentials::resolve_owner(&app.pool, id)
            .await?
            .ok_or_else(credential_not_found)?;
    validate_credential_material(&app, instance_id, channel_credential_id).await?;
    provider_credentials::mark_validated(&app.pool, id).await?;
    let now = db::now_epoch();
    app.invoker.reset_credential_health(channel_credential_id);
    crate::db::provider_credential_health::reset(&app.pool, channel_credential_id, now.epoch())
        .await?;
    Ok(Json(json!({ "valid": true, "validated_at": now })))
}

/// `POST /admin/provider-credentials/{id}/health/reset`(TELLURIUM_V1):
/// 人工解除冷却/熔断并清零连续计数。**不代校验** —— 重新启用仍须
/// `PATCH is_active=true`(会走真实 `driver.validate`)。
async fn admin_reset_credential_health(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(uid): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    let Some(resolved) = provider_credentials::find_admin_by_uid(&app.pool, &uid).await? else {
        return Err(credential_not_found());
    };
    let (_, channel_credential_id, _) = provider_credentials::resolve_owner(&app.pool, resolved.id)
        .await?
        .ok_or_else(credential_not_found)?;
    app.invoker.reset_credential_health(channel_credential_id);
    crate::db::provider_credential_health::reset(
        &app.pool,
        channel_credential_id,
        db::now_epoch().epoch(),
    )
    .await?;
    hermes_router_db::changes::credentials(
        &app.pool,
        &resolved.submitter_user_id,
        resolved.instance_id,
    );
    Ok(Json(json!({
        "reset": true,
        "credential_id": resolved.credential_uid,
        "health": { "state": "active" },
    })))
}

/// UNQUADNILIUM_V1 令②:`POST /admin/provider-credentials/{id}/claim` —— 管理员侧
/// 领取额度(无归属限制;不要求实例在役,与 admin validate 同动线)。
async fn admin_credential_claim(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(uid): Path<String>,
    body: Option<Json<CredentialClaimRequest>>,
) -> Result<Json<Value>, GatewayError> {
    let Some(resolved) = provider_credentials::find_admin_by_uid(&app.pool, &uid).await? else {
        return Err(credential_not_found());
    };
    let id = resolved.id;
    let (instance_id, channel_credential_id, _) =
        provider_credentials::resolve_owner(&app.pool, id)
            .await?
            .ok_or_else(credential_not_found)?;
    let instance = provider_instances::find_by_id(&app.pool, instance_id)
        .await?
        .ok_or_else(instance_not_found)?;
    let body = body.map(|Json(b)| b).unwrap_or_default();
    run_credential_claim(&app, &instance, channel_credential_id, &uid, &body).await
}

/// UNQUADNILIUM_V1 令④追补:`GET /admin/provider-credentials/{id}/claim/captcha-config`
/// —— 管理面领取人机验证风控配置(平台引导凭证在用户面不可见 ⇒ 控制台走本面)。
async fn admin_credential_claim_captcha_config(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(uid): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    let Some(resolved) = provider_credentials::find_admin_by_uid(&app.pool, &uid).await? else {
        return Err(credential_not_found());
    };
    let (instance_id, channel_credential_id, _) =
        provider_credentials::resolve_owner(&app.pool, resolved.id)
            .await?
            .ok_or_else(credential_not_found)?;
    let instance = provider_instances::find_by_id(&app.pool, instance_id)
        .await?
        .ok_or_else(instance_not_found)?;
    run_credential_claim_captcha_config(&app, &instance, channel_credential_id).await
}

/// `GET /admin/provider-credentials/{id}/metrics`(CALIFORNIUM_V1 D2 / CF-06):
/// 管理员侧逐凭证指标 —— 复用既有 metrics 引擎,admin 域无归属限制
/// (窗口语义与用户面一致:缺省 30 天)。
async fn admin_credential_metrics(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(uid): Path<String>,
    Query(q): Query<MetricsQuery>,
) -> Result<Json<Value>, GatewayError> {
    let Some(resolved) = provider_credentials::find_admin_by_uid(&app.pool, &uid).await? else {
        return Err(credential_not_found());
    };
    let id = resolved.id;
    let (_, channel_credential_id, _) = provider_credentials::resolve_owner(&app.pool, id)
        .await?
        .ok_or_else(credential_not_found)?;
    let (since, until) = metrics_window(&q);
    let metrics = provider_credentials::metrics_for_credential(
        &app.pool,
        channel_credential_id,
        since,
        until,
    )
    .await?;
    Ok(Json(json!({ "credential_id": uid, "metrics": metrics })))
}

/// `POST /admin/provider-instances/{id}/credentials`(CALIFORNIUM_V1 D2 / CF-06):
/// 管理员代提交凭据(粘贴式)。**UNQUADUNIUM_V1 令⑭**:凭据一律归属真实用户 ——
/// 提交者 = 操作管理员(`submitter_user_id` NOT NULL + 不可变),不存在「平台所有」
/// 形态;与用户提交同律:驱动声明闸 + 字段声明闭集 + 提交前真验证(失败 422 不落行)。
async fn admin_create_platform_credential(
    State(app): State<BusinessState>,
    admin: AdminContext,
    Path(instance_uid): Path<String>,
    Json(body): Json<SubmitCredentialRequest>,
) -> Result<Response, GatewayError> {
    let instance = provider_instances::find_by_uid(&app.pool, &instance_uid)
        .await?
        .ok_or_else(instance_not_found)?;
    let manifest = app
        .registry
        .manifest_of(&instance.driver_name)
        .ok_or_else(|| {
            GatewayError::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                hermes_router_platform::error::ApiError::new(
                    format!("driver '{}' is not registered", instance.driver_name),
                    hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
                )
                .with_code("instance_driver_unknown"),
            )
        })?;
    if !manifest.accepts_paste_credentials() {
        return Err(GatewayError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            hermes_router_platform::error::ApiError::new(
                "this instance only accepts credentials minted by an upstream authorization flow",
                hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
            )
            .with_code("credential_auth_method_unsupported"),
        ));
    }
    let secret = body
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            GatewayError::bad_request("api_key is required").with_code("credential_secret_required")
        })?;
    if secret.chars().count() > 8192 {
        return Err(GatewayError::bad_request("api_key is too long")
            .with_code("credential_secret_required"));
    }
    // S06(G7-T3,令⑨):平台引导腿同律 —— 显式输入 > 账密材料 > "platform"。
    let label = body
        .label
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            body.account_key
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
        .unwrap_or("platform");
    if label.chars().count() > 128 {
        return Err(GatewayError::bad_request("label is too long (<=128 chars)")
            .with_code("credential_field_invalid"));
    }
    let auth_method = body
        .auth_method
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("api_key");
    let allowed: Vec<&str> = manifest
        .credential_acquisition
        .iter()
        .filter(|a| a.is_paste())
        .map(|a| a.kind())
        .collect();
    if !allowed.contains(&auth_method) {
        return Err(GatewayError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            hermes_router_platform::error::ApiError::new(
                format!(
                    "auth_method '{auth_method}' is not supported by driver '{}'",
                    instance.driver_name
                ),
                hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
            )
            .with_code("credential_auth_method_unsupported"),
        ));
    }
    let fields_json = validate_credential_fields(manifest, body.fields.as_ref())?;
    // 外部 IO 在写事务之前完成(写事务内只做 DB 动作 —— database is locked 纪律)。
    validate_secret(&app, &instance, secret, &fields_json).await?;
    let master = app.master_secret.read().clone();
    let mut tx = app.pool.begin_with("BEGIN IMMEDIATE").await?;
    let row = provider_credentials::create_tx(
        &mut tx,
        &provider_credentials::ProviderCredentialInsert {
            instance_id: instance.id,
            channel_id: instance.channel_id,
            submitter_user_id: &admin.0.user_id,
            label,
            auth_method,
            visibility: validate_visibility(body.visibility.as_deref())?.unwrap_or("public"),
            account_key: body.account_key.as_deref(),
            secret,
            oauth_provider_id: None,
            refresh_secret: None,
            expires_at: None,
            oauth_meta: &fields_json,
            validated_at: Some(db::now_epoch().epoch()),
            master_secret: &master,
        },
    )
    .await?;
    tx.commit().await?;
    row.changed(&app.pool);
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "provider_credential": {
                "id": row.credential_uid,
                "instance_id": instance_uid_of(&app, row.instance_id).await,
                "label": row.label,
                "auth_method": row.auth_method,
                "is_active": row.is_active != 0,
                "validated_at": row.validated_at,
            }
        })),
    )
        .into_response())
}

async fn admin_reveal_credential(
    State(app): State<BusinessState>,
    admin: AdminContext,
    ip: crate::client_ip::ClientIp,
    Path(uid): Path<String>,
) -> Result<Response, GatewayError> {
    let Some(resolved) = provider_credentials::find_admin_by_uid(&app.pool, &uid).await? else {
        return Err(credential_not_found());
    };
    let id = resolved.id;
    let (_, channel_credential_id, _) = provider_credentials::resolve_owner(&app.pool, id)
        .await?
        .ok_or_else(credential_not_found)?;
    let cc = provider_credentials::channel_credential(&app.pool, channel_credential_id)
        .await?
        .ok_or_else(credential_not_found)?;
    let master = app.master_secret.read().clone();
    let secret =
        hermes_router_platform::crypto::credential_secret::decrypt(&master, cc.id, &cc.key_cipher)
            .map_err(|_| GatewayError::bad_gateway("credential decryption failed"))?;
    if let Err(e) = hermes_router_account::admin_events::record(
        &app.pool,
        &admin.0.user_id,
        "POST",
        &format!("/admin/provider-credentials/{uid}/reveal"),
        &ip.0,
    )
    .await
    {
        tracing::error!(error = %e, credential = id, "admin credential reveal audit failed");
    }
    Ok((
        [(CACHE_CONTROL, HeaderValue::from_static("no-store"))],
        // TG06/D8(F6):出参 id = 专业 ID(crd_;DUBNIUM 口径)—— 内部 int 行 id 禁出线
        Json(json!({
            "provider_credential": {
                "id": uid,
                "secret": secret,
                "key_hint": cc.key_hint,
            }
        })),
    )
        .into_response())
}

#[derive(Debug, Deserialize)]
struct MetricsQuery {
    #[serde(default)]
    since: Option<i64>,
    #[serde(default)]
    until: Option<i64>,
}

fn metrics_window(q: &MetricsQuery) -> (i64, i64) {
    let now = db::now_epoch().epoch();
    let until = q.until.unwrap_or(now + 1);
    let since = q.since.unwrap_or(until.saturating_sub(30 * 24 * 3600));
    (since, until)
}

async fn credential_metrics(
    State(app): State<BusinessState>,
    auth: AuthContext,
    Path(uid): Path<String>,
    Query(q): Query<MetricsQuery>,
) -> Result<Json<Value>, GatewayError> {
    let view = provider_credentials::find_mine_by_uid(&app.pool, &uid, &auth.user_id)
        .await?
        .ok_or_else(credential_not_found)?;
    let (since, until) = metrics_window(&q);
    let metrics = provider_credentials::metrics_for_credential(
        &app.pool,
        view.channel_credential_id,
        since,
        until,
    )
    .await?;
    Ok(Json(json!({ "credential_id": uid, "metrics": metrics })))
}

async fn my_metrics(
    State(app): State<BusinessState>,
    auth: AuthContext,
    Query(q): Query<MetricsQuery>,
) -> Result<Json<Value>, GatewayError> {
    let (since, until) = metrics_window(&q);
    let metrics =
        provider_credentials::metrics_mine(&app.pool, &auth.user_id, since, until).await?;
    Ok(Json(json!({ "metrics": metrics })))
}

#[cfg(test)]
mod f5_oauth_meta_password_fail_closed {
    //! TG06/D8(F5):`oauth_meta` = 明文 JSON 结构化位 —— 密码类材料的唯一
    //! 去处 = 单密文槽(key_cipher);Password 型答案在凭证字段写入口
    //! fail-closed 拒绝(当前零驱动声明该类型,结构缺口在声明面闭合)。
    use super::*;
    use hermes_core_drivers::{DriverManifest, FieldKind, FieldSpec, UserAgentPolicy};

    const PW_FIELDS: &[FieldSpec] = &[FieldSpec {
        key: "account_secret",
        label: "account_secret",
        kind: FieldKind::Password,
        required: true,
        default: None,
        options: &[],
        placeholder: None,
        help: None,
        section: None,
        one_of_group: None,
    }];
    const TEXT_FIELDS: &[FieldSpec] = &[FieldSpec {
        key: "account_id",
        label: "account_id",
        kind: FieldKind::Text,
        required: true,
        default: None,
        options: &[],
        placeholder: None,
        help: None,
        section: None,
        one_of_group: None,
    }];

    fn manifest(schema: &'static [FieldSpec]) -> DriverManifest {
        DriverManifest {
            driver_type: hermes_core_drivers::DriverType::OpenApi,
            tags: &[],
            website: None,
            name: "f5probe",
            display_name: "f5probe",
            description: "",
            account_kinds: &[],
            credential_acquisition: &[],
            protocols: &[],
            form_schema: &[],
            ignored_config_keys: &[],
            built_in: None,
            default_account_kind: None,
            default_config: &[],
            user_agent_policy: UserAgentPolicy::Driver,
            egress_proxy_allowed: false,
            credential_schema: schema,
            icon_key: None,
            client_envelope: None,
            response_envelope: None,
            transport: None,
            error_signals: None,
        }
    }

    #[test]
    fn password_kind_answer_is_rejected_fail_closed() {
        let m = manifest(PW_FIELDS);
        let err = match validate_credential_fields(
            &m,
            Some(&serde_json::json!({ "account_secret": "sup3r-secret" })),
        ) {
            Err(e) => e,
            Ok(_) => panic!("password-kind answer must be rejected"),
        };
        assert_eq!(err.error.code.as_deref(), Some("credential_field_invalid"));
    }

    #[test]
    fn text_kind_answer_still_passes() {
        let m = manifest(TEXT_FIELDS);
        let out =
            validate_credential_fields(&m, Some(&serde_json::json!({ "account_id": "cf-1234" })))
                .expect("text-kind answer must pass");
        assert!(out.contains("account_id"));
    }
}
