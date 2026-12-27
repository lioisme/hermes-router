//! 提供商实例管理面(RADON_V1 D3/D5;第八十五次业主令②③)。
//!
//! 平台创建/编辑/启停实例;实例模型 = 执行腿下的 `physical_models`;
//! 用户面对本模块全部 403/404(INV-RD-01/04)。
//!
//! 单一写入口:实例创建/编辑/删除只经本模块的仓储调用;禁止第二套 SQL 直写。

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use url::Url;

use crate::api::params::ListPageQuery;
use crate::auth::{AdminContext, AuthContext};
use crate::db::{self, channel_credentials, channels, provider_instances};
use crate::BusinessState;
use hermes_router_platform::error::GatewayError;

pub fn admin_routes() -> Router<BusinessState> {
    Router::new()
        .route("/admin/provider-drivers", get(list_drivers))
        .route(
            "/admin/provider-instances",
            get(list_instances).post(create_instance),
        )
        .route(
            "/admin/provider-instances/{id}",
            get(get_instance)
                .patch(update_instance)
                .delete(delete_instance),
        )
        .route(
            "/admin/provider-instances/{id}/endpoints",
            get(list_instance_endpoints),
        )
        .route("/admin/provider-instances/{id}/probe", post(probe_instance))
        // OGANESSON_V1 T4.1:代理明文 reveal(审计落账;GET 型同 credential reveal 口径)
        .route(
            "/admin/provider-instances/{id}/proxy-url/reveal",
            get(reveal_instance_proxy),
        )
        // UNBIOCTIUM 批5 令⑩:凭据冷却人工解除(限制面管理位收口)
        .route(
            "/admin/provider-instances/{id}/cooldowns/reset",
            post(reset_instance_cooldowns),
        )
        .route(
            "/admin/provider-instances/{id}/endpoints/{endpoint_id}/probe",
            post(probe_instance_endpoint),
        )
        .route(
            "/admin/provider-instances/{id}/catalog",
            post(fetch_catalog),
        )
        // BERKELIUM_V1 D10(第九十四次业主令⑩):恢复「获取列表 → 勾选添加 →
        // 清理不存在」三件套(TOPAZ D4 + STRONTIUM 令⑧ 语义,经 RADON 重铸未随迁)。
        .route(
            "/admin/provider-instances/{id}/catalog/preview",
            get(preview_catalog),
        )
        .route(
            "/admin/provider-instances/{id}/catalog/bind",
            post(bind_catalog),
        )
        .route(
            "/admin/provider-instances/{id}/catalog/cleanup",
            post(cleanup_catalog),
        )
        .route(
            "/admin/provider-instances/{id}/models",
            get(list_instance_models).post(create_instance_model),
        )
        .route("/admin/instance-models", get(list_all_instance_models))
        .route(
            "/admin/instance-models/{id}",
            patch(update_instance_model).delete(delete_instance_model),
        )
        .route(
            "/admin/instance-models/{id}/references",
            get(list_instance_model_references),
        )
        // CALIFORNIUM_V1 D2(CF-05):批量启停/改价(单事务 set-based)
        .route("/admin/instance-models/batch", post(batch_instance_models))
}

pub(crate) fn instance_not_found_public() -> GatewayError {
    instance_not_found()
}

fn instance_not_found() -> GatewayError {
    GatewayError::new(
        StatusCode::NOT_FOUND,
        hermes_router_platform::error::ApiError::new(
            "provider instance not found",
            hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
        )
        .with_code("provider_instance_not_found"),
    )
}

fn driver_manifest(
    app: &BusinessState,
    name: &str,
) -> Result<&'static hermes_core_drivers::DriverManifest, GatewayError> {
    app.registry.manifest_of(name).ok_or_else(|| {
        GatewayError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            hermes_router_platform::error::ApiError::new(
                format!("driver '{name}' is not registered"),
                hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
            )
            .with_code("instance_driver_unknown"),
        )
    })
}

/// COPERNICIUM_V1 S03(G10-T1,令⑭/V248):实例驱动图标键解析(驱动 → manifest 声明)。
/// 出参随行自带(V52 行数据自证 —— 禁前端反查驱动字典补位;与 THALLIUM D6.1
/// `channel_vendor_icon` 范式同构)。未注册名 = None(前端兜底项目图标);
/// 静态注册表解析,与 boot 装配同源,零 app 状态依赖。
fn driver_icon_key(driver_name: &str) -> Option<String> {
    hermes_core_drivers::registrations()
        .find(|r| r.manifest.name == driver_name)
        .and_then(|r| r.manifest.icon_key)
        .map(str::to_string)
}

fn parse_protocols(
    manifest: &hermes_core_drivers::DriverManifest,
    raw: Option<&Vec<String>>,
) -> Result<String, GatewayError> {
    let supported: Vec<&str> = manifest.protocols.iter().map(|p| p.as_str()).collect();
    let list = match raw {
        Some(list) if !list.is_empty() => list.clone(),
        _ => supported.iter().map(|s| (*s).to_string()).collect(),
    };
    let mut out = Vec::with_capacity(list.len());
    for p in list {
        if !supported.contains(&p.as_str()) {
            return Err(GatewayError::bad_request(&format!(
                "protocol '{p}' is not supported by driver '{}'",
                manifest.name
            ))
            .with_code("invalid_protocol"));
        }
        out.push(p);
    }
    Ok(serde_json::to_string(&out).unwrap_or_else(|_| "[]".into()))
}

/// 接入点提交项 → 种子(校验单点:绝对 http(s)、尾斜杠归一、协议闭集、去重)。
fn endpoint_seeds(
    manifest: &hermes_core_drivers::DriverManifest,
    items: &[EndpointRequest],
    built_in: &std::collections::HashSet<String>,
) -> Result<Vec<provider_instances::EndpointSeed>, GatewayError> {
    let mut out: Vec<provider_instances::EndpointSeed> = Vec::with_capacity(items.len());
    for item in items {
        let url = validate_base_url(&item.base_url)?;
        if out.iter().any(|seed| seed.base_url == url) {
            return Err(GatewayError::bad_request(&format!(
                "endpoint '{url}' is duplicated in this request"
            ))
            .with_code("endpoints_conflict_base_url"));
        }
        let protocols = match item.protocols.as_deref() {
            Some(list) if !list.is_empty() => {
                Some(parse_protocols(manifest, Some(&list.to_vec()))?)
            }
            _ => None,
        };
        out.push(provider_instances::EndpointSeed {
            built_in: built_in.contains(&url),
            base_url: url,
            protocols,
            is_active: item.is_active.unwrap_or(true),
        });
    }
    Ok(out)
}

/// 整表替换前的护栏:≥1 条启用(**业主令⑤:多 BaseURL 不等于可全停**)。
/// PROTACTINIUM_V1 D2(令②):「内置行不得消失/改址」腿退役 —— 内置行 = 种子
/// 数据,与手工行同权;渠道级「≥1 启用」守卫保留(对全部行生效)。
fn guard_endpoints(seeds: &[provider_instances::EndpointSeed]) -> Result<(), GatewayError> {
    if seeds.is_empty() {
        return Err(
            GatewayError::bad_request("at least one endpoint is required")
                .with_code("instance_base_url_required"),
        );
    }
    if !seeds.iter().any(|s| s.is_active) {
        return Err(
            GatewayError::conflict("at least one endpoint must stay enabled")
                .with_code("builtin_endpoint_last_active"),
        );
    }
    Ok(())
}

/// OGANESSON_V1 T4.1(F3):代理指令 —— 配置里出现/清除 `proxy_url` 时据此
/// 写入加密列(密文/脱敏回显);`Keep` = 本次补丁未触碰代理。
enum ProxyUpdate {
    Keep,
    Set(String),
    Clear,
}

fn validate_config(
    manifest: &hermes_core_drivers::DriverManifest,
    config: &Value,
) -> Result<(String, ProxyUpdate), GatewayError> {
    let Some(obj) = config.as_object() else {
        return Err(GatewayError::bad_request("config must be a JSON object")
            .with_code("invalid_instance_config"));
    };
    crate::router::capacity::capacity_limits(config)?;
    let mut allowed: Vec<&str> = manifest.form_schema.iter().map(|f| f.key).collect();
    allowed.extend(hermes_core_routing::capacity::CAPACITY_KEYS);
    // UNHEXHEXIUM_V1 W6(令②):`website` 是底座保留键(驱动 form_schema 不再声明),
    // 必须显式放行;否则移除 custom 重复字段后所有驱动写官网都会 400。
    allowed.push("website");
    // FENCE_V2:安全围栏实例开关（全驱动保留键，布尔；默认关闭，显式 true 才启用）。
    allowed.push("security_fence");
    if let Some(raw) = obj.get("security_fence") {
        if !raw.is_boolean() {
            return Err(
                GatewayError::bad_request("config key 'security_fence' must be a boolean")
                    .with_code("invalid_instance_config"),
            );
        }
    }
    // UNBIQUADIUM_V1 D5(WO-122 令④):`website` = 底座保留键(官网参数,同
    // base_url「像 Base URL 一样的参数」业主口径,实例级自定义入口)。形态校验
    // 复用 `driver_website_invalid`(COPERNICIUM 注册行,写路径唯一遗留发射点;
    // 值将进凭证面外链 href,非 http(s) 一律拒 = 防 javascript: 注入)。
    if let Some(raw) = obj.get("website") {
        let raw = raw.as_str().ok_or_else(|| {
            GatewayError::bad_request("config key 'website' must be a string")
                .with_code("driver_website_invalid")
        })?;
        let trimmed = raw.trim();
        if !(trimmed.starts_with("https://") || trimmed.starts_with("http://"))
            || trimmed.len() > 512
        {
            return Err(GatewayError::bad_request(
                "config key 'website' must start with http:// or https:// and be at most 512 chars",
            )
            .with_code("driver_website_invalid"));
        }
    }
    // PROTACTINIUM_V1 D1(令①)读序兼容:凭证字段曾住配置面(如 provider-specific
    // `account_id`),存量实例保留为只读兜底(新值随用户凭证行走,调用期凭证值
    // 优先);新表单不再产生这些键(Q-11 A,零迁移)。
    allowed.extend(manifest.credential_schema.iter().map(|f| f.key));
    // BOHRIUM_V1 D5(令⑤,契约 §B1-4/V-BH4):`proxy_url` = 预留传输键 —— 仅当
    // 驱动声明位开启时可用(声明位关闭 = 400 `proxy_not_supported`,opencode
    // 指纹链禁代理的表达面);语法校验单源 = `drivers_trait::validate_proxy_url`。
    if let Some(raw) = obj.get("proxy_url") {
        // null / 空串 = 清除代理(合法);非空才要求驱动声明位与 URL 校验。
        if !raw.is_null() {
            if !manifest.egress_proxy_allowed {
                return Err(GatewayError::bad_request(&format!(
                    "driver '{}' does not support egress proxy (egress_proxy_allowed=false)",
                    manifest.name
                ))
                .with_code("proxy_not_supported"));
            }
            let raw = raw.as_str().ok_or_else(|| {
                GatewayError::bad_request("config key 'proxy_url' must be a string")
                    .with_code("proxy_url_invalid")
            })?;
            if !raw.trim().is_empty() {
                hermes_core_drivers::validate_proxy_url(raw).map_err(|e| {
                    GatewayError::bad_request(&e.to_string()).with_code("proxy_url_invalid")
                })?;
            }
        }
    }
    if let Some(key) = obj
        .keys()
        .find(|k| !allowed.contains(&k.as_str()) && k != &"proxy_url")
    {
        return Err(GatewayError::bad_request(&format!(
            "config key '{key}' is not declared by driver '{}'",
            manifest.name
        ))
        .with_code("invalid_instance_config"));
    }
    // T4.1:proxy_url 从 config 摘出(落加密列),不随 config 明文入库/回显。
    let proxy = match obj.get("proxy_url") {
        None => ProxyUpdate::Keep,
        Some(Value::Null) => ProxyUpdate::Clear,
        Some(Value::String(raw)) if raw.trim().is_empty() => ProxyUpdate::Clear,
        Some(Value::String(raw)) => ProxyUpdate::Set(raw.trim().to_string()),
        Some(_) => {
            return Err(
                GatewayError::bad_request("config key 'proxy_url' must be a string")
                    .with_code("proxy_url_invalid"),
            )
        }
    };
    let mut cleaned = obj.clone();
    cleaned.remove("proxy_url");
    Ok((
        serde_json::to_string(&Value::Object(cleaned)).unwrap_or_else(|_| "{}".into()),
        proxy,
    ))
}

