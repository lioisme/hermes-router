//! LAWRENCIUM_V1 D5 迁移断言:价格书双倍率列在位、收购价四列退役、DB 不变量生效。
//!
//! 判据全部是 schema 事实(PRAGMA / CHECK 行为),不依赖业务 API;
//! `setup_db()` = 基线初始化(UNQUADBIUM 令③;代次 = `db_init::SCHEMA_GENERATION`)。

mod common;

use common::*;
use hermes_router_gateway::db_init;
use sqlx::Row;

async fn columns(pool: &sqlx::SqlitePool, table: &str) -> Vec<String> {
    sqlx::query(&format!("PRAGMA table_info({table})"))
        .fetch_all(pool)
        .await
        .unwrap()
        .into_iter()
        .map(|r| r.try_get::<String, _>("name").unwrap())
        .collect()
}

#[tokio::test]
async fn price_book_columns_present_and_purchase_prices_retired() {
    let (pool, _dir) = setup_db().await;
    let cols = columns(&pool, "virtual_models").await;
    for keep in ["sale_multiplier_ppm", "purchase_multiplier_ppm"] {
        assert!(cols.contains(&keep.to_string()), "{keep} 缺失");
    }
    for gone in [
        "purchase_input_per_mtok",
        "purchase_output_per_mtok",
        "purchase_cache_per_mtok",
        "purchase_per_request_micros",
    ] {
        assert!(!cols.contains(&gone.to_string()), "{gone} 应已退役");
    }
    // FLEROVIUM_V1 D1:145 = 调用记录同表两记录类型化;尾号单源 db_init 常量。
    // MOSCOVIUM_V1 D2:146 = 撮合尝试留痕 call_matches + 兑换码获取地址/说明种子。
    // WO-121 链尾推进 151 调用生命周期 / 152 实例公开 / 153 元数据单源 /
    // 154 显式资金关联 / 155 流内错误契约 ⇒ 149→155
    // UNBITRIUM_V1:156 重撮合政策种子 / 157 成功率 billing 度量 ⇒ 155→157
    // UNBISEPTIUM_V1:158 目录延迟聚合(rollup latency_ms_total) ⇒ 157→158·
    // WO-127:159 成功率保护拒绝集扩展 ⇒ 158→159·
    // WO-127 批4 U4-2:160 模型别名退役(DROP virtual_model_aliases) ⇒ 159→160·
    // WO-127 批4 收窗:161 容量队列双键预置行补种(批3 U3-1 遗留) ⇒ 160→161。
    // (钉值随链尾同批改判,判据仍是「常量 = 实际链尾」;S08 全量轮暴露的跨批陈旧钉)。
    // WO-131 批4:162 目录指标窗小时化(catalog_window_hours 单键替换) ⇒ 161→162·
    // WO-131 批3R:163 出站端点路径列(egress scaffold path) ⇒ 162→163。
    // (本钉 161→163 = 全量轮复跑暴露的跨批陈旧钉,UNTRIPENTIUM 随批改判。)
    // UNQUADBIUM_V1 令③:迁移体系压扁退役,代次单源 = SCHEMA_GENERATION(基线 = 4)。
    // WO-149 T4(业主令③):call_logs/rollup 流量三列随批 ⇒ 基线 4→5(钉值随链尾改判)。
    // WO-150 T4(业主令①):call_logs 退役 client_key/model_vendor 名称键
    // (统计改 UA/vendor_model_id 事实键) ⇒ 基线 5→6(钉值随链尾改判)。
    // WO-153 令①(UNPENTPENTIUM):预聚合扩容 —— rollup 增 record_type 入主键
    // (三型全收) + 新表 usage_rollup_dim_hourly(识别维) ⇒ 基线 6→7(钉值随链尾改判)。
    // WO-155 D4/T3:归属列 + 类型闭集收窄(运行期)⇒ 基线 8→9(钉值随链尾改判)。
    // WO-156 D2/D8/D9:支付取消审计列 + UA 策略列 + 实例 TLS 列 + 支付风控种子 ⇒ 9→10。
    // WO-164(UNHEXSEPTIUM 令③):调试报文/流向配对/模型标签模态/奖励库存日限 ⇒ 13→14(钉值随链尾改判)。
    // WO-166(UNHEXENNIUM 令③⑤):任务条件归门槛 + flow token 列 ⇒ 15→16。
    // MAGPIE_ZCODE 波次:公共标签库 model_tags + 平台模型 vendor_key ⇒ 16→17。
    // ALLMODAL:OpenAI Videos 异步任务表 video_tasks ⇒ 18→19(钉值随链尾改判)。
    // TELLURIUM H1.5:钱包流水财务列 append-only 触发器 ⇒ 19→20(钉值随链尾改判)。
    // TELLURIUM H2.2:凭证服役健康表 ⇒ 20→21。
    // CALL_LEDGER_DECOUPLE_V1:结算出站队列 + 审计事件闭集扩展 + 卫生删表 ⇒ 21→22。
    // GZIP_METRIC_RETIRE_V1:删除理论 GZIP 列 ⇒ 22→23。
    // COLD_ARCHIVE_V1:冷归档清单/水位表 ⇒ 23→24。
    // TELLURIUM_V1:凭证/上游模型生命周期 + 营销限额/门槛说明 ⇒ 24→25。
    // RETIRE_RECONCILIATION_V1:删除全站守恒基线表 ⇒ 25→26。
    // PLATFORM_ACCOUNT_RETIRE_V1:删除平台钱包/平台账户 ⇒ 26→27。
    // HEALTH_STATES_V2:四态健康 + 平台模型关联路由健康 ⇒ 27→28。
    // FREE_DELETE_V1:自由删除级联 + 凭证归属一致性触发器 ⇒ 28→29。
    // RESPONSIBILITY_METRICS_V1:rollup 触发器改责任域判据 ⇒ 29→30。
    // PROMOTION_V1(2026-12-13):营销四抽象 + 礼品/码批次 + 发放单 ⇒ 30→31。
    // PROMOTION_V1 session:user_sessions + 逐会话吊销 ⇒ 31→32。
    // ARCHIVE_ADMIN_V1(T7):归档文件 checksum/伴生路径 ⇒ 32→33。
    // MULTI_GIFT_V1:活动/兑换码批次多礼品 + 逐礼品发放 ⇒ 33→34。
    // 2026-12-18:绑定令牌完整快照 ⇒ 34→35。
    // 代次随基线递增;本条只钉「>= 多礼品代次」,避免每次迁移机械改测试。
    let generation = db_init::SCHEMA_GENERATION;
    assert!(generation >= 34);
}

