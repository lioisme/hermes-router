//! models.dev 真实数据源验证(默认 ignored;仅测试环境显式开启):
//!
//! ```bash
//! MODELS_DEV_LIVE=1 cargo test -p hermes-router-gateway --test modelsdev_live -- --ignored
//! ```
//!
//! 判据:目录同步落 `gpt-4o` 事实 → 元数据同步按 `vendor_model_id` 锚精确匹配 →
//! 平台模型上下文/最大输出/输入输出模态/厂商与 models.dev 一致。
mod common;

use common::*;
use serde_json::Value;

#[allow(clippy::type_complexity)]
#[tokio::test]
#[ignore = "live network: set MODELS_DEV_LIVE=1 and run with --ignored"]
async fn models_dev_metadata_reaches_platform_model() {
    if std::env::var_os("MODELS_DEV_LIVE").is_none() {
        eprintln!("SKIP models.dev live: MODELS_DEV_LIVE 未设置");
        return;
    }
    let (pool, _dir) = setup_db().await;
    let now = hermes_core_primitives::time::now_epoch();

    let channel_id: i64 = sqlx::query_scalar(
        "INSERT INTO channels (slug, is_active, protocols) VALUES ('live-modelsdev', 1, '[]') \
         RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let physical_id: i64 = sqlx::query_scalar(
        "INSERT INTO physical_models (channel_id, vendor_model_id, model_uid, is_active) \
         VALUES (?, 'gpt-4o', 'mdl_live_modelsdev', 1) RETURNING id",
    )
    .bind(channel_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let vm_id: i64 = sqlx::query_scalar(
        "INSERT INTO virtual_models (name, created_at) VALUES ('live-gpt-4o', ?) RETURNING id",
    )
    .bind(now)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO virtual_model_routes (virtual_model_id, physical_model_id, is_active) \
         VALUES (?, ?, 1)",
    )
    .bind(vm_id)
    .bind(physical_id)
    .execute(&pool)
    .await
    .unwrap();

    let http = reqwest::Client::new();
    hermes_router_gateway::catalog::sync::sync_models_dev(&pool, &http, true)
        .await
        .expect("models.dev 目录同步必须成功(测试环境网络可达)");
    let report = hermes_router_gateway::catalog::metadata_sync::run(&pool)
        .await
        .expect("元数据同步必须成功");
    assert!(report["applied"].as_i64().unwrap_or(0) >= 1, "{report}");

    let row: (
        Option<i64>,
        Option<i64>,
        Option<String>,
        Option<String>,
        Option<String>,
    ) = sqlx::query_as(
        "SELECT context_window, max_output_tokens, input_modalities, output_modalities, \
             vendor_key FROM virtual_models WHERE id = ?",
    )
    .bind(vm_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(row.0.unwrap_or(0) > 0, "context_window 必须来自 models.dev");
    assert!(
        row.1.unwrap_or(0) > 0,
        "max_output_tokens 必须来自 models.dev"
    );
    let input: Value = serde_json::from_str(row.2.as_deref().unwrap_or("[]")).unwrap();
    let output: Value = serde_json::from_str(row.3.as_deref().unwrap_or("[]")).unwrap();
    let text = Value::String("text".into());
    assert!(input.as_array().unwrap().contains(&text), "{input}");
    assert!(output.as_array().unwrap().contains(&text), "{output}");
    assert_eq!(row.4.as_deref(), Some("openai"));
}
