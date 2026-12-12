//! hermes-router 启动引导:统一装配(数据库/迁移/管理员种子/驱动注册/渠道播种/服务/路由/维护任务)。
//!
//! 生命周期契约:先 `HermesRouterContext::new` 完成全部同步装配(失败返回 Err),
//! 再 `spawn_maintenance` + `serve`(优雅停机)。

use axum::Router;
use hermes_router_gateway::{auth, build_app, config::Config, db, db_init, AppState, BootFacts};
use std::sync::Arc;

// 驱动强制链接收敛为**单一接线点** —— 本仓 `hermes-router-driver-bundle`
// 经 `extern crate` 强制链接全部标准驱动 rlib(inventory 注册表才可见)。
// 新增/卸载驱动 = 只改 bundle 清单 + workspace members,宿主零改动。
// 调用 `link()` 只是显式表达链接意图,幂等空函数。
use hermes_router_driver_bundle as _;

pub mod db_lease;
pub mod maintenance;

/// 统一启动上下文:数据库就绪 + 应用状态 + 组装好的路由 + 单实例租约。
pub struct HermesRouterContext {
    pub state: AppState,
    pub app: Router,
    /// NEPTUNIUM_V1 D10a(业主令⑧):`{db}.lock` 的排他租约 —— **进程存活期持有**
    /// (随本结构 drop 而释放)。第二写者在本字段获取处即 fail-fast,绝不进入迁移。
    pub db_lease: Option<db_lease::DbLease>,
}