/// 按 `ProxyUpdate` 写/清实例代理加密列并回读行(明文只在内存与密文之间流转)。
async fn apply_proxy_update(
    app: &BusinessState,
    row: provider_instances::ProviderInstanceRow,
    update: ProxyUpdate,
) -> Result<provider_instances::ProviderInstanceRow, GatewayError> {
    match update {
        ProxyUpdate::Keep => Ok(row),
        ProxyUpdate::Clear => {
            if row.proxy_url_cipher.is_none() && row.proxy_url_hint.is_empty() {
                return Ok(row);
            }
            provider_instances::set_proxy_secret(&app.pool, row.id, None, "").await?;
            provider_instances::find_by_id(&app.pool, row.id)
                .await?
                .ok_or_else(instance_not_found)
        }
        ProxyUpdate::Set(url) => {
            let master = app.master_secret.read().clone();
            if master.is_empty() {
                return Err(crate::api::admin::secret_unavailable_error());
            }
            let cipher = hermes_router_platform::crypto::instance_proxy_secret::encrypt(
                &master, row.id, &url,
            )
            .map_err(|_| crate::api::admin::secret_unavailable_error())?;
            let hint = hermes_core_drivers::proxy::proxy_hint(&url);
            provider_instances::set_proxy_secret(&app.pool, row.id, Some(&cipher), &hint).await?;
            provider_instances::find_by_id(&app.pool, row.id)
                .await?
                .ok_or_else(instance_not_found)
        }
    }
}

fn validate_base_url(raw: &str) -> Result<String, GatewayError> {
    let raw = raw.trim().trim_end_matches('/');
    let url = Url::parse(raw).map_err(|_| {
        GatewayError::bad_request("base_url must be an absolute URL")
            .with_code("instance_base_url_required")
    })?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err(
            GatewayError::bad_request("base_url must be http(s) with a host")
                .with_code("instance_base_url_required"),
        );
    }
    Ok(raw.to_string())
}

/// 显式业务 ID 归一:走同一 `slugify` 契约(小写/数字/连字符,≤32),
/// 归一后为空(= 纯非 ASCII 或非法字符)或已被占用 ⇒ 显式失败,禁静默改造。
async fn explicit_slug(app: &BusinessState, raw: &str) -> Result<String, GatewayError> {
    let slug = channels::slugify(raw);
    if slug.is_empty() {
        return Err(
            GatewayError::bad_request("instance id must contain ascii letters or digits")
                .with_code("invalid_instance_id"),
        );
    }
    if channels::slug_exists(&app.pool, &slug).await? {
        return Err(
            GatewayError::conflict("instance id already taken; choose another stable id")
                .with_code("instance_id_conflict"),
        );
    }
    Ok(slug)
}

async fn unique_slug(
    app: &BusinessState,
    display_name: &str,
    driver_name: &str,
) -> Result<String, GatewayError> {
    let base = {
        let s = channels::slugify(display_name);
        if s.is_empty() {
            channels::slugify(driver_name)
        } else {
            s
        }
    };
    let base = if base.is_empty() {
        "instance".to_string()
    } else {
        base
    };
    for n in 0..100 {
        let candidate = if n == 0 {
            base.clone()
        } else {
            format!("{base}-{n}")
        };
        if !channels::slug_exists(&app.pool, &candidate).await? {
            return Ok(candidate);
        }
    }
    Err(
        GatewayError::conflict("could not allocate a unique instance slug")
            .with_code("instance_slug_conflict"),
    )
}

async fn list_drivers(
    State(app): State<BusinessState>,
    _admin: AdminContext,
) -> Result<Json<Value>, GatewayError> {
    let oauth = hermes_core_drivers::upstream_oauth_registrations()
        .map(|r| {
            (
                r.provider.vendor().to_string(),
                json!({
                    "id": r.provider.id(),
                    "display_name": r.provider.display_name(),
                    "flows": r.provider.flows().iter().map(|f| f.as_str()).collect::<Vec<_>>(),
                    "sms_password_required": r.provider.sms_password_required(),
                }),
            )
        })
        .collect::<std::collections::HashMap<_, _>>();
    let mut out = Vec::new();
    for (name, manifest, caps) in app.registry.manifests() {
        let mut v = serde_json::to_value(manifest).unwrap_or_else(|_| json!({}));
        v["capabilities"] = json!({
            "list_models": caps.list_models,
            "query_balance": caps.query_balance,
        });
        // UNTRIOCTIUM T1(令⑦):UA 支持集(派生单点 = manifest.supported_ua_strategies;
        // 呈现/校验面按此渲染,渠道 UA 编辑仅四值闭集内可选)。
        v["supported_ua_strategies"] = json!(manifest
            .supported_ua_strategies()
            .iter()
            .map(|s| serde_json::to_value(s).unwrap_or(Value::Null))
            .collect::<Vec<_>>());
        // 2026-12-12 业主令③:缺省档随驱动下发(前端不再按数组首项猜)。
        v["default_ua_strategy"] = json!(manifest.default_ua_strategy().as_str());
        // WO-156 D8:自管 TLS 的驱动(false)⇒ 前端开关置灰,写路径拒 false。
        v["tls_verify_supported"] = json!(manifest
            .transport
            .map(|t| t.tls_verify_supported)
            .unwrap_or(true));
        let driver = app.registry.driver_for(&name);
        v["default_base_url"] = json!(driver.as_ref().and_then(|d| d.default_base_url()));
        v["catalog_source"] = json!(driver.as_ref().map(|d| d.catalog_source()));
        // UNQUADNILIUM_V1 令②:领取额度能力位(驱动 supports_claim 单源;
        // 前端按此渲染「领取额度」按钮 —— 诚实纪律 V192,禁伪装支持)。
        if let Some(d) = driver.as_ref() {
            if let Some(caps_obj) = v.get_mut("capabilities") {
                caps_obj["claim_quota"] = json!(d.supports_claim());
            }
        }
        // RADIUM_V1 D5：驱动自带五语资源原文（未注册 = null ⇒ 前端回落 manifest 原文）。
        v["i18n"] = json!(hermes_core_drivers::driver_i18n(&name));
        v["accepts_paste_credentials"] = json!(manifest.accepts_paste_credentials());
        // FERMIUM_V1 D7(业主令⑧):提交类型声明(结构化;与 serde 的 wire 名数组
        // 并行 —— 逐项 kind + 手贴/铸造位,管理端类型感知创建面的呈现单源)。
        v["credential_acquisition_detail"] = json!(manifest
            .credential_acquisition
            .iter()
            .map(|a| json!({ "kind": a.kind(), "paste": a.is_paste(), "minted": a.is_minted() }))
            .collect::<Vec<_>>());
        // ACTINIUM_V1 D2:实例默认参数集(文本/开关/勾选全部来自声明)——
        // 新建界面零策略字面量,前端只消费本字段(业主令⑤「内置不是硬编码」)。
        // URANIUM_V1 D2(业主第九十一次令②):底座缺省地址并入默认参数集(预填单源)。
        v["defaults"] = json!(manifest.with_base_url_fallback(
            manifest.defaults(),
            driver.as_ref().and_then(|d| d.default_base_url()),
        ));
        v["oauth"] = oauth.get(&name).cloned().unwrap_or(Value::Null);
        out.push(v);
    }
    // T9(2026-12-15 令⑨):目录 = 运行时 registry;DB 中已有实例引用了未链接的驱动
    // (二进制未带该 bundle 或驱动已改名)时**显式上报**,不再静默消失。
    let linked: std::collections::HashSet<&str> = out
        .iter()
        .filter_map(|v| v.get("name").and_then(Value::as_str))
        .collect();
    let unlinked: Vec<String> = sqlx::query_scalar::<_, String>(
        "SELECT DISTINCT driver_name FROM provider_instances ORDER BY driver_name",
    )
    .fetch_all(&app.pool)
    .await?
    .into_iter()
    .filter(|name| !linked.contains(name.as_str()))
    .collect();
    if !unlinked.is_empty() {
        tracing::warn!(
            ?unlinked,
            "provider instances reference drivers not linked in this binary"
        );
    }
    Ok(Json(json!({
        "drivers": out,
        "total": out.len(),
        "unlinked_drivers": unlinked,
    })))
}

/// COPERNICIUM_V1 S02(G1-T2,令⑰;UNBIQUADIUM_V1 D5/WO-122 令④ 改判两源):
/// 驱动官网**解析单源**。优先级 = 实例 `config.website`(底座保留键 ——
/// validate_config 共享保留键集放行,同 `base_url`/`proxy_url` 语义,零厂商名
/// 感知 FND-5)> manifest 内置 > None;空值各层防御性跳层。管理端覆写注册表
/// (settings KV `driver_website_<name>` + `PUT /admin/provider-drivers/
/// websites`)随 WO-122 令④ 退役 —— 业主管定「官网只是驱动的类 Base URL
/// 参数,设置页覆写属理解错位」。
pub fn resolve_driver_website(
    manifest_website: Option<&str>,
    instance_config: &serde_json::Value,
) -> Option<String> {
    if let Some(v) = instance_config.get("website").and_then(Value::as_str) {
        let v = v.trim();
        if !v.is_empty() {
            return Some(v.to_string());
        }
    }
    manifest_website.map(str::to_string)
}

