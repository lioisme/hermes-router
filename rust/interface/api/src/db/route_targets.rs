//! 路由归属读模型(ORION_V1 D5)—— routes 表桥接上游归属的唯一合法读通道。
//!
//! PRISM_V1 D4 上下游分离围栏(C17/C18):平台域仓储禁 JOIN 上游域,豁免通道
//! = routes 表 + supported_protocols_map + call_logs 落账。本模块即「routes 表
//! 桥接」的**唯一**落点:分流规则列表需要上游模型归属(渠道 id/slug、显示名、
//! wire 锚)供管理台两段式换绑(渠道锁定 + 渠道内重选),纯读、零写入语义。
//! 独立成文件以让 C17 文件级豁免面最小化 —— 本文件之外禁新增平台→上游 JOIN。

use serde::Serialize;
use sqlx::FromRow;
use std::collections::HashMap;

use super::{
    channel_credentials::ChannelCredentialRow, channel_endpoints::ChannelEndpointRow,
    channels::ChannelRow, physical_models::PhysicalModelRow,
    provider_instances::ProviderInstanceRow,
};

/// Request-scoped routing inputs; inactive rows remain available for precise rejection reasons.
#[derive(Debug, Default)]
pub struct InvocationTargets {
    pub models: HashMap<i64, PhysicalModelRow>,
    pub channels: HashMap<i64, ChannelRow>,
    /// Keyed by channel id, matching the execution leg.
    pub instances: HashMap<i64, ProviderInstanceRow>,
    pub endpoints: HashMap<i64, Vec<ChannelEndpointRow>>,
    pub credentials: HashMap<i64, Vec<ChannelCredentialRow>>,
    pub submitters: HashMap<i64, String>,
    pub account_keys: HashMap<i64, String>,
    /// UNQUADPENTIUM_V1 令③:凭证可见性(credential_id → 'private'|'public';
    /// 缺绑定行 = 'public' 保持现行为)。private 凭证仅权利人可被撮合。
    pub credential_visibility: HashMap<i64, String>,
    /// 持久健康状态:disabled 永不选中;cooling 到期前让位、全冷却时 fail-open。
    /// **行保留在 `credentials` 中** —— 调用层必须能区分「池本来为空(免凭据渠道)」
    /// 与「池非空但全部不可用」(必须 503),否则会退化成匿名出站。
    pub disabled_credentials: std::collections::HashSet<i64>,
    pub cooling_credentials: std::collections::HashSet<i64>,
    /// 关联路由健康(cooling/open 未到期、retired):对应上游模型候选直接跳过。
    pub blocked_models: std::collections::HashSet<i64>,
    /// 本平台模型内 physical_model_id → virtual_model_routes.id(健康写点定位)。
    pub route_ids: HashMap<i64, i64>,
    active_models: std::collections::HashSet<i64>,
}

impl InvocationTargets {
    /// Configured aggregate capacity (0 = unlimited, or no live candidates).
    pub fn capacity_limit(&self) -> Result<u64, sqlx::Error> {
        let now = hermes_core_primitives::time::now_epoch();
        let channel_ids: std::collections::HashSet<i64> = self
            .models
            .values()
            .filter(|model| {
                model.is_active == 1
                    && self.active_models.contains(&model.id)
                    && !self.blocked_models.contains(&model.id)
            })
            .map(|model| model.channel_id)
            .collect();
        let mut total = 0u64;
        let mut unlimited = false;
        for channel_id in channel_ids {
            if !self
                .channels
                .get(&channel_id)
                .is_some_and(|row| row.is_active())
            {
                continue;
            }
            if self.endpoints.get(&channel_id).is_some_and(|pool| {
                !pool.is_empty() && pool.iter().all(|endpoint| !endpoint.is_active())
            }) {
                continue;
            }
            let Some(instance) = self.instances.get(&channel_id) else {
                continue;
            };
            let config = serde_json::from_str(&instance.config)
                .map_err(|error| sqlx::Error::Protocol(error.to_string()))?;
            let limits = crate::router::capacity::capacity_limits(&config)
                .map_err(|error| sqlx::Error::Protocol(error.error.message))?;
            let credentials = self
                .credentials
                .get(&channel_id)
                .map(Vec::as_slice)
                .unwrap_or_default();
            // cooling 仍计入(全冷却 fail-open);disabled 不计入可用容量。
            let live = credentials
                .iter()
                .filter(|row| {
                    row.is_active()
                        && !row.is_expired(now)
                        && !self.disabled_credentials.contains(&row.id)
                })
                .count() as u64;
            if !credentials.is_empty() && live == 0 {
                continue;
            }
            // Only a truly empty pool can use an anonymous slot; disabled/expired pools cannot.
            let subtotal = if credentials.is_empty() || limits.max_concurrency_per_credential == 0 {
                limits.max_concurrency
            } else {
                let credential_total = live.saturating_mul(limits.max_concurrency_per_credential);
                if limits.max_concurrency == 0 {
                    credential_total
                } else {
                    credential_total.min(limits.max_concurrency)
                }
            };
            unlimited |= subtotal == 0;
            total = total.saturating_add(subtotal);
        }
        Ok(if unlimited { 0 } else { total })
    }
}

