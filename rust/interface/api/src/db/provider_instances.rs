//! provider_instances 仓储(RADON_V1 D3;第八十五次业主令②)。
//!
//! 平台实例 = 唯一聚合根;执行腿(`channels`)由本模块在**同一事务**内创建/镜像:
//!   * `channels.owner_user_id` 列已物理退役(迁移 113);
//!   * 每实例恰一条活跃 `channel_endpoints`(Base URL 真源);
//!   * `channels.protocols/is_active` 为唯一运行事实,实例读面经 JOIN 获取;`base_url` 列已随
//!     CALIFORNIUM D7 退役(读面 = 首个启用接入点行派生,单源 = channel_endpoints)。
//!
//! 本模块零凭证密文、零用户所有权;凭证侧表见 `db::provider_credentials`。

use hermes_core_data::TimeStamp;
use serde::Serialize;
use sqlx::{FromRow, QueryBuilder};

use crate::db::physical_models::new_model_uid;

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct ProviderInstanceRow {
    pub id: i64,
    /// DUBNIUM_V1 D4:专业 ID(`pi_<uuidv7>`;对外 DTO `id` 语义位载体)。
    pub instance_uid: String,
    pub slug: String,
    pub display_name: String,
    pub driver_name: String,
    pub channel_id: i64,
    pub protocols: String,
    pub config: String,
    pub is_active: i64,
    /// 是否允许普通用户发现和使用，运行启停独立。
    pub is_public: i64,
    /// WO-156 D8:1 = 校验上游 TLS 证书(缺省 1)
    pub tls_verify: i64,
    /// WO-156 D9:UA 策略(四值闭集)
    pub user_agent_strategy: String,
    /// WO-156 D9:custom 策略的 UA 值(channels.user_agent)
    pub user_agent: String,
    pub created_at: TimeStamp,
    pub updated_at: TimeStamp,
    /// OGANESSON_V1 T4.1:出网代理密文(AAD 绑定实例行 id;NULL = 无代理)
    #[sqlx(default)]
    pub proxy_url_cipher: Option<Vec<u8>>,
    /// 脱敏回显(scheme://host:port;不含凭据/路径/查询)
    #[sqlx(default)]
    pub proxy_url_hint: String,
    /// OGANESSON_V1 T3.5:渠道凭证调度策略(`rotate` | `ordered` | `weighted`)
    #[sqlx(default)]
    pub credential_policy: String,
}

impl ProviderInstanceRow {
    pub fn is_active(&self) -> bool {
        self.is_active != 0
    }

    /// WO-156 D8:证书校验位(缺省开)。
    pub fn tls_verify(&self) -> bool {
        self.tls_verify != 0
    }

    pub fn is_public(&self) -> bool {
        self.is_public != 0
    }

    pub fn protocols_set(&self) -> Vec<String> {
        serde_json::from_str::<Vec<String>>(&self.protocols).unwrap_or_default()
    }

    pub fn config_json(&self) -> serde_json::Value {
        serde_json::from_str(&self.config).unwrap_or_else(|_| serde_json::json!({}))
    }
}

#[derive(Debug, Clone)]
pub struct ProviderInstanceInsert<'a> {
    pub slug: &'a str,
    pub display_name: &'a str,
    pub driver_name: &'a str,
    pub protocols: &'a str,
    pub config: &'a str,
    pub is_active: bool,
    /// 对外开放开关(创建缺省 = true)。
    pub is_public: bool,
    /// ACTINIUM_V1 D3:接入点集合(序 = 优先级序;空集 = 只落 `base_url` 兜底行)
    pub endpoints: &'a [EndpointSeed],
    /// WO-156 D8:上游 TLS 证书校验(缺省 true)
    pub tls_verify: bool,
    /// WO-156 D9:UA 策略(四值闭集)
    pub user_agent_strategy: &'a str,
    /// WO-156 D9:custom 策略值(其余策略为空串)
    pub user_agent: &'a str,
    pub credential_policy: Option<&'a str>,
}

/// 显式列面(CURIUM D8 / CU-20):`SELECT *` 退役 —— 新列必须显式入列。
const PROVIDER_INSTANCE_COLS: &str = "pi.id, pi.instance_uid, pi.slug, pi.display_name, pi.driver_name, pi.channel_id, c.protocols, pi.config, c.is_active, pi.created_at, pi.updated_at, pi.is_public, pi.tls_verify, c.user_agent_strategy, c.user_agent, pi.proxy_url_cipher, pi.proxy_url_hint, c.credential_policy";
const PROVIDER_INSTANCE_FROM: &str =
    "FROM provider_instances pi JOIN channels c ON c.id = pi.channel_id";

/// DUBNIUM_V1 D4(令④):实例专业 ID 派生(应用层单源;迁移背填为随机 UUID 形态,
/// 今后新行恒走本函数 —— 前缀 `pi_` + UUIDv7,时间有序 + 不可枚举)。
pub fn new_instance_uid() -> String {
    format!("pi_{}", uuid::Uuid::now_v7())
}

pub async fn list(pool: &sqlx::SqlitePool) -> Result<Vec<ProviderInstanceRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT {PROVIDER_INSTANCE_COLS} {PROVIDER_INSTANCE_FROM} ORDER BY pi.display_name COLLATE NOCASE, pi.id"
    ))
    .fetch_all(pool)
    .await
}

