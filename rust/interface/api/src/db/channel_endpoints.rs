//! channel_endpoints 仓储(RECTIFY_V1 §5.2,迁移 008;CRAFT_V1 D2 内置化扩展,迁移 018):
//! 渠道接入点池 —— base_url + priority(数字小者先行)+ is_active。
//! CRAFT_V1 D2:`built_in = 1` 的行由厂商 manifest 内置模板种入,管理端仅可
//! 启停;`protocols`(JSON 数组,kebab-case)= 该接入点服务的出口协议集,
//! NULL = 不限协议。调用期由 invoker 按 `priority ASC, id ASC` 逐级故障转移
//! 并按物理模型协议过滤;管理端 CRUD 见 api/admin.rs 的 endpoints 子资源。

use hermes_core_data::TimeStamp;
use serde::Serialize;
use sqlx::FromRow;

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct ChannelEndpointRow {
    pub id: i64,
    pub channel_id: i64,
    pub base_url: String,
    pub priority: i64,
    pub is_active: i64,
    /// CRAFT_V1 D2:出口协议集 JSON 数组;None = 不限协议
    pub protocols: Option<String>,
    /// CRAFT_V1 D2:内置标记(1 = manifest 模板种入,仅可启停)
    pub built_in: i64,
    pub created_at: TimeStamp,
    pub updated_at: TimeStamp,
}

impl ChannelEndpointRow {
    pub fn is_active(&self) -> bool {
        self.is_active != 0
    }

    pub fn is_builtin(&self) -> bool {
        self.built_in != 0
    }

    /// ACTINIUM_V1 D3:协议集解析(空/NULL/坏串 ⇒ 空集 = 不限协议)。
    pub fn protocols_vec(&self) -> Vec<String> {
        self.protocols
            .as_deref()
            .and_then(|raw| serde_json::from_str::<Vec<String>>(raw).ok())
            .unwrap_or_default()
    }

    /// CRAFT_V1 D2 调用期过滤:该接入点是否服务指定出口协议。
    /// protocols 为 NULL 或解析失败(防御)时视为不限。
    pub fn serves_protocol(&self, protocol: &str) -> bool {
        let Some(raw) = self.protocols.as_deref() else {
            return true;
        };
        match serde_json::from_str::<Vec<String>>(raw) {
            Ok(list) => list.iter().any(|p| p == protocol),
            Err(_) => true,
        }
    }
}

/// 显式列面(CURIUM D8 / CU-20):`SELECT *` 退役 —— 新列必须显式入列
/// (列表面即漂移守卫)。
const CHANNEL_ENDPOINT_COLS: &str =
    "id, channel_id, base_url, priority, is_active, created_at, updated_at, protocols, built_in";

pub async fn list_for_channel(
    pool: &sqlx::SqlitePool,
    channel_id: i64,
) -> Result<Vec<ChannelEndpointRow>, sqlx::Error> {
    // priority 升序为故障转移序;id 升序保证同优先级稳定排序
    sqlx::query_as(&format!(
        "SELECT {CHANNEL_ENDPOINT_COLS} FROM channel_endpoints WHERE channel_id = ? \
         ORDER BY priority ASC, id ASC"
    ))
    .bind(channel_id)
    .fetch_all(pool)
    .await
}

/// 调用期:仅活跃接入点,转移序(priority ASC, id ASC)。
pub async fn list_active_ordered(
    pool: &sqlx::SqlitePool,
    channel_id: i64,
) -> Result<Vec<ChannelEndpointRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT {CHANNEL_ENDPOINT_COLS} FROM channel_endpoints WHERE channel_id = ? AND is_active = 1 \
         ORDER BY priority ASC, id ASC"
    ))
    .bind(channel_id)
    .fetch_all(pool)
    .await
}

pub async fn find_by_id(
    pool: &sqlx::SqlitePool,
    channel_id: i64,
    id: i64,
) -> Result<Option<ChannelEndpointRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT {CHANNEL_ENDPOINT_COLS} FROM channel_endpoints WHERE id = ? AND channel_id = ?"
    ))
    .bind(id)
    .bind(channel_id)
    .fetch_optional(pool)
    .await
}

