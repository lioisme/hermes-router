//! PRASEODYMIUM_V1 D12 / AC-RG8 → UNQUADPENTIUM_V1 令⑪改判。
//!
//! ADR-P8 总开关(`routing_policy_v2_enabled`)随遗留终局清除退役 —— 新路由
//! 体系**无条件生效**(注册表策略 + 弹性参数 + 归因规则 + 同腿重试)。本文件
//! 保留两层验收:弹性键组出厂值(现状等值)与策略注册表挂靠链路(AC-RG1)。

use hermes_router_gateway::config::Config;
use hermes_router_gateway::db::settings;
use hermes_router_gateway::db_init;
use sqlx::SqlitePool;

async fn setup_db() -> (SqlitePool, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("test.db");
    let cfg = Config {
        bind_addr: "127.0.0.1".into(),
        port: 0,
        database_url: path.to_string_lossy().to_string(),
        jwt_secret_hex: "b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2".into(),
        jwt_secret_old_hex: None,
        channel_secret: "0011223344556677889900aabbccddee0011223344556677889900aabbccddee".into(),
        channel_secret_source: "explicit".into(),
        static_dir: String::new(),
        environment: "test".into(),
        deployment_role: "standalone".into(),
        trusted_proxies: Vec::new(),
        metrics_token: String::new(),
        db_max_connections: 1,
        db_busy_timeout_ms: 5000,
        public_base_url: None,
    };
    let pool = db_init::init_pool(&cfg).await.unwrap();
    db_init::init_fresh_database(&cfg).await.unwrap();
    (pool, dir)
}

/// 出厂态:9 枚弹性键齐备且缺省值 = 现状等值(开关位已退役,不再入册)。
#[tokio::test]
async fn factory_defaults_resilience_keys_present() {
    let (pool, _dir) = setup_db().await;
    assert_eq!(
        settings::resilience_backoff_multiplier_permille(&pool)
            .await
            .unwrap(),
        2000
    );
    assert_eq!(
        settings::resilience_backoff_cap_secs(&pool).await.unwrap(),
        3600
    );
    assert_eq!(
        settings::resilience_failure_threshold(&pool).await.unwrap(),
        1
    );
    assert_eq!(
        settings::resilience_half_open_probes(&pool).await.unwrap(),
        1
    );
    assert_eq!(
        settings::retry_same_leg_max(&pool).await.unwrap(),
        0,
        "同腿重试出厂关 = 现状等值"
    );
    assert_eq!(
        settings::retry_total_time_budget_ms(&pool).await.unwrap(),
        0,
        "时间预算出厂不限 = 现状等值"
    );
    assert_eq!(settings::attribution_rules_enabled(&pool).await.unwrap(), 1);
    assert_eq!(
        settings::decision_sample_rate_permille(&pool)
            .await
            .unwrap(),
        1000
    );
    // 地板别名键 = 旧 leg_cooldown_secs 同行(ADR-P2 单一事实源)
    let floor = settings::resilience_cooldown_floor_secs(&pool)
        .await
        .unwrap();
    let legacy = settings::leg_cooldown_secs(&pool).await.unwrap();
    assert_eq!(
        floor, legacy,
        "resilience_cooldown_floor_secs 承旧键(零第二事实源)"
    );
}

/// 策略注册表挂靠链路(AC-RG1 数据面):建策略行 → 平台模型挂靠 → 读回一致;
/// 解绑 = NULL(路由身份回落缺省 `priority_weight`,UNQUADPENTIUM_V1 令⑪)。
#[tokio::test]
async fn policy_binding_roundtrip_and_unbind() {
    let (pool, _dir) = setup_db().await;
    let row = hermes_router_gateway::db::routing_policies::create_policy(
        &pool,
        "li-main",
        "least_inflight",
        "{}",
        true,
    )
    .await
    .unwrap();
    // 平台模型行 + 挂靠
    sqlx::query("INSERT INTO virtual_models (name, routing_policy_id, created_at) VALUES ('vm-a', ?, 1767225600)")
        .bind(row.id)
        .execute(&pool)
        .await
        .unwrap();
    let bound: Option<i64> =
        sqlx::query_scalar("SELECT routing_policy_id FROM virtual_models WHERE name = 'vm-a'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(bound, Some(row.id));
    // 解绑
    hermes_router_gateway::db::virtual_models::set_routing_policy(&pool, bound.unwrap(), None)
        .await
        .unwrap();
    let unbound: Option<i64> =
        sqlx::query_scalar("SELECT routing_policy_id FROM virtual_models WHERE name = 'vm-a'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(unbound, None, "解绑 = 缺省 priority_weight(令⑪)");
    // 渠道挂靠(凭证调度)
    // RADON_V1 D10:owner 列已退役 —— 连接只持 slug/协议集。
    sqlx::query(
        "INSERT INTO users (id, username, email, password_hash, created_at, updated_at) \
         VALUES ('u-sw', 'u-sw', 'u-sw@x', 'h', 1757900000, 1757900000)",
    )
    .execute(&pool)
    .await
    .unwrap();
    // MERIDIAN_V1 D2(023):channels.name 退役,slug 为唯一标识
    sqlx::query("INSERT INTO channels (slug, protocols) VALUES ('ch-a', '[]')")
        .execute(&pool)
        .await
        .unwrap();
    let ch_id: i64 = sqlx::query_scalar("SELECT id FROM channels WHERE slug = 'ch-a'")
        .fetch_one(&pool)
        .await
        .unwrap();
    hermes_router_gateway::db::channels::set_attempt_policy(&pool, ch_id, Some(row.id))
        .await
        .unwrap();
    let attempt_bound: Option<i64> =
        sqlx::query_scalar("SELECT attempt_policy_id FROM channels WHERE id = ?")
            .bind(ch_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(attempt_bound, Some(row.id));
    // 删策略行 = ON DELETE SET NULL(挂靠自动解绑,回落缺省)
    hermes_router_gateway::db::routing_policies::delete_policy(&pool, row.id)
        .await
        .unwrap();
    let after_delete: Option<i64> =
        sqlx::query_scalar("SELECT attempt_policy_id FROM channels WHERE id = ?")
            .bind(ch_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        after_delete, None,
        "策略行删除 = 挂靠 SET NULL(AC-RG1 停用链路)"
    );
}

/// WO-146 C-T5:least_cost kind 注册表贯通 —— 建策略行 → DB 解析读回;
/// 词表 = 核心 `ROUTE_POLICY_KINDS`(管理端校验自动放行,零 schema 变更)。
#[tokio::test]
async fn least_cost_policy_kind_resolves_from_binding() {
    let (pool, _dir) = setup_db().await;
    let row = hermes_router_gateway::db::routing_policies::create_policy(
        &pool,
        "li-cost",
        "least_cost",
        "{}",
        true,
    )
    .await
    .unwrap();
    let kind = hermes_router_gateway::db::routing_policies::resolve_route_kind(
        &pool,
        Some(row.id),
        "priority_weight",
    )
    .await;
    assert_eq!(
        kind, "least_cost",
        "least_cost 策略行解析读回(C-T5 注册表贯通)"
    );
}
