//! 管理端 · 用户治理(platform 域,TERRA_V1 D2/VM-02;APEX_V1 D6 二期摘出)。
//!
//! 用户 CRUD / 状态 / 硬删 / 密码重置 / 会话吊销 / 登录与安全事件 + 防护矩阵
//! (ORBIT_V1 D6:初始管理员与自我操作免疫)。批量族里只有 **users** 单项与
//! `/admin/users/batch` 属通用域;渠道 / 上游模型 / 平台模型的批量族留业务侧
//! `admin.rs`(它们是跨实体装配资产,不是平台治理能力)。
//! 端点路径、出参形状与稳定码与搬迁前逐字节相同(纯文件归口,零行为变化)。
use axum::extract::{Path, Query, State};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;

use crate::api::params::{
    batch_response, page_window, validate_batch, BatchItem, BatchOp, BatchRequest, ListPageQuery,
};
use crate::crypto;
use crate::db::{self, users};
use crate::error::GatewayError;
use crate::PlatformState;
use hermes_router_http_auth::AdminContext;

/// 通用域路由聚合(TERRA_V1 D2;`platform::routes()` 单点 merge)。
pub fn routes() -> Router<PlatformState> {
    Router::new()
        .route("/admin/users", get(list_users).post(create_user))
        // MAGNESIUM_V1 D5(业主令⑤):用户域数据分析(增长/活跃/邮箱/第三方)。
        // 静态段先于 `{id}` 注册;axum 静态路由天然优先。
        .route("/admin/users/analytics", get(users_analytics))
        .route("/admin/users/batch", post(batch_users))
        .route(
            "/admin/users/{id}",
            get(get_user).patch(update_user).delete(delete_user),
        )
        // WO-111 G9-T1(令⑬):username→user 只读解析(用户信息页 `/id/{username}`
        // 双轨数据源;静态段与 `{id}` 单段路径无歧义)。
        .route(
            "/admin/users/by-username/{username}",
            get(get_user_by_username),
        )
        // PLATINUM_V1 D7:订阅指派/钱包/兑换码(经济域)归集 platform/economy_admin
        .route("/admin/users/{id}/password", patch(reset_password))
        // GRANITE_V1 D11:登录与安全事件审计
        .route("/admin/users/{id}/auth-events", get(admin_user_auth_events))
        .route("/admin/users/{id}/status", patch(update_user_status))
        .route("/admin/users/{id}/revoke-sessions", post(revoke_sessions))
}

// ─── Users & subscriptions ───────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
struct PageQuery {
    #[serde(default)]
    page: Option<u32>,
    #[serde(default)]
    page_size: Option<u32>,
}

/// FULL_V1 G-1:用户服务端搜索(username/email 模糊匹配)。
/// UNTRISEPTIUM_V1 令③:+ `oauth_provider` 按第三方绑定平台筛选
/// (绑定账号独立列表页退役,筛选收敛到用户列表)。
#[derive(Debug, Deserialize)]
struct UserSearch {
    #[serde(default)]
    q: Option<String>,
    #[serde(default)]
    oauth_provider: Option<String>,
    // UNQUADBIUM_V1 令⑦:状态(active/disabled)与邮箱域(识别名单)筛选
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    email_domain: Option<String>,
    // 业主令⑮:列表排序(sort = username|balance,默认 username;order = asc|desc)
    #[serde(default)]
    sort: Option<String>,
    #[serde(default)]
    order: Option<String>,
}

