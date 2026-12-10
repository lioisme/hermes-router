//! 平台应收子账册(RUTHERFORDIUM_V1 D3 / RT-C4,Q-10/A)。
//!
//! 职责:把 `PLATFORM_RECEIVABLE`(聚合资产科目)落到**用户维切片** ——
//! ① 结算产生欠额时切一行(`record_tx`,由 `wallet::settle_usage` 同事务调用);
//! ② 充值入账按 FIFO 冲抵(`offset_tx`,由 `topup::settle_in_tx` 同事务调用);
//! ③ 完整性读数(`open_total`,与总账科目余额对账,入 integrity 出参)。
//!
//! 纪律:切片禁删禁改归属/金额(迁移触发器把守);冲抵只推进 `settled_micros`
//! 与状态翻转;人工核销(坏账)属业主政策位 —— 本模块只留 `written_off` 状态
//! 语义,核销动作另批(任务书 R-2)。

use hermes_core_data::TimeStamp;
use sqlx::SqliteConnection;

/// 结算产生欠额:切一片(同事务;`ref_id` = 结算幂等锚,可回溯到调用)。
pub async fn record_tx(
    conn: &mut SqliteConnection,
    user_id: &str,
    amount_micros: i64,
    ref_id: &str,
    now: TimeStamp,
) -> Result<(), sqlx::Error> {
    if amount_micros <= 0 {
        return Ok(());
    }
    sqlx::query(
        "INSERT INTO platform_receivables \
         (user_id, amount_micros, settled_micros, status, ref_kind, ref_id, created_at) \
         VALUES (?1, ?2, 0, 'open', 'call', ?3, ?4)",
    )
    .bind(user_id)
    .bind(amount_micros)
    .bind(ref_id)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(())
}

/// 充值冲抵:FIFO 推进该用户 open 切片的 `settled_micros`,返回**实际冲抵额**
/// (≤ 可用额;部分冲抵留 `open`,清完翻 `cleared`)。调用方必须:
/// 钱包入账 = 充值额 − 冲抵额,且同事务补一条 借 PSP_CLEARING / 贷
/// PLATFORM_RECEIVABLE 的清账分录(冲抵额)。
pub async fn offset_tx(
    conn: &mut SqliteConnection,
    user_id: &str,
    available_micros: i64,
    now: TimeStamp,
) -> Result<i64, sqlx::Error> {
    if available_micros <= 0 {
        return Ok(0);
    }
    let slices: Vec<(i64, i64, i64)> = sqlx::query_as(
        "SELECT id, amount_micros, settled_micros FROM platform_receivables \
         WHERE user_id = ?1 AND status = 'open' ORDER BY id",
    )
    .bind(user_id)
    .fetch_all(&mut *conn)
    .await?;
    let mut remaining = available_micros;
    let mut cleared_total = 0i64;
    for (id, amount, settled) in slices {
        if remaining <= 0 {
            break;
        }
        let due = amount - settled;
        let apply = due.min(remaining);
        let new_settled = settled + apply;
        let new_status = if new_settled >= amount {
            "cleared"
        } else {
            "open"
        };
        sqlx::query(
            "UPDATE platform_receivables \
             SET settled_micros = ?2, status = ?3, settled_at = ?4 WHERE id = ?1",
        )
        .bind(id)
        .bind(new_settled)
        .bind(new_status)
        .bind(now)
        .execute(&mut *conn)
        .await?;
        remaining -= apply;
        cleared_total += apply;
    }
    Ok(cleared_total)
}

/// 未清总额(完整性:应 == PLATFORM_RECEIVABLE 科目余额)。
pub async fn open_total(pool: &sqlx::SqlitePool) -> Result<i64, sqlx::Error> {
    let total: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(amount_micros - settled_micros), 0) FROM platform_receivables \
         WHERE status = 'open'",
    )
    .fetch_one(pool)
    .await?;
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests_support::test_pool;

    /// RT-C4:FIFO 冲抵(先入先清 / 部分冲抵留 open / 清完翻 cleared)。
    #[tokio::test]
    async fn offset_fifo_partial_and_clear() {
        let (pool, _dir) = test_pool().await;
        let mut conn = pool.acquire().await.unwrap();
        let now = TimeStamp::now();
        record_tx(&mut conn, "u1", 30_000_000, "r1", now)
            .await
            .unwrap();
        record_tx(&mut conn, "u1", 20_000_000, "r2", now)
            .await
            .unwrap();
        record_tx(&mut conn, "u2", 50_000_000, "r3", now)
            .await
            .unwrap();
        // 冲抵 40M:清完 r1(30M)+ 部分 r2(10M)
        let cleared = offset_tx(&mut conn, "u1", 40_000_000, now).await.unwrap();
        assert_eq!(cleared, 40_000_000);
        let (a, b): (String, i64) = sqlx::query_as(
            "SELECT status, settled_micros FROM platform_receivables WHERE ref_id = 'r1'",
        )
        .fetch_one(&mut *conn)
        .await
        .unwrap();
        assert_eq!((a.as_str(), b), ("cleared", 30_000_000));
        let (st, se): (String, i64) = sqlx::query_as(
            "SELECT status, settled_micros FROM platform_receivables WHERE ref_id = 'r2'",
        )
        .fetch_one(&mut *conn)
        .await
        .unwrap();
        assert_eq!((st.as_str(), se), ("open", 10_000_000));
        // 未清总额 = u1 剩 10M + u2 50M
        drop(conn);
        assert_eq!(open_total(&pool).await.unwrap(), 60_000_000);
    }

    /// RT-C4:切片不可删/不可改归属(触发器负控)。
    #[tokio::test]
    async fn slices_are_append_only() {
        let (pool, _dir) = test_pool().await;
        let mut conn = pool.acquire().await.unwrap();
        let now = TimeStamp::now();
        record_tx(&mut conn, "u1", 5_000_000, "r1", now)
            .await
            .unwrap();
        assert!(sqlx::query("DELETE FROM platform_receivables")
            .execute(&mut *conn)
            .await
            .is_err());
        assert!(
            sqlx::query("UPDATE platform_receivables SET amount_micros = 1")
                .execute(&mut *conn)
                .await
                .is_err()
        );
    }
}