#[derive(Debug, Default, Deserialize)]
struct InstanceQuery {
    page: Option<i64>,
    page_size: Option<i64>,
    /// WO-118 令⑦:按驱动筛选实例(driver_name 等值;缺省 = 不过滤)。
    driver: Option<String>,
}

fn endpoint_json(e: &crate::db::channel_endpoints::ChannelEndpointRow) -> Value {
    json!({
        "id": e.id,
        "base_url": e.base_url,
        "priority": e.priority,
        "is_active": e.is_active(),
        "protocols": e.protocols_vec(),
        "built_in": e.is_builtin(),
    })
}

/// UNBIQUADIUM_V1 D5(WO-122 令④):实例生效官网(解析单源 = `resolve_driver_
/// website`:实例 config.website > 驱动 manifest 内置)。凭证提交面「前往官网
/// 创建凭证」一键跳转的数据源(管理/用户两面同源)。
fn driver_website_for(
    app: &BusinessState,
    row: &provider_instances::ProviderInstanceRow,
) -> Option<String> {
    let manifest = app.registry.manifest_of(&row.driver_name)?;
    resolve_driver_website(manifest.website, &row.config_json())
}

fn instance_json(
    app: &BusinessState,
    row: &provider_instances::ProviderInstanceRow,
    model_count: i64,
    credential_count: i64,
    endpoints: Vec<Value>,
) -> Value {
    let ua_strategy = read_ua_strategy(
        app.registry.manifest_of(&row.driver_name),
        &row.user_agent_strategy,
    );
    // 渠道 UA 只在 custom 档生效;其它档回显空串(避免展示被忽略的旧值)。
    let user_agent = if ua_strategy == "custom" {
        row.user_agent.clone()
    } else {
        String::new()
    };
    json!({
        // DUBNIUM_V1 D4(令④):`id` 值 = 专业 ID(`pi_<uuidv7>`;一次性换轨,
        // 旧自增 int 不再外出 —— Path/Body 同轨)。
        "id": row.instance_uid,
        "slug": row.slug,
        "display_name": row.display_name,
        "driver_name": row.driver_name,
        // WO-120 令⑪:图标键随行自带(与用户 DTO 同源 = `driver_icon_key`)。
        // 缺列正是「凭证面板筛选下拉恒落站点 favicon」的根因:前端 i.icon_key
        // 恒 undefined ⇒ BrandIcon 回落 /icon.svg 冒充品牌图标。
        "icon_key": driver_icon_key(&row.driver_name),
        // LAWRENCIUM_V1 D1(令①):执行腿是内部实现细节 —— 实例身份只有 id,
        // DTO 不再下发第二数字身份(channel_id)。
        // CALIFORNIUM_V1 D7(CF-18①):快照列已退役 —— 读面单源 = 首个启用接入点行
        // (派生自本函数已装载的接入点集;wire 契约字段保留,零破坏)
        "base_url": endpoints
            .iter()
            .find(|e| e["is_active"] == serde_json::Value::Bool(true))
            .or_else(|| endpoints.first())
            .and_then(|e| e["base_url"].as_str())
            .unwrap_or_default(),
        "protocols": row.protocols_set(),
        "config": row.config_json(),
        // OGANESSON_V1 T4.1(F3):代理只回显脱敏 hint(scheme://host:port),
        // 明文只能经 reveal 端点按审计取出;config 内不再含 proxy_url。
        "proxy_url_hint": row.proxy_url_hint,
        "has_proxy_url": row.proxy_url_cipher.is_some(),
        // UNBIQUADIUM_V1 D5(令④):生效官网随实例下发(一键跳官网创建凭证)。
        "website": driver_website_for(app, row),
        "is_active": row.is_active(),
        "is_public": row.is_public(),
        // WO-156:实例传输/UA 声明(前端唯一来源)
        "tls_verify": row.tls_verify(),
        "user_agent_strategy": ua_strategy,
        "user_agent": user_agent,
        "credential_policy": if row.credential_policy.is_empty() { "rotate" } else { row.credential_policy.as_str() },
        "model_count": model_count,
        "credential_count": credential_count,
        "endpoints": endpoints,
        "created_at": row.created_at,
        "updated_at": row.updated_at,
    })
}

async fn instance_public(
    app: &BusinessState,
    row: &provider_instances::ProviderInstanceRow,
) -> Result<Value, GatewayError> {
    let models = provider_instances::list_models(&app.pool, row.id).await?;
    let credentials = provider_instances::credential_counts(&app.pool).await?;
    let endpoints = provider_instances::endpoints(&app.pool, row.channel_id)
        .await?
        .iter()
        .map(endpoint_json)
        .collect();
    let mut payload = instance_json(
        app,
        row,
        models.len() as i64,
        credentials.get(&row.id).copied().unwrap_or(0),
        endpoints,
    );
    if let Some(obj) = payload.as_object_mut() {
        obj.insert(
            "guardrail_policy_ids".into(),
            serde_json::json!(crate::db::guardrail::instance_policy_ids(&app.pool, row.id).await?),
        );
    }
    Ok(payload)
}

async fn list_instances(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Query(q): Query<InstanceQuery>,
) -> Result<Json<Value>, GatewayError> {
    let list_q = ListPageQuery {
        page: q.page,
        page_size: q.page_size,
        channel_id: None,
        q: None,
        vendor: None,
    };
    let (limit, offset, page, page_size) =
        crate::api::params::page_window(&app.gateway_settings.load(), &list_q);
    let (rows, total) =
        provider_instances::list_paged(&app.pool, q.driver.as_deref(), limit, offset).await?;
    // RADON_V1 D5:逐实例模型数/凭证数各一条 GROUP BY,列表页零 N+1。
    let model_counts = provider_instances::model_counts(&app.pool).await?;
    let credential_counts = provider_instances::credential_counts(&app.pool).await?;
    // ACTINIUM_V1 D3:接入点一次全表读取后按 channel 分组(列表页零 N+1)。
    let mut endpoints_by_channel: std::collections::HashMap<i64, Vec<Value>> =
        std::collections::HashMap::new();
    let channel_ids: Vec<i64> = rows.iter().map(|row| row.channel_id).collect();
    for row in provider_instances::endpoints_for_channels(&app.pool, &channel_ids).await? {
        endpoints_by_channel
            .entry(row.channel_id)
            .or_default()
            .push(endpoint_json(&row));
    }
    let out: Vec<Value> = rows
        .iter()
        .map(|row| {
            instance_json(
                &app,
                row,
                model_counts.get(&row.id).copied().unwrap_or(0),
                credential_counts.get(&row.id).copied().unwrap_or(0),
                endpoints_by_channel
                    .get(&row.channel_id)
                    .cloned()
                    .unwrap_or_default(),
            )
        })
        .collect();
    Ok(Json(json!({
        "provider_instances": out,
        "total": total,
        "page": page,
        "page_size": page_size,
    })))
}

/// 接入点提交项(ACTINIUM_V1 D4:**序 = 优先级序**;整表替换语义)。
#[derive(Debug, Clone, Deserialize)]
struct EndpointRequest {
    base_url: String,
    /// 协议作用域(None = 不限;`[]` 与 None 同义)
    #[serde(default)]
    protocols: Option<Vec<String>>,
    #[serde(default)]
    is_active: Option<bool>,
}

/// WO-156 D8:实例 TLS 证书校验解析(默认开;自管 TLS 的驱动拒 false)。
fn resolve_tls_verify(
    manifest: &'static hermes_core_drivers::DriverManifest,
    requested: Option<bool>,
) -> Result<bool, GatewayError> {
    let verify = requested.unwrap_or(true);
    let transport = manifest.transport.copied().unwrap_or_default();
    if !verify && !transport.tls_verify_supported {
        return Err(GatewayError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            hermes_router_platform::error::ApiError::new(
                "this driver manages TLS itself; certificate verification cannot be disabled",
                hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
            )
            .with_code("tls_verify_unsupported"),
        ));
    }
    Ok(verify)
}

/// 2026-12-12 业主令③:实例 UA 策略解析（缺省 = manifest.default_ua_strategy()；
/// 未支持档 fail-closed）。四个 wire 值只在 `UaStrategy` 单源解析。
fn resolve_ua_strategy(
    manifest: &'static hermes_core_drivers::DriverManifest,
    requested: Option<&str>,
    custom: Option<&str>,
) -> Result<(String, String), GatewayError> {
    use hermes_core_drivers::UaStrategy;
    let supported = manifest.supported_ua_strategies();
    let fallback = manifest.default_ua_strategy();
    let raw = requested
        .map(str::trim)
        .unwrap_or_else(|| fallback.as_str());
    let parsed = UaStrategy::parse(raw).ok_or_else(|| {
        GatewayError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            hermes_router_platform::error::ApiError::new(
                "user_agent_strategy must be built_in, passthrough, gateway_default or custom",
                hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
            )
            .with_code("ua_strategy_unsupported"),
        )
    })?;
    if !supported.contains(&parsed) {
        return Err(GatewayError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            hermes_router_platform::error::ApiError::new(
                "this driver does not support the selected user_agent_strategy",
                hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
            )
            .with_code("ua_strategy_unsupported"),
        ));
    }
    let value = if parsed == UaStrategy::Custom {
        let value = custom.map(str::trim).unwrap_or_default();
        if value.is_empty() || value.chars().count() > 256 {
            return Err(GatewayError::bad_request(
                "custom user_agent_strategy requires a non-empty user_agent (<=256 chars)",
            )
            .with_code("invalid_user_agent"));
        }
        value.to_string()
    } else {
        String::new()
    };
    Ok((parsed.as_str().to_string(), value))
}

/// 读期兼容：旧 openapi 无内置 UA 的行把 `built_in` 视为 `gateway_default`
/// （行为等价，词面归一）；有内置 UA / Locked 的行原样保留。
fn read_ua_strategy(
    manifest: Option<&'static hermes_core_drivers::DriverManifest>,
    raw: &str,
) -> String {
    use hermes_core_drivers::UserAgentPolicy;
    let Some(m) = manifest else {
        return raw.to_string();
    };
    if raw == "built_in"
        && m.builtin_user_agent().is_none()
        && !matches!(m.user_agent_policy, UserAgentPolicy::Locked { .. })
    {
        "gateway_default".to_string()
    } else {
        raw.to_string()
    }
}

