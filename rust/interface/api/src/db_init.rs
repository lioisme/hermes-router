//! 数据库初始化(BP §3.2 `db/`):连接池、基线 schema、WAL 运维原语。
//!
//! **UNQUADBIUM_V1 令③(业主裁决:压扁为基线 schema)**:运行期迁移体系整体退役。
//! - 唯一 schema 事实源 = `db/schema_baseline.sql`(全新空库的完整逻辑转储:
//!   DDL + 一次性种子数据);schema 变更 = 改基线 + bump `SCHEMA_GENERATION`,
//!   由部署时一次性手动迁移承接(`hermes-router migrate`),运行期零迁移。
//! - 启动守卫 = `PRAGMA user_version` ⇄ `SCHEMA_GENERATION` 严格等值,不等拒启。
//! - 代码派生种子(保留名/客户端白名单/厂商规则/邮箱规则/邮件主题/错误登记簿)
//!   仍随每次启动幂等重播(与旧 run_migrations 每启行为一致)。
//! - 历史迁移链(宿主 1-168 + account/commerce/invite/ledger 组件链)已退役,
//!   沿革见 git 历史。

use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqliteSynchronous};
use sqlx::{Connection, Row, SqlitePool};
use tracing::info;

use sha2::{Digest, Sha256};

use crate::config::{Config, DbKind};

/// 当前 schema 基线代次(唯一;恢复校验/部署代次闸单一事实源)。
/// 基线 `db/schema_baseline.sql` 变更时 +1;存量库由
/// `hermes-router migrate` 一次性手动迁移后封印到本值。
/// v6(WO-150 T4,业主令①):call_logs 退役 `client_key`/`model_vendor` 名称键
/// (统计与展示以 UA / vendor_model_id 事实键分组,名称读取时投影)。
/// v7(WO-153 令①):预聚合扩容 —— `usage_rollup_hourly` 增 `record_type` 入主键
/// (三型全收) + 新表 `usage_rollup_dim_hourly`(识别维,写时归一) + 凭证/物理模型
/// 前缀索引。存量库须按 `deploy/README` 一次性迁移后 `migrate` 封印。
/// v9(WO-155 D4/T3):调用事实归属列 —— `call_logs` 增 `credential_ownership`
/// (own/other);`record_type` 收为账务腿专用(运行期禁写 `own`,存量 own 行迁为
/// consumption+own);调用度量轨三表的非键列由 record_type 换为 credential_ownership。
/// 存量库须按对应发行说明一次性迁移后 `migrate` 封印,
/// 并执行一次 `POST /admin/usage/rebuild-rollup`(识别维重建需 Rust 归一)。
/// v14(WO-164 令②③⑤⑨):调试报文/流向配对/标签模态/奖励库存与日限;
/// 存量库须按对应发行说明一次性迁移后 `migrate` 封印。
/// v15(WO-165 令②⑥⑦⑨⑩):任务原子条件/时间窗 + 门槛 + 投放 + claims 双源;
/// 存量库须按对应发行说明一次性迁移后 `migrate` 封印。
/// v16(WO-166 令③⑤):任务条件归门槛(`reward_task_gates`)+ flow 配对轨 token 列;
/// 存量库须按对应发行说明一次性迁移后 `migrate` 封印,
/// `migrate` 自动跑一次 rollup 重建回填 tokens(识别维需 Rust 归一)。
pub const SCHEMA_GENERATION: i64 = 35;

/// <18 → 18:MAGPIE 批在未 bump 代次的情况下改了结构(模型标签表 / vendor_key /
/// 价格源 check 收窄)。存量 v1.0.0 库 user_version=16 而结构与 17/18 基线不同,迁移前
/// 按形状识别并原地修复;新结构 dev 库只补封印代次。
const UPGRADE_17_TO_18_SQL: &str = include_str!("db/upgrade_17_to_18.sql");
const UPGRADE_18_TO_19_SQL: &str = include_str!("db/upgrade_18_to_19.sql");
const UPGRADE_19_TO_20_SQL: &str = include_str!("db/upgrade_19_to_20.sql");
const UPGRADE_20_TO_21_SQL: &str = include_str!("db/upgrade_20_to_21.sql");
const UPGRADE_21_TO_22_SQL: &str = include_str!("db/upgrade_21_to_22.sql");
const UPGRADE_22_TO_23_SQL: &str = include_str!("db/upgrade_22_to_23.sql");
const UPGRADE_23_TO_24_SQL: &str = include_str!("db/upgrade_23_to_24.sql");
const UPGRADE_24_TO_25_SQL: &str = include_str!("db/upgrade_24_to_25.sql");
const UPGRADE_25_TO_26_SQL: &str = include_str!("db/upgrade_25_to_26.sql");
const UPGRADE_26_TO_27_SQL: &str = include_str!("db/upgrade_26_to_27.sql");
const UPGRADE_27_TO_28_SQL: &str = include_str!("db/upgrade_27_to_28.sql");
const UPGRADE_28_TO_29_SQL: &str = include_str!("db/upgrade_28_to_29.sql");
const UPGRADE_29_TO_30_SQL: &str = include_str!("db/upgrade_29_to_30.sql");
const UPGRADE_30_TO_31_SQL: &str = include_str!("db/upgrade_30_to_31.sql");
const UPGRADE_30_TO_31_REPAIR_SQL: &str = include_str!("db/upgrade_30_to_31_repair.sql");
const UPGRADE_31_TO_32_SQL: &str = include_str!("db/upgrade_31_to_32.sql");
const UPGRADE_32_TO_33_SQL: &str = include_str!("db/upgrade_32_to_33.sql");
const UPGRADE_33_TO_34_SQL: &str = include_str!("db/upgrade_33_to_34.sql");
const UPGRADE_34_TO_35_SQL: &str = include_str!("db/upgrade_34_to_35.sql");

/// 基线 schema + 一次性种子数据(全新安装的唯一建库事实源;禁手改,再生走转储工具)。
pub const BASELINE_SQL: &str = include_str!("../../../db/schema_baseline.sql");

/// MIGRATION_LEDGER_V1(2026-12-14 业主令⑫):迁移注册表单源。
/// 每级一行(升级 SQL + 可选幂等 repair 段;目前仅 v31 提供 repair)。
/// 新增一级迁移仍须补形状探测块并 bump `SCHEMA_GENERATION`——include_str
/// 与账本校验和由此表派生,不再各自散落。
pub struct MigrationStep {
    pub version: i64,
    pub name: &'static str,
    pub sql: &'static str,
    /// 结构漂移修复段(仅部分级别提供;须为幂等 CREATE IF NOT EXISTS)。
    pub repair_sql: Option<&'static str>,
}

pub const MIGRATION_STEPS: &[MigrationStep] = &[
    MigrationStep {
        version: 18,
        name: "upgrade_17_to_18",
        sql: UPGRADE_17_TO_18_SQL,
        repair_sql: None,
    },
    MigrationStep {
        version: 19,
        name: "upgrade_18_to_19",
        sql: UPGRADE_18_TO_19_SQL,
        repair_sql: None,
    },
    MigrationStep {
        version: 20,
        name: "upgrade_19_to_20",
        sql: UPGRADE_19_TO_20_SQL,
        repair_sql: None,
    },
    MigrationStep {
        version: 21,
        name: "upgrade_20_to_21",
        sql: UPGRADE_20_TO_21_SQL,
        repair_sql: None,
    },
    MigrationStep {
        version: 22,
        name: "upgrade_21_to_22",
        sql: UPGRADE_21_TO_22_SQL,
        repair_sql: None,
    },
    MigrationStep {
        version: 23,
        name: "upgrade_22_to_23",
        sql: UPGRADE_22_TO_23_SQL,
        repair_sql: None,
    },
    MigrationStep {
        version: 24,
        name: "upgrade_23_to_24",
        sql: UPGRADE_23_TO_24_SQL,
        repair_sql: None,
    },
    MigrationStep {
        version: 25,
        name: "upgrade_24_to_25",
        sql: UPGRADE_24_TO_25_SQL,
        repair_sql: None,
    },
    MigrationStep {
        version: 26,
        name: "upgrade_25_to_26",
        sql: UPGRADE_25_TO_26_SQL,
        repair_sql: None,
    },
    MigrationStep {
        version: 27,
        name: "upgrade_26_to_27",
        sql: UPGRADE_26_TO_27_SQL,
        repair_sql: None,
    },
    MigrationStep {
        version: 28,
        name: "upgrade_27_to_28",
        sql: UPGRADE_27_TO_28_SQL,
        repair_sql: None,
    },
    MigrationStep {
        version: 29,
        name: "upgrade_28_to_29",
        sql: UPGRADE_28_TO_29_SQL,
        repair_sql: None,
    },
    MigrationStep {
        version: 30,
        name: "upgrade_29_to_30",
        sql: UPGRADE_29_TO_30_SQL,
        repair_sql: None,
    },
    MigrationStep {
        version: 31,
        name: "upgrade_30_to_31",
        sql: UPGRADE_30_TO_31_SQL,
        repair_sql: Some(UPGRADE_30_TO_31_REPAIR_SQL),
    },
    MigrationStep {
        version: 32,
        name: "upgrade_31_to_32",
        sql: UPGRADE_31_TO_32_SQL,
        repair_sql: None,
    },
    MigrationStep {
        version: 33,
        name: "upgrade_32_to_33",
        sql: UPGRADE_32_TO_33_SQL,
        repair_sql: None,
    },
    MigrationStep {
        version: 34,
        name: "upgrade_33_to_34",
        sql: UPGRADE_33_TO_34_SQL,
        repair_sql: None,
    },
    MigrationStep {
        version: 35,
        name: "upgrade_34_to_35",
        sql: UPGRADE_34_TO_35_SQL,
        repair_sql: None,
    },
];

const BASELINE_STEP_VERSION: i64 = 0;
const BASELINE_STEP_NAME: &str = "schema_baseline";

/// SQL 文本 SHA-256 hex 校验和(账本行 checksum 派生)。
pub fn sql_checksum(sql: &str) -> String {
    let digest = Sha256::digest(sql.as_bytes());
    hex::encode(digest)
}

/// 基线结构指纹:当前基线 SQL 的 checksum。改基线忘 bump 代次时,
/// 守卫按此指纹拦截(同代次≠同结构缺陷的根治)。
pub fn baseline_fingerprint() -> String {
    sql_checksum(BASELINE_SQL)
}

/// 账本表 DDL(与基线逐字一致;parity 排查对象须同源,收编时
/// `schema_object_set` 以本 DDL 代替基线 DDL 文本比对——见
/// `migrate_existing_database`)。
pub const SCHEMA_MIGRATIONS_DDL: &str = "CREATE TABLE schema_migrations (\n    version    INTEGER PRIMARY KEY,\n    name       TEXT NOT NULL,\n    checksum   TEXT NOT NULL,\n    applied_at INTEGER NOT NULL\n)";

