//! 支付域管理呈现(BISMUTH_V1,任务书 §7.8):通道 CRUD/reveal/probe、
//! 订单台账、手工补单、通知尝试台账。领域实现住 `hermes-router-commerce`;
//! 密钥解密可达点 = reveal + 适配器装配(BI-14 白名单)。
//!
//! 手工补单四重约束(Q5 ★A / AC-19):仅 `pending|expired`(settle 谓词天然
//! 承担)、金额必须等于冻结报价(同)、`force=true` 显式确认、`admin_events`
//! 留痕 —— 库内不可输入金额,结构上杜绝「补一笔比报价大的钱」。

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use hermes_core_data::TimeStamp;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::api::params::ListPageQuery;
use crate::db::{self, topup};
use crate::error::GatewayError;
use crate::payment::{PayError, Protocol};
use crate::PlatformState;
use hermes_router_http_auth::AdminContext;

fn api_err(msg: &str) -> crate::error::ApiError {
    crate::error::ApiError::new(msg, crate::error::ERROR_TYPE_INVALID_REQUEST)
}

pub fn routes() -> Router<PlatformState> {
    Router::new()
        // SAMARIUM_V1 D8:支付驱动注册表下发(前端 kind 清单单源;新建通道
        // 的 kind 下拉吃这里 —— 前端零第二份协议名单,V-SM-03)
        .route("/admin/payment-drivers", get(list_payment_drivers))
        .route(
            "/admin/payment-providers",
            get(list_providers).post(create_provider),
        )
        .route(
            "/admin/payment-providers/{id}",
            patch(update_provider).delete(delete_provider),
        )
        .route(
            "/admin/payment-providers/{id}/reveal",
            post(reveal_provider),
        )
        .route("/admin/payment-providers/{id}/probe", post(probe_provider))
        .route("/admin/payment-orders", get(list_orders))
        .route(
            "/admin/payment-orders/{id}/reconcile",
            post(reconcile_order),
        )
        .route(
            "/admin/payment-orders/{id}/settle-manual",
            post(settle_manual),
        )
        .route("/admin/payment-orders/{id}/cancel", post(cancel_order))
        .route("/admin/payment-notify-attempts", get(list_attempts))
}

fn provider_snapshot(p: &topup::ProviderRow) -> Value {
    json!({
        "id": p.id,
        "kind": p.kind,
        "name": p.name,
        "api_base_url": p.api_base_url,
        "pid": p.pid,
        // 币种 = 通道级显式配置(UNHEXTRIUM W5：usd/cny 白名单;kind 约束见
        // `provider_currency`);列存在使「跨境美元商户」改口只动一行数据。
        "currency": p.currency,
        // 线上形态 = 对象(与写侧 `params_of` 对称)。原样吐 TEXT 是把二次解析外包给
        // 调用方 —— 建档与回读两把尺,前端就得自己写第二份 `JSON.parse`。
        "params": parse_params(&p.params),
        "has_private_key": p.private_key_cipher.is_some(),
        "network": p.network,
        "token": p.token,
        "notify_allow_cidrs": p.notify_allow_cidrs,
        "enabled": p.enabled != 0,
        "sort_order": p.sort_order,
        "created_at": p.created_at,
        "updated_at": p.updated_at,
    })
}

async fn list_providers(
    State(app): State<PlatformState>,
    _admin: AdminContext,
) -> Result<Json<Value>, GatewayError> {
    let rows = topup::list_providers(&app.pool, false).await?;
    Ok(Json(json!({
        "providers": rows.iter().map(provider_snapshot).collect::<Vec<_>>()
    })))
}

#[derive(Deserialize)]
struct ProviderRequest {
    kind: Option<String>,
    name: Option<String>,
    api_base_url: Option<String>,
    pid: Option<String>,
    /// 创建必填;更新留空/缺省 = 保留原密文(与发件池同规)
    secret: Option<String>,
    /// 非密文侧参数对象(`{appid, serial_no, scene}`);形状归适配器,本层只入库不解读。
    /// 线上形态 = **JSON 对象**而非「JSON 字符串套 JSON」:让客户端二次编码就是把
    /// 序列化错误外包给调用方(建档 422 的成因,写在本行而不是藏在实现里)。
    #[serde(default)]
    params: Option<Value>,
    /// 商户 RSA 私钥 PEM(微信 `apiclient_key`);创建必填位由 kind 判,**更新留空 = 保留原密文**
    #[serde(default)]
    private_key: Option<String>,
    /// 通道级法币（UNHEXTRIUM W5）：`usd`/`cny` 二选一；缺省 = gmpay/epay 取 usd、
    /// wechat/alipay 恒 cny。
    currency: Option<String>,
    network: Option<String>,
    token: Option<String>,
    notify_allow_cidrs: Option<String>,
    enabled: Option<bool>,
}

