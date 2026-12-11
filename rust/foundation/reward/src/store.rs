//! 奖励域存储(WO-162):任务 / 奖励项 / 领取 / 额度卡 / 消费审计。
//!
//! 不变量:
//! * 任务与奖励解耦 —— `reward_task_grants` 多对多;
//! * 任务/投放的领取频次 = `daily_limit`（None/0=终身一次，N>0=每日 N 次；
//!   投放 None 由 API 映射为“每日一次”），领取与发卡**同事务**；日窗由调用方
//!   按业务时区给出（`business_day_window`），域内不自算 UTC 日；
//! * 发卡快照 tokens/有效期/模型名(后续改奖励定义不影响已发卡);
//! * 额度卡状态派生(零状态列、零周期扫描);
//! * 消费以 `request_id` 幂等(UNIQUE),条件 UPDATE 保 `tokens_used <= tokens_total`;
//! * 本 crate 只碰自有表,零跨域 JOIN。

use std::collections::HashMap;

use sqlx::{Row, SqliteConnection, SqlitePool};

use crate::model::{card_status, RewardError};

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct RewardTaskRow {
    pub id: i64,
    pub code: String,
    pub title: String,
    pub description: String,
    /// WO-165 令⑦:UTC epoch 时间窗(None = 不限)。
    pub starts_at: Option<i64>,
    pub ends_at: Option<i64>,
    /// WO-164 令⑨:每人每 UTC 日限领份数(None/0 = 终身一次)。
    pub daily_limit: Option<i64>,
    /// 全局领取次数上限与单用户终身领取上限(None = 不限;0 写入时拒绝)。
    pub total_limit: Option<i64>,
    pub per_user_limit: Option<i64>,
    pub is_enabled: i64,
    pub deleted_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct RewardGateRow {
    pub id: i64,
    pub code: String,
    pub gate_kind: String,
    pub params: String,
    pub title: String,
    pub description: String,
    pub is_enabled: i64,
    pub deleted_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct RewardDropRow {
    pub id: i64,
    pub code: String,
    pub title: String,
    pub description: String,
    pub starts_at: Option<i64>,
    pub ends_at: Option<i64>,
    pub daily_limit: Option<i64>,
    pub total_limit: Option<i64>,
    pub per_user_limit: Option<i64>,
    pub is_enabled: i64,
    pub deleted_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct RewardItemRow {
    pub id: i64,
    pub code: String,
    pub item_kind: String,
    pub title: String,
    pub tokens: i64,
    pub valid_days: i64,
    /// WO-164 令⑨:库存总量(None = 不限)与已发放份数。
    pub stock_total: Option<i64>,
    pub stock_used: i64,
    pub is_enabled: i64,
    pub deleted_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct RewardClaimRow {
    pub id: i64,
    pub claim_uid: String,
    pub user_id: String,
    pub task_id: Option<i64>,
    pub drop_id: Option<i64>,
    pub evidence: String,
    pub claimed_at: i64,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct QuotaCardRow {
    pub id: i64,
    pub card_uid: String,
    pub user_id: String,
    pub item_id: Option<i64>,
    pub claim_id: Option<i64>,
    pub title: String,
    pub tokens_total: i64,
    pub tokens_used: i64,
    pub valid_from: i64,
    pub expires_at: Option<i64>,
    pub revoked_at: Option<i64>,
    pub created_at: i64,
}

impl QuotaCardRow {
    pub fn status(&self, now: i64) -> &'static str {
        card_status(
            self.tokens_used,
            self.tokens_total,
            self.expires_at,
            self.revoked_at,
            now,
        )
    }
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct QuotaCardUsageRow {
    pub id: i64,
    pub card_id: i64,
    pub request_id: String,
    pub virtual_model_id: i64,
    pub tokens: i64,
    pub covered_micros: i64,
    pub created_at: i64,
}

/// 发卡输入(宿主已解析模型名;crate 零模型域感知)。
#[derive(Debug, Clone)]
pub struct IssueItem {
    pub item_id: i64,
    pub title: String,
    pub tokens: i64,
    pub valid_days: i64,
    pub models: Vec<(i64, String)>,
}

#[derive(Debug, Clone)]
pub struct ClaimOutcome {
    pub claim_id: i64,
    pub claim_uid: String,
    pub cards: Vec<QuotaCardRow>,
}

/// 可用卡选择(先到期先出;同到期按 id)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CardPick {
    pub card_id: i64,
    pub remaining: i64,
}

const TASK_COLS: &str = "id, code, title, description, starts_at, ends_at, daily_limit, total_limit, per_user_limit, is_enabled, deleted_at, created_at, updated_at";
const GATE_COLS: &str = "id, code, gate_kind, params, title, description, is_enabled, deleted_at, created_at, updated_at";
const DROP_COLS: &str = "id, code, title, description, starts_at, ends_at, daily_limit, total_limit, per_user_limit, is_enabled, deleted_at, created_at, updated_at";
const ITEM_COLS: &str = "id, code, item_kind, title, tokens, valid_days, stock_total, stock_used, is_enabled, deleted_at, created_at, updated_at";
const CARD_COLS: &str = "id, card_uid, user_id, item_id, claim_id, title, tokens_total, tokens_used, valid_from, expires_at, revoked_at, created_at";

fn is_unique(e: &sqlx::Error) -> bool {
    matches!(e, sqlx::Error::Database(d) if d.is_unique_violation())
}

// ─── 任务 CRUD ───────────────────────────────────────────────────────────────

pub struct TaskUpsert<'a> {
    pub code: &'a str,
    /// WO-166 令③:任务只引用门槛集(条件域单源 = reward_gates)。
    pub gate_ids: &'a [i64],
    pub title: &'a str,
    pub description: &'a str,
    pub starts_at: Option<i64>,
    pub ends_at: Option<i64>,
    pub is_enabled: bool,
    pub daily_limit: Option<i64>,
    pub total_limit: Option<i64>,
    pub per_user_limit: Option<i64>,
    pub item_ids: &'a [i64],
    pub now: i64,
}

pub async fn create_task(pool: &SqlitePool, input: &TaskUpsert<'_>) -> Result<i64, RewardError> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO reward_tasks (code, title, description, starts_at, ends_at, daily_limit, total_limit, per_user_limit, is_enabled, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) RETURNING id",
    )
    .bind(input.code)
    .bind(input.title)
    .bind(input.description)
    .bind(input.starts_at)
    .bind(input.ends_at)
    .bind(input.daily_limit)
    .bind(input.total_limit)
    .bind(input.per_user_limit)
    .bind(i64::from(input.is_enabled))
    .bind(input.now)
    .bind(input.now)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| if is_unique(&e) { RewardError::CodeConflict } else { RewardError::Sql(e) })?;
    set_task_grants_tx(&mut tx, id, input.item_ids).await?;
    set_task_gate_links_tx(&mut tx, id, input.gate_ids).await?;
    tx.commit().await?;
    Ok(id)
}

/// 更新:code 不可变(业务身份);门槛/标题/窗口/enabled/关联奖励全量替换。
pub async fn update_task(
    pool: &SqlitePool,
    id: i64,
    input: &TaskUpsert<'_>,
) -> Result<(), RewardError> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let n = sqlx::query(
        "UPDATE reward_tasks SET title = ?, description = ?, starts_at = ?, ends_at = ?, daily_limit = ?, total_limit = ?, per_user_limit = ?, is_enabled = ?, updated_at = ? \
         WHERE id = ? AND deleted_at IS NULL",
    )
    .bind(input.title)
    .bind(input.description)
    .bind(input.starts_at)
    .bind(input.ends_at)
    .bind(input.daily_limit)
    .bind(input.total_limit)
    .bind(input.per_user_limit)
    .bind(i64::from(input.is_enabled))
    .bind(input.now)
    .bind(id)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(RewardError::NotFound);
    }
    set_task_grants_tx(&mut tx, id, input.item_ids).await?;
    set_task_gate_links_tx(&mut tx, id, input.gate_ids).await?;
    tx.commit().await?;
    Ok(())
}

pub async fn soft_delete_task(pool: &SqlitePool, id: i64, now: i64) -> Result<(), RewardError> {
    let n = sqlx::query(
        "UPDATE reward_tasks SET deleted_at = ?, is_enabled = 0, updated_at = ? WHERE id = ? AND deleted_at IS NULL",
    )
    .bind(now)
    .bind(now)
    .bind(id)
    .execute(pool)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(RewardError::NotFound);
    }
    Ok(())
}

/// 批量启停(管理面;不存在/已软删 = NotFound)。
pub async fn set_task_enabled(
    pool: &SqlitePool,
    id: i64,
    enabled: bool,
    now: i64,
) -> Result<(), RewardError> {
    let n = sqlx::query(
        "UPDATE reward_tasks SET is_enabled = ?, updated_at = ? WHERE id = ? AND deleted_at IS NULL",
    )
    .bind(i64::from(enabled))
    .bind(now)
    .bind(id)
    .execute(pool)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(RewardError::NotFound);
    }
    Ok(())
}

pub async fn set_gate_enabled(
    pool: &SqlitePool,
    id: i64,
    enabled: bool,
    now: i64,
) -> Result<(), RewardError> {
    let n = sqlx::query(
        "UPDATE reward_gates SET is_enabled = ?, updated_at = ? WHERE id = ? AND deleted_at IS NULL",
    )
    .bind(i64::from(enabled))
    .bind(now)
    .bind(id)
    .execute(pool)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(RewardError::NotFound);
    }
    Ok(())
}

pub async fn set_drop_enabled(
    pool: &SqlitePool,
    id: i64,
    enabled: bool,
    now: i64,
) -> Result<(), RewardError> {
    let n = sqlx::query(
        "UPDATE reward_drops SET is_enabled = ?, updated_at = ? WHERE id = ? AND deleted_at IS NULL",
    )
    .bind(i64::from(enabled))
    .bind(now)
    .bind(id)
    .execute(pool)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(RewardError::NotFound);
    }
    Ok(())
}