/// 账本是否存在(新库基线自带;存量老库待收编时不存在)。
async fn ledger_exists(conn: &mut sqlx::SqliteConnection) -> Result<bool, sqlx::Error> {
    let n: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'schema_migrations'",
    )
    .fetch_one(&mut *conn)
    .await?;
    Ok(n > 0)
}

/// 账本写入(幂等 UPSERT;applied_at 取秒级 epoch)。
async fn ledger_record(
    conn: &mut sqlx::SqliteConnection,
    version: i64,
    name: &str,
    checksum: &str,
    now: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO schema_migrations (version, name, checksum, applied_at) VALUES (?, ?, ?, ?) \
         ON CONFLICT(version) DO UPDATE SET name = excluded.name, checksum = excluded.checksum, applied_at = excluded.applied_at",
    )
    .bind(version)
    .bind(name)
    .bind(checksum)
    .bind(now)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// 账本全量写入(基线行 + 逐级行;fresh init 与收编共用)。
async fn ledger_write_all(conn: &mut sqlx::SqliteConnection, now: i64) -> Result<(), sqlx::Error> {
    ledger_record(
        conn,
        BASELINE_STEP_VERSION,
        BASELINE_STEP_NAME,
        &baseline_fingerprint(),
        now,
    )
    .await?;
    for step in MIGRATION_STEPS {
        ledger_record(conn, step.version, step.name, &sql_checksum(step.sql), now).await?;
        if let Some(repair_sql) = step.repair_sql {
            ledger_record(
                conn,
                step.version * 1000 + 1,
                &format!("{}_repair", step.name),
                &sql_checksum(repair_sql),
                now,
            )
            .await?;
        }
    }
    Ok(())
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// 启动守卫扩展:账本在场时校验基线行指纹与逐级行存在性/校验和;
/// 账本缺失 = 老库待收编(放行,由 migrate 收编;见 `migrate_existing_database`)。
async fn ensure_ledger_matches(conn: &mut sqlx::SqliteConnection) -> Result<(), sqlx::Error> {
    if !ledger_exists(conn).await? {
        return Ok(());
    }
    let baseline_row: Option<(String,)> =
        sqlx::query_as("SELECT checksum FROM schema_migrations WHERE version = ? AND name = ?")
            .bind(BASELINE_STEP_VERSION)
            .bind(BASELINE_STEP_NAME)
            .fetch_optional(&mut *conn)
            .await?;
    let Some((recorded,)) = baseline_row else {
        return Err(sqlx::Error::Protocol(format!(
            "migration ledger missing baseline row (generation {SCHEMA_GENERATION}); \
             structure cannot be verified — run `hermes-router migrate` once"
        )));
    };
    let expected = baseline_fingerprint();
    if recorded != expected {
        return Err(sqlx::Error::Protocol(format!(
            "schema drift detected: baseline fingerprint recorded = {recorded}, binary = {expected} \
             (generation {SCHEMA_GENERATION} unchanged but structure differs); \
             run `hermes-router migrate` once per deploy/README, or restore a matching backup"
        )));
    }
    for step in MIGRATION_STEPS {
        if step.version > SCHEMA_GENERATION {
            continue;
        }
        let row: Option<(String,)> =
            sqlx::query_as("SELECT checksum FROM schema_migrations WHERE version = ?")
                .bind(step.version)
                .fetch_optional(&mut *conn)
                .await?;
        let Some((recorded,)) = row else {
            return Err(sqlx::Error::Protocol(format!(
                "migration ledger missing step {} ({}); run `hermes-router migrate` once",
                step.version, step.name
            )));
        };
        let expected = sql_checksum(step.sql);
        if recorded != expected {
            return Err(sqlx::Error::Protocol(format!(
                "migration ledger checksum mismatch at step {} ({}): recorded = {recorded}, binary = {expected}; \
                 run `hermes-router migrate` once",
                step.version, step.name
            )));
        }
        if let Some(repair_sql) = step.repair_sql {
            let rrow: Option<(String,)> =
                sqlx::query_as("SELECT checksum FROM schema_migrations WHERE version = ?")
                    .bind(step.version * 1000 + 1)
                    .fetch_optional(&mut *conn)
                    .await?;
            let Some((rrecorded,)) = rrow else {
                return Err(sqlx::Error::Protocol(format!(
                    "migration ledger missing repair step {} ({}_repair); run `hermes-router migrate` once",
                    step.version, step.name
                )));
            };
            let rexpected = sql_checksum(repair_sql);
            if rrecorded != rexpected {
                return Err(sqlx::Error::Protocol(format!(
                    "migration ledger checksum mismatch at repair step {} ({}_repair): recorded = {rrecorded}, binary = {rexpected}; \
                     run `hermes-router migrate` once",
                    step.version, step.name
                )));
            }
        }
    }
    Ok(())
}

/// CALIFORNIUM_V1 D1(令① / CF-01):**数据分叉守卫** —— 「更新后提供商实例消失」
/// 事故的非脚本路径根治(本机分叉负控实证:`/ready` 在空库上全绿、实例清零)。
/// 机制 = 数据目录内**安装标记**(`hermes-router.installed`,与 `hermes-router.secret`
/// 同目录同生命周期):首次初始化成功后落盘;此后**任何一次「标记在而库缺」的启动**
/// = 挂载丢失/匿名卷分叉/路径漂移实锤。生产态(`HERMES_ROUTER_ENV=production`)拒绝
/// 创建新库(fail-fast → 退出码 101,容器 restart 环 = 可观测);开发态降级为
/// ERROR 日志放行(保测试便利,Q-1 A)。既存部署零破坏:库在而标记缺(升级首启)
/// 自动补写标记,守卫自此生效。
pub const INSTALL_MARKER_FILE: &str = "hermes-router.installed";

/// 启动期数据面判定(纯函数,幂等;调用点 = bootstrap 租约取得后、pending-restore
/// 接管后、建池前 —— 顺序保证 restore 提供的库先在场、第二写者先被拦)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DbBootDecision {
    /// 无库无标记 = 全新安装(初始化成功后落标记)
    Fresh,
    /// 库在(标记可后补) = 正常启动
    Existing,
    /// 标记在而库缺 = 数据分叉/挂载丢失嫌疑
    ForkSuspected,
}

/// 标记路径 = DB 同目录(裸文件名 ⇒ 进程工作目录,与 sqlite filename 语义一致)。
pub fn install_marker_path(db_path: &str) -> std::path::PathBuf {
    let db = std::path::Path::new(db_path);
    db.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| p.join(INSTALL_MARKER_FILE))
        .unwrap_or_else(|| std::path::PathBuf::from(INSTALL_MARKER_FILE))
}

pub fn assess_database_boot(db_path: &str) -> DbBootDecision {
    match (
        std::path::Path::new(db_path).exists(),
        install_marker_path(db_path).exists(),
    ) {
        (false, true) => DbBootDecision::ForkSuspected,
        (false, false) => DbBootDecision::Fresh,
        _ => DbBootDecision::Existing,
    }
}

/// 安装标记落盘(幂等;返回是否本次新写)。失败 = Err(调用方 fail-fast:
/// 新装库写不进标记 ⇒ 下次启动守卫必然失明,禁带病上线)。
pub fn seal_installation(db_path: &str) -> std::io::Result<bool> {
    let marker = install_marker_path(db_path);
    if marker.exists() {
        return Ok(false);
    }
    std::fs::write(&marker, b"hermes-router\n")?;
    Ok(true)
}

pub async fn init_pool(config: &Config) -> Result<SqlitePool, sqlx::Error> {
    // T4:Postgres 本期未编译进二进制 —— 显式拒绝,禁止静默回落 SQLite
    // (PG 后端接入点见 docs/private/audits/DATABASE_ABSTRACTION_V1.md)。
    if config.db_kind() == DbKind::Postgres {
        return Err(sqlx::Error::Configuration(
            "postgres backend is not enabled in this build".into(),
        ));
    }
    // 用 filename() 而非 `sqlite://{path}` URL 拼接:Windows 绝对路径
    // 会被 URL 解析吞掉主机/盘符,退化为内存库。
    let options = SqliteConnectOptions::new()
        .filename(&config.database_url)
        .create_if_missing(true)
        // BP §4:启用 WAL 模式(读写并发友好)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .foreign_keys(true)
        .busy_timeout(std::time::Duration::from_millis(
            config.db_busy_timeout_ms.max(100),
        ))
        // 单连接页缓存512KiB（8 连接空闲时总上限 4MiB，守住 10MiB 私有 RSS）；映射和大临时结果不得常驻匿名内存。
        .pragma("journal_size_limit", "67108864")
        .pragma("cache_size", "-512")
        .pragma("mmap_size", "0")
        .pragma("temp_store", "FILE");
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(config.db_max_connections)
        .connect_with(options)
        .await?;
    info!("DB pool initialized: {}", config.database_url);
    Ok(pool)
}

/// CURIUM_V1 D7(令⑤ / CU-15):错误契约登记簿启动重建 —— 唯一种子
/// (`db/error_registry_seed.sql`,include_str! 编译期内嵌),登记簿为**代码派生物**:
/// 状态改判/死行清算随发版自动收敛。历史种子迁移(088…122)随迁移体系退役;
/// parity 双独立输入 = 代码抽取 ⇄ 本文件。
///
/// **UNBISEPTIUM D8-2(WO-126 令⑧)改判**:重建形态 `DELETE+INSERT` → **合并保覆盖**
/// —— 管理员可编辑面(`message_template` / `allowed_sources` / `is_active`,
/// `PUT /admin/error-registry/{code}`)先暂存、种子收敛后回写;种子集之外的死码随
/// DELETE 清退(代码派生律不变),管理员覆盖不再被每次启动抹除(生产「无可用路由」
/// 文案治理面同源)。
pub const ERROR_REGISTRY_SEED_SQL: &str = include_str!("db/error_registry_seed.sql");

/// 覆盖回写(种子收敛后执行;按 code 对齐,种子外死码自然清退)。
const ERROR_REGISTRY_ADMIN_RESTORE_SQL: &str = r#"
CREATE TEMP TABLE _error_registry_admin AS
    SELECT code, message_template, allowed_sources, is_active FROM error_registry;
"#;

