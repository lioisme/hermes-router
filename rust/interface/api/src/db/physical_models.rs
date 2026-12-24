//! physical_models 仓储(CHANNEL_V1 §3.1:channel_id/价格/config/is_active)。
//! 物理模型挂靠物理渠道。APEX_V1 D9(业主要求⑩):`source` 列退役(027)——
//! ZENITH D7 退役 `/sync` 后「手动/同步」不再驱动任何行为,纯历史展示标签。
//! RECTIFY_V1 D4(G-R11):vendor_model_id = 上游 wire 模型 ID(创建后不可变),
//! 是调用(invoke model 串)、目录对账的唯一功能锚点。
//! PINNACLE_V1 D4(业主要求④):显示名 `name` 列退役(028)——实体身份 =
//! wire 锚,排序/搜索/唯一性全按 `vendor_model_id`(idx_pm_vendor 为身份约束)。
//! PINNACLE_V1 D8(业主要求⑧):删除无限制 + 下游平台模型级联(029 归因
//! SET NULL 落定后,守卫整体退役,单实现 = `delete_cascade`)。
//! CALIBER_V1 D2:三价(input/output/cache,USD/1M)= 只读上游成本参考。
//! NOVA_V1 D4:`protocol` 单值列退役(025)—— 模型协议集 = 提供商有效集,
//! 运行时派生(`api::protocols::effective_protocols` 单源),零存储。
//! VERTEX_V1 D1(REQ-01/02,V9 能力无关):模态与长度元数据列(020/026)整体
//! 退役(031)—— 网关不感知模型能力,上游拒绝即错误透传。
//! NOBELIUM_V1 D3(第九十九次业主令②):**上游模型零参数终局** —— 三价参考列
//! 与 display_name/context_window/max_output_tokens/supports_image/reasoning
//! 随迁移 131 退役;实体仅保留技术身份(vendor_model_id)+ 技术寻址 config +
//! 运营启用位 is_active。计价/长度/能力一律住平台模型。

use serde::Serialize;
use serde_json::Value;
use sqlx::FromRow;

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct PhysicalModelRow {
    pub id: i64,
    /// DUBNIUM_V1 D4(令④):专业 ID(`mdl_<uuidv7>`;对外 DTO `id` 语义位载体)。
    pub model_uid: String,
    pub channel_id: i64,
    /// 上游 wire 模型 ID(实体唯一身份:创建后不可变;排序/搜索/唯一约束键)
    pub vendor_model_id: String,
    /// JSON 文本(SQLite TEXT 存储,BP §4 关键约束)
    pub config: String,
    pub is_active: i64,
}

impl PhysicalModelRow {
    pub fn config_json(&self) -> Value {
        serde_json::from_str(&self.config).unwrap_or_else(|_| Value::Object(Default::default()))
    }

    /// 转换为驱动层实体(BP §5.2 invoke 入参)。
    /// RECTIFY_V1 D4 + PINNACLE_V1 D4:name = vendor_model_id —— 发往上游的
    /// model 串(驱动侧实体零「显示名」概念,身份即 wire 锚)。
    /// NOVA_V1 D4:出口协议不再入实体 —— 调用期 `egress` 形参显式传递
    /// (Driver trait v4;模型协议集 = 提供商有效集运行时派生)。
    /// NOBELIUM_V1 D3:上游模型零参数 —— 价格字段随 wire 实体一并退役。
    pub fn to_domain(&self, vendor_name: &str) -> hermes_core_drivers::wire::PhysicalModel {
        hermes_core_drivers::wire::PhysicalModel {
            id: self.id,
            vendor_name: vendor_name.to_string(),
            name: self.vendor_model_id.clone(),
            config: self.config_json(),
        }
    }
}

/// DUBNIUM_V1 D4(令④):上游模型专业 ID 派生(应用层单源;前缀 `mdl_` + UUIDv7;
/// 迁移 137 背填为随机 UUID 形态,派生算法约束仅约束今后应用层写入)。
pub fn new_model_uid() -> String {
    format!("mdl_{}", uuid::Uuid::now_v7())
}