pub async fn set_item_enabled(
    pool: &SqlitePool,
    id: i64,
    enabled: bool,
    now: i64,
) -> Result<(), RewardError> {
    let n = sqlx::query(
        "UPDATE reward_items SET is_enabled = ?, updated_at = ? WHERE id = ? AND deleted_at IS NULL",
    )
    .bind(i64::from(enabled))
    .bind(now)
    .bind(id)
    .execute(pool)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(RewardError::NotFound);
    }
    Ok(())
}

/// 物品是否被未软删的任务/投放引用(删除占用守卫)。
pub async fn item_in_use(pool: &SqlitePool, id: i64) -> Result<bool, RewardError> {
    let used: i64 = sqlx::query_scalar(
        "SELECT EXISTS( \
             SELECT 1 FROM reward_task_grants g JOIN reward_tasks t ON t.id = g.task_id \
              AND t.deleted_at IS NULL WHERE g.item_id = ?1 \
             UNION ALL \
             SELECT 1 FROM reward_drop_grants g JOIN reward_drops d ON d.id = g.drop_id \
              AND d.deleted_at IS NULL WHERE g.item_id = ?1 \
         )",
    )
    .bind(id)
    .fetch_one(pool)
    .await?;
    Ok(used != 0)
}

/// 门槛是否被未软删的任务/投放引用(删除占用守卫)。
pub async fn gate_in_use(pool: &SqlitePool, id: i64) -> Result<bool, RewardError> {
    let used: i64 = sqlx::query_scalar(
        "SELECT EXISTS( \
             SELECT 1 FROM reward_task_gates g JOIN reward_tasks t ON t.id = g.task_id \
              AND t.deleted_at IS NULL WHERE g.gate_id = ?1 \
             UNION ALL \
             SELECT 1 FROM reward_drop_gates g JOIN reward_drops d ON d.id = g.drop_id \
              AND d.deleted_at IS NULL WHERE g.gate_id = ?1 \
         )",
    )
    .bind(id)
    .fetch_one(pool)
    .await?;
    Ok(used != 0)
}

async fn set_task_grants_tx(
    conn: &mut SqliteConnection,
    task_id: i64,
    item_ids: &[i64],
) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM reward_task_grants WHERE task_id = ?")
        .bind(task_id)
        .execute(&mut *conn)
        .await?;
    if !item_ids.is_empty() {
        let mut sql =
            String::from("INSERT OR IGNORE INTO reward_task_grants (task_id, item_id) VALUES ");
        for n in 0..item_ids.len() {
            if n > 0 {
                sql.push(',');
            }
            sql.push_str("(?, ?)");
        }
        let mut q = sqlx::query(&sql);
        for item_id in item_ids {
            q = q.bind(task_id).bind(item_id);
        }
        q.execute(&mut *conn).await?;
    }
    Ok(())
}

async fn set_task_gate_links_tx(
    conn: &mut SqliteConnection,
    task_id: i64,
    gate_ids: &[i64],
) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM reward_task_gates WHERE task_id = ?")
        .bind(task_id)
        .execute(&mut *conn)
        .await?;
    if !gate_ids.is_empty() {
        let mut sql =
            String::from("INSERT OR IGNORE INTO reward_task_gates (task_id, gate_id) VALUES ");
        for n in 0..gate_ids.len() {
            if n > 0 {
                sql.push(',');
            }
            sql.push_str("(?, ?)");
        }
        let mut q = sqlx::query(&sql);
        for gate_id in gate_ids {
            q = q.bind(task_id).bind(gate_id);
        }
        q.execute(&mut *conn).await?;
    }
    Ok(())
}

pub async fn get_task(pool: &SqlitePool, id: i64) -> Result<Option<RewardTaskRow>, RewardError> {
    let sql = format!("SELECT {TASK_COLS} FROM reward_tasks WHERE id = ? AND deleted_at IS NULL");
    Ok(sqlx::query_as::<_, RewardTaskRow>(&sql)
        .bind(id)
        .fetch_optional(pool)
        .await?)
}

/// 管理面模糊搜索：通配符转义后的 `%q%`；空串 = 不过滤。
fn admin_search_pattern(q: Option<&str>) -> Option<String> {
    q.map(str::trim).filter(|s| !s.is_empty()).map(|s| {
        let escaped = s
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        format!("%{escaped}%")
    })
}

pub async fn list_tasks_admin(
    pool: &SqlitePool,
    limit: i64,
    offset: i64,
    q: Option<&str>,
) -> Result<(Vec<RewardTaskRow>, i64), RewardError> {
    let pattern = admin_search_pattern(q);
    let total: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM reward_tasks WHERE deleted_at IS NULL \
         AND (? IS NULL OR title LIKE ? ESCAPE '\\' OR code LIKE ? ESCAPE '\\')",
    )
    .bind(&pattern)
    .bind(&pattern)
    .bind(&pattern)
    .fetch_one(pool)
    .await?;
    let sql = format!(
        "SELECT {TASK_COLS} FROM reward_tasks WHERE deleted_at IS NULL \
         AND (? IS NULL OR title LIKE ? ESCAPE '\\' OR code LIKE ? ESCAPE '\\') \
         ORDER BY id LIMIT ? OFFSET ?"
    );
    let rows = sqlx::query_as::<_, RewardTaskRow>(&sql)
        .bind(&pattern)
        .bind(&pattern)
        .bind(&pattern)
        .bind(limit)
        .bind(offset)
        .fetch_all(pool)
        .await?;
    Ok((rows, total))
}

/// 用户面任务(仅启用、未软删且在时间窗内;顺序 = id)。
pub async fn list_tasks_for_user(
    pool: &SqlitePool,
    now: i64,
) -> Result<Vec<RewardTaskRow>, RewardError> {
    let sql = format!(
        "SELECT {TASK_COLS} FROM reward_tasks WHERE deleted_at IS NULL AND is_enabled = 1 \
         AND (starts_at IS NULL OR starts_at <= ?) AND (ends_at IS NULL OR ends_at > ?) ORDER BY id"
    );
    Ok(sqlx::query_as::<_, RewardTaskRow>(&sql)
        .bind(now)
        .bind(now)
        .fetch_all(pool)
        .await?)
}

/// 全量任务 → 奖励项 id 集(管理列表一次取数,避免 N+1)。
pub async fn all_task_grants(pool: &SqlitePool) -> Result<HashMap<i64, Vec<i64>>, RewardError> {
    let rows: Vec<(i64, i64)> =
        sqlx::query_as("SELECT task_id, item_id FROM reward_task_grants ORDER BY task_id, item_id")
            .fetch_all(pool)
            .await?;
    let mut out: HashMap<i64, Vec<i64>> = HashMap::new();
    for (task, item) in rows {
        out.entry(task).or_default().push(item);
    }
    Ok(out)
}

pub async fn task_item_ids(pool: &SqlitePool, task_id: i64) -> Result<Vec<i64>, RewardError> {
    Ok(sqlx::query_scalar(
        "SELECT item_id FROM reward_task_grants WHERE task_id = ? ORDER BY item_id",
    )
    .bind(task_id)
    .fetch_all(pool)
    .await?)
}

/// 任务关联的可用奖励项(启用且未软删)。无可发放项 = 调用方按 422 处理。
pub async fn grants_for_task(
    pool: &SqlitePool,
    task_id: i64,
) -> Result<Vec<RewardItemRow>, RewardError> {
    let sql = "SELECT i.id, i.code, i.item_kind, i.title, i.tokens, i.valid_days, i.stock_total, i.stock_used, i.is_enabled, \
         i.deleted_at, i.created_at, i.updated_at \
         FROM reward_items i JOIN reward_task_grants g ON g.item_id = i.id \
         WHERE g.task_id = ? AND i.deleted_at IS NULL AND i.is_enabled = 1 ORDER BY i.id";
    Ok(sqlx::query_as::<_, RewardItemRow>(sql)
        .bind(task_id)
        .fetch_all(pool)
        .await?)
}

/// 全量任务 → 门槛 id 集(管理列表一次取数,避免 N+1)。
pub async fn all_task_gates(pool: &SqlitePool) -> Result<HashMap<i64, Vec<i64>>, RewardError> {
    let rows: Vec<(i64, i64)> =
        sqlx::query_as("SELECT task_id, gate_id FROM reward_task_gates ORDER BY task_id, gate_id")
            .fetch_all(pool)
            .await?;
    let mut out: HashMap<i64, Vec<i64>> = HashMap::new();
    for (task, gate) in rows {
        out.entry(task).or_default().push(gate);
    }
    Ok(out)
}

/// 任务关联的门槛(含停用/软删,领取判定时按 fail-closed 处理)。
pub async fn gates_for_task(
    pool: &SqlitePool,
    task_id: i64,
) -> Result<Vec<RewardGateRow>, RewardError> {
    let sql = format!(
        "SELECT {} FROM reward_gates g JOIN reward_task_gates tg ON tg.gate_id = g.id \
         WHERE tg.task_id = ? ORDER BY g.id",
        GATE_COLS
            .split(',')
            .map(|c| format!("g.{}", c.trim()))
            .collect::<Vec<_>>()
            .join(", ")
    );
    Ok(sqlx::query_as::<_, RewardGateRow>(&sql)
        .bind(task_id)
        .fetch_all(pool)
        .await?)
}

// ─── 门槛 CRUD(WO-165 令⑨⑩)────────────────────────────────────────────────
// 门槛 = 独立可复用的领取资格定义;投放引用多条,全部满足才可领。

