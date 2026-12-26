//! 支付域用户呈现 + 回调面(BISMUTH_V1,任务书 §7.8/§7.9)。
//!
//! 契约:
//! * `GET /v1/payment/providers` — 启用通道目录(零密钥材料,仅 JWT);
//! * `POST /v1/payment/orders` — 创建充值单(**Idempotency-Key 必填**,新
//!   `SCOPE_PAYMENT_CREATE`);金额由服务端裁定(充值档走 settings 界,直购
//!   取计划现价,客户端金额永不入账,V183);创建腿 201(RFC 9110 §15.5.5);
//! * `GET /v1/payment/orders/{topup_no}` — 本人单状态(他人单与不存在同码防枚举);
//! * `GET|POST /payments/notify/{provider_id}` — **免鉴权**回调腿(public_routes
//!   装配,先例 `upstream_oauth.rs::public_routes`):限流 → 密钥解密 fail-closed →
//!   双形态验签 → 源 CIDR 白名单 → 结算单点(金额等值进谓词,V183/V184);
//!   ack = 200 纯文本 `success`(上游判据 `ok|success` 的子集,worker.go:258)。
//!
//! 回调格式由订单上的 `payment_type` 决定、与创建腿无关(上游 orders_mdb.go:59-61)
//! ⇒ 解析器按**形态双注册**:GET=query(EPay 形态)与 POST=json|form(GMPay 形态)
//! 各自独立验签,V-005 的可达态由构造覆盖。

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::db::{self, idempotency, topup};
use crate::error::GatewayError;
use crate::payment::{
    CreateOrder, NotifyRaw, PayError, PaymentFact, Protocol, ProviderConfig, Reject,
};
use crate::rates;
use crate::PlatformState;
use hermes_router_http_auth::AuthContext;

/// 官方错误信封助手(同 economy.rs 逐字形态)。
fn api_err(msg: &str) -> crate::error::ApiError {
    crate::error::ApiError::new(msg, crate::error::ERROR_TYPE_INVALID_REQUEST)
}

fn reject_response(reject: &Reject) -> Response {
    let (status, message) = match reject {
        Reject::NoSignature | Reject::BadSignature => {
            (StatusCode::FORBIDDEN, "signature verification failed")
        }
        Reject::BadParams => (StatusCode::BAD_REQUEST, "malformed notification"),
        Reject::NotSuccess => (
            StatusCode::CONFLICT,
            "notification does not report a successful payment",
        ),
    };
    (
        status,
        Json(json!({
            "error": {"message": message, "type": "invalid_request_error", "code": "payment_notify_rejected"}
        })),
    )
        .into_response()
}

pub(crate) fn pay_error_response(e: &PayError) -> GatewayError {
    match e {
        PayError::Transport(_) => GatewayError::bad_gateway("payment gateway unreachable")
            .with_code("payment_gateway_unavailable"),
        // 稳定码闭集纪律:PSP 业务码进 message(诊断面),code 面保持可枚举
        PayError::Rejected { code, message } => {
            GatewayError::bad_gateway(&format!("payment gateway rejected ({code}): {message}"))
                .with_code("payment_rejected_by_gateway")
        }
        PayError::Shape(_) => GatewayError::bad_gateway("unrecognized gateway response")
            .with_code("payment_response_unrecognized"),
        // PSP 终态失败:对账腿内部消化(落 failed);若经探测腿外显则按 409 报告
        PayError::Terminal(reason) => {
            GatewayError::conflict(reason).with_code("payment_order_terminal_failure")
        }
        // 不可达调用点:呈现层在调用前按 kind 分派(目录腿 409)
        PayError::Unsupported => GatewayError::conflict("this provider kind has no query leg")
            .with_code("payment_probe_unsupported"),
    }
}

// ─── 用户面(仅 JWT)────────────────────────────────────────────────────────

pub fn routes() -> Router<PlatformState> {
    Router::new()
        .route("/payment/providers", get(list_providers))
        .route("/payment/orders", get(list_orders).post(create_order))
        .route("/payment/orders/{topup_no}", get(get_order))
        .route("/payment/orders/{topup_no}/cancel", post(cancel_order))
}

/// 领域错误 → 呈现错误单点(建单与闸共用;禁两处手抄映射)。
fn topup_error(e: topup::TopupError) -> GatewayError {
    match e {
        topup::TopupError::ProviderNotFound => GatewayError::not_found(
            api_err("payment provider not found").with_code("payment_provider_not_found"),
        ),
        topup::TopupError::ProviderDisabled => {
            GatewayError::conflict("payment provider is unavailable; contact the administrator")
                .with_code("payment_provider_unavailable")
        }
        topup::TopupError::PlanNotFound => GatewayError::not_found(api_err("plan not found")),
        topup::TopupError::CycleNotOffered => {
            GatewayError::bad_request("this plan does not offer the requested billing cycle")
                .with_code("cycle_not_offered")
        }
        topup::TopupError::FxUnconfigured => GatewayError::bad_request(
            "this channel settles in CNY but no conversion rate is configured",
        )
        .with_code("payment_fx_unconfigured"),
        topup::TopupError::PendingLimitExceeded {
            limit,
            existing_topup_no,
        } => {
            let msg = match existing_topup_no {
                Some(no) => format!(
                    "you already have {limit} pending payment order(s); continue or cancel {no} first"
                ),
                None => format!("you already have {limit} pending payment order(s)"),
            };
            GatewayError::conflict(&msg).with_code("payment_order_limit_reached")
        }
        topup::TopupError::DailyLimitExceeded {
            limit_micros,
            used_micros,
        } => GatewayError::conflict(&format!(
            "daily topup limit exceeded (limit {}, used {})",
            limit_micros / 1_000_000,
            used_micros / 1_000_000
        ))
        .with_code("payment_daily_limit_exceeded"),
        topup::TopupError::InvalidAmount => {
            GatewayError::bad_request("amount out of configured bounds")
                .with_code("payment_amount_out_of_range")
        }
        topup::TopupError::Db(e) => e.into(),
    }
}