pub async fn list_paged(
    pool: &sqlx::SqlitePool,
    driver: Option<&str>,
    limit: i64,
    offset: i64,
) -> Result<(Vec<ProviderInstanceRow>, i64), sqlx::Error> {
    let mut filter = hermes_core_data::Filter::new();
    filter.cond_if(
        driver.is_some(),
        "pi.driver_name = ?",
        driver.map(|d| hermes_core_data::Bind::Text(d.to_string())),
    );
    let mut tx = pool.begin().await?;
    let page = hermes_router_db::run_paged_tx(&mut tx, hermes_core_data::PagedArgs {
        count_sql: &format!("SELECT COUNT(*) {PROVIDER_INSTANCE_FROM}{}", filter.where_sql()),
        list_sql: &format!("SELECT {PROVIDER_INSTANCE_COLS} {PROVIDER_INSTANCE_FROM}{} ORDER BY pi.display_name COLLATE NOCASE, pi.id", filter.where_sql()),
        filter: &filter,
        window: hermes_core_data::PageWindow { limit, offset },
    }).await?;
    tx.commit().await?;
    Ok((page.items, page.meta.total))
}

/// 用户侧实例目录(WO-123 令④):仅对外开放实例 —— 非开放实例对一切登录用户
/// 不可见(admin 走用户页同样不见;管理面走 /admin/provider-instances)。
pub async fn list_public(pool: &sqlx::SqlitePool) -> Result<Vec<ProviderInstanceRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT {PROVIDER_INSTANCE_COLS} {PROVIDER_INSTANCE_FROM} \
         WHERE pi.is_public = 1 \
         ORDER BY pi.display_name COLLATE NOCASE, pi.id"
    ))
    .fetch_all(pool)
    .await
}

/// 调用环服役闸(C5 ghost-audit 收口,WO-111 G14 令㉒):渠道背后必须存在实例行。
/// 目录侧同尺 = `route_targets::ROUTABLE_WHERE` 的 `JOIN provider_instances`
/// (行存在性);迁移 153 起实例启停态住渠道镜像(`channels.is_active`),pi 行
/// 不再携带启停位 ⇒ 「渠道在而实例行缺」的 agnes 幽灵形态(2026-11-06 取证,
/// 「看不见但照常路由」)目录侧由 JOIN 剔除,调用侧由本闸 fail-closed。
pub async fn channel_instance_bound(
    pool: &sqlx::SqlitePool,
    channel_id: i64,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM provider_instances WHERE channel_id = ?1)")
        .bind(channel_id)
        .fetch_one(pool)
        .await
}

/// 提交/铸造写侧闸(WO-126 D2-1 拆分):非公开实例不收**新**提交 —— 严判。
/// UNBIOCTIUM 令⑨⑬⑭定界:实例开放性(is_public)的语义**只此两处** —— 实例
/// 发现([`list_public`])与新提交本闸;目录/撮合面一律不吃实例开放性(平台
/// 模型对用户负责,跨层感知禁令);radon 复归测试在案。
pub async fn channel_accepts_submission(
    pool: &sqlx::SqlitePool,
    channel_id: i64,
    user_id: &str,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM users WHERE id = ?1 AND is_admin = 1) \
         OR EXISTS(SELECT 1 FROM provider_instances WHERE channel_id = ?2 AND is_public = 1)",
    )
    .bind(user_id)
    .bind(channel_id)
    .fetch_one(pool)
    .await
}

pub async fn find_by_id(
    pool: &sqlx::SqlitePool,
    id: i64,
) -> Result<Option<ProviderInstanceRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT {PROVIDER_INSTANCE_COLS} {PROVIDER_INSTANCE_FROM} WHERE pi.id = ?"
    ))
    .bind(id)
    .fetch_optional(pool)
    .await
}

/// DUBNIUM_V1 D4:行 id → 专业 ID(出参引用位换轨用;未命中 = 空串)。
pub async fn uid_of(pool: &sqlx::SqlitePool, id: i64) -> Option<String> {
    // 出参投影位使用(凭证 DTO 两点);禁用于循环(N+1),循环面请走 join 投影。
    sqlx::query_scalar::<_, String>("SELECT instance_uid FROM provider_instances WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await
        .ok()
        .flatten()
}

/// DUBNIUM_V1 D4:按专业 ID 寻址(REST Path 换轨后的唯一外部寻址形态)。
pub async fn find_by_uid(
    pool: &sqlx::SqlitePool,
    uid: &str,
) -> Result<Option<ProviderInstanceRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT {PROVIDER_INSTANCE_COLS} {PROVIDER_INSTANCE_FROM} WHERE pi.instance_uid = ?"
    ))
    .bind(uid)
    .fetch_optional(pool)
    .await
}

pub async fn find_by_channel(
    pool: &sqlx::SqlitePool,
    channel_id: i64,
) -> Result<Option<ProviderInstanceRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT {PROVIDER_INSTANCE_COLS} {PROVIDER_INSTANCE_FROM} WHERE pi.channel_id = ?"
    ))
    .bind(channel_id)
    .fetch_optional(pool)
    .await
}

/// 调用期驱动解析单点(执行腿 → 实例驱动名)。
pub async fn driver_name_for_channel(
    pool: &sqlx::SqlitePool,
    channel_id: i64,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT driver_name FROM provider_instances WHERE channel_id = ?")
        .bind(channel_id)
        .fetch_optional(pool)
        .await
}