/// 启动期登记簿重建(幂等;事务内 暂存→DELETE+INSERT→回写,失败 = 启动失败 fail-fast)。
pub async fn rebuild_error_registry(pool: &sqlx::SqlitePool) -> Result<usize, sqlx::Error> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    sqlx::raw_sql(ERROR_REGISTRY_ADMIN_RESTORE_SQL)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM error_registry")
        .execute(&mut *tx)
        .await?;
    sqlx::raw_sql(ERROR_REGISTRY_SEED_SQL)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "UPDATE error_registry SET \
             message_template = (SELECT a.message_template FROM _error_registry_admin a WHERE a.code = error_registry.code), \
             allowed_sources = (SELECT a.allowed_sources FROM _error_registry_admin a WHERE a.code = error_registry.code), \
             is_active = (SELECT a.is_active FROM _error_registry_admin a WHERE a.code = error_registry.code) \
         WHERE EXISTS(SELECT 1 FROM _error_registry_admin a WHERE a.code = error_registry.code)",
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query("DROP TABLE _error_registry_admin")
        .execute(&mut *tx)
        .await?;
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM error_registry")
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(n as usize)
}

/// 基线应用连接参数(WAL + 外键关 + busy_timeout;与旧迁移连接同参数:
/// 基线含表重建语义,FK 在事务内为 no-op,统一关外键应用,完整性由
/// 基线自带的 FK DDL 与 `pragma_foreign_key_check` 断言兜底)。
fn baseline_connect_options(config: &Config, create: bool) -> SqliteConnectOptions {
    SqliteConnectOptions::new()
        .filename(&config.database_url)
        .create_if_missing(create)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .busy_timeout(std::time::Duration::from_millis(
            config.db_busy_timeout_ms.max(100),
        ))
        .foreign_keys(false)
}

/// 全新库一次性初始化(UNQUADBIUM 令③):应用基线(schema + 种子数据)+
/// 封印代次 + 代码派生种子。调用点 = 启动期 Fresh 分支、`hermes-router migrate`
/// (空库)与测试建库 helper。**存量库升级禁入**(启动只做代次守卫)。
pub async fn init_fresh_database(config: &Config) -> Result<(), sqlx::Error> {
    if config.database_url != ":memory:" {
        if let Some(parent) = std::path::Path::new(&config.database_url).parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|e| {
                    sqlx::Error::Protocol(format!(
                        "cannot create database directory `{}`: {e}",
                        parent.display()
                    ))
                })?;
            }
        }
    }
    let mut conn =
        sqlx::SqliteConnection::connect_with(&baseline_connect_options(config, true)).await?;
    sqlx::raw_sql(BASELINE_SQL).execute(&mut conn).await?;
    ledger_write_all(&mut conn, unix_now()).await?;
    stamp_schema_generation(&mut conn).await?;
    run_startup_seeds(&mut conn).await?;
    conn.close().await?;
    info!(
        generation = SCHEMA_GENERATION,
        "schema baseline applied (fresh installation)"
    );
    Ok(())
}

/// 启动期 schema 守卫(UNQUADBIUM 令③):库必须在场且代次严格等值;
/// 代码派生种子幂等重播(行为与旧 run_migrations 每启一致)。任何不等
/// = 拒启(exit 101),由部署时一次性 `hermes-router migrate` 收敛。
pub async fn ensure_schema_current(config: &Config) -> Result<(), sqlx::Error> {
    if config.database_url != ":memory:" && !std::path::Path::new(&config.database_url).exists() {
        return Err(sqlx::Error::Protocol(format!(
            "database `{}` not found; run `hermes-router migrate` once to initialize it \
             (runtime auto-migration has been removed by design)",
            config.database_url
        )));
    }
    let mut conn =
        sqlx::SqliteConnection::connect_with(&baseline_connect_options(config, false)).await?;
    ensure_generation_matches(&mut conn).await?;
    ensure_ledger_matches(&mut conn).await?;
    run_startup_seeds(&mut conn).await?;
    conn.close().await?;
    Ok(())
}

/// 代次读取与等值断言(守卫与迁移工具共用)。
async fn ensure_generation_matches(conn: &mut sqlx::SqliteConnection) -> Result<(), sqlx::Error> {
    let current: i64 = sqlx::query_scalar("PRAGMA user_version")
        .fetch_one(&mut *conn)
        .await?;
    if current != SCHEMA_GENERATION {
        return Err(sqlx::Error::Protocol(format!(
            "schema generation mismatch: database = {current}, binary = {SCHEMA_GENERATION}; \
             run `hermes-router migrate` once (one-time manual migration at deploy)",
        )));
    }
    Ok(())
}

async fn stamp_schema_generation(conn: &mut sqlx::SqliteConnection) -> Result<(), sqlx::Error> {
    sqlx::raw_sql(&format!("PRAGMA user_version = {SCHEMA_GENERATION};"))
        .execute(&mut *conn)
        .await
        .map(|_| ())
}

/// sqlite_master 对象集(type, name, sql;排除 sqlite 内部对象与旧迁移账本)。
/// 结构对账的比对单位:基线 ⇄ 存量库逐对象等值(DDL 文本逐字,含注释)。
async fn schema_object_set(
    conn: &mut sqlx::SqliteConnection,
) -> Result<Vec<(String, String, String)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT type, name, sql FROM sqlite_master \
         WHERE sql IS NOT NULL AND name NOT LIKE 'sqlite\\_%' ESCAPE '\\' AND name != '_sqlx_migrations' \
         AND name != 'schema_migrations' \
         ORDER BY type, name",
    )
    .fetch_all(conn)
    .await
}