impl HermesRouterContext {
    /// 初始化数据库(迁移/种子管理员/驱动目录同步/渠道播种)、构造驱动并组装路由。
    ///
    /// `db_path` 覆盖 `config.database_url`(嵌入式调用方决定数据库位置)。
    pub async fn new(db_path: &str, config: Config) -> Result<Self, String> {
        let mut config = Config {
            database_url: db_path.to_string(),
            ..config
        };
        // NEPTUNIUM_V1 D10a(业主令⑧ / 审计 S-01):**单实例租约先于一切写库动作**
        // (主密钥落盘 / pending-restore 接管 / 连接池 / 迁移都在其后)。取不到即
        // fail-fast:同库第二写者恒撞(`database is locked` 触发面①)在启动期收敛为
        // 一句可判错误。机制 = 标准库 `File::try_lock`(内核租约,进程死即释放)。
        let db_lease = db_lease::DbLease::acquire(&config.database_url)
            .map_err(|e| format!("refusing to start: {e}"))?;
        if let Some(lease) = &db_lease {
            tracing::info!(lock = %lease.lock_path().display(), "database lease acquired");
        }
        // PORTAL_V2 D1:主密钥加载链(env/配置文件 > DB 同目录 hermes-router.secret > 自动生成)。
        // 必须在驱动/渠道播种之前完成:播种凭据加密依赖已就绪的主密钥。
        config.ensure_master_secret();
        // YTTRIUM_V1 D4.5(V240):JWT 签名密钥持久化(重启免登录;主密钥同范式)
        config.ensure_jwt_secret();
        // CRAFT_V1 D15:启动期恢复钩子(池建立前)—— pending-restore 原子接管
        // CURIUM_V1 D1(CU-05):接管事实带出,迁移后回显在场计数(部署日志 = 审计面)。
        let restored_backup =
            hermes_router_gateway::api::platform::ops::apply_pending_restore(&config.database_url)
                .await?;
        // CALIFORNIUM_V1 D1(令① / CF-01):数据分叉守卫(建池前最后一道;
        // pending-restore 之后执行 —— 恢复路径提供的库先在场再判)。
        // 生产态 fail-closed:标记在而库缺 = 挂载丢失/匿名卷分叉/路径漂移,
        // 拒绝静默新建空库(历史事故:「更新后提供商实例消失」);
        // 开发态降级 ERROR 放行(Q-1 A)。退出码 101 语义见 deploy/README。
        match db_init::assess_database_boot(&config.database_url) {
            db_init::DbBootDecision::Fresh => {
                // 开箱可用:真正的新装(库缺失且无安装标记)在启动期一次性建基线。
                // 存量库仍严格走代次守卫(不在运行期做升级迁移),数据分叉守卫优先。
                tracing::info!(
                    db = %config.database_url,
                    "no existing database; applying baseline schema (fresh installation)"
                );
                db_init::init_fresh_database(&config)
                    .await
                    .map_err(|e| format!("failed to initialize fresh database: {e}"))?;
            }
            db_init::DbBootDecision::Existing => {}
            db_init::DbBootDecision::ForkSuspected => {
                let marker = db_init::install_marker_path(&config.database_url);
                if config.environment == "production" {
                    tracing::error!(
                        db = %config.database_url,
                        marker = %marker.display(),
                        "DATA FORK SUSPECTED: database file missing while install marker exists — \
                         refusing to create a fresh database in production. Restore the original \
                         volume/mount, or remove the marker to acknowledge a deliberate fresh install."
                    );
                    return Err(format!(
                        "data fork suspected: `{db}` missing but install marker `{marker}` exists; \
                         refusing fresh-database creation in production",
                        db = config.database_url,
                        marker = marker.display()
                    ));
                }
                tracing::error!(
                    db = %config.database_url,
                    marker = %marker.display(),
                    "DATA FORK SUSPECTED (dev mode): database file missing while install marker \
                     exists — refusing to start; resolve the mount/volume, then initialize via \
                     `hermes-router migrate`"
                );
            }
        }
        // UNQUADBIUM_V1 令③:启动 = schema 守卫(库在 + user_version 代次等值)
        // + 代码派生种子幂等重播;建库/升级一律走 `hermes-router migrate`
        // 一次性手动迁移,运行期零迁移。守卫先于建池(缺库禁静默新建)。
        db_init::ensure_schema_current(&config)
            .await
            .map_err(|e| format!("schema guard failed: {e}"))?;
        let pool = db_init::init_pool(&config)
            .await
            .map_err(|e| format!("failed to init db pool: {e}"))?;
        // CALIFORNIUM_V1 D1(CF-01):迁移成功即封印安装标记(幂等;新写留痕;
        // 失败 fail-fast —— 写不进标记 = 守卫对下次启动失明,禁带病上线)。
        match db_init::seal_installation(&config.database_url) {
            Ok(true) => tracing::info!(
                marker = %db_init::install_marker_path(&config.database_url).display(),
                "install marker sealed (data fork guard armed for subsequent boots)"
            ),
            Ok(false) => {}
            Err(e) => return Err(format!("failed to seal install marker: {e}")),
        }
        // CURIUM D7(CU-15):错误契约登记簿重建(代码派生物;种子编译期内嵌)
        let registry_rows = db_init::rebuild_error_registry(&pool)
            .await
            .map_err(|e| format!("failed to rebuild error registry: {e}"))?;
        tracing::info!(rows = registry_rows, "error registry rebuilt from seed");
        // CURIUM_V1 D1(令① / CU-04):主密钥丢失预判 —— 存量密文行在而密钥来源为
        // auto-generated/unset ⇒ 新钥解不开旧密文,凭据面将整体 fail-closed。
        // 启动即 ERROR + `/ready` 出 `master_secret_degraded`,部署门禁消费拦截,
        // 禁「健康绿 + 凭据死」。空库首启(auto-generated × 零密文行)是正常态。
        let cipher_rows = db::secrets::count_cipher_rows(&pool)
            .await
            .map_err(|e| format!("failed to count cipher rows: {e}"))?;
        let master_secret_degraded =
            BootFacts::assess_master_secret(&config.channel_secret_source, cipher_rows);
        if master_secret_degraded {
            tracing::error!(
                source = %config.channel_secret_source,
                cipher_rows,
                "MASTER SECRET DEGRADED: existing ciphertext rows present but the key source \
                 is auto-generated/unset; credentials will fail-closed. Restore the persisted \
                 hermes-router.secret next to the database."
            );
        }
        // CURIUM_V1 D1(CU-05):pending-restore 接管后回显恢复库的实例在场计数。
        if restored_backup.is_some() {
            match sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM provider_instances")
                .fetch_one(&pool)
                .await
            {
                Ok(n) => tracing::info!(
                    instances = n,
                    "pending-restore applied; restored database instance count"
                ),
                Err(e) => tracing::warn!(
                    error = %e,
                    "pending-restore applied; provider_instances count unavailable"
                ),
            }
        }
        // PLUTONIUM_V1 D1：平台账户幂等物化（账本 4000 已播种；此处防御
        // 独立部署/组件复用场景，启动期一次性、零业务写）。
        hermes_router_ledger::account::ensure_platform_accounts(&pool)
            .await
            .map_err(|e| format!("failed to ensure ledger platform accounts: {e}"))?;
        // DUBNIUM_V1 D8(令⑪;审计 DU-G1③):PLUTONIUM D4 的 tier_code 启动回填
        // 随僵尸列退役(1021)一并删除 —— 市场域已物理退役,列与写点同批清零。
        auth::ensure_bootstrap_admin(&pool, &config)
            .await
            .map_err(|e| format!("failed to ensure bootstrap admin: {e}"))?;

        // BP §5.3 + CHANNEL_V1 D2/D3:全部编译驱动无条件注册
        // APOGEE_V1 D6.2:connect 超时 = 启动生效档(settings 键仅启动读一次;
        // 文档化不留幽灵热更新)
        // FERRUM_V1 D3(ADR-FR-03):vendors 表随单驱动一元化退役 ——
        // 驱动实例直接注入装配(AppState::new),无 DB 目录同步步骤。
        let connect_secs = db::settings::upstream_connect_timeout_secs(&pool)
            .await
            .unwrap_or(db::settings::UPSTREAM_CONNECT_TIMEOUT_DEFAULT)
            .clamp(
                db::settings::UPSTREAM_CONNECT_TIMEOUT_MIN,
                db::settings::UPSTREAM_CONNECT_TIMEOUT_MAX,
            );
        let drivers = build_drivers(connect_secs as u64);

        // VENDOR_V1 D10:deprecated env 播种(OPENAI_API_KEY/ANTHROPIC_API_KEY →
        // 旧驱动行)已随 015/016 退役 —— 渠道凭据一律经管理端配置。

        let mut state = AppState::new_variants(pool, config, drivers);
        // CURIUM_V1 D1(CU-04):密钥丢失预判结果回填 boot 事实(/ready 出参)。
        state.platform.boot.master_secret_degraded = master_secret_degraded;
        // APOGEE_V1 D6.1:启动生效档设置调和(请求体上限 ×2;axum 路由层静态件,
        // 无法逐请求热换 —— PUT 附 `restart_required` 诚实登记)
        state.apply_startup_settings().await;
        // CURIUM D6(CU-13):热路径设置快照首次装载(fallback → 真实库值;
        // 此后 admin 写后热交换 + 60s 维护兜底,请求路径零回源)。
        state.platform.reload_gateway_settings().await;
        // WO-141 令⑤:响应压缩开关启动装载(进程内缓存;管理端写路径同步翻转)
        db::settings::init_response_compression_cache(&state.platform.pool).await;
        // STACK_V1 S5.2:热路径 settings 快照首次装载(冷启动 = 内置默认,
        // 随后从 DB 覆盖;写路径 commit 后再热交换)
        // APOGEE_V1 D5(D-3):受信代理 CIDR 启动调和 —— settings 键为运行时
        // 唯一事实源(缺行以 env 播种;信任边界热换页进统一鉴权关节)
        match state.reconcile_trusted_proxies().await {
            Ok(n) => tracing::info!(
                trusted_cidrs = n,
                "trusted proxy cidrs reconciled from settings"
            ),
            Err(e) => tracing::error!(error = %e, "failed to reconcile trusted proxy cidrs"),
        }
        // PLUMBUM_V1 D4(第七十一次业主令⑫ / 审计 PB-64):设置域自洽巡检
        // (只报告、不修复、不阻断启动)。库内自相矛盾在旧形态会让 `/public/config`
        // 与 `GET /admin/settings` 同时 500(前端壳起不来、管理端也改不回去);
        // 现由三件闭环:P0 写侧合并校验(不可再写坏)+ 读出面降级(壳照常起)
        // + 本条启动告警(存量/人工改库指名到键)。
        {
            let issues =
                hermes_router_account::settings::integrity_issues(&state.platform.pool).await;
            if !issues.is_empty() {
                tracing::error!(
                    keys = ?issues,
                    "settings integrity check failed; repair by PUT /admin/settings with consistent values"
                );
            }
        }
        // SUMMIT_V1 D1:速率键播种(seed_rate_limits)随系统默认限速退役 ——
        // 限额唯一事实源 = 用户生效订阅的计划(VERTEX_V1 D6:内置默认计划概念
        // 退役,无订阅 = 推理准入 403,不存在回落锚)。
        // 旧调用分类在离线转换中保留；启动期不重写不可变历史记录。
        // DARMSTADIUM_V1 D7(TG06/F4):兑换码明文 → hash/cipher/hint 回填 ——
        // 幂等扫描(WHERE code_hash IS NULL 自空转,零标记位);首航清算历史行
        // 并就地置 code = NULL(列退役留待后续批次);失败明文原样保留,
        // 下次启动重试(禁半回填态)。
        match state.backfill_redeem_code_ciphers().await {
            Ok(n) if n > 0 => {
                tracing::info!(
                    rows = n,
                    "redeem codes backfilled to code_hash+code_cipher(+hint); plaintext column nulled"
                )
            }
            Ok(_) => {}
            Err(e) => tracing::error!(
                error = %e,
                "failed to backfill redeem code ciphers; plaintext rows left as-is \
                 (fail-closed, retries on next boot)"
            ),
        }
        // FERRUM_V1 D3:内置接入点启动对齐随单驱动退役(universal 无内置模板)。
        // PORTAL_V3 D9:启动时从 DB 装载启用发件账号热重建发送池
        // (解密失败/主密钥缺失的账号 fail-closed 跳过,见 db::mail_senders)。
        // CURIUM_V1 D1(CU-05):跳过数入 boot 事实(/ready 出参),禁静默。
        match state.reload_sender_pool().await {
            Ok(report) => {
                state.platform.boot.mail_sender_decrypt_skipped = report.decrypt_skipped as u64;
                if report.decrypt_skipped > 0 {
                    tracing::error!(
                        skipped = report.decrypt_skipped,
                        loaded = report.loaded,
                        "mail senders loaded with decrypt failures; skipped accounts are \
                         unavailable (see /ready)"
                    );
                }
                if report.loaded > 0 {
                    tracing::info!(senders = report.loaded, "mail sender pool loaded");
                } else {
                    tracing::info!(
                        "no mail sender configured; email sending unavailable until configured"
                    );
                }
            }
            Err(e) => tracing::error!(error = %e, "failed to load mail sender pool"),
        }
        // HYDRARGYUM_V1 D5(第七十次业主令① / 审计 V-006):启动装载账号禁用窗。
        // 事实源 = `upstream_account_blocks`;缓存为空表时此处即「重启后禁用窗仍在」
        // 的唯一保证(维护闸 60s 同步是后续收敛,不是首次装载)。
        state.sync_account_blocks().await;
        // HYDRARGYUM_V1 D6(第七十次业主令③):错误契约登记簿启动装载
        // (热路径零逐请求回源;空表 = fail-open 不判越界)
        // ORBIT_V1 D2:启动装载生效邮件模板集(空 = 纯内置默认;
        // 编译失败的槽位 fail-closed 跳过,见 account::templates)
        match state.reload_template_overlay().await {
            Ok(n) if n > 0 => tracing::info!(slots = n, "mail template overlay loaded"),
            Ok(_) => tracing::info!("no active mail template set; built-in templates in effect"),
            Err(e) => tracing::error!(error = %e, "failed to load mail template overlay"),
        }
        // GRANITE_V1 D13:启动装载启用 OAuth 提供方凭据(env 装配已退役)
        // CURIUM_V1 D1(CU-05):解密跳过数入 boot 事实(/ready 出参),禁静默。
        match state.reload_oauth_registry().await {
            Ok(n) => {
                let skipped = state.platform.oauth.decrypt_skipped();
                state.platform.boot.oauth_decrypt_skipped = skipped;
                if skipped > 0 {
                    tracing::error!(
                        skipped,
                        loaded = n,
                        "oauth providers loaded with decrypt failures; skipped providers are \
                         unavailable (see /ready)"
                    );
                }
                if n > 0 {
                    tracing::info!(providers = n, "oauth providers loaded");
                } else {
                    tracing::info!("no oauth provider enabled; configure via admin console");
                }
            }
            Err(e) => tracing::error!(error = %e, "failed to load oauth providers"),
        }
        // OPAL_V1 D11:启动装载客户端身份白名单(DB ∪ 内置兜底;管理写后热重建,
        // 未装载前分类为纯内置面 —— 该面与静态 classify 全等,冷启动零风险)
        match state.reload_client_registry().await {
            Ok(n) => tracing::info!(rows = n, "client whitelist registry loaded"),
            Err(e) => tracing::error!(error = %e, "failed to load client whitelist registry"),
        }
        // 白名单装载仅影响新调用分类，历史分类保持受理时快照。
        match hermes_router_usage_sqlite::vendor_registry::reload(&state.platform.pool).await {
            Ok(n) => tracing::info!(rows = n, "model vendor registry loaded"),
            Err(e) => tracing::error!(error = %e, "failed to load model vendor registry"),
        }
        let app = build_app(state.clone());
        Ok(Self {
            state,
            app,
            db_lease,
        })
    }

