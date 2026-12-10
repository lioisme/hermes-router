//! Confirmed writes; no retry loop or second background fact table.
use crate::attribution::AttributionExistence;
use crate::call_logs::insert_batch;
use crate::call_logs::CallLog;
use crate::call_matches::CallMatchRow;
use sqlx::SqlitePool;
use std::sync::Arc;
use tokio::sync::Mutex;

pub struct SqliteUsageReporter {
    pub pool: SqlitePool,
    existence: Arc<dyn AttributionExistence>,
    gate: Mutex<()>,
}
impl SqliteUsageReporter {
    pub fn spawn(
        pool: SqlitePool,
        existence: Arc<dyn AttributionExistence>,
        _capacity: usize,
        _batch_size: usize,
        _flush_ms: u64,
    ) -> Self {
        Self {
            pool,
            existence,
            gate: Mutex::new(()),
        }
    }
    pub async fn report(
        &self,
        logs: Vec<CallLog>,
        matches: Vec<CallMatchRow>,
    ) -> Result<(), sqlx::Error> {
        let _writer = self.gate.lock().await;
        insert_batch(&self.pool, &*self.existence, &logs, &matches).await
    }
    pub async fn flush(&self) -> Result<(), sqlx::Error> {
        let _writer = self.gate.lock().await;
        Ok(())
    }
    pub async fn shutdown(&self) -> Result<(), sqlx::Error> {
        self.flush().await
    }
    pub fn dropped_count(&self) -> u64 {
        0
    }
    pub fn queued_count(&self) -> u64 {
        0
    }
}
