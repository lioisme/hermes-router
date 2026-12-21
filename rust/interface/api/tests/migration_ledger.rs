//! 迁移代次守卫：基线建库只盖 user_version，不落迁移账本；
//! 启动只做只读代次等值；迁移沿 `UPGRADE_CHAIN`（35→36→37）升级。

mod common;

use common::*;
use hermes_router_db::Pool as DbPool;
use hermes_router_gateway::db_init;

async fn generation(pool: &DbPool) -> i64 {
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

/// 把一张当前代次的库降级成 gen-36 形状:补回策略注册表与两个外键列,去掉
/// 36→37 新增的列。只用于让升级链的每一支脚本都有真实的东西可做。
async fn downgrade_to_gen_36_shape(pool: &DbPool) {
    sqlx::raw_sql(
        "CREATE TABLE routing_policies (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL UNIQUE,
            kind TEXT NOT NULL,
            params_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(params_json)),
            is_active INTEGER NOT NULL DEFAULT 1,
            created_at INTEGER NOT NULL
        );
        ALTER TABLE virtual_models ADD COLUMN routing_policy_id INTEGER REFERENCES routing_policies(id) ON DELETE SET NULL;
        ALTER TABLE channels ADD COLUMN attempt_policy_id INTEGER REFERENCES routing_policies(id) ON DELETE SET NULL;
        ALTER TABLE virtual_model_routes DROP COLUMN position;
        ALTER TABLE channel_credentials DROP COLUMN priority;
        ALTER TABLE channel_credentials DROP COLUMN weight;
        ALTER TABLE channel_credentials DROP COLUMN position;
        ALTER TABLE provider_instances DROP COLUMN proxy_url_cipher;
        ALTER TABLE provider_instances DROP COLUMN proxy_url_hint;
        PRAGMA user_version = 36;",
    )
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn migrate_upgrades_generation_35_to_current() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = test_config(&dir.path().join("v35.db").to_string_lossy());
    db_init::init_fresh_database(&cfg).await.unwrap();
    let pool = db_init::init_pool(&cfg).await.unwrap();
    downgrade_to_gen_36_shape(&pool).await;
    // gen-35 独有、由 35→36 脚本删除的表:在场即证明该步确实执行而不是被跳过。
    sqlx::query("CREATE TABLE schema_migrations (id INTEGER PRIMARY KEY)")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("PRAGMA user_version = 35")
        .execute(&pool)
        .await
        .unwrap();
    pool.close().await;

    db_init::migrate_existing_database(&cfg).await.unwrap();
    let pool = db_init::init_pool(&cfg).await.unwrap();
    assert_eq!(generation(&pool).await, db_init::SCHEMA_GENERATION);
    let retired: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name IN ('schema_migrations', 'routing_policies')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(retired, 0, "链上每一支脚本的删除都必须生效");
}

/// 升级链是连续的：从链上最老的代次出发，每一支脚本都跑过，最后停在当前代次。
#[tokio::test]
async fn dry_run_reports_every_step_of_the_chain() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = test_config(&dir.path().join("v35.db").to_string_lossy());
    db_init::init_fresh_database(&cfg).await.unwrap();
    let pool = db_init::init_pool(&cfg).await.unwrap();
    downgrade_to_gen_36_shape(&pool).await;
    sqlx::query("CREATE TABLE schema_migrations (id INTEGER PRIMARY KEY)")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("PRAGMA user_version = 35")
        .execute(&pool)
        .await
        .unwrap();
    pool.close().await;

    let report = db_init::migrate_dry_run_report(&cfg).await.unwrap();
    let expected: Vec<String> = (35..db_init::SCHEMA_GENERATION)
        .map(|from| format!("would upgrade schema generation {from} -> {}", from + 1))
        .collect();
    assert_eq!(report, expected);
    // 只报不写：预演后库仍在 35,链上要删的表与注册表都原样在场。
    assert_eq!(db_init::database_generation(&cfg).await.unwrap(), 35);
    let pool = db_init::init_pool(&cfg).await.unwrap();
    let untouched: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name IN ('schema_migrations', 'routing_policies')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(untouched, 2, "预演回滚后库原样");
}

#[tokio::test]
async fn dry_run_is_clean_on_a_current_database() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = test_config(&dir.path().join("current.db").to_string_lossy());
    db_init::init_fresh_database(&cfg).await.unwrap();
    assert!(db_init::migrate_dry_run_report(&cfg)
        .await
        .unwrap()
        .is_empty());
}

