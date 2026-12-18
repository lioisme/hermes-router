//! 错误归因规则(ADR-P3)的平台层读面。
//!
//! 行类型与「活跃规则」查询放在 platform 层,是为了让 `GatewaySnapshot`
//! (热路径设置快照)能携带规则集 —— 推理请求不再每请求全表回源。
//! 管理面 CRUD 仍在 API 层;写入后显式 reload 快照。

use sqlx::{FromRow, SqlitePool};

#[derive(Debug, Clone, FromRow, serde::Serialize)]
pub struct ErrorRuleRow {
    pub id: i64,
    pub name: String,
    pub priority: i64,
    pub match_status: Option<i64>,
    pub match_code: Option<String>,
    pub match_keyword: Option<String>,
    pub failure_class: String,
    /// 命中即把上游原码归一为该稳定码(None/空 = 不改写)。
    pub stable_code: Option<String>,
    /// 命中即覆盖客户端语义位文案(None/空 = 用平台渲染轨)。
    pub message_override: Option<String>,
    /// 0 = 该错误对客户端只出通用文案且丢弃上游原文(None/1 = 现行为)。
    pub client_visible: Option<i64>,
    pub is_active: i64,
    pub hit_count: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

/// 匹配期活跃规则行(priority,id 序)。
pub async fn active_error_rules(pool: &SqlitePool) -> Result<Vec<ErrorRuleRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, name, priority, match_status, match_code, match_keyword, \
         failure_class, stable_code, message_override, client_visible, \
         is_active, hit_count, created_at, updated_at \
         FROM error_rules WHERE is_active = 1 ORDER BY priority, id",
    )
    .fetch_all(pool)
    .await
}
