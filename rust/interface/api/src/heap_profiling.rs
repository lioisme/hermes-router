//! WO-146 C-T7:堆剖析观测面(`heap_profiling` feature 门控;缺省关 = 零发布影响)。
//!
//! dhat 管道:全局分配器换装 [`dhat::Alloc`](server 侧;main.rs),`dhat::Profiler`
//! 覆盖 main 生命周期 ——
//! * 活体摘要:`dhat::heap_stats()`(本模块 `/metrics/heap` 出参;采样时间线);
//! * 全量栈报告:`dhat-heap.json`(剖析器 Drop 时落盘 —— **必须优雅停机**,
//!   `std::process::exit` 不运行析构)。
//! 消费方 = `scripts/validation/heap_snapshot.mjs`(采样 → 尺寸类/栈报告)。

use axum::extract::{ConnectInfo, State};
use axum::http::HeaderMap;
use axum::response::IntoResponse;
use hermes_router_platform::error::GatewayError;

/// `dhat::HeapStats` 线上出参(块/字节双口径;字节 = 分配器记账口径)。
#[derive(serde::Serialize)]
pub struct HeapStatsDto {
    pub total_blocks: u64,
    pub total_bytes: u64,
    pub current_blocks: u64,
    pub current_bytes: u64,
    pub max_blocks: u64,
    pub max_bytes: u64,
}

/// GET /metrics/heap —— 鉴权与 /metrics 同关节(环回放行,否则校验 metrics token)。
pub async fn heap_stats_handler(
    State(state): State<crate::BusinessState>,
    headers: HeaderMap,
    ConnectInfo(addr): ConnectInfo<std::net::SocketAddr>,
) -> impl IntoResponse {
    if !hermes_router_http_auth::metrics::metrics_authorized(&state.auth, &headers, addr.ip()) {
        return GatewayError::forbidden("metrics access denied")
            .with_code("metrics_forbidden")
            .into_response();
    }
    let s = dhat::HeapStats::get();
    axum::Json(HeapStatsDto {
        total_blocks: s.total_blocks,
        total_bytes: s.total_bytes,
        current_blocks: s.curr_blocks as u64,
        current_bytes: s.curr_bytes as u64,
        max_blocks: s.max_blocks as u64,
        max_bytes: s.max_bytes as u64,
    })
    .into_response()
}
