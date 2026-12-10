//! OpenAI Videos async task persistence (gateway-issued id ↔ upstream task id).

use serde::Serialize;
use sqlx::FromRow;

/// Row shape returned by the API and used by the polling path.
#[derive(Debug, Clone, FromRow, Serialize)]
pub struct VideoTaskRow {
    pub id: String,
    pub user_id: String,
    pub api_key_id: Option<i64>,
    pub virtual_model_id: Option<i64>,
    pub physical_model_id: Option<i64>,
    pub channel_id: Option<i64>,
    pub credential_id: Option<i64>,
    pub endpoint_id: Option<i64>,
    pub request_id: String,
    pub upstream_task_id: String,
    pub upstream_request_id: Option<String>,
    pub model: String,
    pub status: String,
    pub progress: Option<i64>,
    pub seconds: Option<i64>,
    pub size: Option<String>,
    pub error: Option<String>,
    pub quote_micros: i64,
    pub created_at: i64,
    pub updated_at: i64,
    pub completed_at: Option<i64>,
    pub expires_at: i64,
}

/// Create-side snapshot; owned so it can ride the usage writer queue.
#[derive(Debug, Clone)]
pub struct NewVideoTask {
    pub id: String,
    pub user_id: String,
    pub api_key_id: Option<i64>,
    pub virtual_model_id: Option<i64>,
    pub physical_model_id: Option<i64>,
    pub channel_id: Option<i64>,
    pub credential_id: Option<i64>,
    pub endpoint_id: Option<i64>,
    pub request_id: String,
    pub upstream_task_id: String,
    pub upstream_request_id: Option<String>,
    pub model: String,
    pub status: String,
    pub seconds: Option<u32>,
    pub size: Option<String>,
    pub quote_micros: i64,
    pub expires_at: i64,
}

pub async fn insert(pool: &sqlx::SqlitePool, task: &NewVideoTask) -> Result<(), sqlx::Error> {
    let mut conn = pool.acquire().await?;
    insert_tx(&mut conn, task).await
}

/// Same INSERT, caller-owned transaction: video create commits together with its bill.
pub async fn insert_tx(
    conn: &mut sqlx::SqliteConnection,
    task: &NewVideoTask,
) -> Result<(), sqlx::Error> {
    let now = hermes_router_platform::db::now_epoch();
    sqlx::query(
        "INSERT INTO video_tasks (id, user_id, api_key_id, virtual_model_id, physical_model_id, \
         channel_id, credential_id, endpoint_id, request_id, upstream_task_id, \
         upstream_request_id, model, status, seconds, size, quote_micros, created_at, updated_at, \
         expires_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&task.id)
    .bind(&task.user_id)
    .bind(task.api_key_id)
    .bind(task.virtual_model_id)
    .bind(task.physical_model_id)
    .bind(task.channel_id)
    .bind(task.credential_id)
    .bind(task.endpoint_id)
    .bind(&task.request_id)
    .bind(&task.upstream_task_id)
    .bind(&task.upstream_request_id)
    .bind(&task.model)
    .bind(&task.status)
    .bind(task.seconds.map(i64::from))
    .bind(&task.size)
    .bind(task.quote_micros)
    .bind(now)
    .bind(now)
    .bind(task.expires_at)
    .execute(conn)
    .await?;
    Ok(())
}

pub async fn get_for_user(
    pool: &sqlx::SqlitePool,
    id: &str,
    user_id: &str,
) -> Result<Option<VideoTaskRow>, sqlx::Error> {
    sqlx::query_as::<_, VideoTaskRow>("SELECT * FROM video_tasks WHERE id = ? AND user_id = ?")
        .bind(id)
        .bind(user_id)
        .fetch_optional(pool)
        .await
}

pub async fn get_by_request(
    pool: &sqlx::SqlitePool,
    request_id: &str,
    user_id: &str,
) -> Result<Option<VideoTaskRow>, sqlx::Error> {
    sqlx::query_as::<_, VideoTaskRow>(
        "SELECT * FROM video_tasks WHERE request_id = ? AND user_id = ?",
    )
    .bind(request_id)
    .bind(user_id)
    .fetch_optional(pool)
    .await
}

pub async fn update_status(
    pool: &sqlx::SqlitePool,
    id: &str,
    status: &str,
    progress: Option<i64>,
    error: Option<&str>,
    completed_at: Option<i64>,
) -> Result<(), sqlx::Error> {
    let now = hermes_router_platform::db::now_epoch();
    sqlx::query(
        "UPDATE video_tasks SET status = ?, progress = ?, error = ?, completed_at = ?, \
         updated_at = ? WHERE id = ?",
    )
    .bind(status)
    .bind(progress)
    .bind(error)
    .bind(completed_at)
    .bind(now)
    .bind(id)
    .execute(pool)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::sqlite::SqlitePoolOptions;

    #[tokio::test]
    async fn insert_query_and_update_roundtrip() {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::raw_sql(crate::db_init::BASELINE_SQL)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO users (id, username, password_hash, created_at, updated_at) \
             VALUES ('u1', 'u1', 'x', 0, 0)",
        )
        .execute(&pool)
        .await
        .unwrap();

        insert(
            &pool,
            &NewVideoTask {
                id: "video_req-1".into(),
                user_id: "u1".into(),
                api_key_id: None,
                virtual_model_id: None,
                physical_model_id: None,
                channel_id: None,
                credential_id: None,
                endpoint_id: None,
                request_id: "req-1".into(),
                upstream_task_id: "minimax:abc".into(),
                upstream_request_id: Some("cf-ray".into()),
                model: "minimax-h3-video".into(),
                status: "queued".into(),
                seconds: Some(4),
                size: Some("1280x720".into()),
                quote_micros: 1_000,
                expires_at: 10,
            },
        )
        .await
        .unwrap();

        let row = get_for_user(&pool, "video_req-1", "u1")
            .await
            .unwrap()
            .expect("task row");
        assert_eq!(row.status, "queued");
        assert_eq!(row.upstream_task_id, "minimax:abc");
        assert!(get_for_user(&pool, "video_req-1", "u2")
            .await
            .unwrap()
            .is_none());

        update_status(&pool, "video_req-1", "completed", Some(100), None, Some(42))
            .await
            .unwrap();
        let row = get_for_user(&pool, "video_req-1", "u1")
            .await
            .unwrap()
            .expect("task row");
        assert_eq!(row.status, "completed");
        assert_eq!(row.progress, Some(100));
        assert_eq!(row.completed_at, Some(42));
    }
}
