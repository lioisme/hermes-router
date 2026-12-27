//! 数据库初始化(BP §3.2 `db/`):连接池、基线 schema、WAL 运维原语。
//!
//! **UNQUADBIUM_V1 令③(业主裁决:压扁为基线 schema)**:运行期迁移体系整体退役。
//! - 唯一 schema 事实源 = `db/schema_baseline.sql`(全新空库的完整逻辑转储:
//!   DDL + 一次性种子数据);schema 变更 = 改基线 + bump `SCHEMA_GENERATION`,
//!   由部署时一次性手动迁移承接(`hermes-router migrate`),运行期零迁移。
//! - 启动守卫 = `PRAGMA user_version` ⇄ `SCHEMA_GENERATION` 严格等值,不等拒启。
//! - 代码派生种子只在显式建库时写入一次；启动路径只做只读代次检查。
//! - 历史迁移链与迁移账本已退役，沿革见 git 历史。

use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqliteSynchronous};
use sqlx::{Connection, Row, SqlitePool};
use tracing::info;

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
/// v37(OGANESSON_V1 T3.1):分流策略落列 —— `virtual_models.routing_policy` /
/// `channels.credential_policy` 取代混两族的 `routing_policies` 注册表(表退役);
/// `virtual_model_routes.position` 给 `ordered` 定序;`channel_credentials` 增
/// `priority`/`weight`/`position`。存量库由 `migrate` 沿 35→36→37 一次性升级。
/// v38(OGANESSON_V1 T4.1):实例出网代理迁加密列 —— `provider_instances`
/// 增 `proxy_url_cipher`(AAD 绑定实例行 id)与 `proxy_url_hint`(脱敏回显);
/// `migrate` 在 37→38 后把存量 `config.proxy_url` 密封并从 config 移除。
/// v39(2026-12-27):营销兑换码批次改归档软删,保留核销/发放/钱包历史。
pub const SCHEMA_GENERATION: i64 = 39;

/// 基线 schema + 一次性种子数据(全新安装的唯一建库事实源;禁手改,再生走转储工具)。
pub const BASELINE_SQL: &str = include_str!("../../../db/schema_baseline.sql");

/// 升级链:`(起始代次, 升级脚本)`,按代次升序;每支脚本把库升到下一代次。
/// 脚本自身不开事务、不碰 PRAGMA —— 事务与代次封印由 `upgrade_to_current` 负责。
const UPGRADE_CHAIN: &[(i64, &str)] = &[
    (35, include_str!("db/upgrade_35_to_36.sql")),
    (36, include_str!("db/upgrade_36_to_37.sql")),
    (37, include_str!("db/upgrade_37_to_38.sql")),
    (38, include_str!("db/upgrade_38_to_39.sql")),
];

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
        // OGANESSON_V1 T6.1:WAL 读并发 + 单写者;池大小与写等待回到既有配置
        // (`DB_MAX_CONNECTIONS` 缺省 8、`HERMES_ROUTER_DB_BUSY_TIMEOUT_MS` 缺省
        // 10000)。单连接 busy_timeout=0 在并发页面请求下会把每个请求(含静态资源
        // 的会话/配置读)串行化并直接 503 db_busy。
        .busy_timeout(std::time::Duration::from_millis(
            config.db_busy_timeout_ms.max(100),
        ))
        .pragma("journal_size_limit", "67108864")
        .pragma("cache_size", "-512")
        .pragma("mmap_size", "0")
        .pragma("temp_store", "FILE");
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(config.db_max_connections.max(1))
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
    let n = rebuild_error_registry_tx(&mut tx).await?;
    tx.commit().await?;
    Ok(n)
}

async fn rebuild_error_registry_tx(tx: &mut sqlx::SqliteConnection) -> Result<usize, sqlx::Error> {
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
    Ok(n as usize)
}