/// `GET /v1/payment/providers` 启用通道目录(零 pid/零密文;金额界随行 =
/// 前端唯一来源,V196)。
async fn list_providers(
    State(app): State<PlatformState>,
    _auth: AuthContext,
) -> Result<Json<Value>, GatewayError> {
    let min = db::settings::payment_topup_min_usd(&app.pool).await?;
    let max = db::settings::payment_topup_max_usd(&app.pool).await?;
    let rows = topup::list_providers(&app.pool, true).await?;
    let providers: Vec<Value> = rows
        .iter()
        .map(|p| {
            json!({
                "id": p.id,
                "kind": p.kind,
                "name": p.name,
                "currency": p.currency,
                // UNHEXTRIUM W5：通道级收款资产（空 = PSP 自选/占位单）
                "network": p.network,
                "token": p.token,
                "topup_min_usd": min,
                "topup_max_usd": max,
            })
        })
        .collect();
    Ok(Json(json!({ "providers": providers })))
}

#[derive(Deserialize)]
struct CreateOrderRequest {
    provider_id: i64,
    /// 仅 `'topup'`(充钱包)；`'plan'` 直购腿随订阅计划删除（IRIDIUM_V1 令⑬）。
    purpose: String,
    // 兼容保留：旧客户端可继续提交，服务端忽略（不再有订阅可购）。
    plan_id: Option<i64>,
    cycle: Option<String>,
    /// 充值额(USD 十进制;仅 purpose='topup' 生效且被 settings 界 clamp)
    amount_usd: Option<f64>,
    name: Option<String>,
}