/// DUBNIUM_V1 D4:行 id → 专业 ID(路由行投影引用位;未命中 = None)。
pub async fn uid_of(pool: &sqlx::SqlitePool, id: i64) -> Option<String> {
    sqlx::query_scalar::<_, String>("SELECT model_uid FROM physical_models WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await
        .ok()
        .flatten()
}

/// 批量专业 ID(列表页零 N+1;空集零查询)。
pub async fn uids_of(
    pool: &sqlx::SqlitePool,
    ids: &[i64],
) -> Result<std::collections::HashMap<i64, String>, sqlx::Error> {
    if ids.is_empty() {
        return Ok(std::collections::HashMap::new());
    }
    let marks = vec!["?"; ids.len()].join(",");
    let sql = format!("SELECT id, model_uid FROM physical_models WHERE id IN ({marks})");
    let mut query = sqlx::query_as::<_, (i64, String)>(&sql);
    for id in ids {
        query = query.bind(id);
    }
    Ok(query.fetch_all(pool).await?.into_iter().collect())
}

/// DUBNIUM_V1 D4:按专业 ID 寻址(REST Path 换轨后的唯一外部寻址形态)。
pub async fn find_by_uid(
    pool: &sqlx::SqlitePool,
    uid: &str,
) -> Result<Option<PhysicalModelRow>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM physical_models WHERE model_uid = ?")
        .bind(uid)
        .fetch_optional(pool)
        .await
}

pub async fn list(pool: &sqlx::SqlitePool) -> Result<Vec<PhysicalModelRow>, sqlx::Error> {
    // PINNACLE_V1 D4:排序键 = wire 锚(R8 名称序口径随显示名退役平移;
    // COLLATE NOCASE 保持大小写不敏感的观感一致)
    sqlx::query_as("SELECT * FROM physical_models ORDER BY vendor_model_id COLLATE NOCASE, id")
        .fetch_all(pool)
        .await
}

pub async fn find_by_id(
    pool: &sqlx::SqlitePool,
    id: i64,
) -> Result<Option<PhysicalModelRow>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM physical_models WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await
}

/// 创建上游模型(NOBELIUM_V1 D3:上游零参数 —— 只写技术身份 + config + 启停;
/// 价格/展示名/长度/能力字段已随迁移 131 退役)。
/// APEX_V1 D9:`source` 形参随列退役;PINNACLE_V1 D4:`name` 形参随列退役。
/// Executor 泛型(PRISM_V1 D9):路由自定义输入的「自动建模型 + 建路由」
/// 同事务两步走。
pub async fn create(
    exec: impl sqlx::Executor<'_, Database = sqlx::Sqlite>,
    channel_id: i64,
    vendor_model_id: &str,
    config: &Value,
    is_active: bool,
) -> Result<PhysicalModelRow, sqlx::Error> {
    sqlx::query_as::<_, PhysicalModelRow>(
        "INSERT INTO physical_models (model_uid, channel_id, vendor_model_id, config, is_active) \
         VALUES (?, ?, ?, ?, ?) RETURNING *",
    )
    .bind(new_model_uid())
    .bind(channel_id)
    .bind(vendor_model_id)
    .bind(config.to_string())
    .bind(i64::from(is_active))
    .fetch_one(exec)
    .await
}

/// 按 `(channel_id, vendor_model_id)` 取一行（**唯一身份** = 该二元组）。
///
/// **ZINC_V1 D6**：一键对接要在事务内做「上游模型 upsert」，即先按唯一键探一次。
/// 判据 `C15`（api handler 禁内联 SQL）要求这段查询住 db 层 —— 住 handler 的版本
/// 会在审查里被拦（也确实该拦：SQL 与表结构相邻才可维护）。
pub async fn find_by_channel_and_vendor<'e, E>(
    exec: E,
    channel_id: i64,
    vendor_model_id: &str,
) -> Result<Option<PhysicalModelRow>, sqlx::Error>
where
    E: sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    sqlx::query_as("SELECT * FROM physical_models WHERE channel_id = ? AND vendor_model_id = ?")
        .bind(channel_id)
        .bind(vendor_model_id)
        .fetch_optional(exec)
        .await
}

