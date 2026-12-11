//! 路由策略注册表 / 归因规则 / 决策链仓储(PRASEODYMIUM_V1 D1/D6/D7;迁移 072)。
//!
//! * `routing_policies`(ADR-P1):策略注册表行 —— kind + params_json;平台模型
//!   (`virtual_models.routing_policy_id`)与渠道(`channels.attempt_policy_id`)
//!   经外键挂靠。NULL = 跟随旧形态(绞杀者并行期,ADR-P8)。
//! * `error_rules`(ADR-P3):声明式归因规则行 —— priority 升序首命中;命中计数
//!   = 观测位。表清空 + 总闸关 = 通用分类器全量接管(回滚位)。
//! * `routing_decisions`(ADR-P6):决策链落账行(与计费行分离);request_id
//!   回放维度。批量异步写(`record_decisions`),管理端按 request_id 回放。

use sqlx::{Sqlite, SqlitePool, Transaction};

use crate::db::now_epoch;

// ─── routing_policies(ADR-P1)────────────────────────────────────────────────

#[derive(Debug, Clone, sqlx::FromRow, serde::Serialize)]
pub struct RoutingPolicyRow {
    pub id: i64,
    pub name: String,
    pub kind: String,
    pub params_json: String,
    pub is_active: i64,
    pub created_at: i64,
}

pub async fn list_policies(pool: &SqlitePool) -> Result<Vec<RoutingPolicyRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, name, kind, params_json, is_active, created_at \
         FROM routing_policies ORDER BY id ASC",
    )
    .fetch_all(pool)
    .await
}

pub async fn find_policy(
    pool: &SqlitePool,
    id: i64,
) -> Result<Option<RoutingPolicyRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, name, kind, params_json, is_active, created_at \
         FROM routing_policies WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
}

pub async fn create_policy(
    pool: &SqlitePool,
    name: &str,
    kind: &str,
    params_json: &str,
    is_active: bool,
) -> Result<RoutingPolicyRow, sqlx::Error> {
    let row: RoutingPolicyRow = sqlx::query_as(
        "INSERT INTO routing_policies (name, kind, params_json, is_active, created_at) \
         VALUES (?, ?, ?, ?, ?) RETURNING id, name, kind, params_json, is_active, created_at",
    )
    .bind(name)
    .bind(kind)
    .bind(params_json)
    .bind(crate::db::b2i(is_active))
    .bind(now_epoch())
    .fetch_one(pool)
    .await?;
    Ok(row)
}

#[derive(Debug, Default)]
pub struct PolicyPatch {
    pub name: Option<String>,
    pub kind: Option<String>,
    pub params_json: Option<String>,
    pub is_active: Option<bool>,
}

pub async fn update_policy(
    pool: &SqlitePool,
    id: i64,
    patch: PolicyPatch,
) -> Result<Option<RoutingPolicyRow>, sqlx::Error> {
    let existing = find_policy(pool, id).await?;
    let Some(e) = existing else {
        return Ok(None);
    };
    let name = patch.name.as_deref().unwrap_or(&e.name);
    let kind = patch.kind.as_deref().unwrap_or(&e.kind);
    let params_json = patch.params_json.as_deref().unwrap_or(&e.params_json);
    let is_active = patch.is_active.unwrap_or(e.is_active != 0);
    sqlx::query_as(
        "UPDATE routing_policies SET name = ?, kind = ?, params_json = ?, is_active = ? \
         WHERE id = ? RETURNING id, name, kind, params_json, is_active, created_at",
    )
    .bind(name)
    .bind(kind)
    .bind(params_json)
    .bind(crate::db::b2i(is_active))
    .bind(id)
    .fetch_optional(pool)
    .await
}