/// kind → 缺省结算币种（UNHEXTRIUM W5：管理员可在 USD/CNY 二选一；微信/支付宝恒 CNY）。
/// 白名单是唯一闸 —— `payment_providers.currency` 无 DB CHECK，非法值会让换算函数
/// 返回 `FxUnconfigured`，属「配了不生效」的半坏态。
fn provider_currency(kind: &str, requested: Option<&str>) -> Result<&'static str, GatewayError> {
    let fixed = match kind {
        "wechat" | "alipay" => Some("cny"),
        _ => None,
    };
    let value = requested.map(str::trim).filter(|s| !s.is_empty());
    if let Some(v) = value {
        let norm = v.to_ascii_lowercase();
        if norm != "usd" && norm != "cny" {
            return Err(GatewayError::bad_request("currency must be usd or cny")
                .with_code("payment_invalid_currency"));
        }
        if let Some(f) = fixed {
            if norm != f {
                return Err(
                    GatewayError::bad_request("this provider kind always settles in cny")
                        .with_code("payment_invalid_currency"),
                );
            }
        }
        return Ok(if norm == "cny" { "cny" } else { "usd" });
    }
    Ok(fixed.unwrap_or("usd"))
}

/// 通道级收款资产归一（UNHEXTRIUM W5）：token/network 必须同有同无；GMPay 契约
/// 为 token 大写、network 小写。只填一个 = 写入期 400（旧形态静默两个都不发）。
fn normalize_asset_pair(token: &str, network: &str) -> Result<(String, String), GatewayError> {
    let token = token.trim().to_ascii_uppercase();
    let network = network.trim().to_ascii_lowercase();
    if token.is_empty() != network.is_empty() {
        return Err(GatewayError::bad_request(
            "token and network must be set together (both or neither)",
        )
        .with_code("payment_invalid_asset"));
    }
    Ok((token, network))
}

/// 通道写入校验单源(kind 闭集 / PID 形态 / 协议必填材料)。
///
/// 判据 = 「建档成功后这条腿真的能出门」:微信出站签名要 mchid + appid + serial_no +
/// 商户私钥四件,缺任何一件在运行期都只是 5xx,而运行期故障的归因成本远高于写入期
/// 一次 400(V94「配了不生效」同型纪律)。`alipay` 暂不在闭集内(批次三接入)。
fn validate_provider(
    kind: &str,
    pid: &str,
    params: &Value,
    has_private_key: bool,
) -> Result<(), GatewayError> {
    let bad =
        |m: &'static str| Err(GatewayError::bad_request(m).with_code("payment_invalid_provider"));
    match kind {
        "epay" => {
            if pid.is_empty() || !pid.bytes().all(|b| b.is_ascii_digit()) {
                return bad("epay provider pid must be numeric (panel convention)");
            }
            Ok(())
        }
        "gmpay" => Ok(()),
        "wechat" => {
            if pid.is_empty() || !pid.bytes().all(|b| b.is_ascii_digit()) {
                return bad("wechat provider pid must be the numeric mchid");
            }
            let present = |key: &str| {
                params
                    .get(key)
                    .and_then(Value::as_str)
                    .is_some_and(|v| !v.trim().is_empty())
            };
            if !params.is_object() {
                return bad("wechat params must be a JSON object");
            }
            if !present("appid") || !present("serial_no") {
                return bad("wechat params require appid and serial_no");
            }
            if !has_private_key {
                return bad("wechat provider requires the merchant apiclient private key (PEM)");
            }
            Ok(())
        }
        // 支付宝:应用私钥(出站签名腿)+ `params.app_id` 必填;`secret` 位存**支付宝公钥**
        // (入站通知验签用)。四件缺一即在写入期拒,不留到第一次回调才暴露。
        "alipay" => {
            if !has_private_key {
                return bad("alipay provider requires the application private key (PKCS#8 PEM)");
            }
            if params
                .get("app_id")
                .and_then(Value::as_str)
                .is_none_or(|v| v.trim().is_empty())
            {
                return bad("alipay params require app_id");
            }
            Ok(())
        }
        // SAMARIUM_V1 D8:注册表收口 —— kind 合法性 = PAYMENT_DRIVER_REGISTRY
        // 在册(DB CHECK 已随 2073 放开);未注册 = 400(AC-08)。
        other => {
            let _ = other;
            if crate::payment::payment_driver_spec(kind).is_none() {
                return bad("unknown payment driver kind (not in registry)");
            }
            Ok(())
        }
    }
}

