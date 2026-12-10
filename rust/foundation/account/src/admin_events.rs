//! 管理端写操作**统一审计事件**(TUNGSTEN_V1 D18;历史审计 B-04)。
//!
//! 落点 = **单写点中间件**(api 装配层 `/admin` 面 route_layer):凡非 GET 且
//! 2xx 的管理端请求记录一条事件 —— actor 取自 http-auth 注入的
//! [`hermes_router_http_auth::ResolvedUser`] 扩展(鉴权关节唯一事实源,管理员
//! 身份由 AdminContext 前置裁决),逐 handler 插桩不存在遗漏面。
//! 身份域已有 `auth_events`(用户自助面);本表覆盖管理面(操作者视角)。
//! 事件写入为**审计旁路**:失败仅记日志,不阻断业务响应。

use hermes_core_data::TimeStamp;
use sqlx::SqlitePool;

use crate::AccountResult;

/// 记录一条管理端操作事件(审计旁路;调用方吞错)。
pub async fn record(
    pool: &SqlitePool,
    actor_id: &str,
    method: &str,
    path: &str,
    ip: &str,
) -> AccountResult<()> {
    record_with_detail(pool, actor_id, method, path, "{}", ip).await
}

/// 带结构化摘要的管理端事件(状态码/目标/变更前后;调用方保证 JSON 合法)。
pub async fn record_with_detail(
    pool: &SqlitePool,
    actor_id: &str,
    method: &str,
    path: &str,
    detail_json: &str,
    ip: &str,
) -> AccountResult<()> {
    let detail = if serde_json::from_str::<serde_json::Value>(detail_json).is_ok() {
        detail_json
    } else {
        "{}"
    };
    sqlx::query(
        "INSERT INTO admin_events (actor_id, method, path, detail_json, ip, at) \
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(actor_id)
    .bind(method)
    .bind(path)
    .bind(detail)
    .bind(ip)
    .bind(TimeStamp::now().epoch())
    .execute(pool)
    .await?;
    Ok(())
}

/// 审计事件行(出参投影;at 经 TimeStamp 派生 RFC3339,V2)。
#[derive(Debug, sqlx::FromRow, serde::Serialize)]
pub struct AdminEventRow {
    pub id: i64,
    pub actor_id: String,
    pub method: String,
    pub path: String,
    pub ip: String,
    #[sqlx(rename = "at")]
    #[serde(rename = "at")]
    pub at_ts: TimeStamp,
}

/// 分页查询(时间倒序;actor/method 可选过滤)。
pub async fn list(
    pool: &SqlitePool,
    actor_id: Option<&str>,
    method: Option<&str>,
    page: hermes_core_data::PageQuery,
) -> AccountResult<hermes_core_data::Page<AdminEventRow>> {
    use hermes_core_data::{Bind, Filter};
    let mut f = Filter::new();
    if let Some(a) = actor_id.filter(|s| !s.trim().is_empty()) {
        f.cond_if(true, "actor_id = ?", Some(Bind::Text(a.to_string())));
    }
    if let Some(m) = method.filter(|s| !s.trim().is_empty()) {
        f.cond_if(true, "method = ?", Some(Bind::Text(m.to_string())));
    }
    let result = hermes_core_data::run_paged(
        pool,
        hermes_core_data::PagedArgs {
            count_sql: &format!("SELECT COUNT(*) FROM admin_events{}", f.where_sql()),
            list_sql: &format!(
                "SELECT * FROM admin_events{} ORDER BY at DESC, id DESC",
                f.where_sql()
            ),
            filter: &f,
            window: page.window(),
        },
    )
    .await?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn pool() -> (SqlitePool, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let pool = sqlx::SqlitePool::connect(&format!(
            "sqlite://{}/test.db?mode=rwc",
            dir.path().display()
        ))
        .await
        .unwrap();
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS admin_events (\
             id INTEGER PRIMARY KEY AUTOINCREMENT, actor_id TEXT NOT NULL, \
             method TEXT NOT NULL, path TEXT NOT NULL, detail_json TEXT NOT NULL DEFAULT '{}', \
             ip TEXT NOT NULL DEFAULT '', at INTEGER NOT NULL)",
        )
        .execute(&pool)
        .await
        .unwrap();
        (pool, dir)
    }

    #[tokio::test]
    async fn record_and_list_with_filters() {
        let (pool, _dir) = pool().await;
        record(&pool, "u-1", "POST", "/admin/users", "10.0.0.1")
            .await
            .unwrap();
        record(&pool, "u-2", "DELETE", "/admin/users/9", "10.0.0.1")
            .await
            .unwrap();
        let all = list(&pool, None, None, hermes_core_data::PageQuery::default())
            .await
            .unwrap();
        assert_eq!(all.meta.total, 2);
        assert_eq!(all.items[0].path, "/admin/users/9", "时间倒序");
        let mine = list(
            &pool,
            Some("u-1"),
            None,
            hermes_core_data::PageQuery::default(),
        )
        .await
        .unwrap();
        assert_eq!(mine.meta.total, 1);
        assert_eq!(mine.items[0].actor_id, "u-1");
    }
}
