//! 兑换码域管理呈现(WO-153 令③/④;自 `economy_admin.rs` 按域析出)。
//!
//! 为什么独立:收款(PSP 入站)与兑换码(平台面额凭证)是**两个域** —— 两者的开关、
//! 台账、对账与审计对象都不同(TERMS §36)。端点路径/方法/出参/稳定码**零变更**;
//! 领域实现住 `hermes-router-commerce`(钱包原语 + `redeem_code` 仓储)。
//!
//! 与 `economy_admin.rs` 的分工:后者只管**钱包与铸币/提现**(真金白银侧),
//! 本件只管**面额凭证的签发与核销台账**。

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::api::params::{
    batch_response, parse_numeric_ids, validate_batch, BatchItem, BatchOp, BatchRequest,
};
use hermes_router_http_auth::AdminContext;

use crate::db::{self, users};
use crate::error::GatewayError;
use crate::PlatformState;

// 兑换码域的治理政策位(随域走;旧住 `economy_admin`)+ 共享资金助手。
use super::economy_admin::{platform_insufficient_backing, wallet_page_params, WalletPageQuery};

/// 兑换码批次总额硬上限(micro-USD):单批 count × value 不得超过此界(铸币口有界)。
const REDEEM_BATCH_CAP_MICROS: i64 = 100_000 * hermes_core_primitives::money::MICROS_PER_USD;
/// RUTHERFORDIUM D3(RT-C6,令③铸币口对齐):兑换码**日累计铸造上限** ——
/// 批次上限(单批)之外的日累计政策位(默认 10 × 批次上限;业主可调)。
/// 口径 = 当日已创建码的总面值 + 本批面值(创建即铸币承诺,核销兑付)。
const REDEEM_DAILY_CAP_MICROS: i64 = 1_000_000 * hermes_core_primitives::money::MICROS_PER_USD;

/// 兑换码域路由(挂载点 = `platform/mod.rs`,与其它平台域同点 merge)。
pub fn routes() -> Router<PlatformState> {
    Router::new()
        .route(
            "/admin/redeem-codes",
            get(list_redeem_codes).post(create_redeem_codes),
        )
        .route(
            "/admin/redeem-codes/{id}",
            patch(update_redeem_code).delete(delete_redeem_code),
        )
        .route("/admin/redeem-codes/stats", get(redeem_code_stats))
        .route("/admin/redeem-codes/batch", post(batch_redeem_codes))
        .route("/admin/redeem-codes/{id}/reveal", get(reveal_redeem_code))
        // WO-127 批4 U4-3(令⑯):单码全部核销记录(时间序正排;分页懒加载)。
        .route(
            "/admin/redeem-codes/{id}/claims",
            get(list_redeem_code_claims),
        )
}

fn public_redeem_code(
    r: &db::wallet::RedeemCodeRow,
    redeemed_by_username: Option<&str>,
    uses: i64,
) -> Value {
    // 列表默认遮蔽(TG06/D7:掩码位 = 写入时冻结的 code_hint,前 6 后 4;明文
    // 列退役后运行期零解密)。SPECTRUM_V1 D4:明文回看走专用 reveal 端点
    // (admin 信任边界,与凭据/发件池/OAuth reveal 同口径)。
    let masked = if r.code_hint.is_empty() {
        "…".to_string()
    } else {
        r.code_hint.clone()
    };
    let status = if uses >= r.max_uses {
        "used"
    } else if r.is_active == 0 {
        "inactive"
    } else {
        "unused"
    };
    json!({
        "id": r.id,
        "code": masked,
        "status": status,
        "is_active": r.is_active != 0,
        "value": db::money::micros_to_usd(r.value_micros),
        "memo": r.memo,
        "created_by": r.created_by,
        "redeemed_by": r.redeemed_by,
        "redeemed_by_username": redeemed_by_username,
        "redeemed_at": r.redeemed_at,
        // UNBIQUADIUM D7:核销进度(一码多用户;uses >= max_uses = 已核销)
        "uses": uses,
        "max_uses": r.max_uses,
        "created_at": r.created_at,
    })
}

