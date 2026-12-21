//! hermes-router 独立网关服务(BP §12.3:单体部署,后端托管 API 与前端静态文件)。
//!
//! 用法示例:
//! ```text
//! hermes-router --db hermes-router.db --config config.json --bind 0.0.0.0 --port 8080
//! ```
//!
//! **YTTERBIUM_V1 D2(业主令②):无运维提权子命令** —— 管理员 = 首个注册用户,
//! 离线提权通道(`promote-admin`)已退役(能直连 DB 的运维方可自行手改 SQL)。
//! 优先级:命令行参数 > 环境变量 > 配置文件 > 默认值。

use clap::{Parser, Subcommand};
use hermes_router_bootstrap::HermesRouterContext;
use hermes_router_gateway::config::Config;

/// UNQUADBIUM_V1 令③:一次性数据库迁移子命令(部署时手动执行;运行期零迁移)。
#[derive(Subcommand, Debug)]
enum Command {
    /// 初始化/升级数据库：空库应用基线 schema 与种子；存量库沿升级链
    /// （35→36→37）一次性升级并封印代次。`--dry-run` 只读预演升级；`--status` 只读打印
    /// 当前代次（两者互斥）。退出码 0 = 成功，101 = 不支持/IO 失败。
    Migrate {
        /// 只报不写：事务内预演升级并回滚，存量文件零写回。
        #[arg(long)]
        dry_run: bool,
        /// 只读打印数据库代次与二进制代次，不改库。
        #[arg(long)]
        status: bool,
    },
    /// 在服务停止后应用已上传的待恢复数据库。
    Restore,
    /// 显式执行一次数据保留期清理（由外部调度器调用；服务本身无定时器）。
    Retention,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LogMode {
    Stdout,
    File,
    Both,
}

/// OGANESSON_V1 T5.1:`HERMES_ROUTER_LOG_RETAIN_DAYS`(缺省 14,1–90)—— 启动时按
/// 文件修改时间清理每日滚动日志(纯启动期一次性动作,不起后台定时器)。
fn log_file_expired(
    modified: std::time::SystemTime,
    now: std::time::SystemTime,
    retain_days: u64,
) -> bool {
    now.duration_since(modified)
        .map(|age| age.as_secs() > retain_days.saturating_mul(86_400))
        .unwrap_or(false)
}

fn prune_log_files(dir: &str, retain_days: u64, now: std::time::SystemTime) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name.starts_with("hermes-router.log.") {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        let Ok(modified) = meta.modified() else {
            continue;
        };
        if log_file_expired(modified, now, retain_days) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Validate the log destination. A file destination without a log directory is
/// a configuration error, not a silent fallback to stdout.
fn parse_log_mode(raw: Option<&str>, has_dir: bool) -> Result<LogMode, String> {
    let normalized = raw.map(|v| v.trim().to_ascii_lowercase());
    let mode = match normalized.as_deref().filter(|v| !v.is_empty()) {
        None => {
            return Ok(if has_dir {
                LogMode::Both
            } else {
                LogMode::Stdout
            })
        }
        Some("stdout") => LogMode::Stdout,
        Some("file") => LogMode::File,
        Some("both") => LogMode::Both,
        Some(other) => {
            return Err(format!(
                "invalid HERMES_ROUTER_LOG_MODE '{other}' (expected stdout|file|both)"
            ))
        }
    };
    if mode != LogMode::Stdout && !has_dir {
        return Err(format!(
            "HERMES_ROUTER_LOG_MODE={mode:?} requires HERMES_ROUTER_LOG_DIR"
        ));
    }
    Ok(mode)
}

/// LOG_MODE=both 的双写汇:stdout 给 `docker logs`/终端,文件给持久卷。
struct TeeWriter {
    file: tracing_appender::non_blocking::NonBlocking,
}

impl std::io::Write for TeeWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        std::io::stdout().write_all(buf)?;
        self.file.write_all(buf)?;
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        std::io::stdout().flush()?;
        self.file.flush()
    }
}