pub async fn delete_policy(pool: &SqlitePool, id: i64) -> Result<u64, sqlx::Error> {
    let r = sqlx::query("DELETE FROM routing_policies WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(r.rows_affected())
}

/// 解析平台模型生效的路由策略 kind(绞杀者判定单点):
/// 新体系开 + 模型挂了活跃策略行 ⇒ 该行 kind;否则回落旧列(现状语义)。
/// 未知 kind / 停用行 / 读库失败一律回落旧列 —— 决策面永不因观测面故障不可用。
pub async fn resolve_route_kind(
    pool: &SqlitePool,
    routing_policy_id: Option<i64>,
    legacy_strategy: &str,
) -> String {
    if let Some(pid) = routing_policy_id {
        if let Ok(Some(row)) = find_policy(pool, pid).await {
            if row.is_active != 0 {
                return row.kind;
            }
        }
    }
    legacy_strategy.to_string()
}

// ─── error_rules(ADR-P3)──────────────────────────────────────────────────────

#[derive(Debug, Clone, sqlx::FromRow, serde::Serialize)]
pub struct ErrorRuleRow {
    pub id: i64,
    pub name: String,
    pub priority: i64,
    pub match_status: Option<i64>,
    pub match_code: Option<String>,
    pub match_keyword: Option<String>,
    pub failure_class: String,
    /// HYDRARGYUM_V1 D6d(令③ / 审计 V-009/V-015):命中即把上游原码**归一**为该稳定码
    /// (`None`/空 = 不改写 —— 列可空即回滚位)。
    pub stable_code: Option<String>,
    /// 命中即覆盖客户端**语义位**文案(`None`/空 = 用平台渲染轨)。
    pub message_override: Option<String>,
    /// `0` = 该错误对客户端只出通用文案且丢弃上游原文(台账不受影响);`None`/1 = 现行为。
    pub client_visible: Option<i64>,
    pub is_active: i64,
    pub hit_count: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

/// 全量规则行(priority 升序 = 匹配先序;D6 优先级拖拽语义同 client_whitelist)。
pub async fn list_error_rules(pool: &SqlitePool) -> Result<Vec<ErrorRuleRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, name, priority, match_status, match_code, match_keyword, \
         failure_class, stable_code, message_override, client_visible, \
         is_active, hit_count, created_at, updated_at \
         FROM error_rules ORDER BY priority, id",
    )
    .fetch_all(pool)
    .await
}

/// 匹配期活跃规则行(调用期热路径;priority,id 序)。
pub async fn active_error_rules(pool: &SqlitePool) -> Result<Vec<ErrorRuleRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, name, priority, match_status, match_code, match_keyword, \
         failure_class, stable_code, message_override, client_visible, \
         is_active, hit_count, created_at, updated_at \
         FROM error_rules WHERE is_active = 1 ORDER BY priority, id",
    )
    .fetch_all(pool)
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn create_error_rule(
    pool: &SqlitePool,
    name: &str,
    priority: i64,
    match_status: Option<i64>,
    match_code: Option<&str>,
    match_keyword: Option<&str>,
    failure_class: &str,
    is_active: bool,
    stable_code: Option<&str>,
    message_override: Option<&str>,
    client_visible: Option<bool>,
) -> Result<ErrorRuleRow, sqlx::Error> {
    let now = now_epoch();
    sqlx::query_as(
        "INSERT INTO error_rules (name, priority, match_status, match_code, match_keyword, \
         failure_class, stable_code, message_override, client_visible, is_active, hit_count, \
         created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0, ?, ?) \
         RETURNING id, name, priority, match_status, match_code, match_keyword, \
         failure_class, stable_code, message_override, client_visible, \
         is_active, hit_count, created_at, updated_at",
    )
    .bind(name)
    .bind(priority)
    .bind(match_status)
    .bind(match_code)
    .bind(match_keyword)
    .bind(failure_class)
    .bind(stable_code)
    .bind(message_override)
    .bind(client_visible.map(crate::db::b2i))
    .bind(crate::db::b2i(is_active))
    .bind(now)
    .bind(now)
    .fetch_one(pool)
    .await
}

#[derive(Debug, Default)]
pub struct ErrorRulePatch {
    pub name: Option<String>,
    pub priority: Option<i64>,
    pub match_status: Option<Option<i64>>,
    /// `None` = 保留;`Some(None)` = 清除;`Some(Some(v))` = 覆写。
    pub match_code: Option<Option<String>>,
    pub match_keyword: Option<Option<String>>,
    pub failure_class: Option<String>,
    /// D6d 三输出列:同 `match_code` 语义(保留 / 清除 / 覆写)。
    pub stable_code: Option<Option<String>>,
    pub message_override: Option<Option<String>>,
    pub client_visible: Option<Option<bool>>,
    pub is_active: Option<bool>,
}

