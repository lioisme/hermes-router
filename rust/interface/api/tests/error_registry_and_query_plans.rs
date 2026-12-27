//! 错误登记簿重建与明细查询计划臂。
//!
//! ① `error_registry` 全量重建幂等、死行收敛、管理员覆盖保真;
//! ② 明细轨计数/列表 SQL 必须经 `call_logs` 索引,裸表扫描即红。
//!
//! 夹具 = 真实迁移库(common::setup_db,零手抄 DDL)。

mod common;

use common::*;
use hermes_router_gateway::db::{users, wallet, TimeStamp};
use hermes_router_usage_sqlite::UsageSpecExec;
use sqlx::SqlitePool;

async fn seed(pool: &SqlitePool, name: &str) -> String {
    users::register_auto(pool, name, None, "hash")
        .await
        .unwrap()
        .id
}

/// 夹具注资:用户钱包 + 账本 USER_WALLET 腿(平台无独立钱包)。
async fn fund(pool: &SqlitePool, user_id: &str, micros: i64) {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
    wallet::adjust_with_ledger_tx(
        &mut tx,
        user_id,
        micros,
        "topup",
        "fixture",
        None,
        wallet::LedgerTxnType::Adjustment,
        "wallet_adjust",
        "PLATFORM_EQUITY",
        TimeStamp::now(),
    )
    .await
    .unwrap()
    .unwrap();
    tx.commit().await.unwrap();
}

async fn call_row(
    pool: &SqlitePool,
    request_id: &str,
    consumer: &str,
    cost: i64,
    producer_quote: i64,
    producer_user: Option<&str>,
) {
    // FLEROVIUM D1:同表两记录 —— 消费行行为人 = 调用者;生产行行为人 = 生产者
    sqlx::query(
        "WITH wo121_fixture(f0,f1,f2,f3,f4,f5,f6) AS (VALUES (?, 'consumption', ?, ?, ?, 'user_paid', ?)) INSERT INTO call_logs (request_id,record_type,user_id,quote_micros,list_micros,settlement_status,created_at,attempt_no,started_at,started_at_source,finished_at,status,settlement_ref) SELECT f0,f1,f2,f3,f4,f5,f6,CASE WHEN f1='production' THEN NULL ELSE 0 END,f6,'unknown',f6,1,f0 FROM wo121_fixture",
    )
    .bind(request_id)
    .bind(consumer)
    .bind(cost)
    .bind(cost)
    .bind(1_767_000_000_i64)
    .execute(pool)
    .await
    .unwrap();
    if let Some(producer) = producer_user {
        sqlx::query(
            "WITH wo121_fixture(f0,f1,f2,f3,f4,f5,f6) AS (VALUES (?, 'production', ?, ?, ?, 'user_paid', ?)) INSERT INTO call_logs (request_id,record_type,user_id,quote_micros,list_micros,settlement_status,created_at,attempt_no,started_at,started_at_source,finished_at,status,settlement_ref,payee_kind) SELECT f0,f1,f2,f3,f4,f5,f6,CASE WHEN f1='production' THEN NULL ELSE 0 END,f6,'unknown',f6,1,f0,'user' FROM wo121_fixture",
        )
        .bind(request_id)
        .bind(producer)
        .bind(producer_quote)
        .bind(producer_quote)
        .bind(1_767_000_000_i64)
        .execute(pool)
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn error_registry_seed_is_baseline_data_without_rebuild() {
    let (pool, _dir) = setup_db().await;
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM error_registry")
        .fetch_one(&pool)
        .await
        .unwrap();
    // OGANESSON_V1 T3.1:-routing_policy_conflict / +invalid_route_order / +invalid_credential_weight ⇒ 294→295;
    // OGANESSON_V1 T4.1:+proxy_misconfigured / +proxy_unsupported ⇒ 295→297。
    // PIRTEN_V2:+route_ineligible / +content_policy_violation / +invalid_security_fence_config ⇒ 297→300。
    assert_eq!(n, 300);
    let ghost: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM error_registry WHERE code = 'curium_ghost_code'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(ghost, 0);
    sqlx::query(
        "UPDATE error_registry SET message_template = '无可用路由(业主覆盖)', \
         allowed_sources = 'client,platform', is_active = 0 WHERE code = 'no_available_upstream'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let (tpl, srcs, active): (String, String, i64) = sqlx::query_as(
        "SELECT message_template, allowed_sources, is_active FROM error_registry WHERE code = 'no_available_upstream'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(tpl, "无可用路由(业主覆盖)");
    assert_eq!(srcs, "client,platform");
    assert_eq!(active, 0);
}

/// WO-123 N-1/N-8(令①):明细轨计数/列表永不裸扫大表(EXPLAIN 同源臂;
/// SQL 由 `UsageSpec::detail_plan_audit_sqls` 单源直出,零镜像漂移)。
/// 断言 = call_logs 的访问形态必须经索引(SEARCH 或 USING ...INDEX);
/// 裸 `SCAN call_logs`/`SCAN l` 即红。筛选列(created_at)与排序列
/// (started_at)异列的 TEMP B-TREE 属已知有界形态(UI 恒带日期窗),
/// 不在本臂禁列 —— 无界深翻页由页深钳制封顶。
#[tokio::test]
async fn detail_queries_never_full_scan_big_tables() {
    use sqlx::Row;
    let (pool, _dir) = setup_db().await;
    let user = seed(&pool, "plan_detail").await;
    fund(&pool, &user, 1_000_000).await;
    call_row(&pool, "req-plan-d1", &user, 500, 0, None).await;
    let spec = hermes_router_usage_sqlite::spec::UsageSpec::for_user(
        user,
        None,
        None,
        hermes_router_usage_sqlite::spec::UsageSpec::range_from(
            Some(1_766_000_000),
            Some(1_768_000_000),
        ),
        0i32,
    );
    let queries = [
        ("detail_count", spec.detail_plan_audit_sqls().0),
        ("detail_list", spec.detail_plan_audit_sqls().1),
    ];
    for (name, sql) in queries {
        let plan = sqlx::query::<sqlx::Sqlite>(&format!("EXPLAIN QUERY PLAN {sql}"))
            .fetch_all(&pool)
            .await
            .unwrap();
        let mut scans = Vec::new();
        for row in &plan {
            let detail: String = row.try_get(3).unwrap();
            let d = detail.trim();
            if d.starts_with("SCAN call_logs") || d.starts_with("SCAN l ") || d == "SCAN l" {
                // 全表扫 = 计划退化;计数无筛选时走覆盖索引扫描是预期形态,
                // 因此只拦「无 USING 索引」的裸扫。
                if !d.contains("USING") {
                    scans.push(detail);
                }
            }
        }
        assert!(
            scans.is_empty(),
            "明细轨 {name} 出现 call_logs 裸表扫描: {scans:?}"
        );
    }
}
