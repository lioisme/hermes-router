//! 公告通知仓储(令②·第一百一十九次;GRANITE D4「呈现层禁内联 SQL」)。
//!
//! 一套实体 + 一份阅读事实:DDL 见迁移 149。本模块只做数据动作;状态机语义
//! (草稿/已发布/已撤回、版本递增、浏览 ≠ 已读)由调用方按同一事实判定。

use sqlx::SqlitePool;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct AnnouncementRow {
    pub id: i64,
    pub uid: String,
    pub title: String,
    pub body: String,
    pub category: String,
    pub level: String,
    pub presentation: String,
    pub status: String,
    pub version: i64,
    pub published_at: Option<i64>,
    pub expires_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
}

const COLS: &str = "id, uid, title, body, category, level, presentation, status, \
                    version, published_at, expires_at, created_at, updated_at";

pub struct AnnouncementInsert<'a> {
    pub uid: &'a str,
    pub title: &'a str,
    pub body: &'a str,
    pub category: &'a str,
    pub level: &'a str,
    pub presentation: &'a str,
    pub created_by: &'a str,
    pub now: i64,
}

pub struct AnnouncementPatch<'a> {
    pub title: &'a str,
    pub body: &'a str,
    pub category: &'a str,
    pub level: &'a str,
    pub presentation: &'a str,
    pub expires_at: Option<i64>,
    /// 已发布行内容变更 = 新版本(旧版本已读不抑制新通知)
    pub bump_version: bool,
    pub now: i64,
}

pub async fn find(pool: &SqlitePool, uid: &str) -> Result<Option<AnnouncementRow>, sqlx::Error> {
    sqlx::query_as::<_, AnnouncementRow>(&format!("SELECT {COLS} FROM announcements WHERE uid = ?"))
        .bind(uid)
        .fetch_optional(pool)
        .await
}

pub async fn list_admin(
    pool: &SqlitePool,
    limit: i64,
) -> Result<Vec<AnnouncementRow>, sqlx::Error> {
    sqlx::query_as::<_, AnnouncementRow>(&format!(
        "SELECT {COLS} FROM announcements ORDER BY created_at DESC, id DESC LIMIT ?"
    ))
    .bind(limit)
    .fetch_all(pool)
    .await
}

pub async fn insert(pool: &SqlitePool, a: AnnouncementInsert<'_>) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO announcements (uid, title, body, category, level, presentation, \
         status, version, created_by, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, 'draft', 1, ?, ?, ?)",
    )
    .bind(a.uid)
    .bind(a.title)
    .bind(a.body)
    .bind(a.category)
    .bind(a.level)
    .bind(a.presentation)
    .bind(a.created_by)
    .bind(a.now)
    .bind(a.now)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn update(
    pool: &SqlitePool,
    id: i64,
    p: AnnouncementPatch<'_>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE announcements SET title = ?, body = ?, category = ?, level = ?, \
         presentation = ?, version = version + ?, expires_at = ?, updated_at = ? \
         WHERE id = ?",
    )
    .bind(p.title)
    .bind(p.body)
    .bind(p.category)
    .bind(p.level)
    .bind(p.presentation)
    .bind(i64::from(p.bump_version))
    .bind(p.expires_at)
    .bind(p.now)
    .bind(id)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn set_status(
    pool: &SqlitePool,
    id: i64,
    status: &str,
    bump_version: bool,
    published_at: Option<i64>,
    now: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE announcements SET status = ?, version = version + ?, \
         published_at = COALESCE(?, published_at), updated_at = ? WHERE id = ?",
    )
    .bind(status)
    .bind(i64::from(bump_version))
    .bind(published_at)
    .bind(now)
    .bind(id)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn delete(pool: &SqlitePool, id: i64) -> Result<u64, sqlx::Error> {
    Ok(sqlx::query("DELETE FROM announcements WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?
        .rows_affected())
}

/// 批量:按 uid 取 id/uid 对(缺项不报错,由呈现层逐项标记 not found)。
pub async fn ids_by_uids(
    pool: &SqlitePool,
    uids: &[String],
) -> Result<Vec<(i64, String)>, sqlx::Error> {
    if uids.is_empty() {
        return Ok(Vec::new());
    }
    let marks = vec!["?"; uids.len()].join(",");
    let sql = format!("SELECT id, uid FROM announcements WHERE uid IN ({marks})");
    let mut q = sqlx::query_as::<_, (i64, String)>(&sql);
    for uid in uids {
        q = q.bind(uid);
    }
    q.fetch_all(pool).await
}

/// 批量删除(单条集合语句;调用方先把 uid 解析为 id)。
pub async fn delete_many(pool: &SqlitePool, ids: &[i64]) -> Result<u64, sqlx::Error> {
    if ids.is_empty() {
        return Ok(0);
    }
    let marks = vec!["?"; ids.len()].join(",");
    let sql = format!("DELETE FROM announcements WHERE id IN ({marks})");
    let mut q = sqlx::query(&sql);
    for id in ids {
        q = q.bind(id);
    }
    Ok(q.execute(pool).await?.rows_affected())
}

/// 用户可见流(已发布 + 未过期;critical/important 优先)。
pub async fn feed(
    pool: &SqlitePool,
    now: i64,
    limit: i64,
) -> Result<Vec<AnnouncementRow>, sqlx::Error> {
    sqlx::query_as::<_, AnnouncementRow>(&format!(
        "SELECT {COLS} FROM announcements WHERE status = 'published' \
         AND (expires_at IS NULL OR expires_at > ?) \
         ORDER BY level = 'critical' DESC, level = 'important' DESC, published_at DESC, id DESC \
         LIMIT ?"
    ))
    .bind(now)
    .bind(limit)
    .fetch_all(pool)
    .await
}

/// 本人已读状态(逐公告:version + read_at)。
pub async fn reads_of(
    pool: &SqlitePool,
    user_id: &str,
) -> Result<Vec<(i64, i64, Option<i64>)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT announcement_id, version, read_at FROM announcement_reads WHERE user_id = ?",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await
}