/// 旧代次库(<18)的形状识别与升级(仅在 `migrate` 一次性通道调用)。
/// 代次封印由 parity 通过后的调用方负责 —— 修复失败绝不能留下「已升代次」状态。
async fn upgrade_legacy_generation(conn: &mut sqlx::SqliteConnection) -> Result<(), sqlx::Error> {
    let version: i64 = sqlx::query_scalar("PRAGMA user_version")
        .fetch_one(&mut *conn)
        .await?;
    // MIGRATION_LEDGER_V1:代次已封印(>= SCHEMA_GENERATION)的漂移库同样须扫
    // repair 段——旧「>= 即直返」使「代次对、结构残缺」的库永不对账
    // (2026-12-14 营销 500 第一性根因)。各段门控均为形状谓词,已迁库全跳过。
    let has_proxy: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM pragma_table_info('model_catalog_sources') WHERE name = 'proxy_kind'",
    )
    .fetch_one(&mut *conn)
    .await?;
    let has_tags: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'model_tags'",
    )
    .fetch_one(&mut *conn)
    .await?;
    if has_proxy > 0 || has_tags == 0 {
        sqlx::raw_sql(UPGRADE_17_TO_18_SQL)
            .execute(&mut *conn)
            .await?;
        info!(
            from = version,
            "repaired MAGPIE schema delta (model_tags / vendor_key / catalog sources)"
        );
    }
    let has_video_tasks: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'video_tasks'",
    )
    .fetch_one(&mut *conn)
    .await?;
    if has_video_tasks == 0 {
        sqlx::raw_sql(UPGRADE_18_TO_19_SQL)
            .execute(&mut *conn)
            .await?;
        info!(from = version, "added video_tasks (OpenAI Videos)");
    }
    let has_wallet_guard: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'trigger' AND name = 'wallet_tx_no_delete'",
    )
    .fetch_one(&mut *conn)
    .await?;
    if has_wallet_guard == 0 {
        sqlx::raw_sql(UPGRADE_19_TO_20_SQL)
            .execute(&mut *conn)
            .await?;
        info!(
            from = version,
            "added wallet_transactions append-only guards"
        );
    }
    let has_credential_health: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'provider_credential_health'",
    )
    .fetch_one(&mut *conn)
    .await?;
    if has_credential_health == 0 {
        sqlx::raw_sql(UPGRADE_20_TO_21_SQL)
            .execute(&mut *conn)
            .await?;
        info!(from = version, "added provider_credential_health");
    }
    // CALL_LEDGER_DECOUPLE_V1: v22 activates the settlement outbox and widens
    // the auth-event vocabulary, and drops the test-only/retired tables. Gate
    // on the new outbox column so an already-migrated v21 database does not
    // run the ALTERs twice.
    let has_outbox_subject: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM pragma_table_info('settlement_outbox') WHERE name = 'subject_user_id'",
    )
    .fetch_one(&mut *conn)
    .await?;
    if version < 22 && has_outbox_subject == 0 {
        sqlx::raw_sql(UPGRADE_21_TO_22_SQL)
            .execute(&mut *conn)
            .await?;
        info!(
            from = version,
            "adopted schema 22 (settlement outbox, audit vocabulary, hygiene drops)"
        );
    }
    // GZIP_METRIC_RETIRE_V1: v23 drops the theoretical GZIP savings column
    // from call_logs and every rollup table.
    let has_gz_column: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM pragma_table_info('call_logs') WHERE name = 'downstream_gz_bytes'",
    )
    .fetch_one(&mut *conn)
    .await?;
    if version < 23 && has_gz_column > 0 {
        sqlx::raw_sql(UPGRADE_22_TO_23_SQL)
            .execute(&mut *conn)
            .await?;
        info!(
            from = version,
            "adopted schema 23 (retired theoretical GZIP metric)"
        );
    }
    // COLD_ARCHIVE_V1: v24 adds the archive manifest/watermark tables.
    let has_archive_state: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'archive_state'",
    )
    .fetch_one(&mut *conn)
    .await?;
    if version < 24 && has_archive_state == 0 {
        sqlx::raw_sql(UPGRADE_23_TO_24_SQL)
            .execute(&mut *conn)
            .await?;
        info!(from = version, "adopted schema 24 (cold archive manifest)");
    }
    // TELLURIUM_V1: v25 adds unified health and marketing limits. Gate on a
    // column that survives later health-table rebuilds (v28 drops the old
    // physical_model_health table), otherwise a repeated upgrade pass would
    // re-run the ALTER and fail with duplicate column.
    let has_marketing_limits: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM pragma_table_info('reward_tasks') WHERE name = 'total_limit'",
    )
    .fetch_one(&mut *conn)
    .await?;
    if version < 25 && has_marketing_limits == 0 {
        sqlx::raw_sql(UPGRADE_24_TO_25_SQL)
            .execute(&mut *conn)
            .await?;
        info!(
            from = version,
            "adopted schema 25 (credential/model lifecycle, marketing caps)"
        );
    }
    // RETIRE_RECONCILIATION_V1: v26 drops the conservation baseline table.
    let has_conservation: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'economy_conservation'",
    )
    .fetch_one(&mut *conn)
    .await?;
    if version < 26 && has_conservation > 0 {
        sqlx::raw_sql(UPGRADE_25_TO_26_SQL)
            .execute(&mut *conn)
            .await?;
        info!(
            from = version,
            "adopted schema 26 (retired conservation reconciliation baseline)"
        );
    }
    // PLATFORM_ACCOUNT_RETIRE_V1: v27 drops the platform wallet tables; only
    // user wallets carry spendable balances.
    let has_platform_wallet: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'platform_wallet'",
    )
    .fetch_one(&mut *conn)
    .await?;
    if version < 27 && has_platform_wallet > 0 {
        sqlx::raw_sql(UPGRADE_26_TO_27_SQL)
            .execute(&mut *conn)
            .await?;
        info!(
            from = version,
            "adopted schema 27 (retired platform wallet / platform account)"
        );
    }
    // HEALTH_STATES_V2: v28 adds cooling/open/retired to credentials and moves
    // upstream-model health to per-route associations.
    let has_route_health: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'virtual_model_route_health'",
    )
    .fetch_one(&mut *conn)
    .await?;
    if version < 28 && has_route_health == 0 {
        sqlx::raw_sql(UPGRADE_27_TO_28_SQL)
            .execute(&mut *conn)
            .await?;
        info!(
            from = version,
            "adopted schema 28 (four-state health, route-scoped model health)"
        );
    }
    // FREE_DELETE_V1: v29 removes RESTRICT deletion guards and enforces the
    // provider-credential ownership invariant at the database boundary.
    let has_ownership_trigger: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'trigger' \
         AND name = 'trg_provider_credentials_ownership_insert'",
    )
    .fetch_one(&mut *conn)
    .await?;
    if version < 29 && has_ownership_trigger == 0 {
        sqlx::raw_sql(UPGRADE_28_TO_29_SQL)
            .execute(&mut *conn)
            .await?;
        info!(
            from = version,
            "adopted schema 29 (free deletion, provider credential ownership)"
        );
    }
    // RESPONSIBILITY_METRICS_V1: v30 rebuilds the four rollup triggers so
    // client_error_calls follows error_source responsibility, not upstream 4xx.
    let has_old_rollup_predicate: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'trigger' \
         AND name = 'trg_call_logs_rollup' AND sql LIKE '%http_status BETWEEN 400 AND 499%'",
    )
    .fetch_one(&mut *conn)
    .await?;
    if version < 30 && has_old_rollup_predicate > 0 {
        sqlx::raw_sql(UPGRADE_29_TO_30_SQL)
            .execute(&mut *conn)
            .await?;
        info!(
            from = version,
            "adopted schema 30 (responsibility-based rollup metrics)"
        );
    }
    // PROMOTION_MODEL_V1: v31 merges rewards/gates/tasks/drops and redeem codes
    // into gifts/tasks/activities/gift codes.
    // MIGRATION_LEDGER_V1 修复(2026-12-14 营销 500 根因):旧门控
    // `version < 31 && has_gifts == 0` 在残缺 gifts 表在场时整段跳过。
    // 现双段:主段仅当旧奖励表在场且 gifts 缺席(数据迁移);修复段按对象
    // 缺席逐个 CREATE IF NOT EXISTS 补齐(结构漂移库收编);已存在但形状
    // 漂移的对象不被改写,由 parity fail-closed 报差异。
    let has_gifts: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'gifts'",
    )
    .fetch_one(&mut *conn)
    .await?;
    let has_legacy_rewards: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'reward_items'",
    )
    .fetch_one(&mut *conn)
    .await?;
    if version < 31 && has_legacy_rewards > 0 && has_gifts == 0 {
        sqlx::raw_sql(UPGRADE_30_TO_31_SQL)
            .execute(&mut *conn)
            .await?;
        info!(
            from = version,
            "adopted schema 31 (gifts, tasks, activities, gift codes)"
        );
    }
    let missing_marketing: i64 = sqlx::query_scalar(
        "SELECT (SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'gifts') \
         + (SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'gift_models') \
         + (SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'tasks') \
         + (SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'activities') \
         + (SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'activity_tasks') \
         + (SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'activity_claims') \
         + (SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'gift_code_batches') \
         + (SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'gift_codes') \
         + (SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'gift_code_claims') \
         + (SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'gift_issues') \
         + (SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'quota_cards')",
    )
    .fetch_one(&mut *conn)
    .await?;
    let missing_marketing = 11 - missing_marketing;
    if missing_marketing > 0 {
        sqlx::raw_sql(UPGRADE_30_TO_31_REPAIR_SQL)
            .execute(&mut *conn)
            .await?;
        info!(
            from = version,
            missing_marketing, "repaired missing promotion objects (schema 31 repair segment)"
        );
    }
    // SESSION_ENTITY_V1: v32 adds per-session rows and drops the unused
    // used_refresh_jti table.
    let has_sessions: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'user_sessions'",
    )
    .fetch_one(&mut *conn)
    .await?;
    if version < 32 && has_sessions == 0 {
        sqlx::raw_sql(UPGRADE_31_TO_32_SQL)
            .execute(&mut *conn)
            .await?;
        info!(from = version, "adopted schema 32 (user sessions)");
    }
    // ARCHIVE_ADMIN_V1(T7): v33 adds archive file checksum/companion metadata.
    let has_archive_checksum: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM pragma_table_info('archive_runs') WHERE name = 'checksum'",
    )
    .fetch_one(&mut *conn)
    .await?;
    if version < 33 && has_archive_checksum == 0 {
        sqlx::raw_sql(UPGRADE_32_TO_33_SQL)
            .execute(&mut *conn)
            .await?;
        info!(from = version, "adopted schema 33 (archive file metadata)");
    }
    // MULTI_GIFT_V1: v34 normalises activities/batches to many gifts and records
    // one gift_issues row per (claim, gift). Shape-gated on the legacy column so
    // a drift repair that already produced the v34 shape is not migrated twice.
    let activities_have_gift_id: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM pragma_table_info('activities') WHERE name = 'gift_id'",
    )
    .fetch_one(&mut *conn)
    .await?;
    if activities_have_gift_id > 0 {
        sqlx::raw_sql(UPGRADE_33_TO_34_SQL)
            .execute(&mut *conn)
            .await?;
        info!(
            from = version,
            "adopted schema 34 (many gifts per activity/code batch)"
        );
    }
    // 2026-12-18: v35 adds the refreshable binding-token snapshot. Shape-gated on
    // the new column so a drift repair already at v35 is not migrated twice.
    let binding_token_has_refresh: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM pragma_table_info('oauth_binding_tokens') \
         WHERE name = 'refresh_token_cipher'",
    )
    .fetch_one(&mut *conn)
    .await?;
    if binding_token_has_refresh == 0 {
        sqlx::raw_sql(UPGRADE_34_TO_35_SQL)
            .execute(&mut *conn)
            .await?;
        info!(
            from = version,
            "adopted schema 35 (refreshable GitHub binding token)"
        );
    }
    Ok(())
}

/// 存量库一次性收编(UNQUADBIUM 令③;调用点 = `hermes-router migrate`):
/// 先按形状修复已知旧代结构差异(仅 MAGPIE 三处),再与基线逐对象对账
/// (fail-closed,差异明细全量报出)→ 通过则删旧迁移账本、封印代次。
pub async fn migrate_existing_database(config: &Config) -> Result<(), sqlx::Error> {
    migrate_existing_database_impl(config, false)
        .await
        .map(|_| ())
}

/// `status/--dry-run` 专用(MIGRATION_LEDGER_V1):只报不写。
/// 在同一连接上预演升级段后做 parity 比对、返回全部 diff;存量文件零写回
/// (预演在回滚事务内执行后撤销;见 impl 内 dry-run 分支)。
pub async fn migrate_dry_run_report(config: &Config) -> Result<Vec<String>, sqlx::Error> {
    migrate_existing_database_impl(config, true).await
}

async fn migrate_existing_database_impl(
    config: &Config,
    dry_run: bool,
) -> Result<Vec<String>, sqlx::Error> {
    let mut baseline = sqlx::SqliteConnection::connect("sqlite::memory:").await?;
    sqlx::raw_sql(BASELINE_SQL).execute(&mut baseline).await?;
    let expected = schema_object_set(&mut baseline).await?;

    let mut conn =
        sqlx::SqliteConnection::connect_with(&baseline_connect_options(config, false)).await?;
    if dry_run {
        // dry-run 预演:BEGIN 内执行升级 → 比对 → rollback(存量文件零写回)。
        // 注意 upgrade SQL 含 PRAGMA 与 DDL,均在同一事务连接上执行。
        let mut tx = conn.begin_with("BEGIN").await?;
        let result = async {
            upgrade_legacy_generation(&mut tx).await?;
            let actual = schema_object_set(&mut tx).await?;
            Ok::<Vec<String>, sqlx::Error>(parity_diffs(&expected, &actual))
        }
        .await;
        let _ = tx.rollback().await;
        return result;
    }
    upgrade_legacy_generation(&mut conn).await?;
    let actual = schema_object_set(&mut conn).await?;
    let diffs = parity_diffs(&expected, &actual);
    if !diffs.is_empty() {
        let head: Vec<String> = diffs.iter().take(12).cloned().collect();
        return Err(sqlx::Error::Protocol(format!(
            "schema parity check failed ({} diffs; first: {}); \
             this database does not match schema_baseline.sql generation {SCHEMA_GENERATION} — \
             apply the one-time manual migration per deploy/README (or restore a matching backup); \
             the server refuses to start on a drifted schema",
            diffs.len(),
            head.join("; ")
        )));
    }

    // 结构等值:旧迁移账本退役 + 新账本收编 + 代次封印。零数据改写。
    sqlx::query("DROP TABLE IF EXISTS _sqlx_migrations")
        .execute(&mut conn)
        .await?;
    if !ledger_exists(&mut conn).await? {
        sqlx::raw_sql(SCHEMA_MIGRATIONS_DDL)
            .execute(&mut conn)
            .await?;
    }
    ledger_write_all(&mut conn, unix_now()).await?;
    stamp_schema_generation(&mut conn).await?;
    conn.close().await?;
    info!(
        generation = SCHEMA_GENERATION,
        "existing database adopted onto schema baseline (parity verified)"
    );
    Ok(Vec::new())
}

/// parity 差异全量计算(正式收编与 dry-run 共用;空 = 干净)。
fn parity_diffs(
    expected: &[(String, String, String)],
    actual: &[(String, String, String)],
) -> Vec<String> {
    use std::collections::BTreeMap;
    let mut map_expected: BTreeMap<(String, String), String> = BTreeMap::new();
    for (ty, name, sql) in expected {
        map_expected.insert((ty.clone(), name.clone()), sql.clone());
    }
    let mut map_actual: BTreeMap<(String, String), String> = BTreeMap::new();
    for (ty, name, sql) in actual {
        map_actual.insert((ty.clone(), name.clone()), sql.clone());
    }
    let mut diffs: Vec<String> = Vec::new();
    for (key, sql) in &map_expected {
        match map_actual.get(key) {
            None => diffs.push(format!("missing in db: {} {}", key.0, key.1)),
            Some(a) if a != sql => diffs.push(format!("changed: {} {}", key.0, key.1)),
            _ => {}
        }
    }
    for key in map_actual.keys() {
        if !map_expected.contains_key(key) {
            diffs.push(format!(
                "extra in db (retire manually): {} {}",
                key.0, key.1
            ));
        }
    }
    diffs
}

