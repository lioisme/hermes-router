//! `hermes-router-ledger` — 复式账本（PLUTONIUM_V1 D1）。
//!
//! 唯一写钱入口：所有资金事实 = `ledger_transactions` + `ledger_entries`；
//! 余额 = `ledger_balances` 物化投影（可由分录重放）。
//! FERRUM_V1 D6（令⑥「实时结算」）：冻结机制（`ledger_holds`/hold 模块）与
//! 结算重试出站（`settlement_outbox`/outbox 模块）零调用者，整链退役。
//!
//! 边界：本 crate 不认识 users/channels/models/call_logs；`owner_id` 为不透明
//! 字符串，存在性由调用方保证。依赖面 = `shared` + `data` + sqlx。

pub mod account;
pub mod error;
pub mod post;
pub mod types;

pub use error::{LedgerError, Result};
pub use types::*;

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
    use sqlx::{Connection as _, SqliteConnection, SqlitePool};

    async fn test_pool() -> (SqlitePool, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ledger.db");
        {
            let mut conn = SqliteConnection::connect_with(
                &SqliteConnectOptions::new()
                    .filename(&path)
                    .create_if_missing(true)
                    .foreign_keys(false)
                    .journal_mode(SqliteJournalMode::Wal),
            )
            .await
            .unwrap();
            // UNQUADBIUM 令③:直接应用全仓基线(零迁移链)。
            sqlx::raw_sql(include_str!("../../../db/schema_baseline.sql"))
                .execute(&mut conn)
                .await
                .unwrap();
            sqlx::raw_sql("PRAGMA user_version = 1;")
                .execute(&mut conn)
                .await
                .unwrap();
            let _ = conn.close().await;
        }
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(
                SqliteConnectOptions::new()
                    .filename(&path)
                    .create_if_missing(true)
                    .foreign_keys(true)
                    .journal_mode(SqliteJournalMode::Wal),
            )
            .await
            .unwrap();
        (pool, dir)
    }

    async fn account(pool: &SqlitePool, code: &str) -> AccountRow {
        account::account_by_code(pool, code, OwnerKind::Platform, None, "usd")
            .await
            .unwrap()
            .unwrap()
    }

    async fn user_account(pool: &SqlitePool, code: &str, user: &str) -> AccountRow {
        account::ensure_user_accounts(pool, user).await.unwrap();
        account::account_by_code(pool, code, OwnerKind::User, Some(user), "usd")
            .await
            .unwrap()
            .unwrap()
    }

    #[tokio::test]
    async fn topup_posts_balanced_double_entry() {
        let (pool, _dir) = test_pool().await;
        account::ensure_platform_accounts(&pool).await.unwrap();
        let psp = account(&pool, "PSP_CLEARING").await;
        let wallet = user_account(&pool, "USER_WALLET", "u1").await;
        let (txn, entries) = post::post_transaction(
            &pool,
            NewTransaction::two_legs(
                "t1",
                TxnType::Topup,
                "topup",
                "topup-1",
                psp.id,
                wallet.id,
                10_000_000,
                Some("idem-topup-1".into()),
            ),
        )
        .await
        .unwrap();
        assert_eq!(txn.status, "posted");
        assert_eq!(entries.len(), 2);
        let trial = account::trial_balance(&pool).await.unwrap();
        assert_eq!(trial.difference_micros, 0);
        let wb = account::balance(&pool, wallet.id).await.unwrap().unwrap();
        assert_eq!(wb.balance_micros, 10_000_000);
        assert_eq!(wb.available_micros, 10_000_000);
        let pb = account::balance(&pool, psp.id).await.unwrap().unwrap();
        assert_eq!(pb.balance_micros, 10_000_000);
    }

    #[tokio::test]
    async fn usage_charge_debits_wallet_and_credits_revenue() {
        let (pool, _dir) = test_pool().await;
        account::ensure_platform_accounts(&pool).await.unwrap();
        let psp = account(&pool, "PSP_CLEARING").await;
        let revenue = account(&pool, "PLATFORM_REVENUE").await;
        let wallet = user_account(&pool, "USER_WALLET", "u1").await;
        post::post_transaction(
            &pool,
            NewTransaction::two_legs(
                "topup-1",
                TxnType::Topup,
                "topup",
                "topup-1",
                psp.id,
                wallet.id,
                10_000_000,
                None,
            ),
        )
        .await
        .unwrap();
        post::post_transaction(
            &pool,
            NewTransaction::two_legs(
                "usage-1",
                TxnType::UsageCharge,
                "call",
                "call-1",
                wallet.id,
                revenue.id,
                1_200_000,
                Some("idem-usage-1".into()),
            ),
        )
        .await
        .unwrap();
        let wb = account::balance(&pool, wallet.id).await.unwrap().unwrap();
        assert_eq!(wb.balance_micros, 8_800_000);
        assert_eq!(wb.available_micros, 8_800_000);
        let rb = account::balance(&pool, revenue.id).await.unwrap().unwrap();
        assert_eq!(rb.balance_micros, 1_200_000);
        assert_eq!(
            account::trial_balance(&pool)
                .await
                .unwrap()
                .difference_micros,
            0
        );
    }

    #[tokio::test]
    async fn idempotent_replay_does_not_double_charge() {
        let (pool, _dir) = test_pool().await;
        account::ensure_platform_accounts(&pool).await.unwrap();
        let psp = account(&pool, "PSP_CLEARING").await;
        let wallet = user_account(&pool, "USER_WALLET", "u1").await;
        let txn = NewTransaction::two_legs(
            "t1",
            TxnType::Topup,
            "topup",
            "topup-1",
            psp.id,
            wallet.id,
            1_000_000,
            Some("idem-1".into()),
        );
        let (a, _) = post::post_transaction(&pool, txn.clone()).await.unwrap();
        let (b, _) = post::post_transaction(&pool, txn).await.unwrap();
        assert_eq!(a.id, b.id);
        let wb = account::balance(&pool, wallet.id).await.unwrap().unwrap();
        assert_eq!(wb.balance_micros, 1_000_000);
    }

    #[tokio::test]
    async fn user_wallet_cannot_go_negative() {
        let (pool, _dir) = test_pool().await;
        account::ensure_platform_accounts(&pool).await.unwrap();
        let revenue = account(&pool, "PLATFORM_REVENUE").await;
        let wallet = user_account(&pool, "USER_WALLET", "u1").await;
        let err = post::post_transaction(
            &pool,
            NewTransaction::two_legs(
                "usage-1",
                TxnType::UsageCharge,
                "call",
                "call-1",
                wallet.id,
                revenue.id,
                1_000_000,
                None,
            ),
        )
        .await
        .unwrap_err();
        assert!(matches!(
            err,
            LedgerError::NegativeBalance { .. } | LedgerError::InsufficientBalance { .. }
        ));
    }

    #[tokio::test]
    async fn trial_balance_detects_unbalanced_manual_entries() {
        let (pool, _dir) = test_pool().await;
        account::ensure_platform_accounts(&pool).await.unwrap();
        let psp = account(&pool, "PSP_CLEARING").await;
        let wallet = user_account(&pool, "USER_WALLET", "u1").await;
        post::post_transaction(
            &pool,
            NewTransaction::two_legs(
                "t1",
                TxnType::Topup,
                "topup",
                "topup-1",
                psp.id,
                wallet.id,
                1_000_000,
                None,
            ),
        )
        .await
        .unwrap();
        // 直接改物化余额模拟漂移（生产禁；测试用于证明试算能发现）。
        sqlx::query("UPDATE ledger_balances SET debit_total_micros = debit_total_micros + 1 WHERE account_id = ?")
            .bind(psp.id)
            .execute(&pool)
            .await
            .unwrap();
        let trial = account::trial_balance(&pool).await.unwrap();
        assert_ne!(trial.difference_micros, 0);
    }
}
