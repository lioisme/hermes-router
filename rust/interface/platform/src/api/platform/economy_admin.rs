//! 经济域管理呈现(PLATINUM_V1 D7,自 `admin.rs` 归集;APEX_V1 D6 范式):
//! 计划 CRUD/批量、订阅指派、钱包调整、兑换码治理。端点路径、方法、出参、
//! 稳定码**零变更**;领域实现住 `hermes-router-commerce`(D4);业务桥面
//! (`/admin/plans/{id}` GET 含模型目录、`/admin/plans/{id}/models`)留业务侧
//! `admin.rs`(J-2)。中性分页/批量助手 = `crate::params`。

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use hermes_router_http_auth::{AdminContext, FinanceContext};

use crate::db::{self, idempotency, users};
use crate::error::GatewayError;
use crate::PlatformState;

/// PLUTONIUM_V1 D6：订阅/计划退役开关（false → 410 Gone）。
pub fn routes() -> Router<PlatformState> {
    Router::new()
        // 用户钱包(AURUM_V1 D3)
        .route("/admin/users/{id}/wallet", get(admin_user_wallet))
        .route("/admin/users/{id}/wallet/adjust", post(admin_wallet_adjust))
        // UNTRINILIUM_V1 D3(令⑤):全站钱包流水(平台账户「全站钱包流水」Tab)
        .route(
            "/admin/wallet/transactions",
            get(list_all_wallet_transactions),
        )
        // FERRUM_V1 D7:提现处理队列(人工打款;打款/驳回 = 资金动作,FinanceContext)
        .route("/admin/withdrawals", get(list_withdrawals))
        .route("/admin/withdrawals/{id}/pay", post(pay_withdrawal))
        .route("/admin/withdrawals/{id}/reject", post(reject_withdrawal))
        // LAWRENCIUM_V1 D8(令⑪):铸币双人复核 —— 大额调账走待批单,
        // 批准/驳回必须**另一名**财务管理员;全部铸币口共享日累计上限。
        .route("/admin/mint-requests", get(list_mint_requests))
        .route(
            "/admin/mint-requests/{id}/approve",
            post(mint_request_approve),
        )
        .route(
            "/admin/mint-requests/{id}/reject",
            post(mint_request_reject),
        )
}

/// LAWRENCIUM_V1 D8(令⑪):大额调账双人复核阈值(micro-USD;≥ 此值必须另一名财务
/// 管理员批准)。单一常量,与 `MINT_DAILY_CAP_MICROS` 同为铸币治理的政策位。
/// TG05/D3(M3):治理政策位恒整数 micro(1 USD = 1e6),禁 f64 USD 常量。
const MINT_DUAL_APPROVAL_THRESHOLD_MICROS: i64 =
    1_000 * hermes_core_primitives::money::MICROS_PER_USD;
/// 日累计铸币上限(micro-USD):同一目标用户当日经管理铸币口(直接调账 + 批准单)的
/// |净额| 合计;越界 400 `mint_daily_cap_exceeded`。
const MINT_DAILY_CAP_MICROS: i64 = 10_000_000 * hermes_core_primitives::money::MICROS_PER_USD;

/// UNTRITRIUM_V1 D1(第一百三十一次业主令①⑤):平台备付不足的统一呈现。
/// 守恒律下,自主发放(铸造/调账/铸币批准)必须由平台账户承担;头寸触及透支
/// 下限 = 拒绝发放(422,`platform_insufficient_backing`),由管理端注资或调
/// 下限后重试。刚性负债(充值/分成/退回)不走此错误(无条件镜像)。
pub(crate) fn platform_insufficient_backing() -> GatewayError {
    GatewayError::bad_request(
        "platform account has insufficient backing for this issuance (economy conservation)",
    )
    .with_code("platform_insufficient_backing")
}

/// 镜像失败归类:透支下限 = 422 备付不足;其余按 SQL 错误上抛。
fn map_mirror_error(e: sqlx::Error) -> GatewayError {
    if e.to_string().contains("negative limit") {
        platform_insufficient_backing()
    } else {
        GatewayError::from(e)
    }
}

