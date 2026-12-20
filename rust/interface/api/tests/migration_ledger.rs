//! 迁移代次守卫：基线建库只盖 user_version，不落迁移账本；
//! 启动只做只读代次等值；迁移只支持 35 -> 36。

mod common;

use common::*;
use hermes_router_gateway::db_init;
use sqlx::SqlitePool;

async fn generation(pool: &SqlitePool) -> i64 {
    sqlx::query_scalar("PRAGMA user_version")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn fresh_database_is_stamped_without_migration_ledger() {
    let (pool, _dir) = setup_db().await;
    assert_eq!(generation(&pool).await, db_init::SCHEMA_GENERATION);
    let ledger_tables: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'schema_migrations'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(ledger_tables, 0, "migration ledger table must not exist");
}

#[tokio::test]
async fn startup_guard_rejects_generation_mismatch() {
    let (pool, dir) = setup_db().await;
    sqlx::query("PRAGMA user_version = 1")
        .execute(&pool)
        .await
        .unwrap();
    pool.close().await;
    let cfg = test_config(&dir.path().join("test.db").to_string_lossy());
    let error = db_init::ensure_schema_current(&cfg)
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("schema generation mismatch"), "{error}");
}

#[tokio::test]
async fn migrate_rejects_unknown_generation_without_auto_repair() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = test_config(&dir.path().join("drift.db").to_string_lossy());
    let pool = db_init::init_pool(&cfg).await.unwrap();
    db_init::init_fresh_database(&cfg).await.unwrap();
    sqlx::query("PRAGMA user_version = 1")
        .execute(&pool)
        .await
        .unwrap();
    pool.close().await;

    let error = db_init::migrate_existing_database(&cfg)
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("unsupported schema generation"), "{error}");
}

#[tokio::test]
async fn migrate_upgrades_generation_35_to_36() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = test_config(&dir.path().join("v35.db").to_string_lossy());
    db_init::init_fresh_database(&cfg).await.unwrap();
    let pool = db_init::init_pool(&cfg).await.unwrap();
    sqlx::query("PRAGMA user_version = 35")
        .execute(&pool)
        .await
        .unwrap();
    pool.close().await;

    db_init::migrate_existing_database(&cfg).await.unwrap();
    let pool = db_init::init_pool(&cfg).await.unwrap();
    assert_eq!(generation(&pool).await, db_init::SCHEMA_GENERATION);
}
