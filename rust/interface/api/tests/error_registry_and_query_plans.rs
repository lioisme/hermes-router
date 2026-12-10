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

/// 夹具注资:钱包与复式账本同生命周期(见 wallet_integrity::fund 同款口径)。
/// UNTRITRIUM_V1 D1:平台先收注资再出账给用户,夹具不破坏全站守恒。
async fn fund(pool: &SqlitePool, user_id: &str, micros: i64) {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
    hermes_router_gateway::db::platform_wallet::mirror_tx(
        &mut tx,
        hermes_router_gateway::db::platform_wallet::PlatformEntryKind::Inject,
        micros,
        "external",
        None,
        "inject",
        None,
        "fixture capital",
        TimeStamp::now(),
    )
    .await
    .unwrap();
    let row = wallet::adjust_with_ledger_tx(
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
    hermes_router_gateway::db::platform_wallet::mirror_tx(
        &mut tx,
        hermes_router_gateway::db::platform_wallet::PlatformEntryKind::Transfer,
        -micros,
        "user",
        Some(user_id),
        "wallet_adjust",
        Some(&row.id.to_string()),
        "fixture pairing",
        TimeStamp::now(),
    )
    .await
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
async fn error_registry_seed_rebuild_is_idempotent_and_converges() {
    let (pool, _dir) = setup_db().await;
    // 全量重建(迁移链已应用 230 行;重建 = 同值幂等;CALIFORNIUM D2 223→225,
    // FERMIUM_V1 225→227;MENDELEVIUM_V1 四新码 227→231;NOBELIUM_V1 D3
    // +physical_model_metadata_readonly / -invalid_price_reference /
    // -invalid_instance_model_context_window ⇒ 231→230;
    // BOHRIUM_V1 D5/D7 +proxy_not_supported / +proxy_url_invalid /
    // +upstream_oauth_exchange_failed ⇒ 233→236;ROENTGENIUM_V1 TG07
    // +free_multiplier_must_be_zero ⇒ 236→237;COPERNICIUM_V1 S02 G1-T2
    // +driver_website_invalid ⇒ 237→238;MOSCOVIUM_V1 D7/D11
    // +invalid_redeem_code_url / +invalid_redeem_code_note ⇒ 238→240(WO-115 种子守卫随批);
    // WO-119:公告/群组/实例 ID 六码 − 退役一码(instance_has_dependents)⇒ 240→245
    // COPERNICIUM S05:两枚供给容量码 ⇒ 245→247，启动守卫等值。
    // WO-120 令④⑦:+invalid_key_batch / -builtin_protected /
    // -model_vendor_rule_builtin ⇒ 247→246。
    let n1 = hermes_router_gateway::db_init::rebuild_error_registry(&pool)
        .await
        .unwrap();
    // UNBITRIUM_V1 D8-3(WO-124):+no_available_upstream 等三码 ⇒ 252→255
    // (error_registry_parity 已对账;本复核常量随批补钉,原 252 断言漏改)。
    // WO-127 批4 U4-2(令⑥):-alias_collision / -model_alias_unresolved ⇒ 255→253。
    // WO-127 批5 U5-1(令⑦):-invalid_price_source(统一同步器入口替代价格源专码)⇒ 253→252。
    // UNTRITRIUM_V1 D1(WO-131 令①⑤):+platform_insufficient_backing(平台备付守恒拒绝码)⇒ 252→253。
    // UNTRIPENTIUM_V1(133次令⑤):+invalid_catalog_window(目录指标窗入参越界码)⇒ 253→254。
    // UNTRIHEXIUM_V1(134次令⑬):+upstream_quota_exhausted(上游配额耗尽单列码)⇒ 254→255。
    // UNTRIHEXIUM_V1(134次令②):+topup_enable_requires_provider/+topup_provider_missing ⇒ 255→257。
    // UNTRISEPTIUM_V1(135次令⑩):+backup_failed(本地 DB 备份运维失败 500 码)⇒ 257→258。
    // UNQUADNILIUM_V1(138次令②):+claim_unsupported(领取额度能力未声明 409 码)⇒ 258→259。
    // UNQUADUNIUM_V1(139次令④):+4 邮箱识别规则码(400×3 + 409)⇒ 259→263。
    // UNQUADBIUM_V1(140次令④):+metrics_forbidden(指标面 403 稳定码)⇒ 263→264。
    // UNPENTPENTIUM_V1(153次令②):−payment_disabled(收款总闸退役)⇒ 264→263。
    // UNPENTOCTIUM_V1(156次令①③):+5 支付风控码 +3 传输/UA 码 ⇒ 263→271。
    // UNHEXTRIUM_V1 W6(令⑤):+payment_invalid_asset / +payment_invalid_currency /
    // +user_wallet_not_empty ⇒ 271→274。
    // WO-162(UNHEXPENTIUM 令①③⑤):+12 奖励/令牌码 +3 页脚码 ⇒ 274→289；WO-164:+2 库存/日限码 +1 法务码 ⇒ 292；
    // WO-165(UNHEXOCTIUM 令⑤⑦⑨):+7 任务/投放窗口与门槛码 ⇒ 299。
    // WO-166(UNHEXENNIUM 令③):+2 奖励项/门槛占用守卫码 ⇒ 301。
    // MAGPIE_ZCODE:移除已退役的 invalid_price_sync_proxy ⇒ 300。
    // ALLMODAL: +4 OpenAI Videos 稳定码 ⇒ 289→293。
    // RHENIUM_V1:+upstream_stream_too_large ⇒ 293→294(种子尾守卫同值)。
    // MAGNESIUM_V1 D5:+invalid_analytics_days(用户分析窗口闭集外)⇒ 294→295。
    // TELLURIUM_V1:凭证/上游模型生命周期两枚稳定码 ⇒ 295→297。
    assert_eq!(n1, 297);
    // 手工造死行(历史 census 迁移的同类场景)⇒ 重建即收敛(派生物语义)
    sqlx::query(
        "INSERT INTO error_registry (code, http_status, allowed_sources, message_template, \
         passthrough_upstream, is_protection, is_active, derivation, sites, created_at) \
         VALUES ('curium_ghost_code', 404, 'platform', '', 0, 0, 1, 'platform', 0, '2026-10-27T00:00:00Z')",
    )
    .execute(&pool)
    .await
    .unwrap();
    let n2 = hermes_router_gateway::db_init::rebuild_error_registry(&pool)
        .await
        .unwrap();
    assert_eq!(n2, 297, "死行随重建清算");
    let ghost: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM error_registry WHERE code = 'curium_ghost_code'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(ghost, 0);
    // UNBISEPTIUM D8-2(WO-126 令⑧):管理员覆盖(模板/源/启停)随重建**保真**
    // —— 旧形态 DELETE+INSERT 每次启动抹除覆盖面(业主文案治理失效根因)。
    sqlx::query(
        "UPDATE error_registry SET message_template = '无可用路由(业主覆盖)', \
         allowed_sources = 'client,platform', is_active = 0 WHERE code = 'no_available_upstream'",
    )
    .execute(&pool)
    .await
    .unwrap();
    hermes_router_gateway::db_init::rebuild_error_registry(&pool)
        .await
        .unwrap();
    let (tpl, srcs, active): (String, String, i64) = sqlx::query_as(
        "SELECT message_template, allowed_sources, is_active FROM error_registry WHERE code = 'no_available_upstream'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(tpl, "无可用路由(业主覆盖)", "模板覆盖被启动重建抹除");
    assert_eq!(srcs, "client,platform", "源覆盖被启动重建抹除");
    assert_eq!(active, 0, "启停覆盖被启动重建抹除");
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