#[derive(FromRow)]
struct InvocationModelRow {
    #[sqlx(flatten)]
    model: PhysicalModelRow,
    route_id: i64,
    route_is_active: i64,
}

pub async fn model_capacity_limit(pool: &sqlx::SqlitePool, vm_id: i64) -> Result<u64, sqlx::Error> {
    invocation_targets(pool, vm_id).await?.capacity_limit()
}

pub async fn invocation_targets(
    pool: &sqlx::SqlitePool,
    vm_id: i64,
) -> Result<InvocationTargets, sqlx::Error> {
    let models: Vec<InvocationModelRow> = sqlx::query_as(
        "SELECT pm.id, pm.model_uid, pm.channel_id, pm.vendor_model_id, pm.config, pm.is_active, \
                r.id AS route_id, r.is_active AS route_is_active \
         FROM virtual_model_routes r JOIN physical_models pm ON pm.id = r.physical_model_id \
         WHERE r.virtual_model_id = ?",
    )
    .bind(vm_id)
    .fetch_all(pool)
    .await?;
    let channels: Vec<i64> = models.iter().map(|row| row.model.channel_id).collect();
    let mut targets = invocation_targets_for_channels(pool, &channels).await?;
    for row in models {
        if row.route_is_active == 1 {
            targets.active_models.insert(row.model.id);
        }
        targets.route_ids.insert(row.model.id, row.route_id);
        targets.models.insert(row.model.id, row.model);
    }
    let route_ids: Vec<i64> = targets.route_ids.values().copied().collect();
    let now = hermes_core_primitives::time::now_epoch();
    let blocked_routes =
        super::virtual_model_route_health::blocked_ids(pool, &route_ids, now).await?;
    targets.blocked_models = targets
        .route_ids
        .iter()
        .filter(|(_, route_id)| blocked_routes.contains(route_id))
        .map(|(model_id, _)| *model_id)
        .collect();
    Ok(targets)
}

