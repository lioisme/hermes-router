//! 对外推理线路(CHROMA_V1 D4,业主要求④「Base URL 支持管理员添加、启用、停用」)。
//!
//! **与 [`crate::INGRESS_LEGS`] 正交**(语义分工自 STRATUM_V1 沿用,载体由单键升格为表):
//! * 腿 = 协议方言入口路径(编译期单源,路由装配与 `/public/config` 同吃一张表);
//! * 线路 = 本实例对客户端暴露的 **origin**(反代 / 多域名 / 自建场景),
//!   服务端**不猜**调用 origin(反代下 `Host` 必错)⇒ 只登记「运维已确认对外可用的入口」。
//!
//! 为什么是表而不是 `system_settings` 多值键:业主点名要**逐线启停**,而旧键的
//! `Vec<String>` 形态里没有承载「启用位」的字段 —— 往字符串里塞前缀/JSON 会同时被
//! 校验器(禁 `/` 与空白)与归一器(静默丢弃非法条目)判非法 = 把结构塞进字符串。
//! 本仓对「带属性的列表」既有正例 = `reserved_groups` / `reserved_names`(表 + CRUD)。
//!
//! 排序 = `ORDER BY position, id`(CHROMIUM_V1 D5;首条为缺省 Base URL)。
//! 040 期曾以 `ORDER BY id` 登记 R8「实体列表名称序」的**功能序豁免** —— 该豁免被
//! 业主 R4「支持排序」**收窄**:显式 `position` 由管理员经 `reorder` 写入,未排序时
//! 回落 `id`(057 升级瞬间 `position = id` ⇒ 与旧行为逐字等价,首条不变)。
//! 按字符串 NOCASE 排 `origin` 仍不适用:`origin` 不是名称列,那样会把运维手工挑的
//! 主入口随机挪位(同接入点优先级序、凭据轮询序一类)。
//!
//! 呈现层唯一合法入口 = [`crate::api::platform::ingress_lines`](C15:api 层禁直查 SQL)。

use hermes_core_data::TimeStamp;
use serde::Serialize;
use sqlx::{Row, SqlitePool};

/// 一条对外线路(V2:时间为 epoch 秒存储,出参由 `TimeStamp` 序列化边界派生 RFC3339)。
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct IngressLine {
    pub id: i64,
    /// 展示名(管理员起;空串 = 未起名,呈现层回落 origin)。
    pub name: String,
    /// 展示序(小者在前;057 起由管理员排序写入)。
    pub position: i64,
    /// 仅 origin:`http(s)://host[:port]`,零路径零查询零空白。
    pub origin: String,
    /// 停用 = 不进 `/public/config`,用户在 `/keys` 看不到也测不到。
    pub is_enabled: bool,
    /// 管理员备注(纯展示,可空串)。
    pub note: String,
    pub created_at: TimeStamp,
    pub updated_at: TimeStamp,
}

/// 归一:去首尾空白 + 去尾斜杠(`https://h/` 与 `https://h` 同一身份)。
pub fn normalize_origin(raw: &str) -> String {
    raw.trim().trim_end_matches('/').to_string()
}

/// 全量清单(含停用行;管理端呈现用)。登记序 = 展示序(见模块头 R8 豁免注记)。
pub async fn list(pool: &SqlitePool) -> Result<Vec<IngressLine>, sqlx::Error> {
    sqlx::query_as::<_, IngressLine>(
        "SELECT id, name, position, origin, is_enabled, note, created_at, updated_at \
         FROM ingress_lines ORDER BY position, id",
    )
    .fetch_all(pool)
    .await
}

/// 启用线路的 origin 清单(`/public/config` 匿名面;首条 = 缺省 Base URL)。
/// 公开面行(ZIRCONIUM_V1 D9 / A-12):origin + 可选展示名 —— 用户面接入地址行
/// 需要「多线可辨」;`name` 是展示属性非身份,匿名面下发与 origin 同级(零敏感面)。
#[derive(Debug, serde::Serialize)]
pub struct IngressLinePublic {
    pub origin: String,
    pub name: Option<String>,
}

