//! 发件池批量写模型(平台域):集合查询/集合启停删除。
//!
//! 自 `api/platform/mail.rs` 的批量 handler 下沉(业主令⑧:handler 零 SQL;
//! 也满足 C15 扩展后的平台 API 内联 SQL 禁令)。op 只接受 enable/disable/delete,
//! 由调用方先经 `validate_batch` 归一。

use sqlx::SqlitePool;
use std::collections::HashSet;

fn marks(n: usize) -> String {
    vec!["?"; n].join(",")
}

pub async fn existing_ids(pool: &SqlitePool, ids: &[i64]) -> Result<HashSet<i64>, sqlx::Error> {
    if ids.is_empty() {
        return Ok(HashSet::new());
    }
    let sql = format!(
        "SELECT id FROM mail_senders WHERE id IN ({})",
        marks(ids.len())
    );
    let mut q = sqlx::query_scalar::<_, i64>(&sql);
    for id in ids {
        q = q.bind(id);
    }
    Ok(q.fetch_all(pool).await?.into_iter().collect())
}

pub async fn apply(pool: &SqlitePool, ids: &[i64], op: &str) -> Result<(), sqlx::Error> {
    if ids.is_empty() {
        return Ok(());
    }
    let sql = match op {
        "delete" => format!(
            "DELETE FROM mail_senders WHERE id IN ({})",
            marks(ids.len())
        ),
        "enable" => format!(
            "UPDATE mail_senders SET is_enabled = 1 WHERE id IN ({})",
            marks(ids.len())
        ),
        "disable" => format!(
            "UPDATE mail_senders SET is_enabled = 0 WHERE id IN ({})",
            marks(ids.len())
        ),
        _ => return Ok(()),
    };
    let mut q = sqlx::query(&sql);
    for id in ids {
        q = q.bind(id);
    }
    q.execute(pool).await?;
    Ok(())
}