/// UNBIQUADIUM D7:批量核销记录数(单条 GROUP BY,禁逐行 N+1)。
async fn claim_counts(
    pool: &sqlx::SqlitePool,
    ids: &[i64],
) -> Result<std::collections::HashMap<i64, i64>, GatewayError> {
    if ids.is_empty() {
        return Ok(Default::default());
    }
    let mut qb = sqlx::QueryBuilder::<sqlx::Sqlite>::new(
        "SELECT code_id, COUNT(*) FROM wallet_redeem_code_claims WHERE code_id IN (",
    );
    let mut sep = qb.separated(", ");
    for id in ids {
        sep.push_bind(*id);
    }
    sep.push_unseparated(") GROUP BY code_id");
    let rows: Vec<(i64, i64)> = qb.build_query_as().fetch_all(pool).await?;
    Ok(rows.into_iter().collect())
}

#[derive(Debug, Deserialize)]
struct RedeemCodeCreateRequest {
    /// 单批生成数量(1..=`batch_limit`,APOGEE_V1 D6.1 settings 键)
    count: i64,
    /// 单张面额(USD 十进制,> 0)
    value: f64,
    /// UNBIQUADIUM D7(令⑦):每码可兑换次数上限(缺省 1 = 单兑旧行为;
    /// 同码同用户仍限兑一次)。
    #[serde(default)]
    max_uses: Option<i64>,
    #[serde(default)]
    memo: Option<String>,
}