/// 执行器泛型:渠道创建事务内同批落首接入点(api 层)。
pub async fn create<'e, E: sqlx::Executor<'e, Database = sqlx::Sqlite>>(
    executor: E,
    channel_id: i64,
    base_url: &str,
    priority: i64,
    is_active: bool,
) -> Result<ChannelEndpointRow, sqlx::Error> {
    create_with_protocols(executor, channel_id, base_url, priority, is_active, None).await
}

/// 创建(NOVA_V1 D6:可选协议作用域)—— `protocols` = JSON 数组文本或 NULL
/// (不限);同一渠道按协议分址多主机(agness 式 openai 腿 /v1 根 + anthropic
/// 腿根域)的一等支持,调用期 invoker 按 `serves_protocol(egress)` 过滤。
pub async fn create_with_protocols<'e, E: sqlx::Executor<'e, Database = sqlx::Sqlite>>(
    executor: E,
    channel_id: i64,
    base_url: &str,
    priority: i64,
    is_active: bool,
    protocols: Option<&str>,
) -> Result<ChannelEndpointRow, sqlx::Error> {
    sqlx::query_as::<_, ChannelEndpointRow>(
        "INSERT INTO channel_endpoints (channel_id, base_url, priority, is_active, protocols) \
         VALUES (?, ?, ?, ?, ?) RETURNING *",
    )
    .bind(channel_id)
    .bind(base_url)
    .bind(priority)
    .bind(crate::db::b2i(is_active))
    .bind(protocols)
    .fetch_one(executor)
    .await
}

/// ACTINIUM_V1 D3/D4:接入点种入(**唯一写入口**,执行器泛型 ⇒ 创建事务与整表
/// 替换共用)。`built_in` 由声明派生(内建行 = 1、平台录入行 = 0),
/// `priority` 由调用方按声明序给出(`provider_instances::priority_of`)。
pub async fn seed<'e, E: sqlx::Executor<'e, Database = sqlx::Sqlite>>(
    executor: E,
    channel_id: i64,
    base_url: &str,
    priority: i64,
    is_active: bool,
    protocols: Option<&str>,
    built_in: bool,
) -> Result<ChannelEndpointRow, sqlx::Error> {
    sqlx::query_as::<_, ChannelEndpointRow>(
        "INSERT INTO channel_endpoints \
         (channel_id, base_url, priority, is_active, protocols, built_in) \
         VALUES (?, ?, ?, ?, ?, ?) RETURNING *",
    )
    .bind(channel_id)
    .bind(base_url)
    .bind(priority)
    .bind(crate::db::b2i(is_active))
    .bind(protocols)
    .bind(if built_in { 1_i64 } else { 0 })
    .fetch_one(executor)
    .await
}

/// CRAFT_V1 D2:内置模板种入(manifest 机械执行,零厂商名感知)。
/// built_in = 1、priority 固定 100(与既有种子行一致)、protocols 落 JSON 数组。
/// UNIQUE(channel_id, base_url) 幂等:同 URL 重复种入返回原行语义由调用方
/// 以 ON CONFLICT DO NOTHING + 复查处理(此处直接 INSERT,调用方先查)。
pub async fn create_builtin<'e, E: sqlx::Executor<'e, Database = sqlx::Sqlite>>(
    executor: E,
    channel_id: i64,
    base_url: &str,
    protocols: &str,
    is_active: bool,
) -> Result<ChannelEndpointRow, sqlx::Error> {
    sqlx::query_as::<_, ChannelEndpointRow>(
        "INSERT INTO channel_endpoints \
         (channel_id, base_url, priority, is_active, protocols, built_in) \
         VALUES (?, ?, 100, ?, ?, 1) RETURNING *",
    )
    .bind(channel_id)
    .bind(base_url)
    .bind(crate::db::b2i(is_active))
    .bind(protocols)
    .fetch_one(executor)
    .await
}

/// CRAFT_V1 D2:内置行存在性(种入幂等判定;Executor 泛型,事务内可用)。
pub async fn builtin_exists<'e, E: sqlx::Executor<'e, Database = sqlx::Sqlite>>(
    executor: E,
    channel_id: i64,
    base_url: &str,
) -> Result<bool, sqlx::Error> {
    let n: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM channel_endpoints \
         WHERE channel_id = ? AND base_url = ? AND built_in = 1",
    )
    .bind(channel_id)
    .bind(base_url)
    .fetch_one(executor)
    .await?;
    Ok(n > 0)
}