pub struct GateUpsert<'a> {
    pub code: &'a str,
    /// 门槛类型键(营销驱动校验后传入;本域零认知)。
    pub kind: &'a str,
    /// 门槛参数 JSON(营销驱动校验/规范化后传入)。
    pub params: &'a str,
    pub title: &'a str,
    pub description: &'a str,
    pub is_enabled: bool,
    pub now: i64,
}

pub async fn create_gate(pool: &SqlitePool, input: &GateUpsert<'_>) -> Result<i64, RewardError> {
    sqlx::query_scalar(
        "INSERT INTO reward_gates (code, gate_kind, params, title, description, is_enabled, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?) RETURNING id",
    )
    .bind(input.code)
    .bind(input.kind)
    .bind(input.params)
    .bind(input.title)
    .bind(input.description)
    .bind(i64::from(input.is_enabled))
    .bind(input.now)
    .bind(input.now)
    .fetch_one(pool)
    .await
    .map_err(|e| if is_unique(&e) { RewardError::CodeConflict } else { RewardError::Sql(e) })
}

pub async fn update_gate(
    pool: &SqlitePool,
    id: i64,
    input: &GateUpsert<'_>,
) -> Result<(), RewardError> {
    let n = sqlx::query(
        "UPDATE reward_gates SET gate_kind = ?, params = ?, title = ?, description = ?, is_enabled = ?, updated_at = ? \
         WHERE id = ? AND deleted_at IS NULL",
    )
    .bind(input.kind)
    .bind(input.params)
    .bind(input.title)
    .bind(input.description)
    .bind(i64::from(input.is_enabled))
    .bind(input.now)
    .bind(id)
    .execute(pool)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(RewardError::NotFound);
    }
    Ok(())
}

pub async fn soft_delete_gate(pool: &SqlitePool, id: i64, now: i64) -> Result<(), RewardError> {
    let n = sqlx::query(
        "UPDATE reward_gates SET deleted_at = ?, is_enabled = 0, updated_at = ? WHERE id = ? AND deleted_at IS NULL",
    )
    .bind(now)
    .bind(now)
    .bind(id)
    .execute(pool)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(RewardError::NotFound);
    }
    Ok(())
}

pub async fn get_gate(pool: &SqlitePool, id: i64) -> Result<Option<RewardGateRow>, RewardError> {
    let sql = format!("SELECT {GATE_COLS} FROM reward_gates WHERE id = ? AND deleted_at IS NULL");
    Ok(sqlx::query_as::<_, RewardGateRow>(&sql)
        .bind(id)
        .fetch_optional(pool)
        .await?)
}

pub async fn list_gates_admin(
    pool: &SqlitePool,
    limit: i64,
    offset: i64,
    q: Option<&str>,
) -> Result<(Vec<RewardGateRow>, i64), RewardError> {
    let pattern = admin_search_pattern(q);
    let total: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM reward_gates WHERE deleted_at IS NULL \
         AND (? IS NULL OR title LIKE ? ESCAPE '\\' OR code LIKE ? ESCAPE '\\' \
              OR description LIKE ? ESCAPE '\\')",
    )
    .bind(&pattern)
    .bind(&pattern)
    .bind(&pattern)
    .bind(&pattern)
    .fetch_one(pool)
    .await?;
    let sql = format!(
        "SELECT {GATE_COLS} FROM reward_gates WHERE deleted_at IS NULL \
         AND (? IS NULL OR title LIKE ? ESCAPE '\\' OR code LIKE ? ESCAPE '\\' \
              OR description LIKE ? ESCAPE '\\') \
         ORDER BY id LIMIT ? OFFSET ?"
    );
    let rows = sqlx::query_as::<_, RewardGateRow>(&sql)
        .bind(&pattern)
        .bind(&pattern)
        .bind(&pattern)
        .bind(&pattern)
        .bind(limit)
        .bind(offset)
        .fetch_all(pool)
        .await?;
    Ok((rows, total))
}

// ─── 投放 CRUD(WO-165 令⑨⑩)────────────────────────────────────────────────

pub struct DropUpsert<'a> {
    pub code: &'a str,
    pub title: &'a str,
    pub description: &'a str,
    pub starts_at: Option<i64>,
    pub ends_at: Option<i64>,
    pub daily_limit: Option<i64>,
    pub total_limit: Option<i64>,
    pub per_user_limit: Option<i64>,
    pub is_enabled: bool,
    pub item_ids: &'a [i64],
    pub gate_ids: &'a [i64],
    pub now: i64,
}

pub async fn create_drop(pool: &SqlitePool, input: &DropUpsert<'_>) -> Result<i64, RewardError> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO reward_drops (code, title, description, starts_at, ends_at, daily_limit, total_limit, per_user_limit, is_enabled, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) RETURNING id",
    )
    .bind(input.code)
    .bind(input.title)
    .bind(input.description)
    .bind(input.starts_at)
    .bind(input.ends_at)
    .bind(input.daily_limit)
    .bind(input.total_limit)
    .bind(input.per_user_limit)
    .bind(i64::from(input.is_enabled))
    .bind(input.now)
    .bind(input.now)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| if is_unique(&e) { RewardError::CodeConflict } else { RewardError::Sql(e) })?;
    set_drop_relations_tx(&mut tx, id, input.item_ids, input.gate_ids).await?;
    tx.commit().await?;
    Ok(id)
}

pub async fn update_drop(
    pool: &SqlitePool,
    id: i64,
    input: &DropUpsert<'_>,
) -> Result<(), RewardError> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let n = sqlx::query(
        "UPDATE reward_drops SET title = ?, description = ?, starts_at = ?, ends_at = ?, daily_limit = ?, total_limit = ?, per_user_limit = ?, is_enabled = ?, updated_at = ? \
         WHERE id = ? AND deleted_at IS NULL",
    )
    .bind(input.title)
    .bind(input.description)
    .bind(input.starts_at)
    .bind(input.ends_at)
    .bind(input.daily_limit)
    .bind(input.total_limit)
    .bind(input.per_user_limit)
    .bind(i64::from(input.is_enabled))
    .bind(input.now)
    .bind(id)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(RewardError::NotFound);
    }
    set_drop_relations_tx(&mut tx, id, input.item_ids, input.gate_ids).await?;
    tx.commit().await?;
    Ok(())
}

pub async fn soft_delete_drop(pool: &SqlitePool, id: i64, now: i64) -> Result<(), RewardError> {
    let n = sqlx::query(
        "UPDATE reward_drops SET deleted_at = ?, is_enabled = 0, updated_at = ? WHERE id = ? AND deleted_at IS NULL",
    )
    .bind(now)
    .bind(now)
    .bind(id)
    .execute(pool)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(RewardError::NotFound);
    }
    Ok(())
}

pub async fn get_drop(pool: &SqlitePool, id: i64) -> Result<Option<RewardDropRow>, RewardError> {
    let sql = format!("SELECT {DROP_COLS} FROM reward_drops WHERE id = ? AND deleted_at IS NULL");
    Ok(sqlx::query_as::<_, RewardDropRow>(&sql)
        .bind(id)
        .fetch_optional(pool)
        .await?)
}

pub async fn list_drops_admin(
    pool: &SqlitePool,
    limit: i64,
    offset: i64,
    q: Option<&str>,
) -> Result<(Vec<RewardDropRow>, i64), RewardError> {
    let pattern = admin_search_pattern(q);
    let total: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM reward_drops WHERE deleted_at IS NULL \
         AND (? IS NULL OR title LIKE ? ESCAPE '\\' OR code LIKE ? ESCAPE '\\')",
    )
    .bind(&pattern)
    .bind(&pattern)
    .bind(&pattern)
    .fetch_one(pool)
    .await?;
    let sql = format!(
        "SELECT {DROP_COLS} FROM reward_drops WHERE deleted_at IS NULL \
         AND (? IS NULL OR title LIKE ? ESCAPE '\\' OR code LIKE ? ESCAPE '\\') \
         ORDER BY id LIMIT ? OFFSET ?"
    );
    let rows = sqlx::query_as::<_, RewardDropRow>(&sql)
        .bind(&pattern)
        .bind(&pattern)
        .bind(&pattern)
        .bind(limit)
        .bind(offset)
        .fetch_all(pool)
        .await?;
    Ok((rows, total))
}

/// 用户面投放(启用、未软删且在时间窗内;顺序 = id)。
pub async fn list_drops_for_user(
    pool: &SqlitePool,
    now: i64,
) -> Result<Vec<RewardDropRow>, RewardError> {
    let sql = format!(
        "SELECT {DROP_COLS} FROM reward_drops WHERE deleted_at IS NULL AND is_enabled = 1 \
         AND (starts_at IS NULL OR starts_at <= ?) AND (ends_at IS NULL OR ends_at > ?) ORDER BY id"
    );
    Ok(sqlx::query_as::<_, RewardDropRow>(&sql)
        .bind(now)
        .bind(now)
        .fetch_all(pool)
        .await?)
}

pub async fn all_drop_grants(pool: &SqlitePool) -> Result<HashMap<i64, Vec<i64>>, RewardError> {
    let rows: Vec<(i64, i64)> =
        sqlx::query_as("SELECT drop_id, item_id FROM reward_drop_grants ORDER BY drop_id, item_id")
            .fetch_all(pool)
            .await?;
    Ok(group_pairs(rows))
}

pub async fn all_drop_gates(pool: &SqlitePool) -> Result<HashMap<i64, Vec<i64>>, RewardError> {
    let rows: Vec<(i64, i64)> =
        sqlx::query_as("SELECT drop_id, gate_id FROM reward_drop_gates ORDER BY drop_id, gate_id")
            .fetch_all(pool)
            .await?;
    Ok(group_pairs(rows))
}

pub async fn drop_item_ids(pool: &SqlitePool, drop_id: i64) -> Result<Vec<i64>, RewardError> {
    Ok(sqlx::query_scalar(
        "SELECT item_id FROM reward_drop_grants WHERE drop_id = ? ORDER BY item_id",
    )
    .bind(drop_id)
    .fetch_all(pool)
    .await?)
}