async fn rebuild_error_registry_conn(
    conn: &mut sqlx::SqliteConnection,
) -> Result<usize, sqlx::Error> {
    let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
    let n = rebuild_error_registry_tx(&mut tx).await?;
    tx.commit().await?;
    Ok(n)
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
        // OGANESSON_V1:迁移/建库连接给 5s 忙等 —— 同一进程刚关闭的连接池
        // (WAL checkpoint / 锁释放)与紧随其后的 BEGIN IMMEDIATE 存在瞬态竞争,
        // 0ms 忙等会把一次瞬态竞争变成硬错误(database is locked)。
        .busy_timeout(std::time::Duration::from_secs(5))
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
    rebuild_error_registry_conn(&mut conn).await?;
    stamp_schema_generation(&mut conn, SCHEMA_GENERATION).await?;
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
    // 存量库补齐新增配置键（幂等 INSERT OR IGNORE，不覆盖管理员改值）。
    seed_security_fence_settings(&mut conn).await?;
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

async fn stamp_schema_generation(
    conn: &mut sqlx::SqliteConnection,
    generation: i64,
) -> Result<(), sqlx::Error> {
    sqlx::raw_sql(&format!("PRAGMA user_version = {generation};"))
        .execute(&mut *conn)
        .await
        .map(|_| ())
}

/// 离线迁移使用的主密钥:显式配置优先;否则只读读取数据库旁已持久化的
/// `hermes-router.secret`（与启动期 `ensure_master_secret` 同源），不创建新文件
/// （`--dry-run/--status` 保持零写回）。
fn effective_master_secret(config: &Config) -> String {
    if !config.channel_secret.is_empty() {
        return config.channel_secret.clone();
    }
    crate::config::master_secret_path(&config.database_url)
        .and_then(|path| std::fs::read_to_string(path).ok())
        .map(|raw| raw.trim().to_string())
        .filter(|secret| !secret.is_empty())
        .unwrap_or_default()
}

/// 存量库沿 `UPGRADE_CHAIN` 升到当前代次:每支脚本升一代并封印,登记簿重建收尾,
/// 全程一个事务。已是当前代次则无事;链上没有它的代次 = 拒绝,不做自动修补。
pub async fn migrate_existing_database(config: &Config) -> Result<(), sqlx::Error> {
    let mut conn =
        sqlx::SqliteConnection::connect_with(&baseline_connect_options(config, false)).await?;
    let version = database_generation_on(&mut conn).await?;
    if version == SCHEMA_GENERATION {
        conn.close().await?;
        info!(generation = SCHEMA_GENERATION, "database already current");
        return Ok(());
    }
    let steps = upgrade_steps(version)?;
    let master_secret = effective_master_secret(config);
    let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
    apply_upgrade_steps(&mut tx, &steps).await?;
    seal_legacy_proxy_urls(&mut tx, &master_secret).await?;
    rebuild_error_registry_tx(&mut tx).await?;
    seed_builtin_guardrail_policies(&mut tx).await?;
    migrate_legacy_security_fence(&mut tx).await?;
    tx.commit().await?;
    conn.close().await?;
    info!(generation = SCHEMA_GENERATION, "database upgraded");
    Ok(())
}

/// `--dry-run` 专用:与真实迁移同形(`BEGIN IMMEDIATE` + 整条升级链 + 代次封印 +
/// 登记簿重建)走完后回滚,只报不写。`PRAGMA user_version` 是事务性的,回滚后库原样。
pub async fn migrate_dry_run_report(config: &Config) -> Result<Vec<String>, sqlx::Error> {
    let mut conn =
        sqlx::SqliteConnection::connect_with(&baseline_connect_options(config, false)).await?;
    let version = database_generation_on(&mut conn).await?;
    if version == SCHEMA_GENERATION {
        return Ok(Vec::new());
    }
    let steps = upgrade_steps(version)?;
    let master_secret = effective_master_secret(config);
    let mut tx = conn.begin_with("BEGIN IMMEDIATE").await?;
    apply_upgrade_steps(&mut tx, &steps).await?;
    seal_legacy_proxy_urls(&mut tx, &master_secret).await?;
    rebuild_error_registry_tx(&mut tx).await?;
    tx.rollback().await?;
    Ok(steps
        .iter()
        .map(|step| {
            format!(
                "would upgrade schema generation {} -> {}",
                step.from, step.to
            )
        })
        .collect())
}

async fn apply_upgrade_steps(
    tx: &mut sqlx::SqliteConnection,
    steps: &[UpgradeStep<'_>],
) -> Result<(), sqlx::Error> {
    for step in steps {
        sqlx::raw_sql(step.sql).execute(&mut *tx).await?;
        stamp_schema_generation(tx, step.to).await?;
    }
    Ok(())
}

/// OGANESSON_V1 T4.1(37→38 一次性收尾):把存量 `provider_instances.config`
/// 里的明文 `proxy_url` 密封进 `proxy_url_cipher`(AAD = 实例行 id)并把该键从
/// config 移除;`proxy_url_hint` 只留 scheme://host:port。幂等(已密封行跳过)。
/// 不存在需要密封的行时不要求主密钥;存在而主密钥为空 = 拒绝(绝不写明文)。
async fn seal_legacy_proxy_urls(
    tx: &mut sqlx::SqliteConnection,
    master_secret: &str,
) -> Result<(), sqlx::Error> {
    let rows: Vec<(i64, String)> = sqlx::query_as(
        "SELECT id, config FROM provider_instances \
         WHERE proxy_url_cipher IS NULL AND instr(config, '\"proxy_url\"') > 0",
    )
    .fetch_all(&mut *tx)
    .await?;
    if rows.is_empty() {
        return Ok(());
    }
    if master_secret.is_empty() {
        return Err(sqlx::Error::Protocol(
            "master key is required to seal legacy provider proxy_url values; set HERMES_ROUTER_CHANNEL_SECRET before running migrate"
                .into(),
        ));
    }
    for (id, config) in rows {
        let Ok(mut value) = serde_json::from_str::<serde_json::Value>(&config) else {
            continue;
        };
        let raw = value
            .get("proxy_url")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let Some(raw) = raw else {
            if let Some(obj) = value.as_object_mut() {
                obj.remove("proxy_url");
            }
            sqlx::query("UPDATE provider_instances SET config = ? WHERE id = ?")
                .bind(value.to_string())
                .bind(id)
                .execute(&mut *tx)
                .await?;
            continue;
        };
        let cipher =
            hermes_router_platform::crypto::instance_proxy_secret::encrypt(master_secret, id, &raw)
                .map_err(|e| sqlx::Error::Protocol(format!("seal legacy proxy_url: {e}")))?;
        let hint = hermes_core_drivers::proxy::proxy_hint(&raw);
        if let Some(obj) = value.as_object_mut() {
            obj.remove("proxy_url");
        }
        sqlx::query(
            "UPDATE provider_instances \
             SET config = ?, proxy_url_cipher = ?, proxy_url_hint = ? WHERE id = ?",
        )
        .bind(value.to_string())
        .bind(cipher)
        .bind(&hint)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    }
    Ok(())
}

/// 升级链上从 `version` 起的全部步骤;链上没有则拒绝。
fn upgrade_steps(version: i64) -> Result<Vec<UpgradeStep<'static>>, sqlx::Error> {
    let steps: Vec<UpgradeStep<'static>> = UPGRADE_CHAIN
        .iter()
        .filter(|(from, _)| *from >= version)
        .map(|(from, sql)| UpgradeStep {
            from: *from,
            to: from + 1,
            sql,
        })
        .collect();
    let complete = matches!(
        (steps.first(), steps.last()),
        (Some(first), Some(last)) if first.from == version && last.to == SCHEMA_GENERATION
    );
    if !complete {
        let supported = UPGRADE_CHAIN
            .iter()
            .map(|(from, _)| from.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        return Err(sqlx::Error::Protocol(format!(
            "unsupported schema generation {version}; this build upgrades only generations \
             {supported} -> {SCHEMA_GENERATION}"
        )));
    }
    Ok(steps)
}

struct UpgradeStep<'a> {
    from: i64,
    to: i64,
    sql: &'a str,
}

async fn database_generation_on(conn: &mut sqlx::SqliteConnection) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("PRAGMA user_version")
        .fetch_one(&mut *conn)
        .await
}