/// Five channel-scoped reads, plus the invocation model read, independent of candidate count.
/// Channel ids travel as one bound JSON value to avoid SQLite's bind-variable limit.
pub async fn invocation_targets_for_channels(
    pool: &sqlx::SqlitePool,
    channel_ids: &[i64],
) -> Result<InvocationTargets, sqlx::Error> {
    let mut targets = InvocationTargets::default();
    if channel_ids.is_empty() {
        return Ok(targets);
    }
    let ids = serde_json::json!(channel_ids).to_string();
    let channels: Vec<ChannelRow> = sqlx::query_as(
        "SELECT c.id, c.slug, c.user_agent, c.is_active, c.created_at, c.updated_at, \
                c.protocols, c.attempt_policy_id, pi.driver_name, c.user_agent_strategy, \
                COALESCE(pi.tls_verify, 1) AS tls_verify \
         FROM channels c LEFT JOIN provider_instances pi ON pi.channel_id = c.id \
         WHERE c.id IN (SELECT value FROM json_each(?))",
    )
    .bind(&ids)
    .fetch_all(pool)
    .await?;
    targets.channels = channels.into_iter().map(|row| (row.id, row)).collect();
    let instances: Vec<ProviderInstanceRow> = sqlx::query_as(
        "SELECT pi.id, pi.instance_uid, pi.slug, pi.display_name, pi.driver_name, \
                pi.channel_id, c.protocols, pi.config, c.is_active, pi.is_public, \
                pi.tls_verify, c.user_agent_strategy, c.user_agent, \
                pi.created_at, pi.updated_at \
         FROM provider_instances pi JOIN channels c ON c.id = pi.channel_id \
         WHERE pi.channel_id IN (SELECT value FROM json_each(?))",
    )
    .bind(&ids)
    .fetch_all(pool)
    .await?;
    targets.instances = instances
        .into_iter()
        .map(|row| (row.channel_id, row))
        .collect();
    let endpoints: Vec<ChannelEndpointRow> = sqlx::query_as(
        "SELECT id, channel_id, base_url, priority, is_active, protocols, built_in, \
                created_at, updated_at FROM channel_endpoints \
         WHERE channel_id IN (SELECT value FROM json_each(?)) ORDER BY priority, id",
    )
    .bind(&ids)
    .fetch_all(pool)
    .await?;
    for row in endpoints {
        targets
            .endpoints
            .entry(row.channel_id)
            .or_default()
            .push(row);
    }
    let credentials: Vec<ChannelCredentialRow> = sqlx::query_as(
        "SELECT id, channel_id, label, key_cipher, key_hint, is_active, created_at, kind, \
                oauth_provider_id, refresh_token_cipher, expires_at, oauth_meta, account_key \
         FROM channel_credentials WHERE channel_id IN (SELECT value FROM json_each(?)) \
         ORDER BY id",
    )
    .bind(&ids)
    .fetch_all(pool)
    .await?;
    let mut credential_ids: Vec<i64> = Vec::new();
    for row in credentials {
        credential_ids.push(row.id);
        targets
            .credentials
            .entry(row.channel_id)
            .or_default()
            .push(row);
    }
    // H2.2:持久服役状态标记 —— disabled/retired 恒排除;cooling 到期前让位。
    // 行本身保留:调用层需要 `all_keys` 非空来区分「免凭据渠道」与「凭据全不可用」。
    // 全冷却的 fail-open 由调用层决定(cooling_credentials 集合);disabled 永不放行。
    if !credential_ids.is_empty() {
        let now = hermes_core_primitives::time::now_epoch();
        let (blocked, cooling_only) =
            super::provider_credential_health::blocked_ids(pool, &credential_ids, now).await?;
        let disabled = blocked
            .into_iter()
            .filter(|id| !cooling_only.contains(id))
            .collect();
        targets.cooling_credentials = cooling_only;
        targets.disabled_credentials = disabled;
    }
    let owners = super::provider_credentials::invocation_owners(pool, &ids).await?;
    for (credential_id, submitter, account_key) in owners {
        // UNQUADUNIUM_V1 令⑭:凭据一律归属真实用户 ⇒ 提交者恒为生产者
        targets.submitters.insert(credential_id, submitter);
        if let Some(key) = account_key {
            targets.account_keys.insert(credential_id, key);
        }
    }
    // UNQUADPENTIUM_V1 令③:可见性随凭证装载(private = 仅权利人可被撮合;
    // 缺绑定行的存量/孤儿凭据按 'public' 处理 = 行为不变)。按已载凭证 id
    // 直查绑定表(零 JOIN —— PR-9 围栏:本文件禁 JOIN channel_* 表)。
    let credential_ids: Vec<i64> = targets
        .credentials
        .values()
        .flatten()
        .map(|row| row.id)
        .collect();
    if !credential_ids.is_empty() {
        let cred_ids = serde_json::json!(credential_ids).to_string();
        let visibility: Vec<(i64, String)> = sqlx::query_as(
            "SELECT pc.channel_credential_id, pc.visibility FROM provider_credentials pc \
             WHERE pc.channel_credential_id IN (SELECT value FROM json_each(?))",
        )
        .bind(&cred_ids)
        .fetch_all(pool)
        .await?;
        for (credential_id, visibility) in visibility {
            targets
                .credential_visibility
                .insert(credential_id, visibility);
        }
    }
    Ok(targets)
}