#[derive(Debug, Deserialize)]
struct CreateInstanceRequest {
    display_name: String,
    /// 第一百一十九次业主令⑥:实例**业务 ID**(路由/映射命名空间 `id/上游模型`)。
    /// 缺省 = 兼容旧调用方,按显示名派生(UI 恒必填);显式给出则原样使用,
    /// 冲突 409 `instance_id_conflict`(禁静默改名)。
    #[serde(default)]
    id: Option<String>,
    driver_name: String,
    /// 兼容位(创建时作为「仅一条接入点」的兜底;有 endpoints ⇒ 忽略)
    #[serde(default)]
    base_url: Option<String>,
    #[serde(default)]
    protocols: Option<Vec<String>>,
    #[serde(default)]
    config: Option<Value>,
    #[serde(default)]
    is_active: Option<bool>,
    /// AMERICIUM_V1 D8:实例级接收新凭证开关(缺省 true)
    #[serde(default)]
    is_public: Option<bool>,
    /// ACTINIUM_V1 D4:接入点集合(空/缺省 ⇒ 按驱动声明种入内置接入点)
    #[serde(default)]
    endpoints: Option<Vec<EndpointRequest>>,
    /// WO-156 D8:上游 TLS 证书校验(缺省 true)
    #[serde(default)]
    tls_verify: Option<bool>,
    /// WO-156 D9:UA 策略(UNHEXBIUM W9:openapi 缺省 gateway_default;Locked 缺省 built_in)
    #[serde(default)]
    user_agent_strategy: Option<String>,
    /// WO-156 D9:custom 策略值
    #[serde(default)]
    user_agent: Option<String>,
    #[serde(default)]
    credential_policy: Option<String>,
    /// 安全护栏策略选择（null/缺省 = 不选策略；不是全局开关）。
    #[serde(default)]
    guardrail_policy_ids: Option<Vec<i64>>,
}

async fn set_guardrail_policies(
    app: &BusinessState,
    instance_id: i64,
    ids: &[i64],
) -> Result<(), GatewayError> {
    for id in ids {
        if crate::db::guardrail::get_policy(&app.pool, *id)
            .await?
            .is_none()
        {
            return Err(
                GatewayError::bad_request("unknown guardrail policy").with_code("invalid_config")
            );
        }
    }
    crate::db::guardrail::set_instance_policies(&app.pool, instance_id, ids).await?;
    Ok(())
}

async fn create_instance(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Json(body): Json<CreateInstanceRequest>,
) -> Result<Response, GatewayError> {
    let display_name = body.display_name.trim();
    if display_name.is_empty() || display_name.chars().count() > 128 {
        return Err(GatewayError::bad_request(
            "display_name is required (<=128 chars)",
        ));
    }
    let manifest = driver_manifest(&app, body.driver_name.trim())?;
    let tls_verify = resolve_tls_verify(manifest, body.tls_verify)?;
    let credential_policy = body
        .credential_policy
        .as_deref()
        .map(super::admin::credential_policy_kind)
        .transpose()?;
    let (ua_strategy, user_agent) = resolve_ua_strategy(
        manifest,
        body.user_agent_strategy.as_deref(),
        body.user_agent.as_deref(),
    )?;
    // URANIUM_V1 D2(业主第九十一次令②):API 直建缺省 config 落声明默认(与前端 schemaDefaults 同源)
    let (config, proxy) = validate_config(
        manifest,
        &body
            .config
            .unwrap_or_else(|| manifest.default_vendor_config()),
    )?;
    // ACTINIUM_V1 D3/D4(令⑤):接入点三源,优先级 = 显式提交 > 驱动声明 > 单值兼容位。
    let config_value: Value = serde_json::from_str(&config).unwrap_or_else(|_| json!({}));
    // URANIUM_V1 D2(业主第九十一次令②):底座缺省地址并入种子派生(免手填;API 直建同律)
    let defaults = manifest.with_base_url_fallback(
        manifest.defaults_for(&config_value),
        app.registry
            .driver_for_instance(manifest.name, tls_verify)
            .as_ref()
            .and_then(|d| d.default_base_url()),
    );
    let mut builtin_urls: std::collections::HashSet<String> = std::collections::HashSet::new();
    let items: Vec<EndpointRequest> = match body.endpoints.as_deref() {
        Some(list) if !list.is_empty() => list.to_vec(),
        _ if !defaults.endpoints.is_empty() => {
            builtin_urls = defaults.endpoints.iter().map(|e| e.url.clone()).collect();
            defaults
                .endpoints
                .iter()
                .map(|e| EndpointRequest {
                    base_url: e.url.clone(),
                    protocols: Some(
                        e.protocols
                            .iter()
                            .map(|p| (*p).to_string())
                            .collect::<Vec<_>>(),
                    ),
                    is_active: Some(e.enabled),
                })
                .collect()
        }
        _ => match body
            .base_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(raw) => vec![EndpointRequest {
                base_url: raw.to_string(),
                protocols: None,
                is_active: Some(true),
            }],
            None => {
                return Err(GatewayError::new(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    hermes_router_platform::error::ApiError::new(
                        "base_url is required for this driver",
                        hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
                    )
                    .with_code("instance_base_url_required"),
                ));
            }
        },
    };
    let seeds = endpoint_seeds(manifest, &items, &builtin_urls)?;
    guard_endpoints(&seeds)?;
    let protocols = parse_protocols(manifest, body.protocols.as_ref())?;

    let slug = match body.id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => explicit_slug(&app, raw).await?,
        None => unique_slug(&app, display_name, manifest.name).await?,
    };
    // CALIFORNIUM_V1 D3(令③ / CF-10):内置清单创建即种子化(Track A;
    // 快照自此只作数据源,永不出现在「获取」路径上)。
    let seed_model_ids: Vec<&str> = app
        .registry
        .driver_for_instance(manifest.name, tls_verify)
        .as_ref()
        .and_then(|d| d.catalog_snapshot())
        .map(|names| names.to_vec())
        .unwrap_or_default();
    let (row, seeded) = provider_instances::create_with_seed(
        &app.pool,
        &provider_instances::ProviderInstanceInsert {
            slug: &slug,
            display_name,
            driver_name: manifest.name,
            protocols: &protocols,
            config: &config,
            is_active: body.is_active.unwrap_or(defaults.enabled),
            is_public: body.is_public.unwrap_or(true),
            endpoints: &seeds,
            tls_verify,
            user_agent_strategy: &ua_strategy,
            user_agent: &user_agent,
            credential_policy,
        },
        &seed_model_ids,
    )
    .await?;
    let row = apply_proxy_update(&app, row, proxy).await?;
    if let Some(ids) = body.guardrail_policy_ids.as_deref() {
        set_guardrail_policies(&app, row.id, ids).await?;
    }
    if seeded > 0 {
        tracing::info!(
            instance = row.id,
            driver = manifest.name,
            seeded,
            "builtin catalog seeded into instance models (Track A)"
        );
    }
    // 信封律(TY-03):恰一顶层键 —— 种子计数由 provider_instance.model_count 承载
    // (instance_public 从实例模型表实时统计,种子行即时可见)。
    Ok((
        StatusCode::CREATED,
        Json(json!({ "provider_instance": instance_public(&app, &row).await? })),
    )
        .into_response())
}

/// OGANESSON_V1 T4.1:`GET /admin/provider-instances/{id}/proxy-url/reveal` ——
/// 解密并返回实例出网代理明文(无代理 = null);审计留痕。
async fn reveal_instance_proxy(
    State(app): State<BusinessState>,
    admin: AdminContext,
    ip: hermes_router_http_auth::ClientIp,
    Path(uid): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    let row = provider_instances::find_by_uid(&app.pool, &uid)
        .await?
        .ok_or_else(instance_not_found)?;
    let Some(cipher) = row.proxy_url_cipher.as_deref() else {
        return Ok(Json(json!({ "proxy_url": null })));
    };
    let master = app.master_secret.read().clone();
    if master.is_empty() {
        return Err(crate::api::admin::secret_unavailable_error());
    }
    let plain =
        hermes_router_platform::crypto::instance_proxy_secret::decrypt(&master, row.id, cipher)
            .map_err(|_| crate::api::admin::secret_unavailable_error())?;
    tracing::info!(instance_id = row.id, "provider instance proxy revealed");
    if let Err(e) = hermes_router_account::admin_events::record(
        &app.pool,
        &admin.0.user_id,
        "GET",
        &format!(
            "/admin/provider-instances/{}/proxy-url/reveal",
            row.instance_uid
        ),
        &ip.0,
    )
    .await
    {
        tracing::error!(error = %e, instance_id = row.id, "instance proxy reveal audit failed");
    }
    Ok(Json(json!({ "proxy_url": plain })))
}

async fn get_instance(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(uid): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    let row = provider_instances::find_by_uid(&app.pool, &uid)
        .await?
        .ok_or_else(instance_not_found)?;
    Ok(Json(
        json!({ "provider_instance": instance_public(&app, &row).await? }),
    ))
}

#[derive(Debug, Deserialize)]
struct UpdateInstanceRequest {
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    driver_name: Option<String>,
    /// UNQUADNILIUM_V1 令⑤:业务标志位 slug 可编辑(None/空 = 保留现状)。
    /// 锚点恒为派生唯一 id `instance_uid`,slug 仅作展示/命名空间标志。
    /// WO-152 令⑤:兼容旧客户端以创建字段名 `id` 提交更新 —— 未加 alias 时
    /// serde 静默丢弃该键,保存成为无声 no-op(前端已改发 `slug`)。
    #[serde(default, alias = "id")]
    slug: Option<String>,
    /// 退役位(ACTINIUM_V1 D3):接入地址唯一写路径 = `endpoints`;携带本字段 ⇒ 400
    /// `endpoints_update_unsupported`(**显式失败**,禁静默 no-op —— 旧形态的
    /// 「改了详情页不再变」正是静默丢弃造成的假写面)。
    #[serde(default)]
    base_url: Option<String>,
    /// ACTINIUM_V1 D4:接入点整表替换(None = 保留现状)
    #[serde(default)]
    endpoints: Option<Vec<EndpointRequest>>,
    #[serde(default)]
    protocols: Option<Vec<String>>,
    #[serde(default)]
    config: Option<Value>,
    #[serde(default)]
    is_active: Option<bool>,
    /// AMERICIUM_V1 D8:实例级接收新凭证开关(None = 保留现状)
    #[serde(default)]
    is_public: Option<bool>,
    /// WO-156 D8:TLS 证书校验(None = 保留现状)
    #[serde(default)]
    tls_verify: Option<bool>,
    /// WO-156 D9:UA 策略(None = 保留现状)
    #[serde(default)]
    user_agent_strategy: Option<String>,
    /// WO-156 D9:custom 策略值(None = 保留现状)
    #[serde(default)]
    user_agent: Option<String>,
    /// OGANESSON_V1 T3.5:凭证调度策略(`rotate` | `ordered` | `weighted`;None = 保留)
    #[serde(default)]
    credential_policy: Option<String>,
    #[serde(default)]
    guardrail_policy_ids: Option<Vec<i64>>,
}

