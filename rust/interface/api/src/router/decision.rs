//! 决策链落账适配器;契约住 `crate::router::record`。
//!
//! * [`DecisionRowInput`]:落账行的组合根写面(与 `db::routing_policies::
//!   DecisionRow` 读面同形;异步批量的中转单元)。
//! * [`DbDecisionSink`]:`core::routing::DecisionSink` 的组合根适配 —— 批量
//!   缓冲 + 后台写协程,失败静默(观测面零反压数据面);采样率由
//!   [`DbDecisionSink::set_sample_rate`] 热改(设置键 `decision_sample_rate`
//!   缺省 1.0)。
//! * [`NoopDecisionSink`]:采样关闭 / 测试用零写实现。

use crate::router::record::{DecisionEvent, DecisionSink};
use parking_lot::RwLock;
use std::sync::Arc;

/// 落账行中转单元(决策面事实 → DB 行的 1:1 投影;映射唯一住址 = 本模块)。
#[derive(Debug, Clone)]
pub struct DecisionRowInput {
    pub request_id: String,
    pub virtual_model_id: Option<i64>,
    pub layer: Option<String>,
    pub route_id: Option<i64>,
    pub channel_id: Option<i64>,
    pub endpoint_id: Option<i64>,
    pub credential_id: Option<i64>,
    pub action: Option<String>,
    pub failure_class: Option<String>,
    pub rule_id: Option<i64>,
    pub detail: Option<String>,
    pub elapsed_ms: Option<i64>,
    pub created_at: i64,
}

impl DecisionRowInput {
    /// 决策面事件 → 写面行(ND-1 映射单点)。
    pub fn from_event(e: DecisionEvent) -> Self {
        Self {
            request_id: e.request_id,
            virtual_model_id: e.virtual_model_id,
            layer: e.layer.map(|l| l.as_str().to_string()),
            route_id: e.route_id,
            channel_id: e.channel_id,
            endpoint_id: e.endpoint_id,
            credential_id: e.credential_id,
            action: e.action.map(|a| a.as_str().to_string()),
            failure_class: e.failure_class,
            rule_id: e.rule_id,
            detail: e.detail,
            elapsed_ms: e.elapsed_ms,
            created_at: e.created_at,
        }
    }
}

pub struct DbDecisionSink {
    pool: sqlx::SqlitePool,
    sample_rate: Arc<RwLock<f64>>,
    dropped: std::sync::atomic::AtomicU64,
}

impl DbDecisionSink {
    /// 无后台协程：请求内直接写一行。
    pub fn spawn(pool: sqlx::SqlitePool) -> Arc<Self> {
        Arc::new(Self {
            pool,
            sample_rate: Arc::new(RwLock::new(1.0)),
            dropped: std::sync::atomic::AtomicU64::new(0),
        })
    }

    pub fn set_sample_rate(&self, rate: f64) {
        *self.sample_rate.write() = rate.clamp(0.0, 1.0);
    }

    pub fn sample_rate(&self) -> f64 {
        *self.sample_rate.read()
    }

    pub fn sample_rate_handle(&self) -> Arc<RwLock<f64>> {
        Arc::clone(&self.sample_rate)
    }

    pub fn dropped_count(&self) -> u64 {
        self.dropped.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub fn buffered(&self) -> usize {
        0
    }
}

#[async_trait::async_trait]
impl DecisionSink for DbDecisionSink {
    async fn record(&self, event: DecisionEvent) {
        let rate = *self.sample_rate.read();
        if rate <= 0.0 {
            return;
        }
        if rate < 1.0 && rand::Rng::gen_range(&mut rand::thread_rng(), 0.0..1.0) > rate {
            return;
        }
        let row = DecisionRowInput::from_event(event);
        crate::db::routing_policies::record_decisions(&self.pool, &[row]).await;
    }

    async fn flush(&self) {}
}

/// 零写实现(采样关闭 / 测试)。
#[derive(Default)]
pub struct NoopDecisionSink;

#[async_trait::async_trait]
impl DecisionSink for NoopDecisionSink {
    async fn record(&self, _event: DecisionEvent) {}

    async fn flush(&self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(req: &str, action: crate::router::record::DecisionAction) -> DecisionEvent {
        DecisionEvent {
            request_id: req.to_string(),
            action: Some(action),
            created_at: 1700000000,
            ..Default::default()
        }
    }

    /// ND-1 映射单点:事件 → 行逐字段投影。
    #[test]
    fn event_maps_to_row() {
        let e = ev("r-1", crate::router::record::DecisionAction::Advance);
        let row = DecisionRowInput::from_event(e);
        assert_eq!(row.request_id, "r-1");
        assert_eq!(row.action.as_deref(), Some("advance"));
        assert_eq!(row.created_at, 1700000000);
    }

    /// 采样:0.0 = 全弃,1.0 = 全收。
    #[tokio::test]
    async fn noop_sink_and_sample_gate() {
        let sink = NoopDecisionSink;
        sink.record(ev("r", crate::router::record::DecisionAction::Try))
            .await;
        sink.flush().await;
        let (pool, _dir) = crate::tests_support::test_pool().await;
        std::mem::forget(_dir);
        let gate = DbDecisionSink::spawn(pool);
        gate.set_sample_rate(0.0);
        for i in 0..50 {
            gate.record(ev(
                &format!("s-{i}"),
                crate::router::record::DecisionAction::Skip,
            ))
            .await;
        }
        gate.flush().await;
        let zero = crate::db::routing_policies::recent_decisions(&gate.pool, 100)
            .await
            .unwrap();
        assert!(zero.is_empty(), "采样 0 = 零落账");
        gate.set_sample_rate(1.0);
        gate.record(ev("s-in", crate::router::record::DecisionAction::Try))
            .await;
        gate.flush().await;
        let rows = crate::db::routing_policies::recent_decisions(&gate.pool, 100)
            .await
            .unwrap();
        assert_eq!(rows.len(), 1, "采样 1 = 全落账;rows={rows:?}");
        assert_eq!(rows[0].request_id, "s-in");
    }
}