/// POST /admin/redeem-codes:批量生成(明文本响应直接返回;另可经 GET /admin/redeem-codes/{{id}}/reveal 随时回看)。
async fn create_redeem_codes(
    State(app): State<PlatformState>,
    admin: AdminContext,
    Json(body): Json<RedeemCodeCreateRequest>,
) -> Result<Response, GatewayError> {
    // APOGEE_V1 D6.1:批量上限 = settings `batch_limit`(域 10..=2000;原硬编码 500)
    let batch_limit = db::settings::batch_limit(&app.pool).await?;
    if !(1..=batch_limit).contains(&body.count) {
        return Err(GatewayError::bad_request(&format!(
            "count must be between 1 and {batch_limit}"
        ))
        .with_code("invalid_redeem_count"));
    }
    if !body.value.is_finite() || body.value <= 0.0 {
        return Err(
            GatewayError::bad_request("value must be a positive finite USD amount")
                .with_code("invalid_redeem_value"),
        );
    }
    let max_uses = body.max_uses.unwrap_or(1);
    if !(1..=100_000).contains(&max_uses) {
        return Err(
            GatewayError::bad_request("max_uses must be between 1 and 100000")
                .with_code("invalid_redeem_max_uses"),
        );
    }
    let memo = body.memo.unwrap_or_default();
    if memo.chars().count() > 256 {
        return Err(
            GatewayError::bad_request("memo must be at most 256 chars").with_code("invalid_memo")
        );
    }
    let value_micros = db::money::usd_to_micros(body.value);
    // LAWRENCIUM_V1 D8(令⑪):兑换码批次**总额硬上限** —— count × value 是平台
    // 铸币口之一,必须有界(单码上限不变;越界 400 `invalid_redeem_value`)。
    // UNBIQUADIUM D7:一码多兑放大铸造敞口 ⇒ 上限口径 = count × value × max_uses。
    let batch_total = (body.count as i128) * (value_micros as i128) * (max_uses as i128);
    if batch_total > REDEEM_BATCH_CAP_MICROS as i128 {
        return Err(GatewayError::bad_request(&format!(
            "batch total value must not exceed {} USD",
            REDEEM_BATCH_CAP_MICROS / hermes_core_primitives::money::MICROS_PER_USD
        ))
        .with_code("invalid_redeem_value"));
    }
    // RT-C6:日累计口径并入铸币治理(创建即铸币承诺;与调账/兑换码核销同族闸)
    let now_epoch = db::now_epoch().epoch();
    let day_start = now_epoch - now_epoch.rem_euclid(hermes_core_primitives::time::DAY_SECS);
    let minted_today = crate::db::redeem_admin::minted_since(&app.pool, day_start).await?;
    if minted_today as i128 + batch_total > REDEEM_DAILY_CAP_MICROS as i128 {
        return Err(
            GatewayError::bad_request("daily redeem-code mint cap exceeded")
                .with_code("mint_daily_cap_exceeded"),
        );
    }
    // UNTRITRIUM_V1 D1(第一百三十一次业主令①):**铸造即备付** —— 平台账户必须
    // 能承担本批备付冻结(count × value × max_uses;守恒律:兑换码由平台账户
    // 出账,不是凭空铸币)。预检给管理端明确 422;事务内守卫仍兜并发竞态。
    let platform_balance =
        hermes_router_commerce::platform_wallet::balance(&app.pool).await? as i128;
    let negative_limit =
        hermes_router_commerce::platform_wallet::negative_limit(&app.pool).await? as i128;
    if platform_balance - batch_total < -negative_limit {
        return Err(platform_insufficient_backing());
    }
    // 100 bit 熵下唯一冲突概率不可达;重试兜底(全部换码重插,单条 set-based 原子)。
    //
    // **PLUMBUM_V1 D5(第七十一次业主令⑫ / 审计 PB-61)**:旧形态「三轮 × 逐行写」
    // 有两个缺陷 —— ① N 次写锁窗口(与推理落账争锁 ⇒ 现网 `db_busy`,PB-81);
    // ② **三轮全失败也返回 201**:循环体只 `break/continue`,落库行数从不校验,
    // 明码照回显 ⇒ 「返回成功但库里一行没有」的静默假成功(比报错更坏)。
    // 现:写入数必须 = 请求数,不足即失败(errors 面明确报错,由前端提示重试)。
    let mut created = Vec::with_capacity(body.count as usize);
    let mut inserted: u64 = 0;
    // TG06/D7(F4):明文禁落库 —— 生成即密封(hash/cipher/hint),明文本响应直接
    // 返回,另可随时经 reveal 端点回看;AAD 绑定 code_hash(id 插入前不可知,域绑定插入前已知唯一身份)。
    let master = app.master_secret.read().clone();
    for _ in 0..3 {
        created = (0..body.count)
            .map(|_| hermes_router_commerce::redeem_code::generate_redeem_code())
            .collect::<Vec<_>>();
        let sealed = created
            .iter()
            .map(|c| {
                let code_hash = hermes_core_primitives::crypto::sha256_hex(c.as_bytes());
                let code_cipher = crate::crypto::redeem_secret::encrypt(&master, &code_hash, c)
                    .map_err(|_| {
                        GatewayError::service_unavailable(
                            "master secret unavailable; cannot seal redeem codes",
                        )
                        .with_code("secret_unavailable")
                    })?;
                Ok(db::wallet::SealedRedeemCode {
                    code_hash,
                    code_cipher,
                    code_hint: hermes_router_commerce::redeem_code::code_hint(c),
                })
            })
            .collect::<Result<Vec<_>, GatewayError>>()?;
        match db::wallet::create_codes(
            &app.pool,
            &sealed,
            value_micros,
            memo.trim(),
            Some(admin.0.user_id.as_str()),
            db::now_epoch(),
            max_uses,
        )
        .await
        {
            Ok(n) => {
                inserted = n;
                break;
            }
            Err(e) if db::is_unique_violation(&e) => continue,
            // 并发窗口内平台头寸被他人动掉 = 备付不足(守恒律)
            Err(e) if e.to_string().contains("negative limit") => {
                return Err(platform_insufficient_backing());
            }
            Err(e) => return Err(e.into()),
        }
    }
    if inserted != body.count as u64 {
        // 三轮都因唯一冲突失败(或写入数不符)= 无一张落库 ⇒ 必须失败,禁 201。
        return Err(GatewayError::from(sqlx::Error::Protocol(format!(
            "redeem codes not persisted: expected {}, inserted {}",
            body.count, inserted
        ))));
    }
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "created": created.len(),
            "max_uses": max_uses,
            // 展示形态(5-5-5-5 分组);完整明码唯一出口
            "codes": created
                .iter()
                .map(|c| hermes_router_commerce::redeem_code::format_redeem_code(c))
                .collect::<Vec<_>>(),
        })),
    )
        .into_response())
}

#[derive(Debug, Deserialize)]
struct RedeemCodeListQuery {
    #[serde(default)]
    page: Option<i64>,
    #[serde(default)]
    page_size: Option<i64>,
    /// unused | used | inactive;缺省 = 全部
    #[serde(default)]
    status: Option<String>,
}

