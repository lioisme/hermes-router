//! 维护任务注册表(PLATINUM_V1 D13):各域声明「名称 + 频率 + 闭包」,
//! 调度器只持双闸节奏(60s 高频 / 3600s 低频)与**域无感的编排** ——
//! 新域接入 = 注册一列,不再改调度中心(bootstrap 中心文件禁新增域表 SQL
//! 字面量,PL-17)。
//!
//! 行为契约:任务集、执行序(注册序 = 历史编排序)、日志语义与节奏与
//! 重构前逐字节等价(纯结构化迁移,零行为变更)。

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicU32, Ordering};

use hermes_router_gateway::{db_init, AppState};

type TaskFuture<'a> = Pin<Box<dyn Future<Output = ()> + Send + 'a>>;
type TaskFn = for<'a> fn(&'a AppState) -> TaskFuture<'a>;

/// 单条维护任务(域自带全部知识;调度器零域感知)。
pub struct MaintenanceTask {
    /// 日志/诊断名
    pub name: &'static str,
    /// true = 60s 高频闸,false = 3600s 低频闸
    pub high_frequency: bool,
    /// WO-123 N-4:独占道 —— 自带串行 HTTP 出站的任务(如 payment_reconcile
    /// 最坏 100 候选 × 10s 请求超时)与同闸任务**并行**跑自己的 ticker,
    /// 不再串行阻塞限流清扫/账号同步等轻任务。
    pub exclusive: bool,
    run: TaskFn,
}

impl MaintenanceTask {
    pub async fn execute(&self, state: &AppState) {
        (self.run)(state).await;
    }
}

macro_rules! task {
    ($name:literal, $high:literal, $body:expr) => {
        task!($name, $high, false, $body)
    };
    ($name:literal, $high:literal, $exclusive:literal, $body:expr) => {
        MaintenanceTask {
            name: $name,
            high_frequency: $high,
            exclusive: $exclusive,
            run: |state| {
                Box::pin(async move {
                    let state = state;
                    $body(state).await
                })
            },
        }
    };
}

/// ─── 高频闸(60s)任务闭包(域知识内聚;原 spawn_maintenance 内联体平移)───
async fn sweep_rate_limiters(state: &AppState) {
    state.sweep_rate_limiters().await;
    // UNTRIBIUM_V1 F8:进程内结构驻留采样(与限流清扫同闸;渲染即真相)。
    // 治理判据:任一序列在零负载下单调上涨 = 驻留缺陷,可定位到具体结构。
    state.business.metrics.set_memory_gauges(
        state.platform.auth.cache.users_len() as i64,
        state.platform.auth.cache.keys_len() as i64,
        state.business.rates.auth.keys_len() as i64,
        state.business.rates.auth.entries_len() as i64,
        state.business.decision_sink.buffered() as i64,
    );
}

