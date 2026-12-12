//! Request lifecycle vocabulary; durable facts live only in call_logs.

/// 进行时状态闭集(六值;前端五语词面同集)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InflightState {
    /// 排队中 = 平台模型所有通道均繁忙、正在容量队列等待(业主令③)。
    /// 仅在真实等待时置位；受理瞬间不再是排队。
    Queued,
    /// 匹配中 = 虚拟模型解析/路由序/凭据序选择。
    Matching,
    /// 请求中 = 当次上游尝试出站在途。
    Requesting,
    /// 重试中 = 上次尝试失败,换下一候选(令③重匹配)。
    Retrying,
    /// 响应中 = 流式响应已建立(仅流式可观测;非流式不虚设)。
    Responding,
    /// 结算中 = 上游成功,资金/落账收尾。
    Settling,
}

impl InflightState {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Matching => "matching",
            Self::Requesting => "requesting",
            Self::Retrying => "retrying",
            Self::Responding => "responding",
            Self::Settling => "settling",
        }
    }

    /// 对外四态（业主令③）：过程态 matching/retrying/settling 归入 `requesting`。
    /// 终态 `completed` 由 `status != NULL` 派生，不在本枚举内。
    pub const fn public_state(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Matching | Self::Requesting | Self::Retrying | Self::Settling => "requesting",
            Self::Responding => "responding",
        }
    }

    /// 公开状态派生：终态优先，其次进行时四态；未知/空 = `requesting`。
    pub fn public_state_of(phase: Option<&str>, completed: bool) -> &'static str {
        if completed {
            return "completed";
        }
        phase
            .and_then(Self::parse)
            .map_or("requesting", Self::public_state)
    }

    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "queued" => Self::Queued,
            "matching" => Self::Matching,
            "requesting" => Self::Requesting,
            "retrying" => Self::Retrying,
            "responding" => Self::Responding,
            "settling" => Self::Settling,
            _ => return None,
        })
    }
}

/// 撮合尝试结果闭集(令①:撮合 = 消费意图 ↔ 生产腿;失败尝试留痕零资金)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchOutcome {
    /// 该尝试成功承接(= 最终生产行的腿)。
    Matched,
    /// 该尝试失败(换候选重匹配;无资金后果)。
    Failed,
}

impl MatchOutcome {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Matched => "matched",
            Self::Failed => "failed",
        }
    }
}

/// 一次上游尝试的撮合轨迹(D2 持久化到 `call_matches`;此处为内存中转)。
#[derive(Debug, Clone)]
pub struct MatchAttempt {
    pub attempt_no: u32,
    pub physical_model_id: Option<i64>,
    pub channel_id: Option<i64>,
    pub endpoint_id: Option<i64>,
    pub credential_id: Option<i64>,
    /// 凭证所有者(生产者;None = 平台自营)。
    pub producer_user_id: Option<String>,
    /// 上游 HTTP 码(传输/解析失败 = None,不伪造)。
    pub upstream_status: Option<i64>,
    pub outcome: MatchOutcome,
    pub failure_class: Option<String>,
    /// 上游错误原文截断(D2 持久化时再定截断档;内存域留全量归因串)。
    pub error_detail: Option<String>,
    /// 尝试起点(epoch 秒;时间单源 `now_epoch`)。
    pub started_at: i64,
    pub elapsed_ms: i64,
}

/// 受理入参(`begin`;一次收口,禁逐字段散参)。
#[derive(Debug, Clone)]
pub struct InflightBegin {
    pub request_id: String,
    pub user_id: String,
    pub api_key_id: Option<i64>,
    pub started_at: i64,
    pub client_ip: String,
    pub user_agent: String,
    pub stream: bool,
    pub request_path: String,
    pub reasoning_effort: Option<String>,
}

/// 当次尝试身份(`begin_attempt`;调用点从 attempt 取值组装)。
#[derive(Debug, Clone)]
pub struct AttemptRef {
    pub physical_model_id: i64,
    pub channel_id: i64,
    pub endpoint_id: Option<i64>,
    pub credential_id: Option<i64>,
    pub producer_user_id: Option<String>,
    /// 出站端点路径真值(UNTRITRIUM 批3R/Q7:接入点 base_url 含腿前缀的 path 段
    /// 加 RC 脚手架单源;尝试开站随 endpoint_id 同批落库)。None = 未出站或 base
    /// 解析失败 —— 没发就是没出站端点,禁伪造。
    pub upstream_path: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn closed_state_set_roundtrip() {
        for s in [
            InflightState::Queued,
            InflightState::Matching,
            InflightState::Requesting,
            InflightState::Retrying,
            InflightState::Responding,
            InflightState::Settling,
        ] {
            assert_eq!(InflightState::parse(s.as_str()), Some(s));
        }
        assert_eq!(InflightState::parse("pending"), None);
    }
}