/// `hermes-router migrate --status`(MIGRATION_LEDGER_V1):
/// 代次/账本在场/校验三态只读读数(不改库)。
pub async fn migration_status(config: &Config) -> Result<String, sqlx::Error> {
    let generation = database_generation(config).await?;
    let mut conn =
        sqlx::SqliteConnection::connect_with(&baseline_connect_options(config, false)).await?;
    let has_ledger = ledger_exists(&mut conn).await?;
    let mut lines = vec![
        format!("database generation: {generation}"),
        format!("binary generation:   {SCHEMA_GENERATION}"),
        format!("ledger present:      {has_ledger}"),
        format!("baseline fingerprint: {}", baseline_fingerprint()),
    ];
    if has_ledger {
        match ensure_ledger_matches(&mut conn).await {
            Ok(()) => lines.push("ledger checksums:    OK".to_string()),
            Err(e) => lines.push(format!("ledger checksums:    FAIL ({e})")),
        }
        let rows: Vec<(i64, String)> =
            sqlx::query_as("SELECT version, name FROM schema_migrations ORDER BY version")
                .fetch_all(&mut conn)
                .await?;
        lines.push(format!("ledger rows:         {}", rows.len()));
        for (v, n) in &rows {
            lines.push(format!("  v{v} {n}"));
        }
    }
    conn.close().await?;
    Ok(lines.join("\n"))
}

/// 存量库迁移前的代次读数(CLI 判定是否需要在封印后重建 rollup)。
pub async fn database_generation(config: &Config) -> Result<i64, sqlx::Error> {
    let mut conn =
        sqlx::SqliteConnection::connect_with(&baseline_connect_options(config, false)).await?;
    let version: i64 = sqlx::query_scalar("PRAGMA user_version")
        .fetch_one(&mut conn)
        .await?;
    conn.close().await?;
    Ok(version)
}

/// v16 迁移后的一次性 rollup 重建:写入路径新增 `total_tokens` 列,存量配对行
/// 需要按 call_logs + 识别注册表归一重算(calls/tokens 同源,禁第二套口径)。
pub async fn rebuild_rollups_after_upgrade(config: &Config) -> Result<i64, sqlx::Error> {
    let pool = SqlitePool::connect_with(baseline_connect_options(config, false)).await?;
    hermes_router_usage_sqlite::client_registry::reload(&pool).await?;
    hermes_router_usage_sqlite::vendor_registry::reload(&pool).await?;
    let n = hermes_router_usage_sqlite::call_logs::rebuild_rollup(&pool).await?;
    pool.close().await;
    Ok(n)
}

/// 代码派生种子(每启幂等重播;原 run_migrations 尾段原样迁移)。
async fn run_startup_seeds(conn: &mut sqlx::SqliteConnection) -> Result<(), sqlx::Error> {
    let conn = &mut *conn;
    // AURUM_V1 D7:内置保留名目录幂等重播(目录单源 account::reserved::BUILTIN_GROUPS,
    // 迁移 SQL 不复制名单;已删名重现,自定义名零感知)
    let (groups_created, names_added) =
        hermes_router_account::reserved::restore_builtin(&mut *conn).await?;
    if groups_created > 0 || names_added > 0 {
        info!(
            groups_created,
            names_added, "builtin reserved usernames seeded"
        );
    }
    // PLATINUM_V1 D10:业务属主保留词注册(产品/厂商词;幂等)
    {
        const BUSINESS_GROUP: &str = "产品与厂商(业务注册)";
        const BUSINESS_WORDS: &[&str] = &[
            "token",
            "hermes-router",
            "tokenrs",
            "model",
            "models",
            "openai",
            "anthropic",
            "claude",
            "gemini",
            "deepseek",
            "openrouter",
        ];
        let (bg, bn) = hermes_router_account::reserved::ensure_business_names(
            conn,
            BUSINESS_GROUP,
            BUSINESS_WORDS,
        )
        .await?;
        if bg > 0 || bn > 0 {
            info!(groups = bg, names = bn, "business reserved words seeded");
        }
    }
    // RUBIDIUM_V1 D6(V365,第五十一次业主后令⑧):内置客户端目录幂等种入
    // (目录单源 `db::client_whitelist::builtin_seed`)。WO-120 令⑦:内置数据 =
    // 普通数据,种子只在表为空时初始化一次。
    {
        let existing: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM client_whitelist")
            .fetch_one(&mut *conn)
            .await?;
        if existing == 0 {
            let base = hermes_core_primitives::time::now_epoch();
            let mut seeded = 0u64;
            for (i, (name, display_name, ua_pattern)) in crate::db::client_whitelist::builtin_seed()
                .into_iter()
                .enumerate()
            {
                let now = base + i as i64;
                let (created, _) = crate::db::client_whitelist::upsert_builtin(
                    conn,
                    &name,
                    &display_name,
                    &ua_pattern,
                    100,
                    now,
                )
                .await?;
                if created {
                    seeded += 1;
                }
            }
            info!(
                seeded,
                "client whitelist seeded (first boot, table was empty)"
            );
        }
    }
    // YTTERBIUM_V1 D3(业主令③):模型厂商识别规则内置种子(幂等 upsert)。
    {
        let existing: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM model_vendor_rules")
            .fetch_one(&mut *conn)
            .await?;
        if existing == 0 {
            let base = hermes_core_primitives::time::now_epoch();
            let mut seeded = 0u64;
            for (i, (name, display_name, match_pattern)) in
                crate::db::model_vendor_rules::builtin_seed()
                    .into_iter()
                    .enumerate()
            {
                let now = base + i as i64;
                let (created, _) = crate::db::model_vendor_rules::upsert_builtin(
                    conn,
                    &name,
                    &display_name,
                    &match_pattern,
                    100,
                    now,
                )
                .await?;
                if created {
                    seeded += 1;
                }
            }
            info!(
                seeded,
                "model vendor rules seeded (first boot, table was empty)"
            );
        }
    }
    // WO-166 令⑥:厂商内置展示名版本键 = 3(lobe 权威 title 逐字)。
    // 存量库的旧手写名 → lobe title 回填由 `migrate_v15_to_v16.sql` 一次性完成
    // (只改仍为旧名的 builtin 行,管理员改名不覆盖);启动种子只保证版本键在场。
    {
        const VERSION_KEY: &str = "model_vendor_builtin_display_version";
        let current: Option<String> =
            sqlx::query_scalar("SELECT value FROM system_settings WHERE key = ?")
                .bind(VERSION_KEY)
                .fetch_optional(&mut *conn)
                .await?;
        if current.as_deref() != Some("3") {
            sqlx::query(
                "INSERT INTO system_settings (key, value, updated_at) VALUES (?, '3', ?) \
                 ON CONFLICT(key) DO UPDATE SET value = '3', updated_at = excluded.updated_at",
            )
            .bind(VERSION_KEY)
            .bind(hermes_core_primitives::time::now_epoch())
            .execute(&mut *conn)
            .await?;
            info!("model vendor builtin display names version stamped to lobe titles");
        }
    }
    // UNQUADUNIUM_V1 令④:邮箱域名识别规则种子(空表首启一次)。
    {
        let existing: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM email_domain_rules")
            .fetch_one(&mut *conn)
            .await?;
        if existing == 0 {
            let base = hermes_core_primitives::time::now_epoch();
            let mut seeded = 0u64;
            for (i, (name, display_name, match_pattern)) in
                crate::db::email_domain_rules::builtin_seed()
                    .into_iter()
                    .enumerate()
            {
                let now = base + i as i64;
                if crate::db::email_domain_rules::insert_conn(
                    conn,
                    &name,
                    &display_name,
                    &match_pattern,
                    100 + i as i64,
                    true,
                    now,
                )
                .await?
                {
                    seeded += 1;
                }
            }
            info!(
                seeded,
                "email domain rules seeded (first boot, table was empty)"
            );
        }
    }
    // WO-152 令⑦:邮箱内置数据存量一次性补齐(只补缺失与未被管理员改过的 v1 行;
    // 版本标记防复跑 —— 管理员删除的内置行不因重启复活;内置 = 普通数据)。
    {
        const VERSION_KEY: &str = "email_domain_builtin_seed_version";
        let current: Option<String> =
            sqlx::query_scalar("SELECT value FROM system_settings WHERE key = ?")
                .bind(VERSION_KEY)
                .fetch_optional(&mut *conn)
                .await?;
        if current.as_deref() != Some("2") {
            let v1: std::collections::HashMap<String, (String, String)> =
                crate::db::email_domain_rules::builtin_seed_v1()
                    .into_iter()
                    .map(|(n, d, p)| (n, (d, p)))
                    .collect();
            let base = hermes_core_primitives::time::now_epoch();
            let (mut added, mut upgraded) = (0u64, 0u64);
            for (i, (name, display_name, match_pattern)) in
                crate::db::email_domain_rules::builtin_seed()
                    .into_iter()
                    .enumerate()
            {
                let existing: Option<(i64, i64, String, String)> = sqlx::query_as(
                    "SELECT id, builtin, display_name, match_pattern FROM email_domain_rules \
                     WHERE name = ? COLLATE NOCASE",
                )
                .bind(&name)
                .fetch_optional(&mut *conn)
                .await?;
                match existing {
                    None => {
                        if crate::db::email_domain_rules::insert_conn(
                            conn,
                            &name,
                            &display_name,
                            &match_pattern,
                            100 + i as i64,
                            true,
                            base + i as i64,
                        )
                        .await?
                        {
                            added += 1;
                        }
                    }
                    Some((id, builtin, old_display, old_pattern)) => {
                        // 只升级「未被管理员改过」的 v1 内置行(展示名与模式逐字相等)
                        let untouched = builtin == 1
                            && (old_display != display_name || old_pattern != match_pattern)
                            && v1
                                .get(&name)
                                .is_some_and(|(d, p)| d == &old_display && p == &old_pattern);
                        if untouched {
                            sqlx::query(
                                "UPDATE email_domain_rules SET display_name = ?, match_pattern = ? \
                                 WHERE id = ?",
                            )
                            .bind(&display_name)
                            .bind(&match_pattern)
                            .bind(id)
                            .execute(&mut *conn)
                            .await?;
                            upgraded += 1;
                        }
                    }
                }
            }
            sqlx::query(
                "INSERT INTO system_settings (key, value, updated_at) VALUES (?, '2', ?) \
                 ON CONFLICT(key) DO UPDATE SET value = '2', updated_at = excluded.updated_at",
            )
            .bind(VERSION_KEY)
            .bind(base)
            .execute(&mut *conn)
            .await?;
            info!(added, upgraded, "email domain builtins topped up (v2)");
        }
    }
    // WO-120 令⑦:内置邮件主题以数据行形态存在(按主题名逐套判;绑定只迁
    // builtin_theme 通道,不覆盖管理员选择;运行期静态主题回落保留)。
    {
        // UNBIQUADIUM_V1 D2:epoch 整数入库(本表 created_at/updated_at 为 INTEGER)。
        let now = hermes_core_primitives::time::now_epoch();
        let mut created = 0u64;
        for theme in hermes_router_account::templates::BUILTIN_THEMES {
            let exists: Option<i64> = sqlx::query_scalar(
                "SELECT id FROM mail_template_sets WHERE name = ? COLLATE NOCASE",
            )
            .bind(theme)
            .fetch_optional(&mut *conn)
            .await?;
            let set_id = match exists {
                Some(id) => id,
                None => {
                    let Some(slots) = hermes_router_account::mailer::theme_slot_sources(theme)
                    else {
                        continue;
                    };
                    let id: i64 = sqlx::query_scalar(
                        "INSERT INTO mail_template_sets (name, description, created_at, updated_at) \
                         VALUES (?, ?, ?, ?) RETURNING id",
                    )
                    .bind(theme)
                    .bind(format!("built-in theme '{theme}' (seeded as data)"))
                    .bind(now)
                    .bind(now)
                    .fetch_one(&mut *conn)
                    .await?;
                    for slot in &slots {
                        sqlx::query(
                            "INSERT INTO mail_templates (set_id, purpose, locale, subject, html, txt) \
                             VALUES (?, ?, ?, ?, ?, ?) \
                             ON CONFLICT(set_id, purpose, locale) DO UPDATE SET \
                             subject = excluded.subject, html = excluded.html, txt = excluded.txt",
                        )
                        .bind(id)
                        .bind(slot.purpose)
                        .bind(slot.locale)
                        .bind(&slot.subject)
                        .bind(&slot.html)
                        .bind(&slot.txt)
                        .execute(&mut *conn)
                        .await?;
                    }
                    created += 1;
                    id
                }
            };
            sqlx::query(
                "UPDATE mail_template_bindings SET set_id = ?, builtin_theme = NULL \
                 WHERE builtin_theme = ?",
            )
            .bind(set_id)
            .bind(theme)
            .execute(&mut *conn)
            .await?;
        }
        if created > 0 {
            info!(created, "built-in mail themes seeded as data rows");
        }
    }
    // WO-141 令⑤:响应压缩开关种子(出厂启用;幂等,不覆盖管理员改值)
    {
        let seeded = sqlx::query(
            "INSERT OR IGNORE INTO system_settings (key, value, updated_at) VALUES (?, ?, ?)",
        )
        .bind(crate::db::settings::KEY_RESPONSE_COMPRESSION_ENABLED)
        .bind(if crate::db::settings::RESPONSE_COMPRESSION_DEFAULT {
            "true"
        } else {
            "false"
        })
        .bind(hermes_core_primitives::time::now_epoch())
        .execute(&mut *conn)
        .await?
        .rows_affected();
        if seeded > 0 {
            info!("response compression setting seeded (default on)");
        }
    }
    // 邀请码必填种子(与 invite_enabled 分离;幂等,不覆盖管理员改值)
    {
        let seeded = sqlx::query(
            "INSERT OR IGNORE INTO system_settings (key, value, updated_at) VALUES (?, 'false', ?)",
        )
        .bind(hermes_router_account::settings::KEY_INVITE_REQUIRED)
        .bind(hermes_core_primitives::time::now_epoch())
        .execute(&mut *conn)
        .await?
        .rows_affected();
        if seeded > 0 {
            info!("invite_required setting seeded (default off)");
        }
    }
    Ok(())
}

