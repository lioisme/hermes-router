//! SQL 中间形态行(`FromRow` 查询投影;P4-④ 随执行面迁入;口径结果类型仍单源 usage)。

use crate::spec::{GroupSummary, ModelSummary};
use hermes_core_primitives::money::micros_to_usd;
use sqlx::FromRow;

#[derive(FromRow)]
pub struct TotalsRow {
    pub calls: i64,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub total_tokens: i64,
    pub cached_tokens: i64,
    pub success_count: i64,
    /// rollup 度量列(兼任 client_failure_count 的契约源,D2)。
    /// UNTRITRIUM 批4(业主令⑪):protection/billing 两枚扣除量改设字段**随率并列出参**
    /// —— 读的是 `AGG_METRICS` 单源自产列(FromRow 直映射,非 Rust 侧再算,
    /// CD-10c「第二把尺」禁令不破:可见性 ≠ 重算)。
    pub client_error_calls: i64,
    pub protection_rejected_calls: i64,
    pub billing_error_calls: i64,
    /// CADMIUM_V1 R7:比率两枚一律由 SQL 单源给出(`AGG_METRICS`),不在 Rust 侧再算一遍
    pub error_count: i64,
    /// 分母 0 = null(UNTRITRIUM 批4;ZENITH D3 退役)
    pub success_rate: Option<f64>,
    pub active_days: i64,
    pub cost_micros: i64,
    /// WO-149 T4(业主令③):真实流量字节
    pub upstream_bytes: i64,
    pub downstream_bytes: i64,
}

/// `grouped` 查询原始行(SQL 出整数 cost_micros,序列化边界除回)。
#[derive(Debug, Clone, FromRow)]
pub struct GroupRaw {
    pub id: Option<i64>,
    pub name: Option<String>,
    pub calls: i64,
    /// INDIUM_V1 D10(V219):占比由 SQL 窗口式单源直出(分母 = LIMIT 前全部分组)
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub total_tokens: i64,
    pub cached_tokens: i64,
    pub success_count: i64,
    pub error_count: i64,
    /// 分母 0 = null(UNTRITRIUM 批4)
    pub success_rate: Option<f64>,
    pub cost_micros: i64,
    pub share: f64,
}

impl GroupRaw {
    pub fn finish(self) -> GroupSummary {
        GroupSummary {
            id: self.id,
            name: self.name,
            calls: self.calls,
            share: self.share,
            prompt_tokens: self.prompt_tokens,
            completion_tokens: self.completion_tokens,
            total_tokens: self.total_tokens,
            cached_tokens: self.cached_tokens,
            success_count: self.success_count,
            error_count: self.error_count,
            success_rate: self.success_rate,
            cost: micros_to_usd(self.cost_micros),
        }
    }
}

/// `series` 查询原始行(桶索引 + 整数成本)。
#[derive(Debug, Clone, FromRow)]
pub struct PointRaw {
    pub bucket_idx: i64,
    pub calls: i64,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub total_tokens: i64,
    pub cached_tokens: i64,
    pub success_count: i64,
    /// rollup 度量列(见 `TotalsRow` 同注;UNTRITRIUM 批4 起两枚扣除量随率并列出参)
    pub client_error_calls: i64,
    pub protection_rejected_calls: i64,
    pub billing_error_calls: i64,
    pub error_count: i64,
    /// 分母 0 = null(UNTRITRIUM 批4)
    pub success_rate: Option<f64>,
    pub cost_micros: i64,
}

/// `by_model` 查询原始行。
#[derive(Debug, Clone, FromRow)]
pub struct ModelRaw {
    pub virtual_model_id: i64,
    pub model: String,
    pub calls: i64,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub total_tokens: i64,
    pub success_count: i64,
    pub error_count: i64,
    /// 分母 0 = null(UNTRITRIUM 批4)
    pub success_rate: Option<f64>,
    pub cost_micros: i64,
}

impl ModelRaw {
    pub fn finish(self) -> ModelSummary {
        ModelSummary {
            virtual_model_id: self.virtual_model_id,
            model: self.model,
            calls: self.calls,
            prompt_tokens: self.prompt_tokens,
            completion_tokens: self.completion_tokens,
            total_tokens: self.total_tokens,
            success_count: self.success_count,
            error_count: self.error_count,
            success_rate: self.success_rate,
            cost: micros_to_usd(self.cost_micros),
        }
    }
}