async fn list_users(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Query(q): Query<PageQuery>,
    Query(f): Query<UserSearch>,
) -> Result<Json<Value>, GatewayError> {
    let page = hermes_core_data::clamp_page_depth(q.page.unwrap_or(1) as i64);
    let page_size = app
        .gateway_settings
        .load()
        .clamp_page_size(q.page_size.map(i64::from));
    let sort = f.sort.as_deref().unwrap_or("username");
    let order = f.order.as_deref().unwrap_or("asc");
    let sort = match (sort, order) {
        ("username", "asc") => db::users::UserListSort::UsernameAsc,
        ("username", "desc") => db::users::UserListSort::UsernameDesc,
        ("balance", "asc") => db::users::UserListSort::BalanceAsc,
        ("balance", "desc") => db::users::UserListSort::BalanceDesc,
        _ => {
            return Err(GatewayError::bad_request(
                "sort must be username or balance and order must be asc or desc",
            )
            .with_code("invalid_request"))
        }
    };
    // WO-162 令④:邮箱筛选 = 识别条目键(规则 name)或 `other`;谓词由识别规则生成
    // (优先级语义与分布统计同源),不再对原始域名做后缀 LIKE。
    let email_domain = f
        .email_domain
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let domain_filter = match email_domain {
        Some(key) => {
            let rules = db::email_domain_rules::list_active(&app.pool).await?;
            let (sql, binds) = db::email_domain_rules::filter_predicate(&rules, key);
            Some(users::SqlTextFilter { sql, binds })
        }
        None => None,
    };
    let (rows, total) = users::list_ordered(
        &app.pool,
        hermes_core_data::PageWindow {
            limit: page_size,
            offset: (page - 1) * page_size,
        },
        f.q.as_deref(),
        f.oauth_provider.as_deref(),
        f.status.as_deref(),
        domain_filter.as_ref(),
        sort,
    )
    .await?;
    // IRIDIUM_V1 令⑬：订阅/计划已删除 —— 列表行只带身份事实。
    // WO-120 令③：补钱包余额（批量 IN 单查询；禁逐行 balance = N+1）。
    let ids: Vec<String> = rows.iter().map(|u| u.id.clone()).collect();
    let balances = db::wallet::balances_for(&app.pool, &ids).await?;
    let mut out = Vec::with_capacity(rows.len());
    for u in rows {
        let balance = balances.get(&u.id).copied().unwrap_or(0);
        out.push(json!({
            "user": u.public(),
            "token_version": u.token_version,
            "wallet": { "balance": db::money::micros_to_usd(balance) },
        }));
    }
    Ok(Json(
        json!({ "users": out, "total": total, "page": page, "page_size": page_size }),
    ))
}

/// 用户域分析窗口(闭集;业主令⑤)。
#[derive(Debug, Deserialize)]
struct AnalyticsQuery {
    #[serde(default)]
    days: Option<u32>,
}

/// GET /admin/users/analytics?days=7|30|90(MAGNESIUM_V1 D5,业主令⑤)。
///
/// 一次请求四维并出:增长(日新增 + 累计)/ 活跃(日去重调用人数)/
/// 邮箱三分类(含未绑定)/ 第三方平台绑定分布。口径属事实:守恒与去重全在服务端,
/// 呈现层零自算(ACHROMATIC 同律)。日期桶 = UTC 日(`YYYY-MM-DD`),前端直出。
async fn users_analytics(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Query(q): Query<AnalyticsQuery>,
) -> Result<Json<Value>, GatewayError> {
    let days = q.days.unwrap_or(30);
    if !db::user_analytics::ANALYTICS_WINDOWS.contains(&days) {
        return Err(GatewayError::bad_request("days must be one of 7, 30, 90")
            .with_code("invalid_analytics_days"));
    }

    let (from_ts, to_ts) = db::user_analytics::window_epoch(days);
    let before = db::user_analytics::total_before(&app.pool, from_ts).await?;
    let growth_rows = db::user_analytics::growth(&app.pool, from_ts, to_ts).await?;
    let activity_rows = db::user_analytics::activity(&app.pool, from_ts, to_ts).await?;
    let active_users_window =
        db::user_analytics::active_users_window(&app.pool, from_ts, to_ts).await?;
    let email = db::user_analytics::email_counts(&app.pool).await?;
    let bound_users = db::user_analytics::oauth_bound_users(&app.pool).await?;
    let providers = db::user_analytics::oauth_providers(&app.pool).await?;

    let from_idx = db::user_analytics::day_index(from_ts);
    let to_idx = db::user_analytics::day_index(to_ts);

    let mut growth_by_day: HashMap<i64, i64> = HashMap::new();
    for row in growth_rows {
        growth_by_day.insert(row.day_idx, row.new_users);
    }
    let mut growth = Vec::with_capacity((to_idx - from_idx) as usize);
    let mut running = before;
    let mut new_users_total = 0i64;
    for idx in from_idx..to_idx {
        let new_users = growth_by_day.get(&idx).copied().unwrap_or(0);
        running += new_users;
        new_users_total += new_users;
        growth.push(json!({
            "date": db::user_analytics::day_key(idx),
            "new_users": new_users,
            "total_users": running,
        }));
    }

    let mut activity_by_day: HashMap<i64, i64> = HashMap::new();
    for row in activity_rows {
        activity_by_day.insert(row.day_idx, row.active_users);
    }
    let activity: Vec<Value> = (from_idx..to_idx)
        .map(|idx| {
            json!({
                "date": db::user_analytics::day_key(idx),
                "active_users": activity_by_day.get(&idx).copied().unwrap_or(0),
            })
        })
        .collect();

    let oauth_providers: Vec<Value> = providers
        .into_iter()
        .map(|p| json!({ "provider": p.provider, "label": p.label, "users": p.users }))
        .collect();

    Ok(Json(json!({
        "days": days,
        "from": db::user_analytics::day_key(from_idx),
        "to": db::user_analytics::day_key(to_idx - 1),
        "new_users_total": new_users_total,
        "active_users_window": active_users_window,
        "growth": growth,
        "activity": activity,
        "email": {
            "total": email.total,
            "with_email_verified": email.with_email_verified,
            "with_email_unverified": email.with_email_unverified,
            "without_email": email.without_email,
        },
        "oauth": {
            "bound_users": bound_users,
            "unbound_users": (email.total - bound_users).max(0),
            "providers": oauth_providers,
        },
    })))
}

