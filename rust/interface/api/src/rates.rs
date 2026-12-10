//! RPM 429 呈现面构造单点(APOGEE_V1 D5 收口;NEODYMIUM_V1 ADR-ND-1:
//! 窗口判定原语迁址 `hermes_core_primitives::RateGovernor::rpm_window_wait`(P4-⑥ 自 routing 迁 shared),
//! 本模块只余「文案渲染 + Retry-After / X-RateLimit-* 头信封」——
//! auth/models/redeem 三处历史上不吃文案键的散点收口位(AP9)不变)。

use hermes_core_primitives::ratelimit::RateLimiter;

use hermes_router_platform::error::GatewayError;

/// RPM 窗口判定 + 429 构造单点:超限 → `Some(429 rate_limit_exceeded +
/// Retry-After + X-RateLimit-*)`;放行 → `None`。
/// `limit_rpm <= 0` = 不限(调用方门禁;此处零窗口写入零开销)。
/// STACK_V1 S5.2:`render_message(wait)` 在窗口判定后调用,文案由热路径
/// 快照渲染(零请求期 settings 读库)。
pub async fn rpm_reject(
    limiter: &RateLimiter<String>,
    id: String,
    limit_rpm: i64,
    render_message: impl FnOnce(u64) -> String,
) -> Option<GatewayError> {
    let wait =
        hermes_core_primitives::RateGovernor::rpm_window_wait_ref(limiter, id, limit_rpm).await?;
    let message = render_message(wait);
    // STACK_V1 S3.1:X-RateLimit-* 头随信封注入(IntoResponse 单点)
    Some(GatewayError::rate_limit_requests_msg(message, wait).with_rate_limit_limit(limit_rpm))
}