/// GET /admin/redeem-codes:分页列表(遮蔽展示;R8 豁免:id 倒排时间序)。
async fn list_redeem_codes(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Query(q): Query<RedeemCodeListQuery>,
) -> Result<Json<Value>, GatewayError> {
    let (page, page_size, offset) = wallet_page_params(
        &app,
        &WalletPageQuery {
            page: q.page,
            page_size: q.page_size,
        },
    )
    .await?;
    let status = q.status.as_deref();
    if let Some(s) = status {
        if !matches!(s, "unused" | "used" | "inactive") {
            return Err(
                GatewayError::bad_request("status must be unused, used or inactive")
                    .with_code("invalid_redeem_status"),
            );
        }
    }
    let (rows, total) = db::wallet::list_codes_paged(&app.pool, status, page_size, offset).await?;
    let mut user_ids: Vec<String> = rows.iter().filter_map(|r| r.redeemed_by.clone()).collect();
    user_ids.sort_unstable();
    user_ids.dedup();
    let usernames = users::usernames_for_ids(&app.pool, &user_ids).await?;
    let ids: Vec<i64> = rows.iter().map(|r| r.id).collect();
    let claims = claim_counts(&app.pool, &ids).await?;
    Ok(Json(json!({
        "redeem_codes": rows.iter().map(|r| {
            let username = r.redeemed_by.as_ref().and_then(|id| usernames.get(id));
            public_redeem_code(r, username.map(String::as_str), claims.get(&r.id).copied().unwrap_or(0))
        }).collect::<Vec<_>>(),
        "total": total,
        "page": page,
        "page_size": page_size,
    })))
}

/// GET /admin/redeem-codes/stats:全量在库统计，不受分页或筛选影响。
async fn redeem_code_stats(
    State(app): State<PlatformState>,
    _admin: AdminContext,
) -> Result<Json<Value>, GatewayError> {
    Ok(Json(
        json!({ "stats": db::wallet::code_stats(&app.pool).await? }),
    ))
}

#[derive(Debug, Deserialize)]
struct RedeemCodeUpdateRequest {
    is_active: bool,
}

/// PUT /admin/redeem-codes/{id}:启停(CREST_V1 D2:已核销亦可启停,守卫退役)。
async fn update_redeem_code(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
    Json(body): Json<RedeemCodeUpdateRequest>,
) -> Result<Json<Value>, GatewayError> {
    let Some(row) = db::wallet::find_code_by_id(&app.pool, id).await? else {
        return Err(GatewayError::admin_not_found());
    };
    if let Some(updated) = db::wallet::set_code_active(&app.pool, id, body.is_active).await? {
        let username = match updated.redeemed_by.as_deref() {
            Some(user_id) => users::find_by_id(&app.pool, user_id)
                .await?
                .map(|u| u.username),
            None => None,
        };
        let uses = claim_counts(&app.pool, &[updated.id])
            .await?
            .get(&updated.id)
            .copied()
            .unwrap_or(0);
        return Ok(Json(
            json!({ "redeem_code": public_redeem_code(&updated, username.as_deref(), uses) }),
        ));
    }
    let _ = row;
    // 0 行 = 并发删除竞态(启停守卫已退役,不再产生「已核销」拒绝)
    Err(GatewayError::admin_not_found())
}