/// SAMARIUM_V1 D8:`GET /admin/payment-drivers` —— 注册表快照(kind + 能力声明)。
async fn list_payment_drivers(_admin: AdminContext) -> Json<Value> {
    Json(serde_json::json!({
        "object": "list",
        "payment_drivers": crate::payment::PAYMENT_DRIVER_REGISTRY
            .iter()
            .map(|spec| serde_json::json!({
                "kind": spec.kind,
                "has_query": spec.has_query,
                "requires_provider_trade_no": spec.requires_provider_trade_no,
                "server_side_create": spec.server_side_create,
            }))
            .collect::<Vec<_>>(),
    }))
}

/// 入库原文 → 校验用对象(非法 JSON = Null ⇒ `is_object()` 假 ⇒ 微信臂拒)。
fn parse_params(raw: &str) -> Value {
    serde_json::from_str(raw).unwrap_or(Value::Null)
}

/// 参数对象 → 入库原文(缺省 = 空对象)。入库形态是 TEXT,但线上形态是对象 ——
/// 这层转换只在此处发生一次,调用方与本函数之外不得再有第二份 `to_string`。
fn params_of(raw: Option<Value>) -> String {
    match raw {
        Some(v) if v.is_object() => v.to_string(),
        Some(_) => String::new(), // 非对象:交给 `validate_provider` 判(微信会拒)
        None => "{}".to_string(),
    }
}

async fn create_provider(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Json(body): Json<ProviderRequest>,
) -> Result<Response, GatewayError> {
    let kind = body.kind.as_deref().ok_or_else(|| {
        GatewayError::bad_request("kind is required").with_code("payment_invalid_provider")
    })?;
    let name = body
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            GatewayError::bad_request("name is required").with_code("payment_invalid_provider")
        })?;
    let base = body
        .api_base_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            GatewayError::bad_request("api_base_url is required")
                .with_code("payment_invalid_provider")
        })?;
    // pid = 商户身份位(epay/gmpay 的 pid、微信的 mchid)。支付宝的身份在 `params.app_id`,
    // 适配器零消费 `cfg.pid` ⇒ 该方言允许留空:强填 = 让管理员编一个永不发声的数,
    // 回看时还得猜它当初是什么。其余三档缺位 = 身份不明,写入期即拒。
    let pid = body.pid.as_deref().map(str::trim).unwrap_or_default();
    if pid.is_empty() && kind != "alipay" {
        return Err(
            GatewayError::bad_request("pid is required").with_code("payment_invalid_provider")
        );
    }
    let params = params_of(body.params);
    let secret_plain = body
        .secret
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            GatewayError::bad_request("secret is required").with_code("payment_invalid_provider")
        })?;
    // 私钥是「可选列 + 按 kind 必填」:位存在与否参与校验,值只用于密封
    let private_plain = keep_if_empty(body.private_key.as_deref());
    validate_provider(kind, pid, &parse_params(&params), private_plain.is_some())?;
    // 币种/收款资产 = 通道级显式配置（UNHEXTRIUM W5；缺省保持旧行为）
    let currency = provider_currency(kind, body.currency.as_deref())?;
    let (token, network) = normalize_asset_pair(
        body.token.as_deref().unwrap_or_default(),
        body.network.as_deref().unwrap_or_default(),
    )?;
    if !token.is_empty() && matches!(kind, "wechat" | "alipay") {
        return Err(
            GatewayError::bad_request("this provider kind does not support token/network")
                .with_code("payment_invalid_asset"),
        );
    }
    let now = db::now_epoch();
    let master = app.master_secret.read().clone();
    let placeholder = crate::crypto::payment_secret::encrypt(&master, 0, secret_plain)
        .map_err(|_| secret_unavailable())?;
    // AAD 域绑定真实行 id ⇒ 「建档 + 以 id 重密封」同事务(C15:SQL 全在 commerce 仓储)
    let mut tx = app.pool.begin_with("BEGIN IMMEDIATE").await?;
    let id = topup::insert_provider_tx(
        &mut tx,
        topup::NewProvider {
            kind,
            name,
            api_base_url: base.trim_end_matches('/'),
            pid,
            secret_cipher: &placeholder,
            private_key_cipher: None,
            params: &params,
            currency,
            network: &network,
            token: &token,
            notify_allow_cidrs: body
                .notify_allow_cidrs
                .as_deref()
                .unwrap_or_default()
                .trim(),
            enabled: body.enabled.unwrap_or(false),
        },
        now,
    )
    .await
    .map_err(provider_write_error)?;
    let cipher = crate::crypto::payment_secret::encrypt(&master, id, secret_plain)
        .map_err(|_| secret_unavailable())?;
    // 私钥同域另列(AAD `hermes-router:payment:{id}`);None = 该行确实没有私钥(不落空串密文)
    let private_cipher = match private_plain {
        Some(pem) => Some(
            crate::crypto::payment_secret::encrypt(&master, id, pem)
                .map_err(|_| secret_unavailable())?,
        ),
        None => None,
    };
    topup::set_provider_keys_tx(&mut tx, id, Some(&cipher), private_cipher.as_deref(), now).await?;
    tx.commit().await?;
    let row = topup::provider_by_id(&app.pool, id)
        .await?
        .ok_or_else(|| GatewayError::not_found(api_err("provider disappeared")))?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "provider": provider_snapshot(&row) })),
    )
        .into_response())
}

