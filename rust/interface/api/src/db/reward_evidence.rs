//! 营销任务/门槛证据组合(宿主组合面;WO-165 令⑤⑥⑨)。
//!
//! 营销是**通用基础设施**:证据查询按领域所有权分派——
//! * 绑定平台 → `hermes-router-oauth::providers_for_user` / `provider_enabled`;
//! * 邀请人数 → `hermes-router-invite::count_invitees_with_all`;
//! * 客户端 / Token / 活跃度 → `hermes-router-usage-sqlite` 调用轨查询;
//! * 已校验凭证 → `db::provider_credentials::verified_instance_pairs_of`(按 uid);
//! * 邮箱/账号年龄 → `hermes-router-account::store::find_by_id`;
//! * GitHub Star → `repo_stats`(仅领取模式,视图模式 Unknown)。
//!
//! 驱动只吃 [`FactSource`]/[`CatalogSource`],零连接池/HTTP 依赖。

use std::collections::{HashMap, HashSet};

use async_trait::async_trait;
use serde_json::Value;
use sqlx::SqlitePool;

use hermes_router_marketing_drivers::{facts, CatalogSource, DriverError, FactSource, FactValue};

/// 用户级一次性事实快照(页面/领取共用;动态窗口/模型按需查询)。
#[derive(Debug, Default)]
pub struct RewardFacts {
    pub bindings: HashSet<String>,
    pub clients: HashSet<String>,
    /// (实例专业 ID, 凭证可见性)
    pub verified: Vec<(String, String)>,
    pub has_email: bool,
    pub email_verified: bool,
    pub account_age_days: i64,
    pub invite_total: i64,
    pub total_tokens: i64,
    /// 当前用户是被邀请注册(邀请关系存在)。
    pub invited: bool,
}

/// 单域降级辅助(MIGRATION_LEDGER_V1 附带,2026-12-14 营销 500 根因):
/// 证据子查询按域隔离——任一域失败记 ERROR 后回落中性值,整页不再 500;
/// 用户本体行(find_by_id)仍走 `?`(账号不存在≠存储故障,但该行查询
/// 失败意味着身份面故障,500 可接受)。
macro_rules! fact_or {
    ($expr:expr, $fallback:expr, $label:literal) => {
        match $expr.await {
            Ok(v) => v,
            Err(e) => {
                tracing::error!(error = %e, fact = $label, "reward fact query failed; degraded");
                $fallback
            }
        }
    };
}

pub async fn load_facts(
    pool: &SqlitePool,
    user_id: &str,
    now: i64,
) -> Result<RewardFacts, sqlx::Error> {
    let bindings = fact_or!(
        hermes_router_oauth::providers_for_user(pool, user_id),
        Vec::new(),
        "oauth_bindings"
    );
    let clients = fact_or!(
        hermes_router_usage_sqlite::clients_called_of_user(pool, user_id),
        Vec::new(),
        "clients_called"
    );
    let verified = fact_or!(
        crate::db::provider_credentials::verified_instance_pairs_of(pool, user_id),
        Vec::new(),
        "verified_credentials"
    );
    let total_tokens = fact_or!(
        hermes_router_usage_sqlite::total_tokens(pool, user_id),
        0,
        "total_tokens"
    );
    let invite_total = fact_or!(
        hermes_router_invite::count_invitees_with_all(pool, user_id, &[]),
        0,
        "invite_count"
    );
    let invited_rel = fact_or!(
        hermes_router_invite::relation_for_invitee(pool, user_id),
        None,
        "invite_relation"
    );
    let invited = invited_rel.is_some();
    let user = hermes_router_account::store::find_by_id(pool, user_id).await?;
    let (has_email, email_verified, account_age_days) = match user {
        Some(u) => {
            let age = (now - u.created_at.0).max(0) / 86_400;
            (u.email.is_some(), u.email_verified != 0, age)
        }
        None => (false, false, 0),
    };
    Ok(RewardFacts {
        bindings: bindings.into_iter().collect(),
        clients: clients.into_iter().collect(),
        verified,
        has_email,
        email_verified,
        account_age_days,
        invite_total,
        total_tokens,
        invited,
    })
}

