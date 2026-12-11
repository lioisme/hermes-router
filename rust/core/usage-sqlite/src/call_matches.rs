//! 撮合尝试留痕(MOSCOVIUM_V1 D2;WO-114 令①;迁移 146)。
//!
//! `call_matches` = 每请求每次上游尝试一行(成功/失败均留痕),只追加,
//! `UNIQUE(request_id, attempt_no)` 幂等。**零资金列** —— 失败尝试零资金,
//! 成功腿的资金在 `call_logs` 生产行(FLEROVIUM 两行形态),两表以 `request_id`
//! 关联。写面纪律:与 call_logs **同一事务**批量写(reporter 单漏斗,
//! 不新增写锁窗口);失败行兜底路径经 [`insert_matches_once`] 自带锁退避。

use sqlx::SqlitePool;

/// 撮合尝试持久化行(写模型;与迁移 146 列一一对应)。
#[derive(Debug, Clone)]
pub struct CallMatchRow {
    pub request_id: String,
    pub attempt_no: u32,
    pub virtual_model_id: Option<i64>,
    pub physical_model_id: Option<i64>,
    pub channel_id: Option<i64>,
    pub endpoint_id: Option<i64>,
    pub credential_id: Option<i64>,
    /// 凭证所有者(生产者;None = 平台自营)。
    pub producer_user_id: Option<String>,
    /// 上游 HTTP 码(传输/解析失败 = None,不伪造)。
    pub upstream_status: Option<i64>,
    /// 闭集 `matched | failed`。
    pub outcome: &'static str,
    pub failure_class: Option<String>,
    /// 上游错误原文截断(512;摄入上限与账本 `upstream_detail` 分域,呈现面裁剪)。
    pub error_detail: Option<String>,
    /// 尝试起点(epoch 秒;时间单源)。
    pub started_at: i64,
    pub elapsed_ms: i64,
    pub created_at: i64,
}

/// 事务内批量写(调用方持事务边界;与 call_logs 同事务 = 单写锁窗口)。
pub async fn insert_matches_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    rows: &[CallMatchRow],
) -> Result<(), sqlx::Error> {
    for r in rows {
        sqlx::query(
            "INSERT OR IGNORE INTO call_matches \
             (request_id, attempt_no, virtual_model_id, physical_model_id, channel_id, \
              endpoint_id, credential_id, producer_user_id, upstream_status, outcome, \
              failure_class, error_detail, started_at, elapsed_ms, created_at) \
             VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
        )
        .bind(&r.request_id)
        .bind(i64::from(r.attempt_no))
        .bind(r.virtual_model_id)
        .bind(r.physical_model_id)
        .bind(r.channel_id)
        .bind(r.endpoint_id)
        .bind(r.credential_id)
        .bind(&r.producer_user_id)
        .bind(r.upstream_status)
        .bind(r.outcome)
        .bind(&r.failure_class)
        .bind(&r.error_detail)
        .bind(r.started_at)
        .bind(r.elapsed_ms)
        .bind(r.created_at)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

/// SQLite 瞬时锁竞争(`SQLITE_BUSY` = 5 / `SQLITE_LOCKED` = 6;与 call_logs 同判据)。
fn is_transient_lock(e: &sqlx::Error) -> bool {
    matches!(e, sqlx::Error::Database(db) if matches!(db.code().as_deref(), Some("5" | "6")))
}

/// 兜底单批写(独立事务 + 锁退避;reporter 逐组兜底路径消费,轨迹零丢失)。
pub async fn insert_matches_once(
    pool: &SqlitePool,
    rows: &[CallMatchRow],
) -> Result<(), sqlx::Error> {
    if rows.is_empty() {
        return Ok(());
    }
    let mut attempt = 0u32;
    loop {
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
        match insert_matches_tx(&mut tx, rows).await {
            Ok(()) => {
                tx.commit().await?;
                return Ok(());
            }
            Err(e) if is_transient_lock(&e) && attempt < 3 => {
                attempt += 1;
                tokio::time::sleep(std::time::Duration::from_millis(50 * (1 << attempt))).await;
            }
            Err(e) => return Err(e),
        }
    }
}

/// 撮合轨迹读型(`for_request`;id 供稳定排序)。
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct CallMatchRecord {
    pub id: i64,
    pub request_id: String,
    pub attempt_no: i64,
    pub virtual_model_id: Option<i64>,
    pub physical_model_id: Option<i64>,
    pub channel_id: Option<i64>,
    pub endpoint_id: Option<i64>,
    pub credential_id: Option<i64>,
    pub producer_user_id: Option<String>,
    pub upstream_status: Option<i64>,
    pub outcome: String,
    pub failure_class: Option<String>,
    pub error_detail: Option<String>,
    pub started_at: i64,
    pub elapsed_ms: Option<i64>,
    pub created_at: i64,
}

/// 按请求取回撮合轨迹(attempt_no 升序;读取面唯一入口)。
pub async fn for_request(
    pool: &SqlitePool,
    request_id: &str,
) -> Result<Vec<CallMatchRecord>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, request_id, attempt_no, virtual_model_id, physical_model_id, channel_id, \
         endpoint_id, credential_id, producer_user_id, upstream_status, outcome, failure_class, \
         error_detail, started_at, elapsed_ms, created_at \
         FROM call_matches WHERE request_id = ? ORDER BY attempt_no",
    )
    .bind(request_id)
    .fetch_all(pool)
    .await
}

