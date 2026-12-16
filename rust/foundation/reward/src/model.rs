//! 营销域通用原语（WO-162 令①；UNHEXHEXIUM_V1 W1 令⑦改判）。
//!
//! **本域只认通用服务权益**:任务（不透明 `kind + params`）/ 奖励项 / 领取 /
//! 额度卡。六类任务的**语义契约**（类型闭集、参数校验、证据判定）住宿主
//! `api::reward_kinds` —— 营销是通用基础设施，不得认知客户端/凭证/调用用量
//! 等 AI 业务概念。
//!
//! **任务与奖励解耦**:`RewardTaskRow` 只描述达成条件,`RewardItemRow` 只描述
//! 发放物(当前唯一形态 = 额度卡),二者经 `reward_task_grants` 多对多关联。
//!
//! **额度卡 = 非资金服务权益**:不入钱包、不入兑换码备付;发放零流水,
//! 消费时由调用结算按实际 token 走平台代付(见 commerce `platform_covered_micros`)。
//!
//! 本 crate 只碰 `reward_* / quota_card*` 自有表:模型名/任务证据由宿主(API 层)提供,
//! 零跨域 JOIN(架构边界见 `docs/CORE_BOUNDARY.md`)。

/// 领域错误(API 层映射 HTTP;SQL 错误透传)。
#[derive(Debug, thiserror::Error)]
pub enum RewardError {
    #[error("invalid params: {0}")]
    InvalidParams(String),
    #[error("code already exists")]
    CodeConflict,
    #[error("already claimed")]
    AlreadyClaimed,
    #[error("daily claim limit reached")]
    DailyLimitReached,
    #[error("total claim limit reached")]
    TotalLimitReached,
    #[error("per-user claim limit reached")]
    PerUserLimitReached,
    #[error("gift code exhausted")]
    CodeUsed,
    #[error("gift code is inactive")]
    CodeInactive,
    #[error("gift code has expired")]
    CodeExpired,
    #[error("gift kind is not implemented")]
    GiftUnsupported,
    #[error("not found")]
    NotFound,
    #[error(transparent)]
    Sql(#[from] sqlx::Error),
}

/// 额度卡派生状态(零状态列/零周期扫描;读取时由事实派生)。
pub fn card_status(
    tokens_used: i64,
    tokens_total: i64,
    expires_at: Option<i64>,
    revoked_at: Option<i64>,
    now: i64,
) -> &'static str {
    if revoked_at.is_some() {
        "revoked"
    } else if tokens_used >= tokens_total {
        "exhausted"
    } else if expires_at.is_some_and(|e| e <= now) {
        "expired"
    } else {
        "active"
    }
}

/// 额度卡状态闭集(前端联合类型 + 五语词典同集;`enum_closure` 不登记本对 —— 非 DB CHECK)。
pub const CARD_STATUSES: [&str; 4] = ["active", "exhausted", "expired", "revoked"];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card_status_derivation() {
        assert_eq!(card_status(0, 10, None, None, 100), "active");
        assert_eq!(card_status(10, 10, None, None, 100), "exhausted");
        assert_eq!(card_status(0, 10, Some(100), None, 100), "expired");
        assert_eq!(card_status(0, 10, Some(999), Some(1), 100), "revoked");
        assert_eq!(CARD_STATUSES.len(), 4);
    }
}