async fn update_instance(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(uid): Path<String>,
    Json(body): Json<UpdateInstanceRequest>,
) -> Result<Json<Value>, GatewayError> {
    let current = provider_instances::find_by_uid(&app.pool, &uid)
        .await?
        .ok_or_else(instance_not_found)?;
    // FRANCIUM_V1 D8(令⑧):实例身份创建后不可变 —— 驱动 = 协议/鉴权/目录语义的根,
    // 换驱动等于换实例;模型与凭据挂在旧身份上会静默失配。
    if let Some(requested) = body.driver_name.as_deref() {
        if requested.trim() != current.driver_name {
            return Err(GatewayError::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                hermes_router_platform::error::ApiError::new(
                    "driver_name is immutable after creation",
                    hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
                )
                .with_code("instance_driver_immutable"),
            ));
        }
    }
    let driver_name = current.driver_name.clone();
    let manifest = driver_manifest(&app, driver_name.trim())?;
    let protocols = parse_protocols(manifest, body.protocols.as_ref())?;
    let (config, proxy) = match body.config {
        Some(c) => validate_config(manifest, &c)?,
        None => (current.config.clone(), ProxyUpdate::Keep),
    };
    // ACTINIUM_V1 D3(令⑤):`base_url` 入参退役 —— 单值字段无法表达接入点池。
    if body
        .base_url
        .as_deref()
        .is_some_and(|raw| !raw.trim().is_empty())
    {
        return Err(GatewayError::bad_request(
            "base_url is retired on provider update; submit `endpoints` instead",
        )
        .with_code("endpoints_update_unsupported"));
    }
    let endpoints = match body.endpoints.as_deref() {
        Some(items) => {
            let existing = provider_instances::endpoints(&app.pool, current.channel_id).await?;
            let builtin_urls: std::collections::HashSet<String> = existing
                .iter()
                .filter(|e| e.is_builtin())
                .map(|e| e.base_url.clone())
                .collect();
            let seeds = endpoint_seeds(manifest, items, &builtin_urls)?;
            guard_endpoints(&seeds)?;
            Some(seeds)
        }
        None => None,
    };
    // UNQUADNILIUM_V1 令⑤:slug 编辑 —— 校验契约与创建同源(slugify 归一 + 非空 +
    // 唯一,唯一性单源 = channels 表);与现值相同 = no-op。锚点 instance_uid 不变。
    let new_slug = match body
        .slug
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => {
            let slug = channels::slugify(raw);
            if slug.is_empty() {
                return Err(GatewayError::bad_request(
                    "instance id must contain ascii letters or digits",
                )
                .with_code("invalid_instance_id"));
            }
            if slug != current.slug && channels::slug_exists(&app.pool, &slug).await? {
                return Err(GatewayError::conflict(
                    "instance id already taken; choose another stable id",
                )
                .with_code("instance_id_conflict"));
            }
            Some(slug)
        }
        None => None,
    };
    if let Some(policy) = body.credential_policy.as_deref() {
        let kind = super::admin::credential_policy_kind(policy)?;
        channels::set_credential_policy(&app.pool, current.channel_id, kind).await?;
    }
    let tls_verify = match body.tls_verify {
        Some(v) => Some(resolve_tls_verify(manifest, Some(v))?),
        None => None,
    };
    // 旧 openapi 无内置 UA 的 `built_in` 读期归一为 gateway_default；有内置
    // UA 的驱动 `built_in` 是合法档，原样保留。
    let cur_strategy = read_ua_strategy(Some(manifest), &current.user_agent_strategy);
    let cur_ua = current.user_agent.clone();
    let ua = if body.user_agent_strategy.is_some() || body.user_agent.is_some() {
        Some(resolve_ua_strategy(
            manifest,
            body.user_agent_strategy
                .as_deref()
                .or(Some(cur_strategy.as_str())),
            body.user_agent.as_deref().or(Some(cur_ua.as_str())),
        )?)
    } else {
        None
    };
    let patch = provider_instances::ProviderInstancePatch {
        display_name: body.display_name.map(|s| s.trim().to_string()),
        slug: new_slug,
        driver_name: Some(manifest.name.to_string()),
        protocols: Some(protocols),
        config: Some(config),
        is_active: body.is_active,
        is_public: body.is_public,
        endpoints,
        tls_verify,
        user_agent_strategy: ua.as_ref().map(|(s, _)| s.clone()),
        user_agent: ua.map(|(_, v)| v),
    };
    let row = provider_instances::update(&app.pool, current.id, &patch)
        .await?
        .ok_or_else(instance_not_found)?;
    let row = apply_proxy_update(&app, row, proxy).await?;
    if let Some(ids) = body.guardrail_policy_ids.as_deref() {
        set_guardrail_policies(&app, row.id, ids).await?;
    }
    let limits = crate::router::capacity::capacity_limits(&row.config_json())?;
    app.invoker.update_capacity_limits(row.id, limits);
    for model_id in db::route_targets::virtual_models_for_instance(&app.pool, row.id).await? {
        let limit = db::route_targets::model_capacity_limit(&app.pool, model_id).await?;
        app.invoker.update_model_capacity_limit(model_id, limit);
    }
    Ok(Json(
        json!({ "provider_instance": instance_public(&app, &row).await? }),
    ))
}

/// UNBIOCTIUM 批5 令⑩:凭据冷却人工解除(管理面收口 —— 冷却此前仅自然到期、
/// 无管理位;本端点补齐「限制可管理」,不改变自动冷却/解除语义)。
async fn reset_instance_cooldowns(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(uid): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    let row = provider_instances::find_by_uid(&app.pool, &uid)
        .await?
        .ok_or_else(instance_not_found)?;
    app.invoker.clear_credential_cooldowns(row.id);
    app.invoker.reset_channel_health(row.channel_id);
    Ok(Json(json!({ "reset": true, "instance_id": row.id })))
}

/// ACTINIUM_V1 D4:实例接入点读面(单源 `channel_endpoints`;顺序 = 优先级序)。
async fn list_instance_endpoints(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(uid): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    let row = provider_instances::find_by_uid(&app.pool, &uid)
        .await?
        .ok_or_else(instance_not_found)?;
    let rows = provider_instances::endpoints(&app.pool, row.channel_id).await?;
    Ok(Json(json!({
        "provider_instance_id": row.instance_uid,
        "endpoints": rows.iter().map(endpoint_json).collect::<Vec<_>>(),
    })))
}

async fn delete_instance(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(uid): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    let row = provider_instances::find_by_uid(&app.pool, &uid)
        .await?
        .ok_or_else(instance_not_found)?;
    let id = row.id;
    // 业主令（2026-12-11 第二批）：**归属数据随实例一并删除**，不再要求人工解绑
    // (上游模型 → 路由腿 → 凭据 → 接入点 → 执行腿,单事务;`call_logs` 行与资金
    // 档案零丢失 —— FK SET NULL + 钱包域独立)。
    let (models, credentials) = provider_instances::count_dependents(&app.pool, id).await?;
    let routes = provider_instances::count_routes(&app.pool, id).await?;
    let deleted = provider_instances::delete(&app.pool, id).await?;
    Ok(Json(json!({
        "deleted": deleted,
        "routes_removed": routes,
        "models_removed": models,
        "credentials_removed": credentials,
    })))
}

async fn probe_instance(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(uid): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    let row = provider_instances::find_by_uid(&app.pool, &uid)
        .await?
        .ok_or_else(instance_not_found)?;
    let driver = app
        .registry
        .get_for(&row.driver_name, row.tls_verify())
        .or_else(|| app.registry.get_for("custom", row.tls_verify()))
        .ok_or_else(|| {
            GatewayError::bad_gateway("driver unavailable").with_code("driver_unavailable")
        })?;
    let credentials = channel_credentials::list_active(&app.pool, row.channel_id).await?;
    let Some(cred) = credentials.first() else {
        return Err(GatewayError::new(
            StatusCode::CONFLICT,
            hermes_router_platform::error::ApiError::new(
                "a credential is required before probing this instance",
                hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
            )
            .with_code("credential_required"),
        ));
    };
    // CALIFORNIUM_V1 D7:快照列退役 —— 探测基址 = 首个启用接入点(空池显式失败)
    let base_url = provider_instances::derived_base_url(&app.pool, row.channel_id)
        .await?
        .ok_or_else(|| {
            GatewayError::new(
                StatusCode::SERVICE_UNAVAILABLE,
                hermes_router_platform::error::ApiError::new(
                    "this instance has no active endpoint leg",
                    hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
                )
                .with_code("endpoint_leg_unavailable"),
            )
        })?;
    Ok(Json(run_probe(&app, &row, &driver, cred, &base_url).await?))
}

/// PROTACTINIUM_V1 D4(令⑤):实例级与**接入点级**探测共用一条核心(同合成律、
/// 同归一出口)。`base_url` 由调用方给(实例 = 派生快照;接入点 = 该行)。
async fn run_probe(
    app: &BusinessState,
    row: &provider_instances::ProviderInstanceRow,
    driver: &std::sync::Arc<dyn hermes_core_drivers::Driver>,
    cred: &crate::db::channel_credentials::ChannelCredentialRow,
    base_url_raw: &str,
) -> Result<serde_json::Value, GatewayError> {
    let driver_name = row.driver_name.clone();
    let manifest = driver.manifest();
    // PROTACTINIUM_V1 D1(令①):探测走与调用期同一条合成律 —— 凭证 oauth_meta
    // 中声明的凭证字段提升到根(凭证值优先),URL 模板占位按合成结果解析。
    let mut vendor_config = row.config_json();
    if let (Some(obj), Ok(meta)) = (
        vendor_config.as_object_mut(),
        serde_json::from_str::<serde_json::Value>(cred.oauth_meta.trim()),
    ) {
        if meta.is_object() {
            for key in manifest.credential_field_keys() {
                if let Some(v) = meta.get(key) {
                    obj.insert(key.to_string(), v.clone());
                }
            }
        }
    }
    let secret = app.master_secret.read().clone();
    let api_key = hermes_router_platform::crypto::credential_secret::decrypt(
        &secret,
        cred.id,
        &cred.key_cipher,
    )
    .map_err(|_| GatewayError::bad_gateway("credential decryption failed"))?;
    let mut channel_credential = hermes_core_drivers::ChannelCredential {
        proxy_url: None,
        base_url: if base_url_raw.contains('{') {
            hermes_core_drivers::resolve_url_template(base_url_raw, &vendor_config)
        } else {
            base_url_raw.to_string()
        },
        api_key,
        user_agent: String::new(),
        vendor_config,
        signing: None,
        envelope: None,
        response_envelope: None,
    };
    manifest.prepare_credential(&mut channel_credential);
    let started = std::time::Instant::now();
    match driver
        .validate(
            &channel_credential,
            &hermes_core_drivers::OutboundPolicy::default(),
        )
        .await
    {
        Ok(()) => Ok(json!({
            "ok": true,
            "driver_name": driver_name,
            "latency_ms": started.elapsed().as_millis() as i64,
        })),
        Err(e) => Ok(json!({
            "ok": false,
            "driver_name": driver_name,
            "latency_ms": started.elapsed().as_millis() as i64,
            "error": e.to_string(),
        })),
    }
}