/// ORION_V1 D5:路由 + 上游模型归属快照(渠道 id/slug、显示名、wire 锚)。
/// 编辑态换绑 = 渠道锁定 + 渠道内模型重选 的数据源;纯读路径,零写入语义变化。
#[derive(Debug, Clone, FromRow, Serialize)]
pub struct RouteTargetRow {
    pub id: i64,
    pub virtual_model_id: i64,
    pub physical_model_id: i64,
    pub weight: i64,
    pub priority: i64,
    pub is_active: i64,
    pub channel_id: i64,
    /// PINNACLE_V1 D4:显示名桥接列随 `physical_models.name` 退役
    /// (实体身份 = wire 锚 `vendor_model_id`)
    pub vendor_model_id: String,
    pub channel_slug: String,
    /// CAESIUM_V1 D9(业主要求⑨):上游模型与所属渠道的启停位。
    /// 调用期候选筛除(`invoker.rs`)会因这三条静默出局,而路由行自身的 `is_active`
    /// 仍为「开」⇒ 管理台此前**无从呈现**「这条腿永远不会被调用」。身份已自带
    /// (`vendor_model_id/channel_slug`),启停位一并自带 = 行数据自证(V52)。
    pub pm_is_active: i64,
    pub channel_is_active: i64,
}

/// ORION_V1 D5:路由列表(含上游模型归属 JOIN;序与 virtual_models::list_routes
/// 一致 = priority ASC, weight DESC)。
pub async fn list_routes_with_target(
    pool: &sqlx::SqlitePool,
    virtual_model_id: i64,
) -> Result<Vec<RouteTargetRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT r.id, r.virtual_model_id, r.physical_model_id, r.weight, r.priority, r.is_active, \
                pm.channel_id, pm.vendor_model_id, \
                c.slug AS channel_slug, \
                pm.is_active AS pm_is_active, c.is_active AS channel_is_active \
         FROM virtual_model_routes r \
         JOIN physical_models pm ON pm.id = r.physical_model_id \
         JOIN channels c ON c.id = pm.channel_id \
         WHERE r.virtual_model_id = ? \
         ORDER BY r.priority ASC, r.weight DESC",
    )
    .bind(virtual_model_id)
    .fetch_all(pool)
    .await
}

/// APEX_V1 D11:单条路由归属快照(与 [`list_routes_with_target`] 同形 JOIN)。
/// 写路径(创建/更新)响应必须携带列表行形全集 —— 行级快照就地更新(ATLAS D3)
/// 自此零丢列(路由启停洗掉 channel_slug/vendor_model_id 致 `#undefined` 的根因)。
pub async fn get_route_with_target(
    pool: &sqlx::SqlitePool,
    route_id: i64,
) -> Result<Option<RouteTargetRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT r.id, r.virtual_model_id, r.physical_model_id, r.weight, r.priority, r.is_active, \
                pm.channel_id, pm.vendor_model_id, \
                c.slug AS channel_slug, \
                pm.is_active AS pm_is_active, c.is_active AS channel_is_active \
         FROM virtual_model_routes r \
         JOIN physical_models pm ON pm.id = r.physical_model_id \
         JOIN channels c ON c.id = pm.channel_id \
         WHERE r.id = ?",
    )
    .bind(route_id)
    .fetch_optional(pool)
    .await
}

/// 路由协议上下文(NOVA_V1 D4;FERRUM_V1 D3 改判):活跃路由 × 活跃物理模型
/// → 渠道的二元组 `(virtual_model_id, protocols)`,供 invoker 按驱动有效集
/// (manifest ∩ 连接协议集)派生 `/v1/models` 的 supported_protocols。
/// 与 list_routes_with_target 同属 routes 桥接读模型(C17 豁免面单文件纪律)。
///
/// OSMIUM_V1 D11:谓词含 `c.is_active = 1` —— 三张表的启停旗标必须**同尺**,
/// 否则「唯一承载渠道已停用」的模型仍被 advertise 出协议集,调用时才撞 `model_inactive`
/// ( advertise 与 callable 分两本账 = 业主所见「列表里有、调用不通」的那一类)。
pub async fn list_route_protocol_context(
    pool: &sqlx::SqlitePool,
) -> Result<Vec<(i64, String, String)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT r.virtual_model_id, pi.driver_name, c.protocols \
         FROM virtual_model_routes r \
         JOIN physical_models pm ON pm.id = r.physical_model_id \
         JOIN channels c ON c.id = pm.channel_id \
         JOIN provider_instances pi ON pi.channel_id = c.id \
         WHERE r.is_active = 1 AND pm.is_active = 1 AND c.is_active = 1 \
         ORDER BY r.virtual_model_id, pi.driver_name, c.protocols",
    )
    .fetch_all(pool)
    .await
}