pub async fn drop_gate_ids(pool: &SqlitePool, drop_id: i64) -> Result<Vec<i64>, RewardError> {
    Ok(sqlx::query_scalar(
        "SELECT gate_id FROM reward_drop_gates WHERE drop_id = ? ORDER BY gate_id",
    )
    .bind(drop_id)
    .fetch_all(pool)
    .await?)
}

/// 投放关联的可用奖励项(启用且未软删)。
pub async fn grants_for_drop(
    pool: &SqlitePool,
    drop_id: i64,
) -> Result<Vec<RewardItemRow>, RewardError> {
    let sql = "SELECT i.id, i.code, i.item_kind, i.title, i.tokens, i.valid_days, i.stock_total, i.stock_used, i.is_enabled, \
         i.deleted_at, i.created_at, i.updated_at \
         FROM reward_items i JOIN reward_drop_grants g ON g.item_id = i.id \
         WHERE g.drop_id = ? AND i.deleted_at IS NULL AND i.is_enabled = 1 ORDER BY i.id";
    Ok(sqlx::query_as::<_, RewardItemRow>(sql)
        .bind(drop_id)
        .fetch_all(pool)
        .await?)
}

/// 投放关联的门槛(含停用/软删,领取判定时按 fail-closed 处理)。
pub async fn gates_for_drop(
    pool: &SqlitePool,
    drop_id: i64,
) -> Result<Vec<RewardGateRow>, RewardError> {
    let sql = format!(
        "SELECT {} FROM reward_gates g JOIN reward_drop_gates dg ON dg.gate_id = g.id \
         WHERE dg.drop_id = ? ORDER BY g.id",
        GATE_COLS
            .split(',')
            .map(|c| format!("g.{}", c.trim()))
            .collect::<Vec<_>>()
            .join(", ")
    );
    Ok(sqlx::query_as::<_, RewardGateRow>(&sql)
        .bind(drop_id)
        .fetch_all(pool)
        .await?)
}

fn group_pairs(rows: Vec<(i64, i64)>) -> HashMap<i64, Vec<i64>> {
    let mut out: HashMap<i64, Vec<i64>> = HashMap::new();
    for (left, right) in rows {
        out.entry(left).or_default().push(right);
    }
    out
}

async fn set_drop_relations_tx(
    conn: &mut SqliteConnection,
    drop_id: i64,
    item_ids: &[i64],
    gate_ids: &[i64],
) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM reward_drop_grants WHERE drop_id = ?")
        .bind(drop_id)
        .execute(&mut *conn)
        .await?;
    sqlx::query("DELETE FROM reward_drop_gates WHERE drop_id = ?")
        .bind(drop_id)
        .execute(&mut *conn)
        .await?;
    if !item_ids.is_empty() {
        let mut sql =
            String::from("INSERT OR IGNORE INTO reward_drop_grants (drop_id, item_id) VALUES ");
        for n in 0..item_ids.len() {
            if n > 0 {
                sql.push(',');
            }
            sql.push_str("(?, ?)");
        }
        let mut q = sqlx::query(&sql);
        for item_id in item_ids {
            q = q.bind(drop_id).bind(item_id);
        }
        q.execute(&mut *conn).await?;
    }
    if !gate_ids.is_empty() {
        let mut sql =
            String::from("INSERT OR IGNORE INTO reward_drop_gates (drop_id, gate_id) VALUES ");
        for n in 0..gate_ids.len() {
            if n > 0 {
                sql.push(',');
            }
            sql.push_str("(?, ?)");
        }
        let mut q = sqlx::query(&sql);
        for gate_id in gate_ids {
            q = q.bind(drop_id).bind(gate_id);
        }
        q.execute(&mut *conn).await?;
    }
    Ok(())
}

pub struct ItemUpsert<'a> {
    pub code: &'a str,
    pub title: &'a str,
    pub tokens: i64,
    pub valid_days: i64,
    pub is_enabled: bool,
    pub stock_total: Option<i64>,
    pub model_ids: &'a [i64],
    pub now: i64,
}

pub async fn create_item(pool: &SqlitePool, input: &ItemUpsert<'_>) -> Result<i64, RewardError> {
    if input.title.trim().is_empty() {
        return Err(RewardError::InvalidParams("title must not be empty".into()));
    }
    if input.tokens <= 0 {
        return Err(RewardError::InvalidParams("tokens must be positive".into()));
    }
    if input.valid_days < 0 {
        return Err(RewardError::InvalidParams("valid_days must be >= 0".into()));
    }
    if input.stock_total.is_some_and(|n| n < 0) {
        return Err(RewardError::InvalidParams(
            "stock_total must be >= 0 or null".into(),
        ));
    }
    if input.model_ids.is_empty() {
        return Err(RewardError::InvalidParams(
            "at least one model is required".into(),
        ));
    }
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO reward_items (code, item_kind, title, tokens, valid_days, stock_total, is_enabled, created_at, updated_at) \
         VALUES (?, 'quota_card', ?, ?, ?, ?, ?, ?, ?) RETURNING id",
    )
    .bind(input.code)
    .bind(input.title)
    .bind(input.tokens)
    .bind(input.valid_days)
    .bind(input.stock_total)
    .bind(i64::from(input.is_enabled))
    .bind(input.now)
    .bind(input.now)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| if is_unique(&e) { RewardError::CodeConflict } else { RewardError::Sql(e) })?;
    set_item_models_tx(&mut tx, id, input.model_ids).await?;
    tx.commit().await?;
    Ok(id)
}

pub async fn update_item(
    pool: &SqlitePool,
    id: i64,
    input: &ItemUpsert<'_>,
) -> Result<(), RewardError> {
    if input.title.trim().is_empty() {
        return Err(RewardError::InvalidParams("title must not be empty".into()));
    }
    if input.tokens <= 0 {
        return Err(RewardError::InvalidParams("tokens must be positive".into()));
    }
    if input.valid_days < 0 {
        return Err(RewardError::InvalidParams("valid_days must be >= 0".into()));
    }
    if input.stock_total.is_some_and(|n| n < 0) {
        return Err(RewardError::InvalidParams(
            "stock_total must be >= 0 or null".into(),
        ));
    }
    if input.model_ids.is_empty() {
        return Err(RewardError::InvalidParams(
            "at least one model is required".into(),
        ));
    }
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let used: i64 = sqlx::query_scalar(
        "SELECT stock_used FROM reward_items WHERE id = ? AND deleted_at IS NULL",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(RewardError::NotFound)?;
    if input.stock_total.is_some_and(|n| n < used) {
        return Err(RewardError::InvalidParams(
            "stock_total must not be below issued stock_used".into(),
        ));
    }
    let n = sqlx::query(
        "UPDATE reward_items SET title = ?, tokens = ?, valid_days = ?, stock_total = ?, is_enabled = ?, updated_at = ? \
         WHERE id = ? AND deleted_at IS NULL",
    )
    .bind(input.title)
    .bind(input.tokens)
    .bind(input.valid_days)
    .bind(input.stock_total)
    .bind(i64::from(input.is_enabled))
    .bind(input.now)
    .bind(id)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(RewardError::NotFound);
    }
    set_item_models_tx(&mut tx, id, input.model_ids).await?;
    tx.commit().await?;
    Ok(())
}

pub async fn soft_delete_item(pool: &SqlitePool, id: i64, now: i64) -> Result<(), RewardError> {
    let n = sqlx::query(
        "UPDATE reward_items SET deleted_at = ?, is_enabled = 0, updated_at = ? WHERE id = ? AND deleted_at IS NULL",
    )
    .bind(now)
    .bind(now)
    .bind(id)
    .execute(pool)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(RewardError::NotFound);
    }
    Ok(())
}

async fn set_item_models_tx(
    conn: &mut SqliteConnection,
    item_id: i64,
    model_ids: &[i64],
) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM reward_item_models WHERE item_id = ?")
        .bind(item_id)
        .execute(&mut *conn)
        .await?;
    if !model_ids.is_empty() {
        let mut sql = String::from(
            "INSERT OR IGNORE INTO reward_item_models (item_id, virtual_model_id) VALUES ",
        );
        for n in 0..model_ids.len() {
            if n > 0 {
                sql.push(',');
            }
            sql.push_str("(?, ?)");
        }
        let mut q = sqlx::query(&sql);
        for model_id in model_ids {
            q = q.bind(item_id).bind(model_id);
        }
        q.execute(&mut *conn).await?;
    }
    Ok(())
}

pub async fn get_item(pool: &SqlitePool, id: i64) -> Result<Option<RewardItemRow>, RewardError> {
    let sql = format!("SELECT {ITEM_COLS} FROM reward_items WHERE id = ? AND deleted_at IS NULL");
    Ok(sqlx::query_as::<_, RewardItemRow>(&sql)
        .bind(id)
        .fetch_optional(pool)
        .await?)
}

pub async fn list_items_admin(
    pool: &SqlitePool,
    limit: i64,
    offset: i64,
    q: Option<&str>,
) -> Result<(Vec<RewardItemRow>, i64), RewardError> {
    let pattern = admin_search_pattern(q);
    let total: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM reward_items WHERE deleted_at IS NULL \
         AND (? IS NULL OR title LIKE ? ESCAPE '\\' OR code LIKE ? ESCAPE '\\')",
    )
    .bind(&pattern)
    .bind(&pattern)
    .bind(&pattern)
    .fetch_one(pool)
    .await?;
    let sql = format!(
        "SELECT {ITEM_COLS} FROM reward_items WHERE deleted_at IS NULL \
         AND (? IS NULL OR title LIKE ? ESCAPE '\\' OR code LIKE ? ESCAPE '\\') \
         ORDER BY id LIMIT ? OFFSET ?"
    );
    let rows = sqlx::query_as::<_, RewardItemRow>(&sql)
        .bind(&pattern)
        .bind(&pattern)
        .bind(&pattern)
        .bind(limit)
        .bind(offset)
        .fetch_all(pool)
        .await?;
    Ok((rows, total))
}