/// PROTACTINIUM_V1 D4(令⑤):**接入点级连通测试** —— 指定接入点行探测
/// (`base_url` = 该行原值,模板占位按合成结果解析);凭证选择 = 平台引导凭据
/// 优先 → 任一活跃凭据 → 409 `credential_required`。
async fn probe_instance_endpoint(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path((id, endpoint_id)): Path<(i64, i64)>,
) -> Result<Json<Value>, GatewayError> {
    let row = provider_instances::find_by_id(&app.pool, id)
        .await?
        .ok_or_else(instance_not_found)?;
    let driver = app
        .registry
        .get_for(&row.driver_name, row.tls_verify())
        .or_else(|| app.registry.get_for("custom", row.tls_verify()))
        .ok_or_else(|| {
            GatewayError::bad_gateway("driver unavailable").with_code("driver_unavailable")
        })?;
    let endpoint = crate::db::channel_endpoints::find_by_id(&app.pool, row.channel_id, endpoint_id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    // 凭证选择:平台引导凭据优先 → 任一活跃凭据(Q-5 A)
    let cred = platform_credential_first(&app, row.id, row.channel_id).await?;
    Ok(Json(
        run_probe(&app, &row, &driver, &cred, &endpoint.base_url).await?,
    ))
}

/// PROTACTINIUM_V1 D4(令⑤)/ UNQUADUNIUM_V1 令⑭:探测凭证确定性选择。
/// 序 = 实例下**最新活跃**凭据 → 渠道任一活跃凭据 → 409(不再有平台优先分支)。
async fn platform_credential_first(
    app: &BusinessState,
    instance_id: i64,
    channel_id: i64,
) -> Result<crate::db::channel_credentials::ChannelCredentialRow, GatewayError> {
    let views = crate::db::provider_credentials::list_for_instance(&app.pool, instance_id).await?;
    let newest = views
        .iter()
        .find(|v| v.is_active == 1)
        .map(|v| v.channel_credential_id);
    if let Some(cid) = newest {
        if let Some(row) =
            crate::db::channel_credentials::find_by_id(&app.pool, channel_id, cid).await?
        {
            return Ok(row);
        }
    }
    let credentials = crate::db::channel_credentials::list_active(&app.pool, channel_id).await?;
    credentials.into_iter().next().ok_or_else(|| {
        GatewayError::new(
            StatusCode::CONFLICT,
            hermes_router_platform::error::ApiError::new(
                "a credential is required before probing this instance",
                hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
            )
            .with_code("credential_required"),
        )
    })
}

async fn fetch_catalog(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(uid): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    let channel = channel_of_instance_uid(&app, &uid).await?;
    let resolution = resolve_instance_catalog(&app, &channel).await?;
    let row = provider_instances::find_by_uid(&app.pool, &uid)
        .await?
        .ok_or_else(instance_not_found)?;
    let (created, updated) =
        provider_instances::upsert_models(&app.pool, row.id, &resolution.models).await?;
    Ok(Json(json!({
        "fetched": resolution.models.len(),
        "created": created,
        "updated": updated,
        "source": resolution.source,
        "degraded": resolution.degraded,
        "models": resolution.models,
    })))
}

/// 目录解析单源(FERMIUM_V1 D2/D3;令②③④)。
///
///  * `list_models = true` ⇒ 实时拉取(`invoker.list_channel_models`,多接入点
///    逐级尝试);失败且驱动声明内置快照 ⇒ **显式降级**——快照 + 原始稳定码
///    随响应返回(CALIFORNIUM CF-09「禁伪装」内核保留:`source = "snapshot"`
///    恒标注,前端降级呈现,清理差集只吃实时);
///  * `list_models = false` ⇒ 驱动快照即权威源（内置快照先例,令④「上游无
///    目录接口就内置模型」);无快照 ⇒ 维持 409 `catalog_unsupported`
///    (诚实 Unsupported,禁空目录伪装)。
struct CatalogResolution {
    models: Vec<hermes_core_drivers::UpstreamModel>,
    /// `"live"` = 实时目录;`"snapshot"` = 驱动内置快照(降级或权威)。
    source: &'static str,
    /// true = 实时拉取失败后以快照显式降级(`error` 必有);false = 快照即权威。
    degraded: bool,
    /// 降级时的原始错误(稳定码 + 文案),前端分词呈现。
    error: Option<(Option<String>, String)>,
}

fn snapshot_models(ids: &[&str]) -> Vec<hermes_core_drivers::UpstreamModel> {
    ids.iter()
        .map(|id| hermes_core_drivers::UpstreamModel {
            name: (*id).to_string(),
            display_name: None,
            context_window: None,
            max_output_tokens: None,
            supports_image: None,
            reasoning: None,
            price_input_per_1m_usd: None,
            price_output_per_1m_usd: None,
        })
        .collect()
}

async fn resolve_instance_catalog(
    app: &BusinessState,
    channel: &channels::ChannelRow,
) -> Result<CatalogResolution, GatewayError> {
    let driver = app
        .registry
        .get_for(channel.resolved_driver_name(), channel.tls_verify())
        .ok_or_else(|| {
            GatewayError::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                hermes_router_platform::error::ApiError::new(
                    format!(
                        "provider instance driver '{}' is not registered",
                        channel.resolved_driver_name()
                    ),
                    hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
                )
                .with_code("instance_driver_unknown"),
            )
        })?;
    if driver.capabilities().list_models {
        return match app.invoker.list_channel_models(channel).await {
            Ok(models) => Ok(CatalogResolution {
                models,
                source: "live",
                degraded: false,
                error: None,
            }),
            Err(e) => match driver.catalog_snapshot() {
                Some(snapshot) => Ok(CatalogResolution {
                    models: snapshot_models(snapshot),
                    source: "snapshot",
                    degraded: true,
                    error: Some((e.error.code.clone(), e.error.message.clone())),
                }),
                None => Err(e),
            },
        };
    }
    match driver.catalog_snapshot() {
        Some(snapshot) => Ok(CatalogResolution {
            models: snapshot_models(snapshot),
            source: "snapshot",
            degraded: false,
            error: None,
        }),
        None => Err(GatewayError::new(
            StatusCode::CONFLICT,
            hermes_router_platform::error::ApiError::new(
                "This vendor does not provide a model catalog; add upstream models manually.",
                hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
            )
            .with_code("catalog_unsupported"),
        )),
    }
}

/// 实例所属渠道(BERKELIUM D10:三端点共用同一装载,禁三份重复代码)。
async fn channel_of_instance(
    app: &BusinessState,
    id: i64,
) -> Result<crate::db::channels::ChannelRow, GatewayError> {
    let row = provider_instances::find_by_id(&app.pool, id)
        .await?
        .ok_or_else(instance_not_found)?;
    channels::find_by_id(&app.pool, row.channel_id)
        .await?
        .ok_or_else(instance_not_found)
}

/// DUBNIUM_V1 D4:按专业 ID 解执行腿(uid 解行 → 行内 channel_id)。
async fn channel_of_instance_uid(
    app: &BusinessState,
    uid: &str,
) -> Result<crate::db::channels::ChannelRow, GatewayError> {
    let row = provider_instances::find_by_uid(&app.pool, uid)
        .await?
        .ok_or_else(instance_not_found)?;
    channels::find_by_id(&app.pool, row.channel_id)
        .await?
        .ok_or_else(instance_not_found)
}

/// `GET /admin/provider-instances/{id}/catalog/preview`(BERKELIUM D10 / 令⑩):
/// 拉取上游目录但**不落库** —— 供「勾选添加」面板预览;`existing` = 已添加的
/// wire 锚集(前端置灰用),与本地行同源(local 单读)。
async fn preview_catalog(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(uid): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    let channel = channel_of_instance_uid(&app, &uid).await?;
    let resolution = resolve_instance_catalog(&app, &channel).await?;
    let row = provider_instances::find_by_uid(&app.pool, &uid)
        .await?
        .ok_or_else(instance_not_found)?;
    let local = provider_instances::list_models(&app.pool, row.id).await?;
    let existing: Vec<&str> = local.iter().map(|m| m.vendor_model_id.as_str()).collect();
    Ok(Json(json!({
        "models": resolution.models,
        "existing": existing,
        "source": resolution.source,
        "degraded": resolution.degraded,
        "error": resolution.error.map(|(code, message)| json!({
            "code": code,
            "message": message,
        })),
    })))
}

#[derive(Debug, Deserialize)]
struct BindCatalogRequest {
    /// 勾选的 wire 锚(上游真实模型名;空数组 = 400)
    vendor_model_ids: Vec<String>,
}

/// `POST /admin/provider-instances/{id}/catalog/bind`(BERKELIUM D10 / 令⑩):
/// **勾选添加** —— 只创建所选且本地尚不存在的行;已存在行零改写(价格/启用位
/// 归管理员,绑定动作不得静默覆盖)。返回 created / skipped_existing。
async fn bind_catalog(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(uid): Path<String>,
    Json(body): Json<BindCatalogRequest>,
) -> Result<Json<Value>, GatewayError> {
    let inst = provider_instances::find_by_uid(&app.pool, &uid)
        .await?
        .ok_or_else(instance_not_found)?;
    let id = inst.id;
    let selected: std::collections::HashSet<String> = body
        .vendor_model_ids
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if selected.is_empty() {
        return Err(
            GatewayError::bad_request("vendor_model_ids must contain at least one model")
                .with_code("invalid_catalog_bind"),
        );
    }
    let channel = channel_of_instance(&app, id).await?;
    // FERMIUM_V1 D2/D3:绑定走目录解析单源 —— 快照源(内置快照 / 降级档)
    // 下勾选内置模型 = 正道(导入快照 ⊆ 驱动自报真值);清理不在此列(只吃实时)。
    let resolution = resolve_instance_catalog(&app, &channel).await?;
    let local = provider_instances::list_models(&app.pool, id).await?;
    let existing: std::collections::HashSet<&str> =
        local.iter().map(|m| m.vendor_model_id.as_str()).collect();
    let picked: Vec<_> = resolution
        .models
        .iter()
        .filter(|m| selected.contains(&m.name) && !existing.contains(m.name.as_str()))
        .cloned()
        .collect();
    let fetched_known = resolution
        .models
        .iter()
        .filter(|m| selected.contains(&m.name))
        .count();
    let (created, _updated) = provider_instances::upsert_models(&app.pool, id, &picked).await?;
    Ok(Json(json!({
        "created": created,
        "skipped_existing": fetched_known as i64 - created,
        "skipped_unknown": selected.len() as i64 - fetched_known as i64,
        "source": resolution.source,
        "degraded": resolution.degraded,
    })))
}

#[derive(Debug, Deserialize)]
struct CleanupCatalogRequest {
    /// false(缺省)= 仅返回差集预检清单;true = 执行删除
    #[serde(default)]
    apply: bool,
}