/// `POST /v1/payment/orders`(201;快照契约 `{topup:{…}}`,ATLAS D3)。
async fn create_order(
    State(app): State<PlatformState>,
    auth: AuthContext,
    headers: HeaderMap,
    peer: hermes_router_http_auth::TrustedPeer,
    Json(body): Json<CreateOrderRequest>,
) -> Result<Response, GatewayError> {
    // WO-153 令②(业主:充值/提现「开关仅实现一个」):充值入口闸 = **唯一**开关。
    // 旧形态 `payment_enabled`(收款总闸)+ `topup_enabled`(入口闸)双闸并存、
    // 两闸全开才可充值 —— 同义重复且能被误开一半;本批收敛为单键。
    if !db::settings::topup_enabled(&app.pool).await? {
        return Err(GatewayError::forbidden("online topup is disabled").with_code("topup_disabled"));
    }
    // WO-156 令①:创建频率闸(键 = user_id;429 + Retry-After + X-RateLimit-*)
    let create_rpm = db::settings::payment_create_rpm(&app.pool).await?;
    if let Some(err) = rates::rpm_reject(
        &app.shared_limiters.payment_create,
        auth.user_id.clone(),
        create_rpm,
        |wait| format!("too many payment orders; retry in {wait}s"),
    )
    .await
    {
        return Err(err);
    }
    // UNTRIHEXIUM_V1 令②:防御性复查「有效充值配置」(PUT 写入口校验的建单侧
    // 镜像,fail-closed —— 直改库绕过 PUT 时此处仍拒)。
    {
        let providers = hermes_router_commerce::topup::enabled_provider_count(&app.pool).await?;
        if providers == 0 {
            return Err(GatewayError::forbidden(
                "online topup is enabled but no payment provider is configured",
            )
            .with_code("topup_provider_missing"));
        }
    }
    if body.purpose != "topup" {
        // IRIDIUM_V1 令⑬：订阅直购已删除 —— 稳定码保留，语义改为「该意图不存在」。
        return Err(
            GatewayError::bad_request("subscription purchase is no longer supported")
                .with_code("invalid_payment_purpose"),
        );
    }
    // 金额裁定(服务端单源,V183):充值档 = settings 界 clamp
    let amount_micros = {
        let usd = body.amount_usd.ok_or_else(|| {
            GatewayError::bad_request("amount_usd is required")
                .with_code("payment_amount_out_of_range")
        })?;
        if !usd.is_finite() || usd <= 0.0 {
            return Err(GatewayError::bad_request("amount must be positive")
                .with_code("payment_amount_out_of_range"));
        }
        let micros = db::money::usd_to_micros(usd);
        let min = db::settings::payment_topup_min_usd(&app.pool).await? * 1_000_000;
        let max = db::settings::payment_topup_max_usd(&app.pool).await? * 1_000_000;
        if micros < min || micros > max {
            return Err(GatewayError::bad_request("amount out of configured bounds")
                .with_code("payment_amount_out_of_range"));
        }
        micros
    };
    let ttl = db::settings::payment_order_ttl_secs(&app.pool).await?;
    let max_pending = db::settings::payment_max_pending_orders(&app.pool).await?;
    let daily_limit_micros = db::settings::payment_daily_limit_usd(&app.pool).await? * 1_000_000;
    // 幂等(Key 必填:双击 = 两笔待付单的防呆;资金写本身在结算腿)
    let fingerprint = json!({
        "provider_id": body.provider_id,
        "purpose": body.purpose,
        "plan_id": body.plan_id,
        "cycle": body.cycle,
        "amount_micros": amount_micros,
    })
    .to_string();
    let guard = idempotency::IdempotencyKey::from_parts(
        headers.get("idempotency-key").and_then(|v| v.to_str().ok()),
        "POST",
        "payment/orders",
        &fingerprint,
    )
    .map_err(|code| {
        GatewayError::bad_request("idempotency key must be at most 200 chars").with_code(code)
    })?
    .ok_or_else(|| {
        GatewayError::bad_request("Idempotency-Key header is required")
            .with_code("idempotency_key_required")
    })?;
    let now = db::now_epoch();
    // 折算率只在人民币通道上参与建单(TELLUR §3.2):USD 单连读都不读该键 ⇒ 零额外耦合,
    // 且「率未配置」这一失败只可能来自真正需要它的通道,不会误伤存量美元通道。
    // 通道存在性仍由 commerce 在同事务内判(此处读到的币种只是决策输入)。
    let provider_currency = topup::provider_by_id(&app.pool, body.provider_id)
        .await?
        .map(|p| p.currency)
        .unwrap_or_else(|| "usd".to_string());
    let fx_rate_micros = if provider_currency == "cny" {
        db::settings::payment_cny_per_usd_micros(&app.pool).await?
    } else {
        0
    };
    let mut tx = app.pool.begin_with("BEGIN IMMEDIATE").await?;
    match idempotency::begin(
        &mut tx,
        &auth.user_id,
        idempotency::SCOPE_PAYMENT_CREATE,
        guard.key(),
        guard.request_fingerprint(),
        now,
    )
    .await?
    {
        idempotency::BeginOutcome::Replay { status, body } => {
            tx.commit().await?;
            return Ok(crate::utils::idempotency_replayed(status, body));
        }
        idempotency::BeginOutcome::Conflict => {
            return Err(GatewayError::conflict(
                "this Idempotency-Key was already used with a different request",
            )
            .with_code("idempotency_key_conflict"));
        }
        idempotency::BeginOutcome::Fresh => {}
    }
    topup::enforce_topup_limits_tx(
        &mut tx,
        &auth.user_id,
        amount_micros,
        max_pending,
        daily_limit_micros,
        now,
    )
    .await
    .map_err(topup_error)?;
    let row = topup::create_topup_tx(
        &mut tx,
        &auth.user_id,
        body.provider_id,
        &body.purpose,
        body.plan_id,
        None,
        amount_micros,
        fx_rate_micros,
        ttl,
        now,
    )
    .await
    .map_err(topup_error)?;
    tx.commit().await?;
    app.metrics.inc_payment_orders();
    // 出站在订单落库之后;失败 ⇒ 作废待付单(零悬挂,零假单)。资金路径每一步
    // 显式分派 + error 日志(G-7 可观测;隐式 `?` 会把故障吞成无码 500)
    let provider = match topup::provider_by_id(&app.pool, body.provider_id).await {
        Ok(Some(p)) => p,
        Ok(None) => {
            return Err(GatewayError::not_found(
                api_err("payment provider not found").with_code("payment_provider_not_found"),
            ));
        }
        Err(e) => {
            tracing::error!(error = %e, stage = "provider_read", "payment order create failed");
            return Err(e.into());
        }
    };
    let cfg = match provider_config(&app, &provider).await {
        Ok(cfg) => cfg,
        Err(e) => {
            tracing::error!(stage = "provider_config", "payment order create failed");
            return Err(e);
        }
    };
    // 回调/回跳地址单源 = 访问域派生(`iam::resolve_oauth_base`:显式配置 →
    // 受信代理 Host/XFH → 裸 Host;与 OAuth 同一件「本次访问域是什么」的事,禁第二份)
    let origin = app
        .oauth_base
        .resolve_oauth_base(app.config.public_base_url.as_deref(), &headers, peer.0)
        .map(|(base, _)| base)
        .ok_or_else(|| {
            GatewayError::bad_request(
                "server cannot resolve its public origin; set --public-base-url",
            )
            .with_code("payment_origin_unresolved")
        })?;
    // SAMARIUM_V1 D9(实弹取证):内网自建 PSP(如 GMPay 部署于局域网)无法回访
    // 网关的派生 origin —— PSP 侧 SSRF 守卫(上游 url_guard.go)拒私网 notify_url
    // = 10041。通道 `params.notify_base_url` = **显式回调基址覆写**(运维开口,
    // 与 `--public-base-url` 同一「部署知道自己的地址」语义;空 = 维持派生单源)。
    let provider_params: Value =
        serde_json::from_str(provider.params.trim()).unwrap_or(Value::Null);
    let notify_origin = provider_params
        .get("notify_base_url")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| origin.clone());
    let notify_url = format!("{}/payments/notify/{}", notify_origin, provider.id);
    // OGANESSON_V1 T2.3:支付结果页在**控制台域**(前后端分域时不经 API 域)。
    let console_origin = app
        .config
        .console_base_url
        .as_deref()
        .map(|base| base.trim_end_matches('/').to_string())
        .unwrap_or_else(|| origin.clone());
    let return_url = format!("{}/payments/{}", console_origin, row.topup_no);
    let protocol = Protocol::from_kind(&provider.kind).ok_or_else(|| {
        GatewayError::bad_gateway("unknown payment provider kind")
            .with_code("payment_response_unrecognized")
    })?;
    let timeout = std::time::Duration::from_secs(
        db::settings::payment_request_timeout_secs(&app.pool).await? as u64,
    );
    let checkout = match protocol
        .create(
            &app.http,
            &cfg,
            &CreateOrder {
                topup_no: &row.topup_no,
                amount_micros: row.amount_micros,
                // 通道侧应收额(微信按分报这个数;入账轴仍是上一行,永不互换 —— V183)
                provider_amount_micros: row.provider_amount_micros,
                name: body.name.as_deref(),
                notify_url: &notify_url,
                return_url: Some(&return_url),
            },
            timeout,
        )
        .await
    {
        Ok(c) => c,
        Err(e) => {
            tracing::error!(error = ?e, stage = "psp_create", "payment order create failed");
            let _ = topup::cancel_pending(&app.pool, row.id, db::now_epoch()).await;
            return Err(pay_error_response(&e));
        }
    };
    // 载体回写(TELLUR 批次二):`code_url` 只在建单应答出现一次,不落表则用户刷新
    // 结果页就再也拿不回二维码;交易号可缺(微信建单期无号,查询以我方单号寻址)。
    // V-SM-19:落库前过 SSRF 守卫 —— PSP 回包指向私网/loopback(实测 GMPay 会
    // 回 `http://192.0.2.10:8000/...`)时拒绝;内网自建 PSP 可经 settings
    // `payment_checkout_guard_bypassed` 显式豁免(出厂 false = 守卫恒开)。
    let guard_bypassed = db::settings::payment_checkout_guard_bypassed(&app.pool).await?;
    if let Err(e) = crate::payment::validate_checkout_url(&checkout.payment_url, guard_bypassed) {
        tracing::error!(error = ?e, url_host = %url::Url::parse(&checkout.payment_url).map(|u| u.host_str().unwrap_or("").to_string()).unwrap_or_default(), stage = "checkout_url_guard", "payment order create failed");
        let _ = topup::cancel_pending(&app.pool, row.id, db::now_epoch()).await;
        return Err(pay_error_response(&e));
    }
    if let Err(e) = topup::attach_checkout(
        &app.pool,
        row.id,
        checkout.provider_trade_no.as_deref(),
        checkout.kind.as_str(),
        &checkout.payment_url,
    )
    .await
    {
        tracing::error!(error = %e, stage = "attach_checkout", "payment order create failed");
        return Err(e.into());
    }
    let fresh = match topup::find_topup_by_no(&app.pool, &row.topup_no).await {
        Ok(f) => f,
        Err(e) => {
            tracing::error!(error = %e, stage = "reread", "payment order create failed");
            return Err(e.into());
        }
    };
    let snapshot = json!({ "topup": topup_snapshot(fresh.unwrap_or(row)) });
    // 首响应与幂等记账同一枚表达式(R6b 单源;回放腿吃库内 status)
    let ok_status = StatusCode::CREATED;
    let mut tx = app.pool.begin_with("BEGIN IMMEDIATE").await?;
    idempotency::complete(
        &mut tx,
        &auth.user_id,
        idempotency::SCOPE_PAYMENT_CREATE,
        guard.key(),
        ok_status.as_u16(),
        &snapshot,
    )
    .await?;
    tx.commit().await?;
    Ok((ok_status, Json(snapshot)).into_response())
}