fn secret_unavailable() -> GatewayError {
    GatewayError::new(
        StatusCode::SERVICE_UNAVAILABLE,
        api_err("payment provider secret unavailable"),
    )
    .with_code("payment_secret_unavailable")
}

/// `topup::ProviderWrite` → 契约面错误(唯一冲突 = 重名 409,其余原样冒泡)。
fn provider_write_error(e: topup::ProviderWrite) -> GatewayError {
    match e {
        topup::ProviderWrite::Conflict => {
            GatewayError::conflict("a provider with the same kind and name already exists")
                .with_code("payment_provider_conflict")
        }
        topup::ProviderWrite::Db(e) => e.into(),
    }
}

/// 必填位的「空串 = 不动」归一(可选位不经此式:空串 = 清空其值)。
fn keep_if_empty(v: Option<&str>) -> Option<&str> {
    v.map(str::trim).filter(|s| !s.is_empty())
}

/// 三态 PATCH(缺省 = 保留;显式 = 覆盖;secret 留空 = 保留原密文)。
///
/// `kind` **建档后不可变**:回调分发与对账腿选择都按 `kind` 走,而存量单的
/// 「已申报金额 + 通知信封」是在原方言下产生的 —— 改方言等于让在途单
/// 被另一种验签规则复判(结果是拒绝,但运维看到的是「通道明明配对了却收不到账」)。
async fn update_provider(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
    Json(body): Json<ProviderRequest>,
) -> Result<Json<Value>, GatewayError> {
    let existing = topup::provider_by_id(&app.pool, id).await?.ok_or_else(|| {
        GatewayError::not_found(
            api_err("payment provider not found").with_code("payment_provider_not_found"),
        )
    })?;
    let now = db::now_epoch();
    if let Some(kind) = body.kind.as_deref() {
        if kind != existing.kind {
            return Err(GatewayError::conflict(
                "provider kind is fixed at creation; create a new provider to switch protocol",
            )
            .with_code("payment_provider_conflict"));
        }
    }
    // 校验打在「本次提交后的合并事实」上(缺省位 = 存量值):否则改个名称就能把
    // 一个已缺私钥的微信通道重新盖章成「启用」,运行期才炸。
    // 「本次提交后的合并事实」= 带则用带的,否则用存量(校验与 PATCH 共用同一份,
    // 避免两处各解一次而漂移)
    let params_patch = body.params.map(|v| v.to_string());
    let merged_params_json = params_patch
        .clone()
        .unwrap_or_else(|| existing.params.clone());
    let merged_params = parse_params(&merged_params_json);
    let private_plain = keep_if_empty(body.private_key.as_deref());
    validate_provider(
        &existing.kind,
        keep_if_empty(body.pid.as_deref()).unwrap_or(existing.pid.trim()),
        &merged_params,
        private_plain.is_some() || existing.private_key_cipher.is_some(),
    )?;
    // 必填位(api_base_url / pid)的空串 = 不动;可选位(网络/令牌/CIDR)的空串 = 清空
    // UNHEXTRIUM W5：币种显式校验；token/network 触碰任一位时按合并事实成对归一
    let currency_patch = match body.currency.as_deref() {
        Some(v) => Some(provider_currency(&existing.kind, Some(v))?),
        None => None,
    };
    let asset_patch = if body.token.is_some() || body.network.is_some() {
        let (t, n) = normalize_asset_pair(
            body.token.as_deref().unwrap_or(existing.token.trim()),
            body.network.as_deref().unwrap_or(existing.network.trim()),
        )?;
        if !t.is_empty() && matches!(existing.kind.as_str(), "wechat" | "alipay") {
            return Err(GatewayError::bad_request(
                "this provider kind does not support token/network",
            )
            .with_code("payment_invalid_asset"));
        }
        Some((t, n))
    } else {
        None
    };
    let patch = topup::ProviderPatch {
        params: params_patch.as_deref(),
        name: body
            .name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty()),
        api_base_url: keep_if_empty(body.api_base_url.as_deref()),
        pid: keep_if_empty(body.pid.as_deref()),
        currency: currency_patch,
        network: asset_patch.as_ref().map(|(_, n)| n.as_str()),
        token: asset_patch.as_ref().map(|(t, _)| t.as_str()),
        notify_allow_cidrs: body.notify_allow_cidrs.as_deref().map(str::trim),
        enabled: body.enabled,
        ..Default::default()
    };
    let secret_plain = body
        .secret
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    // 补丁 + 可选重密封同事务(同 create:一次编辑不留半改状态)
    let mut tx = app.pool.begin_with("BEGIN IMMEDIATE").await?;
    topup::patch_provider_tx(&mut tx, id, &patch, now)
        .await
        .map_err(provider_write_error)?;
    if secret_plain.is_some() || private_plain.is_some() {
        let master = app.master_secret.read().clone();
        let cipher = secret_plain
            .map(|secret| crate::crypto::payment_secret::encrypt(&master, id, secret))
            .transpose()
            .map_err(|_| secret_unavailable())?;
        let private_cipher = private_plain
            .map(|pem| crate::crypto::payment_secret::encrypt(&master, id, pem))
            .transpose()
            .map_err(|_| secret_unavailable())?;
        // 两列各写自己的位(Some/None 已由 set_provider_keys_tx 区分「不动 / 清空」)
        topup::set_provider_keys_tx(
            &mut tx,
            id,
            cipher.as_deref(),
            private_cipher.as_deref(),
            now,
        )
        .await?;
    }
    tx.commit().await?;
    let row = topup::provider_by_id(&app.pool, id).await?.ok_or_else(|| {
        GatewayError::not_found(
            api_err("payment provider not found").with_code("payment_provider_not_found"),
        )
    })?;
    Ok(Json(json!({ "provider": provider_snapshot(&row) })))
}

