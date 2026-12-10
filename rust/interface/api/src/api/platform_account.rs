//! AURUM_V2 D3 —— 平台账户财务面（Admin）。
//!
//! 语义（业主令②）：平台账户 = 本实例唯一的**财务交易对手**；生产者与消费者
//! 都只与它交易。它不是上游连接（上游连接住 `channels`，owner = 用户）。
//!
//! FERRUM_V1 D6（业主令⑥「实时结算」）：结算命令整体退役 —— 本模块只剩
//! **只读**账本视图：
//! * `GET /admin/platform-account/summary`     科目余额 / 试算平衡 / 收入成本毛利
//! * `GET /admin/platform-account/transactions` 账本流水（含分录）
//!
//! 账本写入口唯一 = `hermes_router_ledger::post`；本模块不直接写 `ledger_*`。

use axum::extract::{Query, State};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::auth::AdminContext;
use crate::db::{self, money};
use crate::BusinessState;
use hermes_router_ledger::account as ledger_account;
use hermes_router_ledger::post as ledger_post;
use hermes_router_platform::error::GatewayError;

pub fn routes() -> Router<BusinessState> {
    Router::new()
        .route("/admin/platform-account/summary", get(summary))
        .route("/admin/platform-account/transactions", get(transactions))
        // RUTHERFORDIUM D4(RT-C10,令④):平台对公账户(标准钱包:余额/流水/注资)
        .route("/admin/platform-wallet", get(platform_wallet_view))
        .route("/admin/platform-wallet/inject", post(inject))
        .route(
            "/admin/platform-wallet/negative-limit",
            patch(set_negative_limit),
        )
}

fn usd(micros: i64) -> f64 {
    money::micros_to_usd(micros)
}

async fn summary(
    State(app): State<BusinessState>,
    _admin: AdminContext,
) -> Result<Json<Value>, GatewayError> {
    let balances = db::accounting::platform_balances(&app.pool).await?;
    let trial = ledger_account::trial_balance(&app.pool)
        .await
        .map_err(|_| GatewayError::server())?;
    let by_code: std::collections::HashMap<&str, i64> = balances
        .iter()
        .map(|(code, _, _, v)| (code.as_str(), *v))
        .collect();
    let revenue = *by_code.get("PLATFORM_REVENUE").unwrap_or(&0);
    let cost = *by_code.get("PLATFORM_COST").unwrap_or(&0);
    Ok(Json(json!({
        "accounts": balances.iter().map(|(code, name, kind, v)| json!({
            "code": code, "name": name, "account_type": kind, "balance": usd(*v),
        })).collect::<Vec<_>>(),
        "revenue": usd(revenue),
        "cost": usd(cost),
        "margin": usd(revenue - cost),
        "trial_balance": {
            "debit": usd(trial.debit_total_micros),
            "credit": usd(trial.credit_total_micros),
            "difference": usd(trial.difference_micros),
            "account_count": trial.account_count,
        },
    })))
}

#[derive(Debug, Deserialize)]
struct PageQuery {
    page: Option<i64>,
    page_size: Option<i64>,
}

async fn transactions(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Query(q): Query<PageQuery>,
) -> Result<Json<Value>, GatewayError> {
    let page = hermes_core_data::clamp_page_depth(q.page.unwrap_or(1));
    let page_size = q.page_size.unwrap_or(50).clamp(1, 200);
    let offset = (page - 1) * page_size;
    let (rows, total) = ledger_post::list_transactions(&app.pool, page_size, offset)
        .await
        .map_err(|_| GatewayError::server())?;
    let mut out = Vec::with_capacity(rows.len());
    for t in rows {
        let entries = ledger_post::entries_for_txn_pool(&app.pool, t.id)
            .await
            .map_err(|_| GatewayError::server())?;
        out.push(json!({
            "id": t.id,
            "txn_no": t.txn_no,
            "txn_type": t.txn_type,
            "status": t.status,
            "currency": t.currency,
            "ref_type": t.ref_type,
            "ref_id": t.ref_id,
            "created_at": t.created_at,
            "entries": entries.iter().map(|e| json!({
                "account_id": e.account_id,
                "direction": e.direction,
                "amount": usd(e.amount_micros),
            })).collect::<Vec<_>>(),
        }));
    }
    Ok(Json(json!({
        "transactions": out,
        "total": total,
        "page": page,
        "page_size": page_size,
    })))
}

/// GET /admin/platform-wallet(RT-C10):对公账户卡(余额 + 透支下限 + 最近流水)。
async fn platform_wallet_view(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Query(q): Query<PageQuery>,
) -> Result<Json<hermes_router_commerce::platform_wallet::PlatformWalletView>, GatewayError> {
    // VS-34a/PB-04:出参 = **类型化视图**(serde 形状即契约,TS 镜像零漂移);
    // 金额 = micros 原值,呈现格式化在前端(lib/money 单源)。
    let view =
        hermes_router_commerce::platform_wallet::view(&app.pool, q.page_size.unwrap_or(50)).await?;
    Ok(Json(view))
}

/// POST /admin/platform-wallet/inject(RT-C10):平台注资(外部资金 → 对公账户;
/// 正数注入;透支下限不足以承载负向时由条件 UPDATE 拒绝)。
#[derive(Debug, Deserialize)]
struct InjectRequest {
    amount_micros: i64,
    #[serde(default)]
    memo: String,
}

async fn inject(
    State(app): State<BusinessState>,
    admin: AdminContext,
    Json(body): Json<InjectRequest>,
) -> Result<Json<Value>, GatewayError> {
    if body.amount_micros <= 0 {
        return Err(
            GatewayError::bad_request("amount must be positive").with_code("invalid_amount")
        );
    }
    let mut tx = app
        .pool
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|_| GatewayError::server())?;
    let r = hermes_router_commerce::platform_wallet::mirror_tx(
        &mut tx,
        hermes_router_commerce::platform_wallet::PlatformEntryKind::Inject,
        body.amount_micros,
        "external",
        None,
        "inject",
        None,
        body.memo.trim(),
        hermes_core_data::TimeStamp::now(),
    )
    .await;
    if let Err(e) = r {
        tracing::warn!(admin = %admin.0.user_id, error = %e, "platform wallet inject rejected");
        return Err(GatewayError::bad_request("platform wallet inject rejected")
            .with_code("invalid_amount"));
    }
    tx.commit().await.map_err(|_| GatewayError::server())?;
    let balance = hermes_router_commerce::platform_wallet::balance(&app.pool).await?;
    Ok(Json(json!({ "ok": true, "balance": usd(balance) })))
}

/// PUT /admin/platform-wallet/negative-limit(RT-C10):透支下限(业主政策位;≥0)。
#[derive(Debug, Deserialize)]
struct NegativeLimitRequest {
    negative_limit_micros: i64,
}

async fn set_negative_limit(
    State(app): State<BusinessState>,
    _admin: AdminContext,
    Json(body): Json<NegativeLimitRequest>,
) -> Result<Json<Value>, GatewayError> {
    if body.negative_limit_micros < 0 {
        return Err(GatewayError::bad_request("limit must be >= 0").with_code("invalid_amount"));
    }
    // C15:SQL 住 commerce(平台面零内联 SQL)
    hermes_router_commerce::platform_wallet::set_negative_limit(
        &app.pool,
        body.negative_limit_micros,
    )
    .await?;
    Ok(Json(json!({ "ok": true })))
}