/// 全量奖励项 → 模型 id 集(配置面规模小;单查避免 N+1)。
pub async fn all_item_models(pool: &SqlitePool) -> Result<HashMap<i64, Vec<i64>>, RewardError> {
    let rows: Vec<(i64, i64)> =
        sqlx::query_as("SELECT item_id, virtual_model_id FROM reward_item_models ORDER BY item_id, virtual_model_id")
            .fetch_all(pool)
            .await?;
    let mut out: HashMap<i64, Vec<i64>> = HashMap::new();
    for (item, model) in rows {
        out.entry(item).or_default().push(model);
    }
    Ok(out)
}

pub async fn item_models(pool: &SqlitePool, item_id: i64) -> Result<Vec<i64>, RewardError> {
    Ok(sqlx::query_scalar(
        "SELECT virtual_model_id FROM reward_item_models WHERE item_id = ? ORDER BY virtual_model_id",
    )
    .bind(item_id)
    .fetch_all(pool)
    .await?)
}

// ─── 领取 ────────────────────────────────────────────────────────────────────

/// WO-165 令⑨⑩:领取来源 = 任务或投放,恰好一个(DB CHECK 同律)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClaimSource {
    Task(i64),
    Drop(i64),
}

impl ClaimSource {
    fn column(self) -> &'static str {
        match self {
            ClaimSource::Task(_) => "task_id",
            ClaimSource::Drop(_) => "drop_id",
        }
    }

    fn id(self) -> i64 {
        match self {
            ClaimSource::Task(id) | ClaimSource::Drop(id) => id,
        }
    }
}

pub async fn claim_of(
    pool: &SqlitePool,
    user_id: &str,
    source: ClaimSource,
) -> Result<Option<RewardClaimRow>, RewardError> {
    let sql = format!(
        "SELECT id, claim_uid, user_id, task_id, drop_id, evidence, claimed_at FROM reward_claims \
         WHERE user_id = ? AND {} = ?",
        source.column()
    );
    Ok(sqlx::query_as::<_, RewardClaimRow>(&sql)
        .bind(user_id)
        .bind(source.id())
        .fetch_optional(pool)
        .await?)
}

pub async fn claim_of_task(
    pool: &SqlitePool,
    user_id: &str,
    task_id: i64,
) -> Result<Option<RewardClaimRow>, RewardError> {
    claim_of(pool, user_id, ClaimSource::Task(task_id)).await
}

pub async fn claim_of_drop(
    pool: &SqlitePool,
    user_id: &str,
    drop_id: i64,
) -> Result<Option<RewardClaimRow>, RewardError> {
    claim_of(pool, user_id, ClaimSource::Drop(drop_id)).await
}

async fn claimed_ids(
    pool: &SqlitePool,
    user_id: &str,
    column: &str,
) -> Result<Vec<i64>, RewardError> {
    let sql = format!(
        "SELECT {column} FROM reward_claims WHERE user_id = ? AND {column} IS NOT NULL ORDER BY {column}"
    );
    Ok(sqlx::query_scalar(&sql)
        .bind(user_id)
        .fetch_all(pool)
        .await?)
}

/// 用户已领取任务 id 集(用户面一次取数,避免逐任务查询)。
pub async fn claimed_task_ids(pool: &SqlitePool, user_id: &str) -> Result<Vec<i64>, RewardError> {
    claimed_ids(pool, user_id, "task_id").await
}

/// 用户已领取投放 id 集。
pub async fn claimed_drop_ids(pool: &SqlitePool, user_id: &str) -> Result<Vec<i64>, RewardError> {
    claimed_ids(pool, user_id, "drop_id").await
}

async fn claimed_today(
    pool: &SqlitePool,
    user_id: &str,
    day_start: i64,
    column: &str,
) -> Result<HashMap<i64, i64>, RewardError> {
    let sql = format!(
        "SELECT {column}, COUNT(*) FROM reward_claims \
         WHERE user_id = ? AND claimed_at >= ? AND claimed_at < ? AND {column} IS NOT NULL GROUP BY {column}"
    );
    let rows: Vec<(i64, i64)> = sqlx::query_as(&sql)
        .bind(user_id)
        .bind(day_start)
        .bind(day_start + 86_400)
        .fetch_all(pool)
        .await?;
    Ok(rows.into_iter().collect())
}

/// WO-164 令⑨:本人今日各任务已领次数(UTC 日窗)。
pub async fn claimed_today_counts(
    pool: &SqlitePool,
    user_id: &str,
    day_start: i64,
) -> Result<HashMap<i64, i64>, RewardError> {
    claimed_today(pool, user_id, day_start, "task_id").await
}

/// WO-165 令⑨:本人今日各投放已领次数(UTC 日窗)。
pub async fn claimed_today_drop_counts(
    pool: &SqlitePool,
    user_id: &str,
    day_start: i64,
) -> Result<HashMap<i64, i64>, RewardError> {
    claimed_today(pool, user_id, day_start, "drop_id").await
}

/// 各任务/投放的全局累计领取次数(管理摘要与限额展示)。
async fn claim_counts(pool: &SqlitePool, column: &str) -> Result<HashMap<i64, i64>, RewardError> {
    let sql = format!(
        "SELECT {column}, COUNT(*) FROM reward_claims WHERE {column} IS NOT NULL GROUP BY {column}"
    );
    let rows: Vec<(i64, i64)> = sqlx::query_as(&sql).fetch_all(pool).await?;
    Ok(rows.into_iter().collect())
}

pub async fn task_claimed_totals(pool: &SqlitePool) -> Result<HashMap<i64, i64>, RewardError> {
    claim_counts(pool, "task_id").await
}

pub async fn drop_claimed_totals(pool: &SqlitePool) -> Result<HashMap<i64, i64>, RewardError> {
    claim_counts(pool, "drop_id").await
}

/// 当前用户各任务/投放的终身累计领取次数(per_user_limit 展示)。
async fn user_claim_counts(
    pool: &SqlitePool,
    user_id: &str,
    column: &str,
) -> Result<HashMap<i64, i64>, RewardError> {
    let sql = format!(
        "SELECT {column}, COUNT(*) FROM reward_claims \
         WHERE user_id = ? AND {column} IS NOT NULL GROUP BY {column}"
    );
    let rows: Vec<(i64, i64)> = sqlx::query_as(&sql).bind(user_id).fetch_all(pool).await?;
    Ok(rows.into_iter().collect())
}

pub async fn user_task_claim_counts(
    pool: &SqlitePool,
    user_id: &str,
) -> Result<HashMap<i64, i64>, RewardError> {
    user_claim_counts(pool, user_id, "task_id").await
}

pub async fn user_drop_claim_counts(
    pool: &SqlitePool,
    user_id: &str,
) -> Result<HashMap<i64, i64>, RewardError> {
    user_claim_counts(pool, user_id, "drop_id").await
}

/// 业务日窗(业主令②:服务端统一业务时区,默认 UTC+8)。
/// `(start, end)` = 半开区间;纯整数算术,零本地时区语义。
pub fn business_day_window(now: i64, offset_minutes: i64) -> (i64, i64) {
    let offset_secs = offset_minutes.saturating_mul(60);
    let start = (now + offset_secs).div_euclid(86_400) * 86_400 - offset_secs;
    (start, start + 86_400)
}

/// 下一业务日界(epoch 秒);用于客户端“仅当天关闭”与重置时间呈现。
pub fn next_reset_at(now: i64, offset_minutes: i64) -> i64 {
    business_day_window(now, offset_minutes).1
}

