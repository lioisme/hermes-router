//! Prometheus 指标(STACK_V1 S2.1:官方 `prometheus` crate + TextEncoder,
//! 取代手写 `# TYPE` 文本编解码 —— rust-stack-discipline「禁手写 Prometheus
//! 编码」纪律;键名与历史逐字节兼容,deploy 抓取口径零破坏)。
//!
//! 选型注记:per-AppState 独立 `Registry`(metrics-rs 门面为进程级全局
//! recorder 单例,与本仓「每 state 独立指标域 + 并行集成测试确定性」冲突;
//! prometheus crate 支持注册表实例化,同为 P0 官方实现)。

use prometheus::core::Collector;
use prometheus::{IntCounter, IntCounterVec, IntGauge, IntGaugeVec, Opts, Registry, TextEncoder};

/// POLONIUM_V1 D7a(第七十二次业主令⑤ / 审计 CR-01):**进程级 panic 计数**。
///
/// 事故教训:进程存活但服务不可达的那次(2026-10-16 NAS)事后**无法归因** —— 全仓
/// 无 `panic::set_hook`,panic 只静默断连,容器 `restart: unless-stopped` 又把
/// 退出变成自愈成环。本静态量 + `main` 的 hook = 下一次事故至少留下**计数与日志**。
static PANIC_TOTAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// panic hook 调用位(逐次自增;无 panic 恒 0,可告警)。
pub fn record_panic() {
    PANIC_TOTAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// 进程内累计 panic 次数(`/metrics` 渲染时取绝对值)。
pub fn panic_total() -> u64 {
    PANIC_TOTAL.load(std::sync::atomic::Ordering::Relaxed)
}

/// SQLite `BUSY`/`LOCKED` 故障累计（5/6/261/262）。稳态应保持 0。
static DB_BUSY_TOTAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub fn record_db_busy() {
    DB_BUSY_TOTAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

pub fn db_busy_total() -> u64 {
    DB_BUSY_TOTAL.load(std::sync::atomic::Ordering::Relaxed)
}

/// 安装**进程级 panic hook**(POLONIUM_V1 D7a;幂等语义 = 后装覆盖)。
///
/// 由二进制入口调用一次(server 经网关 crate 的再导出 `platform_metrics` 调用;
/// 本文件属 platform 域,禁出现网关 crate 名称字面量 —— GD-01e 负向臂):
/// ① 结构化落日志(含 panic 位置与消息);② 计入 `/metrics` 的 `hermes_router_panics_total`。
/// 不改变 `panic = unwind` 语义(handler panic 仍只死所在任务,不杀进程)。
pub fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        record_panic();
        let location = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "<unknown>".to_string());
        tracing::error!(
            target: "hermes-router::panic",
            location = %location,
            message = %info,
            "process panic captured by global hook"
        );
    }));
}

/// 邮件 outbox 三态计数指标名(TERRA_V1 D3/VM-04;审计臂 **TE-03c** 绑这枚单行声明)。
const MAIL_OUTBOX_METRIC: &str = "hermes_router_mail_outbox";