/// UNTRIQUADIUM_V1 S7:分配器视角内存观测(每 60s 一行;目标 = hermes-router::allocator)。
/// mi_process_info 给出 mimalloc 的当前/峰值 RSS 与 commit —— 与 /proc VmRSS 对照
/// 可区分「活集增长」(current 与 peak 同涨)与「保留页」(peak 涨而 current 回落)。
async fn allocator_stats(_state: &AppState) {
    // H7.2:默认只按需开启(`HERMES_ROUTER_ALLOC_STATS=1`),空闲期零日志/零分配器查询。
    if std::env::var_os("HERMES_ROUTER_ALLOC_STATS").is_none() {
        return;
    }
    let (
        mut elapsed,
        mut user,
        mut system,
        mut cur_rss,
        mut peak_rss,
        mut cur_commit,
        mut peak_commit,
        mut faults,
    ) = (
        0usize, 0usize, 0usize, 0usize, 0usize, 0usize, 0usize, 0usize,
    );
    // 全局分配器 = hermes-router 侧 mimalloc;符号随最终二进制链接,此处直呼安全。
    unsafe {
        libmimalloc_sys::mi_process_info(
            &mut elapsed,
            &mut user,
            &mut system,
            &mut cur_rss,
            &mut peak_rss,
            &mut cur_commit,
            &mut peak_commit,
            &mut faults,
        );
    }
    tracing::info!(
        target: "hermes-router::allocator",
        elapsed_s = elapsed / 1000,
        cur_rss_kb = cur_rss / 1024,
        peak_rss_kb = peak_rss / 1024,
        cur_commit_kb = cur_commit / 1024,
        peak_commit_kb = peak_commit / 1024,
        page_faults = faults,
        "allocator stats"
    );
    // 详细统计每 10 个 tick(≈10min)一条:含各 heap 的 allocated/committed/page 数,
    // 用于把「commit 增长」归因到具体尺寸类/arena(内存治理取证面)。
    const DUMP_EVERY_TICKS: usize = 10;
    static TICK: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    static DUMP_BUF: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
    if !TICK
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        .is_multiple_of(DUMP_EVERY_TICKS)
    {
        return;
    }
    unsafe extern "C" fn stats_sink(msg: *const u8, _arg: *mut std::ffi::c_void) {
        if msg.is_null() {
            return;
        }
        let line = unsafe { std::ffi::CStr::from_ptr(msg.cast()) };
        if let Ok(s) = line.to_str() {
            DUMP_BUF.lock().expect("stats buf poisoned").push_str(s);
        }
    }
    DUMP_BUF.lock().expect("stats buf poisoned").clear();
    unsafe {
        // 回调形参是 libmimalloc_sys 的 `c_char`，其符号性随目标平台变化
        // (macOS = i8, Windows/ARM = u8)。函数体只读字节，故用 crate 自己的
        // `mi_output_fun` 类型做一次同形函数指针转换，避免手写 c_char 猜错。
        let sink: libmimalloc_sys::mi_output_fun = std::mem::transmute(Some(
            stats_sink as unsafe extern "C" fn(*const u8, *mut std::ffi::c_void),
        ));
        libmimalloc_sys::mi_stats_print_out(sink, std::ptr::null_mut());
    }
    let dump = std::mem::take(&mut *DUMP_BUF.lock().expect("stats buf poisoned"));
    // 单行压缩(去空行/首尾空白)便于 json 日志采集与 grep 归因。
    let compact = dump
        .split('\n')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" | ");
    tracing::info!(target: "hermes-router::allocator", dump = %compact, "mimalloc detailed stats");
}

/// HYDRARGYUM_V1 D5(第七十次业主令① / 审计 V-006):账号禁用窗缓存同步。
///
/// 两步同闸(顺序即语义):① 到期行标 resolved(自动解除 = 零人工);
/// ② 用生效行整表重灌进程内缓存(DB 为准 ⇒ 重启/多写者都不再让缓存说谎)。
async fn sync_account_blocks(state: &AppState) {
    // H7.2:高频闸 60s,但账号窗只需 300s 级新鲜度 —— 每 5 tick 跑一次。
    static TICKS: AtomicU32 = AtomicU32::new(0);
    if !TICKS.fetch_add(1, Ordering::Relaxed).is_multiple_of(5) {
        return;
    }
    match state.resolve_expired_account_blocks().await {
        Ok(n) if n > 0 => tracing::info!(resolved = n, "expired account blocks auto-resolved"),
        Ok(_) => {}
        Err(e) => tracing::error!(error = %e, "account block expiry sweep failed"),
    }
    state.sync_account_blocks().await;
}