    /// TUNGSTEN_V1 D17:邮件 outbox **投递** worker(30s 节奏;退避重投 +
    /// 死信判定在仓储层)。H7.2:5s→30s 降空闲唤醒;空队列每 tick 仅一次索引点查。
    /// TERRA_V1 D8-4:小时级**终态清理**不再由本函数自持 spawn,已归口
    /// `maintenance::registry()` 的 `mail_outbox_purge` 低频闸(调度单点)。
    pub fn spawn_mail_outbox_worker(&self) {
        let state = self.state.clone();
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(std::time::Duration::from_secs(30));
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                ticker.tick().await;
                let now = hermes_core_primitives::time::now_epoch();
                let master_key = state.master_secret();
                match hermes_router_account::mail_outbox::deliver_due(
                    &state.platform.pool,
                    state.platform.mailer.as_ref(),
                    &master_key,
                    now,
                    20,
                )
                .await
                {
                    Ok(n) if n > 0 => tracing::debug!(delivered = n, "mail outbox delivered"),
                    Ok(_) => {}
                    Err(e) => tracing::error!(error = %e, "mail outbox deliver failed"),
                }
            }
        });
    }

    /// CALL_LEDGER_DECOUPLE_V1: single async settlement worker. It claims
    /// durable intents and owns every wallet/ledger write outside the request
    /// transaction.
    pub fn spawn_settlement_worker(&self) {
        hermes_router_gateway::usage::settlement::spawn(self.state.platform.pool.clone());
    }

    /// COLD_ARCHIVE_V1: hourly bounded cold-archive pass. Kept separate from
    /// the maintenance registry because the ATTACH connection makes the
    /// boxed `for<'a>` task future overly conservative; an owned-pool worker
    /// has the same cadence and no lifetime coupling.
    pub fn spawn_archive_worker(&self) {
        let pool = self.state.platform.pool.clone();
        let database_url = self.state.platform.config.database_url.clone();
        tokio::spawn(async move {
            // First pass after one hour: an immediate boot-time pass competes with
            // startup migration/seeding for the single SQLite writer.
            let every = std::time::Duration::from_secs(3600);
            let mut ticker = tokio::time::interval_at(tokio::time::Instant::now() + every, every);
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                ticker.tick().await;
                let now = hermes_core_primitives::time::now_epoch();
                match hermes_router_gateway::db::archive::run(&pool, &database_url, now).await {
                    Ok(Some(report)) => tracing::info!(
                        rows = report.rows,
                        max_id = report.max_id,
                        path = %report.path.display(),
                        "call log archive pass completed"
                    ),
                    Ok(None) => {}
                    Err(e) => tracing::error!(error = %e, "call log archive pass failed"),
                }
            }
        });
    }

    /// 维护调度器(PLATINUM_V1 D13 注册制):双闸节奏(60s 高频 / 3600s 低频)
    /// 为调度器唯一知识;任务集与域闭包 = [`maintenance::registry`] 注册面。
    /// APOGEE_V1 D5.1:限流桶清扫须高频(内存有界),checkpoint 低频 ——
    /// 节奏归属随任务自声明,调度器零域感知。
    pub fn spawn_maintenance(&self) {
        // 启动期一次性归还:初始化/播种释放的段立刻还给 OS,给空载私有 RSS
        // 留出余量(10MiB 门禁;THP 关闭后峰值只差几十 KB)。
        unsafe { libmimalloc_sys::mi_collect(true) };
        // worker/DB 线程在启动后才分配各自的 allocator 段:等一拍再强制回收,
        // 把空载私有 RSS 从 10.9MiB 压回预算内。
        tokio::spawn(async {
            tokio::time::sleep(std::time::Duration::from_millis(1200)).await;
            unsafe { libmimalloc_sys::mi_collect(true) };
        });
        let state = self.state.clone();
        // WO-123 G-03:逐任务超时 = 所属闸周期(任务跑不过自己节奏 = 病态;
        // 硬切安全 —— 任务体全部为 sweep/巡检,DB 事务原子,中断即回滚)。
        for frequency in [true, false] {
            let tasks: Vec<&'static maintenance::MaintenanceTask> = maintenance::registry()
                .iter()
                .filter(|t| t.high_frequency == frequency && !t.exclusive)
                .collect();
            if tasks.is_empty() {
                continue;
            }
            let state = state.clone();
            let period = if frequency { 60 } else { 3600 };
            tokio::spawn(async move {
                // PF-02(O-85):首 tick 立即触发会让重启后立刻满载跑巡检(启动
                // 序列已先行装载),Burst 默认还会把漏掉的 tick 补跑成风暴;
                // 丢弃首个立即 tick + Delay = 漏掉就顺延,不补跑。
                let mut ticker = tokio::time::interval(std::time::Duration::from_secs(period));
                ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                ticker.tick().await;
                loop {
                    ticker.tick().await;
                    for task in &tasks {
                        run_task_guarded(task, &state, std::time::Duration::from_secs(period))
                            .await;
                    }
                }
            });
        }
        // WO-123 N-4:独占道任务(payment_reconcile = 串行 HTTP 出站,最坏
        // 100 候选 × 10s 请求超时)各跑各的 ticker —— 与闸内任务并行,不再
        // 拖垮限流清扫/账号同步;挂死守卫 = 20 分钟(纯读探针,请求级已有 10s 超时)。
        for task in maintenance::registry().iter().filter(|t| t.exclusive) {
            let state = state.clone();
            let period = if task.high_frequency { 60 } else { 3600 };
            tokio::spawn(async move {
                let mut ticker = tokio::time::interval(std::time::Duration::from_secs(period));
                ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                ticker.tick().await;
                loop {
                    ticker.tick().await;
                    run_task_guarded(task, &state, std::time::Duration::from_secs(1200)).await;
                }
            });
        }
    }

    pub async fn serve(
        self,
        addr: &str,
        shutdown: impl std::future::Future<Output = ()> + Send + 'static,
    ) -> Result<(), String> {
        let listener = tokio::net::TcpListener::bind(addr)
            .await
            .map_err(|e| format!("failed to bind {addr}: {e}"))?;
        tracing::info!("hermes-router gateway listening on {}", addr);
        // O-88:连接排空 3s + 用量冲刷 2s 双预算;超预算强收剩余连接但照常执行冲刷,
        // 避免 docker stop 缺省 10s 期满才 SIGKILL(实测停机 10–11s 根因)。
        const CONN_DRAIN_BUDGET: std::time::Duration = std::time::Duration::from_secs(3);
        const FLUSH_BUDGET: std::time::Duration = std::time::Duration::from_secs(2);
        let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
        let signaled = async move {
            shutdown.await;
            tracing::info!("shutdown signal received; draining connections");
            let _ = stop_tx.send(());
        };
        let server = axum::serve(
            listener,
            self.app
                .into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .with_graceful_shutdown(signaled);
        let watchdog = async move {
            if stop_rx.await.is_err() {
                std::future::pending::<()>().await;
            }
            tokio::time::sleep(CONN_DRAIN_BUDGET).await;
        };
        tokio::select! {
            served = server => served.map_err(|e| format!("server error: {e}"))?,
            _ = watchdog => tracing::warn!(
                budget_ms = CONN_DRAIN_BUDGET.as_millis() as u64,
                "connection drain budget exhausted; dropping remaining connections"
            ),
        }
        tracing::info!("draining usage pipeline...");
        if tokio::time::timeout(FLUSH_BUDGET, self.state.shutdown())
            .await
            .is_err()
        {
            tracing::warn!(
                budget_ms = FLUSH_BUDGET.as_millis() as u64,
                "usage pipeline drain budget exhausted"
            );
        }
        // NEPTUNIUM_V1 D10c(业主令⑧):退出前把**已计入内存**的错误规则命中
        // 增量显式合并写回一次(维护闸 60s 一冲;停机路径不丢已计数)。
        match hermes_router_gateway::db::routing_policies::flush_error_rule_hits(
            &self.state.platform.pool,
        )
        .await
        {
            Ok(0) => {}
            Ok(rows) => tracing::info!(rows, "error rule hit counts flushed on shutdown"),
            Err(e) => tracing::error!(
                error = %e,
                "error rule hit flush on shutdown failed; in-memory counts dropped"
            ),
        }
        tracing::info!("gateway exited cleanly");
        Ok(())
    }
}