#[derive(Clone)]
struct TeeMakeWriter {
    file: tracing_appender::non_blocking::NonBlocking,
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for TeeMakeWriter {
    type Writer = TeeWriter;
    fn make_writer(&'a self) -> Self::Writer {
        TeeWriter {
            file: self.file.clone(),
        }
    }
}

#[derive(Parser, Debug)]
#[command(
    name = "hermes-router",
    version,
    about = "hermes-router AI API gateway server"
)]
struct Args {
    /// SQLite 数据库路径(覆盖 $DATABASE_URL)
    #[arg(long, global = true)]
    db: Option<String>,
    /// 本地配置文件(密钥/管理员;环境变量与命令行可覆盖)
    #[arg(long, global = true)]
    config: Option<String>,
    /// 监听地址(覆盖 $BIND_ADDR)
    #[arg(long)]
    bind: Option<String>,
    /// 监听端口(覆盖 $PORT)
    #[arg(long)]
    port: Option<u16>,
    /// 部署对外基址(HARMONY_V1 D7;覆盖 $HERMES_ROUTER_PUBLIC_BASE_URL;
    /// OAuth redirect_uri 派生,空 = 不携带)
    #[arg(long)]
    public_base_url: Option<String>,
    /// 控制台/前端对外基址(OGANESSON_V1 T2.3;覆盖
    /// $HERMES_ROUTER_CONSOLE_BASE_URL;OAuth 回调与支付 return_url 指向它)
    #[arg(long)]
    console_base_url: Option<String>,
    /// 受信代理 CIDR(PRISM_V1 D8;可多次传入,追加于 env/文件解析结果之后;
    /// 真实 IP 解析信任边界)
    #[arg(long = "trusted-proxy")]
    trusted_proxies: Vec<String>,
    #[command(subcommand)]
    command: Option<Command>,
}

// UNTRIBIUM_V1 F1:全局分配器 = mimalloc(musl 静态部署下 mallocng 棘轮化是
// RSS 单调爬升的主放大器;详见 历史任务书)。
// WO-146 C-T7:heap_profiling feature 下换装 dhat::Alloc(剖析态分配器,包系统
// malloc,按分配点记栈;优雅停机时 Profiler Drop 落 dhat-heap.json 栈报告)——
// 缺省构建零变化。
#[cfg(not(feature = "heap_profiling"))]
#[global_allocator]
static GLOBAL_ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

#[cfg(feature = "heap_profiling")]
#[global_allocator]
static GLOBAL_ALLOCATOR: dhat::Alloc = dhat::Alloc;