pub async fn update_error_rule(
    pool: &SqlitePool,
    id: i64,
    patch: ErrorRulePatch,
) -> Result<Option<ErrorRuleRow>, sqlx::Error> {
    let existing: Option<ErrorRuleRow> = sqlx::query_as(
        "SELECT id, name, priority, match_status, match_code, match_keyword, \
         failure_class, stable_code, message_override, client_visible, \
         is_active, hit_count, created_at, updated_at FROM error_rules WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?;
    let Some(e) = existing else {
        return Ok(None);
    };
    let name = patch.name.as_deref().unwrap_or(&e.name);
    let priority = patch.priority.unwrap_or(e.priority);
    let match_status = patch.match_status.unwrap_or(e.match_status);
    let match_code = patch.match_code.unwrap_or(e.match_code.clone());
    let match_keyword = patch.match_keyword.unwrap_or(e.match_keyword.clone());
    let failure_class = patch.failure_class.as_deref().unwrap_or(&e.failure_class);
    let stable_code = patch.stable_code.unwrap_or(e.stable_code.clone());
    let message_override = patch.message_override.unwrap_or(e.message_override.clone());
    let client_visible = patch
        .client_visible
        .unwrap_or(e.client_visible.map(|v| v != 0));
    let is_active = patch.is_active.unwrap_or(e.is_active != 0);
    sqlx::query_as(
        "UPDATE error_rules SET name = ?, priority = ?, match_status = ?, match_code = ?, \
         match_keyword = ?, failure_class = ?, stable_code = ?, message_override = ?, \
         client_visible = ?, is_active = ?, updated_at = ? WHERE id = ? \
         RETURNING id, name, priority, match_status, match_code, match_keyword, \
         failure_class, stable_code, message_override, client_visible, \
         is_active, hit_count, created_at, updated_at",
    )
    .bind(name)
    .bind(priority)
    .bind(match_status)
    .bind(match_code)
    .bind(match_keyword)
    .bind(failure_class)
    .bind(stable_code)
    .bind(message_override)
    .bind(client_visible.map(crate::db::b2i))
    .bind(crate::db::b2i(is_active))
    .bind(now_epoch())
    .bind(id)
    .fetch_optional(pool)
    .await
}

pub async fn delete_error_rule(pool: &SqlitePool, id: i64) -> Result<u64, sqlx::Error> {
    let r = sqlx::query("DELETE FROM error_rules WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(r.rows_affected())
}

// ─── 错误规则命中计数:进程内聚合 + 单条 set-based 合并写(NEPTUNIUM_V1 D10c)───
//
// 旧形(审计 S-03):三处调用点各写一枚 `tokio::spawn(bump_error_rule_hit(..))`
// = **每命中一枚无界 spawn + 一次独立写**(`UPDATE … WHERE id = ?`,隐式事务)
// ⇒ 写窗口数 = f(请求数)。上游故障风暴(正是 NAS 现网形态)下每条失败请求都
// 贡献一次排他写,与读路径抢同一把写锁。
//
// 现形:**写窗口数 = f(时间)**。命中落进程内计数表(纯内存、零 await、零 spawn),
// 由既有维护闸按固定间隔合并成**一条** set-based UPDATE。整条链有界:
//   * 计数表容量 = [`HIT_AGGREGATE_CAPACITY`](超出即丢弃并计 `dropped`,不无界增长);
//   * flush 失败**不 panic** —— 增量回灌计数表(仍受容量约束),下一闸重试;
//   * 进程退出前由组合根显式 flush 一次(`bootstrap` 的 `serve` 收尾),已计数不丢。

/// 在途计数表容量上限(规则 id 枚数;超出即丢 + 计 `dropped`)。
///
/// 取值理由:`error_rules` 是人工治理面(十位级),一个 flush 间隔内命中的
/// **不同**规则远小于此;上限只用来把「病态输入 ⇒ 无界内存」这条路封死。
/// 单条 flush 语句的绑定数 = 3 × 上限(768)仍低于 SQLite 传统变量上限 999。
pub const HIT_AGGREGATE_CAPACITY: usize = 256;

/// 进程内命中计数聚合器(纯内存;`Arc` 共享,读侧零 await ⇒ 无锁等待面)。
#[derive(Debug)]
pub struct ErrorRuleHitAggregator {
    pending: parking_lot::Mutex<std::collections::HashMap<i64, u64>>,
    capacity: usize,
    /// 因容量上限被丢弃的命中数(观测位;>0 即告警面)。
    dropped: std::sync::atomic::AtomicU64,
}

impl ErrorRuleHitAggregator {
    pub fn new(capacity: usize) -> Self {
        Self {
            pending: parking_lot::Mutex::new(std::collections::HashMap::new()),
            capacity: capacity.max(1),
            dropped: std::sync::atomic::AtomicU64::new(0),
        }
    }

    /// 记一次命中(纯内存;**不落库、不 spawn**)。返回是否入账(容量满 ⇒ false)。
    pub fn record(&self, rule_id: i64) -> bool {
        let mut g = self.pending.lock();
        if let Some(n) = g.get_mut(&rule_id) {
            *n += 1;
            return true;
        }
        if g.len() >= self.capacity {
            self.dropped
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            return false;
        }
        g.insert(rule_id, 1);
        true
    }

    /// 取走全部待写增量(取走即清空 ⇒ flush 是唯一消费者;id 升序 = 语句确定)。
    pub fn take_pending(&self) -> Vec<(i64, u64)> {
        let mut g = self.pending.lock();
        let mut out: Vec<(i64, u64)> = g.drain().collect();
        out.sort_unstable_by_key(|(id, _)| *id);
        out
    }

    /// flush 失败回灌(计数不丢;仍受容量上限约束)。
    pub fn merge_back(&self, items: Vec<(i64, u64)>) {
        let mut g = self.pending.lock();
        for (id, delta) in items {
            if let Some(n) = g.get_mut(&id) {
                *n += delta;
            } else if g.len() < self.capacity {
                g.insert(id, delta);
            } else {
                self.dropped
                    .fetch_add(delta, std::sync::atomic::Ordering::Relaxed);
            }
        }
    }

    /// 在途 id 数(容量判据/测试用)。
    pub fn pending_len(&self) -> usize {
        self.pending.lock().len()
    }

    /// 容量溢出丢弃的命中数(观测位)。
    pub fn dropped(&self) -> u64 {
        self.dropped.load(std::sync::atomic::Ordering::Relaxed)
    }
}

/// 进程级聚合器(唯一实例;`OnceLock` 幂等)。
static GLOBAL_HITS: std::sync::OnceLock<std::sync::Arc<ErrorRuleHitAggregator>> =
    std::sync::OnceLock::new();

fn global_hits() -> &'static std::sync::Arc<ErrorRuleHitAggregator> {
    GLOBAL_HITS
        .get_or_init(|| std::sync::Arc::new(ErrorRuleHitAggregator::new(HIT_AGGREGATE_CAPACITY)))
}

/// 记一次错误规则命中 —— **请求路径唯一入口**(旧 `bump_error_rule_hit` 的直写
/// 路径已物理退役):纯内存、零 await、零 spawn;落库由 [`flush_error_rule_hits`]
/// 按固定间隔合并完成。
pub fn record_error_rule_hit(rule_id: i64) -> bool {
    global_hits().record(rule_id)
}

/// 合并写回(维护闸与退出收尾共用):**一条** set-based UPDATE 覆盖全部待写增量。
///
/// 失败即回灌(计数不丢)、不 panic;返回受影响行数(0 = 无待写增量或规则已被删)。
pub async fn flush_error_rule_hits(pool: &SqlitePool) -> Result<usize, sqlx::Error> {
    flush_hits(pool, global_hits()).await
}

/// flush 主体(可注入聚合器实例 ⇒ 测试零全局态)。
async fn flush_hits(pool: &SqlitePool, agg: &ErrorRuleHitAggregator) -> Result<usize, sqlx::Error> {
    let pending = agg.take_pending();
    if pending.is_empty() {
        return Ok(0);
    }
    match hit_update_query(&pending).build().execute(pool).await {
        Ok(r) => Ok(r.rows_affected() as usize),
        Err(e) => {
            // 回灌 = 「flush 失败不丢已计数」;容量上限保证回灌不无界。
            agg.merge_back(pending);
            Err(e)
        }
    }
}

/// 单条 set-based UPDATE 构造:逐 id 增量用 `CASE id WHEN … THEN …` 表达,
/// 行集用 `IN (…)` 收窄 —— **一条语句、一次写锁窗口**,与 id 枚数无关地保持 1。
fn hit_update_query(pending: &[(i64, u64)]) -> sqlx::QueryBuilder<'_, Sqlite> {
    let mut qb =
        sqlx::QueryBuilder::<Sqlite>::new("UPDATE error_rules SET hit_count = hit_count + CASE id");
    for (id, delta) in pending {
        qb.push(" WHEN ").push_bind(*id).push(" THEN ");
        qb.push_bind(*delta as i64);
    }
    qb.push(" END WHERE id IN (");
    let mut sep = qb.separated(", ");
    for (id, _) in pending {
        sep.push_bind(*id);
    }
    sep.push_unseparated(")");
    qb
}

