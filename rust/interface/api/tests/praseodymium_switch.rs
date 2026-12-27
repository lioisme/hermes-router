//! PRASEODYMIUM_V1 D12 / AC-RG8 → UNQUADPENTIUM_V1 令⑪ → OGANESSON_V1 T3.1。
//!
//! 路由体系**无条件生效**;本文件保留两层验收:弹性键组出厂值(现状等值)与
//! 「策略是使用方的属性」数据面(平台模型 `routing_policy` / 渠道 `credential_policy`
//! 两列 + 路由显式顺序 + 凭据调度三事实)。

use hermes_router_db::Pool as DbPool;
use hermes_router_gateway::config::Config;
use hermes_router_gateway::db::settings;
use hermes_router_gateway::db::{
    channel_credentials::{self, ChannelCredentialRow, CredentialScheduling},
    channels, route_targets,
    virtual_models::{self, RouteRow, VirtualModelRow},
};
use hermes_router_gateway::db_init;

async fn setup_db() -> (DbPool, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("test.db");
    let cfg = Config {
        bind_addr: "127.0.0.1".into(),
        port: 0,
        database_url: path.to_string_lossy().to_string(),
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
        public_base_url: None,
        console_base_url: None,
        cors_allowed_origins: Vec::new(),
        webui_enabled: true,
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

async fn seed_channel(pool: &DbPool, slug: &str) -> i64 {
    sqlx::query("INSERT INTO channels (slug, protocols) VALUES (?, '[]')")
        .bind(slug)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query_scalar("SELECT id FROM channels WHERE slug = ?")
        .bind(slug)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn seed_physical_model(pool: &DbPool, channel_id: i64, name: &str) -> i64 {
    sqlx::query("INSERT INTO physical_models (channel_id, vendor_model_id) VALUES (?, ?)")
        .bind(channel_id)
        .bind(name)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query_scalar("SELECT id FROM physical_models WHERE vendor_model_id = ?")
        .bind(name)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn route_positions(pool: &DbPool, vm_id: i64) -> Vec<(i64, i64)> {
    sqlx::query_as(
        "SELECT id, position FROM virtual_model_routes WHERE virtual_model_id = ? ORDER BY position",
    )
    .bind(vm_id)
    .fetch_all(pool)
    .await
    .unwrap()
}

/// 策略落列:两列各有缺省、可改、词表由 DB CHECK 闭集约束(管理面的
/// `invalid_policy_kind` 之外的第二道闸)。
#[tokio::test]
async fn policies_are_columns_with_closed_vocabularies() {
    let (pool, _dir) = setup_db().await;
    let vm = virtual_models::create(&pool, "vm-a", "", 0, 0, 0, "normal", true)
        .await
        .unwrap();
    let ch_id = seed_channel(&pool, "ch-a").await;
    assert_eq!(vm.routing_policy, "ordered", "路由策略缺省 ordered");
    assert_eq!(
        channels::find_by_id(&pool, ch_id)
            .await
            .unwrap()
            .unwrap()
            .credential_policy,
        "rotate",
        "凭证策略缺省 rotate"
    );

    virtual_models::set_routing_policy(&pool, vm.id, "weighted")
        .await
        .unwrap();
    channels::set_credential_policy(&pool, ch_id, "ordered")
        .await
        .unwrap();
    let vm: VirtualModelRow = virtual_models::find_by_id(&pool, vm.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(vm.routing_policy, "weighted");
    assert_eq!(
        channels::find_by_id(&pool, ch_id)
            .await
            .unwrap()
            .unwrap()
            .credential_policy,
        "ordered"
    );

    // 退役词表与跨族取值都必须被 DB CHECK 拒绝(sqlx 的 SQLite 驱动不实现
    // `is_check_violation`,按 SQLite 的稳定报错文本判定)。
    for (table, column, bad, id) in [
        ("virtual_models", "routing_policy", "rotate", vm.id),
        ("virtual_models", "routing_policy", "priority_weight", vm.id),
        ("channels", "credential_policy", "orderedx", ch_id),
        ("channels", "credential_policy", "least_cost", ch_id),
    ] {
        let err = sqlx::query(&format!("UPDATE {table} SET {column} = ? WHERE id = ?"))
            .bind(bad)
            .bind(id)
            .execute(&pool)
            .await
            .expect_err("out-of-vocabulary policy must be rejected");
        assert!(
            err.to_string().contains("CHECK constraint failed"),
            "{table}.{column} = '{bad}': {err}"
        );
    }

    // 退役的注册表不再存在;每张表只剩自己的策略列。
    let registry: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'routing_policies'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(registry, 0);
    let bound: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM pragma_table_info('virtual_models') WHERE name = 'routing_policy_id'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(bound, 0, "注册表外键列必须消失");
}

/// 路由显式顺序:创建即末位;列表按 position 呈现;删除后其后各前移一位;
/// 重排只接受「恰好是该模型现存全部路由」的 id 序。
#[tokio::test]
async fn route_order_is_explicit_and_reorder_is_validated() {
    let (pool, _dir) = setup_db().await;
    let vm = virtual_models::create(&pool, "vm-order", "", 0, 0, 0, "normal", true)
        .await
        .unwrap();
    let ch = seed_channel(&pool, "ch-order").await;
    let mut ids = Vec::new();
    for (i, name) in ["m-a", "m-b", "m-c", "m-d"].iter().enumerate() {
        let pm = seed_physical_model(&pool, ch, name).await;
        let r: RouteRow = virtual_models::create_route(&pool, vm.id, pm, 100, 0, true)
            .await
            .unwrap();
        assert_eq!(r.position, i as i64, "创建即末位");
        ids.push(r.id);
    }
    assert_eq!(
        route_positions(&pool, vm.id).await,
        vec![(ids[0], 0), (ids[1], 1), (ids[2], 2), (ids[3], 3)]
    );

    // 重排:提交完整 id 序(倒序)
    let mut reversed = ids.clone();
    reversed.reverse();
    virtual_models::reorder_routes(&pool, vm.id, &reversed)
        .await
        .unwrap();
    assert_eq!(
        route_positions(&pool, vm.id).await,
        vec![(ids[3], 0), (ids[2], 1), (ids[1], 2), (ids[0], 3)]
    );
    // 列表呈现序 = position 序(即 ordered 策略的尝试顺序)
    let listed: Vec<i64> = virtual_models::list_routes(&pool, vm.id)
        .await
        .unwrap()
        .into_iter()
        .map(|r| r.id)
        .collect();
    assert_eq!(listed, reversed);

    // 非法序:少一个、混入外模型 id、重复 —— 均拒绝且不写库
    for bad in [
        vec![ids[3], ids[2], ids[1]],
        vec![ids[3], ids[2], ids[1], ids[0], 999_999],
        vec![ids[3], ids[3], ids[1], ids[0]],
    ] {
        assert!(matches!(
            virtual_models::reorder_routes(&pool, vm.id, &bad).await,
            Err(virtual_models::ReorderError::InvalidOrder)
        ));
    }
    assert_eq!(
        route_positions(&pool, vm.id).await,
        vec![(ids[3], 0), (ids[2], 1), (ids[1], 2), (ids[0], 3)],
        "被拒绝的重排不写库"
    );

    // 删除中间一条 ⇒ 其后的各前移一位(序键保持连续)
    virtual_models::delete_route(&pool, ids[1]).await.unwrap();
    assert_eq!(
        route_positions(&pool, vm.id).await,
        vec![(ids[3], 0), (ids[2], 1), (ids[0], 2)]
    );

    // 批量删除同样压缩
    virtual_models::batch_apply_routes(&pool, vm.id, &ids[2..3], "delete")
        .await
        .unwrap();
    assert_eq!(
        route_positions(&pool, vm.id).await,
        vec![(ids[3], 0), (ids[0], 1)]
    );
}

/// 凭据调度三事实:创建即末位、缺省 (0, 1)、PATCH 可改且未给字段保留;
/// 调用目标把三事实随行带给规划器(列清单即漂移守卫:漏列即编译失败)。
#[tokio::test]
async fn credential_scheduling_fields_roundtrip() {
    let (pool, _dir) = setup_db().await;
    let ch = seed_channel(&pool, "ch-cred").await;
    let k1: ChannelCredentialRow = channel_credentials::create(&pool, ch, "a", b"c1", "h1")
        .await
        .unwrap();
    let k2: ChannelCredentialRow = channel_credentials::create(&pool, ch, "b", b"c2", "h2")
        .await
        .unwrap();
    assert_eq!((k1.position, k2.position), (0, 1));
    assert_eq!((k1.priority, k1.weight), (0, 1));

    let patched: ChannelCredentialRow = channel_credentials::update(
        &pool,
        ch,
        k2.id,
        None,
        None,
        None,
        None,
        CredentialScheduling {
            priority: Some(10),
            weight: Some(4),
            position: None,
            max_concurrency: None,
            rpm: None,
            tpm: None,
        },
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(
        (patched.priority, patched.weight, patched.position),
        (10, 4, 1)
    );

    let targets = route_targets::invocation_targets_for_channels(&pool, &[ch])
        .await
        .unwrap();
    let creds = &targets.credentials[&ch];
    assert_eq!(creds.len(), 2);
    assert_eq!(
        (creds[1].priority, creds[1].weight, creds[1].position),
        (10, 4, 1)
    );
}
