//! 提取器族(APOGEE_V1 D4):AuthContext / GatewayAuth / AdminContext /
//! (VANTAGE D10 起目录档位提取器已退役)—— 全经 [`crate::core::resolve`] 单管线,state 抽象 =
//! [`HttpAuth`](网关 `AppState` 与 iam `IamState` 经 `FromRef` 投影)。

use std::sync::Arc;

use axum::extract::{FromRef, FromRequestParts};
use axum::http::request::Parts;

use hermes_router_identity_types::store::UserRow;

use crate::core::resolve;
use crate::error::ResolveError;
use crate::state::HttpAuth;

/// 请求内已解析用户行(HARDEN_V1 T2.3):resolve 成功后写入请求扩展,
/// AdminContext 提取器复用,单请求只查一次 users 表。
#[derive(Debug, Clone)]
pub struct ResolvedUser(pub Arc<UserRow>);

/// 请求级鉴权上下文(BP §7.3):**仅接受 JWT** —— /auth/me、/v1/keys 管理
/// 与 /admin/*(经 AdminContext)使用,密钥不得自举创建/撤销(FULL_V1 D10)。
#[derive(Debug, Clone)]
pub struct AuthContext {
    pub user_id: String,
}

/// 可选鉴权上下文(OPAL_V1 D7 公网开放面):**无凭证 → `None`(匿名放行)**;
/// 有凭证但校验失败 → 原 401 失败透传(fail-closed:坏凭证不得匿名降级 ——
/// 糊一个坏 token 不等于匿名)。鉴权语义与 [`AuthContext`] 逐字相同,
/// 仅「缺凭证」一档转匿名;总闸(`rankings_public` 等)由 handler 判定,
/// 提取器不做业务分支。
#[derive(Debug, Clone)]
pub struct OptionalAuth(pub Option<AuthContext>);

impl<S> FromRequestParts<S> for OptionalAuth
where
    HttpAuth: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = ResolveError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let app = HttpAuth::from_ref(state);
        if crate::core::bearer_from_parts(parts).is_none() {
            return Ok(Self(None));
        }
        let (user_id, _, _user) = resolve(&app, parts, false).await?;
        Ok(Self(Some(AuthContext { user_id })))
    }
}

/// 网关调用上下文(FULL_V1 D10):接受 JWT access ∨ `Bearer {prefix}-…`
/// API 密钥;`api_key_id` 归因(PORTAL_V2 账单列);`user` 携带已解析用户行
/// (GRANITE D2:限流限额解析零二次查库)。
pub struct GatewayAuth {
    pub user_id: String,
    pub api_key_id: Option<i64>,
    pub user: Arc<UserRow>,
}

/// 可选网关上下文(STRONTIUM_V1 D6 / V366,模型列表免鉴权开关的匿名腿):
/// 鉴权语义与 [`GatewayAuth`] 逐字相同(JWT ∨ sk- 密钥皆可),仅「缺凭证」
/// 一档转 `None`;有凭证但校验失败 → 原 401 透传 fail-closed(糊坏密钥 ≠
/// 匿名,与 [`OptionalAuth`] 同纪律)。总闸(`models_public`)由 handler
/// 判定,提取器不做业务分支。
#[derive(Debug, Clone)]
pub struct OptionalGatewayAuth(pub Option<GatewayAuthUser>);

/// [`GatewayAuth`] 的可克隆投影(handler 只消费 user_id;`Arc<UserRow>` 与
/// `api_key_id` 属原提取器,匿名腿恒空 —— 零字段冗余)。
#[derive(Debug, Clone)]
pub struct GatewayAuthUser {
    pub user_id: String,
    pub api_key_id: Option<i64>,
}

impl<S> FromRequestParts<S> for OptionalGatewayAuth
where
    HttpAuth: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = ResolveError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let app = HttpAuth::from_ref(state);
        if crate::core::bearer_from_parts(parts).is_none() {
            return Ok(Self(None));
        }
        let (user_id, api_key_id, _user) = resolve(&app, parts, true).await?;
        Ok(Self(Some(GatewayAuthUser {
            user_id,
            api_key_id,
        })))
    }
}