/// DELETE /admin/redeem-codes/{id}:删除(CREST_V1 D2:无限制,已核销亦可删;
/// 核销账目史保留于 wallet_transactions)。
async fn delete_redeem_code(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
) -> Result<Json<Value>, GatewayError> {
    db::wallet::find_code_by_id(&app.pool, id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    if db::wallet::delete_code(&app.pool, id).await? == 0 {
        return Err(GatewayError::admin_not_found());
    }
    Ok(Json(json!({ "ok": true })))
}

/// GET /admin/redeem-codes/{id}/reveal:明文回看(SPECTRUM_V1 D4)。
/// D7 改判(TG06/F4):码为密文入库(code_hash+code_cipher),回显走 cipher
/// 解密(主密钥缺失/解密失败 503 fail-closed,与凭据/发件池 reveal 同款);
/// 口径与凭据/mail-sender/oauth reveal 先例同属 admin 信任边界。
async fn reveal_redeem_code(
    State(app): State<PlatformState>,
    admin: AdminContext,
    ip: hermes_router_http_auth::ClientIp,
    Path(id): Path<i64>,
) -> Result<Json<Value>, GatewayError> {
    let row = db::wallet::find_code_by_id(&app.pool, id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    let secret_unavailable = || {
        GatewayError::service_unavailable(
            "redeem code cannot be decrypted (master secret missing or backfill incomplete)",
        )
        .with_code("secret_unavailable")
    };
    let code_hash = row.code_hash.clone().ok_or_else(secret_unavailable)?;
    let cipher = row.code_cipher.clone().ok_or_else(secret_unavailable)?;
    let plain = crate::crypto::redeem_secret::decrypt(
        &app.master_secret.read().clone(),
        &code_hash,
        &cipher,
    )
    .map_err(|_| secret_unavailable())?;
    // TG06/D5(F1):GET 型 reveal 落持久审计(中间件只覆盖非 GET)
    if let Err(e) = hermes_router_account::admin_events::record(
        &app.pool,
        &admin.0.user_id,
        "GET",
        &format!("/admin/redeem-codes/{id}/reveal"),
        &ip.0,
    )
    .await
    {
        tracing::error!(error = %e, code_id = id, "redeem code reveal audit failed");
    }
    Ok(Json(
        json!({ "code": hermes_router_commerce::redeem_code::format_redeem_code(&plain) }),
    ))
}

/// GET /admin/redeem-codes/{id}/claims:全部核销记录(时间序正排;WO-127 批4
/// U4-3 令⑯「查看每一个码的所有的兑换数据」)。用户名经账户域批查(零 N+1;
/// commerce 域禁碰 users 表),已删除用户核销行保留 user_id = NULL ⇒
/// username = null(核销事实不因用户删除消失,TERMS redeem 语义同律)。
async fn list_redeem_code_claims(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Path(id): Path<i64>,
    Query(q): Query<WalletPageQuery>,
) -> Result<Json<Value>, GatewayError> {
    db::wallet::find_code_by_id(&app.pool, id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    let (page, page_size, offset) = wallet_page_params(&app, &q).await?;
    let (rows, total) = db::wallet::list_claims_paged(&app.pool, id, page_size, offset).await?;
    let mut user_ids: Vec<String> = rows.iter().filter_map(|c| c.user_id.clone()).collect();
    user_ids.sort_unstable();
    user_ids.dedup();
    let usernames = users::usernames_for_ids(&app.pool, &user_ids).await?;
    Ok(Json(json!({
        "claims": rows.iter().map(|c| {
            let username = c.user_id.as_ref().and_then(|uid| usernames.get(uid));
            json!({
                "id": c.id,
                "code_id": c.code_id,
                "user_id": c.user_id,
                "username": username,
                "value": db::money::micros_to_usd(c.value_micros),
                "redeemed_at": c.redeemed_at,
            })
        }).collect::<Vec<_>>(),
        "total": total,
        "page": page,
        "page_size": page_size,
    })))
}

/// POST /admin/redeem-codes/batch:批量启停/删除(SPECTRUM_V1 D4)。
/// 部分成功契约(对齐五实体批量基建):逐项复用单实体守卫语义 ——
/// 已核销行 enable/disable/delete 统一收集稳定码 `redeem_used`,
/// 不存在收集 `resource not found`,永不因单项失败中断。
async fn batch_redeem_codes(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Json(body): Json<BatchRequest>,
) -> Result<Json<Value>, GatewayError> {
    let (ids, op) = validate_batch(&body, db::settings::batch_limit(&app.pool).await?)?;
    let ids = parse_numeric_ids(ids)?;
    let mut results: Vec<BatchItem> = Vec::with_capacity(ids.len());
    for id in ids {
        let outcome: Result<(), String> = match op {
            BatchOp::Enable | BatchOp::Disable => {
                match db::wallet::find_code_by_id(&app.pool, id).await {
                    Ok(None) => Err("resource not found".to_string()),
                    Err(e) => Err(e.to_string()),
                    Ok(Some(_)) => {
                        let is_active = matches!(op, BatchOp::Enable);
                        match db::wallet::set_code_active(&app.pool, id, is_active).await {
                            Ok(Some(_)) => Ok(()),
                            // CREST_V1 D2:启停守卫退役(已核销亦可),0 行 = 并发删除
                            Ok(None) => Err("resource not found".to_string()),
                            Err(e) => Err(e.to_string()),
                        }
                    }
                }
            }
            BatchOp::Delete => match db::wallet::find_code_by_id(&app.pool, id).await {
                Ok(None) => Err("resource not found".to_string()),
                Err(e) => Err(e.to_string()),
                Ok(Some(_)) => match db::wallet::delete_code(&app.pool, id).await {
                    // CREST_V1 D2:无限制删除(已核销亦可;账目史在流水)
                    Ok(0) => Err("resource not found".to_string()),
                    Ok(_) => Ok(()),
                    Err(e) => Err(e.to_string()),
                },
            },
        };
        results.push(match outcome {
            Ok(()) => BatchItem {
                id: id.to_string(),
                ok: true,
                error: None,
            },
            Err(msg) => BatchItem {
                id: id.to_string(),
                ok: false,
                error: Some(msg),
            },
        });
    }
    Ok(batch_response(results))
}

// ─── 提现处理队列(FERRUM_V1 D7;Q-2 人工打款 MVP)──────────────────────────
