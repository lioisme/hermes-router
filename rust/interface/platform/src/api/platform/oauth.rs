//! OAuth 提供方治理端点(GRANITE_V1 D13;APEX_V1 D7 trait v2 + 自建平台)。
//! 自 APEX_V1 D6 起为通用平台域(platform)首域:注册表声明面(内置 ∪ 自建)
//! × DB 配置态;列表零密文,明文仅经下方 reveal 受控回显(ZENITH D6,审计在册);
//! 写后热重建。域台账与禁引用面见 `super`(mod.rs)。

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::error::GatewayError;
use crate::PlatformState;
use hermes_router_http_auth::AdminContext;

pub fn routes() -> Router<PlatformState> {
    Router::new()
        // GRANITE_V1 D13:OAuth 凭据治理(密文入库;写后热重建)
        // APEX_V1 D7:POST = 新建自建平台(custom;零代码接入任意标准 OAuth2);
        // DELETE = 自建平台退役(builtin 由 400 只读守卫拦截)
        .route(
            "/admin/oauth-providers",
            get(list_oauth_providers).post(create_oauth_provider),
        )
        .route(
            "/admin/oauth-providers/{provider}",
            patch(update_oauth_provider).delete(delete_oauth_provider),
        )
        // ZENITH_V1 D6:密钥明文回看(编辑态显示原文;503 fail-closed)
        .route(
            "/admin/oauth-providers/{provider}/reveal",
            get(reveal_oauth_secret),
        )
        // VANTAGE_V1 D6(VO-09):绑定面(该平台被多少本地账号绑定;分页)
        .route(
            "/admin/oauth-providers/{provider}/bindings",
            get(list_oauth_bindings),
        )
}

/// GET /admin/oauth-providers/{provider}/bindings(VANTAGE_V1 D6 / VO-09)。
/// 集合序 = provider_username NOCASE(仓储 `bindings_for_provider` 单源,R8
/// 口径);用户名经账号域一次批量补齐(零 N+1、零跨域 JOIN ——
/// OAuth 域不触 users 表,FG5 边界)。分页钳制走与全部管理列表同一
/// `page_window`(settings `page_size_max` 单源)。
async fn list_oauth_bindings(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Path(provider): Path<String>,
    Query(q): Query<crate::api::params::ListPageQuery>,
) -> Result<Json<Value>, GatewayError> {
    let provider = provider.trim().to_lowercase();
    let (limit, offset, page, page_size) =
        crate::api::params::page_window(&app.gateway_settings.load(), &q);
    let rows =
        hermes_router_oauth::bindings_for_provider(&app.pool, &provider, limit, offset).await?;
    let ids: Vec<String> = rows.iter().map(|r| r.user_id.clone()).collect();
    let names = hermes_router_account::store::usernames_for_ids(&app.pool, &ids).await?;
    Ok(Json(json!({
        "provider": provider,
        "bindings": rows.iter().map(|r| json!({
            "user_id": r.user_id,
            // 账号已物理删除(ORION D5 硬删)→ 名称 NULL,前端呈现「（已删除）」
            "username": names.get(&r.user_id),
            "provider_username": r.provider_username,
            "created_at": r.created_at,
        })).collect::<Vec<_>>(),
        "total": hermes_router_oauth::count_bindings(&app.pool, &provider).await?,
        "page": page,
        "page_size": page_size,
    })))
}

// ─── OAuth 提供方治理(GRANITE_V1 D13)───────────────────────────────────────