/// 存量库迁移前的代次读数(`hermes-router migrate --status`)。
pub async fn database_generation(config: &Config) -> Result<i64, sqlx::Error> {
    let mut conn =
        sqlx::SqliteConnection::connect_with(&baseline_connect_options(config, false)).await?;
    let version = database_generation_on(&mut conn).await?;
    conn.close().await?;
    Ok(version)
}

/// `hermes-router migrate --status`：只读代次读数。
pub async fn migration_status(config: &Config) -> Result<String, sqlx::Error> {
    let generation = database_generation(config).await?;
    Ok(format!(
        "database generation: {generation}\nbinary generation:   {SCHEMA_GENERATION}"
    ))
}

/// 代码派生种子(每启幂等重播;原 run_migrations 尾段原样迁移)。
/// 安全围栏默认配置幂等补齐（只插入缺失键，不覆盖管理员已有配置）。
/// 旧全局 Security fence 的实例布尔与规则迁移为实例绑定 core-safety 策略。
async fn migrate_legacy_security_fence(
    conn: &mut sqlx::SqliteConnection,
) -> Result<(), sqlx::Error> {
    let enabled: Option<String> = sqlx::query_scalar(
        "SELECT value FROM system_settings WHERE key = 'security_fence_enabled'",
    )
    .fetch_optional(&mut *conn)
    .await?;
    if enabled.as_deref() != Some("true") {
        return Ok(());
    }
    sqlx::query(
        "INSERT OR IGNORE INTO provider_instance_guardrail_policies (provider_instance_id, policy_id) \
         SELECT pi.id, gp.id FROM provider_instances pi \
         JOIN guardrail_policies gp ON gp.policy_key = 'core-safety' \
         WHERE json_valid(pi.config) AND COALESCE(json_extract(pi.config, '$.security_fence'), 0) = 1",
    )
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        "UPDATE provider_instances SET config = json_remove(config, '$.security_fence') \
         WHERE json_valid(config) AND json_extract(config, '$.security_fence') IS NOT NULL",
    )
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// 内置护栏策略只由初始化/迁移写入（幂等，不覆盖管理员自定义副本）。
async fn seed_builtin_guardrail_policies(
    conn: &mut sqlx::SqliteConnection,
) -> Result<(), sqlx::Error> {
    let now = hermes_core_primitives::time::now_epoch();
    let names = [
        (
            "core-safety",
            "Core safety",
            "Baseline harmful, illegal and agent-safety policy",
        ),
        (
            "strict-compliance",
            "Strict compliance",
            "Strict block policy across all risk categories",
        ),
        (
            "minor-protection",
            "Minor protection",
            "Child safety and minor protection policy",
        ),
        (
            "developer-assistant",
            "Developer assistant",
            "Prompt injection, exfiltration, tool abuse and distillation guard",
        ),
        (
            "monitor-only",
            "Monitor only",
            "Audit every selected category without blocking",
        ),
    ];
    for (key, name, description) in names {
        let Some(spec) = hermes_core_guardrail::builtin_policy_spec(key) else {
            continue;
        };
        let json = serde_json::to_string(&spec).unwrap_or_else(|_| "{}".to_string());
        sqlx::query(
            "INSERT INTO guardrail_policies (policy_key, name, description, builtin, config_json, revision, created_at, updated_at) \
             VALUES (?, ?, ?, 1, ?, 1, ?, ?) ON CONFLICT(policy_key) DO NOTHING",
        )
        .bind(key)
        .bind(name)
        .bind(description)
        .bind(json)
        .bind(now)
        .bind(now)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

async fn seed_security_fence_settings(
    conn: &mut sqlx::SqliteConnection,
) -> Result<(), sqlx::Error> {
    let rules = serde_json::to_string(&hermes_core_drivers::fence::default_rules())
        .unwrap_or_else(|_| "[]".to_string());
    let entries: [(&str, String); 8] = [
        (
            crate::db::settings::KEY_SECURITY_FENCE_ENABLED,
            crate::db::settings::SECURITY_FENCE_ENABLED_DEFAULT.to_string(),
        ),
        (
            crate::db::settings::KEY_SECURITY_FENCE_MALWARE,
            crate::db::settings::SECURITY_FENCE_RULE_GROUP_DEFAULT.to_string(),
        ),
        (
            crate::db::settings::KEY_SECURITY_FENCE_FRAUD_ABUSE,
            crate::db::settings::SECURITY_FENCE_RULE_GROUP_DEFAULT.to_string(),
        ),
        (
            crate::db::settings::KEY_SECURITY_FENCE_PROHIBITED_MATERIAL,
            crate::db::settings::SECURITY_FENCE_RULE_GROUP_DEFAULT.to_string(),
        ),
        (
            crate::db::settings::KEY_SECURITY_FENCE_DEFENSIVE_EXEMPT,
            crate::db::settings::SECURITY_FENCE_DEFENSIVE_EXEMPT_DEFAULT.to_string(),
        ),
        (crate::db::settings::KEY_SECURITY_FENCE_RULES, rules),
        (
            crate::db::settings::KEY_SECURITY_FENCE_TEMPLATE_ZH,
            hermes_core_drivers::fence::DEFAULT_TEMPLATE_ZH.to_string(),
        ),
        (
            crate::db::settings::KEY_SECURITY_FENCE_TEMPLATE_EN,
            hermes_core_drivers::fence::DEFAULT_TEMPLATE_EN.to_string(),
        ),
    ];
    let now = hermes_core_primitives::time::now_epoch();
    for (key, value) in entries {
        sqlx::query(
            "INSERT OR IGNORE INTO system_settings (key, value, updated_at) VALUES (?, ?, ?)",
        )
        .bind(key)
        .bind(value)
        .bind(now)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

async fn run_startup_seeds(conn: &mut sqlx::SqliteConnection) -> Result<(), sqlx::Error> {
    let conn = &mut *conn;
    seed_builtin_guardrail_policies(conn).await?;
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
    // FENCE_V2/PASSIVE:安全围栏完整默认配置种子（管理员可全部改写）。
    seed_security_fence_settings(conn).await?;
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