#[derive(Clone)]
pub struct Metrics {
    requests_total: IntCounter,
    errors_total: IntCounter,
    upstream_errors_total: IntCounter,
    concurrent: IntGauge,
    latency_sum_ms: IntCounter,
    latency_count: IntCounter,
    by_endpoint: IntCounterVec,
    usage_dropped: IntGauge,
    usage_queued: IntGauge,
    /// TERRA_V1 D3/VM-04:邮件 outbox 三态计数(死信可见性 = 告警面;
    /// label 闭集 = `mail_outbox::STATUSES`,渲染时三态恒出零值行)
    mail_outbox: IntGaugeVec,
    /// BISMUTH_V1:支付三面计数(订单创建 / 回调归类 / 入账完成)
    payment_orders_created: IntCounter,
    payment_notify: IntCounterVec,
    payment_settled: IntCounter,
    /// YTTRIUM_V1 D1.6(Y-11/L-06 收编):腿熔断观测三计数(命中 / 放行探测 /
    /// 探测失败重开)—— 值域 = `LegHealth` 进程内原子计数,渲染边界 set
    /// (与 usage_dropped/outbox 同范式:源值 = 既有结构,Gauge 承载绝对值)。
    leg_cooldown_hits: IntGauge,
    leg_probe_admitted: IntGauge,
    leg_probe_failed: IntGauge,
    /// LUTETIUM_V2 D3(令①⑨;ADR-LU-04);POLONIUM_V1 D8e(令⑥)改判口径:
    /// 资金阶观测两计数 —— 402(只读余额闸拒付)与「实扣 < 应扣的欠额」;
    /// 两者都必须**可见**(欠额是余额/定价面需要处置的信号,静默即坏账)。
    /// 预扣制退役**不改指标名与语义**(在途/冻结无专属计数,故无删项)。
    wallet_insufficient_total: IntCounter,
    wallet_unbilled_total: IntCounter,
    /// HYDRARGYUM_V1 D6(第七十次业主令③ / 审计 V-010):错误契约**越界组合**计数 ——
    /// 实际归域 ∉ 登记簿 `allowed_sources` 的次数(label = 码 + 实际域)。
    /// 恒 0 = 登记簿与运行期一致;>0 即「一名多义」正在发生(V-010 的可观测面)。
    registry_source_violations: IntCounterVec,
    /// PLATINUM_V2 D9(AC-31):目录/价格同步运行计数(label 闭集 =
    /// `kind` × success|failure;失败率与 last_error 同看)。
    catalog_sync_total: IntCounterVec,
    /// POLONIUM_V1 D7b(令⑤;CR-01/CR-08/CR-09):**进程级资源与存活观测**。
    /// 抓取时从 `/proc/self` 现读(零后台采样线程);非 Linux 平台恒 0 并带 `available` 语义
    /// (指标缺席会与「值为 0」同貌,故恒出行、由 HELP 说明口径)。
    // 只经 `IntGauge::set` 写入、由 Prometheus 抓取读取(编译器看不见 collect 面)。
    #[allow(dead_code)]
    process_rss_bytes: IntGauge,
    #[allow(dead_code)]
    process_open_fds: IntGauge,
    #[allow(dead_code)]
    process_threads: IntGauge,
    #[allow(dead_code)]
    process_uptime_seconds: IntGauge,
    /// 进程级 panic 计数绝对值(源 = 进程静态量 `PANIC_TOTAL`)
    panics_total: IntGauge,
    /// SQLite busy/locked 故障绝对值(源 = 进程静态量 `DB_BUSY_TOTAL`)
    db_busy_total: IntGauge,
    /// UNTRIBIUM_V1 F8:进程内结构驻留观测(60s 维护 tick 采样,渲染即真相)——
    /// 内存治理的可定位面:缓存/限流窗/决策缓冲任一单调上涨即刻可见。
    auth_cache_entries: IntGaugeVec,
    ratelimit_keys: IntGauge,
    ratelimit_entries: IntGauge,
    decision_buffer_len: IntGauge,
    /// UNTRIPENTIUM_V1 S2:by_endpoint 标签基数(子项数)—— 标签改路由模板后的
    /// 防回归观测面:该值应恒等于路由数,随流量增长 = 标签基数泄漏复发。
    metric_label_endpoints: IntGauge,
    registry: Registry,
}

impl Default for Metrics {
    fn default() -> Self {
        Self::new()
    }
}

