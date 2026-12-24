//! 单元测试支撑(仅 cfg(test)):临时文件库 + 迁移 + 测试配置。
//! 与集成测试 tests/common 最小等价;复用同一套 Config 字面量。

use crate::config::Config;
use sqlx::SqlitePool;

pub fn test_config(db_path: &str) -> Config {
    Config {
        bind_addr: "127.0.0.1".into(),
        port: 0,
        database_url: db_path.to_string(),
        jwt_secret_hex: "b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2".into(),
        jwt_secret_old_hex: None,
        channel_secret: "abababababababababababababababababababababababababababababababab".into(),
        channel_secret_source: "explicit".into(),
        static_dir: String::new(),
        environment: "test".into(),
        deployment_role: "standalone".into(),
        trusted_proxies: Vec::new(),
        metrics_token: String::new(),
        db_max_connections: 1,
        db_busy_timeout_ms: 5000,
        // UNTRIBIUM_V1 F6:测试缺省不限(准入语义由 untribium_admission 专项覆盖)
        public_base_url: None,
        console_base_url: None,
        cors_allowed_origins: Vec::new(),
        webui_enabled: true,
    }
}

/// 临时文件库(内存库在多连接下会丢 schema)+ 基线初始化(UNQUADBIUM 令③)。
/// TempDir 须与池同生命周期(测试中以 `_dir` 绑定保持存活)。
pub async fn test_pool() -> (SqlitePool, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("test.db");
    let cfg = test_config(&path.to_string_lossy());
    let pool = crate::db_init::init_pool(&cfg).await.unwrap();
    crate::db_init::init_fresh_database(&cfg).await.unwrap();
    (pool, dir)
}

/// FERRUM_V1 D3(ADR-FR-03):连接 `owner_user_id` 必填(FK → users)——
/// 单测夹具的最小用户行(用户名随机避免 UNIQUE 冲突)。
pub async fn seed_user(pool: &SqlitePool) -> String {
    let username = format!("u{}", &uuid::Uuid::now_v7().simple().to_string()[..12]);
    hermes_router_account::store::register_auto(pool, &username, None, "hash")
        .await
        .unwrap()
        .id
}