/// 更新(PINNACLE_V1 D4:平台面显示名退役 —— 可写面 = 挂靠渠道/启停/config;
/// vendor_model_id 不可变(api 层拒改),UPDATE 不含该列。
/// NOVA_V1 D4:`protocol` 不再可写(列已随 025 退役,协议集 = 提供商有效集)。
/// NOBELIUM_V1 D3:上游零参数 —— 展示名/上下文/三价形参全部退役,可写面
/// 收敛为 `channel_id + config + is_active`。
pub async fn update(
    pool: &sqlx::SqlitePool,
    id: i64,
    channel_id: i64,
    config: &Value,
    is_active: bool,
) -> Result<Option<PhysicalModelRow>, sqlx::Error> {
    sqlx::query_as::<_, PhysicalModelRow>(
        "UPDATE physical_models SET channel_id = ?, config = ?, is_active = ? \
         WHERE id = ? RETURNING *",
    )
    .bind(channel_id)
    .bind(config.to_string())
    .bind(i64::from(is_active))
    .bind(id)
    .fetch_optional(pool)
    .await
}

/// 给定 id 集中当前启用的子集(单发;实例批量停用前的最后腿守卫用,
/// 已停用行不重复参与守卫 —— `offers_losing_last_leg` 的可服务谓词含
/// `pm.is_active = 1`,对已停用行会误报)。
/// DUBNIUM_V1 D4:专业 ID 集 → 行 id 集(set-based 单查;未命中静默剔除)。
pub async fn ids_for_uids(
    pool: &sqlx::SqlitePool,
    uids: &[String],
) -> Result<Vec<i64>, sqlx::Error> {
    if uids.is_empty() {
        return Ok(Vec::new());
    }
    let placeholders = std::iter::repeat_n("?", uids.len())
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!("SELECT id FROM physical_models WHERE model_uid IN ({placeholders})");
    let mut q = sqlx::query_scalar::<_, i64>(&sql);
    for uid in uids {
        q = q.bind(uid);
    }
    q.fetch_all(pool).await
}

pub async fn active_ids(pool: &sqlx::SqlitePool, ids: &[i64]) -> Result<Vec<i64>, sqlx::Error> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut qb =
        sqlx::QueryBuilder::new("SELECT id FROM physical_models WHERE is_active = 1 AND id IN (");
    let mut sep = qb.separated(", ");
    for id in ids {
        sep.push_bind(*id);
    }
    qb.push(")");
    qb.build_query_scalar::<i64>().fetch_all(pool).await
}

/// CALIFORNIUM_V1 D2(CF-05):批量启停 —— 单事务 set-based(`WHERE id IN (...)`),
/// 消 N 次独立写锁窗口;返回实改行数。空集零查询。
pub async fn batch_set_active(
    pool: &sqlx::SqlitePool,
    ids: &[i64],
    is_active: bool,
) -> Result<u64, sqlx::Error> {
    if ids.is_empty() {
        return Ok(0);
    }
    let mut qb = sqlx::QueryBuilder::new("UPDATE physical_models SET is_active = ");
    qb.push_bind(i64::from(is_active));
    qb.push(" WHERE id IN (");
    let mut sep = qb.separated(", ");
    for id in ids {
        sep.push_bind(*id);
    }
    qb.push(")");
    let r = qb.build().execute(pool).await?;
    Ok(r.rows_affected())
}