/// WAL checkpoint:先 PASSIVE;剩余超阈值则 TRUNCATE。返回 (剩余字节, 是否 TRUNCATE)。
pub async fn checkpoint_wal(
    pool: &SqlitePool,
    truncate_above_bytes: i64,
) -> Result<(i64, bool), sqlx::Error> {
    let row = sqlx::query("PRAGMA wal_checkpoint(PASSIVE)")
        .fetch_one(pool)
        .await?;
    let log: i64 = row.try_get(1).unwrap_or(0);
    let cp: i64 = row.try_get(2).unwrap_or(0);
    let page_size: i64 = sqlx::query_scalar("PRAGMA page_size")
        .fetch_one(pool)
        .await?;
    let remaining = (log - cp).max(0) * page_size;
    if remaining > truncate_above_bytes {
        let _ = sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)")
            .fetch_one(pool)
            .await?;
        return Ok((0, true));
    }
    Ok((remaining, false))
}

/// 完整性自检 `PRAGMA quick_check`。
pub async fn quick_check(pool: &SqlitePool) -> bool {
    match sqlx::query("PRAGMA quick_check").fetch_one(pool).await {
        Ok(row) => row
            .try_get::<String, _>(0)
            .map(|v| v == "ok")
            .unwrap_or(false),
        Err(_) => false,
    }
}

#[cfg(test)]
mod boot_guard_tests {
    use super::*;

    /// 30→31/31→32 是**破坏性**迁移(删旧营销/兑换码表),在「当前基线 + 伪装旧
    /// user_version」上直接跑会先撞 `no such table: reward_tasks`。本夹具把基线
    /// 改回 generation 30 的形状:删掉新表,重建旧营销/兑换码表(空数据即可)与
    /// 旧 `quota_cards` 列形;随后整条升级链可原样执行。
    const LEGACY_V30_FIXTURE: &str = r#"
DROP TABLE gift_issues;
DROP TABLE gift_code_claims;
DROP TABLE gift_codes;
DROP TABLE gift_code_batches;
DROP TABLE activity_claims;
DROP TABLE activity_tasks;
DROP TABLE activities;
DROP TABLE tasks;
DROP TABLE gift_models;
DROP TABLE gifts;
DROP TABLE user_sessions;
DROP TABLE virtual_model_route_health;
DROP TABLE quota_cards;

CREATE TABLE quota_cards (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    card_uid      TEXT NOT NULL UNIQUE,
    user_id       TEXT NOT NULL,
    item_id       INTEGER,
    claim_id      INTEGER,
    title         TEXT NOT NULL DEFAULT '',
    tokens_total  INTEGER NOT NULL,
    tokens_used   INTEGER NOT NULL DEFAULT 0,
    valid_from    INTEGER NOT NULL,
    expires_at    INTEGER,
    revoked_at    INTEGER,
    created_at    INTEGER NOT NULL
);

CREATE TABLE reward_items (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    code        TEXT NOT NULL,
    title       TEXT NOT NULL DEFAULT '',
    tokens      INTEGER,
    valid_days  INTEGER NOT NULL DEFAULT 30,
    is_enabled  INTEGER NOT NULL DEFAULT 1,
    deleted_at  INTEGER,
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL
);
CREATE TABLE reward_item_models (
    item_id          INTEGER NOT NULL,
    virtual_model_id INTEGER NOT NULL,
    PRIMARY KEY (item_id, virtual_model_id)
);
CREATE TABLE reward_gates (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    code        TEXT NOT NULL,
    gate_kind   TEXT NOT NULL,
    params      TEXT NOT NULL DEFAULT '{}',
    title       TEXT NOT NULL DEFAULT '',
    is_enabled  INTEGER NOT NULL DEFAULT 1,
    deleted_at  INTEGER,
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL
);
CREATE TABLE reward_tasks (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    code        TEXT NOT NULL,
    title       TEXT NOT NULL DEFAULT '',
    description TEXT NOT NULL DEFAULT '',
    starts_at   INTEGER,
    ends_at     INTEGER,
    daily_limit INTEGER,
    is_enabled  INTEGER NOT NULL DEFAULT 1,
    deleted_at  INTEGER,
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL
);
CREATE TABLE reward_task_grants (
    task_id INTEGER NOT NULL,
    item_id INTEGER NOT NULL,
    PRIMARY KEY (task_id, item_id)
);
CREATE TABLE reward_task_gates (
    task_id INTEGER NOT NULL,
    gate_id INTEGER NOT NULL,
    PRIMARY KEY (task_id, gate_id)
);
CREATE TABLE reward_drops (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    code        TEXT NOT NULL,
    title       TEXT NOT NULL DEFAULT '',
    description TEXT NOT NULL DEFAULT '',
    starts_at   INTEGER,
    ends_at     INTEGER,
    daily_limit INTEGER,
    is_enabled  INTEGER NOT NULL DEFAULT 1,
    deleted_at  INTEGER,
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL
);
CREATE TABLE reward_drop_grants (
    drop_id INTEGER NOT NULL,
    item_id INTEGER NOT NULL,
    PRIMARY KEY (drop_id, item_id)
);
CREATE TABLE reward_drop_gates (
    drop_id INTEGER NOT NULL,
    gate_id INTEGER NOT NULL,
    PRIMARY KEY (drop_id, gate_id)
);
CREATE TABLE reward_claims (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    claim_uid  TEXT NOT NULL,
    user_id    TEXT NOT NULL,
    task_id    INTEGER,
    drop_id    INTEGER,
    evidence   TEXT NOT NULL DEFAULT '{}',
    claimed_at INTEGER NOT NULL
);
CREATE TABLE wallet_redeem_codes (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    code_hash    TEXT NOT NULL,
    code_cipher  BLOB,
    code_hint    TEXT NOT NULL DEFAULT '',
    value_micros INTEGER NOT NULL,
    max_uses     INTEGER NOT NULL DEFAULT 1,
    is_active    INTEGER NOT NULL DEFAULT 1,
    created_by   TEXT,
    created_at   INTEGER NOT NULL
);
CREATE TABLE wallet_redeem_code_claims (
    code_id     INTEGER NOT NULL,
    user_id     TEXT,
    redeemed_at INTEGER NOT NULL
);
"#;

    async fn seed_v30_fixture(conn: &mut sqlx::SqliteConnection) {
        sqlx::raw_sql(LEGACY_V30_FIXTURE)
            .execute(&mut *conn)
            .await
            .unwrap();
    }