/// TELLURIUM_V1:冷却 TTL 到期的凭证/上游模型回 active(连续计数保留,
/// 下一次失败仍按冷却次数升级)。读路径已按 `cooldown_until` 放行;本闸只
/// 把库里残留的 cooling 行收敛,保证管理端看到的不是过期状态。
async fn sweep_entity_health(state: &AppState) {
    static TICKS: AtomicU32 = AtomicU32::new(0);
    if !TICKS.fetch_add(1, Ordering::Relaxed).is_multiple_of(5) {
        return;
    }
    let now = hermes_core_primitives::time::now_epoch();
    if let Err(e) = hermes_router_gateway::db::provider_credential_health::sweep_expired(
        &state.platform.pool,
        now,
    )
    .await
    {
        tracing::error!(error = %e, "credential health sweep failed");
    }
    if let Err(e) = hermes_router_gateway::db::virtual_model_route_health::sweep_expired(
        &state.platform.pool,
        now,
    )
    .await
    {
        tracing::error!(error = %e, "route health sweep failed");
    }
}

async fn purge_oauth_states(state: &AppState) {
    // PALLADIUM_V1 D10b(V86)+ TUNGSTEN_V1 D4:身份域 OAuth 在途
    // state 落表后同闸清扫过期行(防表按发起次数单调增长)
    match hermes_router_account::session_guard::purge_expired_oauth_states(
        &state.platform.pool,
        hermes_core_primitives::time::now_epoch(),
    )
    .await
    {
        Ok(n) if n > 0 => tracing::debug!(purged = n, "expired oauth state rows purged"),
        Ok(_) => {}
        Err(e) => tracing::error!(error = %e, "oauth state purge failed"),
    }
}

async fn sweep_upstream_oauth(state: &AppState) {
    // RADON_V1 D7:到期前 300s 内的 OAuth 凭据自动续期(失败只告警;
    // 真过期行由 list_active 的到期闸排除出轮询)。
    hermes_router_gateway::api::upstream_oauth::sweep_expiring_oauth(&state.business).await;
}

async fn purge_upstream_flows(state: &AppState) {
    // RADON_V1 D7:在途授权流 TTL 清扫(防表按发起次数单调增长)。
    match hermes_router_gateway::db::upstream_flows::purge_expired(
        &state.platform.pool,
        hermes_core_primitives::time::now_epoch(),
    )
    .await
    {
        Ok(n) if n > 0 => tracing::debug!(purged = n, "expired upstream oauth flows purged"),
        Ok(_) => {}
        Err(e) => tracing::error!(error = %e, "upstream oauth flow purge failed"),
    }
}

async fn purge_login_throttle(state: &AppState) {
    // IRIDIUM_V1 D1.6(IR-A05/IR-A21):登录失败计数 24h 滚动窗外的行删除
    // (旧形 fail_count 永不衰减 ⇒ 历史计数让用户此后输错一次即锁 600s)。
    match hermes_router_account::session_guard::purge_expired_login_throttle(
        &state.platform.pool,
        hermes_core_primitives::time::now_epoch(),
    )
    .await
    {
        Ok(n) if n > 0 => tracing::debug!(purged = n, "expired login throttle rows purged"),
        Ok(_) => {}
        Err(e) => tracing::error!(error = %e, "login throttle purge failed"),
    }
}

/// ─── 低频闸(3600s)任务闭包 ────────────────────────────────────────────────
async fn wal_checkpoint(state: &AppState) {
    match db_init::checkpoint_wal(&state.platform.pool, 64 * 1024 * 1024).await {
        Ok((_, truncated)) if truncated => {
            tracing::info!("WAL exceeded 64MB; truncated after checkpoint")
        }
        Err(e) => tracing::error!(error = %e, "wal checkpoint failed"),
        _ => {}
    }
}

async fn quick_check(state: &AppState) {
    // H7.2:低频闸 1h,全库 quick_check 只需每日一次(每 24 tick;首 tick 即跑)。
    static TICKS: AtomicU32 = AtomicU32::new(0);
    if !TICKS.fetch_add(1, Ordering::Relaxed).is_multiple_of(24) {
        return;
    }
    if !db_init::quick_check(&state.platform.pool).await {
        tracing::error!("PRAGMA quick_check failed: database integrity issue");
    }
}