/// 删除(**YTTERBIUM_V1 D7,业主令⑦「支付通道要求始终都支持被删除」**)。
///
/// 语义(ADR-002):
/// * 无历史单 ⇒ **物理删**(行消失,与旧行为一致);
/// * 有历史单 ⇒ **软删(归档)**:`archived_at` 置位,行仍在 ⇒
///   `wallet_topups.provider_id` 的 FK `ON DELETE RESTRICT` 不破、历史可回查,
///   列表默认过滤归档行 ⇒ 管理面「删了就没了」。
///
/// 旧形态在此处 409 拒删(`payment_provider_in_use`),与令⑦ 直接冲突 ⇒ 退役。
async fn delete_provider(
    State(app): State<PlatformState>,
    admin: AdminContext,
    Path(id): Path<i64>,
) -> Result<Json<Value>, GatewayError> {
    topup::provider_by_id(&app.pool, id).await?.ok_or_else(|| {
        GatewayError::not_found(
            api_err("payment provider not found").with_code("payment_provider_not_found"),
        )
    })?;
    let history = topup::count_topups_for_provider(&app.pool, id).await?;
    let archived = if history > 0 {
        topup::archive_provider(&app.pool, id, TimeStamp::now()).await?;
        true
    } else {
        topup::delete_provider(&app.pool, id).await?;
        false
    };
    tracing::info!(
        admin_id = %admin.0.user_id,
        provider_id = id,
        archived,
        topups = history,
        "payment provider deleted"
    );
    Ok(Json(json!({ "ok": true, "archived": archived })))
}