fn public_mint_request(r: &db::mint::MintRequestRow) -> Value {
    json!({
        "id": r.id,
        "kind": r.kind,
        "target_user_id": r.target_user_id,
        "amount": db::money::micros_to_usd(r.amount_micros),
        "memo": r.memo,
        "status": r.status,
        "requested_by": r.requested_by,
        "decided_by": r.decided_by,
        "decided_at": r.decided_at,
        "created_at": r.created_at,
    })
}

/// 当日(Utc 日界)铸币合计:已批准待批单 + 直接调账流水(审计 LM-46 的
/// 「日累计上限」口径;单一函数,禁第二处合计)。
pub(crate) async fn minted_today_micros(
    pool: &sqlx::SqlitePool,
    target_user_id: &str,
    now: i64,
) -> Result<i64, GatewayError> {
    let day_start = now - now.rem_euclid(hermes_core_primitives::time::DAY_SECS);
    let approved = db::mint::approved_today_micros(pool, target_user_id, day_start).await?;
    let direct = db::mint::direct_adjusted_today_micros(pool, target_user_id, day_start).await?;
    Ok(approved + direct)
}

fn public_wallet_transaction(t: &db::wallet::TransactionRow) -> Value {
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

/// UNTRINILIUM_V1 D3(令⑤):全站流水行 = 用户钱包行 + 用户身份(批查补齐)。
fn public_admin_wallet_transaction(
    t: &db::wallet::TransactionRow,
    username: Option<&str>,
) -> Value {
    json!({
        "id": t.id,
        "user_id": t.user_id,
        "username": username,
        "kind": t.kind,
        "amount": db::money::micros_to_usd(t.amount_micros),
        "balance_after": db::money::micros_to_usd(t.balance_after),
        "ref_id": t.ref_id,
        "memo": t.memo,
        "created_at": t.created_at,
    })
}

/// GET /admin/users/{id}/wallet:余额 + 流水分页(时间序倒排,R8 豁免)。
async fn admin_user_wallet(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Path(id): Path<String>,
    Query(q): Query<WalletPageQuery>,
) -> Result<Json<Value>, GatewayError> {
    users::find_by_id(&app.pool, &id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    let (page, page_size, offset) = wallet_page_params(&app, &q).await?;
    let (balance, rows, total) =
        db::wallet::wallet_overview(&app.pool, &id, page_size, offset).await?;
    Ok(Json(json!({
        "balance": db::money::micros_to_usd(balance),
        "transactions": rows.iter().map(public_wallet_transaction).collect::<Vec<_>>(),
        "total": total,
        "page": page,
        "page_size": page_size,
    })))
}

#[derive(Debug, Default, serde::Deserialize)]
pub(crate) struct WalletPageQuery {
    pub(crate) page: Option<i64>,
    pub(crate) page_size: Option<i64>,
}

/// LAWRENCIUM_V1 D8:铸币待批单列表查询(状态闭集校验在 handler)。
#[derive(Debug, Deserialize)]
struct MintListQuery {
    status: Option<String>,
    page: Option<i64>,
    page_size: Option<i64>,
}

pub(crate) async fn wallet_page_params(
    app: &PlatformState,
    q: &WalletPageQuery,
) -> Result<(i64, i64, i64), GatewayError> {
    let page = hermes_core_data::clamp_page_depth(q.page.unwrap_or(1));
    let page_size = db::settings::clamp_page_size(&app.pool, q.page_size).await?;
    Ok((page, page_size, (page - 1) * page_size))
}

/// UNTRINILIUM_V1 D3(令⑤):全站钱包流水查询参数。
#[derive(Debug, Default, serde::Deserialize)]
struct AllWalletPageQuery {
    page: Option<i64>,
    page_size: Option<i64>,
    /// 流水类型等值过滤(topup/adjust/usage/producer_income/withdraw;缺省 = 全部;
    /// 未知值 = 空集,如实回空页)
    kind: Option<String>,
    /// 用户名模糊匹配(大小写不敏感;解析成用户 id 集后过滤流水)
    q: Option<String>,
}

/// GET /admin/wallet/transactions:全站用户钱包流水分页(时间序倒排,R8 豁免;
/// 平台账户「全站钱包流水」Tab 数据源)。username 经 `users::usernames_for_ids`
/// 批查补齐(防 N+1);用户名筛选空命中直接回空页(避免无界流水查询)。
async fn list_all_wallet_transactions(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Query(q): Query<AllWalletPageQuery>,
) -> Result<Json<Value>, GatewayError> {
    let (page, page_size, offset) = wallet_page_params(
        &app,
        &WalletPageQuery {
            page: q.page,
            page_size: q.page_size,
        },
    )
    .await?;
    let user_ids = match q.q.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(pattern) => {
            let ids = users::ids_by_username_pattern(&app.pool, pattern).await?;
            if ids.is_empty() {
                return Ok(Json(json!({
                    "transactions": [],
                    "total": 0,
                    "page": page,
                    "page_size": page_size,
                })));
            }
            ids
        }
        None => Vec::new(),
    };
    let (rows, total) = db::wallet::list_all_transactions(
        &app.pool,
        q.kind.as_deref(),
        &user_ids,
        page_size,
        offset,
    )
    .await?;
    let mut ids: Vec<String> = rows.iter().map(|r| r.user_id.clone()).collect();
    ids.sort_unstable();
    ids.dedup();
    let usernames = users::usernames_for_ids(&app.pool, &ids).await?;
    Ok(Json(json!({
        "transactions": rows
            .iter()
            .map(|t| {
                let username = usernames.get(&t.user_id).map(String::as_str);
                public_admin_wallet_transaction(t, username)
            })
            .collect::<Vec<_>>(),
        "total": total,
        "page": page,
        "page_size": page_size,
    })))
}

#[derive(Debug, Deserialize)]
struct WalletAdjustRequest {
    /// USD 十进制,非零:正 = 充值 / 负 = 扣减(AURUM_V1 D3 管理员人工调整)
    amount: f64,
    #[serde(default)]
    memo: Option<String>,
}

/// POST /admin/users/{id}/wallet/adjust:充值/扣减(append-only 流水;
/// 透支 400 `insufficient_balance`;零额/NaN/超界 400 `invalid_amount`)。
/// STACK_V1 S1.3:支持 `Idempotency-Key` 头(作用域 = 目标用户 + 本端点;
/// 重复提交零重复记账,语义同 subscribe_plan)。
async fn admin_wallet_adjust(
    State(app): State<PlatformState>,
    admin: FinanceContext,
    headers: axum::http::HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<WalletAdjustRequest>,
) -> Result<Response, GatewayError> {
    users::find_by_id(&app.pool, &id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    if !body.amount.is_finite() || body.amount == 0.0 || body.amount.abs() >= 1e7 {
        return Err(
            GatewayError::bad_request("amount must be a non-zero finite USD amount")
                .with_code("invalid_amount"),
        );
    }
    let memo = body.memo.unwrap_or_default();
    if memo.chars().count() > 256 {
        return Err(
            GatewayError::bad_request("memo must be at most 256 chars").with_code("invalid_memo")
        );
    }
    let now = db::now_epoch();
    // LAWRENCIUM_V1 D8(令⑪):日累计铸币上限(直接调账与批准单同一口径)。
    let minted = minted_today_micros(&app.pool, &id, now.epoch()).await?;
    let cap = MINT_DAILY_CAP_MICROS;
    let delta_micros = db::money::usd_to_micros(body.amount.abs());
    if minted + delta_micros > cap {
        return Err(
            GatewayError::bad_request("daily mint cap exceeded for this user")
                .with_code("mint_daily_cap_exceeded"),
        );
    }
    // 大额调账 = 双人复核:创建待批单(不动账),由**另一名**财务管理员批准。
    // TG05/D3:比较恒在整数 micro 域(wire f64 入口一次换算后即整数)
    if db::money::usd_to_micros(body.amount.abs()) >= MINT_DUAL_APPROVAL_THRESHOLD_MICROS {
        let guard = idempotency::IdempotencyKey::from_parts(
            headers.get("idempotency-key").and_then(|v| v.to_str().ok()),
            "POST",
            &format!("/admin/users/{id}/wallet/adjust"),
            &json!({ "amount": body.amount, "memo": memo }).to_string(),
        )
        .map_err(|code| {
            GatewayError::bad_request("idempotency key must be at most 200 chars").with_code(code)
        })?;
        let mut tx = app.pool.begin_with("BEGIN IMMEDIATE").await?;
        if let Some(guard) = &guard {
            match idempotency::begin(
                &mut tx,
                &id,
                idempotency::SCOPE_WALLET_ADJUST,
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
        }
        let requester = admin.0.user_id.clone();
        let row =
            db::mint::create_tx(&mut tx, &id, delta_micros, memo.trim(), &requester, now).await?;
        let payload = json!({ "mint_request": public_mint_request(&row) });
        if let Some(guard) = &guard {
            idempotency::complete(
                &mut tx,
                &id,
                idempotency::SCOPE_WALLET_ADJUST,
                guard.key(),
                202,
                &payload,
            )
            .await?;
        }
        tx.commit().await?;
        return Ok((StatusCode::ACCEPTED, Json(payload)).into_response());
    }
    let guard = idempotency::IdempotencyKey::from_parts(
        headers.get("idempotency-key").and_then(|v| v.to_str().ok()),
        "POST",
        &format!("/admin/users/{id}/wallet/adjust"),
        &json!({ "amount": body.amount, "memo": memo }).to_string(),
    )
    .map_err(|code| {
        GatewayError::bad_request("idempotency key must be at most 200 chars").with_code(code)
    })?;
    let mut tx = app.pool.begin_with("BEGIN IMMEDIATE").await?;
    if let Some(guard) = &guard {
        match idempotency::begin(
            &mut tx,
            &id,
            idempotency::SCOPE_WALLET_ADJUST,
            guard.key(),
            guard.request_fingerprint(),
            now,
        )
        .await?
        {
            idempotency::BeginOutcome::Replay { status, body } => {
                tx.commit().await?;
                // 唯一构造点 = `utils::idempotency_replayed`(头与码不得在腿内各写一份)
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
    let delta_micros = db::money::usd_to_micros(body.amount.abs());
    let kind = if body.amount > 0.0 { "topup" } else { "adjust" };
    // PLUTONIUM_V1 压力冒烟整改(P0-01):人工调账必须与复式账本同事务同额移动,
    // 否则 wallets.balance_micros 与 ledger_balances(USER_WALLET) 漂移 —— 被调账
    // 用户的下一次调用会在账本腿回滚(调用成功但零扣费,静默免单)。
    // 对冲账户 = PLATFORM_EQUITY(与 091 期初背书同语义;4001 起显式允许负值)。
    let row = db::wallet::adjust_with_ledger_tx(
        &mut tx,
        &id,
        if body.amount > 0.0 {
            delta_micros
        } else {
            -delta_micros
        },
        kind,
        memo.trim(),
        // 管理员调整无回溯单(它本身就是背书行为)⇒ ref_id NULL,与历史形态一致
        None,
        db::wallet::LedgerTxnType::Adjustment,
        "wallet_adjust",
        "PLATFORM_EQUITY",
        now,
    )
    .await?;
    let Some(tx_row) = row else {
        return Err(
            GatewayError::bad_request("insufficient wallet balance for this adjustment")
                .with_code("insufficient_balance"),
        );
    };
    // UNTRITRIUM_V1 D1(令①):管理调账与平台账户**等额反向配对**(守恒律;
    // 自主发放受透支下限把守,平台无备付 = 拒绝发放 422)。
    let platform_delta = if body.amount > 0.0 {
        -delta_micros
    } else {
        delta_micros
    };
    if let Err(e) = hermes_router_commerce::platform_wallet::mirror_tx(
        &mut tx,
        hermes_router_commerce::platform_wallet::PlatformEntryKind::Transfer,
        platform_delta,
        "user",
        Some(&id),
        "wallet_adjust",
        Some(&tx_row.id.to_string()),
        "管理员调账配对",
        now,
    )
    .await
    {
        tx.rollback().await?;
        return Err(map_mirror_error(e));
    }
    let balance = db::wallet::balance_tx(&mut tx, &id).await?;
    let payload = json!({
        "balance": db::money::micros_to_usd(balance),
        "transaction": public_wallet_transaction(&tx_row),
    });
    if let Some(guard) = &guard {
        idempotency::complete(
            &mut tx,
            &id,
            idempotency::SCOPE_WALLET_ADJUST,
            guard.key(),
            200,
            &payload,
        )
        .await?;
    }
    tx.commit().await?;
    Ok(Json(payload).into_response())
}

// ─── 铸币待批单(LAWRENCIUM_V1 D8;双人复核 + 日累计上限)────────────────────

fn mint_status_closed(raw: Option<&str>) -> Option<Option<&'static str>> {
    match raw {
        None => Some(None),
        Some("pending") => Some(Some("pending")),
        Some("approved") => Some(Some("approved")),
        Some("rejected") => Some(Some("rejected")),
        _ => None,
    }
}

/// GET /admin/mint-requests?status=pending|approved|rejected(缺省全部)。
async fn list_mint_requests(
    State(app): State<PlatformState>,
    _admin: FinanceContext,
    Query(q): Query<MintListQuery>,
) -> Result<Json<Value>, GatewayError> {
    let status = mint_status_closed(q.status.as_deref()).ok_or_else(|| {
        GatewayError::bad_request("status must be pending, approved or rejected")
            .with_code("invalid_mint_status")
    })?;
    // 分页口径与 wallet_page_params 同式(clamp_page_size 单源;页号 1 基)。
    let page = hermes_core_data::clamp_page_depth(q.page.unwrap_or(1));
    let page_size = db::settings::clamp_page_size(&app.pool, q.page_size).await?;
    let offset = (page - 1) * page_size;
    let (rows, total) = db::mint::list(&app.pool, status, page_size, offset).await?;
    Ok(Json(json!({
        "mint_requests": rows.iter().map(public_mint_request).collect::<Vec<_>>(),
        "total": total,
        "page": page,
        "page_size": page_size,
    })))
}

/// POST /admin/mint-requests/{id}/approve:**另一名**财务管理员批准并动账。
/// 同事务三步:pending → approved(条件 UPDATE 守卫幂等)→ 调账入账(复式腿)。
async fn mint_request_approve(
    State(app): State<PlatformState>,
    admin: FinanceContext,
    Path(id): Path<i64>,
) -> Result<Response, GatewayError> {
    let req = db::mint::find_by_id(&app.pool, id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    if req.status != "pending" {
        return Err(
            GatewayError::conflict("this mint request was already decided")
                .with_code("mint_request_already_decided"),
        );
    }
    if req.requested_by == admin.0.user_id {
        return Err(GatewayError::conflict(
            "the requester must not approve their own mint request",
        )
        .with_code("mint_self_approval_forbidden"));
    }
    let now = db::now_epoch();
    let minted = minted_today_micros(&app.pool, &req.target_user_id, now.epoch()).await?;
    let cap = MINT_DAILY_CAP_MICROS;
    if minted + req.amount_micros.abs() > cap {
        return Err(
            GatewayError::bad_request("daily mint cap exceeded for this user")
                .with_code("mint_daily_cap_exceeded"),
        );
    }
    let mut tx = app.pool.begin_with("BEGIN IMMEDIATE").await?;
    let decided = db::mint::decide_tx(&mut tx, id, "approved", &admin.0.user_id, now).await?;
    if decided == 0 {
        tx.rollback().await?;
        return Err(
            GatewayError::conflict("this mint request was already decided")
                .with_code("mint_request_already_decided"),
        );
    }
    let kind = if req.amount_micros > 0 {
        "topup"
    } else {
        "adjust"
    };
    let row = db::wallet::adjust_with_ledger_tx(
        &mut tx,
        &req.target_user_id,
        req.amount_micros,
        kind,
        req.memo.trim(),
        Some(&format!("mint:{id}")),
        db::wallet::LedgerTxnType::Adjustment,
        "wallet_adjust",
        "PLATFORM_EQUITY",
        now,
    )
    .await?;
    let Some(tx_row) = row else {
        tx.rollback().await?;
        return Err(
            GatewayError::bad_request("insufficient wallet balance for this adjustment")
                .with_code("insufficient_balance"),
        );
    };
    // UNTRITRIUM_V1 D1(令①):铸币批准与平台账户**等额反向配对**(守恒律;
    // 自主发放受透支下限把守,平台无备付 = 拒绝发放 422)。
    if let Err(e) = hermes_router_commerce::platform_wallet::mirror_tx(
        &mut tx,
        hermes_router_commerce::platform_wallet::PlatformEntryKind::Transfer,
        -req.amount_micros,
        "user",
        Some(&req.target_user_id),
        "mint_request",
        Some(&req.id.to_string()),
        "铸币批准配对",
        now,
    )
    .await
    {
        tx.rollback().await?;
        return Err(map_mirror_error(e));
    }
    let balance = db::wallet::balance_tx(&mut tx, &req.target_user_id).await?;
    let payload = json!({
        "mint_request": { "id": req.id, "status": "approved" },
        "balance": db::money::micros_to_usd(balance),
        "transaction": public_wallet_transaction(&tx_row),
    });
    tx.commit().await?;
    Ok(Json(payload).into_response())
}

/// POST /admin/mint-requests/{id}/reject:驳回(不动账;幂等守卫同批准)。
async fn mint_request_reject(
    State(app): State<PlatformState>,
    admin: FinanceContext,
    Path(id): Path<i64>,
) -> Result<Response, GatewayError> {
    let req = db::mint::find_by_id(&app.pool, id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    if req.status != "pending" {
        return Err(
            GatewayError::conflict("this mint request was already decided")
                .with_code("mint_request_already_decided"),
        );
    }
    let now = db::now_epoch();
    let mut tx = app.pool.begin_with("BEGIN IMMEDIATE").await?;
    let decided = db::mint::decide_tx(&mut tx, id, "rejected", &admin.0.user_id, now).await?;
    if decided == 0 {
        tx.rollback().await?;
        return Err(
            GatewayError::conflict("this mint request was already decided")
                .with_code("mint_request_already_decided"),
        );
    }
    tx.commit().await?;
    Ok(Json(json!({ "mint_request": { "id": req.id, "status": "rejected" } })).into_response())
}

// ─── 兑换码(PRISM_V1 D6)─────────────────────────────────────────────────────

/// UNBIQUADIUM D7(WO-122 令⑦):状态派生改按 claims 计数(`uses >= max_uses`
/// = 已核销「used」;投影列 redeemed_by/redeemed_at 仅作首兑回显)。
fn public_withdrawal(o: &db::withdrawal::WithdrawalOrderRow) -> Value {
    json!({
        "id": o.id,
        "withdrawal_no": o.withdrawal_no,
        "user_id": o.user_id,
        "amount": db::money::micros_to_usd(o.amount_micros),
        "currency": o.currency,
        "status": o.status,
        "psp_ref": o.psp_ref,
        "failure_reason": o.failure_reason,
        "requested_at": o.requested_at,
        "decided_by": o.decided_by,
        "decided_at": o.decided_at,
    })
}

fn withdrawal_not_found() -> GatewayError {
    GatewayError::not_found(
        crate::error::ApiError::new(
            "withdrawal not found",
            crate::error::ERROR_TYPE_INVALID_REQUEST,
        )
        .with_code("withdrawal_not_found"),
    )
}

#[derive(Debug, Default, Deserialize)]
struct WithdrawalListQuery {
    #[serde(default)]
    page: Option<i64>,
    #[serde(default)]
    page_size: Option<i64>,
    /// requested | paid | rejected;缺省 = 全部
    #[serde(default)]
    status: Option<String>,
}

/// GET /admin/withdrawals:处理队列(可筛状态;时间序倒排,R8 豁免)。
async fn list_withdrawals(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Query(q): Query<WithdrawalListQuery>,
) -> Result<Json<Value>, GatewayError> {
    if let Some(s) = q.status.as_deref() {
        if !matches!(s, "requested" | "paid" | "rejected") {
            return Err(
                GatewayError::bad_request("status must be requested, paid or rejected")
                    .with_code("invalid_withdrawal_status"),
            );
        }
    }
    let (page, page_size, offset) = wallet_page_params(
        &app,
        &WalletPageQuery {
            page: q.page,
            page_size: q.page_size,
        },
    )
    .await?;
    let (rows, total) =
        db::withdrawal::list_admin(&app.pool, q.status.as_deref(), page_size, offset).await?;
    Ok(Json(json!({
        "withdrawals": rows.iter().map(public_withdrawal).collect::<Vec<_>>(),
        "total": total,
        "page": page,
        "page_size": page_size,
    })))
}

#[derive(Debug, Default, Deserialize)]
struct WithdrawalPayRequest {
    /// 打款凭证(人工填;可空 —— 线下转账回单号等)
    #[serde(default)]
    psp_ref: Option<String>,
}

/// POST /admin/withdrawals/{id}/pay:打款(单 → paid;账本腿 应付款→PSP 清算)。
/// 重复打款 409 `withdrawal_already_decided`(状态机幂等)。
async fn pay_withdrawal(
    State(app): State<PlatformState>,
    admin: FinanceContext,
    Path(id): Path<i64>,
    Json(body): Json<WithdrawalPayRequest>,
) -> Result<Json<Value>, GatewayError> {
    let psp_ref = body.psp_ref.unwrap_or_default();
    let psp_ref = psp_ref.trim();
    if psp_ref.chars().count() > 128 {
        return Err(
            GatewayError::bad_request("psp_ref must be at most 128 chars")
                .with_code("invalid_memo"),
        );
    }
    let now = db::now_epoch();
    let mut tx = app.pool.begin_with("BEGIN IMMEDIATE").await?;
    let outcome = db::withdrawal::decide_tx(
        &mut tx,
        id,
        &admin.0.user_id,
        db::withdrawal::WithdrawalDecision::Paid {
            psp_ref: if psp_ref.is_empty() {
                None
            } else {
                Some(psp_ref)
            },
        },
        now,
    )
    .await?;
    match outcome {
        db::withdrawal::DecideOutcome::Decided(row) => {
            // URANIUM_V1 D3(Q-3 A):状态承载归流水单账本 —— 打款凭证回写 withdraw
            // 流水行说明(用户面「我的提现」板块退役后的唯一状态承载面)。
            if row.psp_ref.as_deref().is_some_and(|v| !v.is_empty()) {
                // CURIUM D5(CU-10):memo 注解走 commerce 漏斗唯一写入口(禁越域直写财务表)
                db::wallet::annotate_withdraw_tx(
                    &mut tx,
                    &row.withdrawal_no,
                    row.psp_ref.as_deref().unwrap_or_default(),
                )
                .await?;
            }
            tx.commit().await?;
            Ok(Json(json!({ "withdrawal": public_withdrawal(&row) })))
        }
        db::withdrawal::DecideOutcome::NotFound => {
            tx.rollback().await?;
            Err(withdrawal_not_found())
        }
        db::withdrawal::DecideOutcome::AlreadyDecided {
            status: current_status,
        } => {
            tx.rollback().await?;
            Err(GatewayError::conflict(&format!(
                "withdrawal already decided (current: {current_status})"
            ))
            .with_code("withdrawal_already_decided"))
        }
    }
}

#[derive(Debug, Deserialize)]
struct WithdrawalRejectRequest {
    /// 驳回原因(必填,≤256 字符;回显给用户)
    reason: String,
}

/// POST /admin/withdrawals/{id}/reject:驳回(单 → rejected;余额回滚 +
/// 账本反向两腿)。重复判定 409 `withdrawal_already_decided`。
async fn reject_withdrawal(
    State(app): State<PlatformState>,
    admin: FinanceContext,
    Path(id): Path<i64>,
    Json(body): Json<WithdrawalRejectRequest>,
) -> Result<Json<Value>, GatewayError> {
    let reason = body.reason.trim();
    if reason.is_empty() || reason.chars().count() > 256 {
        return Err(GatewayError::bad_request("reason must be 1..=256 chars")
            .with_code("invalid_rejection_reason"));
    }
    let now = db::now_epoch();
    let mut tx = app.pool.begin_with("BEGIN IMMEDIATE").await?;
    let outcome = db::withdrawal::decide_tx(
        &mut tx,
        id,
        &admin.0.user_id,
        db::withdrawal::WithdrawalDecision::Rejected { reason },
        now,
    )
    .await?;
    match outcome {
        db::withdrawal::DecideOutcome::Decided(row) => {
            // URANIUM_V1 D3(Q-3 A):驳回原因回写 withdraw 流水行说明(单账本承载)。
            // CURIUM D5(CU-10):memo 注解走 commerce 漏斗唯一写入口(禁越域直写财务表)
            db::wallet::annotate_withdraw_tx(&mut tx, &row.withdrawal_no, reason).await?;
            tx.commit().await?;
            Ok(Json(json!({ "withdrawal": public_withdrawal(&row) })))
        }
        db::withdrawal::DecideOutcome::NotFound => {
            tx.rollback().await?;
            Err(withdrawal_not_found())
        }
        db::withdrawal::DecideOutcome::AlreadyDecided {
            status: current_status,
        } => {
            tx.rollback().await?;
            Err(GatewayError::conflict(&format!(
                "withdrawal already decided (current: {current_status})"
            ))
            .with_code("withdrawal_already_decided"))
        }
    }
}
