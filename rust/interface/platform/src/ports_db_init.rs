//! 部署装配接缝端口(GADOLINIUM_V1 D4):WAL checkpoint 与 schema 代次
//! 由组合根注入(实现 = 网关 db_init 单源);平台 ops 面仅消费端口形状。

/// schema 代次端口形状(实现在网关 db_init::SCHEMA_GENERATION;值语义 =
/// 基线代次,restore 版本守卫消费。UNQUADBIUM 令③:迁移链尾号退役)。
#[async_trait::async_trait]
pub trait DeploymentPort: Send + Sync {
    fn schema_generation(&self) -> i64;
    async fn checkpoint_wal(
        &self,
        pool: &sqlx::SqlitePool,
        threshold_bytes: i64,
    ) -> sqlx::Result<(i64, bool)>;
    async fn quick_check(&self, pool: &sqlx::SqlitePool) -> bool;
}