/// 明文回看(管理员单实体;主密钥缺失 503 fail-closed)。
async fn reveal_provider(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
) -> Result<Json<Value>, GatewayError> {
    let row = topup::provider_by_id(&app.pool, id).await?.ok_or_else(|| {
        GatewayError::not_found(
            api_err("payment provider not found").with_code("payment_provider_not_found"),
        )
    })?;
    let secret = super::payments::decrypt_provider_secret(&app, &row).await?;
    // ASTATINE_V1 D4（令④）：商户/应用私钥与 secret 同属第五密文域但不同列，
    // 编辑回填必须两列都可回看；旧响应只回 secret ⇒ 私钥永远只能「留空=保留」。
    let private_key = match row.private_key_cipher.as_deref() {
        Some(cipher) => Some(super::payments::decrypt_payment_blob(&app, row.id, cipher).await?),
        None => None,
    };
    Ok(Json(
        json!({ "secret": secret, "private_key": private_key }),
    ))
}

/// 探测(GMPay = 只读 `config` 端点;EPay = 409 诚实声明,V192)。
async fn probe_provider(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
) -> Result<Json<Value>, GatewayError> {
    let row = topup::provider_by_id(&app.pool, id).await?.ok_or_else(|| {
        GatewayError::not_found(
            api_err("payment provider not found").with_code("payment_provider_not_found"),
        )
    })?;
    let protocol = Protocol::from_kind(&row.kind).ok_or_else(|| {
        GatewayError::bad_gateway("unknown payment provider kind")
            .with_code("payment_response_unrecognized")
    })?;
    let cfg = super::payments::provider_config(&app, &row).await?;
    let timeout = std::time::Duration::from_secs(
        db::settings::payment_request_timeout_secs(&app.pool).await? as u64,
    );
    // 探测以「不可能存在的单号」打:目的是确认腿通不通,不是查某笔账
    let ok = protocol
        .query_paid(
            &app.http,
            &cfg,
            // 探测 = 「腿通不通」,不针对任何真单 ⇒ 无冻结额可比(0 = 不比)
            &crate::payment::QueryRef {
                topup_no: "__probe__",
                provider_trade_no: Some("__probe__"),
                expect_amount_micros: 0,
            },
            timeout,
        )
        .await;
    match ok {
        Err(PayError::Unsupported) => Err(GatewayError::conflict(
            "this provider kind has no probe/query leg",
        )
        .with_code("payment_probe_unsupported")),
        Ok(_) => Ok(Json(json!({ "ok": true }))),
        // check-status 对未知单回 400/10008 ⇒「服务在,单不在」= 通道可用
        Err(PayError::Rejected { code, .. }) => Ok(Json(json!({ "ok": true, "probe_code": code }))),
        Err(e) => Err(super::payments::pay_error_response(&e)),
    }
}

/// 分页字段**平铺**声明(V176 同因同修:`Query` 提取器对 `serde(flatten)` 的
/// URL 反序列化会对未知键(含 `page`/`page_size`)走 `deserialize_any`,
/// `serde_urlencoded` 不支持 ⇒ 凡带分页串恒 400 —— 台账页整页失败的形态)。
#[derive(Deserialize)]
struct OrdersQuery {
    #[serde(default)]
    page: Option<i64>,
    #[serde(default)]
    page_size: Option<i64>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    user_id: Option<String>,
    #[serde(default)]
    provider_id: Option<i64>,
    /// `1` = 只看「已收款未开通」(failure_code IS NOT NULL)
    #[serde(default)]
    unsettled: Option<i64>,
}

/// 平铺分页字段 → 共用窗口计算器(零第二份 clamp 逻辑)。
fn page_query(page: Option<i64>, page_size: Option<i64>) -> ListPageQuery {
    ListPageQuery {
        page,
        page_size,
        channel_id: None,
        q: None,
        vendor: None,
    }
}