/// PINNACLE_V1 D8:引用指定物理模型的平台模型集(级联清单;C18 桥接读模型
/// 豁免面仅限本文件)。Executor 泛型(PRISM D9 同型):预检读走 pool、
/// `delete_cascade` 事务传 `&mut tx`,读写同序无竞态。
pub async fn virtual_models_for_physical<'e, E>(
    exec: E,
    physical_model_id: i64,
) -> Result<Vec<(i64, String)>, sqlx::Error>
where
    E: sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    sqlx::query_as(
        "SELECT DISTINCT vm.id, vm.name \
         FROM virtual_model_routes r JOIN virtual_models vm ON vm.id = r.virtual_model_id \
         WHERE r.physical_model_id = ? \
         ORDER BY vm.name COLLATE NOCASE, vm.id",
    )
    .bind(physical_model_id)
    .fetch_all(exec)
    .await
}

/// CREST_V1 D2:引用指定物理模型的路由腿数(级联预检计数;C18 桥接豁免面同文件)。
pub async fn count_routes_for_physical(
    pool: &sqlx::SqlitePool,
    physical_model_id: i64,
) -> Result<u64, sqlx::Error> {
    Ok(sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM virtual_model_routes WHERE physical_model_id = ?",
    )
    .bind(physical_model_id)
    .fetch_one(pool)
    .await? as u64)
}

/// WO-126 令⑥:rollup 窗口延迟/吞吐聚合(单源 = `usage_rollup_hourly
/// .latency_ms_total`,迁移 158;零 detail 扫描 —— 1C1G 预算纪律,WO-123 N-8 同律)。
/// 出参 = vm → (成功调用数, Σlatency_ms, Σcompletion_tokens);仅成功消费行
/// (status=1)入算 —— 失败行耗时对「延迟/吞吐」无意义。
pub async fn catalog_latency_stats(
    pool: &sqlx::SqlitePool,
    since_ts: i64,
) -> sqlx::Result<std::collections::HashMap<i64, (i64, i64, i64)>> {
    let rows: Vec<(i64, i64, i64, i64)> = sqlx::query_as(
        "SELECT virtual_model_id, SUM(calls), SUM(latency_ms_total), SUM(completion_tokens) \
         FROM usage_call_rollup_hourly \
         WHERE hour_ts >= ?1 AND status = 1 AND virtual_model_id != 0 \
           \
         GROUP BY virtual_model_id",
    )
    .bind(since_ts)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(vm, calls, latency, completion)| (vm, (calls, latency, completion)))
        .collect())
}

// ─── CADMIUM_V1 R2(V140):**可服务性谓词单源** ──────────────────────────────
// 病灶:目录(`/v1/models`)只过滤 `virtual_models.is_active`
// (旧计划挂靠过滤,已随订阅退役),调用期候选过滤在
// `router::invoker` 的候选循环里 —— 两本账。于是「活跃、在计划内、零活跃腿」
// 的平台模型被广告出去而必然 503(生产 vm 8 `qwen3.8-flash`:7 天 17 次
// `no_physical_models_routed`,全部来自目录里躺着的一个死条目)。正面撞自订
// 不变量 V16「目录可见集与调用授权集是同一个集合」。
// 这里给出**唯一**谓词,两个投影(全集 / 单 id 存在性)由它派生 ⇒ 目录与调用
// 不可能再各写一份尺。启停三旗标同尺纪律沿用 OSMIUM_V1 D11(见
// `list_route_protocol_context` 的注记)。
const ROUTABLE_WHERE: &str = "FROM virtual_model_routes r \
     JOIN physical_models pm ON pm.id = r.physical_model_id \
     JOIN channels c ON c.id = pm.channel_id \
     JOIN provider_instances pi ON pi.channel_id = c.id \
     WHERE r.is_active = 1 AND pm.is_active = 1 AND c.is_active = 1 \
       AND NOT EXISTS (SELECT 1 FROM virtual_model_route_health rh \
                       WHERE rh.route_id = r.id \
                         AND (rh.state = 'retired' \
                              OR (rh.state IN ('cooling','open') AND rh.cooldown_until > CAST(strftime('%s','now') AS INTEGER)))) \
       AND (NOT EXISTS (SELECT 1 FROM channel_credentials cc WHERE cc.channel_id = c.id) \
            OR EXISTS (SELECT 1 FROM channel_credentials cc \
                       LEFT JOIN provider_credential_health ch ON ch.credential_id = cc.id \
                       WHERE cc.channel_id = c.id AND cc.is_active = 1 \
                         AND (cc.expires_at IS NULL OR cc.expires_at > CAST(strftime('%s','now') AS INTEGER)) \
                         AND (ch.state IS NULL OR ch.state != 'retired')))";
