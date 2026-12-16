//! MIGRATION_LEDGER_V1(2026-12-14 业主令⑫)断言:账本写入、启动守卫、
//! 结构漂移修复段。判据全部是 schema/账本事实,不依赖业务 API。

mod common;

use common::*;
use hermes_router_gateway::db_init;
use sqlx::SqlitePool;

async fn ledger_rows(pool: &SqlitePool) -> Vec<(i64, String, String)> {
    sqlx::query_as("SELECT version, name, checksum FROM schema_migrations ORDER BY version")
        .fetch_all(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn fresh_database_writes_complete_ledger() {
    let (pool, _dir) = setup_db().await;
    let rows = ledger_rows(&pool).await;

    let baseline = rows
        .iter()
        .find(|(v, n, _)| *v == 0 && n == "schema_baseline")
        .unwrap_or_else(|| panic!("baseline ledger row missing: {rows:?}"));
    assert_eq!(baseline.2, db_init::baseline_fingerprint());

    for step in db_init::MIGRATION_STEPS {
        let row = rows
            .iter()
            .find(|(v, n, _)| *v == step.version && n == step.name)
            .unwrap_or_else(|| panic!("step {} ({}) missing from ledger", step.version, step.name));
        assert_eq!(row.2, db_init::sql_checksum(step.sql));
        if let Some(repair_sql) = step.repair_sql {
            let repair = rows
                .iter()
                .find(|(v, n, _)| {
                    *v == step.version * 1000 + 1 && n == &format!("{}_repair", step.name)
                })
                .unwrap_or_else(|| panic!("repair step {} missing from ledger", step.version));
            assert_eq!(repair.2, db_init::sql_checksum(repair_sql));
        }
    }
}

#[tokio::test]
async fn startup_guard_rejects_tampered_baseline_fingerprint() {
    let (pool, dir) = setup_db().await;
    sqlx::query("UPDATE schema_migrations SET checksum = 'tampered' WHERE version = 0")
        .execute(&pool)
        .await
        .unwrap();
    pool.close().await;

    let cfg = test_config(&dir.path().join("test.db").to_string_lossy());
    let error = db_init::ensure_schema_current(&cfg)
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("schema drift detected"), "{error}");
}

#[tokio::test]
async fn migrate_repairs_missing_marketing_objects() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = test_config(&dir.path().join("drift.db").to_string_lossy());
    let pool = db_init::init_pool(&cfg).await.unwrap();
    db_init::init_fresh_database(&cfg).await.unwrap();

    // 模拟 2026-12-14 营销 500 事故形态:代次已封印但营销对象残缺。
    // 子表先删,空表下 FK 不阻塞;账本一并删除 = 旧二进制安装形态,
    // 收编时必须重建 `schema_migrations` 并写入完整账本。
    for table in [
        "gift_code_claims",
        "gift_codes",
        "gift_code_batch_gifts",
        "gift_code_batches",
        "gift_issues",
        "quota_cards",
        "activity_claims",
        "activity_gifts",
        "activity_tasks",
        "activities",
        "gift_models",
        "tasks",
        "gifts",
        "schema_migrations",
    ] {
        sqlx::query(&format!("DROP TABLE {table}"))
            .execute(&pool)
            .await
            .unwrap();
    }
    pool.close().await;

    db_init::migrate_existing_database(&cfg).await.unwrap();

    // 收编后守卫必须接受(账本行齐全且校验和一致)。
    db_init::ensure_schema_current(&cfg).await.unwrap();

    let pool = db_init::init_pool(&cfg).await.unwrap();
    let rows = ledger_rows(&pool).await;
    assert!(rows
        .iter()
        .any(|(v, n, _)| *v == 0 && n == "schema_baseline"));
    let restored: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name IN \
         ('gifts','gift_models','tasks','activities','activity_tasks','activity_gifts', \
          'activity_claims','gift_code_batches','gift_code_batch_gifts','gift_codes', \
          'gift_code_claims','gift_issues','quota_cards')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(restored, 13);
}
