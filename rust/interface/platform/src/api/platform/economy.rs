//! 经济域用户呈现：**钱包 + 兑换 + 提现**（IRIDIUM_V1 D4 / 令⑫⑬；FERRUM_V1 D7 加提现）。
//!
//! 订阅计划、自助订阅、额度窗、超限偏好四族端点随业主令⑬ 物理删除 ——
//! 用户只与钱包打交道：余额、流水、兑换/充值入账、提现申请。模型定价与调用计费
//! 在目录域与计量域，不在本文件。
//!
//! 契约（零变更面）：
//! * `GET /v1/wallet` — 余额（USD 十进制；惰性行缺省 0）；
//! * `GET /v1/wallet/transactions` — 本人流水分页（倒序；amount 带符号）；
//! * `POST /v1/wallet/redeem` — 兑换码核销（per-user 节流；Idempotency-Key）；
//! * `POST /v1/wallet/withdrawals` — 提现申请（余额扣减 + 单活动单；Idempotency-Key）；
//! * `GET /v1/wallet/withdrawals[/{id}]` — 本人提现单（越权 = 404）。

use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::db::{self, idempotency, wallet, withdrawal};
use crate::error::GatewayError;
use crate::PlatformState;
use hermes_router_http_auth::AuthContext;

pub fn routes() -> Router<PlatformState> {
    Router::new()
        // AURUM_V1 D3:用户侧钱包(仅 JWT,同 /v1/keys 口径拒 API 密钥)
        .route("/wallet", get(get_wallet))
        .route("/wallet/transactions", get(list_wallet_transactions))
        // PRISM_V1 D6:兑换码核销(仅 JWT;per-user 节流防爆破)
        .route("/wallet/redeem", post(redeem_code))
        // FERRUM_V1 D7:提现申请与本人单查询(人工打款 MVP;Q-2 裁定)
        .route(
            "/wallet/withdrawals",
            get(list_my_withdrawals).post(request_withdrawal),
        )
        .route("/wallet/withdrawals/{id}", get(get_my_withdrawal))
}

// ─── 钱包(AURUM_V1 D3)──────────────────────────────────────────────────────

#[derive(Debug, Default, serde::Deserialize)]
struct WalletPageQuery {
    page: Option<i64>,
    page_size: Option<i64>,
}

/// APOGEE_V1 D6.1:page_size 上限 = settings 键 `page_size_max` 单源
/// (`db::settings::clamp_page_size`;原裸 `clamp(1, 100)` 物理退役)。
async fn page_params(
    app: &PlatformState,
    q: &WalletPageQuery,
) -> Result<(i64, i64, i64), GatewayError> {
    let page = hermes_core_data::clamp_page_depth(q.page.unwrap_or(1));
    let page_size = db::settings::clamp_page_size(&app.pool, q.page_size).await?;
    Ok((page, page_size, (page - 1) * page_size))
}

/// 流水出参(AURUM_V1 D1:金额统一 USD 十进制;amount 带符号,负 = 支出)
fn public_transaction(t: &wallet::TransactionRow) -> Value {
    json!({
        "id": t.id,
        "kind": t.kind,
        "amount": db::money::micros_to_usd(t.amount_micros),
        "balance_after": db::money::micros_to_usd(t.balance_after),
        "ref_id": t.ref_id,
        "memo": t.memo,
        "created_at": t.created_at,
    })
}

/// GET /v1/wallet:当前余额(惰性行缺省 0)。
///
/// POLONIUM_V1 D8e(第七十二次业主令⑥;ADR-PO-06):预扣制退役 ⇒ 出参去掉
/// `held` **与** `available` 两枚在途派生字段(「可用 = 余额 − 在途」这一对概念
/// 已无载体;留着 `available` 只会是 `balance` 的复制件 = 第二个事实源)。
/// 其余字段与键序不变;前端 `WalletBalanceDto` 只消费 `balance`(实测零引用)。
async fn get_wallet(
    State(app): State<PlatformState>,
    auth: AuthContext,
) -> Result<Json<Value>, GatewayError> {
    let balance_micros = hermes_router_commerce::wallet::balance(&app.pool, &auth.user_id).await?;
    Ok(Json(json!({
        "balance": db::money::micros_to_usd(balance_micros),
    })))
}

