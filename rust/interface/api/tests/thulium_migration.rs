//! THULIUM_V1 D5 迁移 075 契约测试 —— **FERRUM_V1 D3 改判**(ADR-FR-03):
//!
//! 075 的「按厂商收窄改写 zen 接入点」以 `vendors` 名表与 `channels.vendor_id`
//! 为谓词;两者已随单驱动收敛**归档-DROP**(102) ⇒ 该迁移在现 schema 上
//! **不可重放**(直接重放会 no such table: vendors)。本件由「逐行改写契约」
//! 改判为「域退役 + 归档证据 + 在役矩形」四判据:
//!   ① 链尾单调(≥ 075;同 LUTETIUM_V2 D2 口径,写死数字会漂);
//!   ② 厂商域物理不存在,归档表同退役(UNQUADPENTIUM 令⑪:归档证据移交
//!      `backups/hermes-router/` 归档包与 git 历史,不在活库留壳);
//!   ③ `channels` 无 `vendor_id`/`vendor_config`,协议集为一等列 `protocols`;
//!   ④ 在役等价物:协议集列原样存取(旧 `vendor_config.protocols` 的承接面)。
//!
//! (UNQUADBIUM 令③:迁移体系退役,本件改判为基线 schema 事实断言。)

mod common;

use common::*;
use sqlx::Row;

#[tokio::test]
async fn migration_075_rewrites_legacy_zen_endpoints() {
    let (pool, _dir) = setup_db().await;

    // ② 厂商域退役 + 归档壳同清(令⑪:归档证据 = 归档包/git 史,活库零留壳)
    let stale: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' \
         AND name IN ('vendors', 'vendors_archive')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        stale, 0,
        "vendors 名表与归档壳均须物理退役(102 DROP + 令⑪ 清壳)"
    );

    // ③ 连接 schema 终态
    let cols: Vec<String> = sqlx::query("PRAGMA table_info(channels)")
        .fetch_all(&pool)
        .await
        .unwrap()
        .iter()
        .map(|r| r.get::<String, _>("name"))
        .collect();
    assert!(
        !cols.iter().any(|c| c == "vendor_id"),
        "channels.vendor_id 须退役:{cols:?}"
    );
    assert!(
        !cols.iter().any(|c| c == "vendor_config"),
        "channels.vendor_config 须退役:{cols:?}"
    );
    assert!(
        cols.iter().any(|c| c == "protocols"),
        "channels.protocols 一等列须在册:{cols:?}"
    );

    // ④ 在役等价物:协议集列原样存取(075 旧改写面的承接;旧 zen 数据面已随域归档)
    sqlx::query(
        "INSERT INTO channels (slug, user_agent, is_active, protocols) \
         VALUES ('legacy-mirror', 'opencode/1.18.31', 1, '[\"openai-completions\"]')",
    )
    .execute(&pool)
    .await
    .unwrap();
    let protocols: String =
        sqlx::query_scalar("SELECT protocols FROM channels WHERE slug = 'legacy-mirror'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        protocols, "[\"openai-completions\"]",
        "协议集一等列须原样往返(收窄语义的在役承接面)"
    );
}
