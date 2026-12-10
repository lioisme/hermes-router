//! 归因存活探活适配器(BOHRIUM_V1 D9 步骤③):[`AttributionExistence`] 端口的
//! 组合根实现。探测 SQL 认业务表(`users`/`api_keys`/…)= 组合根事实 ——
//! usage 核心零业务表名(ND-03 扩族判据),六归因列与 `CallLog` 同序。

use async_trait::async_trait;

use hermes_router_usage_sqlite::call_logs::CallLog;
use hermes_router_usage_sqlite::{AttributionExistence, AttributionMask};

/// 组合根探活适配器:六枚 EXISTS 单次往返(与端口契约同事务快照语义)。
pub struct SqliteAttributionExistence;

#[async_trait]
impl AttributionExistence for SqliteAttributionExistence {
    async fn dangling(
        &self,
        tx: &mut sqlx::SqliteConnection,
        log: &CallLog,
    ) -> Result<AttributionMask, sqlx::Error> {
        let row: (i64, i64, i64, i64, i64, i64) = sqlx::query_as(
            "SELECT EXISTS(SELECT 1 FROM users WHERE id = ?1), \
                    EXISTS(SELECT 1 FROM api_keys WHERE id = ?2), \
                    EXISTS(SELECT 1 FROM virtual_models WHERE id = ?3), \
                    EXISTS(SELECT 1 FROM physical_models WHERE id = ?4), \
                    EXISTS(SELECT 1 FROM channels WHERE id = ?5), \
                    EXISTS(SELECT 1 FROM channel_credentials WHERE id = ?6)",
        )
        .bind(&log.user_id)
        .bind(log.api_key_id)
        .bind(log.virtual_model_id)
        .bind(log.physical_model_id)
        .bind(log.channel_id)
        .bind(log.credential_id)
        .fetch_one(&mut *tx)
        .await?;
        Ok(AttributionMask {
            user: row.0 == 0,
            api_key: row.1 == 0,
            virtual_model: row.2 == 0,
            physical_model: row.3 == 0,
            channel: row.4 == 0,
            credential: row.5 == 0,
        })
    }
}
