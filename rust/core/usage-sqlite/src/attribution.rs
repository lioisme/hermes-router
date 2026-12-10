//! Host attribution checks used to preserve records after foreign-key races.
//!
//! The host adapter checks the six references within the same retry transaction.

use async_trait::async_trait;

use crate::call_logs::CallLog;

/// 归因六列的存活位(true = 已悬空,重投时置空该列)。
#[derive(Debug, Clone, Copy, Default)]
pub struct AttributionMask {
    pub user: bool,
    pub api_key: bool,
    pub virtual_model: bool,
    pub physical_model: bool,
    pub channel: bool,
    pub credential: bool,
}

impl AttributionMask {
    pub fn any(self) -> bool {
        self.user
            || self.api_key
            || self.virtual_model
            || self.physical_model
            || self.channel
            || self.credential
    }
}

/// 归因存活探活端口(与 [`CallLog`] 六归因列一一对应)。
///
/// `tx` = 落账重投的**同一事务**:探活与重投在同一快照内完成,判空与重投间
/// 零漂移(实现侧只读,不得写事务状态)。
#[async_trait]
pub trait AttributionExistence: Send + Sync {
    /// 返回已悬空的归因列位集(全存活 = 全 false,重投原样)。
    async fn dangling(
        &self,
        tx: &mut sqlx::SqliteConnection,
        log: &CallLog,
    ) -> Result<AttributionMask, sqlx::Error>;
}