#[tokio::main]
async fn main() {
    // WO-146 C-T7:剖析器须覆盖整个 main 生命周期;优雅停机(SIGTERM/ctrl-c 排水
    // 后正常返回)触发 Drop 落 dhat-heap.json。std::process::exit 路径不运行析构
    // ⇒ 剖析跑批必须走优雅停机。
    #[cfg(feature = "heap_profiling")]
    let _dhat_profiler = dhat::Profiler::new_heap();
    // POLONIUM_V1 D7a(第七十二次业主令⑤ / 审计 CR-01):**进程级 panic hook**。
    //
    // 事故教训(2026-10-16 NAS):进程存活但服务不可达的那次事后无法归因 —— 全仓
    // 无 hook,panic 只静默断连,容器 `restart: unless-stopped` 又把它变成自愈成环
    // (`/health` 静态串照旧 PASS)。hook 本体住 `hermes-router-platform::metrics`
    // (日志 + `hermes_router_panics_total`),此处只装一次。
    hermes_router_gateway::platform_metrics::install_panic_hook();
    let args = Args::parse();
    dotenvy::dotenv().ok();
    // TUNGSTEN_V1 D14 / LOG_MODE_V1:
    // * `HERMES_ROUTER_LOG_FORMAT=json` → 结构化 JSON 行;缺省文本。
    // * `HERMES_ROUTER_LOG_DIR=<dir>` → 按日滚动文件(保留期见
    //   `HERMES_ROUTER_LOG_RETAIN_DAYS`,默认 14 天;启动时清理过期文件)。
    // * `HERMES_ROUTER_LOG_MODE=stdout|file|both` → 输出目的地。缺省:设置
    //   LOG_DIR 时为 both(容器内 `docker logs` 仍可见),否则 stdout。
    let log_format_json = std::env::var("HERMES_ROUTER_LOG_FORMAT")
        .map(|v| v.trim().eq_ignore_ascii_case("json"))
        .unwrap_or(false);
    let log_dir = std::env::var("HERMES_ROUTER_LOG_DIR")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty());
    if let Some(dir) = &log_dir {
        let retain = std::env::var("HERMES_ROUTER_LOG_RETAIN_DAYS")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .unwrap_or(14)
            .clamp(1, 90);
        prune_log_files(dir, retain, std::time::SystemTime::now());
    }
    let log_mode_raw = std::env::var("HERMES_ROUTER_LOG_MODE").ok();
    let log_mode = match parse_log_mode(log_mode_raw.as_deref(), log_dir.is_some()) {
        Ok(mode) => mode,
        Err(message) => {
            eprintln!("{message}; refusing to start");
            std::process::exit(2);
        }
    };
    let env_filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    // WorkerGuard 须由 main 持有至退出(非阻塞 appender 的冲刷保障)。
    let _log_guard = match (log_mode, &log_dir) {
        (LogMode::Stdout, _) => {
            if log_format_json {
                tracing_subscriber::fmt()
                    .with_env_filter(env_filter)
                    .json()
                    .init();
            } else {
                tracing_subscriber::fmt().with_env_filter(env_filter).init();
            }
            None
        }
        (LogMode::File, Some(dir)) => {
            let appender = tracing_appender::rolling::daily(dir, "hermes-router.log");
            let (writer, guard) = tracing_appender::non_blocking(appender);
            if log_format_json {
                tracing_subscriber::fmt()
                    .with_env_filter(env_filter)
                    .json()
                    .with_writer(writer)
                    .with_ansi(false)
                    .init();
            } else {
                tracing_subscriber::fmt()
                    .with_env_filter(env_filter)
                    .with_writer(writer)
                    .with_ansi(false)
                    .init();
            }
            Some(guard)
        }
        (LogMode::Both, Some(dir)) => {
            let appender = tracing_appender::rolling::daily(dir, "hermes-router.log");
            let (file, guard) = tracing_appender::non_blocking(appender);
            let writer = TeeMakeWriter { file };
            if log_format_json {
                tracing_subscriber::fmt()
                    .with_env_filter(env_filter)
                    .json()
                    .with_writer(writer)
                    .with_ansi(false)
                    .init();
            } else {
                tracing_subscriber::fmt()
                    .with_env_filter(env_filter)
                    .with_writer(writer)
                    .with_ansi(false)
                    .init();
            }
            Some(guard)
        }
        (LogMode::File | LogMode::Both, None) => unreachable!("validated above"),
    };

    let config = Config::load_with_file(args.config.as_deref().map(std::path::Path::new));
    let config = Config {
        bind_addr: args.bind.unwrap_or_else(|| config.bind_addr.clone()),
        port: args.port.unwrap_or(config.port),
        // HARMONY_V1 D7:CLI 覆盖对外基址(缺省保留 env/文件解析结果)
        public_base_url: args.public_base_url.or(config.public_base_url.clone()),
        // OGANESSON_V1 T2.3:CLI 覆盖控制台基址(缺省保留 env 解析结果)
        console_base_url: args.console_base_url.or(config.console_base_url.clone()),
        // PRISM_V1 D8:CLI 追加受信代理 CIDR(与 env/文件合并)
        trusted_proxies: {
            let mut list = config.trusted_proxies.clone();
            list.extend(args.trusted_proxies);
            list
        },
        ..config
    };
    let db_path = args.db.unwrap_or_else(|| config.database_url.clone());

    if matches!(args.command, Some(Command::Retention)) {
        let cfg = Config {
            database_url: db_path.clone(),
            ..config.clone()
        };
        if !std::path::Path::new(&db_path).exists() {
            eprintln!("database `{db_path}` not found; run `hermes-router migrate` first");
            std::process::exit(101);
        }
        match hermes_router_gateway::db_init::init_pool(&cfg).await {
            Ok(pool) => match hermes_router_gateway::db::retention::run(
                &pool,
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0),
            )
            .await
            {
                Ok(report) => {
                    let total: u64 = report.iter().map(|(_, n)| *n).sum();
                    for (table, n) in report {
                        println!("{table}: {n}");
                    }
                    println!("purged {total} rows");
                }
                Err(e) => {
                    tracing::error!(error = %e, "retention failed; exiting 101");
                    std::process::exit(101);
                }
            },
            Err(e) => {
                tracing::error!(error = %e, "failed to open database");
                std::process::exit(101);
            }
        }
        return;
    }

    // 离线恢复：服务停服后由操作者显式执行；运行中的服务不在启动期接管。
    if matches!(args.command, Some(Command::Restore)) {
        let _lease = match hermes_router_bootstrap::db_lease::DbLease::acquire(&db_path) {
            Ok(lease) => lease,
            Err(e) => {
                tracing::error!(error = %e, "restore refused: database is in use");
                std::process::exit(101);
            }
        };
        match hermes_router_gateway::api::platform::ops::apply_pending_restore(&db_path).await {
            Ok(Some(message)) => println!("{message}"),
            Ok(None) => println!("no pending restore staged"),
            Err(e) => {
                tracing::error!(error = %e, "restore failed; exiting 101");
                std::process::exit(101);
            }
        }
        return;
    }

    // UNQUADBIUM_V1 令③:部署时一次性手动迁移入口(空库建基线 / 存量库对账收编)。
    // MIGRATION_LEDGER_V1:--dry-run/--status 只读路径优先处理(零写回)。
    if let Some(Command::Migrate { dry_run, status }) = args.command {
        let migrate_cfg = Config {
            database_url: db_path.clone(),
            ..config.clone()
        };
        if dry_run && status {
            eprintln!("--dry-run and --status are mutually exclusive");
            std::process::exit(2);
        }
        if status {
            match hermes_router_gateway::db_init::migration_status(&migrate_cfg).await {
                Ok(report) => {
                    println!("{report}");
                    return;
                }
                Err(e) => {
                    tracing::error!(error = %e, "migrate --status failed; exiting 101");
                    std::process::exit(101);
                }
            }
        }
        if dry_run {
            match hermes_router_gateway::db_init::migrate_dry_run_report(&migrate_cfg).await {
                Ok(diffs) if diffs.is_empty() => {
                    println!("dry-run: clean (parity holds after preview upgrades)");
                    return;
                }
                Ok(diffs) => {
                    println!("dry-run: {} diff(s) after preview upgrades:", diffs.len());
                    for d in &diffs {
                        println!("  {d}");
                    }
                    return;
                }
                Err(e) => {
                    tracing::error!(error = %e, "migrate --dry-run failed; exiting 101");
                    std::process::exit(101);
                }
            }
        }
        let fresh = !std::path::Path::new(&db_path).exists();
        let result = if fresh {
            hermes_router_gateway::db_init::init_fresh_database(&migrate_cfg)
                .await
                .map(|_| {
                    format!(
                        "fresh baseline schema applied (generation {})",
                        hermes_router_gateway::db_init::SCHEMA_GENERATION
                    )
                })
        } else {
            hermes_router_gateway::db_init::migrate_existing_database(&migrate_cfg)
                .await
                .map(|_| {
                    "existing database adopted onto schema baseline (parity verified)".to_string()
                })
        };
        match result {
            Ok(msg) => {
                println!("{msg}");
                tracing::info!(db = %db_path, "{msg}");
            }
            Err(e) => {
                tracing::error!(error = %e, "migrate failed; exiting 101");
                std::process::exit(101);
            }
        }
        return;
    }

    let ctx = match HermesRouterContext::new(&db_path, config).await {
        Ok(ctx) => ctx,
        Err(e) => {
            // NEPTUNIUM_V1 D10a(业主令⑧ / 审计 S-01):bootstrap 失败**显式**退出,
            // 不再 panic —— 单实例租约取不到(同库已有存活写者)与迁移/种子失败
            // 同走此路:ERROR 日志 + 退出码 101(「启动/服务层致命错」,语义见
            // deploy/README)。第二写者由此在**启动期**可判,而不是运行期偶发
            // `database is locked`。
            tracing::error!(error = %e, "failed to bootstrap; exiting 101");
            std::process::exit(101);
        }
    };
    // 纯被动服务：不在启动时创建任何常驻 worker 或定时器。

    let addr = format!(
        "{}:{}",
        ctx.state.platform.config.bind_addr, ctx.state.platform.config.port
    );
    let shutdown_signal = async {
        #[cfg(unix)]
        {
            let mut term =
                tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
                    .expect("failed to listen for SIGTERM");
            tokio::select! {
                _ = term.recv() => {}
                result = tokio::signal::ctrl_c() => { result.expect("failed to listen for ctrl-c"); }
            }
        }
        #[cfg(not(unix))]
        tokio::signal::ctrl_c()
            .await
            .expect("failed to listen for ctrl-c");
    };

    if let Err(e) = ctx.serve(&addr, shutdown_signal).await {
        // POLONIUM_V1 D6c(令⑤ / 审计 CR-02):**不再 panic 退出** ——
        // panic 路径会把「accept 层致命错」变成无栈可查的进程消失;改为结构化
        // ERROR + 显式退出码 101(编排侧可判:101 = 启动/服务层致命错,
        // 137 = OOM/SIGKILL,143 = SIGTERM),退出码语义见 deploy/README。
        tracing::error!(error = %e, "serve loop terminated with a fatal error; exiting 101");
        std::process::exit(101);
    }
}