/// CRAFT_V1 D2:启用中的内置接入点数(≥1 保底校验数据源)。
pub async fn count_builtin_active(
    pool: &sqlx::SqlitePool,
    channel_id: i64,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM channel_endpoints \
         WHERE channel_id = ? AND built_in = 1 AND is_active = 1",
    )
    .bind(channel_id)
    .fetch_one(pool)
    .await
}

/// CRAFT_V1 D2:渠道启用接入点总数(内置厂商 ≥1 启用保底校验数据源)。
pub async fn count_active_for_channel(
    pool: &sqlx::SqlitePool,
    channel_id: i64,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM channel_endpoints WHERE channel_id = ? AND is_active = 1",
    )
    .bind(channel_id)
    .fetch_one(pool)
    .await
}

/// APOGEE_V1 D1.5:页内批量活跃接入点计数(单发 `GROUP BY`;N+1 清算)。
/// 语义与逐渠道 [`count_active_for_channel`] 等价;缺省 0。
pub async fn count_active_for(
    pool: &sqlx::SqlitePool,
    channel_ids: &[i64],
) -> Result<std::collections::HashMap<i64, i64>, sqlx::Error> {
    let mut out = std::collections::HashMap::new();
    if channel_ids.is_empty() {
        return Ok(out);
    }
    let mut f = hermes_core_data::Filter::new();
    f.cond("is_active = 1", None);
    f.cond_in(
        "channel_id",
        channel_ids
            .iter()
            .copied()
            .map(hermes_core_data::Bind::I64)
            .collect(),
    );
    let sql = format!(
        "SELECT channel_id, COUNT(*) FROM channel_endpoints{} GROUP BY channel_id",
        f.where_sql()
    );
    let rows: Vec<(i64, i64)> = hermes_core_data::bind_filter(sqlx::query_as(&sql), &f)
        .fetch_all(pool)
        .await?;
    for (id, n) in rows {
        out.insert(id, n);
    }
    Ok(out)
}

/// PATCH 语义:仅更新显式字段(base_url 缺省 = 保留)。
pub async fn update(
    pool: &sqlx::SqlitePool,
    channel_id: i64,
    id: i64,
    base_url: Option<&str>,
    priority: Option<i64>,
    is_active: Option<bool>,
) -> Result<Option<ChannelEndpointRow>, sqlx::Error> {
    update_with_protocols(pool, channel_id, id, base_url, priority, is_active, None).await
}

/// PATCH 语义(NOVA_V1 D6):`protocols` = Some(JSON 串)整体替换 /
/// None = 保留(与 base_url 同款缺省语义;空数组 → NULL 不限由调用方归一)。
/// FORGE_V1 D5:Executor 泛型(批量事务内可用)。
pub async fn update_with_protocols<'e, E: sqlx::Executor<'e, Database = sqlx::Sqlite>>(
    executor: E,
    channel_id: i64,
    id: i64,
    base_url: Option<&str>,
    priority: Option<i64>,
    is_active: Option<bool>,
    protocols: Option<&str>,
) -> Result<Option<ChannelEndpointRow>, sqlx::Error> {
    sqlx::query_as::<_, ChannelEndpointRow>(
        "UPDATE channel_endpoints SET \
         base_url = COALESCE(?, base_url), \
         priority = COALESCE(?, priority), \
         is_active = COALESCE(?, is_active), \
         protocols = COALESCE(?, protocols), \
         updated_at = ? \
         WHERE id = ? AND channel_id = ? RETURNING *",
    )
    .bind(base_url)
    .bind(priority)
    .bind(is_active.map(crate::db::b2i))
    .bind(protocols)
    .bind(crate::db::now_epoch())
    .bind(id)
    .bind(channel_id)
    .fetch_optional(executor)
    .await
}

pub async fn delete(pool: &sqlx::SqlitePool, channel_id: i64, id: i64) -> Result<u64, sqlx::Error> {
    delete_exec(pool, channel_id, id).await
}

/// FORGE_V1 D5:纯行删除(Executor 泛型;批量事务内可用)。
pub async fn delete_exec<'e, E: sqlx::Executor<'e, Database = sqlx::Sqlite>>(
    executor: E,
    channel_id: i64,
    id: i64,
) -> Result<u64, sqlx::Error> {
    Ok(
        sqlx::query("DELETE FROM channel_endpoints WHERE id = ? AND channel_id = ?")
            .bind(id)
            .bind(channel_id)
            .execute(executor)
            .await?
            .rows_affected(),
    )
}