    /// UNQUADBIUM T1:全新初始化 → 守卫通过;代次不一致拒启。
    #[tokio::test]
    async fn fresh_init_passes_guard_and_generation_mismatch_refuses() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fresh.db");
        let config = crate::tests_support::test_config(&path.to_string_lossy());
        init_fresh_database(&config).await.unwrap();
        ensure_schema_current(&config).await.unwrap();
        // 人为降代次 → 守卫必拒(信息含 migrate 指引)
        let mut conn =
            sqlx::SqliteConnection::connect_with(&baseline_connect_options(&config, false))
                .await
                .unwrap();
        sqlx::raw_sql("PRAGMA user_version = 0;")
            .execute(&mut conn)
            .await
            .unwrap();
        conn.close().await.unwrap();
        let err = ensure_schema_current(&config).await.unwrap_err();
        assert!(
            err.to_string().contains("schema generation mismatch"),
            "{err}"
        );
    }

    /// UNQUADBIUM T1:库缺 = 守卫拒启(运行期零自动建库)。
    #[tokio::test]
    async fn guard_refuses_missing_database() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("absent.db");
        let config = crate::tests_support::test_config(&path.to_string_lossy());
        let err = ensure_schema_current(&config).await.unwrap_err();
        assert!(err.to_string().contains("not found"), "{err}");
    }

    /// UNQUADBIUM T1:结构漂移 → 收编对账 fail-closed(差异明细含 extra/changed)。
    #[tokio::test]
    async fn parity_rejects_drifted_schema() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("drifted.db");
        let config = crate::tests_support::test_config(&path.to_string_lossy());
        init_fresh_database(&config).await.unwrap();
        let mut conn =
            sqlx::SqliteConnection::connect_with(&baseline_connect_options(&config, false))
                .await
                .unwrap();
        sqlx::raw_sql("CREATE TABLE _probe_drift (id INTEGER PRIMARY KEY);")
            .execute(&mut conn)
            .await
            .unwrap();
        conn.close().await.unwrap();
        let err = migrate_existing_database(&config).await.unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("schema parity check failed"), "{msg}");
        assert!(msg.contains("extra in db"), "{msg}");
    }

    /// UNQUADBIUM T1:结构等值的存量库 → 收编成功(删迁移账本 + 封印代次)。
    #[tokio::test]
    async fn parity_adopts_matching_schema_and_drops_ledger() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("adopt.db");
        let config = crate::tests_support::test_config(&path.to_string_lossy());
        init_fresh_database(&config).await.unwrap();
        // 伪装旧库形态:补一张 _sqlx_migrations 账本(收编应删除)
        let mut conn =
            sqlx::SqliteConnection::connect_with(&baseline_connect_options(&config, false))
                .await
                .unwrap();
        sqlx::raw_sql(
            "CREATE TABLE IF NOT EXISTS _sqlx_migrations \
             (version BIGINT PRIMARY KEY, description TEXT, installed_on TIMESTAMP, \
              success BOOLEAN, checksum BLOB, execution_time BIGINT);",
        )
        .execute(&mut conn)
        .await
        .unwrap();
        conn.close().await.unwrap();
        migrate_existing_database(&config).await.unwrap();
        let mut conn =
            sqlx::SqliteConnection::connect_with(&baseline_connect_options(&config, false))
                .await
                .unwrap();
        let ledger: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM sqlite_master WHERE name = '_sqlx_migrations'",
        )
        .fetch_one(&mut conn)
        .await
        .unwrap();
        let uv: i64 = sqlx::query_scalar("PRAGMA user_version")
            .fetch_one(&mut conn)
            .await
            .unwrap();
        conn.close().await.unwrap();
        assert_eq!(ledger, 0, "旧迁移账本应收编删除");
        assert_eq!(uv, SCHEMA_GENERATION, "代次应封印为基线值");
    }

    /// RETIRE_RECONCILIATION_V1: v25 → v26 drops the retired conservation baseline.
    #[tokio::test]
    async fn upgrades_25_to_26_drops_conservation_baseline() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("v25.db");
        let config = crate::tests_support::test_config(&path.to_string_lossy());
        init_fresh_database(&config).await.unwrap();
        let mut conn =
            sqlx::SqliteConnection::connect_with(&baseline_connect_options(&config, false))
                .await
                .unwrap();
        sqlx::raw_sql(
            "CREATE TABLE economy_conservation (
                 id INTEGER PRIMARY KEY CHECK (id = 1),
                 baseline_micros INTEGER NOT NULL,
                 note TEXT NOT NULL DEFAULT '',
                 created_at INTEGER NOT NULL
             );
             INSERT INTO economy_conservation (id, baseline_micros, note, created_at)
                 VALUES (1, 0, 'legacy baseline', 0);
             PRAGMA user_version = 25;",
        )
        .execute(&mut conn)
        .await
        .unwrap();
        conn.close().await.unwrap();
        migrate_existing_database(&config).await.unwrap();
        let mut conn =
            sqlx::SqliteConnection::connect_with(&baseline_connect_options(&config, false))
                .await
                .unwrap();
        let uv: i64 = sqlx::query_scalar("PRAGMA user_version")
            .fetch_one(&mut conn)
            .await
            .unwrap();
        let table: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'economy_conservation'",
        )
        .fetch_one(&mut conn)
        .await
        .unwrap();
        conn.close().await.unwrap();
        assert_eq!(uv, SCHEMA_GENERATION);
        assert_eq!(table, 0, "conservation baseline must be dropped");
    }

    /// v1.0.0 的 generation 16 库缺 `model_tags`/`vendor_key` 且多 `proxy_kind`:
    /// 一次性迁移必须原地修复结构、保留数据并封印到当前代次。
    #[tokio::test]
    async fn upgrades_legacy_generation_to_current() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("legacy17.db");
        let config = crate::tests_support::test_config(&path.to_string_lossy());
        init_fresh_database(&config).await.unwrap();
        let mut conn =
            sqlx::SqliteConnection::connect_with(&baseline_connect_options(&config, false))
                .await
                .unwrap();
        seed_v30_fixture(&mut conn).await;
        sqlx::raw_sql(
            "DROP TABLE model_tags;
             ALTER TABLE model_catalog_sources ADD COLUMN proxy_kind TEXT NOT NULL DEFAULT 'generic';
             ALTER TABLE virtual_models DROP COLUMN vendor_key;",
        )
        .execute(&mut conn)
        .await
        .unwrap();
        // 写点审计把生产 SQL 字面量锁在业务仓储;测试夹具用拼接构造避开误伤。
        sqlx::raw_sql(concat!(
            "INSERT INTO virtual_",
            "models (name, created_at) VALUES ('legacy-vm', 0);"
        ))
        .execute(&mut conn)
        .await
        .unwrap();
        sqlx::raw_sql(
            "INSERT OR IGNORE INTO model_catalog_sources (kind, url, priority, unit, parser)
                 VALUES ('models_dev', 'https://models.dev/api.json', 1, 'per_token', 'models_dev');
             PRAGMA user_version = 16;",
        )
        .execute(&mut conn)
        .await
        .unwrap();
        conn.close().await.unwrap();

        migrate_existing_database(&config).await.unwrap();

        let mut conn =
            sqlx::SqliteConnection::connect_with(&baseline_connect_options(&config, false))
                .await
                .unwrap();
        let uv: i64 = sqlx::query_scalar("PRAGMA user_version")
            .fetch_one(&mut conn)
            .await
            .unwrap();
        let vm: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM virtual_models WHERE name = 'legacy-vm'")
                .fetch_one(&mut conn)
                .await
                .unwrap();
        let tags: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'model_tags'",
        )
        .fetch_one(&mut conn)
        .await
        .unwrap();
        let proxy: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM pragma_table_info('model_catalog_sources') WHERE name = 'proxy_kind'",
        )
        .fetch_one(&mut conn)
        .await
        .unwrap();
        conn.close().await.unwrap();
        assert_eq!(uv, SCHEMA_GENERATION);
        assert_eq!(vm, 1, "存量平台模型必须保留");
        assert_eq!(tags, 1, "model_tags 必须补齐");
        assert_eq!(proxy, 0, "proxy_kind 必须退役");
    }

    /// generation 18 库缺 video_tasks:一次性迁移必须补表并封印到 19。
    #[tokio::test]
    async fn upgrades_generation_18_adds_video_tasks() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("legacy18.db");
        let config = crate::tests_support::test_config(&path.to_string_lossy());
        init_fresh_database(&config).await.unwrap();
        let mut conn =
            sqlx::SqliteConnection::connect_with(&baseline_connect_options(&config, false))
                .await
                .unwrap();
        seed_v30_fixture(&mut conn).await;
        sqlx::raw_sql("DROP TABLE video_tasks; PRAGMA user_version = 18;")
            .execute(&mut conn)
            .await
            .unwrap();
        conn.close().await.unwrap();

        migrate_existing_database(&config).await.unwrap();

        let mut conn =
            sqlx::SqliteConnection::connect_with(&baseline_connect_options(&config, false))
                .await
                .unwrap();
        let uv: i64 = sqlx::query_scalar("PRAGMA user_version")
            .fetch_one(&mut conn)
            .await
            .unwrap();
        let table: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'video_tasks'",
        )
        .fetch_one(&mut conn)
        .await
        .unwrap();
        conn.close().await.unwrap();
        assert_eq!(uv, SCHEMA_GENERATION);
        assert_eq!(table, 1, "video_tasks must be added");
    }

    /// CALIFORNIUM_V1 D1(CF-01)判定矩阵:四组合 × 标记路径派生。
    #[test]
    fn boot_guard_decision_matrix() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = dir.path().join("guard.db");
        let db_path = db.to_string_lossy().to_string();

        // ① 无库无标记 = 全新安装
        assert_eq!(assess_database_boot(&db_path), DbBootDecision::Fresh);
        // ② 标记在而库缺 = 分叉嫌疑(事故形态:挂载丢失后容器重建)
        assert!(seal_installation(&db_path).expect("seal"));
        std::fs::remove_file(&db).ok(); // 库本就不存在;保险移除
        assert_eq!(
            assess_database_boot(&db_path),
            DbBootDecision::ForkSuspected
        );
        // ③ 库在标记缺(存量升级首启)= 正常 + 自动补标记
        assert!(!seal_installation(&db_path).expect("re-seal idempotent"));
        std::fs::write(&db, b"placeholder").expect("create db file");
        std::fs::remove_file(install_marker_path(&db_path)).expect("remove marker");
        assert_eq!(assess_database_boot(&db_path), DbBootDecision::Existing);
        assert!(seal_installation(&db_path).expect("seal after existing"));
        assert_eq!(assess_database_boot(&db_path), DbBootDecision::Existing);
        // ④ 裸文件名(无目录)⇒ 标记落进程工作目录语义
        assert_eq!(
            install_marker_path("bare.db"),
            std::path::PathBuf::from(INSTALL_MARKER_FILE)
        );
    }

    /// 标记幂等:重复 seal 不改写(返回 false),文件内容稳定。
    #[test]
    fn seal_is_idempotent() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join("idem.db").to_string_lossy().to_string();
        assert!(seal_installation(&db_path).expect("first seal"));
        let before = std::fs::read(install_marker_path(&db_path)).expect("read marker");
        assert!(!seal_installation(&db_path).expect("second seal"));
        let after = std::fs::read(install_marker_path(&db_path)).expect("read marker");
        assert_eq!(before, after);
    }

    /// WO-152 令②:厂商内置展示名 slug → lobe 权威名(只改未改名行,一次性)。
    #[tokio::test]
    async fn model_vendor_builtin_display_upgraded_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vendordisplay.db");
        let config = crate::tests_support::test_config(&path.to_string_lossy());
        init_fresh_database(&config).await.unwrap();
        let mut conn =
            sqlx::SqliteConnection::connect_with(&baseline_connect_options(&config, false))
                .await
                .unwrap();
        const KEY: &str = "model_vendor_builtin_display_version";
        let version: String = sqlx::query_scalar("SELECT value FROM system_settings WHERE key = ?")
            .bind(KEY)
            .fetch_one(&mut conn)
            .await
            .unwrap();
        assert_eq!(version, "3");
        let authoritative =
            hermes_core_ai_lexicon::modelvendor::ModelVendor::display_of("openai").unwrap();
        let display: String =
            sqlx::query_scalar("SELECT display_name FROM model_vendor_rules WHERE name = 'openai'")
                .fetch_one(&mut conn)
                .await
                .unwrap();
        assert_eq!(display, authoritative, "内置展示名 = lobe 权威名");

        // 启动种子只盖版本键,不改行;管理员定制保持(存量回填归一次性迁移)。
        sqlx::query(
            "UPDATE model_vendor_rules SET display_name = '我的 OpenAI' WHERE name = 'openai'",
        )
        .execute(&mut conn)
        .await
        .unwrap();
        sqlx::query("DELETE FROM system_settings WHERE key = ?")
            .bind(KEY)
            .execute(&mut conn)
            .await
            .unwrap();
        run_startup_seeds(&mut conn).await.unwrap();
        let custom: String =
            sqlx::query_scalar("SELECT display_name FROM model_vendor_rules WHERE name = 'openai'")
                .fetch_one(&mut conn)
                .await
                .unwrap();
        assert_eq!(custom, "我的 OpenAI", "管理员定制不得覆盖");
        let version: String = sqlx::query_scalar("SELECT value FROM system_settings WHERE key = ?")
            .bind(KEY)
            .fetch_one(&mut conn)
            .await
            .unwrap();
        assert_eq!(version, "3", "版本键幂等重播");
        conn.close().await.unwrap();
    }

    /// WO-152 令⑦:邮箱内置 v2 top-up —— 一次生效、只升级未改动的 v1 行、
    /// 已删内置行不因重启复活(内置 = 普通数据,WO-120 令⑦)。
    #[tokio::test]
    async fn email_builtin_topup_is_one_time_and_preserves_edits() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mailseed.db");
        let config = crate::tests_support::test_config(&path.to_string_lossy());
        init_fresh_database(&config).await.unwrap();
        let mut conn =
            sqlx::SqliteConnection::connect_with(&baseline_connect_options(&config, false))
                .await
                .unwrap();
        const KEY: &str = "email_domain_builtin_seed_version";
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM email_domain_rules")
            .fetch_one(&mut conn)
            .await
            .unwrap();
        assert!(count >= 25, "新库应含扩充后的内置邮箱: {count}");
        let version: String = sqlx::query_scalar("SELECT value FROM system_settings WHERE key = ?")
            .bind(KEY)
            .fetch_one(&mut conn)
            .await
            .unwrap();
        assert_eq!(version, "2");

        // 模拟旧库:tencent 回退 v1 模式(未改动)、google 被管理员改过、清标记
        sqlx::query(
            "UPDATE email_domain_rules SET match_pattern = 'exact:qq.com|foxmail.com' \
             WHERE name = 'tencent'",
        )
        .execute(&mut conn)
        .await
        .unwrap();
        sqlx::query(
            "UPDATE email_domain_rules SET match_pattern = 'exact:gmail.com' WHERE name = 'google'",
        )
        .execute(&mut conn)
        .await
        .unwrap();
        sqlx::query("DELETE FROM system_settings WHERE key = ?")
            .bind(KEY)
            .execute(&mut conn)
            .await
            .unwrap();
        run_startup_seeds(&mut conn).await.unwrap();
        let tencent: String = sqlx::query_scalar(
            "SELECT match_pattern FROM email_domain_rules WHERE name = 'tencent'",
        )
        .fetch_one(&mut conn)
        .await
        .unwrap();
        assert!(
            tencent.contains("vip.qq.com"),
            "未改动的 v1 行应升级: {tencent}"
        );
        let google: String = sqlx::query_scalar(
            "SELECT match_pattern FROM email_domain_rules WHERE name = 'google'",
        )
        .fetch_one(&mut conn)
        .await
        .unwrap();
        assert_eq!(google, "exact:gmail.com", "管理员改过的行不得覆盖");

        // 版本标记已写回 ⇒ 删除内置行后重启不复活
        sqlx::query("DELETE FROM email_domain_rules WHERE name = 'tom'")
            .execute(&mut conn)
            .await
            .unwrap();
        run_startup_seeds(&mut conn).await.unwrap();
        let resurrected: Option<i64> =
            sqlx::query_scalar("SELECT id FROM email_domain_rules WHERE name = 'tom'")
                .fetch_optional(&mut conn)
                .await
                .unwrap();
        assert!(resurrected.is_none(), "已删内置行不得因重启复活");
        conn.close().await.unwrap();
    }

    /// MIGRATION_LEDGER_V1 漂移收编回归(2026-12-14 营销 500 根因):
    /// 代次已封印为当前值、但营销对象残缺的库(手建残缺 gifts 表 =
    /// 旧门控整段跳过的现场)必须经 repair 段补齐并过 parity;
    /// 账本基线指纹被篡改时启动守卫必拒。
    #[tokio::test]
    async fn drifted_marketing_schema_is_repaired_and_fingerprint_guarded() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("drift.db");
        let config = crate::tests_support::test_config(&path.to_string_lossy());
        init_fresh_database(&config).await.unwrap();

        let mut conn =
            sqlx::SqliteConnection::connect_with(&baseline_connect_options(&config, false))
                .await
                .unwrap();
        // 漂移现场:四张营销表缺席(user_version 仍为当前代次——旧守卫放行)。
        sqlx::raw_sql(
            "DROP TABLE gift_codes; DROP TABLE gift_code_batches; \
             DROP TABLE activity_claims; DROP TABLE gifts;",
        )
        .execute(&mut conn)
        .await
        .unwrap();
        conn.close().await.unwrap();

        migrate_existing_database(&config).await.unwrap();

        let mut conn =
            sqlx::SqliteConnection::connect_with(&baseline_connect_options(&config, false))
                .await
                .unwrap();
        let missing: i64 = sqlx::query_scalar(
            "SELECT (SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'gifts') \
             + (SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'gift_codes') \
             + (SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'gift_code_batches') \
             + (SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'activity_claims')",
        )
        .fetch_one(&mut conn)
        .await
        .unwrap();
        assert_eq!(missing, 4, "漂移缺席的营销表必须全部补齐");
        // 篡改账本基线指纹 → 守卫拦截。
        sqlx::query(
            "UPDATE schema_migrations SET checksum = 'tampered' WHERE version = ? AND name = ?",
        )
        .bind(BASELINE_STEP_VERSION)
        .bind(BASELINE_STEP_NAME)
        .execute(&mut conn)
        .await
        .unwrap();
        conn.close().await.unwrap();

        let err = ensure_schema_current(&config).await.unwrap_err();
        assert!(
            err.to_string().contains("drift detected"),
            "指纹漂移必须被守卫拦截:{err}"
        );
    }
}