/// 调用期实例配置(驱动 form_schema 答案;无实例行 = 空对象)。
pub async fn config_for_channel(
    pool: &sqlx::SqlitePool,
    channel_id: i64,
) -> Result<serde_json::Value, sqlx::Error> {
    let raw: Option<String> =
        sqlx::query_scalar("SELECT config FROM provider_instances WHERE channel_id = ?")
            .bind(channel_id)
            .fetch_optional(pool)
            .await?;
    Ok(raw
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .filter(serde_json::Value::is_object)
        .unwrap_or_else(|| serde_json::json!({})))
}

pub async fn configs_for_instances(
    pool: &sqlx::SqlitePool,
    ids: &[i64],
) -> Result<std::collections::HashMap<i64, serde_json::Value>, sqlx::Error> {
    if ids.is_empty() {
        return Ok(std::collections::HashMap::new());
    }
    let mut filter = hermes_core_data::Filter::new();
    filter.cond_in(
        "id",
        ids.iter()
            .copied()
            .map(hermes_core_data::Bind::I64)
            .collect(),
    );
    let sql = format!(
        "SELECT id, config FROM provider_instances{}",
        filter.where_sql()
    );
    use hermes_router_db::BindOne;
    let mut query = sqlx::query_as(&sql);
    for value in filter.binds() {
        query = query.bind_one(value.clone());
    }
    let rows: Vec<(i64, String)> = query.fetch_all(pool).await?;
    Ok(rows
        .into_iter()
        .map(|(id, config)| {
            (
                id,
                serde_json::from_str(&config).unwrap_or(serde_json::Value::Null),
            )
        })
        .collect())
}

pub async fn count_active(pool: &sqlx::SqlitePool) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT COUNT(*) FROM provider_instances pi JOIN channels c ON c.id=pi.channel_id WHERE c.is_active=1")
        .fetch_one(pool)
        .await
}

/// ACTINIUM_V1 D3:接入点种子(创建/整表替换的入参;**序 = 优先级序**)。
#[derive(Debug, Clone)]
pub struct EndpointSeed {
    pub base_url: String,
    /// 协议作用域(JSON 数组文本;None = 不限)
    pub protocols: Option<String>,
    pub is_active: bool,
    /// 内置行标记(`1` = 驱动声明种入;整表替换时按 URL 命中保留)
    pub built_in: bool,
}

/// 创建实例:单事务 = 执行腿 + **N 条接入点**(声明序落 priority)+ 实例行。
///
/// ACTINIUM_V1 D3(第八十八次业主令⑤):旧形态只种 1 条且 `priority` 硬编码
/// 100 ⇒ 多 BaseURL 在落库层就被截断。现按 `spec.endpoints` 逐条种入
/// (`priority = (i+1)*100`),`base_url` 快照取**首个启用行**(派生,非第二真源)。
pub async fn create(
    pool: &sqlx::SqlitePool,
    spec: &ProviderInstanceInsert<'_>,
) -> Result<ProviderInstanceRow, sqlx::Error> {
    create_with_seed(pool, spec, &[]).await.map(|(row, _)| row)
}

/// CALIFORNIUM_V1 D3(令③ / CF-10):创建即种子化 —— 驱动 `catalog_snapshot`
/// 的内置清单**同事务**落 `instance_models`(Track A 内置数据;与 Track B
/// 「获取 = 纯实时」双轨正交)。此前内置清单只活在「获取失败兜底」的被禁路径上,
/// 从未「一开始就作为数据内置」。返回 (实例行, 种子行数)。
pub async fn create_with_seed(
    pool: &sqlx::SqlitePool,
    spec: &ProviderInstanceInsert<'_>,
    seed_model_ids: &[&str],
) -> Result<(ProviderInstanceRow, usize), sqlx::Error> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let channel = crate::db::channels::create_with_ua(
        &mut *tx,
        spec.slug,
        "",
        spec.user_agent,
        spec.user_agent_strategy,
        spec.is_active,
        spec.protocols,
    )
    .await?;
    if let Some(policy) = spec
        .credential_policy
        .filter(|p| *p != channel.credential_policy)
    {
        crate::db::channels::set_credential_policy(&mut *tx, channel.id, policy).await?;
    }
    for (index, seed) in spec.endpoints.iter().enumerate() {
        crate::db::channel_endpoints::seed(
            &mut *tx,
            channel.id,
            &seed.base_url,
            priority_of(index),
            seed.is_active,
            seed.protocols.as_deref(),
            seed.built_in,
        )
        .await?;
    }
    let seeded = seed_models_tx(&mut tx, channel.id, seed_model_ids).await?;

    let now = crate::db::now_epoch();
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO provider_instances \
         (instance_uid, slug, display_name, driver_name, channel_id, config, is_public, tls_verify, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?) RETURNING id",
    )
    .bind(new_instance_uid())
    .bind(spec.slug)
    .bind(spec.display_name)
    .bind(spec.driver_name)
    .bind(channel.id)
    .bind(spec.config)
    .bind(crate::db::b2i(spec.is_public))
    .bind(crate::db::b2i(spec.tls_verify))
    .bind(now)
    .bind(now)
    .fetch_one(&mut *tx)
    .await?;
    let row = sqlx::query_as::<_, ProviderInstanceRow>(&format!(
        "SELECT {PROVIDER_INSTANCE_COLS} {PROVIDER_INSTANCE_FROM} WHERE pi.id = ?",
    ))
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok((row, seeded))
}