/// 领取 + 发卡(同事务;限额校验 + 库存原子扣减)。
/// 校验顺序 global → per-user → daily → 库存(全部在同一 `BEGIN IMMEDIATE`)。
/// `total_limit`/`per_user_limit` = None 不限;`daily_limit` = Some(N>0) 走日窗
/// 计数,None = 终身一次(历史语义)。
/// `(day_start, day_end)` 由调用方按业务时区给出(域内不再自算 UTC 日)。
#[allow(clippy::too_many_arguments)]
pub async fn claim_and_issue(
    pool: &SqlitePool,
    user_id: &str,
    source: ClaimSource,
    items: &[IssueItem],
    evidence: &serde_json::Value,
    total_limit: Option<i64>,
    per_user_limit: Option<i64>,
    daily_limit: Option<i64>,
    day_start: i64,
    day_end: i64,
    now: i64,
) -> Result<ClaimOutcome, RewardError> {
    if items.is_empty() {
        return Err(RewardError::NoRewards);
    }
    let column = source.column();
    let source_id = source.id();
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    if let Some(limit) = total_limit {
        let sql = format!("SELECT COUNT(*) FROM reward_claims WHERE {column} = ?");
        let count: i64 = sqlx::query_scalar(&sql)
            .bind(source_id)
            .fetch_one(&mut *tx)
            .await?;
        if count >= limit {
            return Err(RewardError::TotalLimitReached);
        }
    }
    let sql = format!("SELECT COUNT(*) FROM reward_claims WHERE user_id = ? AND {column} = ?");
    let user_count: i64 = sqlx::query_scalar(&sql)
        .bind(user_id)
        .bind(source_id)
        .fetch_one(&mut *tx)
        .await?;
    if let Some(limit) = per_user_limit {
        if user_count >= limit {
            return Err(RewardError::PerUserLimitReached);
        }
    }
    if let Some(limit) = daily_limit.filter(|n| *n > 0) {
        let sql = format!(
            "SELECT COUNT(*) FROM reward_claims \
             WHERE user_id = ? AND {column} = ? AND claimed_at >= ? AND claimed_at < ?"
        );
        let count: i64 = sqlx::query_scalar(&sql)
            .bind(user_id)
            .bind(source_id)
            .bind(day_start)
            .bind(day_end)
            .fetch_one(&mut *tx)
            .await?;
        if count >= limit {
            return Err(RewardError::DailyLimitReached);
        }
    } else if per_user_limit.is_none() && user_count > 0 {
        return Err(RewardError::AlreadyClaimed);
    }
    // 库存原子扣减:任一奖励项发完 ⇒ 整单失败回滚。
    for item in items {
        let available: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM reward_items WHERE id = ? \
             AND (stock_total IS NULL OR stock_used < stock_total)",
        )
        .bind(item.item_id)
        .fetch_one(&mut *tx)
        .await?;
        if available == 0 {
            return Err(RewardError::OutOfStock);
        }
        sqlx::query("UPDATE reward_items SET stock_used = stock_used + 1 WHERE id = ?")
            .bind(item.item_id)
            .execute(&mut *tx)
            .await?;
    }
    let claim_uid = format!("rc_{}", uuid::Uuid::now_v7().simple());
    let sql = format!(
        "INSERT INTO reward_claims (claim_uid, user_id, {column}, evidence, claimed_at) \
         VALUES (?, ?, ?, ?, ?) RETURNING id"
    );
    let claim_id: i64 = sqlx::query_scalar(&sql)
        .bind(&claim_uid)
        .bind(user_id)
        .bind(source_id)
        .bind(evidence.to_string())
        .bind(now)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| {
            if is_unique(&e) {
                RewardError::AlreadyClaimed
            } else {
                RewardError::Sql(e)
            }
        })?;

    let mut cards = Vec::with_capacity(items.len());
    for item in items {
        let card_uid = format!("qc_{}", uuid::Uuid::now_v7().simple());
        let expires_at = if item.valid_days > 0 {
            Some(now + item.valid_days * 86_400)
        } else {
            None
        };
        let card_id: i64 = sqlx::query_scalar(
            "INSERT INTO quota_cards \
             (card_uid, user_id, item_id, claim_id, title, tokens_total, tokens_used, valid_from, expires_at, created_at) \
             VALUES (?, ?, ?, ?, ?, ?, 0, ?, ?, ?) RETURNING id",
        )
        .bind(&card_uid)
        .bind(user_id)
        .bind(item.item_id)
        .bind(claim_id)
        .bind(&item.title)
        .bind(item.tokens)
        .bind(now)
        .bind(expires_at)
        .bind(now)
        .fetch_one(&mut *tx)
        .await?;
        if !item.models.is_empty() {
            let mut sql = String::from(
                "INSERT INTO quota_card_models (card_id, virtual_model_id, name_snapshot) VALUES ",
            );
            for n in 0..item.models.len() {
                if n > 0 {
                    sql.push(',');
                }
                sql.push_str("(?, ?, ?)");
            }
            let mut q = sqlx::query(&sql);
            for (model_id, name) in &item.models {
                q = q.bind(card_id).bind(model_id).bind(name);
            }
            q.execute(&mut *tx).await?;
        }
        cards.push(QuotaCardRow {
            id: card_id,
            card_uid,
            user_id: user_id.to_string(),
            item_id: Some(item.item_id),
            claim_id: Some(claim_id),
            title: item.title.clone(),
            tokens_total: item.tokens,
            tokens_used: 0,
            valid_from: now,
            expires_at,
            revoked_at: None,
            created_at: now,
        });
    }
    tx.commit().await?;
    Ok(ClaimOutcome {
        claim_id,
        claim_uid,
        cards,
    })
}

pub async fn list_claims_admin(
    pool: &SqlitePool,
    limit: i64,
    offset: i64,
) -> Result<(Vec<RewardClaimRow>, i64), RewardError> {
    let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM reward_claims")
        .fetch_one(pool)
        .await?;
    let rows = sqlx::query_as::<_, RewardClaimRow>(
        "SELECT id, claim_uid, user_id, task_id, drop_id, evidence, claimed_at FROM reward_claims \
         ORDER BY id DESC LIMIT ? OFFSET ?",
    )
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?;
    Ok((rows, total))
}

pub async fn count_claims_of_task(pool: &SqlitePool, task_id: i64) -> Result<i64, RewardError> {
    Ok(
        sqlx::query_scalar("SELECT COUNT(*) FROM reward_claims WHERE task_id = ?")
            .bind(task_id)
            .fetch_one(pool)
            .await?,
    )
}

// ─── 额度卡 ──────────────────────────────────────────────────────────────────

pub async fn list_cards_user(
    pool: &SqlitePool,
    user_id: &str,
    limit: i64,
    offset: i64,
) -> Result<(Vec<QuotaCardRow>, i64), RewardError> {
    let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM quota_cards WHERE user_id = ?")
        .bind(user_id)
        .fetch_one(pool)
        .await?;
    let sql = format!(
        "SELECT {CARD_COLS} FROM quota_cards WHERE user_id = ? ORDER BY id DESC LIMIT ? OFFSET ?"
    );
    let rows = sqlx::query_as::<_, QuotaCardRow>(&sql)
        .bind(user_id)
        .bind(limit)
        .bind(offset)
        .fetch_all(pool)
        .await?;
    Ok((rows, total))
}

pub async fn get_card_user(
    pool: &SqlitePool,
    user_id: &str,
    card_id: i64,
) -> Result<Option<QuotaCardRow>, RewardError> {
    let sql = format!("SELECT {CARD_COLS} FROM quota_cards WHERE id = ? AND user_id = ?");
    Ok(sqlx::query_as::<_, QuotaCardRow>(&sql)
        .bind(card_id)
        .bind(user_id)
        .fetch_optional(pool)
        .await?)
}

pub async fn list_cards_admin(
    pool: &SqlitePool,
    limit: i64,
    offset: i64,
) -> Result<(Vec<QuotaCardRow>, i64), RewardError> {
    let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM quota_cards")
        .fetch_one(pool)
        .await?;
    let sql = format!("SELECT {CARD_COLS} FROM quota_cards ORDER BY id DESC LIMIT ? OFFSET ?");
    let rows = sqlx::query_as::<_, QuotaCardRow>(&sql)
        .bind(limit)
        .bind(offset)
        .fetch_all(pool)
        .await?;
    Ok((rows, total))
}

/// 卡 → 模型(单查 IN;空输入零查询)。名称取发卡快照。
pub async fn card_models(
    pool: &SqlitePool,
    card_ids: &[i64],
) -> Result<HashMap<i64, Vec<(i64, String)>>, RewardError> {
    if card_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let mut sql = String::from(
        "SELECT card_id, virtual_model_id, name_snapshot FROM quota_card_models WHERE card_id IN (",
    );
    for n in 0..card_ids.len() {
        if n > 0 {
            sql.push(',');
        }
        sql.push('?');
    }
    sql.push_str(") ORDER BY card_id, virtual_model_id");
    let mut q = sqlx::query(&sql);
    for id in card_ids {
        q = q.bind(id);
    }
    let rows = q.fetch_all(pool).await?;
    let mut out: HashMap<i64, Vec<(i64, String)>> = HashMap::new();
    for r in rows {
        out.entry(r.get::<i64, _>("card_id"))
            .or_default()
            .push((r.get("virtual_model_id"), r.get("name_snapshot")));
    }
    Ok(out)
}

pub async fn card_usage_paged(
    pool: &SqlitePool,
    card_id: i64,
    limit: i64,
    offset: i64,
) -> Result<(Vec<QuotaCardUsageRow>, i64), RewardError> {
    let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM quota_card_usage WHERE card_id = ?")
        .bind(card_id)
        .fetch_one(pool)
        .await?;
    let rows = sqlx::query_as::<_, QuotaCardUsageRow>(
        "SELECT id, card_id, request_id, virtual_model_id, tokens, covered_micros, created_at \
         FROM quota_card_usage WHERE card_id = ? ORDER BY id DESC LIMIT ? OFFSET ?",
    )
    .bind(card_id)
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?;
    Ok((rows, total))
}

/// 命中选择:用户 + 模型 + 未撤销/未耗尽/未过期 ⇒ 先到期先出。
pub async fn eligible_card_tx(
    conn: &mut SqliteConnection,
    user_id: &str,
    virtual_model_id: i64,
    now: i64,
) -> Result<Option<CardPick>, sqlx::Error> {
    let row: Option<(i64, i64)> = sqlx::query_as(
        "SELECT c.id, c.tokens_total - c.tokens_used AS remaining \
         FROM quota_cards c JOIN quota_card_models m ON m.card_id = c.id \
         WHERE c.user_id = ?1 AND m.virtual_model_id = ?2 \
           AND c.revoked_at IS NULL AND c.tokens_used < c.tokens_total \
           AND c.valid_from <= ?3 AND (c.expires_at IS NULL OR c.expires_at > ?3) \
         ORDER BY COALESCE(c.expires_at, 9223372036854775807) ASC, c.id ASC LIMIT 1",
    )
    .bind(user_id)
    .bind(virtual_model_id)
    .bind(now)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(row.map(|(card_id, remaining)| CardPick { card_id, remaining }))
}

/// 池版本(准入面只读点查;内部取一条连接)。
pub async fn eligible_card(
    pool: &SqlitePool,
    user_id: &str,
    virtual_model_id: i64,
    now: i64,
) -> Result<Option<CardPick>, sqlx::Error> {
    let mut conn = pool.acquire().await?;
    eligible_card_tx(&mut conn, user_id, virtual_model_id, now).await
}