/// 优先级重排(拖拽语义;整表按给定 id 序赋 priority = 下标 × 10)。
/// 一条 set-based UPDATE(PLUMBUM_V1 D5:逐行不同值 ⇒ 临时映射表 + 单条
/// `UPDATE`;行集与入参不符 = 部分重排,不报错 —— 与 client_whitelist restore
/// 同律,顺序是软事实)。
pub async fn reorder_error_rules(
    pool: &SqlitePool,
    ordered_ids: &[i64],
) -> Result<(), sqlx::Error> {
    let mut tx: Transaction<'_, Sqlite> = pool.begin_with("BEGIN IMMEDIATE").await?;
    if ordered_ids.is_empty() {
        return tx.commit().await;
    }
    let now = now_epoch();
    sqlx::query("DROP TABLE IF EXISTS temp._er_reorder_map")
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "CREATE TEMP TABLE _er_reorder_map (rule_id INTEGER PRIMARY KEY, prio INTEGER NOT NULL)",
    )
    .execute(&mut *tx)
    .await?;
    let mut qb = sqlx::QueryBuilder::<sqlx::Sqlite>::new(
        "INSERT INTO temp._er_reorder_map (rule_id, prio) ",
    );
    qb.push_values(ordered_ids.iter().enumerate(), |mut b, (i, id)| {
        b.push_bind(*id).push_bind((i as i64) * 10);
    });
    qb.build().execute(&mut *tx).await?;
    sqlx::query(
        "UPDATE error_rules \
         SET priority = (SELECT prio FROM temp._er_reorder_map WHERE rule_id = error_rules.id), \
             updated_at = ? \
         WHERE id IN (SELECT rule_id FROM temp._er_reorder_map)",
    )
    .bind(now)
    .execute(&mut *tx)
    .await?;
    tx.commit().await
}

