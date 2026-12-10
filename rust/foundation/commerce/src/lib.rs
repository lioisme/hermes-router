//! `hermes-router-commerce` —— 经济/商品域(PLATINUM_V1 D4;平台套件成员)。
//!
//! 领域资产:钱包/append-only 流水([`wallet`])、兑换码([`wallet`] 核销 +
//! [`redeem_code`] 生成)、幂等键([`idempotency`])、整数计价原语([`billing`],
//! 自 `shared::billing` 迁入;费率快照与 `cost_micros` 唯一计算点,V3/R9)。
//! (UNHEXQUADIUM 净化:计划/订阅腿已退役,滞后模块指针随之清除。)
//!
//! 边界(宪法 PL 族):
//! * **零业务符号**:commerce 不感知 virtual_models/channels/call_logs/api_keys
//!   (商品↔模型目录的桥表属业务域,合法接缝 J-2);
//! * **零 users 表 SQL**(接缝 J-1):`user_id` 为不透明字符串,存在性由
//!   调用方(装配层/呈现 handler)保证;额度窗对消费账的探查经
//!   `QuotaLedger` 端口(D6,J-3);
//! * 依赖白名单 = `shared` + `data`(§2.1);金额整数 micro-USD
//!   (`shared::money` 单源,R11),周期时长常量单源
//!   [`subscriptions::Cycle::days`](R12)。
//!
//! schema:全仓唯一基线 = `rust/db/schema_baseline.sql`(UNQUADBIUM 令③压扁,零迁移)。

pub mod billing;
// 兑换码备付(铸造冻结/核销/回笼;与平台钱包同事务配对)
pub mod idempotency;
pub mod platform_wallet;
pub mod receivable;
pub mod redeem_code;
pub mod redeem_escrow;
// CALL_LEDGER_DECOUPLE_V1: durable settlement intent queue (generic; no
// call_logs/model symbols cross this boundary).
pub mod settlement;
// BISMUTH_V1:充值单聚合(支付意图/结算单点/入站尝试台账;§7.2)
pub mod topup;
pub mod wallet;
// FERRUM_V1 D7:提现域(申请/打款/驳回 + 复式账本两腿;ADF-FR-06)
pub mod withdrawal;

#[cfg(test)]
pub(crate) mod tests_support {
    //! 测试夹具:临时文件库 + account/commerce 双组件迁移(平台套件自足装配;
    //! 零宿主链参与 = D17 复用样板的先行证据)。
    use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
    use sqlx::{Connection as _, SqliteConnection, SqlitePool};

    pub async fn test_pool() -> (SqlitePool, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.db");
        // 迁移连接:外键关闭(表重建纪律,同网关 db_init);迁移连接用后即弃
        {
            let mut conn = SqliteConnection::connect_with(
                &SqliteConnectOptions::new()
                    .filename(&path)
                    .create_if_missing(true)
                    .foreign_keys(false)
                    .journal_mode(SqliteJournalMode::Wal),
            )
            .await
            .unwrap();
            // UNQUADBIUM 令③:组件测试夹具直接应用全仓基线(零迁移链)。
            sqlx::raw_sql(include_str!("../../../db/schema_baseline.sql"))
                .execute(&mut conn)
                .await
                .unwrap();
            sqlx::raw_sql("PRAGMA user_version = 1;")
                .execute(&mut conn)
                .await
                .unwrap();
            let _ = conn.close().await;
        }
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(
                SqliteConnectOptions::new()
                    .filename(&path)
                    .create_if_missing(true)
                    .foreign_keys(true)
                    .journal_mode(SqliteJournalMode::Wal),
            )
            .await
            .unwrap();
        (pool, dir)
    }
}