/// 同事务消费:`tokens` 已被调用方钳到 `remaining`;条件 UPDATE 守上界,
/// `request_id` 唯一 = 幂等。返回是否真的扣减(卡已耗尽/请求已记账 ⇒ false)。
pub async fn consume_tx(
    conn: &mut SqliteConnection,
    pick: CardPick,
    request_id: &str,
    virtual_model_id: i64,
    tokens: i64,
    covered_micros: i64,
    now: i64,
) -> Result<bool, sqlx::Error> {
    if tokens <= 0 || covered_micros <= 0 {
        return Ok(false);
    }
    let seen: Option<i64> =
        sqlx::query_scalar("SELECT 1 FROM quota_card_usage WHERE request_id = ?")
            .bind(request_id)
            .fetch_optional(&mut *conn)
            .await?;
    if seen.is_some() {
        return Ok(false);
    }
    let tokens = tokens.min(pick.remaining).max(0);
    if tokens == 0 {
        return Ok(false);
    }
    let updated = sqlx::query(
        "UPDATE quota_cards SET tokens_used = tokens_used + ?1 \
         WHERE id = ?2 AND revoked_at IS NULL AND tokens_used + ?1 <= tokens_total",
    )
    .bind(tokens)
    .bind(pick.card_id)
    .execute(&mut *conn)
    .await?
    .rows_affected();
    if updated == 0 {
        return Ok(false);
    }
    sqlx::query(
        "INSERT INTO quota_card_usage (card_id, request_id, virtual_model_id, tokens, covered_micros, created_at) \
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(pick.card_id)
    .bind(request_id)
    .bind(virtual_model_id)
    .bind(tokens)
    .bind(covered_micros)
    .bind(now)
    .execute(&mut *conn)
    .await?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::sqlite::SqliteConnectOptions;
    use sqlx::Connection;

    async fn setup() -> (SqlitePool, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.db");
        let options = SqliteConnectOptions::new()
            .filename(&path)
            .create_if_missing(true);
        {
            let mut conn = sqlx::SqliteConnection::connect_with(&options)
                .await
                .unwrap();
            sqlx::raw_sql(include_str!("../../../db/schema_baseline.sql"))
                .execute(&mut conn)
                .await
                .unwrap();
            sqlx::raw_sql("PRAGMA user_version = 13;")
                .execute(&mut conn)
                .await
                .unwrap();
            conn.close().await.unwrap();
        }
        let pool = sqlx::SqlitePool::connect_with(options).await.unwrap();
        (pool, dir)
    }

    async fn seed_item(pool: &SqlitePool, code: &str, tokens: i64, days: i64) -> i64 {
        create_item(
            pool,
            &ItemUpsert {
                code,
                title: "测试额度卡",
                tokens,
                valid_days: days,
                is_enabled: true,
                stock_total: None,
                model_ids: &[7, 8],
                now: 1000,
            },
        )
        .await
        .unwrap()
    }

    async fn seed_gate(
        pool: &SqlitePool,
        code: &str,
        kind: &str,
        params: serde_json::Value,
    ) -> i64 {
        let raw = params.to_string();
        create_gate(
            pool,
            &GateUpsert {
                code,
                kind,
                params: &raw,
                title: "",
                description: "",
                is_enabled: true,
                now: 1000,
            },
        )
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn claim_is_idempotent_and_snapshots_models() {
        let (pool, _dir) = setup().await;
        let item = seed_item(&pool, "it1", 1000, 30).await;
        let gate = seed_gate(
            &pool,
            "g-token",
            "token_usage",
            serde_json::json!({"tokens": 10}),
        )
        .await;
        let task = create_task(
            &pool,
            &TaskUpsert {
                code: "t1",
                gate_ids: &[gate],
                title: "",
                description: "",
                starts_at: None,
                ends_at: None,
                is_enabled: true,
                daily_limit: None,
                total_limit: None,
                per_user_limit: None,
                item_ids: &[item],
                now: 1000,
            },
        )
        .await
        .unwrap();
        let grants = grants_for_task(&pool, task).await.unwrap();
        assert_eq!(grants.len(), 1);
        let issue = vec![IssueItem {
            item_id: grants[0].id,
            title: grants[0].title.clone(),
            tokens: grants[0].tokens,
            valid_days: grants[0].valid_days,
            models: vec![(7, "m7".into()), (8, "m8".into())],
        }];
        let out = claim_and_issue(
            &pool,
            "u1",
            ClaimSource::Task(task),
            &issue,
            &serde_json::json!({"kind":"token_usage"}),
            None,
            None,
            None,
            0,
            86_400,
            2000,
        )
        .await
        .unwrap();
        assert_eq!(out.cards.len(), 1);
        assert_eq!(out.cards[0].expires_at, Some(2000 + 30 * 86400));
        let models = card_models(&pool, &[out.cards[0].id]).await.unwrap();
        assert_eq!(models[&out.cards[0].id].len(), 2);
        let again = claim_and_issue(
            &pool,
            "u1",
            ClaimSource::Task(task),
            &issue,
            &serde_json::json!({}),
            None,
            None,
            None,
            0,
            86_400,
            2001,
        )
        .await;
        assert!(matches!(again, Err(RewardError::AlreadyClaimed)));
        // 他人可领
        claim_and_issue(
            &pool,
            "u2",
            ClaimSource::Task(task),
            &issue,
            &serde_json::json!({}),
            None,
            None,
            None,
            0,
            86_400,
            2002,
        )
        .await
        .unwrap();
    }

    /// WO-164 令⑨:库存原子扣减 + 每人每日限领(默认档仍终身一次)。
    #[tokio::test]
    async fn stock_and_daily_limit() {
        let (pool, _dir) = setup().await;
        let item = create_item(
            &pool,
            &ItemUpsert {
                code: "limited",
                title: "limited",
                tokens: 10,
                valid_days: 1,
                is_enabled: true,
                stock_total: Some(1),
                model_ids: &[7],
                now: 10_000,
            },
        )
        .await
        .unwrap();
        let gate = seed_gate(
            &pool,
            "g-provider",
            "provider_bound",
            serde_json::json!({"provider": "github"}),
        )
        .await;
        let task = create_task(
            &pool,
            &TaskUpsert {
                code: "t-limited",
                gate_ids: &[gate],
                starts_at: None,
                ends_at: None,
                title: "",
                description: "",
                is_enabled: true,
                daily_limit: None,
                total_limit: None,
                per_user_limit: None,
                item_ids: &[item],
                now: 10_000,
            },
        )
        .await
        .unwrap();
        let issue = vec![IssueItem {
            item_id: item,
            title: "x".into(),
            tokens: 10,
            valid_days: 1,
            models: vec![(7, "m".into())],
        }];
        // 库存=1 并发抢:恰好一条成功(原子扣减 `stock_used < stock_total` 守卫;WAL 写串行)
        let params = serde_json::json!({});
        let (a, b) = tokio::join!(
            claim_and_issue(
                &pool,
                "u1",
                ClaimSource::Task(task),
                &issue,
                &params,
                None,
                None,
                None,
                0,
                86_400,
                10_000
            ),
            claim_and_issue(
                &pool,
                "u2",
                ClaimSource::Task(task),
                &issue,
                &params,
                None,
                None,
                None,
                0,
                86_400,
                10_001
            ),
        );
        assert_eq!(
            [a.is_ok(), b.is_ok()].iter().filter(|ok| **ok).count(),
            1,
            "并发抢 1 份只成功 1 次"
        );
        assert!(matches!(a.err().or(b.err()), Some(RewardError::OutOfStock)));

        // 每日限领:同一任务 daily_limit=1,同日第二次拒绝,次日放行
        let daily_item = create_item(
            &pool,
            &ItemUpsert {
                code: "daily",
                title: "daily",
                tokens: 10,
                valid_days: 1,
                is_enabled: true,
                stock_total: None,
                model_ids: &[7],
                now: 10_000,
            },
        )
        .await
        .unwrap();
        let gate = seed_gate(
            &pool,
            "g-provider-daily",
            "provider_bound",
            serde_json::json!({"provider": "github"}),
        )
        .await;
        let daily_task = create_task(
            &pool,
            &TaskUpsert {
                code: "t-daily",
                gate_ids: &[gate],
                starts_at: None,
                ends_at: None,
                title: "",
                description: "",
                is_enabled: true,
                daily_limit: Some(1),
                total_limit: None,
                per_user_limit: None,
                item_ids: &[daily_item],
                now: 10_000,
            },
        )
        .await
        .unwrap();
        let daily_issue = vec![IssueItem {
            item_id: daily_item,
            title: "daily".into(),
            tokens: 10,
            valid_days: 1,
            models: vec![(7, "m".into())],
        }];
        let day = 86_400 * 20;
        claim_and_issue(
            &pool,
            "u1",
            ClaimSource::Task(daily_task),
            &daily_issue,
            &serde_json::json!({}),
            None,
            None,
            Some(1),
            day,
            day + 86_400,
            day,
        )
        .await
        .unwrap();
        let again = claim_and_issue(
            &pool,
            "u1",
            ClaimSource::Task(daily_task),
            &daily_issue,
            &serde_json::json!({}),
            None,
            None,
            Some(1),
            day,
            day + 86_400,
            day + 10,
        )
        .await;
        assert!(matches!(again, Err(RewardError::DailyLimitReached)));
        claim_and_issue(
            &pool,
            "u1",
            ClaimSource::Task(daily_task),
            &daily_issue,
            &serde_json::json!({}),
            None,
            None,
            Some(1),
            day + 86_400,
            day + 2 * 86_400,
            day + 86_400,
        )
        .await
        .unwrap();
    }

    /// v25 限额:global → per-user → daily 顺序;NULL = 不限。
    #[tokio::test]
    async fn total_and_per_user_limits_stack_with_daily() {
        let (pool, _dir) = setup().await;
        let item = seed_item(&pool, "lim-item", 10, 1).await;
        let gate = seed_gate(
            &pool,
            "g-lim",
            "provider_bound",
            serde_json::json!({"provider": "github"}),
        )
        .await;
        let issue = vec![IssueItem {
            item_id: item,
            title: "lim".into(),
            tokens: 10,
            valid_days: 1,
            models: vec![(7, "m".into())],
        }];
        let task =
            |code: &'static str, total: Option<i64>, per_user: Option<i64>, daily: Option<i64>| {
                let pool = pool.clone();
                async move {
                    create_task(
                        &pool,
                        &TaskUpsert {
                            code,
                            gate_ids: &[gate],
                            title: "lim",
                            description: "",
                            starts_at: None,
                            ends_at: None,
                            is_enabled: true,
                            daily_limit: daily,
                            total_limit: total,
                            per_user_limit: per_user,
                            item_ids: &[item],
                            now: 1000,
                        },
                    )
                    .await
                    .unwrap()
                }
            };
        let claim = |user: &'static str,
                     task: i64,
                     total: Option<i64>,
                     per_user: Option<i64>,
                     daily: Option<i64>,
                     now: i64| {
            let pool = pool.clone();
            let issue = issue.clone();
            async move {
                claim_and_issue(
                    &pool,
                    user,
                    ClaimSource::Task(task),
                    &issue,
                    &serde_json::json!({}),
                    total,
                    per_user,
                    daily,
                    now - now % 86_400,
                    now - now % 86_400 + 86_400,
                    now,
                )
                .await
            }
        };

        // global 顺序:不同用户各领 1 次;第 3 人 ⇒ TotalLimitReached。
        let t = task("t-total", Some(2), None, None).await;
        claim("u1", t, Some(2), None, None, 1000).await.unwrap();
        claim("u2", t, Some(2), None, None, 1100).await.unwrap();
        assert!(matches!(
            claim("u3", t, Some(2), None, None, 1200).await,
            Err(RewardError::TotalLimitReached)
        ));
        // global 并发:上限 1,两人同抢恰一成功。
        let t = task("t-total-race", Some(1), None, None).await;
        let (a, b) = tokio::join!(
            claim("u4", t, Some(1), None, None, 2000),
            claim("u5", t, Some(1), None, None, 2001)
        );
        assert_eq!(
            [a.is_ok(), b.is_ok()].iter().filter(|ok| **ok).count(),
            1,
            "global 上限 1 并发只成功 1 次"
        );
        assert!(matches!(
            a.err().or(b.err()),
            Some(RewardError::TotalLimitReached)
        ));

        // per-user 终身上限:同一用户可领 2 次,第 3 次拒绝。
        let t = task("t-per-user", None, Some(2), None).await;
        claim("u6", t, None, Some(2), None, 3000).await.unwrap();
        claim("u6", t, None, Some(2), None, 3001).await.unwrap();
        assert!(matches!(
            claim("u6", t, None, Some(2), None, 3002).await,
            Err(RewardError::PerUserLimitReached)
        ));

        // daily 与 per-user 叠加:per-user 2 / daily 1 ⇒ 同日第二次 daily,
        // 次日放行,第三日 per-user 先于 daily 拒绝。
        let t = task("t-stack", None, Some(2), Some(1)).await;
        claim("u7", t, None, Some(2), Some(1), 86_400)
            .await
            .unwrap();
        assert!(matches!(
            claim("u7", t, None, Some(2), Some(1), 86_410).await,
            Err(RewardError::DailyLimitReached)
        ));
        claim("u7", t, None, Some(2), Some(1), 2 * 86_400)
            .await
            .unwrap();
        assert!(matches!(
            claim("u7", t, None, Some(2), Some(1), 3 * 86_400).await,
            Err(RewardError::PerUserLimitReached)
        ));

        // NULL 不限:total/per-user 皆 NULL 时仅受 daily 约束(非终身一次)。
        let t = task("t-null", None, None, Some(3)).await;
        for now in [10_000, 10_001, 10_002] {
            claim("u8", t, None, None, Some(3), now).await.unwrap();
        }
        assert!(matches!(
            claim("u8", t, None, None, Some(3), 10_003).await,
            Err(RewardError::DailyLimitReached)
        ));
    }

    #[tokio::test]
    async fn eligible_and_consume_respect_order_and_bounds() {
        let (pool, _dir) = setup().await;
        let item_short = create_item(
            &pool,
            &ItemUpsert {
                code: "short",
                title: "short",
                tokens: 10,
                valid_days: 1,
                is_enabled: true,
                stock_total: None,
                model_ids: &[7],
                now: 1000,
            },
        )
        .await
        .unwrap();
        let item_long = create_item(
            &pool,
            &ItemUpsert {
                code: "long",
                title: "long",
                tokens: 20,
                valid_days: 10,
                is_enabled: true,
                stock_total: None,
                model_ids: &[7],
                now: 1000,
            },
        )
        .await
        .unwrap();
        let gate = seed_gate(
            &pool,
            "g-provider",
            "provider_bound",
            serde_json::json!({"provider": "github"}),
        )
        .await;
        for item in [item_short, item_long] {
            let task = create_task(
                &pool,
                &TaskUpsert {
                    code: &format!("t{item}"),
                    gate_ids: &[gate],
                    starts_at: None,
                    ends_at: None,
                    title: "",
                    description: "",
                    is_enabled: true,
                    daily_limit: None,
                    total_limit: None,
                    per_user_limit: None,
                    item_ids: &[item],
                    now: 1000,
                },
            )
            .await
            .unwrap();
            claim_and_issue(
                &pool,
                "u1",
                ClaimSource::Task(task),
                &[IssueItem {
                    item_id: item,
                    title: "x".into(),
                    tokens: if item == item_short { 10 } else { 20 },
                    valid_days: if item == item_short { 1 } else { 10 },
                    models: vec![(7, "m".into())],
                }],
                &serde_json::json!({}),
                None,
                None,
                None,
                0,
                86_400,
                1000,
            )
            .await
            .unwrap();
        }
        let pick = eligible_card(&pool, "u1", 7, 1001).await.unwrap().unwrap();
        assert_eq!(pick.remaining, 10, "先到期先出");
        let mut conn = pool.acquire().await.unwrap();
        assert!(consume_tx(&mut conn, pick, "req1", 7, 4, 40, 1002)
            .await
            .unwrap());
        assert!(
            !consume_tx(&mut conn, pick, "req1", 7, 4, 40, 1003)
                .await
                .unwrap(),
            "同请求号零二次扣减"
        );
        drop(conn);
        let pick2 = eligible_card(&pool, "u1", 7, 1004).await.unwrap().unwrap();
        assert_eq!(pick2.remaining, 6);
        // 钳到剩余
        let mut conn = pool.acquire().await.unwrap();
        assert!(consume_tx(&mut conn, pick2, "req2", 7, 99, 990, 1005)
            .await
            .unwrap());
        drop(conn);
        let pick3 = eligible_card(&pool, "u1", 7, 1006).await.unwrap().unwrap();
        assert_eq!(pick3.remaining, 20, "短卡耗尽后轮到长卡");
        // 过期后不再命中
        // 短卡过期后(5 天)只剩长卡;长期(100 天)两张都过期
        let pick4 = eligible_card(&pool, "u1", 7, 1000 + 5 * 86400)
            .await
            .unwrap();
        assert_eq!(pick4.unwrap().remaining, 20);
        assert!(eligible_card(&pool, "u1", 7, 1000 + 100 * 86400)
            .await
            .unwrap()
            .is_none());
    }

    #[tokio::test]
    async fn admin_lists_and_soft_delete() {
        let (pool, _dir) = setup().await;
        let item = seed_item(&pool, "it1", 10, 0).await;
        let gate = seed_gate(
            &pool,
            "g-client",
            "client_call",
            serde_json::json!({"client": "claudecode"}),
        )
        .await;
        let task = create_task(
            &pool,
            &TaskUpsert {
                code: "t1",
                gate_ids: &[gate],
                starts_at: None,
                ends_at: None,
                title: "标题",
                description: "说明",
                is_enabled: true,
                daily_limit: None,
                total_limit: None,
                per_user_limit: None,
                item_ids: &[item],
                now: 1000,
            },
        )
        .await
        .unwrap();
        let (tasks, total) = list_tasks_admin(&pool, 10, 0, None).await.unwrap();
        assert_eq!(total, 1);
        assert_eq!(
            list_tasks_admin(&pool, 10, 0, Some("标题"))
                .await
                .unwrap()
                .1,
            1
        );
        assert_eq!(
            list_tasks_admin(&pool, 10, 0, Some("missing"))
                .await
                .unwrap()
                .1,
            0
        );
        let gates = gates_for_task(&pool, tasks[0].id).await.unwrap();
        assert_eq!(gates[0].gate_kind, "client_call");
        soft_delete_task(&pool, task, 2000).await.unwrap();
        assert_eq!(list_tasks_admin(&pool, 10, 0, None).await.unwrap().1, 0);
        assert!(list_tasks_for_user(&pool, 1000).await.unwrap().is_empty());
        assert!(matches!(
            soft_delete_task(&pool, task, 2001).await,
            Err(RewardError::NotFound)
        ));
    }

    /// 业主令②:业务日界 = UTC+8;UTC 深夜仍属同一业务日,次日 00:00+08 才换窗。
    #[test]
    fn business_day_window_follows_utc8() {
        // 2026-09-15T00:00:00Z = 1789430400;减去 8h = 2026-09-14T16:00:00Z。
        let utc_midnight = 1_789_430_400i64;
        let (start, end) = business_day_window(utc_midnight, 480);
        assert_eq!(start, utc_midnight - 8 * 3600);
        assert_eq!(end, start + 86_400);
        // 业务日 00:00 前 1 秒(UTC+8)仍属于前一业务日。
        assert_eq!(
            business_day_window(utc_midnight - 8 * 3600 - 1, 480).0,
            start - 86_400
        );
        assert_eq!(next_reset_at(utc_midnight, 480), end);
        // UTC 零点 = 业务日 08:00,不是重置点。
        assert_ne!(next_reset_at(utc_midnight, 480), utc_midnight);
    }
}