/// 构造全部编译期驱动(RECTIFY_V3 D12:inventory 自注册收集 —— 本函数
/// **不具名任何厂商**;拆卸某驱动 = 根 [workspace.dependencies] 行删除 + members
/// 行退役 + bundle extern 行删除,零源码改动。protocols/* 脚手架不注册)。
/// APOGEE_V1 D6.2:`connect_timeout_secs` = settings 键启动读一次(启动生效档)。
/// HAFNIUM_V1 D4:按 `manifest.transport` 声明分派注入哪把 client
/// (`http1_only` = 禁 h2 档;驱动零分支,声明 = 实现,C10 不破 ——
/// 两把 client 仍全部产自本装配函数)。
fn build_drivers(connect_timeout_secs: u64) -> Vec<(bool, Arc<dyn hermes_core_drivers::Driver>)> {
    // 单一接线点(幂等空钩子;驱动 rlib 由 bundle 的 extern crate 强制链接)
    hermes_router_driver_bundle::link();
    // BOHRIUM_V1 D5(令⑤,契约 §B1-4/V-BH4):代理客户端工厂随启动注入连接
    // 超时(与直连同档;socks5h/无总超时/LRU24 判据见 trait::proxy 模块头)。
    hermes_core_drivers::proxy::init(connect_timeout_secs);
    // P5:宿主品牌 UA 注入(RC 缺省中立 hermes-core/x;MEITNERIUM M15 代位 hack 正式退役)
    hermes_core_drivers::proxy::init_with_ua(
        connect_timeout_secs,
        &format!("hermes-router-gateway/{}", env!("CARGO_PKG_VERSION")),
    );
    // WO-156 D8:传输档 × 证书校验四把 client(h1/h2 × verify on/off);
    // 驱动 zero-branch(声明 = 实现),实例 tls_verify 决定取哪一档。
    let client_for = |http1_only: bool, verify: bool| {
        let mut b = reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(connect_timeout_secs))
            .pool_max_idle_per_host(16)
            .user_agent(format!(
                "hermes-router-gateway/{}",
                env!("CARGO_PKG_VERSION")
            ));
        if http1_only {
            b = b.http1_only();
        }
        if !verify {
            b = b.danger_accept_invalid_certs(true);
        }
        b.build().expect("failed to build http client")
    };
    let on_h2 = client_for(false, true);
    let on_h1 = client_for(true, true);
    let off_h2 = client_for(false, false);
    let off_h1 = client_for(true, false);
    let mut drivers: Vec<(bool, Arc<dyn hermes_core_drivers::Driver>)> = Vec::new();
    for reg in hermes_core_drivers::registrations() {
        let transport = reg.manifest.transport.copied().unwrap_or_default();
        let verified = if transport.http1_only { &on_h1 } else { &on_h2 };
        drivers.push((true, (reg.build)(verified.clone())));
        // 自管 TLS 的旁路(bunproxy)声明不支持 ⇒ 只建校验档,实例写 false 被拒。
        if transport.tls_verify_supported {
            let unverified = if transport.http1_only {
                &off_h1
            } else {
                &off_h2
            };
            drivers.push((false, (reg.build)(unverified.clone())));
        }
    }
    tracing::info!(
        drivers = ?drivers
            .iter()
            .filter(|(verify, _)| *verify)
            .map(|(_, d)| d.name())
            .collect::<Vec<_>>(),
        "drivers initialized (inventory; tls verify on/off variants)"
    );
    drivers
}