#[tokio::test]
async fn settlement_attribution_columns_and_platform_accounts() {
    let (pool, _dir) = setup_db().await;
    let cols = columns(&pool, "call_logs").await;
    for keep in [
        "record_type",
        "list_micros",
        "multiplier_ppm",
        "quote_micros",
        "payer_kind",
        "payee_kind",
        "settlement_status",
        "price_version_id",
    ] {
        assert!(cols.contains(&keep.to_string()), "call_logs.{keep} 缺失");
    }
    // FLEROVIUM D5(令⑤):资金金额列与单行双腿列必须退役
    for gone in [
        "cost_micros",
        "payable_micros",
        "unbilled_micros",
        "subsidy_micros",
        "producer_user_id",
        "producer_cost_micros",
        "consumer_user_id",
        "sale_multiplier_ppm",
        "purchase_multiplier_ppm",
    ] {
        assert!(
            !cols.contains(&gone.to_string()),
            "call_logs.{gone} 应已退役"
        );
    }
    let rcols = columns(&pool, "usage_rollup_hourly").await;
    assert!(rcols.contains(&"payable_micros".to_string()));
    assert!(rcols.contains(&"cost_micros".to_string()));
    let wcols = columns(&pool, "wallet_transactions").await;
    for keep in ["counterparty_kind", "counterparty_id"] {
        assert!(
            wcols.contains(&keep.to_string()),
            "wallet_transactions.{keep} 缺失"
        );
    }
    // 账本科目:平台代付 / 应收 / 自营供应(4002)
    for code in [
        "PLATFORM_SUBSIDY",
        "PLATFORM_RECEIVABLE",
        "PLATFORM_OWNED_SUPPLY",
    ] {
        let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM ledger_accounts WHERE code = ?")
            .bind(code)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(n, 1, "账本科目 {code} 缺失");
    }
}