/// 内置清单种子落库(单事务;多行 INSERT 单语句;NOBELIUM D3 起上游模型零参数,
/// 只写技术身份 + 启停)。
pub async fn seed_models_tx(
    executor: &mut sqlx::SqliteConnection,
    channel_id: i64,
    names: &[&str],
) -> Result<usize, sqlx::Error> {
    if names.is_empty() {
        return Ok(0);
    }
    let mut qb = sqlx::QueryBuilder::new(
        "INSERT INTO physical_models (model_uid, channel_id, vendor_model_id, config, is_active) ",
    );
    qb.push_values(names, |mut b, name| {
        b.push_bind(new_model_uid())
            .push_bind(channel_id)
            .push_bind(*name)
            .push_bind("{}")
            .push_bind(1i64);
    });
    let r = qb.build().execute(executor).await?;
    Ok(r.rows_affected() as usize)
}

/// CALIFORNIUM_V1 D7(CF-18①):`base_url` 读面**单源** = 首个启用接入点行
/// (priority 序;全停用取首行;空池 = None)。快照列已退役(迁移 126);
/// 数据面(invoker 自始接点直取)/ OAuth / 凭证验证三路径同吃本派生。
pub async fn derived_base_url(
    pool: &sqlx::SqlitePool,
    channel_id: i64,
) -> Result<Option<String>, sqlx::Error> {
    let rows: Vec<(String, i64)> = sqlx::query_as(
        "SELECT base_url, is_active FROM channel_endpoints \
         WHERE channel_id = ? ORDER BY priority ASC, id ASC",
    )
    .bind(channel_id)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .iter()
        .find(|(_, active)| *active != 0)
        .or_else(|| rows.first())
        .map(|(url, _)| url.clone()))
}

/// 接入点优先级步进(声明序 → 可插入的排序带;`put …/order` 同用此步进)。
pub fn priority_of(index: usize) -> i64 {
    (index as i64 + 1) * 100
}

/// 整表替换接入点(单事务、原子;`UNIQUE(channel_id, base_url)` 由调用方先行校验)。
///
/// 保留语义:同 URL 的既有行**原地更新**(保住 `id` 与 `built_in`)——`channel_upstream_pairs.endpoint_id`
/// 有 `ON DELETE CASCADE`,物理重建会静默剪断上游 pair。删除仅发生在「新集合里没有该 URL」。
pub async fn replace_endpoints(
    executor: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    channel_id: i64,
    endpoints: &[EndpointSeed],
) -> Result<(), sqlx::Error> {
    let existing: Vec<(i64, String, i64)> =
        sqlx::query_as("SELECT id, base_url, built_in FROM channel_endpoints WHERE channel_id = ?")
            .bind(channel_id)
            .fetch_all(&mut **executor)
            .await?;
    let mut kept: Vec<i64> = Vec::new();
    for (index, seed) in endpoints.iter().enumerate() {
        let hit = existing.iter().find(|(_, url, _)| url == &seed.base_url);
        match hit {
            Some((id, _, _)) => {
                kept.push(*id);
                sqlx::query(
                    "UPDATE channel_endpoints SET priority = ?, is_active = ?, protocols = ?, updated_at = ? WHERE id = ?",
                )
                .bind(priority_of(index))
                .bind(crate::db::b2i(seed.is_active))
                .bind(seed.protocols.as_deref())
                .bind(crate::db::now_epoch())
                .bind(*id)
                .execute(&mut **executor)
                .await?;
            }
            None => {
                let row = crate::db::channel_endpoints::seed(
                    &mut **executor,
                    channel_id,
                    &seed.base_url,
                    priority_of(index),
                    seed.is_active,
                    seed.protocols.as_deref(),
                    seed.built_in,
                )
                .await?;
                kept.push(row.id);
            }
        }
    }
    let stale: Vec<i64> = existing
        .iter()
        .map(|(id, _, _)| *id)
        .filter(|id| !kept.contains(id))
        .collect();
    if !stale.is_empty() {
        let mut qb = QueryBuilder::new("DELETE FROM channel_endpoints WHERE id IN (");
        let mut sep = qb.separated(", ");
        for id in &stale {
            sep.push_bind(*id);
        }
        qb.push(")");
        qb.build().execute(&mut **executor).await?;
    }
    Ok(())
}

/// 全量接入点(列表页一次读取后按 channel 分组;零 N+1)。
pub async fn endpoints_all(
    pool: &sqlx::SqlitePool,
) -> Result<Vec<crate::db::channel_endpoints::ChannelEndpointRow>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM channel_endpoints ORDER BY channel_id, priority ASC, id ASC")
        .fetch_all(pool)
        .await
}

pub async fn endpoints_for_channels(
    pool: &sqlx::SqlitePool,
    channel_ids: &[i64],
) -> Result<Vec<crate::db::channel_endpoints::ChannelEndpointRow>, sqlx::Error> {
    if channel_ids.is_empty() {
        return Ok(Vec::new());
    }
    let sql = format!(
        "SELECT * FROM channel_endpoints WHERE channel_id IN ({}) ORDER BY channel_id, priority, id",
        vec!["?"; channel_ids.len()].join(", "),
    );
    let mut query = sqlx::query_as(&sql);
    for id in channel_ids {
        query = query.bind(id);
    }
    query.fetch_all(pool).await
}