// C5 ghost-audit 收口注记(WO-111 G14,令㉒):`JOIN provider_instances` = 行存在性
// 同尺(agnes 幽灵形态「渠道在而实例行缺」目录侧剔除);迁移 153 起实例启停态住
// 渠道镜像(`c.is_active`),pi 行无启停位;调用侧同尺闸 = `db::provider_instances::
// channel_instance_bound`。
// UNBIOCTIUM 令⑨⑫⑬:实例开放性(is_public)不入本谓词、不入任何目录/撮合面
// —— 平台模型对用户负责,跨层感知禁令;实例开放性只管实例发现与凭证提交。

/// 此刻**至少有一条活跃腿**的平台模型 id 集(路由 → 目录的唯一判据源)。
///
/// CADMIUM_V1 R2 的实施取舍:调用期**不**再查这一判据 —— 候选循环本来就能给出
/// **更精确的两码**(无活跃路由行 = `no_physical_models_routed`;路由在位而承载
/// 模型/渠道全停用 = `model_inactive`)。集合侧需要的是一个布尔结论(列不列),
/// 调用侧需要的是归因精度,两者吃同一条 `ROUTABLE_WHERE` 谓词、各取所需,
/// 而不是把「能否服务」在两处各写一遍尺。
/// CADMIUM_V1 R9(AC-15 / V-009):哪几个 Offer 会因这次停用而**失去最后一条可服务腿**?
///
/// 复用 [`ROUTABLE_WHERE`] 同一判据(路由行 ∧ 上游模型 ∧ 渠道三者启停)—— 目录侧
/// 已按它剔除死广告(V140),写侧必须按同一把尺拦人,否则「目录不说谎」是靠
/// 管理员不小心造成的。返回受影响平台模型名(空 = 安全)。
///
/// `exclude` = 本次要停用/删除的对象;`vm_of` 只取其当前活跃路由所属的 Offer。
pub async fn offers_losing_last_leg(
    pool: &sqlx::SqlitePool,
    exclude: LegChange,
) -> Result<Vec<String>, sqlx::Error> {
    let (col, id) = match exclude {
        LegChange::Route(v) => ("r.id", v),
        LegChange::PhysicalModel(v) => ("r.physical_model_id", v),
        LegChange::Channel(v) => ("pm.channel_id", v),
    };
    let sql = format!(
        "SELECT vm.name \
         FROM (SELECT DISTINCT r.virtual_model_id AS vm \
               FROM virtual_model_routes r \
                 JOIN physical_models pm ON pm.id = r.physical_model_id \
               WHERE {col} = ?1 AND r.is_active = 1) x \
         JOIN virtual_models vm ON vm.id = x.vm \
         WHERE NOT EXISTS ( \
             SELECT 1 {} AND r.virtual_model_id = x.vm AND {col} <> ?1 \
         ) \
         ORDER BY vm.name COLLATE NOCASE",
        ROUTABLE_WHERE
    );
    sqlx::query_scalar::<_, String>(&sql)
        .bind(id)
        .fetch_all(pool)
        .await
}

/// 守卫入参:被停用/删除的对象层级(CADMIUM_V1 R9)。
pub enum LegChange {
    Route(i64),
    PhysicalModel(i64),
    Channel(i64),
}