async fn purge_idempotency_keys(state: &AppState) {
    // STACK_V1 S1.3:Idempotency-Key 24h 过期清理(键重放窗口外
    // 行删除;失败仅告警,不阻断其余维护)
    match hermes_router_gateway::db::idempotency::purge_expired(
        &state.platform.pool,
        hermes_router_gateway::db::now_epoch(),
    )
    .await
    {
        Ok(0) => {}
        Ok(n) => tracing::debug!(purged = n, "expired idempotency keys purged"),
        Err(e) => tracing::error!(error = %e, "idempotency key purge failed"),
    }
}

/// DATA_RETENTION_V1:可配置 TTL 释放 —— 安全审计(auth/admin events、
/// routing decisions、debug captures)与营销/运营数据(公告、验证码、
/// 邀请码、额度卡、视频任务、冻结终态、支付尝试)统一归口。每表保留期
/// 由 `HERMES_ROUTER_RETENTION_*_DAYS` 控制(默认/上下限见 retention.rs)。
async fn data_retention(state: &AppState) {
    let now = hermes_core_primitives::time::now_epoch();
    match hermes_router_gateway::db::retention::run(&state.platform.pool, now).await {
        Ok(report) => {
            let purged: u64 = report.iter().map(|(_, n)| *n).sum();
            if purged > 0 {
                tracing::info!(purged, "data retention sweep completed");
            }
        }
        Err(e) => tracing::error!(error = %e, "data retention sweep failed"),
    }
}

/// 邮件 outbox 终态清理(TERRA_V1 D8-4:小时级维护归口注册表)。
/// 双形态分工在册:**投递**走 5s 专属 worker(发码延迟直接影响用户流程,
/// 60s 闸不可接受 ⇒ `lib.rs::spawn_mail_outbox_worker` 保留并登记理由);
/// **清理**是纯周期运维,与幂等键过期同闸同轨,故收编于此。
async fn purge_mail_outbox(state: &AppState) {
    let now = hermes_core_primitives::time::now_epoch();
    match hermes_router_account::mail_outbox::purge_terminal(
        &state.platform.pool,
        now,
        hermes_router_account::mail_outbox::TERMINAL_RETAIN_SECS,
    )
    .await
    {
        Ok(0) => {}
        Ok(n) => tracing::debug!(purged = n, "mail outbox terminal rows purged"),
        Err(e) => tracing::error!(error = %e, "mail outbox purge failed"),
    }
}

/// UNTRIHEXIUM_V1(134次令⑪):冻结 TTL 到期回收 —— 「不会出现一笔资金长期
/// 被冻结」的根。挂高频闸:到期行占着用户可用额,回收时效与支付对账同级;
/// POLONIUM D8e 退役的同名任务随令⑪复活(语义 = 虚拟预留回收,非资金搬运)。
async fn wallet_hold_expiry(state: &AppState) {
    let now = hermes_core_primitives::time::now_epoch();
    match hermes_router_gateway::db::wallet::expire_holds(&state.platform.pool, now, 500).await {
        Ok(0) => tracing::debug!("wallet hold expiry: none due"),
        Ok(n) => tracing::info!(expired = n, "wallet holds past TTL fully released"),
        Err(e) => tracing::error!(error = %e, "wallet hold expiry sweep failed"),
    }
}

/// NEPTUNIUM_V1 D10c(业主令⑧ / 审计 S-03):错误规则命中计数的**合并写回**。
///
/// 请求路径只入进程内聚合(`record_error_rule_hit`:零 spawn、零 DB 写),本闸
/// 按高频节奏把它折成**一条** set-based UPDATE ⇒ 写窗口数 = f(时间) 而非
/// f(请求数)。失败只告警:增量回灌内存待下一闸重试(计数是观测位,不阻断服务);
/// 进程退出前由 `HermesRouterContext::serve` 收尾显式再冲一次。
async fn flush_error_rule_hit_counts(state: &AppState) {
    match hermes_router_gateway::db::routing_policies::flush_error_rule_hits(&state.platform.pool)
        .await
    {
        Ok(0) => {}
        Ok(rows) => tracing::debug!(rows, "error rule hit counts flushed"),
        Err(e) => tracing::error!(
            error = %e,
            "error rule hit flush failed; counts retained in memory for next tick"
        ),
    }
}