/// 单任务执行守卫(WO-123 G-03)。
///
/// 超时硬切 + 慢任务告警。超时上限 = 所属闸周期(串行闸)/ 挂死守卫(独占道)。
/// 中断安全 —— 任务体全部为 sweep/巡检,DB 事务原子,中断即回滚,HTTP 探针
/// 请求级自带超时。
async fn run_task_guarded(
    task: &'static maintenance::MaintenanceTask,
    state: &AppState,
    cap: std::time::Duration,
) {
    let started = std::time::Instant::now();
    match tokio::time::timeout(cap, task.execute(state)).await {
        Ok(()) => {
            let elapsed = started.elapsed();
            if elapsed > cap / 2 {
                tracing::warn!(
                    task = task.name,
                    elapsed_ms = elapsed.as_millis() as u64,
                    "maintenance task slow"
                );
            }
        }
        Err(_) => {
            tracing::error!(
                task = task.name,
                cap_secs = cap.as_secs(),
                "maintenance task timeout"
            );
        }
    }
}

/// TENNESSINE_V1 D4(第一百一十六次业主令①②,全舰队一致性):**声明⇄流型**
/// 逐驱动对账 —— 装配层是唯一链接全舰队的 crate(inventory 链接期收集),
/// 单驱动 crate 内断言有漏网面:
/// 某驱动即因断言缺位而漂移潜伏(声明 `oauth`=授权码 ⇄ 流型 `[device_code]`,
/// TENNESSINE_V1 立项审计 A5)。本测试封死该面:
/// * 任一驱动声明 OAuth 族 ⇒ 必有铸造腿注册(zcode V-019「声明不可达」同形)+ 逐腿一致;
/// * 任一 OAuth 注册 ⇒ 必服务至少一名在册驱动(死注册 = 不可达铸造腿)。
#[cfg(test)]
mod fleet_consistency {
    use hermes_core_drivers::{
        self, credential_acquisition_flow_mismatches, CredentialAcquisition,
    };