/// 实例当前接入点(读面:按 `priority ASC, id ASC`;执行器泛型 ⇒ 事务内可复用)。
pub async fn endpoints<'e, E>(
    executor: E,
    channel_id: i64,
) -> Result<Vec<crate::db::channel_endpoints::ChannelEndpointRow>, sqlx::Error>
where
    E: sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    sqlx::query_as(
        "SELECT * FROM channel_endpoints WHERE channel_id = ? \
         ORDER BY priority ASC, id ASC",
    )
    .bind(channel_id)
    .fetch_all(executor)
    .await
}

#[derive(Debug, Clone, Default)]
pub struct ProviderInstancePatch {
    pub display_name: Option<String>,
    pub driver_name: Option<String>,
    /// UNQUADNILIUM_V1 令⑤:业务标志位 slug 可编辑(None = 保留现状)。派生唯一 id
    /// `instance_uid` 恒为锚点不变;slug 改名由本层单事务同步镜像到执行腿 channels。
    pub slug: Option<String>,
    pub protocols: Option<String>,
    pub config: Option<String>,
    pub is_active: Option<bool>,
    /// 对外开放开关(None = 保留现状)。
    pub is_public: Option<bool>,
    /// ACTINIUM_V1 D3:接入点整表替换(Some = 原子替换;None = 保留现状)
    pub endpoints: Option<Vec<EndpointSeed>>,
    /// WO-156 D8:TLS 证书校验(None = 保留现状)
    pub tls_verify: Option<bool>,
    /// WO-156 D9:UA 策略(None = 保留现状)
    pub user_agent_strategy: Option<String>,
    /// WO-156 D9:custom UA(None = 保留现状)
    pub user_agent: Option<String>,
}

/// 编辑实例:单事务镜像执行腿 + 唯一 endpoint;失败零半态。
pub async fn update(
    pool: &sqlx::SqlitePool,
    id: i64,
    patch: &ProviderInstancePatch,
) -> Result<Option<ProviderInstanceRow>, sqlx::Error> {
    let Some(current) = find_by_id(pool, id).await? else {
        return Ok(None);
    };
    let display_name = patch
        .display_name
        .clone()
        .unwrap_or_else(|| current.display_name.clone());
    let driver_name = patch
        .driver_name
        .clone()
        .unwrap_or_else(|| current.driver_name.clone());
    let protocols = patch
        .protocols
        .clone()
        .unwrap_or_else(|| current.protocols.clone());
    let config = patch
        .config
        .clone()
        .unwrap_or_else(|| current.config.clone());
    let is_active = patch.is_active.unwrap_or_else(|| current.is_active());
    let is_public = patch.is_public.unwrap_or_else(|| current.is_public());
    // UNQUADNILIUM_V1 令⑤:slug 编辑(None = 保留现状);与执行腿 channels.slug
    // 同事务镜像(唯一性单源 = channels,API 层已做格式/占用预检,此处约束兜底)。
    let slug = patch.slug.clone().unwrap_or_else(|| current.slug.clone());
    let tls_verify = patch.tls_verify.unwrap_or_else(|| current.tls_verify());
    let ua_strategy = patch
        .user_agent_strategy
        .clone()
        .unwrap_or_else(|| current.user_agent_strategy.clone());
    let user_agent = patch
        .user_agent
        .clone()
        .unwrap_or_else(|| current.user_agent.clone());

    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    // 执行腿镜像:slug/协议/启停;user_agent 保留原值(实例面不编辑 UA)。
    sqlx::query(
        "UPDATE channels SET slug = ?, protocols = ?, is_active = ?, user_agent = ?, \
         user_agent_strategy = ?, updated_at = ? WHERE id = ?",
    )
    .bind(&slug)
    .bind(&protocols)
    .bind(crate::db::b2i(is_active))
    .bind(&user_agent)
    .bind(&ua_strategy)
    .bind(crate::db::now_epoch())
    .bind(current.channel_id)
    .execute(&mut *tx)
    .await?;
    // ACTINIUM_V1 D3(第八十八次业主令⑤):**禁收敛**。
    // 旧形态在此把接入点池塌成「保留最早一条 + 其余停用」⇒ 任何一次保存配置都
    // 物理销毁多 BaseURL。现:提供 `endpoints` 则整表替换(单事务),否则保留现状;
    // `base_url` 快照恒由启用集合派生(单源 = channel_endpoints)。
    if let Some(seeds) = patch.endpoints.as_deref() {
        replace_endpoints(&mut tx, current.channel_id, seeds).await?;
    }
    sqlx::query(
        "UPDATE provider_instances SET slug = ?, display_name = ?, driver_name = ?, \
         config = ?, is_public = ?, tls_verify = ?, updated_at = ? WHERE id = ?",
    )
    .bind(&slug)
    .bind(display_name)
    .bind(driver_name)
    .bind(config)
    .bind(crate::db::b2i(is_public))
    .bind(crate::db::b2i(tls_verify))
    .bind(crate::db::now_epoch())
    .bind(id)
    .execute(&mut *tx)
    .await?;
    let row = sqlx::query_as::<_, ProviderInstanceRow>(&format!(
        "SELECT {PROVIDER_INSTANCE_COLS} {PROVIDER_INSTANCE_FROM} WHERE pi.id = ?",
    ))
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    let owners = if row.as_ref().is_some_and(|r| {
        r.display_name != current.display_name
            || r.slug != current.slug
            || r.driver_name != current.driver_name
            || r.config != current.config
    }) {
        super::provider_credentials::channel_owners(&mut *tx, current.channel_id, None).await?
    } else {
        Vec::new()
    };
    tx.commit().await?;
    super::provider_credentials::notify_owners(pool, owners);
    Ok(row)
}