/// PLATINUM_V2 D3/D4:价格自动同步(低频闸内按 setting 间隔再判;单飞由 DB 运行史节流)。
async fn price_auto_sync(state: &AppState) {
    match hermes_router_gateway::price_sync::run_auto_sync(
        &state.business.pool,
        &state.business.http,
    )
    .await
    {
        Ok(n) if n > 0 => tracing::info!(updated = n, "price auto sync done"),
        Ok(_) => {}
        Err(e) => tracing::warn!(error = %e.0, "price auto sync failed"),
    }
}

/// PLATINUM_V2 D4:模型目录自动同步(同一双闸语义;失败只影响目录新鲜度)。
async fn catalog_auto_sync(state: &AppState) {
    match hermes_router_gateway::catalog::sync::run_auto_sync(
        &state.business.pool,
        &state.business.http,
    )
    .await
    {
        Ok(n) if n > 0 => tracing::info!(updated = n, "catalog auto sync done"),
        Ok(_) => {}
        Err(e) => tracing::warn!(error = %e, "catalog auto sync failed"),
    }
}

/// CURIUM_V1 D1(令① / CU-05):结构化日志卷日轮转文件清理。
/// 保留期 = `HERMES_ROUTER_LOG_RETAIN_DAYS`(默认 14,钳制 1..=90)。
/// 部署 compose 将 `HERMES_ROUTER_LOG_DIR=/logs` 落宿主持久卷(容器重建即丢日志
/// 是 2026-10-16 事故不可归因的主因之一),日轮转产物由此有界;未设该 env 的
/// 部署形态(stdout 直写)为空转。只清理本应用轮转产物 `hermes-router.log.<date>`。
async fn prune_log_files(_state: &AppState) {
    let Some(dir) = std::env::var("HERMES_ROUTER_LOG_DIR")
        .ok()
        .filter(|v| !v.trim().is_empty())
    else {
        return;
    };
    let retain_days = std::env::var("HERMES_ROUTER_LOG_RETAIN_DAYS")
        .ok()
        .and_then(|v| v.trim().parse::<i64>().ok())
        .unwrap_or(14)
        .clamp(1, 90);
    // TG05/D1:取时钟恒走唯一取时钟点;mtime 以 epoch 秒对齐比较
    let cutoff = hermes_core_primitives::time::now_epoch()
        - retain_days * hermes_core_primitives::time::DAY_SECS;
    let mut removed = 0u64;
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.starts_with("hermes-router.log.") {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            let Ok(modified) = meta.modified() else {
                continue;
            };
            let modified_secs = modified
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            if modified_secs < cutoff && std::fs::remove_file(entry.path()).is_ok() {
                removed += 1;
            }
        }
    }
    if removed > 0 {
        tracing::info!(removed, dir = %dir, "rotated log files pruned (older than 14 days)");
    }
}

/// CURIUM_V1 D6(令⑤ / CU-13):热路径设置快照兜底 reconcile(60s 高频闸)。
/// 主闸 = admin 写路径即时热交换;本任务只接**漏网写点**(settings::set 的
/// 非管理面调用方),并让多写者/人改库的漂移 ≤60s 收敛。装载失败保留旧快照。
async fn settings_snapshot_reconcile(state: &AppState) {
    state.platform.reload_gateway_settings().await;
}