// ─── routing_decisions(ADR-P6)────────────────────────────────────────────────

/// 决策链落账行(组合根 DecisionSink 适配器的写面;批量异步)。
#[derive(Debug, Clone, sqlx::FromRow, serde::Serialize)]
pub struct DecisionRow {
    pub id: i64,
    pub request_id: String,
    pub virtual_model_id: Option<i64>,
    pub layer: Option<String>,
    pub route_id: Option<i64>,
    pub channel_id: Option<i64>,
    pub endpoint_id: Option<i64>,
    pub credential_id: Option<i64>,
    pub action: Option<String>,
    pub failure_class: Option<String>,
    pub rule_id: Option<i64>,
    pub detail: Option<String>,
    pub elapsed_ms: Option<i64>,
    pub created_at: i64,
}

/// 批量落账(DecisionSink 适配器消费;单事务,失败静默 —— 观测面零反压)。
pub async fn record_decisions(
    pool: &SqlitePool,
    rows: &[crate::router::decision::DecisionRowInput],
) {
    let Ok(mut tx) = pool.begin_with("BEGIN IMMEDIATE").await else {
        return;
    };
    for r in rows {
        let _ = sqlx::query(
            "INSERT INTO routing_decisions (request_id, virtual_model_id, layer, route_id, \
             channel_id, endpoint_id, credential_id, action, failure_class, rule_id, detail, \
             elapsed_ms, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&r.request_id)
        .bind(r.virtual_model_id)
        .bind(r.layer.clone())
        .bind(r.route_id)
        .bind(r.channel_id)
        .bind(r.endpoint_id)
        .bind(r.credential_id)
        .bind(r.action.clone())
        .bind(&r.failure_class)
        .bind(r.rule_id)
        .bind(&r.detail)
        .bind(r.elapsed_ms)
        .bind(r.created_at)
        .execute(&mut *tx)
        .await
        .map_err(|e| tracing::warn!(error = %e, "routing_decisions insert failed"))
        .ok();
    }
    if let Err(e) = tx.commit().await {
        tracing::warn!(error = %e, "routing_decisions batch commit failed");
    }
}

/// 按 request_id 回放(AC-RG6;id 序 = 决策时序)。
pub async fn decisions_for_request(
    pool: &SqlitePool,
    request_id: &str,
) -> Result<Vec<DecisionRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, request_id, virtual_model_id, layer, route_id, channel_id, endpoint_id, \
         credential_id, action, failure_class, rule_id, detail, elapsed_ms, created_at \
         FROM routing_decisions WHERE request_id = ? ORDER BY id ASC",
    )
    .bind(request_id)
    .fetch_all(pool)
    .await
}