/// `GET /v1/payment/orders/{topup_no}`:本人单状态(归属不符与不存在同码防枚举)。
async fn get_order(
    State(app): State<PlatformState>,
    auth: AuthContext,
    Path(topup_no): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    let row = topup::find_topup_by_no(&app.pool, &topup_no)
        .await?
        .filter(|r| r.user_id == auth.user_id)
        .ok_or_else(|| {
            GatewayError::not_found(
                api_err("payment order not found").with_code("payment_order_not_found"),
            )
        })?;
    Ok(Json(json!({ "topup": topup_snapshot(row) })))
}

/// `GET /v1/payment/orders`:本人支付单列表(WO-156 令①;倒序分页,可按状态筛选)。
#[derive(Debug, Deserialize)]
struct ListOrdersQuery {
    status: Option<String>,
    page: Option<i64>,
    page_size: Option<i64>,
}

async fn list_orders(
    State(app): State<PlatformState>,
    auth: AuthContext,
    Query(q): Query<ListOrdersQuery>,
) -> Result<Json<Value>, GatewayError> {
    // UNHEXBIUM W2(令②):`status` 接受**逗号分隔集合**(空 = 不过滤)——
    // 用户面历史单 = 终态集合;逐枚入闭集校验,任一非法 = 400。
    let mut statuses: Vec<&str> = Vec::new();
    if let Some(raw) = q.status.as_deref() {
        for s in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            if !matches!(
                s,
                "pending" | "paid" | "settled" | "expired" | "canceled" | "failed"
            ) {
                return Err(GatewayError::bad_request(
                    "status must be pending, paid, settled, expired, canceled or failed",
                )
                .with_code("invalid_payment_status"));
            }
            statuses.push(s);
        }
    }
    let page = q.page.unwrap_or(1).max(1);
    let page_size = q.page_size.unwrap_or(20).clamp(1, 100);
    let (rows, total) = topup::list_topups_paged(
        &app.pool,
        &statuses,
        Some(&auth.user_id),
        None,
        false,
        page_size,
        (page - 1) * page_size,
    )
    .await?;
    let names: std::collections::HashMap<i64, String> = topup::list_providers(&app.pool, false)
        .await?
        .into_iter()
        .map(|p| (p.id, p.name))
        .collect();
    let orders: Vec<Value> = rows
        .into_iter()
        .map(|row| {
            let provider_id = row.provider_id;
            let provider_name = names.get(&provider_id).cloned().unwrap_or_default();
            let mut v = topup_snapshot(row);
            v["provider_id"] = json!(provider_id);
            v["provider_name"] = json!(provider_name);
            v
        })
        .collect();
    Ok(Json(json!({
        "orders": orders,
        "total": total,
        "page": page,
        "page_size": page_size,
    })))
}

/// `POST /v1/payment/orders/{topup_no}/cancel`:本人取消待付单(WO-156 令①)。
/// 幂等:已取消回 200 当前单;跨用户/不存在同 404;非 pending 409。
async fn cancel_order(
    State(app): State<PlatformState>,
    auth: AuthContext,
    Path(topup_no): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    match topup::cancel_pending_for_user(&app.pool, &topup_no, &auth.user_id, db::now_epoch())
        .await?
    {
        topup::CancelOutcome::Canceled(row) | topup::CancelOutcome::AlreadyCanceled(row) => {
            Ok(Json(json!({ "topup": topup_snapshot(row) })))
        }
        topup::CancelOutcome::NotCancelable(row) => Err(GatewayError::conflict(&format!(
            "payment order is {} and cannot be canceled",
            row.status
        ))
        .with_code("payment_order_not_cancellable")),
        topup::CancelOutcome::NotFound => Err(GatewayError::not_found(
            api_err("payment order not found").with_code("payment_order_not_found"),
        )),
    }
}