/// APEX_V1 D7:列表项 = 注册表声明面 meta(builtin ∪ custom)× DB 配置态。
fn oauth_provider_public(
    registry: &hermes_router_oauth::OAuthRegistry,
    meta: &hermes_router_oauth::OAuthProviderMeta,
    row: Option<&hermes_router_oauth::ProviderConfigRow>,
) -> Value {
    let (client_id, is_enabled, has_secret) = match row {
        Some(r) => (
            r.client_id.clone(),
            r.is_enabled != 0,
            r.client_secret_cipher.is_some(),
        ),
        None => (String::new(), false, false),
    };
    // 声明参数回显:端点/映射/覆盖位非敏感(密钥纪律仅约束密文本体)
    let config = row
        .and_then(|r| r.config.as_deref())
        .and_then(|s| serde_json::from_str::<Value>(s).ok())
        .unwrap_or_else(|| json!({}));
    // RHODIUM_V1 D11(要求⑪):门槛三字段 = 框架级声明,集中追加到每个平台
    // (驱动零改动、零平台具名;编辑面按 config_fields 泛化渲染即自动出现)。
    // RUTHENIUM_V1 D5/V94:等级单值字段**按声明位分叉** —— 仅 `declares_level()`
    // 平台下发;内置平台恒无等级 claim ⇒ 下发即死字段(「配了不生效」在呈现面就掐掉)。
    let declares_level = registry
        .provider(meta.id.as_str())
        .map(|p| p.declares_level())
        .unwrap_or(false);
    let mut fields: Vec<hermes_router_oauth::OAuthConfigField> = meta.config_fields.to_vec();
    fields.extend(
        hermes_router_oauth::GATE_CONFIG_FIELDS
            .iter()
            .filter(|f| f.key != hermes_router_oauth::CONFIG_SIGNUP_MIN_LEVEL || declares_level)
            .cloned(),
    );
    // FERRUM_V1 FR-28:业务属主闸 `subscription_min_account_age_days` 随订阅域退役
    // (字段注册、写路径校验、读取器同批删除)。既有 `oauth_providers.config` JSON
    // 若仍带该键 = **惰性遗留数据**:custom 解析忽略未知键、内置行按声明字段校验,
    // 不读不判 ⇒ 无需数据迁移,管理员下次保存时自然消失。
    json!({
        "provider": meta.id,
        "kind": meta.kind,
        "display_name": meta.display_name,
        "icon_key": meta.icon_key,
        // UNPENTENNIUM D1(业主令①):平台「创建 OAuth 应用」官方页直达
        // (管理台编辑面渲染外链;None/自建 = 不渲染)
        "setup_url": meta.setup_url,
        // BERKELIUM_V1 D4(令③):自建平台图标 URL(管理面第二来源;NULL = 走本地资产)
        "icon_url": row.and_then(|r| r.icon_url.clone()),
        // 驱动声明的可配置字段 schema(管理台泛化渲染,前端零平台具名)
        "config_fields": fields,
        "config": config,
        "client_id": client_id,
        // 密文零回显:仅存在性布尔(密钥纪律,C-6 同源)
        "has_secret": has_secret,
        // 生效态 = DB 启用位 && 密钥已配置 && 注册表热重建后可见
        "is_enabled": is_enabled && has_secret && registry.enabled(&meta.id),
        "configured": row.is_some(),
    })
}

/// APEX_V1 D7:custom 行未装载(停用/配置非法 fail-closed)时合成声明面,
/// 保证管理列表永远可见可修 —— 注册表只收录可用实例,呈现层遍历
/// 「注册表声明 ∪ DB 自建行」双源。
fn ensure_custom_rows_visible(
    registry: &hermes_router_oauth::OAuthRegistry,
    mut metas: Vec<hermes_router_oauth::OAuthProviderMeta>,
    rows: &[hermes_router_oauth::ProviderConfigRow],
) -> Vec<hermes_router_oauth::OAuthProviderMeta> {
    let _ = registry;
    for r in rows.iter().filter(|r| r.kind == "custom") {
        if metas.iter().any(|m| m.id == r.provider) {
            continue;
        }
        metas.push(hermes_router_oauth::OAuthProviderMeta {
            id: r.provider.clone(),
            display_name: r.display_name.clone().unwrap_or_else(|| r.provider.clone()),
            icon_key: None,
            config_fields: hermes_router_oauth::generic::CUSTOM_CONFIG_FIELDS,
            kind: "custom",
            // 自建平台无权威建应用页(链接由管理员自持)
            setup_url: None,
        });
    }
    metas.sort_by(|a, b| a.id.cmp(&b.id));
    metas
}