    #[test]
    fn fleet_wide_credential_acquisition_matches_oauth_flows() {
        let registrations: Vec<_> = hermes_core_drivers::registrations().collect();
        let oauth: Vec<_> = hermes_core_drivers::upstream_oauth_registrations().collect();
        assert!(!registrations.is_empty(), "驱动注册不可为空(链接面断裂)");
        for reg in registrations.iter() {
            let m = &reg.manifest;
            let declares_oauth_family = m
                .credential_acquisition
                .iter()
                .any(|a| !a.is_paste() && *a != CredentialAcquisition::CaptchaGated);
            let served: Vec<_> = oauth
                .iter()
                .filter(|o| {
                    o.provider.vendor() == m.name || o.provider.vendor_aliases().contains(&m.name)
                })
                .collect();
            if declares_oauth_family {
                assert!(
                    !served.is_empty(),
                    "`{}` 声明 OAuth 族但零铸造腿注册(声明不可达,zcode V-019 同形)",
                    m.name
                );
                for o in &served {
                    let bad = credential_acquisition_flow_mismatches(
                        m.credential_acquisition,
                        o.provider.flows(),
                    );
                    assert!(
                        bad.is_empty(),
                        "`{}` ⇄ OAuth 提供方 `{}` 声明⇄流型不一致: {bad:?}",
                        m.name,
                        o.provider.id()
                    );
                }
            }
        }
        for o in &oauth {
            let served = [o.provider.vendor()]
                .into_iter()
                .chain(o.provider.vendor_aliases().iter().copied())
                .any(|v| registrations.iter().any(|r| r.manifest.name == v));
            assert!(
                served,
                "OAuth 提供方 `{}` 不服务任何在册驱动(死注册)",
                o.provider.id()
            );
        }
    }