/// 36→37：策略落列。存量绑定关系按迁移文件的折叠规则落到各自主人的列上，
/// `routing_policies` 退役，路由与凭证得到显式 `position`。
#[tokio::test]
async fn upgrade_36_to_37_folds_policies_onto_their_owners() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = test_config(&dir.path().join("v36.db").to_string_lossy());
    db_init::init_fresh_database(&cfg).await.unwrap();
    let pool = db_init::init_pool(&cfg).await.unwrap();

    downgrade_to_gen_36_shape(&pool).await;

    sqlx::raw_sql(
        "INSERT INTO routing_policies (id, name, kind, created_at) VALUES
            (1, 'legacy-pw', 'priority_weight', 0),
            (2, 'legacy-fo', 'failover', 0),
            (3, 'inactive-w', 'weighted_round_robin', 0),
            (4, 'legacy-cm', 'credential_major', 0),
            (5, 'ordered', 'ordered', 0),
            (6, 'weighted', 'weighted', 0);
        UPDATE routing_policies SET is_active = 0 WHERE id = 3;
        INSERT INTO virtual_models (id, name, created_at, routing_policy_id) VALUES
            (100, 'vm-weighted', 0, 1),
            (101, 'vm-ordered', 0, 2),
            (102, 'vm-inactive', 0, 3),
            (103, 'vm-unbound', 0, NULL);
        INSERT INTO channels (id, slug, attempt_policy_id) VALUES
            (1, 'prov-rotate-legacy', 4),
            (2, 'prov-ordered', 5),
            (3, 'prov-weighted', 6),
            (4, 'prov-unbound', NULL);
        INSERT INTO physical_models (id, channel_id, vendor_model_id)
            SELECT 10 + n, 1, 'm-' || n FROM (SELECT 0 AS n UNION SELECT 1 UNION SELECT 2);
        INSERT INTO virtual_model_routes (id, virtual_model_id, physical_model_id)
            SELECT 900 + n, 100, 10 + n FROM (SELECT 0 AS n UNION SELECT 1 UNION SELECT 2);
        INSERT INTO channel_credentials (id, channel_id, key_cipher)
            SELECT 50 + n, 1, X'00' FROM (SELECT 0 AS n UNION SELECT 1 UNION SELECT 2);
        PRAGMA user_version = 36;",
    )
    .execute(&pool)
    .await
    .unwrap();
    pool.close().await;

    let report = db_init::migrate_dry_run_report(&cfg).await.unwrap();
    assert_eq!(
        report,
        vec![
            "would upgrade schema generation 36 -> 37".to_string(),
            "would upgrade schema generation 37 -> 38".to_string(),
        ]
    );
    assert_eq!(db_init::database_generation(&cfg).await.unwrap(), 36);

    db_init::migrate_existing_database(&cfg).await.unwrap();
    let pool = db_init::init_pool(&cfg).await.unwrap();
    assert_eq!(generation(&pool).await, db_init::SCHEMA_GENERATION);

    let policies: Vec<(i64, String)> =
        sqlx::query_as("SELECT id, routing_policy FROM virtual_models WHERE id >= 100 ORDER BY id")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        policies,
        vec![
            (100, "weighted".to_string()),
            (101, "ordered".to_string()),
            (102, "ordered".to_string()),
            (103, "ordered".to_string()),
        ]
    );
    let credential_policies: Vec<(i64, String)> =
        sqlx::query_as("SELECT id, credential_policy FROM channels ORDER BY id")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        credential_policies,
        vec![
            (1, "rotate".to_string()),
            (2, "ordered".to_string()),
            (3, "weighted".to_string()),
            (4, "rotate".to_string()),
        ]
    );
    let registry_left: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM sqlite_master WHERE name = 'routing_policies'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(registry_left, 0, "routing_policies must be dropped");
    let positions: Vec<(i64, i64)> =
        sqlx::query_as("SELECT id, position FROM virtual_model_routes ORDER BY id")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(positions, vec![(900, 0), (901, 1), (902, 2)]);
    let creds: Vec<(i64, i64, i64, i64)> = sqlx::query_as(
        "SELECT id, priority, weight, position FROM channel_credentials ORDER BY id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(creds, vec![(50, 0, 1, 0), (51, 0, 1, 1), (52, 0, 1, 2)]);
    let violations: Vec<(i64, i64, String, i64)> = sqlx::query_as("PRAGMA foreign_key_check")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert!(violations.is_empty(), "{violations:?}");
}