/// 行级启停:只翻转 is_active(插入走 create)。
/// `delete_cascade_tx`(事务内循环 = 单写锁窗口,与逐条 `delete_cascade_pool`
/// 的 N 次独立事务有本质区别);返回 (实删数, 移除路由腿数)。
/// 删除前把上游模型名快照补入历史行；分块事务，避免删除路径长写锁。
pub async fn backfill_model_name_snapshot(
    pool: &sqlx::SqlitePool,
    id: i64,
) -> Result<(), sqlx::Error> {
    const CHUNK: i64 = 5_000;
    loop {
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
        let n = sqlx::query(
            "UPDATE call_logs SET pm_name_snapshot = \
             (SELECT vendor_model_id FROM physical_models WHERE id = ?1) \
             WHERE id IN (SELECT id FROM call_logs \
                          WHERE physical_model_id = ?2 AND pm_name_snapshot IS NULL LIMIT ?3)",
        )
        .bind(id)
        .bind(id)
        .bind(CHUNK)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        tx.commit().await?;
        if n == 0 {
            break;
        }
        tokio::task::yield_now().await;
    }
    Ok(())
}

pub async fn delete_cascade_many_pool(
    pool: &sqlx::SqlitePool,
    ids: &[i64],
) -> Result<(usize, usize), sqlx::Error> {
    if ids.is_empty() {
        return Ok((0, 0));
    }
    for id in ids {
        backfill_model_name_snapshot(pool, *id).await?;
    }
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let mut deleted = 0usize;
    let mut routes_removed = 0usize;
    for id in ids {
        let (found, report) = delete_cascade_tx(&mut tx, *id).await?;
        if found {
            deleted += 1;
            routes_removed += report.deleted_routes as usize;
            // 令⑩:汇总归因与单删同律(旧形批删漏这把,明细已删而 rollup 仍带键)
            hermes_router_usage_sqlite::call_logs::unbind_rollup_dim_tx(
                &mut tx,
                hermes_router_usage_sqlite::call_logs::UnbindDim::PhysicalModel,
                *id,
            )
            .await?;
        }
    }
    tx.commit().await?;
    Ok((deleted, routes_removed))
}

/// 行级启停:只翻转 is_active(插入走 create)。
pub async fn set_active(
    pool: &sqlx::SqlitePool,
    id: i64,
    is_active: bool,
) -> Result<u64, sqlx::Error> {
    Ok(
        sqlx::query("UPDATE physical_models SET is_active = ? WHERE id = ?")
            .bind(i64::from(is_active))
            .bind(id)
            .execute(pool)
            .await?
            .rows_affected(),
    )
}

/// 渠道内全部模型(同步对账 / CREST_V1 D2 渠道级联与预检用;执行器泛型化
/// 以在渠道级联单事务内复用)。
pub async fn list_for_channel<'e, E>(
    exec: E,
    channel_id: i64,
) -> Result<Vec<PhysicalModelRow>, sqlx::Error>
where
    E: sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    sqlx::query_as(
        "SELECT * FROM physical_models WHERE channel_id = ? \
         ORDER BY vendor_model_id COLLATE NOCASE, id",
    )
    .bind(channel_id)
    .fetch_all(exec)
    .await
}