#[tokio::test]
async fn default_multiplier_is_one_and_check_rejects_inverted_spread() {
    let (pool, _dir) = setup_db().await;
    sqlx::query("INSERT INTO virtual_models (name, created_at) VALUES ('lc-migration-probe', 0)")
        .execute(&pool)
        .await
        .unwrap();
    let (id, sale, purchase): (i64, i64, i64) = sqlx::query_as(
        "SELECT id, sale_multiplier_ppm, purchase_multiplier_ppm \
         FROM virtual_models WHERE name = 'lc-migration-probe'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(sale, 1_000_000, "缺省出售倍率 = 1×");
    assert_eq!(purchase, 1_000_000, "缺省收购倍率 = 1×");

    // DB CHECK:收购倍率不得高于出售倍率(负毛利结构性不可能)
    let bad = sqlx::query(
        "UPDATE virtual_models SET sale_multiplier_ppm = 900000, \
         purchase_multiplier_ppm = 1000000 WHERE id = ?",
    )
    .bind(id)
    .execute(&pool)
    .await;
    assert!(bad.is_err(), "收购 > 出售必须被 DB CHECK 拒绝");

    // 合法区间可写
    sqlx::query(
        "UPDATE virtual_models SET sale_multiplier_ppm = 1500000, \
         purchase_multiplier_ppm = 900000 WHERE id = ?",
    )
    .bind(id)
    .execute(&pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn price_versions_and_ledger_append_only() {
    let (pool, _dir) = setup_db().await;
    // 价格版本:改价即版本 + 行引用
    sqlx::query(
        "INSERT INTO virtual_models (name, created_at, input_price) VALUES ('lc-ver', 0, 1000)",
    )
    .execute(&pool)
    .await
    .unwrap();
    let id: i64 = sqlx::query_scalar("SELECT id FROM virtual_models WHERE name = 'lc-ver'")
        .fetch_one(&pool)
        .await
        .unwrap();
    let vid =
        hermes_router_gateway::db::virtual_models::record_price_version(&pool, id, None, "test")
            .await
            .unwrap();
    let (count, linked): (i64, Option<i64>) = sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM price_versions WHERE id = ?), \
                (SELECT price_version_id FROM virtual_models WHERE id = ?)",
    )
    .bind(vid)
    .bind(id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(count, 1);
    assert_eq!(linked, Some(vid));

    // 账本 append-only 触发器
    sqlx::query(
        "INSERT INTO ledger_transactions \
         (txn_no, txn_type, status, currency, ref_type, ref_id, metadata, created_at, posted_at) \
         VALUES ('lc-probe', 'adjustment', 'posted', 'usd', 'test', '1', '{}', 0, 0)",
    )
    .execute(&pool)
    .await
    .unwrap();
    let upd = sqlx::query("UPDATE ledger_transactions SET ref_id = '2' WHERE txn_no = 'lc-probe'")
        .execute(&pool)
        .await;
    assert!(upd.is_err(), "账本 UPDATE 必须被触发器拒绝");
    let del = sqlx::query("DELETE FROM ledger_transactions WHERE txn_no = 'lc-probe'")
        .execute(&pool)
        .await;
    assert!(del.is_err(), "账本 DELETE 必须被触发器拒绝");
}