pub async fn enabled_origins(pool: &SqlitePool) -> Result<Vec<String>, sqlx::Error> {
    let rows: Vec<(String,)> = sqlx::query_as(
        "SELECT origin FROM ingress_lines WHERE is_enabled = 1 ORDER BY position, id",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(|r| r.0).collect())
}

/// 启用线路(origin + name;展示序 = position, id —— 与 enabled_origins 同序)。
pub async fn enabled_lines(pool: &SqlitePool) -> Result<Vec<IngressLinePublic>, sqlx::Error> {
    let rows: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT origin, NULLIF(name, '') AS name FROM ingress_lines \n         WHERE is_enabled = 1 ORDER BY position, id",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(origin, name)| IngressLinePublic { origin, name })
        .collect())
}

pub async fn get(pool: &SqlitePool, id: i64) -> Result<Option<IngressLine>, sqlx::Error> {
    sqlx::query_as::<_, IngressLine>(
        "SELECT id, name, position, origin, is_enabled, note, created_at, updated_at \
         FROM ingress_lines WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
}

/// 登记一条线路。`origin` 须已由呈现层校验并归一;撞 UNIQUE 由调用方经
/// [`super::is_unique_violation`] 折成 409 `ingress_line_conflict`。
pub async fn insert(
    pool: &SqlitePool,
    origin: &str,
    name: &str,
    note: &str,
) -> Result<IngressLine, sqlx::Error> {
    let now = TimeStamp::now();
    // 新行追加到尾部(缺省 Base URL 恒为已登记的首条,不被新行挤掉)。
    let position: i64 =
        sqlx::query("SELECT COALESCE(MAX(position), 0) + 1 AS p FROM ingress_lines")
            .fetch_one(pool)
            .await?
            .try_get("p")?;
    let id = sqlx::query("INSERT INTO ingress_lines (name, position, origin, is_enabled, note, created_at, updated_at) VALUES (?, ?, ?, 1, ?, ?, ?)")
        .bind(name)
        .bind(position)
        .bind(origin)
        .bind(note)
        .bind(now)
        .bind(now)
        .execute(pool)
        .await?
        .last_insert_rowid();
    // 刚插入的行必然在池里,零二次查询代价换「快照与列表同形」(ATLAS D3 契约)。
    // CURIUM D9(CU-24):serving 面禁 panic —— 极端并发(另一写者删除)下退化为
    // 明确错误而非 abort 请求;错误带行标识可归因。
    get(pool, id).await?.ok_or_else(|| {
        sqlx::Error::RowNotFound
    }).map_err(|e| {
        tracing::error!(line_id = id, error = %e, "inserted ingress line row not readable right after write");
        e
    })
}

/// 单实体补丁(缺省 = 不动;三态由呈现层解出 `Option`)。
pub async fn update(
    pool: &SqlitePool,
    id: i64,
    origin: Option<&str>,
    is_enabled: Option<bool>,
    name: Option<&str>,
    note: Option<&str>,
) -> Result<Option<IngressLine>, sqlx::Error> {
    sqlx::query(
        "UPDATE ingress_lines SET \
           origin = COALESCE(?, origin), \
           is_enabled = COALESCE(?, is_enabled), \
           name = COALESCE(?, name), \
           note = COALESCE(?, note), \
           updated_at = ? \
         WHERE id = ?",
    )
    .bind(origin)
    // bool → INTEGER:先映射成 Option<i64>(SQLite 无布尔列;与 CHECK 同域)
    .bind(is_enabled.map(i64::from))
    .bind(name)
    .bind(note)
    .bind(TimeStamp::now())
    .bind(id)
    .execute(pool)
    .await?;
    get(pool, id).await
}

/// 物理删除(线路是登记面,无历史归因依赖 ⇒ 与「凭据可删尽」同口径,不设守卫)。
pub async fn delete(pool: &SqlitePool, id: i64) -> Result<bool, sqlx::Error> {
    Ok(sqlx::query("DELETE FROM ingress_lines WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?
        .rows_affected()
        > 0)
}

/// 批量:现存 id 集(缺项由呈现层逐项报 not found)。
pub async fn existing_ids(
    pool: &SqlitePool,
    ids: &[i64],
) -> Result<std::collections::HashSet<i64>, sqlx::Error> {
    if ids.is_empty() {
        return Ok(std::collections::HashSet::new());
    }
    let marks = vec!["?"; ids.len()].join(",");
    let sql = format!("SELECT id FROM ingress_lines WHERE id IN ({marks})");
    let mut q = sqlx::query_scalar::<_, i64>(&sql);
    for id in ids {
        q = q.bind(id);
    }
    Ok(q.fetch_all(pool).await?.into_iter().collect())
}

/// 批量启停/删除(集合语句;单条 SQL 保证原子)。
pub async fn batch_apply(pool: &SqlitePool, ids: &[i64], op: &str) -> Result<(), sqlx::Error> {
    if ids.is_empty() {
        return Ok(());
    }
    let marks = vec!["?"; ids.len()].join(",");
    let sql = match op {
        "delete" => format!("DELETE FROM ingress_lines WHERE id IN ({marks})"),
        "enable" => format!("UPDATE ingress_lines SET is_enabled = 1 WHERE id IN ({marks})"),
        "disable" => format!("UPDATE ingress_lines SET is_enabled = 0 WHERE id IN ({marks})"),
        _ => return Ok(()),
    };
    let mut q = sqlx::query(&sql);
    for id in ids {
        q = q.bind(id);
    }
    q.execute(pool).await?;
    Ok(())
}

/// 全量重排(业主 R4「支持排序」的唯一写入面)。
///
/// `ids` 必须是**全集**(由呈现层校验:越集/重复/缺失一律 400),事务内一次写位次 ⇒
/// 要么整序生效、要么一条不改(不会留下半排状态)。返回新序清单。
pub async fn reorder(pool: &SqlitePool, ids: &[i64]) -> Result<Vec<IngressLine>, sqlx::Error> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    if !ids.is_empty() {
        // 写形态(PLUMBUM_V1 D5 / 审计 PB-61/81):位次是**逐行不同值** ⇒ 不适用
        // 「IN (…) 同值」折法;走本仓在册先例「临时映射表 + 单条 UPDATE」
        // (`call_logs::reconcile_model_vendor_ext`:N 个语句窗口 ⇒ 1 个)。
        let now = TimeStamp::now();
        sqlx::query("DROP TABLE IF EXISTS temp._il_reorder_map")
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "CREATE TEMP TABLE _il_reorder_map (line_id INTEGER PRIMARY KEY, pos INTEGER NOT NULL)",
        )
        .execute(&mut *tx)
        .await?;
        let mut qb = sqlx::QueryBuilder::<sqlx::Sqlite>::new(
            "INSERT INTO temp._il_reorder_map (line_id, pos) ",
        );
        qb.push_values(ids.iter().enumerate(), |mut b, (idx, id)| {
            b.push_bind(*id).push_bind((idx + 1) as i64);
        });
        qb.build().execute(&mut *tx).await?;
        sqlx::query(
            "UPDATE ingress_lines \
             SET position = (SELECT pos FROM temp._il_reorder_map WHERE line_id = ingress_lines.id), \
                 updated_at = ? \
             WHERE id IN (SELECT line_id FROM temp._il_reorder_map)",
        )
        .bind(now)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    list(pool).await
}

/// 现有条数(上限校验用)。
pub async fn count(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    let row = sqlx::query("SELECT COUNT(*) AS n FROM ingress_lines")
        .fetch_one(pool)
        .await?;
    row.try_get("n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_normalise_strips_padding_and_trailing_slash() {
        assert_eq!(normalize_origin("  https://h/  "), "https://h");
        assert_eq!(
            normalize_origin("http://127.0.0.1:2017"),
            "http://127.0.0.1:2017"
        );
    }
}