/// OGANESSON_V1 T4.1:写/清实例出网代理密文与脱敏回显(`cipher = None` = 清除)。
pub async fn set_proxy_secret(
    pool: &hermes_router_db::Pool,
    id: i64,
    cipher: Option<&[u8]>,
    hint: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE provider_instances SET proxy_url_cipher = ?, proxy_url_hint = ?, updated_at = ? WHERE id = ?",
    )
    .bind(cipher)
    .bind(hint)
    .bind(crate::db::now_epoch())
    .bind(id)
    .execute(pool)
    .await?;
    Ok(())
}

/// 实例被平台模型引用的路由腿数(删除守卫;0 = 可安全删除)。
pub async fn count_routes(pool: &sqlx::SqlitePool, id: i64) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM virtual_model_routes r \
         JOIN physical_models pm ON pm.id = r.physical_model_id \
         JOIN provider_instances pi ON pi.channel_id = pm.channel_id \
         WHERE pi.id = ?",
    )
    .bind(id)
    .fetch_one(pool)
    .await
}

/// 实例三面依赖计数(模型面 / 凭据面);删除闸单源(FRANCIUM_V1 D8)。
pub async fn count_dependents(pool: &sqlx::SqlitePool, id: i64) -> Result<(i64, i64), sqlx::Error> {
    let Some(instance) = find_by_id(pool, id).await? else {
        return Ok((0, 0));
    };
    let models: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM physical_models WHERE channel_id = ?")
            .bind(instance.channel_id)
            .fetch_one(pool)
            .await?;
    let credentials: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM provider_credentials WHERE instance_id = ?")
            .bind(id)
            .fetch_one(pool)
            .await?;
    Ok((models, credentials))
}

/// 删除实例:级联删实例模型/路由腿,`call_logs` 行零丢失(FK SET NULL)。
/// FRANCIUM_V1 D8:调用方在依赖面非空时 409;本函数只执行已授权删除。
pub async fn delete(pool: &sqlx::SqlitePool, id: i64) -> Result<bool, sqlx::Error> {
    let Some(row) = find_by_id(pool, id).await? else {
        return Ok(false);
    };
    let (found, _) = crate::db::channels::delete_cascade(pool, row.channel_id).await?;
    Ok(found)
}

/// 目录导入幂等 upsert(RADON_V1 D5;AC-12):同一 `(channel_id, vendor_model_id)`
/// 重复导入不新增行;价格只作平台成本参考(micro-USD/1M,本批不参与用户分账)。
pub async fn upsert_models(
    pool: &sqlx::SqlitePool,
    instance_id: i64,
    models: &[hermes_core_drivers::UpstreamModel],
) -> Result<(i64, i64), sqlx::Error> {
    let Some(instance) = find_by_id(pool, instance_id).await? else {
        return Ok((0, 0));
    };
    let mut seen = std::collections::HashSet::new();
    let unique: Vec<_> = models
        .iter()
        .filter(|m| seen.insert(m.name.as_str()))
        .collect();
    if unique.is_empty() {
        return Ok((0, 0));
    }
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    // 一次读出现有身份集(单发;禁逐行 SELECT),再一条多行 upsert 落库。
    let existing: Vec<String> =
        sqlx::query_scalar("SELECT vendor_model_id FROM physical_models WHERE channel_id = ?")
            .bind(instance.channel_id)
            .fetch_all(&mut *tx)
            .await?;
    let existing: std::collections::HashSet<&str> = existing.iter().map(String::as_str).collect();
    let created = unique
        .iter()
        .filter(|m| !existing.contains(m.name.as_str()))
        .count() as i64;
    let updated = unique.len() as i64 - created;
    let mut qb = sqlx::QueryBuilder::new(
        "INSERT INTO physical_models (model_uid, channel_id, vendor_model_id, config, is_active) ",
    );
    qb.push_values(unique.iter(), |mut b, m| {
        b.push_bind(new_model_uid());
        b.push_bind(instance.channel_id)
            .push_bind(m.name.as_str())
            .push_bind("{}")
            .push_bind(1i64);
    });
    qb.push(" ON CONFLICT(channel_id, vendor_model_id) DO UPDATE SET is_active = 1");
    qb.build().execute(&mut *tx).await?;
    tx.commit().await?;
    Ok((created, updated))
}

/// 实例模型列表(实例模型页数据源)。
pub async fn list_models(
    pool: &sqlx::SqlitePool,
    instance_id: i64,
) -> Result<Vec<crate::db::physical_models::PhysicalModelRow>, sqlx::Error> {
    let Some(instance) = find_by_id(pool, instance_id).await? else {
        return Ok(Vec::new());
    };
    sqlx::query_as(
        "SELECT * FROM physical_models WHERE channel_id = ? \
         ORDER BY vendor_model_id COLLATE NOCASE, id",
    )
    .bind(instance.channel_id)
    .fetch_all(pool)
    .await
}