pub(crate) fn topup_snapshot(row: topup::TopupRow) -> Value {
    // 载体只在「还能付」的两态出(`pending|expired`):已付/已作废的单继续给 PSP 地址
    // = 诱导重复付款。形态与原文都取建行时写入的那两列,不在此处按通道现推
    // (通道后来改方言不得回溯改写历史单的呈现形态)。
    let payable = matches!(row.status.as_str(), "pending" | "expired");
    let checkout_url = if payable {
        row.checkout_payload.as_str()
    } else {
        ""
    };
    json!({
        "topup_no": row.topup_no,
        "purpose": row.purpose,
        "plan_id": row.plan_id,
        "cycle": row.cycle_code,
        "amount_usd": db::money::micros_to_usd(row.amount_micros),
        // 通道侧两轴如实外显(TELLUR):入账额恒为上面的 amount_usd,这里只说明
        // 「那侧收多少、按哪个率」—— 前端零换算,禁自己拿率再乘一遍(V196/BI-15)
        // TG05/D3(M1):provider_amount/fx_rate 的 micro = 1e-6 主单位(CNY 通道),
        // 币种语义由相邻 currency 字段显式承载,禁借 USD 名(micros_to_usd)出线
        "currency": row.currency,
        "provider_amount": db::money::micros_to_major_units(row.provider_amount_micros),
        "fx_rate": (row.fx_rate_micros > 0).then(|| db::money::micros_to_major_units(row.fx_rate_micros)),
        "status": row.status,
        "failure_code": row.failure_code,
        "subscription_id": row.subscription_id,
        "price_drift_usd": row.price_drift_micros.map(db::money::micros_to_usd),
        "expires_at": row.expires_at,
        "paid_at": row.paid_at,
        "settled_at": row.settled_at,
        "canceled_at": row.canceled_at,
        "canceled_by": row.canceled_by,
        "checkout_url": checkout_url,
        "checkout_kind": payable.then_some(row.checkout_kind.as_str()).filter(|k| !k.is_empty()),
    })
}

// ─── 共享助手 ──────────────────────────────────────────────────────────────

/// 第五密文域解密单源(AAD `hermes-router:payment:{id}`;503 fail-closed,零降级,V195)。
/// `secret_cipher`(验签密钥 / APIv3 密钥)与 `private_key_cipher`(商户 RSA 私钥)
/// **同域不同列**,故共用此口:两列任何一列解不开都 = 通道不可用,不得半开工。
pub(crate) async fn decrypt_payment_blob(
    app: &PlatformState,
    provider_id: i64,
    cipher: &[u8],
) -> Result<String, GatewayError> {
    let master = app.master_secret.read().clone();
    crate::crypto::payment_secret::decrypt(&master, provider_id, cipher).map_err(|e| {
        tracing::error!(provider_id, error = %e, "payment secret decrypt failed");
        GatewayError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            api_err("payment provider secret unavailable"),
        )
        .with_code("payment_secret_unavailable")
    })
}

/// 密钥解密 fail-closed(明文回看腿与适配器装配共用)。
pub(crate) async fn decrypt_provider_secret(
    app: &PlatformState,
    provider: &topup::ProviderRow,
) -> Result<String, GatewayError> {
    decrypt_payment_blob(app, provider.id, &provider.secret_cipher).await
}

/// 适配器配置装配单源:解密 + `params` 原文装载 + 私钥列可选解出。
///
/// 四站共用(建单 / 入站回调 / 管理端探测 / 对账)。旧形态是「每站各自 decrypt 再手拼
/// 一份 `ProviderConfig`」⇒ TELLUR 新增私钥列要改四处,漏一处就是「某条腿永远拿不到
/// 私钥」的半坏态(签名腿单独失效,是最难查的那类缺陷)。
pub(crate) async fn provider_config(
    app: &PlatformState,
    provider: &topup::ProviderRow,
) -> Result<ProviderConfig, GatewayError> {
    let secret = decrypt_provider_secret(app, provider).await?;
    let private_key_pem = match &provider.private_key_cipher {
        Some(cipher) => Some(decrypt_payment_blob(app, provider.id, cipher).await?),
        None => None,
    };
    // `params` 的键形状归适配器(微信取 appid/serial_no);本层只负责「解出原文」。
    // 非法 JSON = 空对象 ⇒ 适配器按缺参拒(配置错在协议侧如实成档,不在此处猜)
    let params = serde_json::from_str(&provider.params).unwrap_or(Value::Null);
    Ok(ProviderConfig {
        pid: provider.pid.clone(),
        secret,
        api_base_url: provider.api_base_url.clone(),
        currency: provider.currency.clone(),
        network: provider.network.clone(),
        token: provider.token.clone(),
        params,
        private_key_pem,
    })
}

/// 回调源白名单判定(空 = 不判;复用 `shared::net::Cidr` 原语,禁手写网段匹配)。
pub(crate) fn cidr_allows(list: &str, ip: &str) -> bool {
    let Ok(addr) = ip.parse::<std::net::IpAddr>() else {
        return false;
    };
    list.split(',')
        .filter_map(|raw| hermes_core_primitives::net::Cidr::parse(raw.trim()))
        .any(|c| c.matches(addr))
}

// ─── 回调面(免鉴权;public_routes 装配)────────────────────────────────────

pub fn public_routes() -> Router<PlatformState> {
    Router::new().route("/payments/notify/{provider_id}", get(notify).post(notify))
}

#[derive(Deserialize)]
struct NotifyPath {
    provider_id: i64,
}