/// 请求归属域(读取面越权判定用):(消费方, 生产者)—— call_logs 两型行各取
/// 一枚 user_id;零行 = None(请求不存在/已滚出 ⇒ 端点面 404,不区分存在性)。
pub async fn request_scopes(
    pool: &SqlitePool,
    request_id: &str,
) -> Result<Option<(Option<String>, Option<String>)>, sqlx::Error> {
    let rows: Vec<(String, Option<String>)> =
        sqlx::query_as("SELECT record_type, user_id FROM call_logs WHERE request_id = ?")
            .bind(request_id)
            .fetch_all(pool)
            .await?;
    if rows.is_empty() {
        return Ok(None);
    }
    let mut consumer = None;
    let mut producer = None;
    for (rt, uid) in rows {
        if rt == "production" {
            producer = uid;
        } else {
            consumer = uid;
        }
    }
    Ok(Some((consumer, producer)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(req: &str, no: u32, outcome: &'static str) -> CallMatchRow {
        CallMatchRow {
            request_id: req.to_string(),
            attempt_no: no,
            virtual_model_id: Some(1),
            physical_model_id: Some(2),
            channel_id: Some(3),
            endpoint_id: Some(4),
            credential_id: Some(5),
            producer_user_id: None,
            upstream_status: Some(502),
            outcome,
            failure_class: Some("upstream".into()),
            error_detail: Some("bad gateway".into()),
            started_at: 1_700_000_000,
            elapsed_ms: 42,
            created_at: 1_700_000_000,
        }
    }

    async fn pool() -> (SqlitePool, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let p = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(
                sqlx::sqlite::SqliteConnectOptions::new()
                    .filename(dir.path().join("t.db"))
                    .create_if_missing(true),
            )
            .await
            .unwrap();
        sqlx::query(
            "CREATE TABLE call_matches (\
             id INTEGER PRIMARY KEY AUTOINCREMENT, request_id TEXT NOT NULL, attempt_no INTEGER NOT NULL, \
             virtual_model_id INTEGER, physical_model_id INTEGER, channel_id INTEGER, endpoint_id INTEGER, \
             credential_id INTEGER, producer_user_id TEXT, upstream_status INTEGER, \
             outcome TEXT NOT NULL CHECK (outcome IN ('matched','failed')), failure_class TEXT, \
             error_detail TEXT, started_at INTEGER NOT NULL, elapsed_ms INTEGER, created_at INTEGER NOT NULL, \
             UNIQUE(request_id, attempt_no))",
        )
        .execute(&p)
        .await
        .unwrap();
        (p, dir)
    }

    /// 幂等:同 (request_id, attempt_no) 重复写零新增;只追加语义钉住。
    #[tokio::test]
    async fn unique_request_attempt_is_idempotent() {
        let (pool, _dir) = pool().await;
        let rows = vec![row("r1", 1, "failed"), row("r1", 2, "matched")];
        insert_matches_once(&pool, &rows).await.unwrap();
        insert_matches_once(&pool, &rows).await.unwrap();
        let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM call_matches")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(n, 2);
        let failed: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM call_matches WHERE outcome='failed'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(failed, 1);
    }
}