fn arg_str<'a>(args: &'a Value, key: &str) -> Result<&'a str, DriverError> {
    args.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| DriverError::new("invalid_reward_config", 422, format!("missing {key}")))
}

fn arg_opt_str<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str)
}

/// 集合参数(`providers`)或旧单值(`provider`)→ 去空去重的字符串列表。
fn arg_str_list(args: &Value, key: &str, legacy: &str) -> Vec<String> {
    let mut out: Vec<String> = args
        .get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    if let Some(single) = arg_opt_str(args, legacy)
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        out.push(single.to_string());
    }
    out.sort_unstable();
    out.dedup();
    out
}

fn arg_opt_i64(args: &Value, key: &str) -> Option<i64> {
    args.get(key).and_then(Value::as_i64)
}

fn arg_opt_u64(args: &Value, key: &str) -> Option<i64> {
    arg_opt_i64(args, key)
}

fn db_err(error: sqlx::Error) -> DriverError {
    tracing::error!(error = %error, "reward evidence query failed");
    DriverError::new("internal_error", 500, "reward evidence query failed")
}

/// 领取/视图模式的宿主事实面(构造时绑定用户)。
pub struct RewardFactSource<'a> {
    pub pool: &'a SqlitePool,
    pub http: &'a reqwest::Client,
    /// 身份域 OAuth 注册表(绑定令牌无感续期;不参与证据查询的普通事实)。
    pub oauth: &'a hermes_router_oauth::OAuthRegistry,
    pub user_id: &'a str,
    pub master_secret: &'a str,
    pub claim_mode: bool,
    pub facts: RewardFacts,
}

