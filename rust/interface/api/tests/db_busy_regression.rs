//! DB busy regression: many concurrent writers must queue on BEGIN IMMEDIATE
//! and never surface SQLITE_BUSY. The production pool uses a single SQLite
//! writer; the old DEFERRED read-then-write pattern could return BUSY_SNAPSHOT
//! immediately even with a large busy_timeout.

mod common;

use std::sync::Arc;

use common::*;
use hermes_router_gateway::db::{users, wallet, TimeStamp};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_immediate_writes_do_not_return_busy() {
    let (pool, _dir) = setup_db().await;
    let user = users::register_auto(&pool, "race", Some("race@x.com"), "hash")
        .await
        .unwrap();
    fund_wallet(&pool, &user.id, 10_000_000).await;

    let pool = Arc::new(pool);
    let mut tasks = Vec::new();
    for _ in 0..32 {
        let pool = Arc::clone(&pool);
        let user_id = user.id.clone();
        tasks.push(tokio::spawn(async move {
            for n in 0..20 {
                let mut tx = pool
                    .begin_with("BEGIN IMMEDIATE")
                    .await
                    .expect("write transaction should acquire the writer lock");
                wallet::adjust_with_ledger_tx(
                    &mut tx,
                    &user_id,
                    1,
                    "adjust",
                    "db busy regression",
                    None,
                    wallet::LedgerTxnType::Adjustment,
                    "wallet_adjust",
                    "PLATFORM_EQUITY",
                    TimeStamp::now(),
                )
                .await
                .expect("wallet adjustment should not hit db_busy")
                .expect("wallet row exists");
                tx.commit().await.expect("commit should not hit db_busy");
                let _ = n;
            }
        }));
    }
    for task in tasks {
        task.await.expect("writer task panicked");
    }

    let balance = wallet::balance(&*pool, &user.id).await.unwrap();
    assert_eq!(balance, 10_000_000 + 32 * 20);
}