/// 近期决策(管理端列表;created_at 降序)。
pub async fn recent_decisions(
    pool: &SqlitePool,
    limit: i64,
) -> Result<Vec<DecisionRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, request_id, virtual_model_id, layer, route_id, channel_id, endpoint_id, \
         credential_id, action, failure_class, rule_id, detail, elapsed_ms, created_at \
         FROM routing_decisions ORDER BY id DESC LIMIT ?",
    )
    .bind(limit)
    .fetch_all(pool)
    .await
}

/// 路由决策保留期单源(§9 Q3:缺省 30 天;UNPENTENNIUM D6 接线维护闸同读)。
pub const DECISIONS_RETAIN_SECS: i64 = 30 * 86_400;

/// 保留期清理(§9 Q3:缺省 30 天;管理运维路径消费)。
pub async fn prune_decisions_older_than(
    pool: &SqlitePool,
    cutoff_epoch: i64,
) -> Result<u64, sqlx::Error> {
    let r = sqlx::query("DELETE FROM routing_decisions WHERE created_at < ?")
        .bind(cutoff_epoch)
        .execute(pool)
        .await?;
    Ok(r.rows_affected())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    async fn test_pool() -> SqlitePool {
        let (pool, _dir) = crate::tests_support::test_pool().await;
        std::mem::forget(_dir); // 连接池仍引用文件,测试进程内保活
        pool
    }

    #[tokio::test]
    async fn error_rules_crud_and_reorder() {
        let pool = test_pool().await;
        let r1 = create_error_rule(
            &pool,
            "quota-429",
            100,
            Some(429),
            None,
            None,
            "quota",
            true,
            None,
            None,
            None,
        )
        .await
        .unwrap();
        let r2 = create_error_rule(
            &pool,
            "balance-empty",
            200,
            None,
            None,
            Some("insufficient balance"),
            "credential",
            true,
            None,
            None,
            None,
        )
        .await
        .unwrap();
        assert!(r1.id < r2.id);
        // 优先级序
        let listed = list_error_rules(&pool).await.unwrap();
        assert_eq!(listed[0].id, r1.id);
        // 拖拽重排
        reorder_error_rules(&pool, &[r2.id, r1.id]).await.unwrap();
        let listed = list_error_rules(&pool).await.unwrap();
        assert_eq!(listed[0].id, r2.id, "重排后 r2 先行");
        // 命中计数(NEPTUNIUM_V1 D10c:进程内聚合 + 一次合并写;每请求直写退役)
        let agg = ErrorRuleHitAggregator::new(HIT_AGGREGATE_CAPACITY);
        assert!(agg.record(r1.id));
        assert_eq!(flush_hits(&pool, &agg).await.unwrap(), 1);
        let rows = list_error_rules(&pool).await.unwrap();
        let r1_after = rows.iter().find(|r| r.id == r1.id).unwrap();
        assert_eq!(r1_after.hit_count, 1);
        // 删除
        assert_eq!(delete_error_rule(&pool, r1.id).await.unwrap(), 1);
    }

    #[tokio::test]
    async fn decisions_write_and_replay() {
        let pool = test_pool().await;
        let rows = vec![
            crate::router::decision::DecisionRowInput {
                request_id: "req-1".into(),
                virtual_model_id: Some(1),
                layer: Some("route".into()),
                route_id: Some(11),
                channel_id: None,
                endpoint_id: None,
                credential_id: None,
                action: Some("advance".into()),
                failure_class: None,
                rule_id: None,
                detail: Some("cooled, yield".into()),
                elapsed_ms: None,
                created_at: now_epoch().epoch(),
            },
            crate::router::decision::DecisionRowInput {
                request_id: "req-1".into(),
                virtual_model_id: Some(1),
                layer: Some("attempt".into()),
                route_id: Some(11),
                channel_id: Some(2),
                endpoint_id: Some(3),
                credential_id: Some(4),
                action: Some("demote".into()),
                failure_class: Some("quota".into()),
                rule_id: Some(7),
                detail: None,
                elapsed_ms: Some(120),
                created_at: now_epoch().epoch(),
            },
        ];
        record_decisions(&pool, &rows).await;
        let replay = decisions_for_request(&pool, "req-1").await.unwrap();
        assert_eq!(replay.len(), 2, "AC-RG6 回放完整决策链");
        assert_eq!(replay[0].action.as_deref(), Some("advance"));
        assert_eq!(replay[1].rule_id, Some(7));
        let recent = recent_decisions(&pool, 10).await.unwrap();
        assert_eq!(recent.len(), 2);
        assert_eq!(
            prune_decisions_older_than(&pool, now_epoch().epoch() + 1000)
                .await
                .unwrap(),
            2
        );
    }

    async fn hit_count(pool: &SqlitePool, id: i64) -> i64 {
        sqlx::query_scalar("SELECT hit_count FROM error_rules WHERE id = ?")
            .bind(id)
            .fetch_one(pool)
            .await
            .unwrap()
    }

    async fn rule(pool: &SqlitePool, name: &str) -> ErrorRuleRow {
        create_error_rule(
            pool,
            name,
            10,
            Some(429),
            None,
            None,
            "upstream",
            true,
            None,
            None,
            None,
        )
        .await
        .unwrap()
    }

    /// **NEPTUNIUM_V1 D10c(AC-21 主判据)**:并行 N 次命中 ⇒ 库内零写;
    /// 一次 flush ⇒ `hit_count` 恰 +N(无丢失),且只一条语句。
    #[tokio::test]
    async fn hit_aggregation_flushes_once_without_loss() {
        const HITS: usize = 1024;
        const WORKERS: usize = 8;
        let pool = test_pool().await;
        let r = rule(&pool, "agg-429").await;
        let agg = Arc::new(ErrorRuleHitAggregator::new(HIT_AGGREGATE_CAPACITY));
        let mut workers = Vec::new();
        for _ in 0..WORKERS {
            let a = Arc::clone(&agg);
            let id = r.id;
            workers.push(tokio::spawn(async move {
                for _ in 0..HITS / WORKERS {
                    assert!(a.record(id), "容量上限内必入账");
                }
            }));
        }
        for w in workers {
            w.await.unwrap();
        }

        // ① 写窗口数 = f(时间) 而非 f(请求数):N 次命中后库内计数仍为 0
        assert_eq!(hit_count(&pool, r.id).await, 0);
        assert_eq!(agg.pending_len(), 1, "N 次命中聚合为 1 个 id");

        // ② 一次 flush ⇒ 恰 +N(一条 set-based UPDATE 命中 1 行)
        assert_eq!(flush_hits(&pool, &agg).await.unwrap(), 1);
        assert_eq!(hit_count(&pool, r.id).await, HITS as i64);

        // ③ 幂等:无待写增量 ⇒ 零语句零行,计数不变
        assert_eq!(flush_hits(&pool, &agg).await.unwrap(), 0);
        assert_eq!(hit_count(&pool, r.id).await, HITS as i64);
    }

    /// 逐 id 增量在**同一条语句**内各自正确(CASE 批量;行集收窄不失配)。
    #[tokio::test]
    async fn flush_writes_per_id_deltas_in_one_statement() {
        let pool = test_pool().await;
        let a = rule(&pool, "multi-a").await;
        let b = rule(&pool, "multi-b").await;
        let agg = ErrorRuleHitAggregator::new(HIT_AGGREGATE_CAPACITY);
        for _ in 0..3 {
            agg.record(a.id);
        }
        agg.record(b.id);
        // 已删规则:命中增量无害(WHERE id IN 收窄 ⇒ 零行,不报错)
        agg.record(999_999);

        assert_eq!(
            flush_hits(&pool, &agg).await.unwrap(),
            2,
            "两枚存活规则各一行"
        );
        assert_eq!(hit_count(&pool, a.id).await, 3);
        assert_eq!(hit_count(&pool, b.id).await, 1);
    }

    /// 结构判据:flush 恰为**一条** set-based UPDATE(逐 id 一份 delta),
    /// 而不是 N 条独立写(旧形 = 每请求一次写窗口)。
    #[test]
    fn hit_update_is_one_set_based_statement() {
        let pending = vec![(7i64, 3u64), (11, 1), (42, 9)];
        let qb = hit_update_query(&pending);
        let sql = qb.sql().to_string();
        assert_eq!(sql.matches("UPDATE error_rules").count(), 1, "{sql}");
        assert_eq!(sql.matches("WHEN").count(), pending.len(), "{sql}");
        assert_eq!(sql.matches("THEN").count(), pending.len(), "{sql}");
        assert!(sql.contains("hit_count = hit_count + CASE id"), "{sql}");
        assert!(sql.contains("WHERE id IN"), "{sql}");
    }

    /// 整条链有界:容量上限命中即丢弃并计数(不无界增长)。
    #[test]
    fn hit_aggregate_is_bounded() {
        let agg = ErrorRuleHitAggregator::new(4);
        for id in 0..4 {
            assert!(agg.record(id));
        }
        assert!(!agg.record(99), "超出容量必须丢弃而不是无界增长");
        assert_eq!(agg.pending_len(), 4, "在途 id 数受容量约束");
        assert_eq!(agg.dropped(), 1);
        // 已在表内的 id 仍可继续计数(丢的是新 id,不是已有计数)
        assert!(agg.record(0));
        assert_eq!(
            agg.take_pending()
                .iter()
                .find(|(id, _)| *id == 0)
                .unwrap()
                .1,
            2
        );
    }

    /// flush 失败**不 panic**且**不丢**已计数:回灌后在下一闸(好池)成功写回。
    #[tokio::test]
    async fn flush_failure_keeps_counts_and_never_panics() {
        let pool = test_pool().await;
        let r = rule(&pool, "retry-429").await;
        let agg = ErrorRuleHitAggregator::new(HIT_AGGREGATE_CAPACITY);
        for _ in 0..5 {
            agg.record(r.id);
        }
        // 空库(无 error_rules 表)⇒ 语句失败:必须返回 Err,而不是 panic
        let broken = SqlitePool::connect("sqlite::memory:").await.unwrap();
        assert!(flush_hits(&broken, &agg).await.is_err());
        assert_eq!(agg.pending_len(), 1, "失败增量必须回灌");
        // 好池上重试 ⇒ 5 次命中一次写回,零丢失
        assert_eq!(flush_hits(&pool, &agg).await.unwrap(), 1);
        assert_eq!(hit_count(&pool, r.id).await, 5);
    }
}