/// 首次展示事实(幂等;不置已读)。
pub async fn mark_viewed(
    pool: &SqlitePool,
    announcement_id: i64,
    user_id: &str,
    version: i64,
    now: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO announcement_reads (announcement_id, user_id, version, first_viewed_at) \
         VALUES (?, ?, ?, ?) \
         ON CONFLICT(announcement_id, user_id) DO UPDATE SET \
           version = excluded.version, \
           first_viewed_at = MIN(announcement_reads.first_viewed_at, excluded.first_viewed_at)",
    )
    .bind(announcement_id)
    .bind(user_id)
    .bind(version)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(())
}

/// 明确阅读确认(幂等;首次时刻保留)。
pub async fn mark_read(
    pool: &SqlitePool,
    announcement_id: i64,
    user_id: &str,
    version: i64,
    now: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO announcement_reads (announcement_id, user_id, version, first_viewed_at, read_at) \
         VALUES (?, ?, ?, ?, ?) \
         ON CONFLICT(announcement_id, user_id) DO UPDATE SET \
           read_at = CASE WHEN announcement_reads.version = excluded.version \
                          THEN COALESCE(announcement_reads.read_at, excluded.read_at) \
                          ELSE excluded.read_at END, \
           first_viewed_at = MIN(announcement_reads.first_viewed_at, excluded.first_viewed_at), \
           version = excluded.version",
    )
    .bind(announcement_id)
    .bind(user_id)
    .bind(version)
    .bind(now)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(())
}

/// 全部已读(单条 set-based 语句;禁 N+1 写循环)。
pub async fn read_all(pool: &SqlitePool, user_id: &str, now: i64) -> Result<u64, sqlx::Error> {
    Ok(sqlx::query(
        "INSERT INTO announcement_reads (announcement_id, user_id, version, first_viewed_at, read_at) \
         SELECT a.id, ?, a.version, ?, ? FROM announcements a \
         WHERE a.status = 'published' AND (a.expires_at IS NULL OR a.expires_at > ?) \
         ON CONFLICT(announcement_id, user_id) DO UPDATE SET \
           read_at = CASE WHEN announcement_reads.version = excluded.version \
                          THEN COALESCE(announcement_reads.read_at, excluded.read_at) \
                          ELSE excluded.read_at END, \
           first_viewed_at = MIN(announcement_reads.first_viewed_at, excluded.first_viewed_at), \
           version = excluded.version",
    )
    .bind(user_id)
    .bind(now)
    .bind(now)
    .bind(now)
    .execute(pool)
    .await?
    .rows_affected())
}

/// 浏览/已读计数(登录用户口径;匿名不落库)。
pub async fn stats(
    pool: &SqlitePool,
    announcement_id: i64,
    version: i64,
) -> Result<(i64, i64), sqlx::Error> {
    sqlx::query_as(
        "SELECT COUNT(*), COALESCE(SUM(CASE WHEN read_at IS NOT NULL THEN 1 ELSE 0 END), 0) \
         FROM announcement_reads WHERE announcement_id = ? AND version = ?",
    )
    .bind(announcement_id)
    .bind(version)
    .fetch_one(pool)
    .await
}

pub async fn user_total(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT COUNT(*) FROM users")
        .fetch_one(pool)
        .await
}