/// `POST /admin/provider-instances/{id}/catalog/cleanup`(BERKELIUM D10 / 令⑩):
/// **清理不存在** —— 差集 = 本地有、上游无;`apply=false` 只回预检清单,
/// `apply=true` 删除全部 stale 行（业主令 2026-12-11 第二批：被路由引用的 stale
/// 行同样删除，级联删路由腿，平台模型保留）。
/// FERMIUM_V1 D2(令②):清理**只吃实时**(`list_channel_models` 直调)——
/// 快照不是上游存在的证据,拿快照算差集 = 误删;实时失败即失败(fail-closed),
/// 前端在快照源/降级态隐藏本动作。
async fn cleanup_catalog(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(uid): Path<String>,
    Json(body): Json<CleanupCatalogRequest>,
) -> Result<Json<Value>, GatewayError> {
    let channel = channel_of_instance_uid(&app, &uid).await?;
    let inst = provider_instances::find_by_uid(&app.pool, &uid)
        .await?
        .ok_or_else(instance_not_found)?;
    let id = inst.id;
    let upstream = app.invoker.list_channel_models(&channel).await?;
    let upstream_ids: std::collections::HashSet<&str> =
        upstream.iter().map(|m| m.name.as_str()).collect();
    let local = provider_instances::list_models(&app.pool, id).await?;
    let stale: Vec<_> = local
        .iter()
        .filter(|m| !upstream_ids.contains(m.vendor_model_id.as_str()))
        .collect();
    let mut deleted = 0i64;
    if body.apply {
        // CALIFORNIUM_V1 D2(CF-05):删除收单事务(逐条 pool 版 = N 次独立写锁窗;
        // many 版单事务内走同一级联单源,中途失败整体回滚零半态)。
        let ids: Vec<i64> = stale.iter().map(|m| m.id).collect();
        let (n, _routes) =
            crate::db::physical_models::delete_cascade_many_pool(&app.pool, &ids).await?;
        deleted = n as i64;
    }
    Ok(Json(json!({
        "stale": stale.iter().map(|m| m.vendor_model_id.clone()).collect::<Vec<_>>(),
        "deleted": deleted,
        "applied": body.apply,
    })))
}

/// FERMIUM_V1 D5(业主令⑥):列表参数 = 平台模型同档(`q` 模糊 + 服务端分页;
/// 扁平提取 —— flatten 陷阱在册,PhysicalModelsQuery 同判据)。
#[derive(Debug, Deserialize)]
struct InstanceModelsQuery {
    /// DUBNIUM_V1 D4:实例专业 ID(.Path/Query 同轨换 TEXT;`instance_id` 旧 int
    /// 形态退役 —— 传旧值即实例 404,零兼容)。
    #[serde(default)]
    instance_uid: Option<String>,
    #[serde(default)]
    page: Option<i64>,
    #[serde(default)]
    page_size: Option<i64>,
    #[serde(default)]
    q: Option<String>,
}

async fn list_all_instance_models(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Query(q): Query<InstanceModelsQuery>,
) -> Result<Json<Value>, GatewayError> {
    // FERMIUM_V1 D5(业主令⑥):平台模型同档 —— q 模糊 + 服务端分页(窗口钳制
    // 单源 `page_window`)。
    let (limit, offset, page, page_size) = crate::api::params::page_window(
        &app.gateway_settings.load(),
        &crate::api::params::ListPageQuery {
            page: q.page,
            page_size: q.page_size,
            channel_id: None,
            q: None,
            vendor: None,
        },
    );
    let instance_row_id = match q.instance_uid.as_deref() {
        Some(u) => provider_instances::find_by_uid(&app.pool, u)
            .await?
            .map(|r| r.id),
        None => None,
    };
    let (rows, total) = provider_instances::list_models_all_paged(
        &app.pool,
        instance_row_id,
        q.q.as_deref(),
        limit,
        offset,
    )
    .await?;
    let out: Vec<Value> = rows
        .iter()
        .map(|m| {
            // WO-120 令⑨:厂商归因 = 白名单注册表单源(不直调常量分类器)
            let (mv, mv_name) =
                hermes_router_usage_sqlite::vendor_registry::classify_with_name(&m.vendor_model_id);
            json!({
                "id": m.model_uid,
                "instance_id": m.instance_uid,
                "instance_slug": m.instance_slug,
                "instance_display_name": m.instance_display_name,
                "driver_name": m.driver_name,
                // COPERNICIUM_V1 S03(G10-T1,令⑭/V248):实例驱动图标键随行自带
                // (V52 行数据自证 —— 禁前端反查驱动字典补位;同 THALLIUM D6.1
                // `channel_vendor_icon` 范式)
                "instance_icon_key": driver_icon_key(&m.driver_name),
                "vendor_model_id": m.vendor_model_id,
                // NOBELIUM_V1 D4:模型图标归因随行自带(与平台模型同源分类器)
                "model_vendor": mv.as_ref(),
                "model_vendor_name": mv_name,
                "is_active": m.is_active != 0,
                "referenced_by": m.referenced_by,
            })
        })
        .collect();
    Ok(Json(json!({
        "instance_models": out,
        "total": total,
        "page": page,
        "page_size": page_size,
    })))
}

async fn list_instance_models(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(uid): Path<String>,
    Query(q): Query<InstanceModelsQuery>,
) -> Result<Json<Value>, GatewayError> {
    let inst = provider_instances::find_by_uid(&app.pool, &uid)
        .await?
        .ok_or_else(instance_not_found)?;
    let id = inst.id;
    // FERMIUM_V1 D5(业主令⑥):平台模型同档 —— q 模糊 + 服务端分页。
    let (limit, offset, page, page_size) = crate::api::params::page_window(
        &app.gateway_settings.load(),
        &crate::api::params::ListPageQuery {
            page: q.page,
            page_size: q.page_size,
            channel_id: None,
            q: None,
            vendor: None,
        },
    );
    let (rows, total) =
        provider_instances::list_models_paged(&app.pool, id, q.q.as_deref(), limit, offset).await?;
    let refs = provider_instances::model_ref_counts(&app.pool, id).await?;
    let out: Vec<Value> = rows
        .iter()
        .map(|m| {
            // WO-120 令⑨:厂商归因 = 白名单注册表单源(不直调常量分类器)
            let (mv, mv_name) =
                hermes_router_usage_sqlite::vendor_registry::classify_with_name(&m.vendor_model_id);
            json!({
                "id": m.model_uid,
                "channel_id": m.channel_id,
                "instance_id": uid,
                "vendor_model_id": m.vendor_model_id,
                "model_vendor": mv.as_ref(),
                "model_vendor_name": mv_name,
                "is_active": m.is_active != 0,
                "referenced_by": refs.get(&m.id).copied().unwrap_or(0),
            })
        })
        .collect();
    Ok(Json(json!({
        "instance_models": out,
        "total": total,
        "page": page,
        "page_size": page_size,
    })))
}

#[derive(Debug, Deserialize)]
struct CreateInstanceModelRequest {
    vendor_model_id: String,
    /// NOBELIUM_V1 D3:上游模型零参数 —— 价格/展示名/上下文等输入位全部退役;
    /// 实体身份 = wire 锚,计价/长度住平台模型。
    #[serde(default)]
    is_active: Option<bool>,
}

async fn create_instance_model(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(uid): Path<String>,
    Json(body): Json<CreateInstanceModelRequest>,
) -> Result<Response, GatewayError> {
    let row = provider_instances::find_by_uid(&app.pool, &uid)
        .await?
        .ok_or_else(instance_not_found)?;
    let vendor = body.vendor_model_id.trim();
    if vendor.is_empty() || vendor.chars().any(char::is_whitespace) || vendor.len() > 256 {
        return Err(GatewayError::bad_request(
            "vendor_model_id is required (<=256 chars, no whitespace)",
        ));
    }
    let pm = db::physical_models::create(
        &app.pool,
        row.channel_id,
        vendor,
        &json!({}),
        body.is_active.unwrap_or(true),
    )
    .await
    .map_err(|e| {
        if db::is_unique_violation(&e) {
            GatewayError::conflict("instance model already exists")
                .with_code("instance_model_scope_violation")
        } else {
            GatewayError::from(e)
        }
    })?;
    // WO-120 令⑨:白名单注册表单源
    let (mv, mv_name) =
        hermes_router_usage_sqlite::vendor_registry::classify_with_name(&pm.vendor_model_id);
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "instance_model": {
                "id": pm.model_uid,
                "instance_id": uid,
                "vendor_model_id": pm.vendor_model_id,
                "model_vendor": mv.as_ref(),
                "model_vendor_name": mv_name,
                "is_active": pm.is_active != 0,
            }
        })),
    )
        .into_response())
}

#[derive(Debug, Deserialize)]
struct UpdateInstanceModelRequest {
    /// NOBELIUM_V1 D3:上游模型零参数 —— 唯一可写位 = 启停。
    #[serde(default)]
    is_active: Option<bool>,
}

/// `PATCH /admin/instance-models/{id}`(RADON D5 启停;NOBELIUM D3 起上游零参数,
/// 展示名/上下文输入面随迁移 131 退役)。停用自由，末腿守卫退役。
async fn update_instance_model(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(uid): Path<String>,
    Json(body): Json<UpdateInstanceModelRequest>,
) -> Result<Json<Value>, GatewayError> {
    let current = db::physical_models::find_by_uid(&app.pool, &uid)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    let id = current.id;
    let updated = db::physical_models::update(
        &app.pool,
        id,
        current.channel_id,
        &current.config_json(),
        body.is_active.unwrap_or(current.is_active != 0),
    )
    .await?
    .ok_or_else(GatewayError::admin_not_found)?;
    // WO-120 令⑨:白名单注册表单源
    let (mv, mv_name) =
        hermes_router_usage_sqlite::vendor_registry::classify_with_name(&updated.vendor_model_id);
    Ok(Json(json!({
        "instance_model": {
            "id": updated.model_uid,
            "vendor_model_id": updated.vendor_model_id,
            "model_vendor": mv.as_ref(),
            "model_vendor_name": mv_name,
            "is_active": updated.is_active != 0,
        }
    })))
}

#[derive(Debug, Deserialize)]
struct BatchInstanceModelsRequest {
    /// `set_active` | `delete`(闭集;MENDELEVIUM_V1 D2 令⑨:`set_prices` 退役 ——
    /// 上游模型零可设价格,价格唯平台模型)
    action: String,
    /// 目标 id 集(专业 ID `mdl_<uuidv7>`;非空;去重后 ≤ 500)
    ids: Vec<String>,
    /// set_active 必填
    #[serde(default)]
    is_active: Option<bool>,
}