/// CREST_V1 D2:删除级联报告(响应出参,零敏感)。业主裁定级联语义收窄 =
/// **删路由腿、平台模型保留**(取代 PINNACLE D8「连坐整体删 vm」):上游模型
/// 被删 → 命中它的路由同步删除;平台模型行存续(其余路由腿不受影响)。
#[derive(Debug, Clone, Serialize, Default)]
pub struct CascadeReport {
    /// 被连带删除的路由腿数
    pub deleted_routes: u64,
    /// 失去该路由腿的平台模型(存续,非删除)快照:确认 Dialog 呈现清单
    pub affected_virtual_models: Vec<CascadeVirtualModel>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CascadeVirtualModel {
    pub id: i64,
    pub name: String,
}

/// 级联预检(前端确认 Dialog 数据源,P5 拍板:不做静默连坐):
/// 列出「将失去该路由腿」的平台模型(存续)。桥接 JOIN 查询单源 route_targets
/// (C17/C18 豁免面单文件纪律)。
pub async fn cascade_targets(
    pool: &sqlx::SqlitePool,
    physical_model_id: i64,
) -> Result<Vec<CascadeVirtualModel>, sqlx::Error> {
    let rows = super::route_targets::virtual_models_for_physical(pool, physical_model_id).await?;
    Ok(rows
        .into_iter()
        .map(|(id, name)| CascadeVirtualModel { id, name })
        .collect())
}

/// PINNACLE_V1 D8(语义经 CREST_V1 D2 收窄):**无限制删除 + 下游级联的单实现**
/// (单删/批删/渠道级联共径)。事务内两步:
/// 1. DELETE virtual_model_routes WHERE physical_model_id = ?(路由腿删除,
///    平台模型保留 = 业主裁定;routes→vm 外键 CASCADE 仅在删 vm 时生效);
/// 2. DELETE 物理模型(call_logs 归因 SET NULL 由 029 FK 行为承接,行零丢失 =
///    用量零丢失不变量)。
///
/// 返回级联报告(删除成功才计数;物理模型不存在 → found=false 空报告)。
pub async fn delete_cascade_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    id: i64,
) -> Result<(bool, CascadeReport), sqlx::Error> {
    // 快照由调用方在短事务前分块补齐；本事务只做级联删除。
    // 事务内取级联集(读写同序无竞态;桥接 JOIN 单源 route_targets)
    let targets = super::route_targets::virtual_models_for_physical(&mut **tx, id).await?;
    let deleted_routes =
        sqlx::query("DELETE FROM virtual_model_routes WHERE physical_model_id = ?")
            .bind(id)
            .execute(&mut **tx)
            .await?
            .rows_affected();
    // 失去路由腿的平台模型序键重编号(OGANESSON_V1 T3.1:`ordered` 的序保持连续)。
    for (vm_id, _) in &targets {
        super::virtual_models::renumber_positions(&mut **tx, *vm_id).await?;
    }
    let deleted = sqlx::query("DELETE FROM physical_models WHERE id = ?")
        .bind(id)
        .execute(&mut **tx)
        .await?
        .rows_affected();
    Ok((
        deleted > 0,
        CascadeReport {
            deleted_routes,
            affected_virtual_models: targets
                .into_iter()
                .map(|(id, name)| CascadeVirtualModel { id, name })
                .collect(),
        },
    ))
}

/// 池级包装:自起事务的 `delete_cascade`(单实体删除端点用;渠道级联直接
/// 走 `delete_cascade_tx` 共事务)。
pub async fn delete_cascade_pool(
    pool: &sqlx::SqlitePool,
    id: i64,
) -> Result<(bool, CascadeReport), sqlx::Error> {
    backfill_model_name_snapshot(pool, id).await?;
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let (found, report) = delete_cascade_tx(&mut tx, id).await?;
    if !found {
        tx.rollback().await?;
        return Ok((false, CascadeReport::default()));
    }
    // APOGEE D1.3 归因同步矩阵(渠道级联路径在 channels::delete_cascade 统一收口)
    // CURIUM D5(CU-12):归因同步并入删除事务(提交后另起事务留崩溃窗)。
    hermes_router_usage_sqlite::call_logs::unbind_rollup_dim_tx(
        &mut tx,
        hermes_router_usage_sqlite::call_logs::UnbindDim::PhysicalModel,
        id,
    )
    .await?;
    tx.commit().await?;
    Ok((found, report))
}

/// 分页窗口(AURUM_V1 D10;PRISM_V1 D10/D11:上游模型页 `channel_id` 筛选
/// 下推 + `q` 模糊搜索;PINNACLE_V1 D4:搜索与排序键 = wire 锚,分页下保持)。
/// LIKE 转义单源 = `db::like_escape`(ORION_V1 D6 上移;平台模型搜索共用)。
/// APOGEE D1.5:run_paged 单源(AP16)。
use super::like_escape;