#[cfg(test)]
mod log_mode_tests {
    use super::{log_file_expired, parse_log_mode, LogMode};
    use std::time::{Duration, SystemTime};

    #[test]
    fn log_retention_boundary() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(100 * 86_400);
        let fresh = now - Duration::from_secs(13 * 86_400);
        let old = now - Duration::from_secs(15 * 86_400);
        assert!(!log_file_expired(fresh, now, 14));
        assert!(log_file_expired(old, now, 14));
        // 未来时间(时钟回拨)不视为过期
        assert!(!log_file_expired(now + Duration::from_secs(60), now, 1));
    }

    #[test]
    fn defaults_follow_log_dir_presence() {
        assert_eq!(parse_log_mode(None, false).unwrap(), LogMode::Stdout);
        assert_eq!(parse_log_mode(None, true).unwrap(), LogMode::Both);
    }

    #[test]
    fn explicit_modes_and_invalid_values() {
        assert_eq!(
            parse_log_mode(Some("STDOUT"), true).unwrap(),
            LogMode::Stdout
        );
        assert_eq!(parse_log_mode(Some("file"), true).unwrap(), LogMode::File);
        assert_eq!(parse_log_mode(Some(" both "), true).unwrap(), LogMode::Both);
        assert!(parse_log_mode(Some("file"), false).is_err());
        assert!(parse_log_mode(Some("syslog"), true).is_err());
    }
}