#[async_trait]
impl FactSource for RewardFactSource<'_> {
    async fn fact(&self, key: &str, args: &Value) -> Result<FactValue, DriverError> {
        match key {
            facts::PROVIDER_BOUND => {
                let provider = arg_str(args, "provider")?;
                Ok(FactValue::Flag(self.facts.bindings.contains(provider)))
            }
            facts::CLIENT_CALLED => {
                let client = arg_str(args, "client")?;
                Ok(FactValue::Flag(self.facts.clients.contains(client)))
            }
            facts::INVITEE_COUNT => {
                let providers = arg_str_list(args, "providers", "provider");
                if providers.is_empty() {
                    Ok(FactValue::Count(self.facts.invite_total))
                } else {
                    let n = hermes_router_invite::count_invitees_with_all(
                        self.pool,
                        self.user_id,
                        &providers,
                    )
                    .await
                    .map_err(db_err)?;
                    Ok(FactValue::Count(n))
                }
            }
            facts::VERIFIED_INSTANCE => {
                let uid = arg_str(args, "instance_uid")?;
                let visibility = arg_opt_str(args, "visibility");
                let hit = self.facts.verified.iter().any(|(instance, vis)| {
                    instance == uid && visibility.is_none_or(|want| vis == want)
                });
                Ok(FactValue::Flag(hit))
            }
            facts::TOKEN_USAGE => {
                let model_id = arg_opt_i64(args, "model_id");
                let since = arg_opt_u64(args, "window_days")
                    .map(|days| hermes_core_primitives::time::now_epoch() - days * 86_400);
                let n = hermes_router_usage_sqlite::tokens_of_user(
                    self.pool,
                    self.user_id,
                    model_id,
                    since,
                )
                .await
                .map_err(db_err)?;
                Ok(FactValue::Count(n))
            }
            facts::CALLS_IN_WINDOW => {
                let days = arg_opt_u64(args, "window_days").ok_or_else(|| {
                    DriverError::new("invalid_reward_config", 422, "missing window_days")
                })?;
                let since = hermes_core_primitives::time::now_epoch() - days * 86_400;
                let n =
                    hermes_router_usage_sqlite::calls_of_user_since(self.pool, self.user_id, since)
                        .await
                        .map_err(db_err)?;
                Ok(FactValue::Count(n))
            }
            facts::EMAIL_BOUND => {
                let verified = args
                    .get("verified")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                Ok(FactValue::Flag(if verified {
                    self.facts.email_verified
                } else {
                    self.facts.has_email
                }))
            }
            facts::ACCOUNT_AGE_DAYS => Ok(FactValue::Count(self.facts.account_age_days)),
            facts::INVITED => Ok(FactValue::Flag(self.facts.invited)),
            facts::GITHUB_STAR => {
                if !self.claim_mode {
                    return Ok(FactValue::Unknown);
                }
                let repo = arg_str(args, "repo")?;
                let provider = crate::repo_stats::BINDING_PROVIDER;
                let mut token = match hermes_router_oauth::binding_token::load(
                    self.pool,
                    self.user_id,
                    provider,
                    self.master_secret,
                )
                .await
                {
                    Ok(Some(token)) => token,
                    Ok(None) => {
                        return Err(DriverError::new(
                            "oauth_binding_reauth_required",
                            409,
                            "GitHub binding token missing; sign in with GitHub again to enable star checks",
                        ));
                    }
                    Err(hermes_router_oauth::binding_token::BindingTokenError::Crypto(e)) => {
                        // 密文不可解 = 主密钥不一致/备份不完整。**不删除** ——
                        // 删行会让唯一证据永久消失;先修密钥/恢复备份,或让用户重授权。
                        tracing::warn!(
                            error = %e,
                            user_id = self.user_id,
                            "binding token unreadable; keeping row and requiring GitHub re-auth"
                        );
                        return Err(DriverError::new(
                            "oauth_binding_reauth_required",
                            409,
                            "GitHub authorization is unreadable; sign in with GitHub again",
                        ));
                    }
                    Err(e) => {
                        return Err(DriverError::new(
                            "oauth_binding_reauth_required",
                            503,
                            format!("binding token unavailable: {e}"),
                        ));
                    }
                };
                // 过期前主动刷新(GitHub App token 8h;refresh token 无感续期)。
                let mut refreshed = false;
                if token.needs_refresh(hermes_core_primitives::time::now_epoch()) {
                    match self
                        .oauth
                        .refresh_binding_token(self.pool, self.user_id, provider)
                        .await
                    {
                        Ok(Some(access)) => {
                            token.access_token = access;
                            refreshed = true;
                        }
                        Ok(None) => {}
                        Err(e) => tracing::warn!(
                            error = %e,
                            user_id = self.user_id,
                            "binding token refresh failed; trying the current token"
                        ),
                    }
                }
                let mut result = crate::repo_stats::binding_account_starred(
                    self.http,
                    &token.access_token,
                    repo,
                )
                .await;
                // 401 时再给 refresh 一次机会(时钟偏差/提前量不足),仍失败则引导
                // 重授权 —— 绝不删除绑定行。
                if matches!(result, Err(crate::repo_stats::StarCheckError::InvalidToken))
                    && !refreshed
                {
                    match self
                        .oauth
                        .refresh_binding_token(self.pool, self.user_id, provider)
                        .await
                    {
                        Ok(Some(access)) => {
                            token.access_token = access;
                            result = crate::repo_stats::binding_account_starred(
                                self.http,
                                &token.access_token,
                                repo,
                            )
                            .await;
                        }
                        Ok(None) => {}
                        Err(e) => tracing::warn!(
                            error = %e,
                            user_id = self.user_id,
                            "binding token refresh after 401 failed"
                        ),
                    }
                }
                match result {
                    Ok(v) => Ok(FactValue::Flag(v)),
                    Err(crate::repo_stats::StarCheckError::InvalidToken) => {
                        tracing::warn!(
                            user_id = self.user_id,
                            "GitHub rejected the binding token (401); row kept, re-auth required"
                        );
                        Err(DriverError::new(
                            "oauth_binding_reauth_required",
                            409,
                            "GitHub authorization is invalid or revoked; sign in with GitHub again",
                        ))
                    }
                    Err(crate::repo_stats::StarCheckError::Unavailable) => Err(DriverError::new(
                        "reward_star_check_failed",
                        502,
                        "GitHub star check failed; retry later",
                    )),
                }
            }
            other => Err(DriverError::new(
                "invalid_reward_config",
                422,
                format!("unknown fact {other}"),
            )),
        }
    }
}