/// GET /v1/wallet/transactions:本人流水分页(时间序倒排;R8 豁免登记)。
async fn list_wallet_transactions(
    State(app): State<PlatformState>,
    auth: AuthContext,
    axum::extract::Query(q): axum::extract::Query<WalletPageQuery>,
) -> Result<Json<Value>, GatewayError> {
    let (page, page_size, offset) = page_params(&app, &q).await?;
    let (rows, total) =
        wallet::list_transactions(&app.pool, &auth.user_id, page_size, offset).await?;
    Ok(Json(json!({
        "transactions": rows.iter().map(public_transaction).collect::<Vec<_>>(),
        "total": total,
        "page": page,
        "page_size": page_size,
    })))
}

#[derive(Debug, Deserialize)]
struct RedeemRequest {
    code: String,
}

/// POST /v1/wallet/redeem:兑换码核销(PRISM_V1 D6;单事务 = 条件核销 →
/// 条件入账 → kind='redeem' 流水 ref_id=码 id;无效/已用/停用稳定 code)。
///
/// GERMANIUM_V1 V-019(AGENTS 声明与实现对齐):资金类写接口接受
/// `Idempotency-Key`,预留与核销**同一事务**(沿 `subscribe_plan` 形态)。
/// 三种失败态不入缓存(回滚 ⇒ 预留消失)⇒ 同键重试可安全重执行。
async fn redeem_code(
    State(app): State<PlatformState>,
    auth: AuthContext,
    headers: HeaderMap,
    Json(body): Json<RedeemRequest>,
) -> Result<Response, GatewayError> {
    // 归一化(Crockford 译码规则)+ 形态校验(长度);形态非法与不存在
    // 同码 `redeem_invalid`(404,不泄漏码空间信息)
    let code = hermes_router_commerce::redeem_code::normalize_redeem_code(&body.code);
    if code.len() != hermes_router_commerce::redeem_code::REDEEM_CODE_LEN {
        return Err(GatewayError::new(
            axum::http::StatusCode::NOT_FOUND,
            crate::error::ApiError::new(
                "redeem code is invalid",
                crate::error::ERROR_TYPE_INVALID_REQUEST,
            )
            .with_code("redeem_invalid"),
        ));
    }
    let now = db::now_epoch();
    let guard = idempotency::IdempotencyKey::from_parts(
        headers.get("idempotency-key").and_then(|v| v.to_str().ok()),
        "POST",
        "wallet/redeem",
        // 指纹吃**归一后**的码:同一码的两种排版(大小写 / 分组横线)必须回放同一结果
        &json!({ "code": code }).to_string(),
    )
    .map_err(|code| {
        GatewayError::bad_request("idempotency key must be at most 200 chars").with_code(code)
    })?;
    // DID-V-002:核销-入账读-改-写事务,BEGIN IMMEDIATE 串行化防 SQLITE_BUSY
    let mut tx = app.pool.begin_with("BEGIN IMMEDIATE").await?;
    if let Some(g) = &guard {
        match idempotency::begin(
            &mut tx,
            &auth.user_id,
            idempotency::SCOPE_REDEEM,
            g.key(),
            g.request_fingerprint(),
            now,
        )
        .await?
        {
            idempotency::BeginOutcome::Replay { status, body } => {
                tx.commit().await?;
                tracing::info!(user_id = %auth.user_id, "redeem replayed (idempotent)");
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
    }
    let outcome = wallet::redeem_tx(&mut tx, &auth.user_id, &code, now).await?;
    let snapshot = match outcome {
        wallet::RedeemOutcome::Success {
            value_micros,
            balance_micros,
            ..
        } => json!({
            "balance": db::money::micros_to_usd(balance_micros),
            "value": db::money::micros_to_usd(value_micros),
        }),
        // 失败三态:显式回滚(预留行随之消失)⇒ 同键重试安全重执行,不入缓存
        wallet::RedeemOutcome::Invalid => {
            tx.rollback().await?;
            return Err(GatewayError::new(
                axum::http::StatusCode::NOT_FOUND,
                crate::error::ApiError::new(
                    "redeem code is invalid",
                    crate::error::ERROR_TYPE_INVALID_REQUEST,
                )
                .with_code("redeem_invalid"),
            ));
        }
        wallet::RedeemOutcome::Used => {
            tx.rollback().await?;
            return Err(GatewayError::conflict("redeem code has already been used")
                .with_code("redeem_used"));
        }
        wallet::RedeemOutcome::Inactive => {
            tx.rollback().await?;
            return Err(GatewayError::conflict("redeem code has been deactivated")
                .with_code("redeem_inactive"));
        }
    };
    if let Some(g) = &guard {
        idempotency::complete(
            &mut tx,
            &auth.user_id,
            idempotency::SCOPE_REDEEM,
            g.key(),
            200,
            &snapshot,
        )
        .await?;
    }
    tx.commit().await?;
    tracing::info!(user_id = %auth.user_id, "redeem code applied");
    Ok(Json(snapshot).into_response())
}

// ─── 提现(FERRUM_V1 D7;Q-2 人工打款 MVP)───────────────────────────────────

/// 提现单出参（金额 USD 十进制;`id`/状态/凭证/驳回原因全量披露本人可见面）。
fn public_withdrawal(o: &withdrawal::WithdrawalOrderRow) -> Value {
    json!({
        "id": o.id,
        "withdrawal_no": o.withdrawal_no,
        "amount": db::money::micros_to_usd(o.amount_micros),
        "currency": o.currency,
        "status": o.status,
        "psp_ref": o.psp_ref,
        "failure_reason": o.failure_reason,
        "requested_at": o.requested_at,
        "decided_at": o.decided_at,
    })
}

#[derive(Debug, Deserialize)]
struct WithdrawRequest {
    /// USD 十进制,> 0(上界与钱包调整端点同档:`< 1e7`)
    amount: f64,
}

/// POST /v1/wallet/withdrawals:提现申请。
///
/// 单事务：余额扣减(kind='withdraw' 流水) + 落单(requested) + 账本两腿;
/// 失败三态 —— 金额非法 400 `invalid_amount` / 余额不足 400 `insufficient_balance`
/// / 已有未决单 409 `withdrawal_active_exists`(单活动单,AC-27)。
/// 资金类写接口接受 `Idempotency-Key`(同核销形态;失败不入缓存,重试安全)。
async fn request_withdrawal(
    State(app): State<PlatformState>,
    auth: AuthContext,
    headers: HeaderMap,
    Json(body): Json<WithdrawRequest>,
) -> Result<Response, GatewayError> {
    // URANIUM_V1 D3(业主第九十一次令⑤):提现入口闸。UNTRIHEXIUM 令②改判缺省语义 =
    // **缺行/脏值 = 停用**(`entry_gate_enabled` fail-closed);WO-153 令② 校正本处旧
    // 注释「缺行 = 启用」(与实现相反 = 文档级第二事实源)。
    if !db::settings::withdraw_enabled(&app.pool).await? {
        return Err(
            GatewayError::forbidden("withdrawal is disabled").with_code("withdraw_disabled")
        );
    }
    if !body.amount.is_finite() || body.amount <= 0.0 || body.amount >= 1e7 {
        return Err(
            GatewayError::bad_request("amount must be a positive finite USD amount")
                .with_code("invalid_amount"),
        );
    }
    let amount_micros = db::money::usd_to_micros(body.amount);
    if amount_micros <= 0 {
        // 四舍五入后不足 1 micro(如 1e-12)仍视为非法金额
        return Err(
            GatewayError::bad_request("amount must be a positive finite USD amount")
                .with_code("invalid_amount"),
        );
    }
    let guard = idempotency::IdempotencyKey::from_parts(
        headers.get("idempotency-key").and_then(|v| v.to_str().ok()),
        "POST",
        "/wallet/withdrawals",
        &json!({ "amount": body.amount }).to_string(),
    )
    .map_err(|code| {
        GatewayError::bad_request("idempotency key must be at most 200 chars").with_code(code)
    })?;
    let now = db::now_epoch();
    let mut tx = app.pool.begin_with("BEGIN IMMEDIATE").await?;
    if let Some(g) = &guard {
        match idempotency::begin(
            &mut tx,
            &auth.user_id,
            idempotency::SCOPE_WITHDRAW,
            g.key(),
            g.request_fingerprint(),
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
    }
    let outcome = withdrawal::request_tx(&mut tx, &auth.user_id, amount_micros, now).await?;
    let payload = match outcome {
        withdrawal::RequestOutcome::Created(order) => {
            json!({ "withdrawal": public_withdrawal(&order) })
        }
        withdrawal::RequestOutcome::InvalidAmount => {
            tx.rollback().await?;
            return Err(
                GatewayError::bad_request("amount must be a positive finite USD amount")
                    .with_code("invalid_amount"),
            );
        }
        withdrawal::RequestOutcome::ActiveExists => {
            tx.rollback().await?;
            return Err(
                GatewayError::conflict("an unresolved withdrawal request already exists")
                    .with_code("withdrawal_active_exists"),
            );
        }
        withdrawal::RequestOutcome::InsufficientBalance { .. } => {
            tx.rollback().await?;
            return Err(GatewayError::bad_request(
                "insufficient wallet balance for this withdrawal",
            )
            .with_code("insufficient_balance"));
        }
    };
    if let Some(g) = &guard {
        idempotency::complete(
            &mut tx,
            &auth.user_id,
            idempotency::SCOPE_WITHDRAW,
            g.key(),
            201,
            &payload,
        )
        .await?;
    }
    tx.commit().await?;
    tracing::info!(user_id = %auth.user_id, "withdrawal requested");
    Ok((axum::http::StatusCode::CREATED, Json(payload)).into_response())
}

/// GET /v1/wallet/withdrawals:本人提现单分页(时间序倒排;R8 豁免)。
async fn list_my_withdrawals(
    State(app): State<PlatformState>,
    auth: AuthContext,
    axum::extract::Query(q): axum::extract::Query<WalletPageQuery>,
) -> Result<Json<Value>, GatewayError> {
    let (page, page_size, offset) = page_params(&app, &q).await?;
    let (rows, total) = withdrawal::list_user(&app.pool, &auth.user_id, page_size, offset).await?;
    Ok(Json(json!({
        "withdrawals": rows.iter().map(public_withdrawal).collect::<Vec<_>>(),
        "total": total,
        "page": page,
        "page_size": page_size,
    })))
}

/// GET /v1/wallet/withdrawals/{id}:本人单详情(越权 = 404,AC-27)。
async fn get_my_withdrawal(
    State(app): State<PlatformState>,
    auth: AuthContext,
    Path(id): Path<i64>,
) -> Result<Json<Value>, GatewayError> {
    let Some(order) = withdrawal::find_user_order(&app.pool, &auth.user_id, id).await? else {
        return Err(GatewayError::not_found(
            crate::error::ApiError::new(
                "withdrawal not found",
                crate::error::ERROR_TYPE_INVALID_REQUEST,
            )
            .with_code("withdrawal_not_found"),
        ));
    };
    Ok(Json(json!({ "withdrawal": public_withdrawal(&order) })))
}