/// 逐实例活跃凭证数(单发 GROUP BY;列表页零 N+1)。
pub async fn credential_counts(
    pool: &sqlx::SqlitePool,
) -> Result<std::collections::HashMap<i64, i64>, sqlx::Error> {
    let rows: Vec<(i64, i64)> = sqlx::query_as(
        "SELECT pc.instance_id, COUNT(*) FROM provider_credentials pc \
         JOIN channel_credentials cc ON cc.id = pc.channel_credential_id \
         WHERE cc.is_active = 1 GROUP BY pc.instance_id",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().collect())
}

/// 逐实例实例模型数(单发 GROUP BY;列表页零 N+1)。
pub async fn model_counts(
    pool: &sqlx::SqlitePool,
) -> Result<std::collections::HashMap<i64, i64>, sqlx::Error> {
    let rows: Vec<(i64, i64)> = sqlx::query_as(
        "SELECT pi.id, COUNT(pm.id) FROM provider_instances pi          LEFT JOIN physical_models pm ON pm.channel_id = pi.channel_id          GROUP BY pi.id",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().collect())
}

/// FERMIUM_V1 D5(业主令⑥):上游模型列表 = **平台模型同档** —— `q` 双列模糊
/// (vendor_model_id / display_name,转义单源 `like_escape`)+ 服务端分页窗口。
/// 分页基建单源 `run_paged`(AP16:禁手写 LIMIT/OFFSET 两段式);排序保持
/// wire id NOCASE 稳定序;实例不存在 = 空页(与 `list_models` 同语义)。
pub async fn list_models_paged(
    pool: &sqlx::SqlitePool,
    instance_id: i64,
    q: Option<&str>,
    limit: i64,
    offset: i64,
) -> Result<(Vec<crate::db::physical_models::PhysicalModelRow>, i64), sqlx::Error> {
    let Some(instance) = find_by_id(pool, instance_id).await? else {
        return Ok((Vec::new(), 0));
    };
    let mut f = hermes_core_data::Filter::new();
    f.cond(
        "channel_id = ?",
        Some(hermes_core_data::Bind::I64(instance.channel_id)),
    );
    if let Some(raw) = q.map(str::trim).filter(|s| !s.is_empty()) {
        let pat = format!("%{}%", super::like_escape(raw));
        f.cond_binds(
            "vendor_model_id LIKE ? ESCAPE '\\'",
            vec![hermes_core_data::Bind::Text(pat)],
        );
    }
    let page = hermes_router_db::run_paged(
        pool,
        hermes_core_data::PagedArgs {
            count_sql: &format!("SELECT COUNT(*) FROM physical_models{}", f.where_sql()),
            list_sql: &format!(
                "SELECT * FROM physical_models{} ORDER BY vendor_model_id COLLATE NOCASE, id",
                f.where_sql()
            ),
            filter: &f,
            window: hermes_core_data::PageWindow { limit, offset },
        },
    )
    .await?;
    Ok((page.items, page.meta.total))
}

/// FERMIUM_V1 D5(业主令⑥):全局台账同档分页(跨实例 join + `q` 双列模糊;
/// 行形状与 `list_models_all` 逐列一致,`referenced_by` 单发 GROUP 零 N+1;
/// count = DISTINCT pm.id —— 路由腿 join 的 1:N 不放大量)。
pub async fn list_models_all_paged(
    pool: &sqlx::SqlitePool,
    instance_id: Option<i64>,
    q: Option<&str>,
    limit: i64,
    offset: i64,
) -> Result<(Vec<InstanceModelRow>, i64), sqlx::Error> {
    let mut f = hermes_core_data::Filter::new();
    f.cond_if(
        instance_id.is_some(),
        "pi.id = ?",
        instance_id.map(hermes_core_data::Bind::I64),
    );
    if let Some(raw) = q.map(str::trim).filter(|s| !s.is_empty()) {
        let pat = format!("%{}%", super::like_escape(raw));
        f.cond_binds(
            "pm.vendor_model_id LIKE ? ESCAPE '\\'",
            vec![hermes_core_data::Bind::Text(pat)],
        );
    }
    let joins =
        " FROM physical_models pm JOIN provider_instances pi ON pi.channel_id = pm.channel_id";
    let page = hermes_router_db::run_paged(
        pool,
        hermes_core_data::PagedArgs {
            count_sql: &format!(
                "SELECT COUNT(DISTINCT pm.id){joins}{}",
                f.where_sql()
            ),
            list_sql: &format!(
                "SELECT pm.id, pm.model_uid, pi.instance_uid, pi.id AS instance_id, pi.slug AS instance_slug, \
                pi.display_name AS instance_display_name, pi.driver_name, \
                pm.vendor_model_id, pm.is_active, \
                COUNT(r.id) AS referenced_by \
                {joins} \
                LEFT JOIN virtual_model_routes r ON r.physical_model_id = pm.id{} \
                GROUP BY pm.id ORDER BY pi.display_name COLLATE NOCASE, pm.vendor_model_id COLLATE NOCASE",
                f.where_sql()
            ),
            filter: &f,
            window: hermes_core_data::PageWindow { limit, offset },
        },
    )
    .await?;
    Ok((page.items, page.meta.total))
}