async fn list_orders(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Query(q): Query<OrdersQuery>,
) -> Result<Json<Value>, GatewayError> {
    let (limit, offset, page, page_size) = crate::api::params::page_window(
        &app.gateway_settings.load(),
        &page_query(q.page, q.page_size),
    );
    let statuses: Vec<&str> = q.status.as_deref().into_iter().collect();
    let (rows, total) = topup::list_topups_paged(
        &app.pool,
        &statuses,
        q.user_id.as_deref(),
        q.provider_id,
        q.unsettled.unwrap_or(0) != 0,
        limit,
        offset,
    )
    .await?;
    let orders: Vec<Value> = rows
        .iter()
        .map(|r| {
            json!({
                "id": r.id,
                "topup_no": r.topup_no,
                "user_id": r.user_id,
                "provider_id": r.provider_id,
                "purpose": r.purpose,
                "plan_id": r.plan_id,
                "cycle": r.cycle_code,
                "amount_usd": db::money::micros_to_usd(r.amount_micros),
                // 通道侧两轴随行(TELLUR):对账/手工补单要对着 PSP 那侧的数核,
                // 只给 USD 入账轴 = 人民币单在管理台看不见自己该收多少(V33 域内全集)
                "currency": r.currency,
                "provider_amount": db::money::micros_to_usd(r.provider_amount_micros),
                "fx_rate": (r.fx_rate_micros > 0).then(|| r.fx_rate_micros as f64 / 1e6),
                "status": r.status,
                "provider_trade_no": r.provider_trade_no,
                "subscription_id": r.subscription_id,
                "failure_code": r.failure_code,
                "price_drift_usd": r.price_drift_micros.map(db::money::micros_to_usd),
                "expires_at": r.expires_at,
                "paid_at": r.paid_at,
                "settled_at": r.settled_at,
                "created_at": r.created_at,
            })
        })
        .collect();
    Ok(Json(
        json!({ "payment_orders": orders, "total": total, "page": page, "page_size": page_size }),
    ))
}

/// 主动补结算(GMPay;先查后结算,同一结算单点 = 幂等)。
async fn reconcile_order(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
) -> Result<Json<Value>, GatewayError> {
    let row = topup::find_topup_by_id(&app.pool, id)
        .await?
        .ok_or_else(|| {
            GatewayError::not_found(
                api_err("payment order not found").with_code("payment_order_not_found"),
            )
        })?;
    let provider = topup::provider_by_id(&app.pool, row.provider_id)
        .await?
        .ok_or_else(|| {
            GatewayError::conflict("provider unavailable").with_code("payment_provider_unavailable")
        })?;
    // 「必须有 PSP 号」这条守卫归协议(GMPay 以 trade_id 寻址;微信以我方单号寻址)。
    // 旧形态在呈现层一刀切 ⇒ 微信的对账腿结构性不可达(与后台扫描同因,根因修一次)。
    let trade_no = row.provider_trade_no.clone();
    let protocol = Protocol::from_kind(&provider.kind).ok_or_else(|| {
        GatewayError::conflict("this provider kind has no query leg")
            .with_code("payment_probe_unsupported")
    })?;
    // 「必须有 PSP 号」这条守卫归协议(GMPay 以 trade_id 寻址;微信以我方单号寻址)。
    // 旧形态在呈现层一刀切 ⇒ 微信的对账腿结构性不可达(与后台扫描同因,根因修一次)。
    if protocol.requires_provider_trade_no() && trade_no.is_none() {
        return Err(
            GatewayError::conflict("no provider trade no recorded; use settle-manual")
                .with_code("payment_reconcile_unavailable"),
        );
    }
    let cfg = super::payments::provider_config(&app, &provider).await?;
    let timeout = std::time::Duration::from_secs(
        db::settings::payment_request_timeout_secs(&app.pool).await? as u64,
    );
    let paid = protocol
        .query_paid(
            &app.http,
            &cfg,
            &crate::payment::QueryRef {
                topup_no: &row.topup_no,
                provider_trade_no: trade_no.as_deref(),
                // 同步应答也是「申报」:凡报金额必与本行冻结的通道侧额等值(V183)
                expect_amount_micros: row.provider_amount_micros,
            },
            timeout,
        )
        .await
        .map_err(|e| match e {
            PayError::Unsupported => GatewayError::conflict("this provider kind has no query leg")
                .with_code("payment_probe_unsupported"),
            other => super::payments::pay_error_response(&other),
        })?;
    let Some(psp_trade_no) = paid else {
        return Ok(Json(json!({ "settled": false })));
    };
    let out = topup::settle_manual(&app.pool, id, &psp_trade_no, db::now_epoch())
        .await
        .map_err(|e| match e {
            topup::SettleError::UnknownOrder => GatewayError::not_found(
                api_err("payment order not found").with_code("payment_order_not_found"),
            ),
            topup::SettleError::AmountMismatch => {
                GatewayError::conflict("trade no does not match the frozen order amount")
                    .with_code("payment_notify_amount_mismatch")
            }
            topup::SettleError::BadState | topup::SettleError::Duplicate => {
                GatewayError::conflict("order is not settleable")
                    .with_code("payment_notify_bad_state")
            }
            topup::SettleError::Db(e) => e.into(),
        })?;
    Ok(Json(
        json!({ "settled": true, "outcome": outcome_label(&out) }),
    ))
}

