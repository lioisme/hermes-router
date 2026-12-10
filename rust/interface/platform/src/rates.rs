//! 平台面 RPM 429 构造单点(GADOLINIUM_V1 D4;自 gateway::rates 迁入)。
//!
//! 窗口判定单源 = `hermes_core_primitives::RateGovernor::rpm_window_wait_ref`(P4-⑥ 收口:
//! 原 60s 单窗判定副本删除,平台面与业务面同吃 shared 判定关节;BH-I3/RT-D6 副本清退),
//! 文案由调用方经热路径快照渲染 —— 平台侧零路由核心(`hermes-core-routing`)感知。

use hermes_core_primitives::ratelimit::RateLimiter;
use hermes_core_primitives::RateGovernor;

use crate::error::GatewayError;

/// RPM 窗口判定 + 429 构造单点:超限 → `Some(429 rate_limit_exceeded +
/// Retry-After + X-RateLimit-*)`;放行 → `None`。
/// `limit_rpm <= 0` = 不限(调用方门禁;此处零窗口写入零开销)。
pub async fn rpm_reject(
    limiter: &RateLimiter<String>,
    id: String,
    limit_rpm: i64,
    render_message: impl FnOnce(u64) -> String,
) -> Option<GatewayError> {
    if limit_rpm <= 0 {
        return None;
    }
    let wait = RateGovernor::rpm_window_wait_ref(limiter, id, limit_rpm).await?;
    let message = render_message(wait);
    // STACK_V1 S3.1:X-RateLimit-* 头随信封注入(IntoResponse 单点)
    Some(GatewayError::rate_limit_requests_msg(message, wait).with_rate_limit_limit(limit_rpm))
}