    /// 标准驱动 fleet 金丝:12 个驱动 crate,注册行 14(agnes/opencode 门面另计);
    /// 本仓只注册 `OpenApi` 驱动。
    #[test]
    fn fleet_wide_driver_type_closed_set() {
        let registrations: Vec<_> = hermes_core_drivers::registrations().collect();
        // 14 = 12 crate 闭集 + 两枚派生门面(agnes-intl/cn、opencode-zen/go 各计)。
        let names: std::collections::BTreeSet<_> =
            registrations.iter().map(|r| r.manifest.name).collect();
        assert!(
            registrations.len() >= 14 && names.len() >= 14,
            "驱动注册面下限 14(实测 {} 行 / {} 名)",
            registrations.len(),
            names.len()
        );
        for reg in &registrations {
            assert_eq!(
                reg.manifest.driver_type,
                hermes_core_drivers::DriverType::OpenApi,
                "`{}` 只允许标准开放协议驱动",
                reg.manifest.name
            );
        }
    }

    /// 派生 UA 策略支持集(声明 = 实现):
    /// * 非标准驱动 ⇒ 恰 `[BuiltIn]`(改写一律无效);
    /// * `OpenApi` 有内置 UA ⇒ `[GatewayDefault, BuiltIn, Custom, Passthrough]`;
    /// * `OpenApi` 无内置 UA ⇒ `[GatewayDefault, Custom, Passthrough]`。
    ///
    /// 缺省恒 `GatewayDefault`(2026-12-12 业主令③)。
    #[test]
    fn fleet_wide_ua_strategy_support_set() {
        use hermes_core_drivers::{DriverType, UaStrategy};
        let names: Vec<&str> = hermes_core_drivers::registrations()
            .map(|r| r.manifest.name)
            .collect();
        assert!(
            names.contains(&"opencode-zen") && names.contains(&"opencode-go"),
            "OpenCode 双门面必须由本仓驱动集注册"
        );
        assert!(
            !names.contains(&"agnes"),
            "agnes 基座应保持退役(双门面在册)"
        );
        for reg in hermes_core_drivers::registrations() {
            let m = &reg.manifest;
            let supported = m.supported_ua_strategies();
            // 非标准类型不在公开面注册;扩展驱动自行持有其 UA 契约。
            if m.driver_type == DriverType::OpenApi {
                let expected: &[UaStrategy] = if m.builtin_user_agent().is_some() {
                    &[
                        UaStrategy::GatewayDefault,
                        UaStrategy::BuiltIn,
                        UaStrategy::Custom,
                        UaStrategy::Passthrough,
                    ]
                } else {
                    &[
                        UaStrategy::GatewayDefault,
                        UaStrategy::Custom,
                        UaStrategy::Passthrough,
                    ]
                };
                assert_eq!(
                    supported, expected,
                    "`{}`(openapi)UA 支持集与内置 UA 声明不符;实得 {supported:?}",
                    m.name
                );
                assert_eq!(
                    m.default_ua_strategy(),
                    UaStrategy::GatewayDefault,
                    "`{}`(openapi)缺省必须是 Hermes Core 网关 UA",
                    m.name
                );
            }
        }
    }
}