#[derive(Deserialize)]
struct SettleManualRequest {
    provider_trade_no: String,
    /// 显式知情确认(缺省拒;AC-19)
    force: Option<bool>,
}

/// 手工补单(Q5 ★A):库内禁输入金额(必须等于冻结报价),force 显式,审计留痕。
async fn settle_manual(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
    Json(body): Json<SettleManualRequest>,
) -> Result<Json<Value>, GatewayError> {
    if body.force != Some(true) {
        return Err(GatewayError::conflict(
            "manual settlement requires explicit force=true confirmation",
        )
        .with_code("payment_manual_confirm_required"));
    }
    // 存在性守卫(settle_manual 对 UnknownOrder 另有同码守护,双闸同码)
    let _row = topup::find_topup_by_id(&app.pool, id)
        .await?
        .ok_or_else(|| {
            GatewayError::not_found(
                api_err("payment order not found").with_code("payment_order_not_found"),
            )
        })?;
    let out =
        topup::settle_manual(
            &app.pool,
            id,
            body.provider_trade_no.trim(),
            db::now_epoch(),
        )
        .await
        .map_err(|e| match e {
            topup::SettleError::UnknownOrder => GatewayError::not_found(
                api_err("payment order not found").with_code("payment_order_not_found"),
            ),
            topup::SettleError::AmountMismatch => {
                GatewayError::conflict("trade no does not match the frozen order amount")
                    .with_code("payment_notify_amount_mismatch")
            }
            topup::SettleError::BadState => GatewayError::conflict("order is not settleable")
                .with_code("payment_notify_bad_state"),
            topup::SettleError::Duplicate => GatewayError::conflict("order already settled")
                .with_code("payment_notify_bad_state"),
            topup::SettleError::Db(e) => e.into(),
        })?;
    Ok(Json(
        json!({ "settled": true, "outcome": outcome_label(&out) }),
    ))
}

async fn cancel_order(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
) -> Result<Json<Value>, GatewayError> {
    let ok = topup::cancel_pending(&app.pool, id, db::now_epoch()).await?;
    if !ok {
        return Err(
            GatewayError::conflict("only pending orders can be canceled")
                .with_code("payment_notify_bad_state"),
        );
    }
    Ok(Json(json!({ "ok": true })))
}

async fn list_attempts(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Query(q): Query<AttemptsQuery>,
) -> Result<Json<Value>, GatewayError> {
    let (limit, offset, page, page_size) = crate::api::params::page_window(
        &app.gateway_settings.load(),
        &page_query(q.page, q.page_size),
    );
    let (rows, total) = topup::list_attempts_paged(
        &app.pool,
        q.provider_id,
        q.outcome.as_deref(),
        limit,
        offset,
    )
    .await?;
    Ok(Json(json!({
        "attempts": rows,
        "total": total,
        "page": page,
        "page_size": page_size,
    })))
}

#[derive(Deserialize)]
struct AttemptsQuery {
    #[serde(default)]
    page: Option<i64>,
    #[serde(default)]
    page_size: Option<i64>,
    #[serde(default)]
    provider_id: Option<i64>,
    #[serde(default)]
    outcome: Option<String>,
}

fn outcome_label(out: &topup::SettleOutcome) -> &'static str {
    match out {
        topup::SettleOutcome::Duplicate => "duplicate",
        topup::SettleOutcome::Settled { .. } => "settled",
    }
}