/// 管理面配置期实体存在性源(驱动自带引用校验)。
pub struct RewardCatalog<'a> {
    pub pool: &'a SqlitePool,
}

#[async_trait]
impl CatalogSource for RewardCatalog<'_> {
    async fn contains(&self, domain: &str, key: &str) -> Result<bool, DriverError> {
        match domain {
            "provider" => hermes_router_oauth::provider_enabled(self.pool, key)
                .await
                .map_err(db_err),
            "client" => hermes_router_platform::db::client_whitelist::exists_active(self.pool, key)
                .await
                .map_err(db_err),
            "instance" => crate::db::provider_instances::find_by_uid(self.pool, key)
                .await
                .map(|row| row.is_some())
                .map_err(db_err),
            "model" => {
                let id: i64 = key.parse().map_err(|_| {
                    DriverError::new("invalid_reward_config", 422, "model id must be numeric")
                })?;
                crate::db::virtual_models::find_by_id(self.pool, id)
                    .await
                    .map(|row| row.is_some())
                    .map_err(db_err)
            }
            other => Err(DriverError::new(
                "invalid_reward_config",
                422,
                format!("unknown catalog domain {other}"),
            )),
        }
    }
}

/// 模型 id → 展示名(发卡快照/前端渲染共用;单查 IN,空输入零查询)。
pub async fn model_names(
    pool: &SqlitePool,
    model_ids: &[i64],
) -> Result<HashMap<i64, String>, sqlx::Error> {
    if model_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let mut sql = String::from("SELECT id, name FROM virtual_models WHERE id IN (");
    for i in 0..model_ids.len() {
        if i > 0 {
            sql.push(',');
        }
        sql.push('?');
    }
    sql.push(')');
    let mut q = sqlx::query(&sql);
    for id in model_ids {
        q = q.bind(id);
    }
    let rows = q.fetch_all(pool).await?;
    use sqlx::Row;
    let mut out = HashMap::new();
    for r in rows {
        out.insert(r.get::<i64, _>("id"), r.get::<String, _>("name"));
    }
    Ok(out)
}

/// 实例专业 ID → 展示名(条件标签;单查 IN)。
pub async fn instance_labels(
    pool: &SqlitePool,
    instance_uids: &[String],
) -> Result<HashMap<String, String>, sqlx::Error> {
    if instance_uids.is_empty() {
        return Ok(HashMap::new());
    }
    let mut sql = String::from(
        "SELECT instance_uid, display_name FROM provider_instances WHERE instance_uid IN (",
    );
    for i in 0..instance_uids.len() {
        if i > 0 {
            sql.push(',');
        }
        sql.push('?');
    }
    sql.push(')');
    let mut q = sqlx::query(&sql);
    for uid in instance_uids {
        q = q.bind(uid);
    }
    let rows = q.fetch_all(pool).await?;
    use sqlx::Row;
    let mut out = HashMap::new();
    for r in rows {
        out.insert(
            r.get::<String, _>("instance_uid"),
            r.get::<String, _>("display_name"),
        );
    }
    Ok(out)
}

/// 额度卡可选模型(全量启用;配置面有界)。
pub async fn model_options(pool: &SqlitePool) -> Result<Vec<(i64, String, String)>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT id, name, model_tier FROM virtual_models WHERE is_active = 1 ORDER BY name",
    )
    .fetch_all(pool)
    .await?;
    use sqlx::Row;
    Ok(rows
        .iter()
        .map(|r| {
            (
                r.get::<i64, _>("id"),
                r.get::<String, _>("name"),
                r.get::<String, _>("model_tier"),
            )
        })
        .collect())
}