impl Metrics {
    /// 独立注册表实例(每个 AppState 一个;指标名为编译期常量,构造失败
    /// 属程序错误,expect 即刻暴露)。
    pub fn new() -> Self {
        let registry = Registry::new();
        let counter = |name: &str, help: &str| {
            IntCounter::new(name, help).expect("valid static metric definition")
        };
        let requests_total = counter("hermes_router_requests_total", "total gateway requests");
        // ── GALLIUM_V1 D7 / V153:三枚计数器/计量器的语义钉死(HELP 文本即契约,
        //    GA-05 断言措辞骨架;键名零改 = deploy 抓取零破坏)────────────────
        //    生产取证(V-009/V-010):旧 HELP「4xx/5xx responses」「upstream request
        //    failures」对混责/候选出局/流内错误三件事一律沉默 ⇒ 告警口径 unknowingly 失真。
        let errors_total = counter(
            "hermes_router_errors_total",
            "4xx/5xx HTTP responses (includes client-caused and policy rejections; \
             stream-mid failures after 200 are counted by hermes_router_upstream_errors_total instead)",
        );
        let upstream_errors_total = counter(
            "hermes_router_upstream_errors_total",
            "candidate-leg elimination count (outbound attempt failures + local pre-outbound eliminations)",
        );
        let latency_help = "middleware time to response object (streaming generation time \
                            NOT included; use call_logs.duration_ms)";
        let latency_sum_ms = counter("hermes_router_request_latency_ms_sum", latency_help);
        let latency_count = counter("hermes_router_request_latency_ms_count", latency_help);
        let concurrent = IntGauge::new("hermes_router_concurrent", "in-flight requests")
            .expect("valid static metric definition");
        let by_endpoint = IntCounterVec::new(
            Opts::new(
                "hermes_router_requests_by_endpoint",
                "requests per route path",
            ),
            &["endpoint"],
        )
        .expect("valid static metric definition");
        let usage_dropped = IntGauge::new("hermes_router_usage_dropped", "usage rows dropped")
            .expect("valid static metric definition");
        let usage_queued = IntGauge::new("hermes_router_usage_queued", "usage rows queued")
            .expect("valid static metric definition");
        let payment_orders_created = counter(
            "hermes_router_payment_orders_created_total",
            "payment orders created (pending state; settlement counted by hermes_router_payment_settled_total)",
        );
        let payment_notify = IntCounterVec::new(
            Opts::new(
                "hermes_router_payment_notify_total",
                "payment notify outcomes (accepted/duplicate/rejected_* closed set = attempts ledger)",
            ),
            &["outcome"],
        )
        .expect("valid static metric definition");
        let registry_source_violations = IntCounterVec::new(
            Opts::new(
                "hermes_router_error_registry_source_violations_total",
                "failures whose observed responsibility domain is outside the registered \
                 allowed_sources for that code (error_registry; V-010 observable)",
            ),
            &["code", "source"],
        )
        .expect("valid static metric definition");
        let payment_settled = counter(
            "hermes_router_payment_settled_total",
            "payment settlements committed (wallet credited)",
        );
        let wallet_insufficient_total = counter(
            "hermes_router_wallet_insufficient_total",
            "inference requests rejected with 402 (read-only balance gate: balance below estimated cost)",
        );
        let wallet_unbilled_total = counter(
            "hermes_router_wallet_unbilled_total",
            "settlements that could not fully charge the metered amount (available balance too low; unbilled remainder)",
        );
        // YTTRIUM_V1 D1.6:腿熔断三计数(HELP 即契约;Gauge 承载 LegHealth 原子绝对值)
        let leg_cooldown_hits = IntGauge::new(
            "hermes_router_leg_cooldown_hits_total",
            "leg breaker skip hits (open legs encountered at attempt filter)",
        )
        .expect("valid static metric definition");
        let leg_probe_admitted = IntGauge::new(
            "hermes_router_leg_probe_admitted_total",
            "half-open probe admissions (open->half_open transitions)",
        )
        .expect("valid static metric definition");
        let leg_probe_failed = IntGauge::new(
            "hermes_router_leg_probe_failed_total",
            "half-open probe failures (reopen with exponential backoff)",
        )
        .expect("valid static metric definition");
        // 指标名单源 = `MAIL_OUTBOX_METRIC`(TE-03c 绑那枚 `const`;`Opts::new` 的实参
        // 换行由 rustfmt 决定,臂不能绑格式)
        let mail_outbox = IntGaugeVec::new(
            Opts::new(
                MAIL_OUTBOX_METRIC,
                "mail outbox rows per status (queued|sent|dead)",
            ),
            &["status"],
        )
        .expect("valid static metric definition");
        for m in [
            &requests_total,
            &errors_total,
            &upstream_errors_total,
            &latency_sum_ms,
            &latency_count,
        ] {
            registry
                .register(Box::new(m.clone()))
                .expect("unique names");
        }
        for m in [
            &concurrent,
            &usage_dropped,
            &usage_queued,
            // YTTRIUM_V1 D1.6:腿熔断三计数
            &leg_cooldown_hits,
            &leg_probe_admitted,
            &leg_probe_failed,
        ] {
            registry
                .register(Box::new(m.clone()))
                .expect("unique names");
        }
        registry
            .register(Box::new(by_endpoint.clone()))
            .expect("unique names");
        registry
            .register(Box::new(mail_outbox.clone()))
            .expect("unique names");
        registry
            .register(Box::new(payment_notify.clone()))
            .expect("unique names");
        registry
            .register(Box::new(registry_source_violations.clone()))
            .expect("unique names");
        let catalog_sync_total = IntCounterVec::new(
            Opts::new(
                "hermes_router_catalog_sync_total",
                "catalog/price sync runs by source and outcome (success|failure)",
            ),
            &["source", "outcome"],
        )
        .expect("valid static metric definition");
        registry
            .register(Box::new(catalog_sync_total.clone()))
            .expect("unique names");
        let process_rss_bytes = IntGauge::new(
            "hermes_router_process_rss_bytes",
            "resident set size of the gateway process (read from /proc/self/statm at scrape; non-Linux stays 0)",
        )
        .expect("valid static metric definition");
        let process_open_fds = IntGauge::new(
            "hermes_router_process_open_fds",
            "open file descriptors of the gateway process (read from /proc/self/fd at scrape; fd leak shows up here)",
        )
        .expect("valid static metric definition");
        let process_threads = IntGauge::new(
            "hermes_router_process_threads",
            "OS threads of the gateway process (read from /proc/self/status at scrape)",
        )
        .expect("valid static metric definition");
        let process_uptime_seconds = IntGauge::new(
            "hermes_router_process_uptime_seconds",
            "gateway process uptime in seconds (process start time from /proc/self/stat)",
        )
        .expect("valid static metric definition");
        let panics_total = IntGauge::new(
            "hermes_router_panics_total",
            "process-level panics observed by the global panic hook (0 = none; counter lives for the process lifetime)",
        )
        .expect("valid static metric definition");
        let db_busy_total = IntGauge::new(
            "hermes_router_db_busy_total",
            "SQLite BUSY/LOCKED errors observed by the gateway (5/6/261/262; steady state 0)",
        )
        .expect("valid static metric definition");
        // UNTRIBIUM_V1 F8:进程内结构驻留观测(label 闭集 = users|keys)
        let auth_cache_entries = IntGaugeVec::new(
            Opts::new(
                "hermes_router_auth_cache_entries",
                "auth-cache resident entries per map (users|keys; TTL 30s, soft-cap evicted)",
            ),
            &["map"],
        )
        .expect("valid static metric definition");
        let ratelimit_keys = IntGauge::new(
            "hermes_router_ratelimit_keys",
            "rate-limiter sliding-window key count (auth per-IP face; hard-capped)",
        )
        .expect("valid static metric definition");
        let ratelimit_entries = IntGauge::new(
            "hermes_router_ratelimit_entries",
            "rate-limiter in-window timestamp entries incl. shared overflow bucket",
        )
        .expect("valid static metric definition");
        let decision_buffer_len = IntGauge::new(
            "hermes_router_decision_buffer_len",
            "decision-sink buffered rows awaiting batch write (drop-oldest at cap 1024)",
        )
        .expect("valid static metric definition");
        let metric_label_endpoints = IntGauge::new(
            "hermes_router_metric_label_endpoints",
            "distinct label values in hermes_router_requests_by_endpoint (route templates; growth = cardinality leak)",
        )
        .expect("valid static metric definition");
        for m in [
            &process_rss_bytes,
            &process_open_fds,
            &process_threads,
            &process_uptime_seconds,
            &panics_total,
            &db_busy_total,
            // UNTRIBIUM_V1 F8:结构驻留观测
            &ratelimit_keys,
            &ratelimit_entries,
            &decision_buffer_len,
            // UNTRIPENTIUM_V1 S2:标签基数守卫
            &metric_label_endpoints,
        ] {
            registry
                .register(Box::new(m.clone()))
                .expect("unique names");
        }
        registry
            .register(Box::new(auth_cache_entries.clone()))
            .expect("unique names");
        Self {
            requests_total,
            errors_total,
            upstream_errors_total,
            concurrent,
            latency_sum_ms,
            latency_count,
            by_endpoint,
            usage_dropped,
            usage_queued,
            mail_outbox,
            payment_orders_created,
            payment_notify,
            payment_settled,
            leg_cooldown_hits,
            leg_probe_admitted,
            leg_probe_failed,
            registry_source_violations,
            catalog_sync_total,
            wallet_insufficient_total,
            wallet_unbilled_total,
            process_rss_bytes,
            process_open_fds,
            process_threads,
            process_uptime_seconds,
            panics_total,
            db_busy_total,
            auth_cache_entries,
            ratelimit_keys,
            ratelimit_entries,
            decision_buffer_len,
            metric_label_endpoints,
            registry,
        }
    }

