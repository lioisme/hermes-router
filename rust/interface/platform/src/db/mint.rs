//! 铸币待批单仓储(LAWRENCIUM_V1 D8;第一百次业主令⑪)。
//!
//! 表属主 = commerce 链(2079 `admin_mint_requests`);本模块是平台面唯一读写下沉
//! —— SQL 禁住 api handler(C15)。双人复核口径见模块头 `economy_admin`。

use hermes_core_data::TimeStamp;
use serde::Serialize;
use sqlx::FromRow;

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct MintRequestRow {
    pub id: i64,
    pub kind: String,
    pub target_user_id: String,
    pub amount_micros: i64,
    pub memo: String,
    pub status: String,
    pub requested_by: String,
    pub decided_by: Option<String>,
    pub decided_at: Option<i64>,
    pub created_at: TimeStamp,
}

const COLS: &str = "id, kind, target_user_id, amount_micros, memo, status, requested_by, \
     decided_by, decided_at, created_at";

/// 创建待批单(tx 形态;与 Idempotency-Key 同事务 —— 写锁纪律,禁 tx 内另取池连接)。
pub async fn create_tx(
    conn: &mut sqlx::SqliteConnection,
    target_user_id: &str,
    amount_micros: i64,
    memo: &str,
    requested_by: &str,
    now: TimeStamp,
) -> Result<MintRequestRow, sqlx::Error> {
    sqlx::query_as::<_, MintRequestRow>(
        "INSERT INTO admin_mint_requests \
         (kind, target_user_id, amount_micros, memo, status, requested_by, created_at) \
         VALUES ('wallet_adjust', ?, ?, ?, 'pending', ?, ?) RETURNING id, kind, \
         target_user_id, amount_micros, memo, status, requested_by, decided_by, decided_at, \
         created_at",
    )
    .bind(target_user_id)
    .bind(amount_micros)
    .bind(memo)
    .bind(requested_by)
    .bind(now)
    .fetch_one(&mut *conn)
    .await
}

pub async fn find_by_id(
    pool: &sqlx::SqlitePool,
    id: i64,
) -> Result<Option<MintRequestRow>, sqlx::Error> {
    sqlx::query_as::<_, MintRequestRow>(&format!(
        "SELECT {COLS} FROM admin_mint_requests WHERE id = ?"
    ))
    .bind(id)
    .fetch_optional(pool)
    .await
}

/// 目标用户**当日**(Utc 日界)已批准的铸币 |净额| 合计(直接小额调账不经本表,
/// 由调用方另加 `wallet_transactions` 当日 admin 调账合计)。
pub async fn approved_today_micros(
    pool: &sqlx::SqlitePool,
    target_user_id: &str,
    day_start: i64,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COALESCE(SUM(ABS(amount_micros)), 0) FROM admin_mint_requests \
         WHERE kind = 'wallet_adjust' AND status = 'approved' \
           AND target_user_id = ? AND COALESCE(decided_at, 0) >= ?",
    )
    .bind(target_user_id)
    .bind(day_start)
    .fetch_one(pool)
    .await
}

/// 目标用户当日经**直接调账**入账的合计(wallet_transactions 的 topup/adjust;
/// 与待批单合计共同构成日累计铸币口径)。
pub async fn direct_adjusted_today_micros(
    pool: &sqlx::SqlitePool,
    target_user_id: &str,
    day_start: i64,
) -> Result<i64, sqlx::Error> {
    // WO-153 令③:额度口径 = 真金白银入账(topup)+ 人工调整(adjust);
    // 兑换码核销(`redeem`)走独立的「铸造上限」闸(按码铸造批/日限额),不在此重复计。
    sqlx::query_scalar(
        "SELECT COALESCE(SUM(ABS(amount_micros)), 0) FROM wallet_transactions \
         WHERE user_id = ? AND kind IN ('topup', 'adjust') AND created_at >= ?",
    )
    .bind(target_user_id)
    .bind(day_start)
    .fetch_one(pool)
    .await
}

/// 决定单(批准/驳回):pending → decided 的条件 UPDATE(0 行 = 已决定/不存在)。
/// 返回受影响行数;金额动账由调用方在同一事务内完成。
pub async fn decide_tx(
    conn: &mut sqlx::SqliteConnection,
    id: i64,
    status: &str,
    decided_by: &str,
    now: TimeStamp,
) -> Result<u64, sqlx::Error> {
    sqlx::query(
        "UPDATE admin_mint_requests SET status = ?, decided_by = ?, decided_at = ? \
         WHERE id = ? AND status = 'pending'",
    )
    .bind(status)
    .bind(decided_by)
    .bind(now)
    .bind(id)
    .execute(conn)
    .await
    .map(|r| r.rows_affected())
}

/// 分页(status = None → 全部;时间序倒排)。
pub async fn list(
    pool: &sqlx::SqlitePool,
    status: Option<&str>,
    limit: i64,
    offset: i64,
) -> Result<(Vec<MintRequestRow>, i64), sqlx::Error> {
    let w = if status.is_some() {
        " WHERE status = ?"
    } else {
        ""
    };
    let count_sql = format!("SELECT COUNT(*) FROM admin_mint_requests{w}");
    let list_sql =
        format!("SELECT {COLS} FROM admin_mint_requests{w} ORDER BY id DESC LIMIT ? OFFSET ?");
    let mut count_q = sqlx::query_scalar::<_, i64>(&count_sql);
    let mut list_q = sqlx::query_as::<_, MintRequestRow>(&list_sql);
    if let Some(s) = status {
        count_q = count_q.bind(s);
        list_q = list_q.bind(s);
    }
    let total = count_q.fetch_one(pool).await?;
    let rows = list_q.bind(limit).bind(offset).fetch_all(pool).await?;
    Ok((rows, total))
}