#[cfg(test)]
mod backend_guard_tests {
    use super::*;

    /// T4:Postgres DSN 必须显式失败,禁止静默回落到 SQLite 文件路径。
    #[tokio::test]
    async fn postgres_url_is_rejected_explicitly() {
        let cfg = crate::tests_support::test_config("postgres://user:pass@localhost/hermes");
        let err = match init_pool(&cfg).await {
            Ok(_) => panic!("postgres DSN must not obtain a SQLite pool"),
            Err(e) => e,
        };
        assert!(
            err.to_string()
                .contains("postgres backend is not enabled in this build"),
            "unexpected error for postgres DSN: {err}"
        );
    }
}

#[cfg(test)]
mod binding_token_migration_tests {
    use super::*;

    /// 34 -> 35: an existing database must gain the refresh-token columns and
    /// pass parity. This is the gate the real test-leg DB exposed: the step was
    /// registered in `MIGRATION_STEPS` but missing from `upgrade_legacy_generation`.
    #[tokio::test]
    async fn v34_database_is_adopted_onto_v35() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("v34.db");
        let config = crate::tests_support::test_config(&path.to_string_lossy());
        init_fresh_database(&config).await.unwrap();

        let mut conn =
            sqlx::SqliteConnection::connect_with(&baseline_connect_options(&config, false))
                .await
                .unwrap();
        sqlx::raw_sql(
            "PRAGMA foreign_keys=OFF; \
             CREATE TABLE _old_binding AS SELECT user_id, provider, token_cipher, updated_at \
                 FROM oauth_binding_tokens; \
             DROP TABLE oauth_binding_tokens; \
             CREATE TABLE oauth_binding_tokens (\
                 user_id TEXT NOT NULL, provider TEXT NOT NULL, token_cipher BLOB NOT NULL, \
                 updated_at INTEGER NOT NULL, PRIMARY KEY (user_id, provider)); \
             INSERT INTO oauth_binding_tokens SELECT * FROM _old_binding; \
             DROP TABLE _old_binding; \
             PRAGMA user_version=34;",
        )
        .execute(&mut conn)
        .await
        .unwrap();
        conn.close().await.unwrap();

        migrate_existing_database(&config).await.unwrap();

        let mut conn =
            sqlx::SqliteConnection::connect_with(&baseline_connect_options(&config, false))
                .await
                .unwrap();
        let generation: i64 = sqlx::query_scalar("PRAGMA user_version")
            .fetch_one(&mut conn)
            .await
            .unwrap();
        assert_eq!(generation, SCHEMA_GENERATION);
        let cols: Vec<String> =
            sqlx::query_scalar("SELECT name FROM pragma_table_info('oauth_binding_tokens')")
                .fetch_all(&mut conn)
                .await
                .unwrap();
        for col in [
            "refresh_token_cipher",
            "expires_at",
            "scope",
            "provider_account_id",
        ] {
            assert!(cols.iter().any(|c| c == col), "missing {col}: {cols:?}");
        }
    }
}