/// 自建平台标识校验(APEX_V1 D7):`^[a-z][a-z0-9_-]{1,31}$`,统一小写。
fn validate_custom_provider_id(raw: &str) -> Result<String, GatewayError> {
    let id = raw.trim().to_lowercase();
    let ok = id.len() >= 2
        && id.len() <= 32
        && id.starts_with(|c: char| c.is_ascii_alphabetic())
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if !ok {
        return Err(
            GatewayError::bad_request("provider id must match ^[a-z][a-z0-9_-]{1,31}$")
                .with_code("invalid_oauth_provider"),
        );
    }
    Ok(id)
}

/// config 写入校验:custom 行按 generic schema 全量验证;内置行仅接受
/// 自身声明字段的字符串值(未知键/非字符串 = 400,参数解释权归驱动)。
/// RHODIUM_V1 D11:门槛三键为**框架级保留字段**(任何平台皆可设),其域校验
/// 唯一走 [`hermes_router_oauth::parse_gate_config`](写读同源,零第二份判据)。
/// RUTHENIUM_V1 D5/V94:「配置即校验」—— `signup_min_level > 0` 而平台未声明
/// 等级能力位 = 配了不生效,写路径即 400 `oauth_level_gate_unsupported`
/// (PA-A8 名实纪律;`declares_level` 由调用方按行性质给出,builtin = 注册表
/// 声明位,custom = `hermes_router_oauth::config_declares_level(config)`)。
fn validate_config_write(
    is_custom: bool,
    declared_keys: &[&str],
    declares_level: bool,
    config: &Value,
) -> Result<(), GatewayError> {
    let bad = |msg: String| GatewayError::bad_request(&msg).with_code("invalid_oauth_config");
    let gate = hermes_router_oauth::parse_gate_config(config).map_err(bad)?;
    if gate.signup_min_level > 0 && !declares_level {
        return Err(GatewayError::bad_request(
            "signup_min_level requires the provider to declare a level claim path (level_path)",
        )
        .with_code("oauth_level_gate_unsupported"));
    }
    // FERRUM_V1 FR-28:订阅年龄业务闸随订阅域退役(见 oauth_provider_public 注释:
    // 存量 config JSON 中的该键为惰性遗留,不参与校验)。
    if is_custom {
        hermes_router_oauth::generic::validate_custom_config(config).map_err(bad)?;
        return Ok(());
    }
    let Some(map) = config.as_object() else {
        return Err(bad("config must be a JSON object".into()));
    };
    for (k, v) in map {
        if hermes_router_oauth::is_gate_config_key(k) {
            continue;
        }
        if !declared_keys.iter().any(|d| d == k) {
            return Err(bad(format!(
                "config key '{k}' is not declared by this provider"
            )));
        }
        if !v.is_string() {
            return Err(bad(format!("config key '{k}' must be a string value")));
        }
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
struct CreateOAuthProviderRequest {
    provider: String,
    display_name: String,
    /// BERKELIUM_V1 D4(令③):图标 URL(可选;http/https 形态校验)
    #[serde(default)]
    icon_url: Option<String>,
    config: Value,
    client_id: String,
    client_secret: String,
    #[serde(default)]
    is_enabled: Option<bool>,
}

/// BERKELIUM_V1 D4(令③):图标 URL 形态校验(管理面配置位)。
/// 只做形态(协议白名单 + 长度 + 无空白/控制符),不做可达性探测 ——
/// 与 DYZPROSIUM「Base URL 零限制」同精神:准入在浏览器侧自然失败即回兜底。
fn validate_icon_url(raw: &str) -> Result<Option<String>, GatewayError> {
    let v = raw.trim();
    if v.is_empty() {
        return Ok(None);
    }
    if v.chars().count() > 512
        || v.chars().any(|c| c.is_whitespace() || c.is_control())
        || !(v.starts_with("https://") || v.starts_with("http://"))
    {
        return Err(GatewayError::bad_request(
            "icon_url must be an http(s) URL of at most 512 chars",
        )
        .with_code("invalid_oauth_provider_icon"));
    }
    Ok(Some(v.to_string()))
}

/// POST /admin/oauth-providers:新建自建平台(APEX_V1 D7,要求⑦;拍板 P5:
/// 端点零限制沿用 MERIDIAN D1 口径 = 管理台专属配置面,不做网段/域名准入)。
async fn create_oauth_provider(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Json(body): Json<CreateOAuthProviderRequest>,
) -> Result<Response, GatewayError> {
    let id = validate_custom_provider_id(&body.provider)?;
    if app.oauth.is_builtin(&id) {
        return Err(GatewayError::conflict(
            "provider id is reserved by a built-in driver",
        ));
    }
    let display = body.display_name.trim();
    if display.is_empty() || display.chars().count() > 32 {
        return Err(
            GatewayError::bad_request("display_name must hold 1..=32 visible chars")
                .with_code("invalid_oauth_provider"),
        );
    }
    // custom 新建:能力位随**本次写入**的 config 判(level_path 与门槛可同批落地)
    let declares_level = hermes_router_oauth::config_declares_level(&body.config);
    validate_config_write(true, &[], declares_level, &body.config)?;
    if body.client_id.trim().is_empty() || body.client_secret.trim().is_empty() {
        return Err(GatewayError::bad_request(
            "client_id and client_secret are required to create a provider",
        )
        .with_code("oauth_provider_incomplete"));
    }
    if app.master_secret.read().clone().is_empty() {
        return Err(GatewayError::service_unavailable(
            "master secret not configured; cannot store oauth credentials",
        ));
    }
    // 已存在(既有自建)→ 409,拒绝静默覆盖
    if hermes_router_oauth::get_provider_config(&app.pool, &id)
        .await?
        .is_some()
    {
        return Err(GatewayError::conflict("oauth provider already exists"));
    }
    let icon_url = validate_icon_url(body.icon_url.as_deref().unwrap_or(""))?;
    hermes_router_oauth::upsert_provider_config(
        &app.pool,
        app.oauth.secret_box().as_ref(),
        &app.oauth.master_key(),
        &id,
        body.client_id.trim(),
        Some(body.client_secret.as_str()),
        body.is_enabled.unwrap_or(true),
        Some(display),
        icon_url.as_deref(),
        Some(&body.config),
        "custom",
    )
    .await?;
    app.oauth.reload(&app.pool).await?;
    app.public_config.invalidate().await;
    let rows = hermes_router_oauth::list_provider_configs(&app.pool).await?;
    let metas = ensure_custom_rows_visible(&app.oauth, app.oauth.declared_providers(), &rows);
    let meta = metas.iter().find(|m| m.id == id);
    let row = rows.iter().find(|r| r.provider == id);
    let snapshot = match meta {
        Some(m) => oauth_provider_public(&app.oauth, m, row),
        None => oauth_provider_public(
            &app.oauth,
            &hermes_router_oauth::OAuthProviderMeta {
                id: id.clone(),
                display_name: display.to_string(),
                icon_key: None,
                config_fields: hermes_router_oauth::generic::CUSTOM_CONFIG_FIELDS,
                kind: "custom",
                setup_url: None,
            },
            row,
        ),
    };
    Ok((StatusCode::CREATED, Json(json!({ "provider": snapshot }))).into_response())
}

/// DELETE /admin/oauth-providers/{provider}:仅自建平台可删(builtin = 代码
/// 声明面,拆卸 = 删驱动模块;400 `oauth_provider_builtin_readonly`)。
/// 存量 user_oauth_identities 行保留为展示事实(不级联;解绑仍走用户面)。
async fn delete_oauth_provider(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Path(provider): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    let provider = provider.trim().to_lowercase();
    if app.oauth.is_builtin(&provider) {
        return Err(GatewayError::bad_request(
            "built-in providers are code-declared; remove the driver module to retire one",
        )
        .with_code("oauth_provider_builtin_readonly"));
    }
    if !hermes_router_oauth::delete_provider_config(&app.pool, &provider).await? {
        return Err(GatewayError::admin_not_found());
    }
    app.oauth.reload(&app.pool).await?;
    app.public_config.invalidate().await;
    Ok(Json(json!({ "ok": true })))
}

/// GET /admin/oauth-providers:(注册表声明面 ∪ DB 自建行)× DB 配置态
/// (零密文回显)。HARMONY_V1 D7 遍历声明面禁具名纪律维持;新内置 provider
/// (oauth/<name>.rs 模块)或新建自建平台均自动进列表,零本文件改动。
async fn list_oauth_providers(
    State(app): State<PlatformState>,
    _admin: AdminContext,
) -> Result<Json<Value>, GatewayError> {
    let rows = hermes_router_oauth::list_provider_configs(&app.pool).await?;
    let metas = ensure_custom_rows_visible(&app.oauth, app.oauth.declared_providers(), &rows);
    let providers = metas
        .iter()
        .map(|meta| {
            let row = rows.iter().find(|r| r.provider == meta.id);
            oauth_provider_public(&app.oauth, meta, row)
        })
        .collect::<Vec<_>>();
    Ok(Json(json!({ "providers": providers })))
}

#[derive(Debug, Deserialize)]
struct OAuthProviderRequest {
    /// HARMONY_V1 F13 三态:缺省 = 保留原值;显式空串 = 清空;非空 = 更新
    /// (与 client_secret 同构 —— 管理卡仅切换启停时不再误清 client_id)
    #[serde(default)]
    client_id: Option<String>,
    /// 留空/缺省 = 保留原密文;显式空串 = 清除;非空 = 更新
    #[serde(default)]
    client_secret: Option<String>,
    #[serde(default)]
    is_enabled: Option<bool>,
    /// APEX_V1 D7 三态:缺省 = 保留(custom 显示名;内置行存储但展示以代码声明为准)
    #[serde(default)]
    display_name: Option<String>,
    /// BERKELIUM_V1 D4(令③)三态:缺省 = 保留;显式空串 = 清除;非空 = 更新
    #[serde(default)]
    icon_url: Option<String>,
    /// APEX_V1 D7 三态:缺省 = 保留(内置 = 声明字段覆盖位;custom = 全量)
    #[serde(default)]
    config: Option<Value>,
}

/// PUT /admin/oauth-providers/{provider}:写入凭据/启停(快照契约;
/// 写后热重建注册表)。未知 provider(未在代码声明)→ 404。
async fn update_oauth_provider(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Path(provider): Path<String>,
    Json(body): Json<OAuthProviderRequest>,
) -> Result<Json<Value>, GatewayError> {
    let provider = provider.trim().to_lowercase();
    let existing = hermes_router_oauth::get_provider_config(&app.pool, &provider).await?;
    // APEX_V1 D7:未知 provider = 非内置声明且无 DB 行(自建行未装载时仍可修)
    if app.oauth.provider(&provider).is_none() && existing.is_none() {
        return Err(GatewayError::admin_not_found());
    }
    if app.master_secret.read().clone().is_empty() {
        return Err(GatewayError::service_unavailable(
            "master secret not configured; cannot store oauth credentials",
        ));
    }
    // APEX_V1 D7:声明参数写入(config/display_name 三态;参数解释权归驱动声明面)
    let is_custom = existing
        .as_ref()
        .map(|r| r.kind == "custom")
        .unwrap_or(false);
    if let Some(cfg) = body.config.as_ref() {
        let declared: Vec<&str> = app
            .oauth
            .provider(&provider)
            .map(|p| p.config_fields().iter().map(|f| f.key).collect())
            .unwrap_or_else(|| {
                hermes_router_oauth::generic::CUSTOM_CONFIG_FIELDS
                    .iter()
                    .map(|f| f.key)
                    .collect()
            });
        // 能力位:builtin = 注册表声明位(静态);custom = 本次写入的 config
        // (level_path 可与门槛同批落地,写前判据吃**新**值)
        let declares_level = if is_custom {
            hermes_router_oauth::config_declares_level(cfg)
        } else {
            app.oauth
                .provider(&provider)
                .map(|p| p.declares_level())
                .unwrap_or(false)
        };
        validate_config_write(is_custom, &declared, declares_level, cfg)?;
    }
    let display_name = match body.display_name.as_deref() {
        Some(v) => {
            let v = v.trim();
            if v.is_empty() || v.chars().count() > 32 {
                return Err(GatewayError::bad_request(
                    "display_name must hold 1..=32 visible chars",
                )
                .with_code("invalid_oauth_provider"));
            }
            Some(v)
        }
        None => None,
    };
    // HARMONY_V1 F13:client_id 三态语义(缺省 = 保留原值)—— 修复
    // 「仅切换启停开关即清空 client_id」(前端开关只发 {is_enabled})
    let client_id = match body.client_id {
        Some(v) => v.trim().to_string(),
        None => existing
            .as_ref()
            .map(|r| r.client_id.clone())
            .unwrap_or_default(),
    };
    // ZENITH_V1 D16:is_enabled 三态 —— 缺省 = 保留原行值(无行缺省启用)。
    // 根因修复:GET 下发的合成布尔(is_enabled && has_secret && registry 可见)
    // 被前端 save 原样回发时,旧 `unwrap_or(true)` 语义把首配写成停用位,
    // 热重建 fail-closed 跳过 → 用户感知「凭据保存不上」。
    let is_enabled = body
        .is_enabled
        .unwrap_or_else(|| existing.as_ref().map(|r| r.is_enabled != 0).unwrap_or(true));
    // 启用前置校验:client_id 非空 且 合并后密文存在(本次携带非空 secret ∨
    // 已有密文;显式空串 = 清除即视为无密文)—— 消灭「启用成功但静默不可用」
    // 与「未保存」在 UI 上不可区分的歧义(400 oauth_provider_incomplete)。
    // 显式 is_enabled=false 停用不校验(停用即下线按钮,合法中间态)。
    if is_enabled {
        let has_secret = match body.client_secret.as_deref() {
            Some(s) => !s.trim().is_empty(),
            None => existing
                .as_ref()
                .map(|r| r.client_secret_cipher.is_some())
                .unwrap_or(false),
        };
        if client_id.trim().is_empty() || !has_secret {
            return Err(GatewayError::bad_request(
                "oauth provider cannot be enabled without client_id and client_secret",
            )
            .with_code("oauth_provider_incomplete"));
        }
    }
    // BERKELIUM_V1 D4(令③):icon_url 三态 —— None = 保留;Some("") = 清除;Some(v) = 更新。
    // 空串保留「显式清除」语义(validate_icon_url 的 Ok(None) 是「无值」,此处须区分)。
    let icon_url_arg: Option<String> = match body.icon_url.as_deref() {
        None => None,
        Some(raw) => validate_icon_url(raw)?.or_else(|| Some(String::new())),
    };
    hermes_router_oauth::upsert_provider_config(
        &app.pool,
        app.oauth.secret_box().as_ref(),
        &app.oauth.master_key(),
        &provider,
        client_id.trim(),
        body.client_secret.as_deref(),
        is_enabled,
        display_name,
        icon_url_arg.as_deref(),
        body.config.as_ref(),
        if is_custom { "custom" } else { "builtin" },
    )
    .await?;
    let n = app.oauth.reload(&app.pool).await?;
    app.public_config.invalidate().await;
    tracing::info!(provider = %provider, loaded = n, "oauth provider updated; registry reloaded");
    let rows = hermes_router_oauth::list_provider_configs(&app.pool).await?;
    let metas = ensure_custom_rows_visible(&app.oauth, app.oauth.declared_providers(), &rows);
    let row = rows.iter().find(|r| r.provider == provider);
    let snapshot = match metas.iter().find(|m| m.id == provider) {
        Some(m) => oauth_provider_public(&app.oauth, m, row),
        None => oauth_provider_public(
            &app.oauth,
            &hermes_router_oauth::OAuthProviderMeta {
                id: provider.clone(),
                display_name: row
                    .and_then(|r| r.display_name.clone())
                    .unwrap_or_else(|| provider.clone()),
                icon_key: None,
                config_fields: hermes_router_oauth::generic::CUSTOM_CONFIG_FIELDS,
                kind: if is_custom { "custom" } else { "builtin" },
                setup_url: None,
            },
            row,
        ),
    };
    Ok(Json(json!({
        "provider": snapshot,
    })))
}

/// GET /admin/oauth-providers/{provider}/reveal:client_secret 明文回看
/// (ZENITH_V1 D6 引入;CHROMA_V1 D5 修可达性)。
///
/// **不再要求注册表已装载该提供方**。旧形态先查 `app.oauth.provider(p)`,而
/// `OAuthRegistry::reload` 对 `is_enabled=0` 与「凭据不全」的行是 `continue` 跳过
/// ⇒ 恰好是最需要看密钥的两态(停用中 / 配置坏了)恒 404,且「先启用再查」的出路
/// 又被启用前置校验 `oauth_provider_incomplete` 堵死 —— 业主据此点名「密钥要求支持查看」。
/// 权限面**未变**:仍 `AdminContext` 独占,且密文只在服务端解一次。
/// 404 语义收窄为「无此行 / 行内无密文」;主密钥缺失与解密失败仍 503 fail-closed。
async fn reveal_oauth_secret(
    State(app): State<PlatformState>,
    admin: AdminContext,
    ip: hermes_router_http_auth::ClientIp,
    Path(provider): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    let provider = provider.trim().to_lowercase();
    let row = hermes_router_oauth::get_provider_config(&app.pool, &provider)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    if app.master_secret.read().clone().is_empty() {
        return Err(GatewayError::service_unavailable(
            "master secret not configured; cannot reveal oauth client secret",
        )
        .with_code("secret_unavailable"));
    }
    let secret = hermes_router_oauth::reveal_secret(
        app.oauth.secret_box().as_ref(),
        &app.oauth.master_key(),
        &row,
    )
    .map_err(|_| {
        GatewayError::service_unavailable("oauth client secret decrypt failed; fail-closed")
            .with_code("secret_unavailable")
    })?
    .ok_or_else(GatewayError::admin_not_found)?;
    tracing::info!(provider = %provider, "oauth client secret revealed (admin)");
    // TG06/D5(F1):GET 型 reveal 落持久审计(审计中间件只覆盖非 GET 2xx;
    // 「谁在何时看了哪条密钥」必须可追溯 —— 与 provider_credentials reveal 同口径)
    if let Err(e) = hermes_router_account::admin_events::record(
        &app.pool,
        &admin.0.user_id,
        "GET",
        &format!("/admin/oauth-providers/{provider}/reveal"),
        &ip.0,
    )
    .await
    {
        tracing::error!(error = %e, provider = %provider, "oauth secret reveal audit failed");
    }
    Ok(Json(json!({ "client_secret": secret })))
}