/// 回调腿(限流 → 通道存在性 → 密钥 fail-closed → 双形态验签 → 源白名单 →
/// 结算单点 → 台账;任务书 §7.9 逐条对应)。
#[allow(clippy::too_many_arguments)]
async fn notify(
    State(app): State<PlatformState>,
    ip: hermes_router_http_auth::ClientIp,
    Path(NotifyPath { provider_id }): Path<NotifyPath>,
    headers: HeaderMap,
    query: axum::extract::Query<std::collections::HashMap<String, String>>,
    raw: axum::body::Bytes,
) -> Response {
    let now = db::now_epoch();
    // ① 来源 IP 限流(WO-156 令①;公开面必设闸 —— 旧「永不限流」判据作废)。
    //    合法 PSP 重投频率远低于缺省 120/min;超窗 429,PSP 按其策略重试。
    let notify_rpm = match db::settings::payment_notify_rpm(&app.pool).await {
        Ok(v) => v,
        Err(e) => return GatewayError::from(e).into_response(),
    };
    if let Some(err) = rates::rpm_reject(
        &app.shared_limiters.payment_notify,
        ip.0.clone(),
        notify_rpm,
        |wait| format!("payment notification rate limited; retry in {wait}s"),
    )
    .await
    {
        return err.into_response();
    }
    // ② 通道存在性(未启用与不存在同态 404,不泄露差别)
    let provider = match topup::provider_by_id(&app.pool, provider_id).await {
        Ok(Some(p)) if p.enabled == 1 => p,
        _ => {
            // CURIUM D9(CU-22):审计写入禁静默 —— 失败必须可见(可观测面归因)
            if let Err(e) = topup::record_attempt(
                &app.pool,
                provider_id,
                None,
                "rejected_provider_disabled",
                Some(&ip.0),
                "n/a",
                None,
                now,
            )
            .await
            {
                tracing::error!(error = %e, "payment attempt audit write failed");
            }
            app.metrics.inc_payment_notify("rejected_provider_disabled");
            return (
                StatusCode::NOT_FOUND,
                Json(json!({"error":{"message":"unknown payment provider","type":"invalid_request_error","code":"payment_provider_not_found"}})),
            )
                .into_response();
        }
    };
    // ③ 密钥解密 fail-closed(服务端故障,不记攻击台账)
    let cfg = match provider_config(&app, &provider).await {
        Ok(cfg) => cfg,
        Err(e) => return e.into_response(),
    };
    // ④ 载体归一:GET=query(EPay 形态)/ POST json|form(GMPay 形态)——按形态双注册
    let content_type = headers
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let (raw_notify, pairs) = if content_type.contains("application/json") {
        match serde_json::from_slice::<Value>(&raw) {
            Ok(v) => {
                let pairs = json_to_pairs(&v);
                (NotifyRaw::Json(v), pairs)
            }
            Err(_) => {
                return reject_simple(
                    &app,
                    provider.id,
                    None,
                    "rejected_signature",
                    &ip.0,
                    "malformed json",
                )
                .await;
            }
        }
    } else {
        let mut pairs: Vec<(String, String)> = query
            .0
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        if content_type.contains("application/x-www-form-urlencoded") {
            for (k, v) in url::form_urlencoded::parse(&raw) {
                if !pairs.iter().any(|(ek, _)| ek == &k) {
                    pairs.push((k.into_owned(), v.into_owned()));
                }
            }
        }
        if pairs.is_empty() {
            return reject_simple(
                &app,
                provider.id,
                None,
                "rejected_signature",
                &ip.0,
                "no parameters",
            )
            .await;
        }
        (NotifyRaw::Pairs(pairs.clone()), pairs)
    };
    // ⑤ 源 CIDR 白名单(可选;复用受信代理同形的 Cidr 原语)
    if !provider.notify_allow_cidrs.trim().is_empty()
        && !cidr_allows(&provider.notify_allow_cidrs, &ip.0)
    {
        return reject_simple(
            &app,
            provider.id,
            None,
            "rejected_ip",
            &ip.0,
            "source not allowlisted",
        )
        .await;
    }
    // ⑥ 验签(第一闸;先于一切写库,V184)
    let protocol = match Protocol::from_kind(&provider.kind) {
        Some(p) => p,
        None => {
            return reject_simple(
                &app,
                provider.id,
                None,
                "rejected_signature",
                &ip.0,
                "unknown kind",
            )
            .await;
        }
    };
    // 处理器级摘要(剔除签名字段;拒绝臂的台账锚 —— Ok 臂以解析器摘要为准)
    let handler_digest = crate::payment::digest_of(&crate::payment::canonical(
        &pairs
            .iter()
            .filter(|(k, _)| k != "sign" && k != "signature" && k != "sign_type")
            .cloned()
            .collect::<Vec<_>>(),
    ));
    let (fact, digest): (PaymentFact, String) = match protocol.parse_notify(&cfg, &raw_notify) {
        Ok(out) => out,
        Err(reject) => {
            let outcome = reject.outcome();
            // CURIUM D9(CU-22):审计写入禁静默 —— 失败必须可见(可观测面归因)
            if let Err(e) = topup::record_attempt(
                &app.pool,
                provider.id,
                pairs
                    .iter()
                    .find(|(k, _)| k == "out_trade_no" || k == "order_id")
                    .map(|(_, v)| v.as_str()),
                outcome,
                Some(&ip.0),
                &handler_digest,
                Some(&crate::payment::redacted_excerpt(&pairs)),
                now,
            )
            .await
            {
                tracing::error!(error = %e, "payment attempt audit write failed");
            }
            app.metrics.inc_payment_notify(outcome);
            return reject_response(&reject);
        }
    };
    // ⑦ 结算单点(金额等值进谓词;Duplicate = 幂等成功)
    let mut tx = match app.pool.begin_with("BEGIN IMMEDIATE").await {
        Ok(tx) => tx,
        Err(e) => return GatewayError::from(e).into_response(),
    };
    match topup::settle_in_tx(
        &mut tx,
        &fact.topup_no,
        provider.id,
        &fact.provider_trade_no,
        fact.captured_micros,
        now,
    )
    .await
    {
        Ok(topup::SettleOutcome::Duplicate) => {
            if let Err(e) = tx.commit().await {
                return GatewayError::from(e).into_response();
            }
            // CURIUM D9(CU-22):审计写入禁静默 —— 失败必须可见(可观测面归因)
            if let Err(e) = topup::record_attempt(
                &app.pool,
                provider.id,
                Some(&fact.topup_no),
                "duplicate",
                Some(&ip.0),
                &digest,
                None,
                now,
            )
            .await
            {
                tracing::error!(error = %e, "payment attempt audit write failed");
            }
            app.metrics.inc_payment_notify("duplicate");
            ack(protocol)
        }
        Ok(topup::SettleOutcome::Settled {
            topup: row,
            was_expired,
        }) => {
            if let Err(e) = tx.commit().await {
                return GatewayError::from(e).into_response();
            }
            if row.credited_tx_id.is_some() {
                hermes_router_db::changes::wallet(&app.pool, &row.user_id);
            }
            // CURIUM D9(CU-22):审计写入禁静默 —— 失败必须可见(可观测面归因)
            if let Err(e) = topup::record_attempt(
                &app.pool,
                provider.id,
                Some(&fact.topup_no),
                "accepted",
                Some(&ip.0),
                &digest,
                None,
                now,
            )
            .await
            {
                tracing::error!(error = %e, "payment attempt audit write failed");
            }
            app.metrics.inc_payment_notify("accepted");
            app.metrics.inc_payment_settle();
            tracing::info!(
                topup_no = %row.topup_no,
                provider_id = provider.id,
                was_expired,
                "payment settled"
            );
            ack(protocol)
        }
        Err(topup::SettleError::Duplicate) => {
            let _ = tx.rollback().await;
            // CURIUM D9(CU-22):审计写入禁静默 —— 失败必须可见(可观测面归因)
            if let Err(e) = topup::record_attempt(
                &app.pool,
                provider.id,
                Some(&fact.topup_no),
                "duplicate",
                Some(&ip.0),
                &digest,
                None,
                now,
            )
            .await
            {
                tracing::error!(error = %e, "payment attempt audit write failed");
            }
            app.metrics.inc_payment_notify("duplicate");
            ack(protocol)
        }
        Err(e) => {
            let _ = tx.rollback().await;
            let (outcome, status, code, message) = match e {
                topup::SettleError::UnknownOrder => (
                    "rejected_unknown",
                    StatusCode::NOT_FOUND,
                    "payment_order_not_found",
                    "unknown payment order",
                ),
                topup::SettleError::AmountMismatch => (
                    "rejected_amount",
                    StatusCode::CONFLICT,
                    "payment_notify_amount_mismatch",
                    "notified amount does not match the frozen order amount",
                ),
                topup::SettleError::BadState => (
                    "rejected_state",
                    StatusCode::CONFLICT,
                    "payment_notify_bad_state",
                    "order is not settleable",
                ),
                topup::SettleError::Duplicate => unreachable!("handled above"),
                topup::SettleError::Db(err) => {
                    tracing::error!(error = %err, "payment settle db error");
                    app.metrics.inc_payment_notify("rejected_state");
                    return GatewayError::from(err).into_response();
                }
            };
            // CURIUM D9(CU-22):审计写入禁静默 —— 失败必须可见(可观测面归因)
            if let Err(e) = topup::record_attempt(
                &app.pool,
                provider.id,
                Some(&fact.topup_no),
                outcome,
                Some(&ip.0),
                &digest,
                None,
                now,
            )
            .await
            {
                tracing::error!(error = %e, "payment attempt audit write failed");
            }
            app.metrics.inc_payment_notify(outcome);
            (
                status,
                Json(
                    json!({"error":{"message":message,"type":"invalid_request_error","code":code}}),
                ),
            )
                .into_response()
        }
    }
}

