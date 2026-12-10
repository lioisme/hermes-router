//! 网关侧鉴权语义(RECTIFY_V3 D7;PORTAL_V3 D10;APOGEE_V1 D4 收口)。
//!
//! 提取器族与 resolve 管线的实现已物理移交 `hermes-router-http-auth`
//! (不变量 V6:鉴权单实现;本模块仅 re-export 维持既有 import 路径),
//! 此处保留**网关业务语义**:
//! * 推理限额**不在本模块**:LUTETIUM_V2 D2/D4 起,权益解析 + 四轴准入 +
//!   档位判定 + 钱包预授权收敛到 `router::invoker::resolve_billing` 单点
//!   (旧 `enforce_inference_rate_limit` 随之退役 —— 端点面各写一份限流是
//!   审计 LU-11/LU-14 的病灶);
//! * [`me`] —— /auth/me(订阅/钱包业务组合,留在网关;含本人超限开关回显);
//! * [`me_auth_events`] —— /auth/me/auth-events(本人安全事件时间线,RHODIUM D9);
//! * [`ensure_bootstrap_admin`] —— 管理员来源策略日志(YTTERBIUM_V1 D2:仅首注册用户)
//! * 校验原语(valid_username/valid_email)转发 `hermes-router-account::validation`。

use axum::extract::{Query, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::config::Config;
use crate::db::{self, users};
use crate::PlatformState;
use hermes_router_platform::error::GatewayError;

pub use hermes_router_account::validation::{valid_email, valid_password, valid_username};
// APOGEE_V1 D4:提取器族单实现 re-export(旧 `crate::auth::GatewayAuth` 等
// import 路径零改动)。
pub use hermes_router_http_auth::{
    AdminContext, AuthContext, GatewayAuth, GatewayAuthUser, OptionalAuth, OptionalGatewayAuth,
    ResolvedUser,
};

// LUTETIUM_V2 D2(D4 单点化):P-8 配额窗端口适配器(`SqliteQuotaSpendView`)
// 随端点级准入退役 —— 准入迁入 `ModelInvoker::resolve_billing`,窗口消费由
// 组合根直接吃 `usage::spec::cost_in_window`(档位 + 计划模型集双重过滤)。

/// GET /auth/me:当前用户 + 有效订阅套餐(BP §10.2 仪表盘"套餐信息"派生端点)。
/// 订阅/套餐为业务语义,故保留在网关 crate(RECTIFY_V3 D7)。
/// PLATINUM_V1 D7 改判注记:`/auth/me` 族(含 `/auth/me/auth-events`)= 网关
/// **跨域聚合登记豁免点**(身份 + 经济快照组合;auth-events 分页钳制读
/// `page_size_max` 业务属主键,迁 iam 将迫身份链感知业务 settings)——
/// PL-10 断言锚。
pub async fn me(
    State(app): State<PlatformState>,
    auth: AuthContext,
) -> Result<Json<Value>, GatewayError> {
    let user = users::find_by_id(&app.pool, &auth.user_id)
        .await?
        .ok_or_else(|| {
            GatewayError::unauthorized(hermes_router_platform::error::err_invalid_api_key("user"))
        })?;
    // AURUM_V1 D3:/auth/me 携带钱包余额(USD 十进制;惰性行缺省 0)
    let balance = crate::db::wallet::balance(&app.pool, &user.id).await?;
    // RHODIUM_V1 D9(业主要求⑨):注册 IP 本人可见 —— 与 GET /admin/users/{id}
    // 同键名同事实源(单一来源 = register 事件行),使资料页指标集与身份无关。
    let register_ip = users::register_ip(&app.pool, &user.id).await?;
    Ok(Json(json!({
        "user": user.public(),
        // APEX_V1 D2(拍板 P9):本人视图 token_version 真实值 —— 用户信息页去 -1 哨兵;
        // 本人数据非敏感面,与 GET /admin/users/{id} 键名同源
        "token_version": user.token_version,
        "register_ip": register_ip,
        "balance": crate::db::money::micros_to_usd(balance),
        // AURUM_V1 D8:密码设置位(空串哨兵 = 无密码 OAuth-only 账号;
        // 前端据此切换「设置密码」形态与解绑守卫提示)
        "password_set": !user.password_hash.is_empty(),
    })))
}

/// GET /auth/me/auth-events:本人登录与安全事件时间线(RHODIUM D9,业主要求⑨)。
/// 与 `GET /admin/users/{id}/auth-events` 同投影同形状(GRANITE D11 仓储单源);
/// 差异只在主体:`user_id` 恒取会话身份,路径不接受他人 id ⇒ 无越权面。
#[derive(Debug, Deserialize)]
pub struct MeEventsQuery {
    pub page: Option<i64>,
    pub page_size: Option<i64>,
}

pub async fn me_auth_events(
    State(app): State<PlatformState>,
    auth: AuthContext,
    Query(q): Query<MeEventsQuery>,
) -> Result<Json<Value>, GatewayError> {
    let max = db::settings::page_size_max(&app.pool).await?;
    let page_size = q.page_size.unwrap_or(20).clamp(1, max);
    let page = hermes_core_data::clamp_page_depth(q.page.unwrap_or(1));
    let offset = (page - 1) * page_size;
    let (rows, total) =
        users::list_auth_events(&app.pool, &auth.user_id, page_size, offset).await?;
    Ok(Json(json!({
        "events": rows,
        "total": total,
        "page": page,
        "page_size": page_size,
    })))
}

/// 启动引导:启动时下发一条 info 级日志,说明管理员来源策略。
///
/// **YTTERBIUM_V1 D2(业主令②):旧 `ADMIN_EMAIL`/`ADMIN_PASSWORD` 空库种子路径
/// 已整条退役** —— 「管理员 = 首个注册用户」是唯一来源,部署方配置两个环境变量
/// 即可生成管理员的能力被删除(此前 `.env.example` / `k8s/hermes-router.yaml` 均提供
/// 该通道)。本函数只留日志口径,零写库。
pub async fn ensure_bootstrap_admin(
    _pool: &sqlx::SqlitePool,
    _config: &Config,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    tracing::info!(
        "admin source policy: the first registered user becomes the admin (YTTERBIUM_V1 D2)"
    );
    Ok(())
}