/// 实例模型被平台模型引用的腿数(单发 GROUP BY;零 N+1)。
pub async fn model_ref_counts(
    pool: &sqlx::SqlitePool,
    instance_id: i64,
) -> Result<std::collections::HashMap<i64, i64>, sqlx::Error> {
    let Some(instance) = find_by_id(pool, instance_id).await? else {
        return Ok(std::collections::HashMap::new());
    };
    let rows: Vec<(i64, i64)> = sqlx::query_as(
        "SELECT pm.id, COUNT(r.id) FROM physical_models pm \
         LEFT JOIN virtual_model_routes r ON r.physical_model_id = pm.id \
         WHERE pm.channel_id = ? GROUP BY pm.id",
    )
    .bind(instance.channel_id)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().collect())
}

/// 某用户在指定实例下的凭据数(零密文计数;用户实例目录用)。
pub async fn count_mine(
    pool: &sqlx::SqlitePool,
    instance_id: i64,
    user_id: &str,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM provider_credentials \
          WHERE instance_id = ? AND submitter_user_id = ?",
    )
    .bind(instance_id)
    .bind(user_id)
    .fetch_one(pool)
    .await
}

/// 某用户逐实例凭据数(单发 GROUP BY;用户实例目录零 N+1)。
pub async fn count_mine_all(
    pool: &sqlx::SqlitePool,
    user_id: &str,
) -> Result<std::collections::HashMap<i64, i64>, sqlx::Error> {
    let rows: Vec<(i64, i64)> = sqlx::query_as(
        "SELECT instance_id, COUNT(*) FROM provider_credentials \
          WHERE submitter_user_id = ? GROUP BY instance_id",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().collect())
}

/// 全局实例模型行(管理端「实例模型」页数据源;可按实例筛选)。
/// NOBELIUM_V1 D3:上游模型零参数 —— 展示名/上下文/最大输出/三价全部退役。
#[derive(Debug, Clone, FromRow, Serialize)]
pub struct InstanceModelRow {
    pub id: i64,
    /// DUBNIUM_V1 D4:引用位随 JOIN 带出(零二次点查;出参 `id`/`instance_id`
    /// 语义位 = 两个专业 ID,int id 仅内部消费)。
    pub model_uid: String,
    pub instance_uid: String,
    pub instance_id: i64,
    pub instance_slug: String,
    pub instance_display_name: String,
    pub driver_name: String,
    pub vendor_model_id: String,
    pub is_active: i64,
    pub referenced_by: i64,
}

/// 全局实例模型列表(单发 LEFT JOIN 计数;零 N+1)。
pub async fn list_models_all(
    pool: &sqlx::SqlitePool,
    instance_id: Option<i64>,
) -> Result<Vec<InstanceModelRow>, sqlx::Error> {
    match instance_id {
        Some(id) => {
            sqlx::query_as(
                "SELECT pm.id, pm.model_uid, pi.instance_uid, pi.id AS instance_id, pi.slug AS instance_slug, \
                        pi.display_name AS instance_display_name, pi.driver_name, \
                        pm.vendor_model_id, pm.is_active, \
                        COUNT(r.id) AS referenced_by \
                   FROM physical_models pm \
                   JOIN provider_instances pi ON pi.channel_id = pm.channel_id \
                   LEFT JOIN virtual_model_routes r ON r.physical_model_id = pm.id \
                  WHERE pi.id = ? \
                  GROUP BY pm.id ORDER BY pi.display_name COLLATE NOCASE, pm.vendor_model_id COLLATE NOCASE",
            )
            .bind(id)
            .fetch_all(pool)
            .await
        }
        None => {
            sqlx::query_as(
                "SELECT pm.id, pm.model_uid, pi.instance_uid, pi.id AS instance_id, pi.slug AS instance_slug, \
                        pi.display_name AS instance_display_name, pi.driver_name, \
                        pm.vendor_model_id, pm.is_active, \
                        COUNT(r.id) AS referenced_by \
                   FROM physical_models pm \
                   JOIN provider_instances pi ON pi.channel_id = pm.channel_id \
                   LEFT JOIN virtual_model_routes r ON r.physical_model_id = pm.id \
                  GROUP BY pm.id ORDER BY pi.display_name COLLATE NOCASE, pm.vendor_model_id COLLATE NOCASE",
            )
            .fetch_all(pool)
            .await
        }
    }
}

/// FENCE_V2：平台模型当前路由候选中是否存在显式启用了安全围栏的提供商实例。
/// 实例配置保留键 `security_fence` 必须为 `true`（缺省/false 均不启用）。
pub async fn fence_enabled_for_model(
    pool: &hermes_router_platform::db::DbPool,
    model_name: &str,
) -> Result<bool, sqlx::Error> {
    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM provider_instances pi \
         JOIN physical_models pm ON pm.channel_id = pi.channel_id \
         JOIN virtual_model_routes r ON r.physical_model_id = pm.id \
         JOIN virtual_models vm ON vm.id = r.virtual_model_id \
         WHERE vm.name = ?1 \
           AND COALESCE(json_extract(pi.config, '$.security_fence'), 0) = 1",
    )
    .bind(model_name)
    .fetch_one(pool)
    .await?;
    Ok(count > 0)
}
