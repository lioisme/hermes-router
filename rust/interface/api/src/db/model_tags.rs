//! 公共模型标签库(`model_tags`)。
//!
//! 平台模型仍以 `virtual_models.tags`  JSON 数组存**标签名快照**；候选集与
//! 展示元数据(颜色/顺序/启停)的唯一事实源 = 本表。写路径校验标签 ∈ 本表，
//! 删除前检查是否仍被任一平台模型引用。

use serde::Serialize;
use sqlx::FromRow;

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct ModelTagRow {
    pub id: i64,
    pub name: String,
    pub color: Option<String>,
    pub sort_order: i64,
    pub is_active: i64,
    pub created_at: i64,
}

const COLS: &str = "id, name, color, sort_order, is_active, created_at";

pub async fn list(pool: &sqlx::SqlitePool) -> Result<Vec<ModelTagRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT {COLS} FROM model_tags ORDER BY sort_order, name COLLATE NOCASE"
    ))
    .fetch_all(pool)
    .await
}

pub async fn list_active(pool: &sqlx::SqlitePool) -> Result<Vec<ModelTagRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT {COLS} FROM model_tags WHERE is_active = 1 ORDER BY sort_order, name COLLATE NOCASE"
    ))
    .fetch_all(pool)
    .await
}

pub async fn find_by_id(
    pool: &sqlx::SqlitePool,
    id: i64,
) -> Result<Option<ModelTagRow>, sqlx::Error> {
    sqlx::query_as(&format!("SELECT {COLS} FROM model_tags WHERE id = ?"))
        .bind(id)
        .fetch_optional(pool)
        .await
}

pub async fn create(
    pool: &sqlx::SqlitePool,
    name: &str,
    color: Option<&str>,
    sort_order: i64,
    is_active: bool,
    now: i64,
) -> Result<ModelTagRow, sqlx::Error> {
    sqlx::query_as(&format!(
        "INSERT INTO model_tags (name, color, sort_order, is_active, created_at) \
         VALUES (?, ?, ?, ?, ?) RETURNING {COLS}"
    ))
    .bind(name.trim())
    .bind(color.filter(|c| !c.trim().is_empty()))
    .bind(sort_order)
    .bind(i64::from(is_active))
    .bind(now)
    .fetch_one(pool)
    .await
}

pub async fn update(
    pool: &sqlx::SqlitePool,
    id: i64,
    color: Option<&str>,
    sort_order: i64,
    is_active: bool,
) -> Result<Option<ModelTagRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "UPDATE model_tags SET color = ?, sort_order = ?, is_active = ? \
         WHERE id = ? RETURNING {COLS}"
    ))
    .bind(color.filter(|c| !c.trim().is_empty()))
    .bind(sort_order)
    .bind(i64::from(is_active))
    .bind(id)
    .fetch_optional(pool)
    .await
}

/// 删除仅当无平台模型引用；引用判据 = `virtual_models.tags` JSON 数组里的
/// 同名项(NOCASE)。返回 `Ok(true)` = 已删，`Ok(false)` = 仍被引用/不存在。
pub async fn delete_if_unused(pool: &sqlx::SqlitePool, id: i64) -> Result<bool, sqlx::Error> {
    let name: Option<String> = sqlx::query_scalar("SELECT name FROM model_tags WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await?;
    let Some(name) = name else {
        return Ok(false);
    };
    let used: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM virtual_models vm, json_each(vm.tags) j \
         WHERE lower(j.value) = lower(?)",
    )
    .bind(&name)
    .fetch_one(pool)
    .await?;
    if used > 0 {
        return Ok(false);
    }
    let done = sqlx::query("DELETE FROM model_tags WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(done.rows_affected() > 0)
}

/// 标签名规范化后的库内匹配(NOCASE)。返回 `(canonical_name, active)`；
/// 未登记 = None。
pub async fn resolve_name(
    pool: &sqlx::SqlitePool,
    name: &str,
) -> Result<Option<(String, bool)>, sqlx::Error> {
    let row: Option<(String, i64)> =
        sqlx::query_as("SELECT name, is_active FROM model_tags WHERE name = ? COLLATE NOCASE")
            .bind(name)
            .fetch_optional(pool)
            .await?;
    Ok(row.map(|(n, active)| (n, active != 0)))
}