/// GRANITE_V1 D4(C15):内置行按渠道清删(vendor 切换重建;事务/池通吃)。
pub async fn delete_builtin_for_channel<'e, E: sqlx::Executor<'e, Database = sqlx::Sqlite>>(
    executor: E,
    channel_id: i64,
) -> Result<u64, sqlx::Error> {
    let res = sqlx::query("DELETE FROM channel_endpoints WHERE channel_id = ? AND built_in = 1")
        .bind(channel_id)
        .execute(executor)
        .await?;
    Ok(res.rows_affected())
}

/// GRANITE_V1 D4(C15):按 base_url 置内置行启停(账号类型变化语义;
/// 行保留,回切即恢复)。
pub async fn set_builtin_active_for_base<'e, E: sqlx::Executor<'e, Database = sqlx::Sqlite>>(
    executor: E,
    channel_id: i64,
    base_url: &str,
    is_active: bool,
    updated_at: TimeStamp,
) -> Result<u64, sqlx::Error> {
    let res = sqlx::query(
        "UPDATE channel_endpoints SET is_active = ?, updated_at = ? \
         WHERE channel_id = ? AND base_url = ? AND built_in = 1",
    )
    .bind(crate::db::b2i(is_active))
    .bind(updated_at)
    .bind(channel_id)
    .bind(base_url)
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}

// ─── ORION_V1 D2:启动期内置接入点模板对齐(零迁移的存量收敛)──────────────

/// ORION_V1 D2:内置行 protocols 原位更新(模板漂移收敛;启停态保留用户态)。
pub async fn update_builtin_protocols<'e, E: sqlx::Executor<'e, Database = sqlx::Sqlite>>(
    executor: E,
    channel_id: i64,
    base_url: &str,
    protocols: &str,
) -> Result<u64, sqlx::Error> {
    let res = sqlx::query(
        "UPDATE channel_endpoints SET protocols = ?, updated_at = ? \
         WHERE channel_id = ? AND base_url = ? AND built_in = 1",
    )
    .bind(protocols)
    .bind(crate::db::now_epoch())
    .bind(channel_id)
    .bind(base_url)
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}

/// ORION_V1 D2:按 base_url 删除内置行(模板不再声明;仅 built_in 行,
/// 手动行零触及)。
pub async fn delete_builtin_by_url<'e, E: sqlx::Executor<'e, Database = sqlx::Sqlite>>(
    executor: E,
    channel_id: i64,
    base_url: &str,
) -> Result<u64, sqlx::Error> {
    let res = sqlx::query(
        "DELETE FROM channel_endpoints \
         WHERE channel_id = ? AND base_url = ? AND built_in = 1",
    )
    .bind(channel_id)
    .bind(base_url)
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}

/// ORION_V1 D2:渠道启用接入点计数(事务内兜底校验;Executor 泛型;
/// FORGE_V1 D5 起批量停用保底亦消费,升 pub(crate))。
pub(crate) async fn count_active_exec<'e, E: sqlx::Executor<'e, Database = sqlx::Sqlite>>(
    executor: E,
    channel_id: i64,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM channel_endpoints WHERE channel_id = ? AND is_active = 1",
    )
    .bind(channel_id)
    .fetch_one(executor)
    .await
}

/// ORION_V1 D2:全量行读取(事务内;与 list_for_channel 同序)。
async fn list_rows_exec<'e, E: sqlx::Executor<'e, Database = sqlx::Sqlite>>(
    executor: E,
    channel_id: i64,
) -> Result<Vec<ChannelEndpointRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT * FROM channel_endpoints WHERE channel_id = ? \
         ORDER BY priority ASC, id ASC",
    )
    .bind(channel_id)
    .fetch_all(executor)
    .await
}