fn json_to_pairs(v: &Value) -> Vec<(String, String)> {
    v.as_object()
        .map(|obj| {
            obj.iter()
                .filter_map(|(k, val)| {
                    crate::payment::json_scalar_to_string(val).map(|s| (k.clone(), s))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// 拒绝的统一小助手(台账 + 指标 + JSON 错误)。
async fn reject_simple(
    app: &PlatformState,
    provider_id: i64,
    topup_no: Option<&str>,
    outcome: &str,
    ip: &str,
    note: &str,
) -> Response {
    // CURIUM D9(CU-22):审计写入禁静默 —— 失败必须可见(可观测面归因)
    if let Err(e) = topup::record_attempt(
        &app.pool,
        provider_id,
        topup_no,
        outcome,
        Some(ip),
        note,
        None,
        db::now_epoch(),
    )
    .await
    {
        tracing::error!(error = %e, "payment attempt audit write failed");
    }
    app.metrics.inc_payment_notify(outcome);
    (
        StatusCode::FORBIDDEN,
        Json(json!({"error":{"message":"payment notify rejected","type":"invalid_request_error","code":"payment_notify_rejected"}})),
    )
        .into_response()
}

/// ack 单源(V190):HTTP 200 + 该方言判定的成功回执 + no-store。
///
/// EPay/GMPay 判纯文本 `success`(上游 `ok|success` 的子集);微信判 JSON
/// `{"code":"SUCCESS"}` —— 两个生态对「收到了」的表达不同,但**判据只有一处**:
/// 由 `Protocol::ack_success` 给,呈现层不再第二份 `if kind == …`。
fn ack(protocol: Protocol) -> Response {
    let (content_type, body) = protocol.ack_success();
    (
        [
            (axum::http::header::CACHE_CONTROL, "no-store"),
            (axum::http::header::CONTENT_TYPE, content_type),
        ],
        body,
    )
        .into_response()
}

// ─── 对账任务入口(bootstrap maintenance 单行注册;V-009 的主动半区)────────────

/// 支付对账 sweep:① 过期收敛;② GMPay 通道对「创建超时且已有 PSP 交易号」的
/// pending 单主动 check-status,已付即走同一结算单点(幂等)。EPay 无查询腿
/// (V192)⇒ 只做过期收敛;漏通知单走管理端手工补单(Q5)。
pub async fn payment_reconcile_sweep(app: &PlatformState) {
    // WO-153 令②(业主裁决 Q2):关闸 = 停止**主动轮询对账**(唯一开关 = 充值入口闸)。
    // 已付款的 PSP 回调不在此闸内 —— 回调面走独立验签+结算单点(刚性负债不得拒付)。
    if !db::settings::topup_enabled(&app.pool)
        .await
        .unwrap_or(false)
    {
        return;
    }
    let now = db::now_epoch();
    match topup::expire_pending(&app.pool, now, 500).await {
        Ok(n) if n > 0 => tracing::info!(expired = n, "payment orders expired"),
        Ok(_) => {}
        Err(e) => tracing::error!(error = %e, "payment expire sweep failed"),
    }
    let providers = match topup::list_providers(&app.pool, true).await {
        Ok(p) => p,
        Err(e) => {
            tracing::error!(error = %e, "payment reconcile provider list failed");
            return;
        }
    };
    for provider in providers {
        let Some(protocol) = Protocol::from_kind(&provider.kind) else {
            continue;
        };
        let cfg = match provider_config(app, &provider).await {
            Ok(cfg) => cfg,
            Err(_) => continue, // fail-closed:解不开的通道本轮跳过(已留 error 日志)
        };
        // 创建 2 分钟后仍未收到通知的单才进主动查询(给异步通知留窗口)
        let candidates = match topup::pending_for_probe(
            &app.pool,
            provider.id,
            hermes_core_data::TimeStamp(now.epoch() - 120),
            100,
        )
        .await
        {
            Ok(c) => c,
            Err(e) => {
                tracing::error!(error = %e, provider_id = provider.id, "payment probe list failed");
                continue;
            }
        };
        let timeout = std::time::Duration::from_secs(
            db::settings::payment_request_timeout_secs(&app.pool)
                .await
                .unwrap_or(10) as u64,
        );
        for row in candidates {
            // 「必须带 PSP 号」这条守卫归协议,不在循环里一刀切:GMPay 以 trade_id 寻址,
            // 微信以我方单号寻址 ⇒ 旧形态把无号单直接 continue 掉,等于把微信对账腿写死。
            if protocol.requires_provider_trade_no() && row.provider_trade_no.is_none() {
                // WO-153 令②(GMPay/GMPay 核对):这类单**无法主动对账**(协议以
                // trade_id 寻址),只能等回调或人工补单 —— 静默 continue 会让
                // 「一直 pending」无任何线索,故显式告警(每次 sweep 一条/单)。
                tracing::warn!(
                    topup_no = %row.topup_no,
                    kind = %provider.kind,
                    "payment order lacks provider_trade_no; active reconcile impossible (waiting for callback or manual settle)"
                );
                continue;
            }
            match protocol
                .query_paid(
                    &app.http,
                    &cfg,
                    &crate::payment::QueryRef {
                        topup_no: &row.topup_no,
                        provider_trade_no: row.provider_trade_no.as_deref(),
                        // 应答若报金额,必须与本行冻结的通道侧额等值(V183 出站半区)
                        expect_amount_micros: row.provider_amount_micros,
                    },
                    timeout,
                )
                .await
            {
                Ok(Some(trade_no)) => {
                    match topup::settle_manual(&app.pool, row.id, &trade_no, now).await {
                        Ok(_) => {
                            app.metrics.inc_payment_settle();
                            tracing::info!(topup_no = %row.topup_no, "payment reconciled via active query");
                        }
                        Err(topup::SettleError::Duplicate) => {}
                        Err(e) => {
                            tracing::error!(error = ?e, topup_no = %row.topup_no, "payment reconcile settle failed")
                        }
                    }
                }
                Ok(None) => {}
                // PSP 明确终态失败 ⇒ 单落 failed + 原因码(WO-156 令①;迟到成功仍可入账)
                Err(PayError::Terminal(reason)) => {
                    match topup::mark_failed(&app.pool, &row.topup_no, &reason, now).await {
                        Ok(true) => tracing::info!(
                            topup_no = %row.topup_no,
                            reason = %reason,
                            "payment order marked failed by reconcile"
                        ),
                        Ok(false) => {}
                        Err(e) => tracing::error!(
                            error = %e,
                            topup_no = %row.topup_no,
                            "payment order mark-failed write failed"
                        ),
                    }
                }
                // 该方言无查询腿(EPay)⇒ 整通道本轮跳过,逐单 break 会让后面 99 张白等
                Err(PayError::Unsupported) => break,
                Err(e) => {
                    tracing::warn!(error = ?e, topup_no = %row.topup_no, "payment probe failed")
                }
            }
        }
    }
}

/// 尝试台账清理(30 天常量保留;ceiling:升 settings 键需四端对等,运维开口即加)。
pub async fn payment_attempt_purge(app: &PlatformState) {
    let before = hermes_core_data::TimeStamp(
        db::now_epoch().epoch() - 30 * hermes_core_primitives::time::DAY_SECS,
    );
    match topup::purge_attempts(&app.pool, before, 1000).await {
        Ok(n) if n > 0 => tracing::info!(purged = n, "payment notify attempts purged"),
        Ok(_) => {}
        Err(e) => tracing::error!(error = %e, "payment attempt purge failed"),
    }
}