/// 域任务注册表(唯一登记位;注册序 = 历史执行序,节奏归属任务自声明)。
pub fn registry() -> &'static [MaintenanceTask] {
    &[
        // ── 高频闸(60s):限流内存面 + 身份态过期行 ──
        task!("rate_limiter_sweep", true, sweep_rate_limiters),
        // UNTRIQUADIUM_V1 S7:分配器统计观测(内存治理取证面)
        task!("allocator_stats", true, allocator_stats),
        // CURIUM_V1 D6(令⑤ / CU-13):设置快照兜底 reconcile(写路径即时为主闸)
        task!(
            "settings_snapshot_reconcile",
            true,
            settings_snapshot_reconcile
        ),
        // HYDRARGYUM_V1 D5(令① / V-006):账号禁用窗 DB ⇄ 内存缓存同步
        // (到期自动解除 + 整表重灌;启动装载在 bootstrap 启动序列内先行一次)
        task!("account_blocks_sync", true, sync_account_blocks),
        // TELLURIUM_V1:凭证/上游模型冷却 TTL 收敛
        task!("entity_health_sweep", true, sweep_entity_health),
        task!("oauth_states_purge", true, purge_oauth_states),
        task!("login_throttle_purge", true, purge_login_throttle),
        task!("upstream_oauth_sweep", true, sweep_upstream_oauth),
        task!("upstream_flow_purge", true, purge_upstream_flows),
        // ARSENIC_V1 V170:续订在过期物化**之前**跑(注册表序即执行序)——
        // 续上的行不再进入过期集,故无「先记 expired 再记 subscribed」的假账。
        // UNTRIHEXIUM_V1(134次令⑪):冻结 TTL 到期回收(复活的超期回收任务,
        // 虚拟预留回收;改判 POLONIUM D8e 退役令)。
        task!("wallet_hold_expiry", true, wallet_hold_expiry),
        // BISMUTH_V1:支付对账(过期收敛 + GMPay 主动查)—— 对账时效优先,按 BISMUTH
        // 语义挂高频闸(60s);尝试台账清理归低频闸(见下组)。
        // WO-123 N-4:走独占道(串行 HTTP 探针不阻塞同闸任务,见 MaintenanceTask.exclusive)。
        task!("payment_reconcile", true, true, payment_reconcile),
        // NEPTUNIUM_V1 D10c(令⑧):错误规则命中计数合并写(60s 一写,与 RPS 解耦)
        task!("error_rule_hits_flush", true, flush_error_rule_hit_counts),
        // ── 低频闸(3600s):WAL 运维 + 一致性巡检 + 幂等键过期 + 台账清理 ──
        task!("payment_attempt_purge", false, payment_attempt_purge),
        task!("wal_checkpoint", false, wal_checkpoint),
        task!("quick_check", false, quick_check),
        task!("idempotency_purge", false, purge_idempotency_keys),
        // UNPENTENNIUM D6(令⑥):倍数级增长面保留期接线 —— routing_decisions
        // (每请求×决策层,清理函数早已在库但注册表零接线 = 无限增长)与
        // auth_events(每登录一行,零清理)。各自域常量单源,低频闸同轨。
        // DATA_RETENTION_V1: security-audit + marketing/operational TTL sweep.
        task!("data_retention", false, data_retention),
        task!("mail_outbox_purge", false, purge_mail_outbox),
        // PLATINUM_V2 D3/D4:目录/价格自动同步(出厂关闭;开启后按 setting 间隔)
        task!("price_auto_sync", false, price_auto_sync),
        task!("catalog_auto_sync", false, catalog_auto_sync),
        // CURIUM_V1 D1(CU-05):日志卷轮转产物清理(有界磁盘;/logs 未挂载时空转)
        task!("log_file_prune", false, prune_log_files),
    ]
}

// ── BISMUTH_V1:支付域任务(领域逻辑住 api::platform::payments,本文件只注册)──

async fn payment_reconcile(state: &AppState) {
    hermes_router_gateway::api::platform::payments::payment_reconcile_sweep(&state.platform).await;
}

async fn payment_attempt_purge(state: &AppState) {
    hermes_router_gateway::api::platform::payments::payment_attempt_purge(&state.platform).await;
}