/// YTTRIUM_V1 D4.4(V241):指定页上游模型的近窗用量统计(单条分组 SQL,
/// page ≤ 100 行零 N+1)。返回 `(pm_id, calls, ok_calls, prompt, completion,
/// cached)`;窗口由调用方给定(`now_epoch().epoch() - 30*86400`)。成功率与
/// total 在外层派生(`success_rate = ok / calls`,零调用 = 0.0 —— 真实零,
/// 非旧形「分组上限外静默缺组」);四段口径与 TokenUsageCell 悬停明细对齐。
pub async fn page_stats(
    pool: &sqlx::SqlitePool,
    ids: &[i64],
    since: i64,
) -> Result<std::collections::HashMap<i64, (i64, i64, i64, i64, i64, i64, i64, i64)>, sqlx::Error> {
    if ids.is_empty() {
        return Ok(std::collections::HashMap::new());
    }
    let placeholders = vec!["?"; ids.len()].join(", ");
    // UNBITRIUM_V1 D5(业主令⑨):成功率分母同尺 —— 三项扣除(client/protection/
    // billing)随行返回,派生在 API 层(与 usage_spec::AGG_METRICS 同一判据)。
    let sql = format!(
        "SELECT physical_model_id, COUNT(*) AS calls, \
         SUM(CASE WHEN status = 1 THEN 1 ELSE 0 END) AS ok_calls, \
         SUM(CASE WHEN status = 1 THEN prompt_tokens ELSE 0 END) AS prompt_tokens, \
         SUM(CASE WHEN status = 1 THEN completion_tokens ELSE 0 END) AS completion_tokens, \
         SUM(CASE WHEN status = 1 THEN cached_tokens ELSE 0 END) AS cached_tokens, \
         SUM(CASE WHEN status = 0 AND COALESCE(error_source,'') IN ('client','offer','routing','driver') THEN 1 ELSE 0 END), \
         SUM(CASE WHEN status = 0 AND error_source = 'platform' AND error_code IN \
             ('rate_limit_exceeded','quota_exceeded','concurrency_limit_exceeded','provider_capacity_exhausted','provider_credential_cooling') \
             THEN 1 ELSE 0 END), \
         SUM(CASE WHEN status = 0 AND error_code = 'upstream_billing' THEN 1 ELSE 0 END) \
         FROM call_logs WHERE record_type = 'consumption' \
         AND physical_model_id IN ({placeholders}) AND created_at >= ? \
         GROUP BY physical_model_id"
    );
    let mut q = sqlx::query_as::<_, (i64, i64, i64, i64, i64, i64, i64, i64, i64)>(&sql);
    for id in ids {
        q = q.bind(*id);
    }
    let rows = q.bind(since).fetch_all(pool).await?;
    Ok(rows
        .into_iter()
        .map(
            |(id, calls, ok, prompt, completion, cached, client, protection, billing)| {
                (
                    id,
                    (
                        calls, ok, prompt, completion, cached, client, protection, billing,
                    ),
                )
            },
        )
        .collect())
}

pub async fn list_paged(
    pool: &sqlx::SqlitePool,
    channel_id: Option<i64>,
    q: Option<&str>,
    limit: i64,
    offset: i64,
) -> Result<(Vec<PhysicalModelRow>, i64), sqlx::Error> {
    let mut f = hermes_core_data::Filter::new();
    f.cond_if(
        channel_id.is_some(),
        "channel_id = ?",
        channel_id.map(hermes_core_data::Bind::I64),
    );
    if let Some(raw) = q.map(str::trim).filter(|s| !s.is_empty()) {
        f.cond(
            "vendor_model_id LIKE ? ESCAPE '\\'",
            Some(hermes_core_data::Bind::Text(format!(
                "%{}%",
                like_escape(raw)
            ))),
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