/// ORION_V1 D2:单渠道内置行向 manifest 模板对齐(幂等,单事务)。
///
/// 模板形态 = `(base_url, protocols, enabled_by_default)`,由装配层取自
/// 驱动 manifest(db 层零驱动依赖)。语义:
/// * 模板不再声明的内置行 → 删除(ORION D2 腿路径改声明式后,旧「按协议
///   分址 = 两条 base_url 行」存量收敛);
/// * url 命中的内置行 → protocols 原位更新(启停状态保留用户态);
/// * 模板缺失行 → 按 `enabled_by_default` 补种;
/// * 对齐后渠道零启用接入点 → 整体回滚(防御;管理面本就禁零启用)。
///
/// 返回变更行数(删 + 改 + 增);非内置厂商渠道由调用方跳过。
///
/// VANTAGE_V1 D5:`mode` 由厂商声明决定 —— `Full` = CRAFT_V1 D2 原语义(模板即
/// 权威:删未声明行 + 补种缺失行);`DriftOnly` = 接入点对管理员开放
/// (`endpoints_mutable = true`)⇒ 只漂移 protocols,**既不删也不复活**,
/// 管理员的增删是持久意图。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuiltinAlignMode {
    Full,
    DriftOnly,
}

pub async fn align_builtin_template(
    pool: &sqlx::SqlitePool,
    channel_id: i64,
    template: &[(String, Vec<String>, bool)],
    mode: BuiltinAlignMode,
) -> Result<usize, sqlx::Error> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let rows = list_rows_exec(&mut *tx, channel_id).await?;
    let builtin_rows: Vec<&ChannelEndpointRow> = rows.iter().filter(|r| r.is_builtin()).collect();
    let mut changed = 0usize;
    // ① 模板不再声明的内置行删除(仅 Full 模式;VANTAGE D5:接入点对管理员
    //    开放的厂商,其内置行是种子 —— 删除是持久意图,启动期不得复活)
    if matches!(mode, BuiltinAlignMode::Full) {
        for row in &builtin_rows {
            if !template.iter().any(|(url, _, _)| *url == row.base_url) {
                changed +=
                    delete_builtin_by_url(&mut *tx, channel_id, &row.base_url).await? as usize;
            }
        }
    }
    // ② url 命中 → protocols 漂移原位更新;③ 缺失 → 按 enabled_by_default 补种
    for (url, protocols, enabled_by_default) in template {
        // 模板数据源自编译期 manifest,序列化不可失败;回落形态与
        // admin.rs::builtin_protocols_json 一致
        let protocols_json = serde_json::to_string(protocols).unwrap_or_else(|_| "[]".to_string());
        match builtin_rows.iter().find(|r| r.base_url == *url) {
            Some(row) => {
                let current: Vec<String> = row
                    .protocols
                    .as_deref()
                    .and_then(|s| serde_json::from_str(s).ok())
                    .unwrap_or_default();
                if &current != protocols {
                    changed += update_builtin_protocols(&mut *tx, channel_id, url, &protocols_json)
                        .await? as usize;
                }
            }
            None if matches!(mode, BuiltinAlignMode::Full) => {
                create_builtin(
                    &mut *tx,
                    channel_id,
                    url,
                    &protocols_json,
                    *enabled_by_default,
                )
                .await?;
                changed += 1;
            }
            // DriftOnly:缺失行不复活(管理员删除即持久意图;VANTAGE D5)
            None => {}
        }
    }
    // ④ ≥1 启用兜底:对齐将造成零启用 → 整体回滚
    let active = count_active_exec(&mut *tx, channel_id).await?;
    if active == 0 && changed > 0 {
        tx.rollback().await?;
        return Ok(0);
    }
    tx.commit().await?;
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests_support::test_pool;

    async fn seed_channel(pool: &sqlx::SqlitePool) -> i64 {
        // FERRUM_V1 D3:vendor 名表退役 —— 仓储层建连接,owner 取夹具用户。
        let owner = crate::tests_support::seed_user(pool).await;
        crate::db::channels::create(pool, "ep-ch", &owner, "", true, "[]")
            .await
            .unwrap()
            .id
    }

    #[tokio::test]
    async fn crud_and_failover_ordering() {
        let (pool, _dir) = test_pool().await;
        let cid = seed_channel(&pool).await;
        let low = create(&pool, cid, "https://primary.example.com", 10, true)
            .await
            .unwrap();
        let mid = create(&pool, cid, "https://second.example.com", 50, true)
            .await
            .unwrap();
        create(&pool, cid, "https://disabled.example.com", 1, false)
            .await
            .unwrap();

        // 转移序:active 内 priority 升序,停用的不参与
        let active = list_active_ordered(&pool, cid).await.unwrap();
        let ids: Vec<i64> = active.iter().map(|r| r.id).collect();
        assert_eq!(ids, [low.id, mid.id]);

        // PATCH:只改 priority
        let updated = update(&pool, cid, mid.id, None, Some(1), None)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(updated.priority, 1);
        let active = list_active_ordered(&pool, cid).await.unwrap();
        assert_eq!(active[0].base_url, "https://second.example.com");

        // 同渠道同 base_url 冲突(UNIQUE)
        let dup = create(&pool, cid, "https://primary.example.com", 99, true).await;
        assert!(dup.is_err());

        // 删除(属主校验:跨渠道删必须 0 行)
        let cid2 = sqlx::query_scalar(
            "INSERT INTO channels (slug, user_agent) \
             SELECT 'ep-ch-2', '' FROM channels WHERE id = ? RETURNING id",
        )
        .bind(cid)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(delete(&pool, cid2, low.id).await.unwrap(), 0);
        assert_eq!(delete(&pool, cid, low.id).await.unwrap(), 1);
    }

    #[tokio::test]
    async fn builtin_seeding_and_protocol_scope() {
        // CRAFT_V1 D2:内置种入 + 协议作用域 + 保底计数
        let (pool, _dir) = test_pool().await;
        let cid = seed_channel(&pool).await;
        let builtin = create_builtin(
            &pool,
            cid,
            "https://opencode.ai/inference/v1",
            r#"["openai-completions","anthropic-messages"]"#,
            true,
        )
        .await
        .unwrap();
        assert!(builtin.is_builtin());
        assert_eq!(builtin.priority, 100);
        assert!(
            builtin_exists(&pool, cid, "https://opencode.ai/inference/v1")
                .await
                .unwrap()
        );
        // 协议作用域:声明的协议命中,未声明的不命中
        assert!(builtin.serves_protocol("openai-completions"));
        assert!(builtin.serves_protocol("anthropic-messages"));
        assert!(!builtin.serves_protocol("openai-responses"));
        // 非 NULL 但解析失败(防御)→ 视为不限
        let weird = create_builtin(&pool, cid, "https://x.example.com", "not-json", true)
            .await
            .unwrap();
        assert!(weird.serves_protocol("openai-responses"));
        // 手动行:NULL protocols = 不限协议
        let manual = create(&pool, cid, "https://custom.example.com", 10, true)
            .await
            .unwrap();
        assert!(!manual.is_builtin());
        assert!(manual.serves_protocol("openai-responses"));
        assert_eq!(count_builtin_active(&pool, cid).await.unwrap(), 2);
        // 停用内置行后保底计数回落
        update(&pool, cid, builtin.id, None, None, Some(false))
            .await
            .unwrap();
        assert_eq!(count_builtin_active(&pool, cid).await.unwrap(), 1);
    }

    #[tokio::test]
    async fn align_builtin_template_oracle() {
        // ORION_V1 D2:对齐 = 删未声明行 + protocols 漂移原位更新 + 缺失补种;
        // 手动行零触及;幂等
        let (pool, _dir) = test_pool().await;
        let cid = seed_channel(&pool).await;
        // 存量旧形态:双行按协议分址(CRAFT_V1 D5 deepseek 先例)
        create_builtin(
            &pool,
            cid,
            "https://api.deepseek.com",
            r#"["openai-completions"]"#,
            true,
        )
        .await
        .unwrap();
        create_builtin(
            &pool,
            cid,
            "https://api.deepseek.com/anthropic",
            r#"["anthropic-messages"]"#,
            true,
        )
        .await
        .unwrap();
        let manual = create(&pool, cid, "https://manual.example.com", 10, true)
            .await
            .unwrap();
        // 新模板:单行双协议(ORION D2 腿路径声明式)
        let template = vec![(
            "https://api.deepseek.com".to_string(),
            vec![
                "openai-completions".to_string(),
                "anthropic-messages".to_string(),
            ],
            true,
        )];
        let changed = align_builtin_template(&pool, cid, &template, BuiltinAlignMode::Full)
            .await
            .unwrap();
        assert_eq!(changed, 2); // 删 1(腿行)+ protocols 更新 1(主行)
        let rows = list_for_channel(&pool, cid).await.unwrap();
        let builtin: Vec<_> = rows.iter().filter(|r| r.is_builtin()).collect();
        assert_eq!(builtin.len(), 1);
        assert_eq!(builtin[0].base_url, "https://api.deepseek.com");
        assert!(builtin[0].serves_protocol("openai-completions"));
        assert!(builtin[0].serves_protocol("anthropic-messages"));
        assert!(builtin[0].is_active());
        // 手动行零触及
        assert!(rows.iter().any(|r| r.id == manual.id));
        // 幂等:二次对齐零变更
        assert_eq!(
            align_builtin_template(&pool, cid, &template, BuiltinAlignMode::Full)
                .await
                .unwrap(),
            0
        );
        // 缺失行按 enabled_by_default 补种
        let template2 = vec![
            template[0].clone(),
            (
                "https://api.b.ai/v1".to_string(),
                vec!["openai-completions".to_string()],
                false,
            ),
        ];
        assert_eq!(
            align_builtin_template(&pool, cid, &template2, BuiltinAlignMode::Full)
                .await
                .unwrap(),
            1
        );
        let seeded = list_for_channel(&pool, cid)
            .await
            .unwrap()
            .into_iter()
            .find(|r| r.base_url == "https://api.b.ai/v1")
            .unwrap();
        assert!(!seeded.is_active());
    }

    #[tokio::test]
    async fn align_drift_only_preserves_admin_intent() {
        // VANTAGE_V1 D5:endpoints_mutable 厂商的启动对齐退化为 DriftOnly ——
        // 被删内置行不复活、未声明行不删除、protocols 漂移仍然生效
        let (pool, _dir) = test_pool().await;
        let cid = seed_channel(&pool).await;
        create_builtin(&pool, cid, "https://zen.example.com", r#"[]"#, true)
            .await
            .unwrap();
        let stale = create_builtin(
            &pool,
            cid,
            "https://deleted.example.com",
            r#"["openai-completions"]"#,
            true,
        )
        .await
        .unwrap();
        // 管理员删除该行(池可维护)⇒ 对齐不得复活
        delete(&pool, cid, stale.id).await.unwrap();
        let template = vec![
            (
                "https://zen.example.com".to_string(),
                Vec::<String>::new(),
                true,
            ),
            (
                "https://other.example.com".to_string(),
                Vec::<String>::new(),
                true,
            ),
        ];
        // ① 缺失行补种 = 0(不复活);② 未声明行删除 = 0(不越权)
        let changed = align_builtin_template(&pool, cid, &template, BuiltinAlignMode::DriftOnly)
            .await
            .unwrap();
        assert_eq!(changed, 0, "DriftOnly 无漂移时零变更");
        assert_eq!(list_for_channel(&pool, cid).await.unwrap().len(), 1);
        assert!(!builtin_exists(&pool, cid, "https://other.example.com")
            .await
            .unwrap());
        // ③ protocols 漂移仍原位生效(驱动声明是协议作用域的权威)
        let drift = align_builtin_template(
            &pool,
            cid,
            &[(
                "https://zen.example.com".to_string(),
                vec!["anthropic-messages".to_string()],
                true,
            )],
            BuiltinAlignMode::DriftOnly,
        )
        .await
        .unwrap();
        assert_eq!(drift, 1, "protocols 漂移 = 1 行变更");
        let row = list_for_channel(&pool, cid)
            .await
            .unwrap()
            .into_iter()
            .find(|r| r.base_url == "https://zen.example.com")
            .unwrap();
        assert!(row.serves_protocol("anthropic-messages"));
        assert!(!row.serves_protocol("openai-completions"));
    }

    #[tokio::test]
    async fn align_rolls_back_when_would_leave_zero_active() {
        // ORION_V1 D2:对齐将造成零启用接入点 → 整体回滚(不删不改)
        let (pool, _dir) = test_pool().await;
        let cid = seed_channel(&pool).await;
        create_builtin(&pool, cid, "https://solo.example.com", r#"[]"#, true)
            .await
            .unwrap();
        // 空模板 = 删唯一内置行 → 零启用 → 回滚
        let changed = align_builtin_template(&pool, cid, &[], BuiltinAlignMode::Full)
            .await
            .unwrap();
        assert_eq!(changed, 0);
        assert!(builtin_exists(&pool, cid, "https://solo.example.com")
            .await
            .unwrap());
        let active = list_active_ordered(&pool, cid).await.unwrap();
        assert_eq!(active.len(), 1);
    }
}