impl From<GatewayAuth> for GatewayAuthUser {
    fn from(gw: GatewayAuth) -> Self {
        Self {
            user_id: gw.user_id,
            api_key_id: gw.api_key_id,
        }
    }
}

/// 管理端上下文(BP §7.3:管理端点额外检查 is_admin;用户行复用 resolve
/// 结果,HARDEN T2.3)。
pub struct AdminContext(pub AuthContext);

impl<S> FromRequestParts<S> for AuthContext
where
    HttpAuth: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = ResolveError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let app = HttpAuth::from_ref(state);
        let (user_id, _, _user) = resolve(&app, parts, false).await?;
        Ok(AuthContext { user_id })
    }
}

impl<S> FromRequestParts<S> for GatewayAuth
where
    HttpAuth: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = ResolveError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let app = HttpAuth::from_ref(state);
        let (user_id, api_key_id, user) = resolve(&app, parts, true).await?;
        Ok(GatewayAuth {
            user_id,
            api_key_id,
            user,
        })
    }
}

/// 财务治理上下文（PLUTONIUM_V1 D9）：在 `AdminContext` 之上要求财务角色。
///
/// 允许角色 = `none`（存量管理员兼容位）/ `super_admin` / `finance_admin` /
/// `finance_operator`；`operations` / `support` / `auditor` 不可调账/审批提现。
#[derive(Debug, Clone)]
pub struct FinanceContext(pub AuthContext);

impl<S> FromRequestParts<S> for FinanceContext
where
    HttpAuth: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = ResolveError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let app = HttpAuth::from_ref(state);
        let (user_id, _, _) = resolve(&app, parts, false).await?;
        let user = parts
            .extensions
            .get::<ResolvedUser>()
            .expect("ResolvedUser inserted by resolve")
            .0
            .clone();
        if user.is_admin == 0 {
            return Err(crate::error::AuthError::new(
                axum::http::StatusCode::FORBIDDEN,
                crate::AuthFailure::Disabled,
                "admin privileges required",
                None,
            )
            .into());
        }
        let role = user.admin_role.as_str();
        let allowed = role.is_empty()
            || role == "none"
            || role == "super_admin"
            || role == "finance_admin"
            || role == "finance_operator";
        if !allowed {
            return Err(crate::error::AuthError::new(
                axum::http::StatusCode::FORBIDDEN,
                crate::AuthFailure::Disabled,
                "finance role required",
                Some("finance_role_required".to_string()),
            )
            .into());
        }
        Ok(FinanceContext(AuthContext { user_id }))
    }
}

impl<S> FromRequestParts<S> for AdminContext
where
    HttpAuth: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = ResolveError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let app = HttpAuth::from_ref(state);
        let (user_id, _, _user) = resolve(&app, parts, false).await?;
        // resolve 已把用户行写入请求扩展(提取器运行在 handler 之前,
        // 扩展必然存在)。
        let user = parts
            .extensions
            .get::<ResolvedUser>()
            .expect("ResolvedUser inserted by resolve")
            .0
            .clone();
        // UNQUADBIUM_V1 令④:权限闭合 —— is_admin 之外还须持有**在册管理角色**
        // (super_admin/finance_admin/finance_operator;'none' 遗留缺省不再放行:
        // 首管理员晋升即 super_admin,存量由 1019 backfill 覆盖;角色缺失 =
        // 配置事故,fail-closed)。
        if user.is_admin == 0
            || !matches!(
                user.admin_role.as_str(),
                "super_admin" | "finance_admin" | "finance_operator"
            )
        {
            // 403 缺省 code = None(与历史 ApiError 无 with_code 形态一致);
            // kind 沿用 Disabled(iam 不消费 AdminContext,网关映射点保持)。
            return Err(crate::error::AuthError::new(
                axum::http::StatusCode::FORBIDDEN,
                crate::AuthFailure::Disabled,
                "admin privileges required",
                None,
            )
            .into());
        }
        Ok(AdminContext(AuthContext { user_id }))
    }
}