/// 37→38：存量 `config.proxy_url` 密封进加密列且从 config 移除;回显 hint 脱敏。
#[tokio::test]
async fn upgrade_37_to_38_seals_legacy_proxy_url() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = test_config(&dir.path().join("v37_proxy.db").to_string_lossy());
    db_init::init_fresh_database(&cfg).await.unwrap();
    let pool = db_init::init_pool(&cfg).await.unwrap();
    // 还原 gen-37 形状：无代理加密列。
    sqlx::raw_sql(
        "ALTER TABLE provider_instances DROP COLUMN proxy_url_cipher;
         ALTER TABLE provider_instances DROP COLUMN proxy_url_hint;
         PRAGMA user_version = 37;",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::raw_sql(
        "INSERT INTO channels (id, slug, protocols) VALUES (7, 'inst-legacy', '[]');
         INSERT INTO provider_instances
            (id, instance_uid, slug, display_name, driver_name, channel_id, config, created_at, updated_at)
         VALUES (9, 'pi_legacy', 'inst-legacy', 'Legacy', 'openai-completions', 7,
                 '{\"proxy_url\":\"http://user:secret@proxy.example:8080\",\"model\":\"x\"}', 0, 0);",
    )
    .execute(&pool)
    .await
    .unwrap();
    pool.close().await;

    db_init::migrate_existing_database(&cfg).await.unwrap();
    let pool = db_init::init_pool(&cfg).await.unwrap();
    assert_eq!(generation(&pool).await, db_init::SCHEMA_GENERATION);
    let (config, cipher, hint): (String, Vec<u8>, String) = sqlx::query_as(
        "SELECT config, proxy_url_cipher, proxy_url_hint FROM provider_instances WHERE id = 9",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let config_json: serde_json::Value = serde_json::from_str(&config).unwrap();
    assert!(
        config_json.get("proxy_url").is_none(),
        "config 不得保留明文代理: {config}"
    );
    assert_eq!(config_json["model"], "x", "其它配置键保留");
    assert_eq!(
        hint, "http://proxy.example:8080",
        "hint 只留 scheme://host:port"
    );
    assert!(!hint.contains("secret"));
    let plain = hermes_router_platform::crypto::instance_proxy_secret::decrypt(
        &cfg.channel_secret,
        9,
        &cipher,
    )
    .unwrap();
    assert_eq!(plain, "http://user:secret@proxy.example:8080");
    // AAD 绑定实例行 id：换 id 必败
    assert!(
        hermes_router_platform::crypto::instance_proxy_secret::decrypt(
            &cfg.channel_secret,
            10,
            &cipher
        )
        .is_err()
    );
}

/// 37→38：有存量明文代理而无主密钥 ⇒ 拒绝迁移,绝不写明文/丢代理。
#[tokio::test]
async fn upgrade_37_to_38_refuses_without_master_key_when_legacy_proxy_exists() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir
        .path()
        .join("v37_nokey.db")
        .to_string_lossy()
        .to_string();
    let mut cfg = test_config(&path);
    cfg.channel_secret = String::new();
    db_init::init_fresh_database(&cfg).await.unwrap();
    let pool = db_init::init_pool(&cfg).await.unwrap();
    sqlx::raw_sql(
        "ALTER TABLE provider_instances DROP COLUMN proxy_url_cipher;
         ALTER TABLE provider_instances DROP COLUMN proxy_url_hint;
         INSERT INTO channels (id, slug, protocols) VALUES (7, 'inst-legacy', '[]');
         INSERT INTO provider_instances
            (id, instance_uid, slug, display_name, driver_name, channel_id, config, created_at, updated_at)
         VALUES (9, 'pi_legacy', 'inst-legacy', 'Legacy', 'openai-completions', 7,
                 '{\"proxy_url\":\"http://proxy.example:8080\"}', 0, 0);
         PRAGMA user_version = 37;",
    )
    .execute(&pool)
    .await
    .unwrap();
    pool.close().await;

    let err = db_init::migrate_existing_database(&cfg)
        .await
        .unwrap_err()
        .to_string();
    assert!(err.contains("master key is required"), "{err}");
    // 事务回滚：库仍在 37,明文未被静默丢弃
    assert_eq!(db_init::database_generation(&cfg).await.unwrap(), 37);
}