/// GET /admin/users/{id}(NOVA_V1 D3):单用户详情快照 —— 身份 + 订阅 + 钱包余额。
/// 用户信息页管理员视图数据源;与列表行(/admin/users)同源拼装,零新查询面;
/// 钱包余额出参 = USD 十进制(micros_to_usd 单源,与 /auth/me、钱包端点同口径)。
/// APEX_V1 D2(要求②,拍板 P10)聚合扩列:subscription 补 `cycle/price`
/// (NOVA 契约欠账清算,/auth/me 同式);+ `password_set`(空串哨兵派生)、
/// + `oauth_identities[]`(第三方绑定,account 仓储直读)、+ `key_count`(API 密钥数)。
async fn get_user(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Path(id): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    let u = users::find_by_id(&app.pool, &id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    user_detail_json(&app, &u).await
}

/// WO-111 G9-T1(令⑬):username→user 只读解析 —— 用户信息页 `/id/{username}`
/// 双轨的管理端数据源。出参与 `GET /admin/users/{id}` 逐字节同形(同一拼装件,
/// 零第二实现);查无此人 → `admin_not_found`(与 E087 同码同体,RFC 9110 404)。
async fn get_user_by_username(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Path(username): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    let u = users::find_by_username(&app.pool, &username)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    user_detail_json(&app, &u).await
}

/// 详情聚合拼装单源(`get_user` / `get_user_by_username` 共用):身份 + token
/// 版本 + 密码位 + 注册 IP + 钱包余额 + 第三方绑定 + 密钥数(五组键,APEX D2)。
async fn user_detail_json(
    app: &PlatformState,
    u: &users::UserRow,
) -> Result<Json<Value>, GatewayError> {
    let identities = hermes_router_oauth::identities_for_user(&app.pool, &u.id).await?;
    let key_count = app.api_key_count.count_for_user(&app.pool, &u.id).await?;
    let balance = db::wallet::balance(&app.pool, &u.id).await?;
    let register_ip = users::register_ip(&app.pool, &u.id).await?;
    Ok(Json(json!({
        "user": u.public(),
        "token_version": u.token_version,
        "password_set": !u.password_hash.is_empty(),
        "register_ip": register_ip,
        "wallet": { "balance": db::money::micros_to_usd(balance) },
        "oauth_identities": identities.iter().map(hermes_router_oauth::OAuthIdentityPublic::from).collect::<Vec<_>>(),
        "key_count": key_count,
    })))
}

/// GET /admin/users/{id}/auth-events:登录与安全事件审计
/// (GRANITE_V1 D11;事件倒序分页;404 = 用户不存在)。
async fn admin_user_auth_events(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Path(id): Path<String>,
    Query(q): Query<ListPageQuery>,
) -> Result<Json<Value>, GatewayError> {
    users::find_by_id(&app.pool, &id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    let (limit, offset, page, page_size) = page_window(&app.gateway_settings.load(), &q);
    let (rows, total) = users::list_auth_events(&app.pool, &id, limit, offset).await?;
    Ok(Json(json!({
        "events": rows,
        "total": total,
        "page": page,
        "page_size": page_size,
    })))
}

#[derive(Debug, Deserialize)]
struct ResetPasswordRequest {
    pub password: String,
}

/// PUT /admin/users/{id}/password:重置密码并吊销全部会话(BP §10.2)
async fn reset_password(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Path(id): Path<String>,
    Json(body): Json<ResetPasswordRequest>,
) -> Result<Json<Value>, GatewayError> {
    // ORBIT_V1 D6:初始管理员密码对管理端免疫(防「夺权」路径)
    guard_not_initial_admin(&app.pool, &id).await?;
    // GRANITE_V1 D12:策略化校验 + 仓储单源落库(消除内联规则副本与内联 UPDATE,R14/C15)
    let password_policy = hermes_router_account::settings::password_policy(&app.pool).await?;
    if let Err(reason) = password_policy.validate(&body.password) {
        return Err(GatewayError::bad_request(reason).with_code("invalid_password"));
    }
    let hash = crypto::hash_password(&body.password).map_err(|_| GatewayError::server())?;
    // 仓储单源(非事务形态:两步顺序提交;语义与原单事务等价 —— 重置后即强制登出)
    db::users::set_password(&app.pool, &id, &hash).await?;
    db::users::bump_token_version(&app.pool, &id).await?;
    // GRANITE_V1 D11:管理员重置密码 = 安全事件(detail 区分路径)
    db::users::record_auth_event(
        &app.pool,
        Some(&id),
        "",
        "password_changed",
        "",
        "",
        "admin reset",
    )
    .await;
    tracing::info!(user_id = %id, "admin reset password");
    Ok(Json(json!({ "ok": true })))
}

/// POST /admin/users/{id}/revoke-sessions:强制登出(BP §7.2)
async fn revoke_sessions(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Path(id): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    // ORBIT_V1 D6:初始管理员会话对管理端免疫
    guard_not_initial_admin(&app.pool, &id).await?;
    // RECTIFY_V3 P6:revoke = token_version 自增(JwtService 不再持有 pool)
    users::bump_token_version(&app.pool, &id).await?;
    // SUMMIT_V1 D3(业主要求③):出参附新 token_version 快照 —— 管理台行内
    // vN 徽标就地更新,不再「待翻页/刷新对齐」
    let token_version = users::find_by_id(&app.pool, &id)
        .await?
        .map(|u| u.token_version)
        .unwrap_or(0);
    tracing::info!(user_id = %id, "admin revoked all sessions");
    Ok(Json(json!({ "ok": true, "token_version": token_version })))
}

/// 用户单项执行:启停;delete = 逻辑删除(等价停用,PORTAL_V2 非范围 B-7);
/// 自我保护:当前管理员本人不可停用/删除;停用即强制登出。
/// 批量单项执行(users;ORBIT_V1 D5/D6):delete = **物理删除**(级联语义
/// 同单删);enable/disable/delete 全部受防护矩阵约束(自我/初始管理员,
/// 逐项错误,不中断)。
async fn batch_one_user(
    pool: &sqlx::SqlitePool,
    tombstone: &dyn crate::ports::RollupTombstonePort,
    id: &str,
    op: BatchOp,
    admin_id: &str,
) -> Result<(), String> {
    let user = users::find_by_id(pool, id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "resource not found".to_string())?;
    // ORBIT_V1 D6:初始管理员守卫优先(含操作者自身),自我守卫并存
    if user.is_initial_admin != 0 && op != BatchOp::Enable {
        return Err("cannot_modify_initial_admin".to_string());
    }
    if id == admin_id && op != BatchOp::Enable {
        return Err("cannot_modify_self".to_string());
    }
    match op {
        BatchOp::Delete => {
            // UNPENTENNIUM D6(令⑤):删户同事务回填 rollup 用户维墓碑
            // (CU-12 崩溃窗纪律:提交后另起事务 = detail 已并哨兵而 rollup 仍带原键)
            let mut tx = pool
                .begin_with("BEGIN IMMEDIATE")
                .await
                .map_err(|e| e.to_string())?;
            users::delete_user_tx(&mut tx, id)
                .await
                .map_err(|e| e.to_string())?;
            // 墓碑回填经端口(实现 = 网关 usage-sqlite;ND-04 platform 禁 usage 反向边)
            tombstone
                .unbind_user_tx(&mut tx, id)
                .await
                .map_err(|e| e.to_string())?;
            tx.commit().await.map_err(|e| e.to_string())?;
            hermes_core_primitives::auth_epoch::bump();
        }
        BatchOp::Enable => {
            users::set_active(pool, id, true)
                .await
                .map_err(|e| e.to_string())?;
        }
        BatchOp::Disable => {
            users::set_active(pool, id, false)
                .await
                .map_err(|e| e.to_string())?;
            // 停用即强制登出(增量 token_version 使既有 refresh 失效)
            let _ = users::bump_token_version(pool, id).await;
        }
    }
    Ok(())
}
/// POST /admin/users/batch:用户批量启停/删除(逻辑删除,PORTAL_V2 非范围 B-7)。
async fn batch_users(
    State(app): State<PlatformState>,
    admin: AdminContext,
    Json(body): Json<BatchRequest>,
) -> Result<Json<Value>, GatewayError> {
    let (ids, op) = validate_batch(&body, app.gateway_settings.load().batch_limit)?;
    let admin_id = admin.0.user_id;
    let mut results: Vec<BatchItem> = Vec::with_capacity(ids.len());
    for id in ids {
        match batch_one_user(&app.pool, app.rollup_tombstone.as_ref(), &id, op, &admin_id).await {
            Ok(()) => results.push(BatchItem {
                id: id.clone(),
                ok: true,
                error: None,
            }),
            Err(msg) => results.push(BatchItem {
                id,
                ok: false,
                error: Some(msg),
            }),
        }
    }
    Ok(batch_response(results))
}

#[derive(Debug, Deserialize)]
struct UpdateUserStatusRequest {
    is_active: bool,
}

// ─── 防护矩阵(ORBIT_V1 D6)─────────────────────────────────────────────────
// 初始管理员的全部管理端单实体写与删除,对任何操作者(含其自身)免疫;
// 自我操作守卫独立并存(细节见 §5.6 矩阵表)。

/// 统一 400 信封构造(稳定 code + invalid_request 类型)。
fn guarded_error(code: &'static str, message: &str) -> GatewayError {
    GatewayError::new(
        axum::http::StatusCode::BAD_REQUEST,
        crate::error::ApiError::new(message, crate::error::ERROR_TYPE_INVALID_REQUEST)
            .with_code(code),
    )
}

/// 目标定位 + 初始管理员守卫(命中 → 400 cannot_modify_initial_admin)。
async fn guard_not_initial_admin(
    pool: &sqlx::SqlitePool,
    id: &str,
) -> Result<users::UserRow, GatewayError> {
    let user = users::find_by_id(pool, id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    if user.is_initial_admin != 0 {
        return Err(guarded_error(
            "cannot_modify_initial_admin",
            "the initial admin account is immutable",
        ));
    }
    Ok(user)
}

/// PUT /admin/users/{id}/status:用户启停(PORTAL_V2 §5.5)。
/// 停用 = 全局拒绝(login 403 / refresh 401 / 全部 API 401)+ 强制登出;
/// 防护矩阵(ORBIT_V1 D6):自我 400 `cannot_modify_self_status`;
/// 初始管理员 400 `cannot_modify_initial_admin`(任何操作者含其自身)。
async fn update_user_status(
    State(app): State<PlatformState>,
    admin: AdminContext,
    Path(id): Path<String>,
    Json(body): Json<UpdateUserStatusRequest>,
) -> Result<Json<Value>, GatewayError> {
    // ORBIT_V1 D6:初始管理员守卫优先(含其自身),自我守卫并存
    let user = guard_not_initial_admin(&app.pool, &id).await?;
    if id == admin.0.user_id {
        return Err(guarded_error(
            "cannot_modify_self_status",
            "cannot change the status of the current admin",
        ));
    }
    users::set_active(&app.pool, &id, body.is_active).await?;
    if !body.is_active {
        let _ = users::bump_token_version(&app.pool, &id).await;
    }
    tracing::info!(
        user_id = id,
        active = body.is_active,
        "admin set user status"
    );
    let mut public = user.public();
    public.is_active = body.is_active;
    Ok(Json(json!({ "user": public })))
}

/// DELETE /admin/users/{id}:物理删除(ORBIT_V1 D5)。
/// 级联:sessions 无表(JWT)/ subscriptions / api_keys / email_verifications
/// CASCADE;call_logs user_id/api_key_id SET NULL(行保留 = 用量零丢失)。
/// 防护矩阵:自我 400 `cannot_delete_self`;初始管理员 400
/// `cannot_modify_initial_admin`(任何操作者含其自身)。
async fn delete_user(
    State(app): State<PlatformState>,
    admin: AdminContext,
    Path(id): Path<String>,
) -> Result<Json<Value>, GatewayError> {
    // ORBIT_V1 D6:初始管理员守卫优先(含其自身),自我守卫并存
    guard_not_initial_admin(&app.pool, &id).await?;
    if id == admin.0.user_id {
        return Err(guarded_error(
            "cannot_delete_self",
            "cannot delete the current admin",
        ));
    }
    // UNHEXTRIUM W6（令⑤）：有余额用户禁止物理删除 —— wallets/流水随 FK CASCADE
    // 一起消失会让 I-CONS 永久负漂移（总量守恒无法由逐户恒等式发现）。先清算再删。
    let wallet_balance = hermes_router_commerce::wallet::balance(&app.pool, &id)
        .await
        .map_err(GatewayError::from)?;
    if wallet_balance > 0 {
        return Err(GatewayError::new(
            axum::http::StatusCode::UNPROCESSABLE_ENTITY,
            crate::error::ApiError::new(
                "user wallet balance must be settled before deletion",
                crate::error::ERROR_TYPE_INVALID_REQUEST,
            )
            .with_code("user_wallet_not_empty"),
        ));
    }
    // UNPENTENNIUM D6(令⑤):删户同事务回填 rollup 用户维墓碑(CU-12 崩溃窗纪律)
    let mut tx = app.pool.begin_with("BEGIN IMMEDIATE").await?;
    // 业主令（2026-12-11 第二批）：凭证仅对提供商实例负责，用户删除不再被
    // submitter FK 阻塞。删户前退役其 private 凭证（public 保留，归属行 SET NULL）。
    let now = hermes_core_primitives::time::now_epoch();
    sqlx::query(
        "UPDATE channel_credentials SET is_active = 0 \
         WHERE id IN (SELECT channel_credential_id FROM provider_credentials \
                      WHERE submitter_user_id = ? AND visibility = 'private')",
    )
    .bind(&id)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE provider_credential_health \
         SET state = 'retired', reason = 'submitter_deleted', cooldown_until = NULL, \
             failure_streak = 0, open_count = 0, updated_at = ? \
         WHERE credential_id IN (SELECT channel_credential_id FROM provider_credentials \
                                 WHERE submitter_user_id = ? AND visibility = 'private')",
    )
    .bind(now)
    .bind(&id)
    .execute(&mut *tx)
    .await?;
    let deleted = users::delete_user_tx(&mut tx, &id).await?;
    // 墓碑回填经端口(实现 = 网关 usage-sqlite;ND-04 platform 禁 usage 反向边)
    app.rollup_tombstone.unbind_user_tx(&mut tx, &id).await?;
    tx.commit().await?;
    hermes_core_primitives::auth_epoch::bump();
    if !deleted {
        return Err(GatewayError::admin_not_found());
    }
    tracing::info!(user_id = %id, "admin hard-deleted user (cascades per FK semantics)");
    Ok(Json(json!({ "ok": true })))
}

#[derive(Debug, Deserialize)]
struct UpdateUserProfileRequest {
    #[serde(default)]
    username: Option<String>,
    /// ATLAS_V1 D4 双 Option 语义:缺省 = 不动 / 显式 null = 解绑 / 值 = 改绑
    #[serde(default, deserialize_with = "deserialize_double_option")]
    email: Option<Option<String>>,
    #[serde(default)]
    email_verified: Option<bool>,
    /// COBALT_V1 D14(V355):测试人员标记(缺省 = 保留 / 值 = 覆盖)
    #[serde(default)]
    is_tester: Option<bool>,
}

/// serde 双层 Option(泛型;MERIDIAN_V1 D7 计划限额复用):字段缺省 → None;
/// 显式 null → Some(None);值 → Some(Some(v))。
fn deserialize_double_option<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::Deserialize<'de>,
{
    Ok(Some(Option::<T>::deserialize(deserializer)?))
}

#[derive(Debug, Deserialize)]
struct AdminCreateUserRequest {
    username: String,
    /// 必填(管理员创建不走自助注册,无验证码链路,密码即时生效)
    password: String,
    /// ATLAS_V1 D7:可选;email_enabled 关闭时忽略(与注册 D4 同规则)
    #[serde(default)]
    email: Option<String>,
    /// 仅当邮箱落库时生效;缺省 true(管理员背书)
    #[serde(default)]
    email_verified: Option<bool>,
    /// 15D D09:测试人员标记与管理员身份正交;创建态即可复合身份
    ///
    /// **YTTERBIUM_V1 D2(业主令②):无 `is_admin` 字段** —— 请求体携带该键按
    /// serde 缺省忽略(向后兼容一版);管理员身份只由「首个注册用户」产生。
    #[serde(default)]
    is_tester: Option<bool>,
}

/// POST /admin/users:管理员手动创建用户(ATLAS_V1 D7)。
/// password 必填(注册同强度);email 可选受 email_enabled 同规则;
/// **YTTERBIUM_V1 D2(业主令②):建户恒普通用户** —— 管理员角色不可在此产生,
/// 唯一入口 = 首个注册用户(账号域独占判定);
/// 保留用户名豁免(管理员面与 update_user 口径一致);
/// 冲突 409 与注册同码(username_taken/email_taken);201 回传 {user} 快照。
async fn create_user(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Json(body): Json<AdminCreateUserRequest>,
) -> Result<Response, GatewayError> {
    use crate::error::{ApiError, ERROR_TYPE_INVALID_REQUEST};
    let username = body.username.trim();
    // GRANITE_V1 D12:策略化校验(与注册同源;消除内联密码规则副本,R14)
    let username_policy = hermes_router_account::settings::username_policy(&app.pool).await?;
    if let Err(reason) = username_policy.validate(username) {
        return Err(GatewayError::bad_request(reason).with_code("invalid_username"));
    }
    let password_policy = hermes_router_account::settings::password_policy(&app.pool).await?;
    if let Err(reason) = password_policy.validate(&body.password) {
        return Err(GatewayError::bad_request(reason).with_code("invalid_password"));
    }
    // 邮箱:email_enabled=false → 整体忽略(D4 同规则);提供即校验 + 查重
    let email: Option<String> = match body
        .email
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) if crate::db::settings::email_enabled(&app.pool).await? => {
            let normalized = raw.to_lowercase();
            // MERIDIAN_V1 D8:邮箱准入统一门(语法/域名策略/一次性域名/别名)
            if let Err(v) =
                hermes_router_account::email_policy::ensure_email_allowed(&app.pool, &normalized)
                    .await
            {
                return Err(GatewayError::bad_request(v.message()).with_code(v.code()));
            }
            if hermes_router_account::store::find_by_email(&app.pool, &normalized)
                .await?
                .is_some()
            {
                return Err(GatewayError::new(
                    axum::http::StatusCode::CONFLICT,
                    ApiError::new("email already taken", ERROR_TYPE_INVALID_REQUEST)
                        .with_code("email_taken"),
                ));
            }
            Some(normalized)
        }
        Some(_) => None,
        None => None,
    };
    if hermes_router_account::store::find_by_username(&app.pool, username)
        .await?
        .is_some()
    {
        return Err(GatewayError::new(
            axum::http::StatusCode::CONFLICT,
            ApiError::new("username already taken", ERROR_TYPE_INVALID_REQUEST)
                .with_code("username_taken"),
        ));
    }
    let hash = hermes_router_account::password::hash_password(&body.password)
        .map_err(|_| GatewayError::server())?;
    let id = hermes_router_account::store::new_user_id();
    // **YTTERBIUM_V1 D2(业主令②):管理员建户恒为普通用户** —— 旧 ORBIT_V1 D4
    // 只锁 `is_initial_admin=false`,admin 仍可用 `is_admin:true` 造出第二个
    // 管理员;现由 account::store::register 独占零用户判定,本路径不再携带任何旗标
    // (`is_admin` 字段已从请求体删除)。
    let user =
        hermes_router_account::store::register(&app.pool, &id, username, email.as_deref(), &hash)
            .await?;
    // 15D D09:创建态支持复合身份(管理员 + 测试人员),与 update_user 同口径
    if let Some(t) = body.is_tester {
        users::set_tester(&app.pool, &user.id, t).await?;
    }
    // email_verified 仅当邮箱落库时生效;缺省 true(管理员背书,免验证码流程)
    if email.is_some() && !body.email_verified.unwrap_or(true) {
        hermes_router_account::store::update_profile(&app.pool, &user.id, None, None, Some(false))
            .await?;
    }
    let user = hermes_router_account::store::find_by_id(&app.pool, &user.id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    tracing::info!(user_id = %user.id, "admin created user");
    Ok((
        axum::http::StatusCode::CREATED,
        Json(json!({ "user": user.public() })),
    )
        .into_response())
}

/// PUT /admin/users/{id}:资料编辑(RECTIFY_V3 D1/G-V1c)——username/email/email_verified
/// 任选更新;email 显式 null 解绑(ATLAS_V1 D4)。UNIQUE 冲突 → 409
/// `username_conflict`/`email_conflict`;email 校验复用注册规则。
async fn update_user(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Path(id): Path<String>,
    Json(body): Json<UpdateUserProfileRequest>,
) -> Result<Json<Value>, GatewayError> {
    if body.username.is_none()
        && body.email.is_none()
        && body.email_verified.is_none()
        && body.is_tester.is_none()
    {
        return Err(GatewayError::bad_request(
            "username, email, email_verified or is_tester must be provided",
        ));
    }
    // ORBIT_V1 D6:初始管理员的受保护资料字段对管理端免疫(自助面 /auth/* 不受限)。
    // 15D D09:测试标记是可逆身份位,不属于受保护资料字段 ⇒ 初始管理员也可被设测试人员。
    let target = users::find_by_id(&app.pool, &id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    let protected_fields =
        body.username.is_some() || body.email.is_some() || body.email_verified.is_some();
    if target.is_initial_admin != 0 && protected_fields {
        return Err(guarded_error(
            "cannot_modify_initial_admin",
            "the initial admin account is immutable except for reversible capability flags",
        ));
    }
    // COBALT_V1 D14(V355):测试人员标记(缺省 = 保留;显式值 = 覆盖)
    if let Some(t) = body.is_tester {
        users::set_tester(&app.pool, &id, t).await?;
    }
    // ATLAS_V1 D4:显式 null = 解绑(其余字段照常更新)
    if matches!(body.email, Some(None)) {
        users::unbind_email(&app.pool, &id).await?;
    }
    // MERIDIAN_V1 D8:小写归一上移到 handler(原依赖仓储 bind 兜底);
    // 邮箱提供时过准入统一门(语法/域名策略/一次性域名/别名)
    let email_set: Option<Option<String>> = match body.email.as_ref() {
        Some(Some(v)) => Some(Some(v.trim().to_lowercase())),
        Some(None) | None => None,
    };
    if let Some(Some(email)) = &email_set {
        if let Err(v) =
            hermes_router_account::email_policy::ensure_email_allowed(&app.pool, email).await
        {
            return Err(GatewayError::bad_request(v.message()).with_code(v.code()));
        }
    }
    if let Some(username) = &body.username {
        let username = username.trim();
        // GRANITE_V1 D12:策略化校验(管理员改户面)
        let username_policy = hermes_router_account::settings::username_policy(&app.pool).await?;
        if let Err(reason) = username_policy.validate(username) {
            return Err(GatewayError::bad_request(reason).with_code("invalid_username"));
        }
    }
    users::update_profile(
        &app.pool,
        &id,
        body.username.as_deref().map(str::trim),
        email_set.flatten().as_deref(),
        body.email_verified,
    )
    .await
    .map_err(|e| {
        if db::is_unique_violation(&e) {
            // 冲突列区分:email COLLATE NOCASE 唯一 / username 唯一;按载荷推断归因
            let code = if body.email.is_some() && body.username.is_none() {
                "email_conflict"
            } else {
                "username_conflict"
            };
            GatewayError::new(
                axum::http::StatusCode::CONFLICT,
                crate::error::ApiError::new(
                    "target username or email already exists",
                    crate::error::ERROR_TYPE_INVALID_REQUEST,
                )
                .with_code(code),
            )
        } else {
            GatewayError::from(e)
        }
    })?;
    let user = users::find_by_id(&app.pool, &id)
        .await?
        .ok_or_else(GatewayError::admin_not_found)?;
    tracing::info!(user_id = %id, "admin updated user profile");
    Ok(Json(json!({ "user": user.public() })))
}