/// `POST /admin/instance-models/batch`(CALIFORNIUM_V1 D2 / CF-05):
/// 批量启停/批量改价 —— **单事务 set-based**(`UPDATE … WHERE id IN (…)`,
/// 消 N 次独立写锁窗口);响应回实改行数(部分命中不报错)。
async fn batch_instance_models(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Json(body): Json<BatchInstanceModelsRequest>,
) -> Result<Json<Value>, GatewayError> {
    const BATCH_LIMIT: usize = 500;
    // DUBNIUM_V1 D4:uid 集 → 行 id 集(set-based 单查)。
    let mut ids = db::physical_models::ids_for_uids(&app.pool, &body.ids).await?;
    ids.sort_unstable();
    ids.dedup();
    if ids.is_empty() {
        return Err(GatewayError::bad_request("ids must not be empty")
            .with_code("invalid_instance_model_batch"));
    }
    if ids.len() > BATCH_LIMIT {
        return Err(
            GatewayError::bad_request(&format!("ids exceeds batch limit ({BATCH_LIMIT})"))
                .with_code("invalid_instance_model_batch"),
        );
    }
    match body.action.as_str() {
        "set_active" => {
            let Some(is_active) = body.is_active else {
                return Err(GatewayError::bad_request("set_active requires is_active")
                    .with_code("invalid_instance_model_batch"));
            };
            // 业主令（2026-12-11 第二批）：批量停用自由，末腿守卫退役。
            let updated = db::physical_models::batch_set_active(&app.pool, &ids, is_active).await?;
            Ok(Json(json!({
                "updated": updated,
                "requested": ids.len(),
            })))
        }
        "delete" => {
            // 令⑩(第一百一十九次):上游模型删除 = **级联删路由腿**(单事务
            // `delete_cascade_many_pool`),不再因平台模型引用而跳过 —— FERMIUM D5
            // 的 `skipped_referenced` 拒删语义退役(业主令:直接可删)。
            let (deleted, routes_removed) =
                db::physical_models::delete_cascade_many_pool(&app.pool, &ids).await?;
            Ok(Json(json!({
                "deleted": deleted,
                "routes_removed": routes_removed,
                "requested": ids.len(),
            })))
        }
        other => Err(GatewayError::bad_request(&format!(
            "unknown action '{other}' (expected set_active | delete)"
        ))
        .with_code("invalid_instance_model_batch")),
    }
}

/// `GET /admin/instance-models/{id}/references`(FERMIUM_V1 D5 业主令⑥ / Q-7 A):
/// 引用该上游模型的平台模型清单(行菜单「查看引用」数据源;桥接单源
/// `route_targets::virtual_models_for_physical`,与级联报告同查询)。
async fn list_instance_model_references(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(uid): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    let Some(row) = db::physical_models::find_by_uid(&app.pool, &uid).await? else {
        return Err(GatewayError::admin_not_found());
    };
    let id = row.id;
    let refs = crate::db::route_targets::virtual_models_for_physical(&app.pool, id).await?;
    let references: Vec<Value> = refs
        .into_iter()
        .map(|(virtual_model_id, virtual_model_name)| {
            json!({
                "virtual_model_id": virtual_model_id,
                "virtual_model_name": virtual_model_name,
            })
        })
        .collect();
    Ok(Json(json!({ "references": references })))
}

async fn delete_instance_model(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Path(uid): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    let Some(row) = db::physical_models::find_by_uid(&app.pool, &uid).await? else {
        return Err(GatewayError::admin_not_found());
    };
    let id = row.id;
    let (found, report) = db::physical_models::delete_cascade_pool(&app.pool, id).await?;
    if !found {
        return Err(GatewayError::admin_not_found());
    }
    Ok(Json(json!({
        "deleted": true,
        "routes_removed": report.deleted_routes,
        "affected_virtual_models": report.affected_virtual_models,
    })))
}

/// 用户面实例目录(RADON_V1 D3;JWT + 只读)。
pub fn user_routes() -> Router<BusinessState> {
    Router::new()
        .route("/provider-instances", get(list_user_instances))
        .route("/provider-instances/{id}", get(get_user_instance))
}

async fn list_user_instances(
    State(app): State<BusinessState>,
    auth: AuthContext,
) -> Result<Json<Value>, GatewayError> {
    let rows = provider_instances::list_public(&app.pool).await?;
    // RADON_V1 D5:凭证总数/本人凭据数各一条 GROUP BY,目录页零 N+1。
    let credentials = provider_instances::credential_counts(&app.pool).await?;
    let mine = provider_instances::count_mine_all(&app.pool, &auth.user_id).await?;
    let out: Vec<Value> = rows
        .iter()
        // WO-123 令④:非开放实例在查询层排除(对一切登录用户),停用的公开行仍如实显示。
        .map(|row| {
            user_instance_view(
                &app,
                row,
                credentials.get(&row.id).copied().unwrap_or(0),
                mine.get(&row.id).copied().unwrap_or(0),
            )
        })
        .collect();
    Ok(Json(
        json!({ "provider_instances": out, "total": out.len() }),
    ))
}

/// 实例行的 OAuth 接入投影(有注册 = `{id, flows}`;无 = None)。
/// UNBIHEXIUM_V1 D5:抽成助手让行构建器的**首个** `json!` 即行本体
/// (dto_drift 出口采集器取首块,见 WIRE_OUTLETS 的 provider-instance-user-view)。
fn instance_oauth_payload(driver_name: &str) -> Option<Value> {
    hermes_core_drivers::upstream_oauth_registrations()
        .find(|r| r.provider.serves_vendor(driver_name))
        .map(|r| {
            json!({
                "id": r.provider.id(),
                "flows": r.provider.flows().iter().map(|f| f.as_str()).collect::<Vec<_>>(),
                "sms_password_required": r.provider.sms_password_required(),
            })
        })
}

fn user_instance_view(
    app: &BusinessState,
    row: &provider_instances::ProviderInstanceRow,
    credential_count: i64,
    my_credential_count: i64,
) -> Value {
    let manifest = app.registry.manifest_of(&row.driver_name);
    let accepts_paste = manifest.is_some_and(|m| m.accepts_paste_credentials());
    let oauth = instance_oauth_payload(&row.driver_name);
    // ACTINIUM_V1 D9(第八十八次业主令⑥):**用户面只出选择器字段**。
    // 提供商配置（`config`）与接入点地址（`base_url`）归平台管理，不得下发给
    // 任意登录用户（旧形态把 provider-specific `account_id` 之类一并广播）。
    // PROTACTINIUM_V1 D1(令①):**凭证字段声明**属选择器字段(用户提交面渲染
    // 所需),随实例下发 + i18n 原文随行(表单文案取驱动自带五语资源)。
    json!({
        // DUBNIUM_V1 D4(令④):`id` 值 = 专业 ID(`pi_<uuidv7>`)。
        "id": row.instance_uid,
        "slug": row.slug,
        "display_name": row.display_name,
        "driver_name": row.driver_name,
        "icon_key": manifest.and_then(|m| m.icon_key),
        "protocols": row.protocols_set(),
        "is_active": row.is_active(),
        "is_public": row.is_public(),
        "accepts_paste_credentials": accepts_paste,
        // UNBIQUADIUM_V1 D5(令④):生效官网随实例下发(用户面一键跳官网创建凭证;
        // 选择器字段口径 —— 仅 URL,不暴露 config 其余内容,ACTINIUM D9 不破)。
        "website": driver_website_for(app, row),
        // FERMIUM_V1 D7(业主令⑧):提交类型声明随实例下发(一等公民的呈现面
        // 单源)—— 逐声明项 kind + 手贴/铸造位;前端按此渲染类型感知提交表单。
        // UNBIHEXIUM_V1 D5(业主令⑥):wire 键 = `credential_acquisition_detail`
        // —— `credential_acquisition` 在驱动 manifest 形状是 `string[]`(闭集键),
        // 本字段是结构化声明对象;同名异形随本批收口(与 :360 驱动投影键同律)。
        "credential_acquisition_detail": manifest.map(|m| {
            m.credential_acquisition
                .iter()
                .map(|a| json!({ "kind": a.kind(), "paste": a.is_paste(), "minted": a.is_minted() }))
                .collect::<Vec<_>>()
        }),
        "credential_schema": manifest.map(|m| m.credential_schema),
        "driver_i18n": manifest.map(|_| hermes_core_drivers::driver_i18n(&row.driver_name)),
        "oauth": oauth,
        "credential_count": credential_count,
        "my_credential_count": my_credential_count,
    })
}

async fn get_user_instance(
    State(app): State<BusinessState>,
    auth: AuthContext,
    Path(uid): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    let row = provider_instances::find_by_uid(&app.pool, &uid)
        .await?
        // WO-111 G9-T2(令㉑):单查与列表同律 —— 停用实例如实返回(不隐藏)。
        .ok_or_else(instance_not_found)?;
    // WO-123 令④:可见性闸收紧到实例级 —— 非开放实例单查即 404(旧形态是
    // channel 级:同 channel 任一实例公开 ⇒ 私有实例凭 uid 可被任意用户单查)。
    if !row.is_public() {
        return Err(instance_not_found());
    }
    let credentials = provider_instances::credential_counts(&app.pool).await?;
    let mine = provider_instances::count_mine(&app.pool, row.id, &auth.user_id).await?;
    let v = user_instance_view(
        &app,
        &row,
        credentials.get(&row.id).copied().unwrap_or(0),
        mine,
    );
    Ok(Json(json!({ "provider_instance": v })))
}

#[cfg(test)]
mod transport_ua_policy_tests {
    use super::*;
    // 本仓与公开驱动集由 bundle 强制链接
    use hermes_driver_bundle as _;
    use hermes_router_driver_bundle as _;

    fn manifest(name: &str) -> &'static hermes_core_drivers::DriverManifest {
        hermes_router_driver_bundle::link();
        hermes_driver_bundle::link();
        hermes_core_drivers::registrations()
            .find(|r| r.manifest.name == name)
            .map(|r| &r.manifest)
            .unwrap_or_else(|| panic!("driver {name} not registered"))
    }

    #[test]
    fn tls_toggle_defaults_on() {
        let custom = manifest("custom");
        assert!(resolve_tls_verify(custom, None).unwrap());
        assert!(!resolve_tls_verify(custom, Some(false)).unwrap());
    }

    #[test]
    fn ua_strategy_is_fail_closed_and_custom_requires_value() {
        let custom = manifest("custom");
        assert_eq!(
            resolve_ua_strategy(custom, Some("custom"), Some(" MyUA/1 ")).unwrap(),
            ("custom".to_string(), "MyUA/1".to_string())
        );
        assert!(resolve_ua_strategy(custom, Some("custom"), None).is_err());
        assert!(resolve_ua_strategy(custom, Some("bogus"), None).is_err());
        // openapi 缺省 = 网关默认(Hermes-Core UA);无内置 UA 的驱动不提供 built_in。
        assert_eq!(
            resolve_ua_strategy(custom, None, None).unwrap(),
            ("gateway_default".to_string(), String::new())
        );
        assert!(resolve_ua_strategy(custom, Some("built_in"), None).is_err());
        // 有内置 UA 的驱动:built_in 合法,值交由 prepare_credential 填内置。
        let with_builtin = manifest("openai");
        assert_eq!(
            resolve_ua_strategy(with_builtin, Some("built_in"), None).unwrap(),
            ("built_in".to_string(), String::new())
        );
        // 旧行读期:有内置 UA 保留 built_in;无内置 UA 归一为 gateway_default。
        assert_eq!(read_ua_strategy(Some(with_builtin), "built_in"), "built_in");
        assert_eq!(
            read_ua_strategy(Some(custom), "built_in"),
            "gateway_default"
        );
    }
}