    /// POLONIUM_V1 D7b:进程级采样(Linux 走 `/proc/self`;其它平台保持 0)。
    /// 采样本函数**不阻塞、不分配大对象**,只在 `/metrics` 抓取时执行。
    fn sample_process_gauges(&self) {
        self.panics_total.set(panic_total() as i64);
        self.db_busy_total.set(db_busy_total() as i64);
        #[cfg(target_os = "linux")]
        {
            // statm 第 2 列 = 常驻页数 ⇒ × 页大小 = RSS
            if let Ok(statm) = std::fs::read_to_string("/proc/self/statm") {
                if let Some(pages) = statm.split_whitespace().nth(1) {
                    if let Ok(pages) = pages.parse::<i64>() {
                        let page = 4096_i64;
                        self.process_rss_bytes.set(pages.saturating_mul(page));
                    }
                }
            }
            if let Ok(entries) = std::fs::read_dir("/proc/self/fd") {
                self.process_open_fds.set(entries.count() as i64);
            }
            if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
                if let Some(line) = status.lines().find(|l| l.starts_with("Threads:")) {
                    if let Some(n) = line.split_whitespace().nth(1) {
                        if let Ok(n) = n.parse::<i64>() {
                            self.process_threads.set(n);
                        }
                    }
                }
            }
            // uptime = now − btime/starttime;用 `/proc/uptime`(系统)与进程 starttime 差
            if let (Ok(uptime), Ok(stat)) = (
                std::fs::read_to_string("/proc/uptime"),
                std::fs::read_to_string("/proc/self/stat"),
            ) {
                let sys_uptime: Option<f64> = uptime
                    .split_whitespace()
                    .next()
                    .and_then(|v| v.parse().ok());
                // stat 的字段 22 = starttime(时钟滴答);字段按空格切分,第 2 字段(comm)
                // 可能含空格 ⇒ 取最后一个 ')' 之后开始数。
                let after_comm = stat.rsplit_once(')').map(|(_, rest)| rest).unwrap_or("");
                let start_ticks: Option<f64> = after_comm
                    .split_whitespace()
                    .nth(19)
                    .and_then(|v| v.parse().ok());
                if let (Some(sys), Some(start)) = (sys_uptime, start_ticks) {
                    let uptime_s = sys - start / 100.0;
                    if uptime_s >= 0.0 {
                        self.process_uptime_seconds.set(uptime_s as i64);
                    }
                }
            }
        }
    }

    /// BISMUTH_V1:支付计数(闭集 outcome 由尝试台账同词表承载)。
    pub fn inc_payment_orders(&self) {
        self.payment_orders_created.inc();
    }

    pub fn inc_payment_notify(&self, outcome: &str) {
        self.payment_notify.with_label_values(&[outcome]).inc();
    }

    pub fn inc_payment_settle(&self) {
        self.payment_settled.inc();
    }

    pub fn inc_concurrent(&self) {
        self.concurrent.inc();
    }

    pub fn dec_concurrent(&self) {
        self.concurrent.dec();
    }

    pub fn record_request(&self, endpoint: &str, latency_ms: u64, is_error: bool) {
        self.requests_total.inc();
        self.latency_sum_ms.inc_by(latency_ms);
        self.latency_count.inc();
        if is_error {
            self.errors_total.inc();
        }
        self.by_endpoint.with_label_values(&[endpoint]).inc();
    }

    pub fn record_upstream_error(&self) {
        self.upstream_errors_total.inc();
    }

    /// LUTETIUM_V2 D3:402 拒付计数(余额不足)。
    /// HYDRARGYUM_V1 D6:错误契约越界组合(AC-16 的可观测面)。
    pub fn record_registry_violation(&self, code: &str, source: &str) {
        self.registry_source_violations
            .with_label_values(&[code, source])
            .inc();
    }

    /// PLATINUM_V2 D9:目录/价格同步一次运行的结果(来源闭集 × 成败)。
    pub fn record_catalog_sync(&self, source: &str, success: bool) {
        self.catalog_sync_total
            .with_label_values(&[source, if success { "success" } else { "failure" }])
            .inc();
    }

    pub fn record_wallet_insufficient(&self) {
        self.wallet_insufficient_total.inc();
    }

    /// LUTETIUM_V2 D3:欠额计数(结算实扣不足;估算参数需调大的信号)。
    pub fn record_wallet_unbilled(&self) {
        self.wallet_unbilled_total.inc();
    }

    /// UNTRIBIUM_V1 F8:进程内结构驻留采样(60s 维护 tick 调用;渲染即真相)。
    /// 治理判据:任一序列在零负载下单调上涨 = 驻留缺陷,定位到具体结构。
    pub fn set_memory_gauges(
        &self,
        auth_cache_users: i64,
        auth_cache_keys: i64,
        ratelimit_keys: i64,
        ratelimit_entries: i64,
        decision_buffer_len: i64,
    ) {
        self.auth_cache_entries
            .with_label_values(&["users"])
            .set(auth_cache_users);
        self.auth_cache_entries
            .with_label_values(&["keys"])
            .set(auth_cache_keys);
        self.ratelimit_keys.set(ratelimit_keys);
        self.ratelimit_entries.set(ratelimit_entries);
        self.decision_buffer_len.set(decision_buffer_len);
    }

    /// UNTRIPENTIUM_V1 S2:by_endpoint 子项数(标签基数守卫;测试与 /metrics 消费)。
    pub fn endpoint_label_count(&self) -> usize {
        self.by_endpoint
            .collect()
            .iter()
            .map(|family| family.get_metric().len())
            .sum()
    }

    /// 官方 TextEncoder 渲染(label 转义/HELP/TYPE 由库负责);usage 两计量
    /// 保持在渲染边界从 reporter 读取(与历史签名一致,调用点零改动)。
    pub fn render(
        &self,
        usage_dropped: u64,
        usage_queued: u64,
        outbox_counts: &[(String, i64)],
        leg_counters: (u64, u64, u64),
    ) -> String {
        // POLONIUM_V1 D7b:进程级资源/存活采样(每次抓取现读 /proc;非 Linux 恒 0)
        self.sample_process_gauges();
        self.usage_dropped.set(usage_dropped as i64);
        self.usage_queued.set(usage_queued as i64);
        // UNTRIPENTIUM_V1 S2:标签基数现读(抓取即真相;增长 = 基数泄漏复发)
        self.metric_label_endpoints
            .set(self.endpoint_label_count() as i64);
        // YTTRIUM_V1 D1.6:腿熔断三计数(绝对值 set;源 = LegHealth 原子计数)
        self.leg_cooldown_hits.set(leg_counters.0 as i64);
        self.leg_probe_admitted.set(leg_counters.1 as i64);
        self.leg_probe_failed.set(leg_counters.2 as i64);
        // 三态恒出零值行(缺行 = 抓取侧「指标消失」而非「计数为 0」,不可告警)
        for st in hermes_router_account::mail_outbox::STATUSES {
            let n = outbox_counts
                .iter()
                .find(|(s, _)| s == st)
                .map_or(0, |(_, n)| *n);
            self.mail_outbox.with_label_values(&[st]).set(n);
        }
        let encoder = TextEncoder::new();
        encoder
            .encode_to_string(&self.registry.gather())
            .expect("text encoding into a memory buffer cannot fail")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_contains_legacy_key_names_and_type_lines() {
        let m = Metrics::new();
        m.record_request("/v1/chat/completions", 42, true);
        m.record_upstream_error();
        m.inc_concurrent();
        let out = m.render(3, 7, &[], (0, 0, 0));
        // 键名兼容契约(deploy 抓取口径零破坏)
        for key in [
            "hermes_router_requests_total 1",
            "hermes_router_errors_total 1",
            "hermes_router_upstream_errors_total 1",
            "hermes_router_concurrent 1",
            "hermes_router_request_latency_ms_sum 42",
            "hermes_router_request_latency_ms_count 1",
            "hermes_router_usage_dropped 3",
            "hermes_router_usage_queued 7",
            "hermes_router_requests_by_endpoint{endpoint=\"/v1/chat/completions\"} 1",
        ] {
            assert!(out.contains(key), "missing `{key}` in:\n{out}");
        }
        // 官方编码:TYPE/HELP 头由库产出
        assert!(out.contains("# TYPE hermes_router_requests_total counter"));
        // GALLIUM_V1 D7 / V153:三枚语义钉死的 HELP 措辞骨架(AC-05)——
        // 文本即契约:混责归属 / 候选出局 / 流式生成段不含,三句缺一即红。
        for help in [
            "# HELP hermes_router_errors_total 4xx/5xx HTTP responses (includes client-caused and policy rejections; stream-mid failures after 200 are counted by hermes_router_upstream_errors_total instead)",
            "# HELP hermes_router_upstream_errors_total candidate-leg elimination count (outbound attempt failures + local pre-outbound eliminations)",
            "# HELP hermes_router_request_latency_ms_sum middleware time to response object (streaming generation time NOT included; use call_logs.duration_ms)",
        ] {
            assert!(out.contains(help), "missing HELP `{help}` in:\n{out}");
        }
    }

    #[tokio::test]
    async fn mail_outbox_gauge_emits_all_three_statuses_with_zero_rows() {
        // 死信可告警的前提 = 「没有死信」必须写成 0 行,而不是缺行
        let m = Metrics::new();
        let out = m.render(
            0,
            0,
            &[("dead".to_string(), 3i64), ("queued".to_string(), 1i64)],
            (0, 0, 0),
        );
        assert!(
            out.contains("hermes_router_mail_outbox{status=\"dead\"} 3"),
            "{out}"
        );
        assert!(
            out.contains("hermes_router_mail_outbox{status=\"queued\"} 1"),
            "{out}"
        );
        assert!(
            out.contains("hermes_router_mail_outbox{status=\"sent\"} 0"),
            "未计数的态必须出零值行: {out}"
        );
        assert!(
            out.contains("# TYPE hermes_router_mail_outbox gauge"),
            "{out}"
        );
    }

    #[test]
    fn label_values_with_quotes_are_escaped_by_encoder() {
        let m = Metrics::new();
        m.record_request("/v1/x\"y\\z", 1, false);
        let out = m.render(0, 0, &[], (0, 0, 0));
        assert!(out.contains("endpoint=\"/v1/x\\\"y\\\\z\""), "{out}");
    }
}