/// CADMIUM_V1 R9 的批量面:一次停用/删除**多条**腿时,必须以集合为单位判断
/// 「是否仍有其它可服务腿」——逐条判断会把同批其它腿当成幸存者,从而漏报。
pub async fn offers_losing_last_leg_routes(
    pool: &sqlx::SqlitePool,
    route_ids: &[i64],
) -> Result<Vec<String>, sqlx::Error> {
    if route_ids.is_empty() {
        return Ok(Vec::new());
    }
    let marks = vec!["?"; route_ids.len()].join(",");
    let sql = format!(
        "SELECT vm.name \
         FROM (SELECT DISTINCT r.virtual_model_id AS vm \
               FROM virtual_model_routes r \
               WHERE r.id IN ({marks}) AND r.is_active = 1) x \
         JOIN virtual_models vm ON vm.id = x.vm \
         WHERE NOT EXISTS ( \
             SELECT 1 {ROUTABLE_WHERE} AND r.virtual_model_id = x.vm \
             AND r.id NOT IN ({marks}) \
         ) \
         ORDER BY vm.name COLLATE NOCASE"
    );
    let mut q = sqlx::query_scalar::<_, String>(&sql);
    for id in route_ids {
        q = q.bind(id);
    }
    for id in route_ids {
        q = q.bind(id);
    }
    q.fetch_all(pool).await
}

pub async fn routable_virtual_model_ids(
    pool: &sqlx::SqlitePool,
) -> Result<std::collections::BTreeSet<i64>, sqlx::Error> {
    let rows = sqlx::query_scalar::<_, i64>(&format!(
        "SELECT DISTINCT r.virtual_model_id {}",
        ROUTABLE_WHERE
    ))
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().collect())
}

/// 每平台模型**登记的路由行总数** —— 可用率的分母(GERMANIUM_V1 D5 / V161)。
///
/// 刻意**不含任何启停条件**:启停判据的唯一住址是 [`ROUTABLE_WHERE`]
/// (臂 `CD-14c` 禁手写副本),这里只数「这个 Offer 挂了几条腿」。
/// 分子分母相加即 `N/M 腿可服务`,两个数都出自同一张表的两次聚合,零 JOIN 副本。
pub async fn registered_leg_counts(
    pool: &sqlx::SqlitePool,
) -> Result<std::collections::HashMap<i64, i64>, sqlx::Error> {
    let rows: Vec<(i64, i64)> = sqlx::query_as(
        "SELECT virtual_model_id, COUNT(*) FROM virtual_model_routes \
         GROUP BY virtual_model_id",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().collect())
}

/// 每平台模型**此刻可服务腿数**(CADMIUM_V1 R9b,AC-17 的运营面)。
///
/// 消费方 = 管理台平台模型列表:可服务腿 < 2 时「分流策略 + 权重」是死配置
/// (单候选无 failover 可言,权重无分布对象),列表行据此显「failover 未生效」
/// 徽标 —— 让「权重 75/25 却只有一条腿」的死配置对管理员可见,而不是等生产
/// 流量去验证。判据 = [`ROUTABLE_WHERE`] 同源(V140 一谓词的第三个消费点,
/// 禁在手写启停条件上另起一份);不在清单上的模型 = 0 腿(消费方兜底)。
pub async fn routable_leg_counts(
    pool: &sqlx::SqlitePool,
) -> Result<std::collections::HashMap<i64, i64>, sqlx::Error> {
    let rows: Vec<(i64, i64)> = sqlx::query_as(&format!(
        "SELECT r.virtual_model_id, COUNT(*) {} GROUP BY r.virtual_model_id",
        ROUTABLE_WHERE
    ))
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().collect())
}

/// Model queues affected by an instance config change; keep the domain bridge here.
pub async fn virtual_models_for_instance(
    pool: &sqlx::SqlitePool,
    instance_id: i64,
) -> Result<Vec<i64>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT DISTINCT r.virtual_model_id \
         FROM virtual_model_routes r \
         JOIN physical_models pm ON pm.id = r.physical_model_id \
         JOIN provider_instances pi ON pi.channel_id = pm.channel_id \
         WHERE pi.id = ?",
    )
    .bind(instance_id)
    .fetch_all(pool)
    .await
}
