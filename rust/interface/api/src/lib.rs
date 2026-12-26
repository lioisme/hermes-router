//! hermes-router 网关库:路由组装与共享状态(供 bootstrap、server 与集成测试复用)。
//!
//! 分层(BP §3.1):API 网关层(axum Router + JWT + 限流 + 静态托管)
//! → 虚拟模型路由层(`router::ModelInvoker`,强制计费)
//! → 驱动层(`hermes-router-drivers-*`,纯协议适配)→ 外部服务商。

// `settings_payload` 单 `json!` 字面量键值对多(APOGEE D6 上游超时四键并入),
// 触发 serde_json 宏递归默认上限;官方推荐解法 = 提升 crate 递归限制。
#![recursion_limit = "256"]

pub mod api;
pub mod auth;
pub mod catalog;
pub mod client_ip;
pub mod config;
pub mod db;
pub mod db_init;
// WO-164 令③:调试模式原始报文留存(推理入口中间件 + 独立 writer)
pub mod debug_capture;
// WO-146 C-T7:堆剖析观测面(heap_profiling feature 门控;缺省关 = 零发布影响)
#[cfg(feature = "heap_profiling")]
pub mod heap_profiling;
pub mod metrics;
// BISMUTH_V1:支付协议防腐层(GMPay/EPay 适配器;零 SQL 零业务判定,§7.4)
pub mod payment;
// TOPAZ_V1 D3:模型原价同步器(双源适配器;出站复用 AppState.http,V304)
pub mod price_sync;
pub mod rates;
// UNTRIPENTIUM_V1(133次令⑧):读面同键单飞(只读聚合 GET 并发合并)
pub mod repo_stats;
pub mod router;
#[cfg(test)]
pub mod tests_support;
pub mod usage;
pub mod utils;
pub mod web;

pub use config::Config;
// GADOLINIUM_V1 D4:平台半边状态权威定义位迁 platform crate(网关 re-export;
// 组合根构造 AppState::new 组装 platform::PlatformState)。
pub use hermes_router_platform::error::GatewayError;
pub use hermes_router_platform::{BootFacts, PlatformLimiters, PlatformState};
// POLONIUM_V1 D7a:进程级观测入口再导出(`hermes-router-platform` 的 metrics 含
// `install_panic_hook`;server 二进制只依赖 gateway ⇒ 由此单点可达)。
// 别名 `platform_metrics` 是必需的:本 crate 另有同名 `mod metrics`(网关侧 counters)。
pub use hermes_router_platform::metrics as platform_metrics;

use axum::extract::{
    ConnectInfo, DefaultBodyLimit, FromRef, FromRequestParts, MatchedPath, Request, State,
};
use axum::http::HeaderMap;
use axum::response::IntoResponse;
use axum::routing::{delete, get, post};
use axum::Router;
use hermes_core_drivers::Protocol;
use sqlx::SqlitePool;
use std::sync::Arc;
use std::time::Instant;
use tower_http::trace::TraceLayer;

use crate::router::record::UsageSink;
use crate::router::{DriverRegistry, ModelInvoker};
use hermes_router_usage_sqlite::SqliteUsageReporter;

#[derive(Clone)]
/// 组合根容器(PLATINUM_V1 D15 原登记;GADOLINIUM_V1 D3 升格):
/// AppState 退为**两域状态的纯聚合**——平台半边 [`PlatformState`] 与业务
/// 半边 [`BusinessState`] 各自持真实字段集;本结构只做组装与双投影
/// (`FromRef`),不再承载任何新字段。字段级属主裁决见各状态类型 doc。
pub struct AppState {
    /// 平台半边(通用域呈现/治理:身份·邮件·经济·OAuth·设置·运维·支付呈现)。
    pub platform: PlatformState,
    /// 业务半边(AI 网关:推理编排·路由·账本·驱动·限流枢纽)。
    pub business: BusinessState,
}

// ─── 平台端口实现(GADOLINIUM_V1 D4;组合根单点)────────────────────────────
// PlatformState 的跨域端口全部在组合根实现:业务/统计核心符号(usage/
// virtual_models/api_keys/iam/db_init)在本 crate 合法,platform crate 禁之。

/// 组合根端口束(IRIDIUM_V1 令⑩:零缓存 ⇒ 端口束无状态,全部静态委托)。
struct GatewayPlatformPorts;

/// UNPENTENNIUM D6(业主令⑤):用户维预聚合墓碑端口实现 —— 归因 SQL 单源 =
/// usage-sqlite(`unbind_rollup_user_tx`);platform 禁 usage 反向边(ND-04/GD-01)
/// ⇒ 经端口束注入(与五端口同 DIP 形态)。
#[async_trait::async_trait]
impl hermes_router_platform::ports::RollupTombstonePort for GatewayPlatformPorts {
    async fn unbind_user_tx(
        &self,
        conn: &mut sqlx::SqliteConnection,
        user_id: &str,
    ) -> sqlx::Result<()> {
        hermes_router_usage_sqlite::call_logs::unbind_rollup_user_tx(conn, user_id).await
    }
}

#[async_trait::async_trait]
impl hermes_router_platform::ports::ApiKeyCountPort for GatewayPlatformPorts {
    async fn count_for_user(&self, pool: &sqlx::SqlitePool, user_id: &str) -> sqlx::Result<i64> {
        db::api_keys::count_for_user(pool, user_id).await
    }
}

#[async_trait::async_trait]
impl hermes_router_platform::ports::ClientRegistryPort for GatewayPlatformPorts {
    async fn reload_client_registry(&self, pool: &sqlx::SqlitePool) -> sqlx::Result<usize> {
        let n = hermes_router_usage_sqlite::client_registry::reload(pool).await?;
        Ok(n)
    }
    async fn reload_vendor_registry(&self, pool: &sqlx::SqlitePool) -> sqlx::Result<usize> {
        let n = hermes_router_usage_sqlite::vendor_registry::reload(pool).await?;
        Ok(n)
    }
}

impl hermes_router_platform::ports::OAuthBasePort for GatewayPlatformPorts {
    fn resolve_oauth_base(
        &self,
        public_base_url: Option<&str>,
        headers: &axum::http::HeaderMap,
        peer_trusted: bool,
    ) -> Option<(String, bool)> {
        hermes_router_iam::resolve_oauth_base(public_base_url, headers, peer_trusted)
    }
}

impl hermes_router_platform::ports::ProtocolCatalogPort for GatewayPlatformPorts {
    fn protocol_specs(&self) -> Vec<(String, String, String)> {
        let mut out: Vec<(String, String, String)> = api::protocols::PROTOCOL_REGISTRY
            .iter()
            .map(|s| {
                (
                    s.protocol.as_str().to_string(),
                    String::new(),
                    s.ingress_prefix.to_string(),
                )
            })
            .collect();
        // HYDRARGYUM_V1 D8(第七十次业主令① / 审计 V-011):仅入口面协议同表登记
        // ⇒ 与四协议共用同一启停键空间、同一条 PUT 白名单与同一个设置页控件面
        // (不新造第二套开关;语义论证见 `INGRESS_ONLY_PROTOCOLS`)。
        out.extend(
            api::protocols::INGRESS_ONLY_PROTOCOLS
                .iter()
                .map(|(wire, prefix)| (wire.to_string(), String::new(), prefix.to_string())),
        );
        out
    }
}

#[async_trait::async_trait]
impl hermes_router_platform::ports_db_init::DeploymentPort for GatewayPlatformPorts {
    fn schema_generation(&self) -> i64 {
        db_init::SCHEMA_GENERATION
    }
    async fn checkpoint_wal(
        &self,
        pool: &sqlx::SqlitePool,
        threshold_bytes: i64,
    ) -> sqlx::Result<(i64, bool)> {
        db_init::checkpoint_wal(pool, threshold_bytes).await
    }
    async fn quick_check(&self, pool: &sqlx::SqlitePool) -> bool {
        db_init::quick_check(pool).await
    }
}

/// 业务半边(AI 网关:推理编排环与账本/驱动/限流枢纽)。
/// 平台呈现处理器引用本类型字段 = 编译失败(泛型状态隔离)。
#[derive(Clone)]
pub struct BusinessState {
    // owner: Shared(单一 SQLite 池)
    pub pool: SqlitePool,
    /// CURIUM D6(CU-13):热路径设置快照(与 PlatformState 共享同一 ArcSwap;
    /// 平台半边权威 reload,业务半边只读消费)。
    pub gateway_settings:
        Arc<arc_swap::ArcSwap<hermes_router_platform::db::settings::GatewaySnapshot>>,
    /// FENCE_V3: compiled fence runtime derived cache (config change reloads on demand).
    pub(crate) fence_runtime: Arc<crate::api::fence_response::FenceRuntimeCache>,
    /// 匿名公开配置缓存(与 PlatformState 同一实例;ingress/OAuth 写后失效)。
    pub public_config: Arc<hermes_router_platform::cache::TtlCache<serde_json::Value>>,
    /// 身份域 OAuth 注册表(绑定令牌续期;与 PlatformState 同一实例)。
    // owner: Shared(身份域凭据快照)
    pub oauth: Arc<hermes_router_oauth::OAuthRegistry>,
    // owner: Shared(进程配置)
    pub config: Config,
    // owner: Shared(四密文域共享)
    pub master_secret: Arc<parking_lot::RwLock<zeroize::Zeroizing<String>>>,
    // owner: Shared(鉴权关节)
    pub auth: hermes_router_http_auth::HttpAuth,
    // owner: Shared(观测横切)
    pub metrics: metrics::Metrics,
    // owner: Shared(管理面出站 HTTP 单源)
    pub http: reqwest::Client,
    /// APOGEE_V1 D5:限流枢纽(推理/auth/redeem/payment_notify/rankings_anon
    /// 五实例 + TPM 窗口唯一持有者)。
    // owner: Business(推理与全域节流枢纽)
    pub rates: hermes_core_primitives::RateGovernor,
    /// 驱动注册表:仅 ModelInvoker 可达(BP §6.2)。
    // owner: Business(驱动域)
    pub(crate) registry: DriverRegistry,
    /// 唯一虚拟模型调用入口(BP §6.2)。
    // owner: Business(推理入口)
    pub(crate) invoker: Arc<ModelInvoker>,
    /// 用量报告器(BP §8.1 UsageReporter 接口)。
    // owner: Business(业务用量账落账)
    pub reporter: Arc<dyn UsageSink>,
    /// PRASEODYMIUM_V1 D7:决策链 Sink 持位(观测面)。
    // owner: Business(决策链观测)
    pub decision_sink: Arc<crate::router::decision::DbDecisionSink>,
    /// APOGEE_V1 D6.1:推理面请求体上限(启动生效档)。
    // owner: Business(推理面容量)
    pub body_limit_gateway_bytes: usize,
    /// WO-164 令③:调试报文捕获有界队列(独立 writer;关闭时零开销)。
    // owner: Business(观测面)
    pub debug_capture: debug_capture::Handle,
}

/// 平台域投影(GADOLINIUM_V1 D3):axum 泛型状态分域的编译期承载 ——
/// `Router<PlatformState>` 上的处理器只能取到本状态;引用业务半边字段
/// (invoker/registry/reporter/decision_sink)直接编译失败(原 PLATINUM D15
/// 类型视图升格为真实状态,§8.5 二期刀口兑现第一步)。
impl axum::extract::FromRef<AppState> for PlatformState {
    fn from_ref(app: &AppState) -> Self {
        app.platform.clone()
    }
}

/// 业务域投影(同上;`Router<BusinessState>` 上的推理/账本/路由治理处理器)。
impl axum::extract::FromRef<AppState> for BusinessState {
    fn from_ref(app: &AppState) -> Self {
        BusinessState {
            gateway_settings: app.business.gateway_settings.clone(),
            fence_runtime: app.business.fence_runtime.clone(),
            public_config: app.business.public_config.clone(),
            oauth: app.business.oauth.clone(),
            pool: app.business.pool.clone(),
            config: app.business.config.clone(),
            master_secret: app.business.master_secret.clone(),
            auth: app.business.auth.clone(),
            metrics: app.business.metrics.clone(),
            http: app.business.http.clone(),
            rates: app.business.rates.clone(),
            registry: app.business.registry.clone(),
            invoker: app.business.invoker.clone(),
            reporter: app.business.reporter.clone(),
            decision_sink: app.business.decision_sink.clone(),
            body_limit_gateway_bytes: app.business.body_limit_gateway_bytes,
            debug_capture: app.business.debug_capture.clone(),
        }
    }
}

/// APOGEE_V1 D4:鉴权关节状态经 FromRef 投影(AppState 与测试装配共用)。
impl axum::extract::FromRef<AppState> for hermes_router_http_auth::HttpAuth {
    fn from_ref(app: &AppState) -> Self {
        app.platform.auth.clone()
    }
}

/// 业务半边同款投影:`Router<BusinessState>` 上的 GatewayAuth/AdminContext
/// 提取器经本实现取鉴权关节(R2a 遗留 — app.rs FromRef<BusinessState> for
/// HttpAuth 因孤儿规则须住本 crate,HttpAuth 外类型 + BusinessState 本地 = 合法)。
impl axum::extract::FromRef<BusinessState> for hermes_router_http_auth::HttpAuth {
    fn from_ref(app: &BusinessState) -> Self {
        app.auth.clone()
    }
}

impl AppState {
    /// 组装应用状态。`drivers` 由装配层以 env 凭据构造(BP §5.3)。
    /// 发送池与 mailer 在此就绪,但**启动时尚无数据**;调用方须在迁移完成后
    /// 调用 [`AppState::reload_sender_pool`] 从 DB 装载启用账号(PORTAL_V3 D9)。
    pub fn new(
        pool: SqlitePool,
        config: Config,
        drivers: Vec<Arc<dyn hermes_core_drivers::Driver>>,
    ) -> Self {
        Self::new_variants(
            pool,
            config,
            drivers.into_iter().map(|d| (true, d)).collect(),
        )
    }

    /// WO-156 D8:双档驱动注入(`true` = 校验上游证书;同驱动可有两份 client)。
    pub fn new_variants(
        pool: SqlitePool,
        config: Config,
        drivers: Vec<(bool, Arc<dyn hermes_core_drivers::Driver>)>,
    ) -> Self {
        let jwt_service = build_jwt(&config);
        let registry = DriverRegistry::new_variants(drivers);
        // BERKELIUM_V1 D5(第九十四次业主令④):限流面清零 —— RateGovernor
        // 只剩**认证安全闸一桶**(auth per-IP;登录防爆破/验证码限频为账户级
        // 安全闸,0 = 关闭);兑换/支付回调/排行榜三臂与准入双闸同批退役。
        let rates = hermes_core_primitives::RateGovernor::new();
        // UNHEXUNIUM D2:存活位在 trait 对象化前取出(装配层共享给 PlatformState;
        // /ready 判据源 —— writer 死 = 账务不可写 = not ready)。
        let usage_sink = crate::usage::SqliteUsageSink::new(Arc::new(
            // BOHRIUM D9 步骤③:归因探活端口组合根适配(usage 核心零业务表名)
            SqliteUsageReporter::spawn(
                pool.clone(),
                Arc::new(crate::usage::SqliteAttributionExistence),
                10_000,
                100,
                50,
            ),
        ));
        let usage_writer_alive = usage_sink.writer_alive();
        let reporter: Arc<dyn UsageSink> = Arc::new(usage_sink);
        // WO-164 令③:调试报文独立 writer(有界队列;关闭时中间件直接放行)
        let debug_capture = crate::debug_capture::Handle::spawn(pool.clone());
        let metrics = metrics::Metrics::new();
        // PINNACLE_V1 D0:主密钥以可热换持位贯穿 invoker(调用期解密)与池装载
        let master_secret = Arc::new(parking_lot::RwLock::new(zeroize::Zeroizing::new(
            config.channel_secret.clone(),
        )));
        // PRASEODYMIUM_V1 D7(ADR-P6):决策链 Sink 装配(批量异步;采样率
        // 设置键热改)。决策链 = 观测面,与计费 UsageSink 两表两 Sink 禁合流。
        let decision_sink = crate::router::decision::DbDecisionSink::spawn(pool.clone());
        // CURIUM D6(CU-13):热路径设置快照持位(平台半边权威;业务半边 Arc 克隆共享)
        let gateway_settings = std::sync::Arc::new(arc_swap::ArcSwap::from_pointee(
            crate::db::settings::GatewaySnapshot::fallback(),
        ));
        let public_config = std::sync::Arc::new(hermes_router_platform::cache::TtlCache::new(
            std::time::Duration::from_secs(60),
        ));
        let invoker = Arc::new(ModelInvoker::with_decision_sink(
            pool.clone(),
            registry.clone(),
            Arc::clone(&reporter),
            metrics.clone(),
            Arc::clone(&master_secret),
            std::sync::Arc::clone(&gateway_settings),
            Arc::clone(&decision_sink) as Arc<dyn crate::router::record::DecisionSink>,
        ));
        let spa = if config.static_dir.is_empty() {
            None
        } else {
            Some(web::spa_service(&config.static_dir))
        };
        // PORTAL_V3 D1/D9:发件 = 通用发送池(PoolMailer 适配);Noop 仅测试注入。
        // 池账号来自 mail_senders 表(管理端 CRUD),env SMTP 配置已退役。
        let sender_pool = Arc::new(hermes_router_mailer::SenderPool::empty());
        // ORBIT_V1 D2:模板覆盖句柄(启动时尚无数据;启动/写后由
        // reload_template_overlay 从 DB 装载生效集,空 = 纯内置默认)
        let template_overlay = Arc::new(hermes_router_account::templates::OverlayHandle::new());
        let mailer: Arc<dyn hermes_router_account::mailer::Mailer> = Arc::new(
            hermes_router_account::mailer::PoolMailer::new(sender_pool.clone())
                .with_overlay(template_overlay.clone()),
        );
        // AURUM_V1 D8 + GRANITE_V1 D13:OAuth 注册表(inventory 零具名收集);
        // 凭据治理化 —— env 装配退役,DB 密文装载 + 写后热重建
        // FOUNDRY_V1 D1:该 client 升格为 `AppState.http`(管理面出站 HTTP 单源:
        // 身份域 OAuth 注册表 + 上游凭据 OAuth 引擎共用;非 `Client::builder`,
        // 与 C10 的驱动层约束正交)。
        let http = reqwest::Client::new();
        let oauth = Arc::new(
            hermes_router_oauth::OAuthRegistry::from_inventory(
                http.clone(),
                // FORGE_V1 D7:密文原语端口(账号域实现;AAD 域单源保留)
                Arc::new(hermes_router_account::oauth_port::AccountOAuthSecretBox),
                Default::default(),
            )
            .with_master_key(config.channel_secret.clone()),
        );
        let oauth_port: std::sync::Arc<dyn hermes_router_oauth::port::OAuthAccountPort> =
            Arc::new(hermes_router_account::oauth_port::AccountOAuthPort);
        // PRISM_V1 D8:受信代理 CIDR 启动期一次解析(非法条目启动失败);
        // APOGEE D4:连同 JWT/metrics 凭证收进统一鉴权关节;
        // PLATINUM_V1 D2(J-4):凭据查找端口注入业务实现(GatewayCredentials)。
        let auth = hermes_router_http_auth::HttpAuth::new(
            pool.clone(),
            jwt_service.clone(),
            config.resolved_trusted_proxies(),
            config.metrics_token.clone(),
            std::sync::Arc::new(crate::db::api_keys::GatewayCredentials),
        );
        // GADOLINIUM_V1 D3:决策链采样旋钮 —— 平台 settings 写路径唯一触点;
        // sink 本体住业务半边,经此 Mutex 投影热改(平台零决策数据面感知)。
        let decision_sample_rate = decision_sink.sample_rate_handle();
        // CURIUM_V1 D1(令① / CU-04):主密钥来源入 boot 事实(/ready 出参;
        // 降级判定在 bootstrap 迁移后回填)。
        let boot = BootFacts {
            master_secret_source: config.channel_secret_source.clone(),
            ..Default::default()
        };
        Self {
            platform: PlatformState {
                pool: pool.clone(),
                config: config.clone(),
                boot,
                gateway_settings: std::sync::Arc::clone(&gateway_settings),
                public_config: std::sync::Arc::clone(&public_config),
                master_secret: master_secret.clone(),
                jwt: jwt_service,
                mailer,
                sender_pool,
                template_overlay,
                auth: auth.clone(),
                metrics: metrics.clone(),
                oauth: std::sync::Arc::clone(&oauth),
                oauth_port,
                http: http.clone(),
                // PALLADIUM_V1 D10b:与 flows 同层的进程内态(身份域 OAuth 在途 state)
                spa,
                // APOGEE_V1 D6.1:请求体上限 = 启动生效档;先置编译期缺省,
                // 装配层随后经 `apply_startup_settings` 自 settings 解析一次覆盖。
                body_limit_api_bytes: db::settings::BODY_LIMIT_MB_API_DEFAULT as usize
                    * 1024
                    * 1024,
                decision_sample_rate,
                // 平台侧限流器 = 枢纽同底 Arc 投影(组装期克隆,两域共享实例)
                shared_limiters: PlatformLimiters {
                    auth: rates.auth.clone(),
                    // WO-156 令①:支付域独立限流桶(身份面按用户 / 匿名面按 IP)
                    payment_create: hermes_core_primitives::ratelimit::RateLimiter::with_caps(
                        hermes_core_primitives::ratelimit::Caps::identity(),
                    ),
                    payment_notify: hermes_core_primitives::ratelimit::RateLimiter::with_caps(
                        hermes_core_primitives::ratelimit::Caps::anonymous_ip(),
                    ),
                },
                // 跨域端口持位(GADOLINIUM_V1 D4;实现 = 组合根端口束)
                client_registry: Arc::new(GatewayPlatformPorts),
                deployment: Arc::new(GatewayPlatformPorts),
                api_key_count: Arc::new(GatewayPlatformPorts),
                oauth_base: Arc::new(GatewayPlatformPorts),
                protocol_catalog: Arc::new(GatewayPlatformPorts),
                // UNPENTENNIUM D6:用户维预聚合墓碑端口束(删户同事务回填)
                rollup_tombstone: Arc::new(GatewayPlatformPorts),
                // UNHEXUNIUM D2:usage writer 存活位共享(/ready 判据源)
                usage_writer_alive: Arc::clone(&usage_writer_alive),
            },
            business: BusinessState {
                gateway_settings: std::sync::Arc::clone(&gateway_settings),
                fence_runtime: std::sync::Arc::new(
                    crate::api::fence_response::FenceRuntimeCache::default(),
                ),
                public_config: std::sync::Arc::clone(&public_config),
                oauth: std::sync::Arc::clone(&oauth),
                pool,
                config,
                master_secret,
                auth,
                metrics,
                http,
                rates,
                registry,
                invoker,
                reporter,
                decision_sink,
                body_limit_gateway_bytes: db::settings::BODY_LIMIT_MB_GATEWAY_DEFAULT as usize
                    * 1024
                    * 1024,
                debug_capture,
            },
        }
    }

    /// APOGEE_V1 D6.1:「启动生效档」设置调和(装配层在 `build_app` 前调用一次)。
    ///
    /// 覆盖 `body_limit_mb_gateway` / `body_limit_mb_api` 两项 —— 它们是 axum
    /// `DefaultBodyLimit` 路由层静态件,无法逐请求热换;管理台 PUT 后须重启
    /// 方生效(PUT 响应附 `restart_required: true`)。读取失败保留编译期缺省
    /// (fail-safe:不因 settings 故障阻断启动)。
    pub async fn apply_startup_settings(&mut self) {
        if let Ok(mb) = db::settings::body_limit_mb_gateway(&self.business.pool).await {
            self.business.body_limit_gateway_bytes = mb as usize * 1024 * 1024;
        }
        if let Ok(mb) = db::settings::body_limit_mb_api(&self.platform.pool).await {
            self.platform.body_limit_api_bytes = mb as usize * 1024 * 1024;
        }
    }

    // SUMMIT_V1 D1:GRANITE 时代的速率键首启播种已随系统默认限速整体退役 ——
    // 推理限额唯一事实源 = 订阅计划三轴(db::plans::limits_for_user),
    // env/config 不再承载任何限额种子。
    // UNQUADBIUM_V1 令③:ingress_lines 旧键搬运钩子随迁移体系退役(基线即终态)。

    // FERRUM_V1 D3:单驱动时代的内置接入点启动对齐(ORION_V1 D2)已退役;
    // 内置接入点由各驱动 manifest 声明,装配层不再持有对齐函数。

    /// 周期清扫进程内限流桶(APOGEE_V1 D5.1;修 E9a 内存泄漏):
    /// 四个 `RateLimiter` + `TokenWindow` 的 HashMap 按 key(用户/IP)单调增长,
    /// `sweep` 此前全仓零调用 —— 装配层维护任务 60s 周期驱动唯一调用点(AP8)。
    pub async fn sweep_rate_limiters(&self) {
        // APOGEE_V1 D5:全实例清扫收敛至枢纽单点(AP8 锚点)
        self.business.rates.sweep_all().await;
        // WO-156:支付域两桶同周期清扫(键 = 用户/IP,禁无界持有)
        self.platform.shared_limiters.payment_create.sweep(60).await;
        self.platform.shared_limiters.payment_notify.sweep(60).await;
    }

    /// APOGEE_V1 D5(D-3):受信代理 CIDR 启动调和(迁移后单点调用)——
    /// settings 键 `trusted_proxy_cidrs` 为运行时唯一事实源:
    /// * 缺行 → 以 env/CLI 播种(`HERMES_ROUTER_TRUSTED_PROXIES` 降级为首播种源);
    /// * 有行 → 解析(启动侧宽容:非法条目跳过并告警;管理台 PUT 侧严格 400),
    ///   并以解析结果热换页 `HttpAuth` 信任边界。
    ///
    /// 返回生效条目数。
    pub async fn reconcile_trusted_proxies(&self) -> Result<usize, sqlx::Error> {
        let key = hermes_router_account::settings::KEY_TRUSTED_PROXY_CIDRS;
        let raw = match db::settings::get(&self.platform.pool, key).await? {
            Some(v) => v,
            None => self.platform.config.trusted_proxies.join(","),
        };
        let mut cidrs = Vec::new();
        for item in hermes_router_account::settings::split_cidr_list(&raw) {
            match hermes_core_primitives::net::Cidr::parse(&item) {
                Some(c) => cidrs.push(c),
                None => tracing::warn!(
                    entry = %item,
                    "trusted_proxy_cidrs: invalid CIDR entry skipped at startup (fix via admin console)"
                ),
            }
        }
        let n = cidrs.len();
        self.platform.auth.rebuild_trusted(cidrs);
        Ok(n)
    }

    /// 测试注入:替换 OAuth 注册表(mock 提供方;生产路径走 [`AppState::new`])。
    pub fn with_oauth(mut self, oauth: Arc<hermes_router_oauth::OAuthRegistry>) -> Self {
        self.platform.oauth = oauth;
        self
    }

    /// 从 DB 装载启用发件账号热重建发送池(PORTAL_V3 D9)。
    /// 返回装载/跳过出参(`PoolReload`);解密失败/形态非法的账号跳过(fail-closed)。
    pub async fn reload_sender_pool(&self) -> Result<db::mail_senders::PoolReload, sqlx::Error> {
        let platform = &self.platform;
        // 守卫不得跨 await(clippy await_holding_lock):先取快照再进异步
        let secret_snapshot = platform.master_secret.read().clone();
        db::mail_senders::reload_pool(&platform.pool, &secret_snapshot, &platform.sender_pool).await
    }

    /// HYDRARGYUM_V1 D5(第七十次业主令① / 审计 V-006):账号禁用窗缓存装载。
    ///
    /// 事实源 = `upstream_account_blocks`(跨重启);本方法把生效行整表灌进
    /// `routing::health` 的进程内缓存。启动时调一次(重启后禁用窗仍在)+
    /// 维护闸周期调一次(`blocked_until` 到期即从缓存消失 = 恢复候选)。
    pub async fn sync_account_blocks(&self) {
        self.business.invoker.sync_account_blocks().await;
    }

    /// HYDRARGYUM_V1 D5:到期禁用窗标 resolved(维护闸;`blocked_until` 到期
    /// 自动解除 = 零人工)。返回本次解除条数。
    pub async fn resolve_expired_account_blocks(&self) -> Result<u64, sqlx::Error> {
        db::account_blocks::resolve_expired(&self.platform.pool).await
    }

    /// HYDRARGYUM_V1 D6(第七十次业主令③):错误契约登记簿热快照装载。
    /// PINNACLE_V1 D0:当前主密钥快照(克隆读出;全链唯一读取口,
    /// 轮换后自动取新值,零调用点感知)。
    pub fn master_secret(&self) -> zeroize::Zeroizing<String> {
        self.platform.master_secret.read().clone()
    }

    /// 从 DB 装载生效模板集热重建覆盖快照(ORBIT_V1 D2)。
    /// 返回生效槽位数;无生效集 = 0(纯内置默认)。
    pub async fn reload_template_overlay(&self) -> Result<usize, sqlx::Error> {
        db::mail_templates::reload_overlay(&self.platform.pool, &self.platform.template_overlay)
            .await
    }

    /// 从 DB 装载启用 OAuth 提供方凭据热重建注册表(GRANITE_V1 D13)。
    /// 返回装载的提供方数;解密失败/未启用的行 fail-closed 跳过。
    pub async fn reload_oauth_registry(&self) -> Result<usize, sqlx::Error> {
        self.platform.oauth.reload(&self.platform.pool).await
    }

    /// 从 DB 装载客户端身份白名单热重建注册表(OPAL_V1 D11)。
    /// 返回 active 行数;DB ∪ 内置兜底合并,空表 = 纯内置面(与静态 classify 全等)。
    pub async fn reload_client_registry(&self) -> Result<usize, sqlx::Error> {
        hermes_router_usage_sqlite::client_registry::reload(&self.platform.pool).await
    }

    /// 优雅停机:冲刷用量管道并关闭连接池。
    pub async fn shutdown(&self) {
        tracing::info!("draining usage pipeline...");
        if let Err(error) = self.business.reporter.shutdown().await {
            tracing::error!(%error, "usage pipeline shutdown failed; accepted calls require startup recovery");
        }
        self.platform.pool.close().await;
    }
}

impl BusinessState {
    /// PINNACLE_V1 D0:业务面主密钥快照(凭据解密/密封单源读口)。
    pub fn master_secret(&self) -> zeroize::Zeroizing<String> {
        self.master_secret.read().clone()
    }
}

fn build_jwt(config: &Config) -> hermes_router_account::jwt::JwtService {
    use hermes_router_account::jwt::JwtService;
    // YTTRIUM_V1 D4.5(V240):`config.jwt_secret_hex` 已由 `ensure_jwt_secret`
    // 在装配期持久化(DB 同目录文件)⇒ 缺省部署重启会话存活。临时密钥 = 最后
    // 兜底(文件系统不可写;`:memory:` 库),必带 warn。
    let secret_hex = if config.jwt_secret_hex.is_empty() {
        tracing::warn!(
            "JWT secret unavailable; generated ephemeral key. Sessions will not survive restart."
        );
        JwtService::generate_secret()
    } else {
        config.jwt_secret_hex.clone()
    };
    // APOGEE_V1 D4.3:TTL 不再构造期快照(改由 settings 键逐请求读取,签发期入参);
    // env `JWT_ACCESS_TTL/JWT_REFRESH_TTL` 物理退役(AP11)。
    JwtService::new(&secret_hex, config.jwt_secret_old_hex.as_deref())
}

// TUNGSTEN_V1 D11:request-id 注入置换 tower-http 标准层
// (`SetRequestIdLayer` 生成 + `PropagateRequestIdLayer` 回传,`x-request-id`
// 契约不变;手写中间件退役)。语义差已登记:标准层尊重上游(受信代理)已分配
// 的 id 用于跨层关联,缺省仍由 `MakeRequestUuid` 生成 UUIDv4 —— 伪造头仅影响
// 攻击者自己的日志关联,无提权面。

/// WO-141 令⑤:响应压缩门(gzip/brotli 按 Accept-Encoding 协商;无损)。
/// 运行时开关 = settings `response_compression_enabled`(进程内缓存,热路径
/// 零 DB 查询;管理端写路径同步翻转,下一次请求即生效)。挂载面 = /api/v1
/// 两域 + /metrics + 静态/SPA 兜底腿;推理/SSE 流式端点在 merge 时已定型、
/// 不经此层,天然不受缓冲影响。停用 = 全部直出(含静态腿,排障口径完整)。
async fn compression_gate(req: Request, next: axum::middleware::Next) -> axum::response::Response {
    use tower::{Layer, Service};
    if !db::settings::response_compression_cached() {
        return next.run(req).await;
    }
    static LAYER: std::sync::OnceLock<tower_http::compression::CompressionLayer> =
        std::sync::OnceLock::new();
    let layer = LAYER.get_or_init(tower_http::compression::CompressionLayer::new);
    let mut svc = layer.clone().layer(next);
    // Compression<Next> 产出 `CompressionBody`;axum 的 Response 逐字要求 `Body`
    // ⇒ `map(Body::new)` 保头换体(算法协商/Content-Encoding 由层内完成)。
    svc.call(req)
        .await
        .unwrap_or_else(|infallible| match infallible {})
        .map(axum::body::Body::new)
}

/// /v1 请求指标中间件(业务半边;GADOLINIUM_V1 D3 泛型状态分域)
async fn metrics_middleware(
    State(state): State<BusinessState>,
    req: Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    let start = Instant::now();
    // UNTRIPENTIUM_V1 S2:标签 = **路由模板**(MatchedPath),不再用原始路径 ——
    // 原始路径含真实 id(如 /v1/usage/logs/{rid}/matches),每个新 id 都会永久
    // 新增一个计数子项 = 无界基数泄漏(生产审计 历史审计 RC-2)。
    // 模板是编译期闭集;route_layer 语义保证本中间件运行于路由匹配之后,
    // MatchedPath 必在,缺失时记常量 unmatched(恒不无界)。
    let (mut parts, body) = req.into_parts();
    let endpoint = MatchedPath::from_request_parts(&mut parts, &state)
        .await
        .map(|matched| matched.as_str().to_string())
        .unwrap_or_else(|_| "unmatched".to_string());
    let req = Request::from_parts(parts, body);
    state.metrics.inc_concurrent();
    let resp = next.run(req).await;
    state.metrics.dec_concurrent();
    let is_error = resp.status().is_client_error() || resp.status().is_server_error();
    state
        .metrics
        .record_request(&endpoint, start.elapsed().as_millis() as u64, is_error);
    resp
}

pub async fn metrics_handler(
    State(state): State<BusinessState>,
    headers: HeaderMap,
    ConnectInfo(addr): ConnectInfo<std::net::SocketAddr>,
) -> impl IntoResponse {
    // /metrics 鉴权(APOGEE D4:恒定时间比较与信任边界判定单实现收进
    // `http-auth::metrics`;环回直连放行,否则校验 HERMES_ROUTER_METRICS_TOKEN)
    if !hermes_router_http_auth::metrics::metrics_authorized(&state.auth, &headers, addr.ip()) {
        // UNQUADBIUM_V1 令⑧:裸 {error} 信封退役 → 登记簿稳定码信封(metrics_forbidden)。
        return GatewayError::forbidden("metrics access denied")
            .with_code("metrics_forbidden")
            .into_response();
    }
    // 观测面旁路:outbox 计数读失败 ⇒ 出零值行(指标缺席比「计数为 0」更难告警)
    let outbox_counts = hermes_router_account::mail_outbox::counts(&state.pool)
        .await
        .unwrap_or_default();
    (
        [(axum::http::header::CONTENT_TYPE, "text/plain; version=0.4")],
        state.metrics.render(
            state.reporter.dropped_count(),
            state.reporter.queued_count(),
            &outbox_counts,
            state.invoker.leg_health_counters(),
        ),
    )
        .into_response()
}

/// LUMEN_V1 D4(业主要求③「补全所有已支持的协议」):网关**推理入口面唯一登记表**。
///
/// 两处消费 = ①`build_app` 据此装配 `/v1/*` 推理腿路由,②`GET /public/config`
/// 据此下发 `ingress[]`(前端「接入方式」卡的数据源)。二者同吃一张表 ⇒
/// 「界面上少一条腿 / 表里有条腿却打不通」在结构上不可达。
///
/// `protocol` 取 `Protocol` 的 serde rename(= DB/前端同一标识);`None` = 该腿不属
/// canonical 协议方言面(图片生成为 OpenAI Images 透传端点,`Protocol` 无对应位 ——
/// V9 能力无关,网关不为其造协议名)。
struct IngressLeg {
    protocol: Option<Protocol>,
    path: &'static str,
    /// SELENIUM_V1 D8(R7):路由器实际注册的**模式**;`None` = 与 `path` 同值。
    /// 存在的理由 = Gemini 官方路径 `models/{model}:generateContent` 含字面量
    /// `:` 后缀,而 axum 0.8 不接受「参数段后带字面量」的模式(实测:该模式
    /// 注册后请求不命中 ⇒ 任务书 §9.5)。故入口面登记**客户端可读的真路径**,
    /// 装配走 catch-all `/v1beta/{*rest}` + handler 自解析模型与动词。
    /// 两形态(generate / streamGenerate)共用同一 catch-all ⇒ 装配时按模式去重。
    route_pattern: Option<&'static str>,
    /// 该方言**可跑的最小请求体**(接入卡逐腿展示;请求体形状是方言侧知识,
    /// 前端零方言感知 ⇒ 样例必须与端点同处登记,新增腿不可能只给半套信息)。
    sample: &'static str,
}

/// 全部推理腿(仅 POST;`/v1/models` 等只读面不属「调用协议」故不入表)。
///
/// **序即契约**:前端 `lib/ingress.ts::gatewayBaseUrlOf` 取「第一条腿所属命名空间」
/// 作为主接入面来派生 Base URL(它不得硬编码路径字面量,LM-04e),故本表的**首行
/// 必须是主接入面腿**(现为 OpenAI Chat Completions)。重排本表 = 改用户复制到的
/// Base URL,不是排版问题。
const INGRESS_LEGS: &[IngressLeg] = &[
    IngressLeg {
        protocol: Some(Protocol::OpenAiCompletions),
        path: "/v1/chat/completions",
        route_pattern: None,
        sample: r#"{"model":"<model>","messages":[{"role":"user","content":"hi"}]}"#,
    },
    IngressLeg {
        protocol: Some(Protocol::OpenAiResponses),
        path: "/v1/responses",
        route_pattern: None,
        sample: r#"{"model":"<model>","input":"hi"}"#,
    },
    IngressLeg {
        protocol: Some(Protocol::AnthropicMessages),
        path: "/v1/messages",
        route_pattern: None,
        sample: r#"{"model":"<model>","max_tokens":64,"messages":[{"role":"user","content":"hi"}]}"#,
    },
    // SELENIUM_V1 D8(业主令⑦第四协议):Google Gemini API 两形态。
    IngressLeg {
        protocol: Some(Protocol::Gemini),
        path: "/v1beta/models/{model}:generateContent",
        route_pattern: Some("/v1beta/{*rest}"),
        sample: r#"{"contents":[{"role":"user","parts":[{"text":"hi"}]}]}"#,
    },
    IngressLeg {
        protocol: Some(Protocol::Gemini),
        path: "/v1beta/models/{model}:streamGenerateContent?alt=sse",
        route_pattern: Some("/v1beta/{*rest}"),
        sample: r#"{"contents":[{"role":"user","parts":[{"text":"hi"}]}]}"#,
    },
    IngressLeg {
        protocol: None,
        path: "/v1/images/generations",
        route_pattern: None,
        sample: r#"{"model":"<model>","prompt":"a red circle"}"#,
    },
];

/// 方言 → 入口 handler(`None` = 图片透传腿)。新增 `Protocol` 变体时此处编译失败
/// ⇒ 登记表与路由装配不可能各走一半(`post` 非 const,故不能内联进 `const` 表)。
fn ingress_handler(protocol: Option<Protocol>) -> axum::routing::MethodRouter<BusinessState> {
    match protocol {
        Some(Protocol::OpenAiCompletions) => post(api::gateway::chat_completions),
        Some(Protocol::OpenAiResponses) => post(api::gateway::responses_endpoint),
        Some(Protocol::AnthropicMessages) => post(api::gateway::messages_endpoint),
        Some(Protocol::Gemini) => post(api::gateway::gemini_endpoint),
        None => post(api::gateway::images_generations),
    }
}

/// 组装完整路由(供集成测试与 server 复用)。
///
/// GADOLINIUM_V1 D3 泛型状态分域:`build_app` 先投影两域状态,再各自装配
/// —— `business_router(Router<BusinessState>)`(推理/用量/密钥/管理治理)
/// 与 `platform_router(Router<PlatformState>)`(/auth/me 族 + 公开面 +
/// iam + SPA)。axum 泛型状态使跨界编译失败:`Router<PlatformState>` 上的
/// 处理器 `State<PlatformState>` 拿不到业务字段(反之亦然),平台半边
/// 零业务符号由编译器强制(AC-03)。
pub fn build_app(state: AppState) -> Router {
    // APOGEE_V1 D6.1:请求体上限(启动生效档;装配期经
    // `AppState::apply_startup_settings` 自 settings 解析,此处只消费)
    let platform = state.platform.clone();
    let business = BusinessState::from_ref(&state);
    let gateway_body_limit = business.body_limit_gateway_bytes;
    let api_body_limit = platform.body_limit_api_bytes;
    // RECTIFY_V3 D7:/auth/* 由 iam 呈现层提供(/auth/me 保留在网关,订阅业务语义)
    let auth_routes = hermes_router_iam::routes(platform.clone())
        .route("/auth/me", get(auth::me))
        // RHODIUM_V1 D9(业主要求⑨):本人安全事件时间线(资料页指标集与身份无关)
        .route("/auth/me/auth-events", get(auth::me_auth_events));

    let mut gateway_routes = Router::new();
    // SELENIUM_V1 D8:装配按 **route_pattern** 去重(Gemini 两形态共用一条
    // catch-all;同模式重复注册会被 axum 判冲突 panic),而 `/public/config`
    // 的自证清单仍按 `path` 逐条下发(客户端要知道打哪两条真 URL)。
    let mut bound: Vec<&'static str> = Vec::new();
    for leg in INGRESS_LEGS {
        let pattern = leg.route_pattern.unwrap_or(leg.path);
        if bound.contains(&pattern) {
            continue;
        }
        bound.push(pattern);
        gateway_routes = gateway_routes.route(pattern, ingress_handler(leg.protocol));
    }
    let gateway_routes = gateway_routes
        .route("/v1/models", get(api::gateway::list_models))
        // UNQUADUNIUM_V1 令⑮:协议面余额查询(API Key/JWT → 本人钱包)
        // OpenAI 官方账单两端点(chat-completions / responses 客户端共用 /v1)
        .route(
            "/v1/dashboard/billing/subscription",
            get(api::balance::billing_subscription),
        )
        .route(
            "/v1/dashboard/billing/credit_grants",
            get(api::balance::billing_credit_grants),
        )
        // Gemini 命名空间等价端点(/v1beta 客户端 + x-goog-api-key)
        .route(
            "/v1beta/dashboard/billing/subscription",
            get(api::balance::billing_subscription),
        )
        .route(
            "/v1beta/dashboard/billing/credit_grants",
            get(api::balance::billing_credit_grants),
        )
        // Anthropic 风格等价端点(官方无标准余额接口;形状稳定自述)
        .route("/v1/balance", get(api::balance::balance))
        // UNBITRIUM_V1 D1(业主令①):标准协议面补齐 —— Anthropic count_tokens
        // (非推理腿;鉴权同链,零计费零落账)
        .route(
            "/v1/messages/count_tokens",
            post(api::gateway::count_tokens_anthropic),
        )
        // MENDELEVIUM_V1 D8(MD-G4):Embeddings 透传腿(openai-completions 方言)
        .route("/v1/embeddings", post(api::gateway::embeddings))
        // OpenAI Audio Speech + Videos(async task) 标准入口。
        .route("/v1/audio/speech", post(api::gateway::audio_speech))
        // RHENIUM_V1 T4.1:主流模态补齐(原样中继;宿主只改 model)。
        .route(
            "/v1/audio/transcriptions",
            post(api::gateway::audio_transcriptions),
        )
        .route(
            "/v1/audio/translations",
            post(api::gateway::audio_translations),
        )
        .route("/v1/rerank", post(api::gateway::rerank))
        .route("/v1/images/edits", post(api::gateway::image_edits))
        .route("/v1/videos", post(api::gateway::videos_create))
        .route("/v1/videos/{id}", get(api::gateway::videos_get))
        .route("/v1/videos/{id}/content", get(api::gateway::videos_content))
        // APOGEE_V1 D6.1:推理端点请求体上限由 settings 键
        // `body_limit_mb_gateway` 启动注入；读取层以硬顶夹紧历史64MiB种子，
        // 生效值不超过BODY_LIMIT_MB_GATEWAY_HARD_MAX，超限返回413。
        .layer(DefaultBodyLimit::max(gateway_body_limit))
        // UNTRIPENTIUM_V1 S2:协议面同受路由模板记账(切面分离后若漏挂,
        // /v1/models 等根挂载腿将零记账 → requests_by_endpoint 失真)
        .route_layer(axum::middleware::from_fn_with_state(
            business.clone(),
            metrics_middleware,
        ))
        // PHOSPHORUS_V1:Gemini 入口错误以 Google RPC 方言信封返回
        // (只改错误体;成功流不受影响)。
        .route_layer(axum::middleware::from_fn(
            crate::api::gateway::gemini_error_envelope_middleware,
        ))
        // WO-164 令③:调试报文捕获(仅推理面;关闭时零开销)
        .route_layer(axum::middleware::from_fn_with_state(
            business.clone(),
            crate::debug_capture::capture_middleware,
        ));

    // ── UNQUADBIUM_V1 令⑧/O-01:/api/v1 三面分离硬切 ──
    // 平台自有 REST(门户自助 + 管理)统一挂 `/api/v1`(零兼容别名,CLARITY Q2=(a));
    // 协议面(OpenAI/Gemini 官方兼容)留根 `/v1`、`/v1beta`;handlers 与中间件
    // 管线零改动(RESIDUAL §6.5 裁决),仅挂载位迁移。
    let business_api_v1 = Router::new()
        // WO-164 令⑦:隐私政策/服务条款(默认停用;启用后按语言回落中文)
        .route("/public/legal/{kind}", get(api::legal::public_legal))
        // PORTAL_V3 D8 + PLATINUM_V1 D7:用户侧经济端点(钱包/兑换/计划/订阅/
        // 额度进度)呈现归集 platform/economy
        .route("/usage/logs", get(api::gateway::usage_logs))
        .route("/usage/summary", get(api::gateway::usage_summary))
        .route("/usage/timeseries", get(api::gateway::usage_timeseries))
        .route("/usage/daily", get(api::gateway::usage_daily))
        // ZIRCONIUM_V1 D2(业主令②):开放调用分布分析(跨用户聚合、结构性零
        // PII;总闸 usage_analytics_public;仅 JWT,同 /keys 口径)
        .merge(api::analytics::routes())
        // FULL_V1 G-AP1:密钥管理仅 JWT(AuthContext);网关调用可用 sk-(GatewayAuth)
        .route(
            "/keys",
            post(api::keys::create_key).get(api::keys::list_keys),
        )
        // WO-120 令④:密钥表多选管理(批量删除;静态段先于 `{id}`)
        .route("/keys/batch", post(api::keys::batch_keys))
        .route(
            "/keys/{id}",
            delete(api::keys::delete_key).patch(api::keys::update_key),
        )
        .route("/keys/{id}/reveal", get(api::keys::reveal_key))
        // RADON_V1 D3/D7/D8:用户实例目录 + 实例凭证/指标/OAuth(仅 JWT)
        .merge(api::provider_instances::user_routes())
        .merge(api::provider_credentials::user_routes())
        .merge(api::upstream_oauth::user_routes())
        // 上游 OAuth 公开回调(provider 回跳;state 绑定/单次消费在 handler 内)
        .merge(api::upstream_oauth::public_routes())
        // 令②(第一百一十九次):公告(用户面:列表/未读/浏览/已读)
        .merge(api::announcements::user_routes())
        // WO-162(令①③):奖励中心用户面(任务/领取/额度卡/令牌回显)
        .merge(api::promotion::routes())
        .layer(DefaultBodyLimit::max(gateway_body_limit))
        .route_layer(axum::middleware::from_fn_with_state(
            business.clone(),
            metrics_middleware,
        ));

    let admin_routes = api::admin::routes()
        // GERMANIUM_V1 D5/D6:模型目录自有面(业务数据门户;GADOLINIUM D4 判定
        // 回归业务半边 —— 目录谓词/腿计数/近窗聚合 = 业务读,平台零此知识)
        .merge(api::catalog::routes())
        // PLATINUM_V1 D7:推理线路治理 = 业务面,归位业务路由聚合(旧误居 platform/)
        .merge(api::ingress_lines::routes())
        // RADON_V1 D3/D5/D6/D7:平台实例/实例模型/实例凭证管理面(单一写入口)
        .merge(api::provider_instances::admin_routes())
        .merge(api::security_fence::admin_routes())
        .merge(api::provider_credentials::admin_routes())
        .merge(api::upstream_oauth::admin_routes())
        // 令②(第一百一十九次):公告管理面(CRUD/发布/撤回/统计)
        .merge(api::announcements::admin_routes())
        // WO-162(令①):奖励中心管理面(任务/奖励项/领取/已发卡)
        .merge(api::promotion::admin_routes())
        // FERRUM_V1 D3(FR-12):上游凭据 OAuth 引擎整链退役(路由面物理拆除;
        // 存量 oauth 凭据的读取/解密通路不受影响,仅失去新建/续期通路)。
        // TUNGSTEN_V1 D18:管理端审计查询 + 单写点记录中间件(非 GET ∧ 2xx)
        .route_layer(axum::middleware::from_fn_with_state(
            business.clone(),
            api::platform::ops::admin_audit_middleware::<BusinessState>,
        ));

    // /v1/* 未实现端点 → OpenAI 格式 404
    let openai_not_found = Router::new().route(
        "/v1/{*path}",
        get(openai_404)
            .post(openai_404)
            .put(openai_404)
            .patch(openai_404)
            .delete(openai_404),
    );

    // ── 业务半边聚合(Router<BusinessState> → with_state 后 = 无状态;GADOLINIUM_V1 D3)──
    let business_router = gateway_routes
        .merge(openai_not_found)
        .nest("/api/v1", business_api_v1.merge(admin_routes))
        // PHOSPHORUS_V1(业主令):全局在飞准入闸物理退役 —— 有多少请求接待
        // 多少请求;写侧零丢失由 sink 队列 reserve 背压保证。
        // WO-141 令⑤:响应压缩门(覆盖 /api/v1 业务面与 /metrics;推理面不经此层)
        .route_layer(axum::middleware::from_fn(compression_gate))
        // Register after the compression layer so list invalidations flush immediately.
        .route("/api/v1/events/{topic}", get(api::events::listen::<false>))
        .route(
            "/api/v1/admin/events/{topic}",
            get(api::events::listen::<true>),
        )
        .route("/metrics", get(metrics_handler));
    // WO-146 C-T7:堆剖析观测面(heap_profiling feature 门控;缺省关 = 零发布影响)
    #[cfg(feature = "heap_profiling")]
    let business_router = business_router.route(
        "/metrics/heap",
        get(crate::heap_profiling::heap_stats_handler),
    );
    let business_router = business_router.with_state(business);

    // ── 平台半边聚合(Router<PlatformState> → with_state 后 = 无状态)──
    // UNQUADBIUM_V1 令⑧/O-01:身份/管理/公开配置面统一嵌 `/api/v1`(零兼容别名)。
    let platform_api_v1 = auth_routes
        // GADOLINIUM_V1 D3:通用平台管理域(Router<PlatformState>;原混挂业务聚合)
        .merge(api::platform::routes())
        // CRAFT_V1 D11:公开配置(无鉴权;登录页品牌/开关预读;仅展示型三项)
        .route("/public/config", get(public_config_handler))
        // UNPENTENNIUM D2:关于页 stars 徽标数据源(服务端代理 + 60s 缓存;展示型 fail-open)
        .route(
            "/public/repo/stats",
            get(repo_stats::public_repo_stats_handler),
        );
    // OGANESSON_V1 T2.3:白名单快照(平台状态随 with_state 移入,先取值)。
    let platform_cors_origins = platform.config.cors_allowed_origins.clone();
    let platform_router = Router::new()
        .nest("/api/v1", platform_api_v1)
        .route("/health", get(health_handler))
        // POLONIUM_V1 D7c(第七十二次业主令⑤ / 审计 CR-09):**/ready = 真实链路探针** ——
        // 旧 /health 只回静态串(既不触 DB 也不触推理),于是「闸绿服务不活」成为可能
        // (2026-10-16 NAS 事故:容器 Up、健康门禁 PASS、服务不可达)。本端点做一次
        // 真实 DB 往返:失败 ⇒ 503(unhealthy),供编排/监控与发布门禁消费。
        .route("/ready", get(ready_handler))
        // BISMUTH_V1:支付回调腿(免鉴权;验签先于一切写库,V184)
        .merge(api::platform::payments::public_routes())
        // TUNGSTEN_V1 D18:管理端审计中间件在平台聚合的第二次挂载(GADOLINIUM D3:
        // 泛型单源,业务/平台两域 /admin/* 各覆盖一次)
        .route_layer(axum::middleware::from_fn_with_state(
            platform.clone(),
            api::platform::ops::admin_audit_middleware::<PlatformState>,
        ))
        // WO-141 令⑤:响应压缩门(覆盖 /api/v1 平台面 + 其后注册的文档/静态兜底腿)
        .route_layer(axum::middleware::from_fn(compression_gate))
        // VANADIUM_V1 D2(第二十一次后令①):安装清单与爬虫规则 = **运行期文档腿产物**
        // ⇒ dist 里零清单文件、零厂牌名(`OV2-06b`/V22 同时成立),品牌改名即刻随动。
        .route("/manifest.webmanifest", get(web::manifest_endpoint))
        .route("/robots.txt", get(web::robots_endpoint))
        // UNQUADUNIUM_V1 令①:站点地图(公开面、运行期按设置闸过滤)
        .route("/sitemap.xml", get(web::sitemap_endpoint))
        // GADOLINIUM_V1 D3:SPA 兜底 = 平台腿。WO-141 令⑤:压缩门挂**内层 Router**
        // (axum 的 route_layer 不覆盖 fallback —— 实测静态腿漏压;RHODIUM D17 原位
        // 换门 = 旧 CompressionLayer 退役,停用开关一并管到静态腿)。
        .merge(
            Router::new()
                .fallback(web::serve_or_spa)
                .layer(axum::middleware::from_fn(compression_gate)),
        )
        .with_state(platform);
    let app = Router::new().merge(business_router).merge(platform_router);
    // OGANESSON_V1 T2.3:跨源白名单(默认空 = 不挂 CORS,同源部署零变化;
    // 不启 credentials —— 前端以 Authorization 头认证,不依赖跨站 cookie)。
    let app = if platform_cors_origins.is_empty() {
        app
    } else {
        use axum::http::header::{ACCEPT_LANGUAGE, AUTHORIZATION, CONTENT_TYPE};
        let origins: Vec<axum::http::HeaderValue> = platform_cors_origins
            .iter()
            .filter_map(|origin| origin.parse().ok())
            .collect();
        app.layer(
            tower_http::cors::CorsLayer::new()
                .allow_origin(tower_http::cors::AllowOrigin::list(origins))
                .allow_methods([
                    axum::http::Method::GET,
                    axum::http::Method::POST,
                    axum::http::Method::PUT,
                    axum::http::Method::PATCH,
                    axum::http::Method::DELETE,
                    axum::http::Method::OPTIONS,
                ])
                .allow_headers([
                    AUTHORIZATION,
                    CONTENT_TYPE,
                    ACCEPT_LANGUAGE,
                    axum::http::HeaderName::from_static("idempotency-key"),
                ])
                .max_age(std::time::Duration::from_secs(600)),
        )
    };
    // APOGEE_V1 D6.1:身份/管理/公开面请求体上限(settings `body_limit_mb_api`,
    // 缺省 8MB;原 axum 默认 2MB 无键 —— 备份/恢复与批量 JSON 曾受截断)。
    // 外层先插,gateway_routes 内层 `DefaultBodyLimit` 覆盖为推理面上限。
    // GADOLINIUM_V1 D3:双域已各自 with_state(BusinessState/PlatformState),
    // 外层 = 无状态全局层链(body 上限/安全头/request-id/trace)。
    app.layer(DefaultBodyLimit::max(api_body_limit))
        .layer(axum::middleware::from_fn(web::security_headers))
        // 顺序:Set 最外层先生成/透传 request-id ⇒ Trace 的 span 可携带它;
        // Propagate 在响应路回传同一值。此前 Trace 在 Set 之外,日志与
        // `call_logs.request_id` 无法直接 join。
        .layer(
            TraceLayer::new_for_http().make_span_with(|request: &Request| {
                let request_id = request
                    .headers()
                    .get("x-request-id")
                    .and_then(|value| value.to_str().ok())
                    .unwrap_or("-");
                tracing::info_span!(
                    "http",
                    method = %request.method(),
                    uri = %request.uri(),
                    request_id = %request_id,
                )
            }),
        )
        .layer(tower_http::request_id::PropagateRequestIdLayer::x_request_id())
        .layer(tower_http::request_id::SetRequestIdLayer::x_request_id(
            tower_http::request_id::MakeRequestUuid,
        ))
}

/// CRAFT_V1 D11:`GET /public/config` —— 登录前可读的展示型配置。
/// 品牌名(预置行/管理员值)+ 注册/密码登录开关(登录页显隐)
/// + 邮箱能力开关(ATLAS_V1 D14:注册页邮箱字段显隐)。
///
/// 不暴露任何敏感面(无计数、无内部状态)。
///
/// OBSIDIAN_V1 D5:本处理器**不再有任何代码缺省位** —— 全部展示配置取自
/// 预置行/管理员值,预置不可读即 500 `config_unavailable`(旧
/// `unwrap_or(BRAND_NAME_DEFAULT)`/`unwrap_or(true)`/`unwrap_or(策略常量)`
/// 五枚兜底已删)。
async fn public_config_handler(
    State(state): State<PlatformState>,
) -> Result<axum::Json<serde_json::Value>, GatewayError> {
    // 60s TTL + 单飞:匿名面在 TTL 内零 DB;过期后一次重建,其余等同一份结果。
    let value = state
        .public_config
        .get_or_build(|| public_config_payload(&state))
        .await?;
    Ok(axum::Json(value))
}

async fn public_config_payload(state: &PlatformState) -> Result<serde_json::Value, GatewayError> {
    let brand_name = db::settings::brand_name(&state.pool).await?;
    // IRIDIUM D5(业主要求⑤):品牌色匿名面下发(与品牌名同纪律 —— 无代码兜底,
    // 预置行不可读即 500 `config_unavailable`)。空串 = 未设置 ⇒ 前端用 CSS 出厂色。
    let brand_color = db::settings::brand_color(&state.pool).await?;
    let registration_enabled = db::settings::registration_enabled(&state.pool).await?;
    let login_password_enabled = db::settings::login_password_enabled(&state.pool).await?;
    let email_otp_login_enabled = db::settings::email_otp_login_enabled(&state.pool).await?;
    let email_enabled = db::settings::email_enabled(&state.pool).await?;
    // RUTHENIUM_V1 D11:邀请机制匿名面(注册页邀请码输入显隐;V8 四端)
    let invite_enabled = db::settings::invite_enabled(&state.pool).await?;
    // 邀请码必填(注册页必填标记;与总闸分离)
    let invite_required = db::settings::invite_required(&state.pool).await?;
    // OPAL_V1 D4(业主令④):公开门户首页总闸匿名面下发 —— 前端 `/` 守卫与
    // LandingPage 显隐单源(关 ⇒ 未登录重定向 /login、已登录重定向 /usage)
    let landing_enabled = db::settings::landing_enabled(&state.pool).await?;
    // OPAL_V1 D6/D7(业主令⑥⑦):公网开放面两总闸匿名面下发 —— 番外入口
    // (排行榜页链接)与 `/ecosystem` 匿名可达的守卫单源(063 播种,出厂关)
    let ecosystem_public = db::settings::ecosystem_public(&state.pool).await?;
    let rankings_public = db::settings::rankings_public(&state.pool).await?;
    // STRONTIUM_V1 D6/D14(业主令⑦⑲):模型列表免鉴权总闸(前端守卫显隐单源)
    // 与网站图标(空串 = 项目出厂图标;index.html 运行时覆写 link)
    let models_public = db::settings::models_public(&state.pool).await?;
    // WO-164 令⑦:法务页启用闸(默认停用;单键故障降级为停用,不打整站 500)
    let legal_privacy_enabled = db::settings::legal_enabled(&state.pool, "privacy")
        .await
        .unwrap_or(false);
    let legal_terms_enabled = db::settings::legal_enabled(&state.pool, "terms")
        .await
        .unwrap_or(false);
    let site_avatar_url = db::settings::site_avatar_url(&state.pool).await?;
    // MOSCOVIUM_V1 D7(令⑦):兑换码获取地址/说明(空串 = 未配置 = 钱包零新增元素)
    let redeem_code_url = db::settings::redeem_code_url(&state.pool).await?;
    let redeem_code_note = db::settings::redeem_code_note(&state.pool).await?;
    // 令①(第一百一十九次):社群群组(空数组 = 未配置;顶栏群组菜单显隐单源)。
    // 读出面降级:单键非法不得把整站公共配置打成 500(与上面三组策略同律)。
    let (community_groups, groups_degraded) =
        match db::settings::community_groups(&state.pool).await {
            Ok(v) => (v, None),
            Err(e) => {
                tracing::error!(error = %e, "community_groups unreadable; degrading to empty");
                (Vec::new(), Some("community_groups"))
            }
        };
    // URANIUM_V1 D3(业主第九十一次令⑤):充/提入口启停匿名面(余额卡按钮显隐单源;缺行 = 启用)
    let topup_enabled = db::settings::topup_enabled(&state.pool).await?;
    let withdraw_enabled = db::settings::withdraw_enabled(&state.pool).await?;
    // WO-162 令⑤:公共页脚(匿名面;展示型 —— 单键故障降级为不渲染,不打整站 500)
    let mut footer_degraded: Option<&'static str> = None;
    let (footer_enabled, footer_tagline, footer_links, footer_legal) = match (
        db::settings::footer_enabled(&state.pool).await,
        db::settings::footer_tagline(&state.pool).await,
        db::settings::footer_links(&state.pool).await,
        db::settings::footer_legal(&state.pool).await,
    ) {
        (Ok(e), Ok(t), Ok(l), Ok(g)) => (e, t, l, g),
        (Err(e), _, _, _) | (_, Err(e), _, _) | (_, _, Err(e), _) | (_, _, _, Err(e)) => {
            tracing::error!(error = %e, "footer settings unreadable; degrading to disabled");
            footer_degraded = Some("footer");
            (false, String::new(), Vec::new(), String::new())
        }
    };
    // IODINE_V1 D1(令①):Uptime Bars 窗口匿名面 —— 前端不再写死 30。
    let uptime_window_days = db::settings::uptime_window_days(&state.pool).await?;
    // PLUMBUM_V1 D4(第七十一次业主令⑫ / 审计 PB-64):三组策略改**读出面降级读**
    // —— 匿名面是前端壳的启动依赖,单域故障不得把整站打成 500(旧形态实际发生:
    // `max < min` ⇒ /public/config 500 ⇒ 登录/注册/门户全线不可用)。降级值 =
    // 播种值,键名随 `settings_degraded` 出参 + `tracing::error!` 留痕;
    // **执行路径**(注册/登录/发码)仍走严格读 fail-closed,不因降级放行。
    let mut settings_degraded: Vec<&'static str> = Vec::new();
    let (vp, vp_deg) =
        hermes_router_account::settings::verification_policy_readout(&state.pool).await;
    let (up, up_deg) = hermes_router_account::settings::username_policy_readout(&state.pool).await;
    let (pw, pw_deg) = hermes_router_account::settings::password_policy_readout(&state.pool).await;
    settings_degraded.extend([vp_deg, up_deg, pw_deg].into_iter().flatten());
    settings_degraded.extend(groups_degraded);
    settings_degraded.extend(footer_degraded);
    let mut payload = serde_json::json!({
        "brand_name": brand_name,
        "brand_color": brand_color,
        // CALIFORNIUM_V1 D1(CF-02):部署角色匿名面(env 事实,非设置键;
        // test-replica ⇒ 管理台常驻「测试副本」徽章)
        "deployment_role": state.config.deployment_role,
        "registration_enabled": registration_enabled,
        "login_password_enabled": login_password_enabled,
        "email_otp_login_enabled": email_otp_login_enabled,
        "email_enabled": email_enabled,
        "invite_enabled": invite_enabled,
        "invite_required": invite_required,
        "landing_enabled": landing_enabled,
        "ecosystem_public": ecosystem_public,
        "rankings_public": rankings_public,
        "models_public": models_public,
        // WO-164 令⑦:页脚法务链接显隐单源
        "legal_privacy_enabled": legal_privacy_enabled,
        "legal_terms_enabled": legal_terms_enabled,
        // URANIUM_V1 D3(业主第九十一次令⑤):余额卡充/提按钮启停感知单源
        "topup_enabled": topup_enabled,
        "withdraw_enabled": withdraw_enabled,
        "site_avatar_url": site_avatar_url,
        // MOSCOVIUM_V1 D7(令⑦):钱包兑换码板块二维码呈现面(空串 = 未配置)
        "redeem_code_url": redeem_code_url,
        "redeem_code_note": redeem_code_note,
        // 令①:社群群组(QQ / Telegram / 其他;空数组 = 顶栏无群组菜单)
        "community_groups": community_groups,
        // WO-162 令⑤:公共页脚(匿名面;enabled=false 或全空 = 不渲染)
        "footer": {
            "enabled": footer_enabled,
            "tagline": footer_tagline,
            "links": footer_links,
            "legal": footer_legal,
        },
        // IODINE_V1 D1(令①):Uptime Bars 日桶窗口（缺字段 = 未升级后端，前端回落 30）
        "uptime_window_days": uptime_window_days,
        // LUMEN_V1 D4(业主要求③「补全所有已支持的协议」):推理入口面自证清单 ——
        // 与路由装配同吃 `INGRESS_LEGS`(缺腿/多腿在结构上不可达)。协议名取 serde
        // rename(= DB/前端同一标识);`null` = 非 canonical 方言腿(图片)。
        // **不含 base_url**:调用 origin 由客户端自身决定(反代下服务端猜测必错),
        // 前端按 `${location.origin}${path}` 组装。
        "ingress": INGRESS_LEGS
            .iter()
            .map(|leg| serde_json::json!({
                "protocol": leg.protocol,
                "path": leg.path,
                "sample": leg.sample,
            }))
            .collect::<Vec<_>>(),
        // STRATUM_V1 D8(业主要求⑦「管理员添加线路」):运维登记的**对外 origin 清单**。
        // 与上面的腿面正交(腿 = 方言路径,单源常量;线路 = origin,可配)。
        // 服务端仍**不下发自身 base URL**:当前页 origin 由客户端自己算(`location.origin`),
        // 本清单只是「还有这些入口也可用」的补充 ⇒ 反代/多域名下不可能出错。
        // ZIRCONIUM_V1 D9:行对象化(origin + 展示名)—— 用户面「多线可辨」;
        // 旧 origin 纯串数组退役(名字在管理面早有,匿名面零新增敏感字段)
        "ingress_lines": db::ingress_lines::enabled_lines(&state.pool).await?,
        // HARMONY_V1 D7:OAuth 呈现面工厂化 —— public/config 下发当前可用
        // provider 数组(声明面 ∩ 凭据齐备,registry 唯一事实源);
        // 旧「单 provider 布尔」具名形态退役(零兼容,前端同 PR 数组化)。
        // VANTAGE_V1 D6(VO-10):**匿名面裁剪** = 仅登录按钮所需的
        // id/display_name/icon_key/kind 四字段;驱动声明的可配置字段 schema
        // 属管理台泛化渲染数据源(admin 面下发),匿名侧无消费方 ⇒ 不下发
        // (零敏感面纪律)。
        "oauth": {
            "providers": state
                .oauth
                .enabled_providers()
                .into_iter()
                .map(|p| {
                    serde_json::json!({
                        "id": p.id,
                        "display_name": p.display_name,
                        "icon_key": p.icon_key,
                        "kind": p.kind,
                    })
                })
                .collect::<Vec<_>>(),
        },
        "verification": {
            "code_length": vp.code_length,
            "ttl_secs": vp.ttl_secs,
            "resend_interval_secs": vp.resend_interval_secs,
            "daily_limit": vp.daily_limit,
        },
        // HORIZON_V1 D5:身份策略边界(前端表单 zod 与服务端同源;非敏感)
        "validation": {
            "username_min": up.min,
            "username_max": up.max,
            "username_charset": up.charset.as_str(),
            "password_min": pw.min,
            "password_max": pw.max,
            "password_require_upper": pw.require_upper,
            "password_require_lower": pw.require_lower,
            "password_require_digit": pw.require_digit,
            "password_require_symbol": pw.require_symbol,
        },
    });
    // PB-64:降级可见位(非空 = 该域库内不自洽;前端壳照常渲染,横幅提示管理员修复)
    if let Some(obj) = payload.as_object_mut() {
        obj.insert(
            "settings_degraded".to_string(),
            serde_json::json!(settings_degraded),
        );
    }
    Ok(payload)
}

/// /v1/* 未实现端点:OpenAI 官方 "Unrecognized request URL" 信封。
async fn openai_404(req: Request) -> axum::response::Response {
    let method = req.method().to_string();
    let path = req.uri().path().to_string();
    (
        axum::http::StatusCode::NOT_FOUND,
        axum::Json(serde_json::json!({
            "error": hermes_core_drivers::wire::openai::err_unrecognized_request_url(&method, &path)
        })),
    )
        .into_response()
}

/// 健康检查:存活 + 静态资源形态。
///
/// CHROMA_V1 D4(业主要求④「测试连通性和速度」):附 `Timing-Allow-Origin: *` ——
/// 它是**唯一**能解锁跨源 `performance` 计时明细的响应头,且**不是** CORS 许可
/// (不放开响应体读取、不触发预检)⇒ 匿名面零扩权,而本实例的另一条线路
/// (异 origin)因此能测出 TTFB 而不只是总耗时。真第三方服务器由对方决定,
/// 取不到明细时前端如实标注「仅总耗时」(禁伪装精度)。
/// POLONIUM_V1 D7c:**就绪探针**(一次真实 DB 往返;失败 503)。
///
/// 语义边界:本端点回答「进程能否服务**真实**请求」,不是「端口是否在听」——
/// 旧 `/health` 的静态串无法区分这两件事。
async fn ready_handler(State(state): State<PlatformState>) -> impl IntoResponse {
    // BERKELIUM_V1 D11(令⑪):探针**有界** —— 连接获取与 SELECT 1 同入 5s 窗
    // (sqlx 缺省 acquire_timeout 30s 会排在写者后队,外壳探针 15s 才超时;
    // 提前 503 = 编排层探针结果可判、且不与 busy 窗共振成三连败)。
    let probe = async {
        let mut conn = state.pool.acquire().await.map_err(|e| e.to_string())?;
        sqlx::query_scalar::<_, i64>("SELECT 1")
            .fetch_one(&mut *conn)
            .await
            .map_err(|e| e.to_string())?;
        Ok::<serde_json::Value, String>(
            ready_report(
                &state.pool,
                &state.boot,
                &state.config.deployment_role,
                state
                    .usage_writer_alive
                    .load(std::sync::atomic::Ordering::Relaxed),
            )
            .await,
        )
    };
    match tokio::time::timeout(std::time::Duration::from_secs(5), probe).await {
        Ok(Ok(report)) => (axum::http::StatusCode::OK, axum::Json(report)).into_response(),
        Ok(Err(e)) => {
            // 探针失败必须留痕(driver 侧归域:平台原因;文案不含连接串)
            tracing::error!(error = %e, "readiness probe failed (db round-trip)");
            (
                axum::http::StatusCode::SERVICE_UNAVAILABLE,
                axum::Json(serde_json::json!({ "ready": false, "db": "error" })),
            )
                .into_response()
        }
        Err(_) => {
            tracing::error!("readiness probe timed out (db busy > 5s)");
            (
                axum::http::StatusCode::SERVICE_UNAVAILABLE,
                axum::Json(serde_json::json!({ "ready": false, "db": "busy" })),
            )
                .into_response()
        }
    }
}

/// CURIUM_V1 D1(令① / CU-02+CU-04):`/ready` 出参扩位 —— 部署**数据在场闸**
/// (apply-release 比对 `provider_instances_active_total` 换入前后值,空库启动
/// 由此现形)与**密钥健康预判**(`master_secret_source`/`master_secret_degraded`)
/// 与静默跳过可见化(`mail_sender_decrypt_skipped`/`oauth_decrypt_skipped`)的
/// 消费面。实例计数失败回 -1(与 `/health` 同口径,非致命)。
pub(crate) async fn ready_report(
    pool: &sqlx::SqlitePool,
    boot: &BootFacts,
    deployment_role: &str,
    usage_writer_alive: bool,
) -> serde_json::Value {
    let provider_instances_active_total = match sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM provider_instances pi JOIN channels c ON c.id=pi.channel_id WHERE c.is_active=1",
    )
    .fetch_one(pool)
    .await
    {
        Ok(n) => n,
        Err(e) => {
            tracing::warn!(error = %e, "ready: active provider instance count unavailable");
            -1
        }
    };
    serde_json::json!({
        // UNHEXUNIUM D2:writer 死 = 账务不可写 = not ready(与本机 db 闸同强度)
        "ready": usage_writer_alive,
        "usage_writer_alive": usage_writer_alive,
        "db": "ok",
        // CALIFORNIUM_V1 D1(CF-02):部署角色显性化(test-replica = 测试腿,
        // 库为生产在线备份副本,每次发版刷新即被覆盖 —— 运维与界面双可见)。
        "deployment_role": deployment_role,
        "provider_instances_active_total": provider_instances_active_total,
        "master_secret_source": boot.master_secret_source,
        "master_secret_degraded": boot.master_secret_degraded,
        "mail_sender_decrypt_skipped": boot.mail_sender_decrypt_skipped,
        "oauth_decrypt_skipped": boot.oauth_decrypt_skipped,
    })
}

async fn health_handler(
    State(state): State<PlatformState>,
) -> (HeaderMap, axum::Json<serde_json::Value>) {
    let webui = if !state.config.webui_enabled {
        serde_json::json!("disabled")
    } else if !state.config.static_dir.is_empty() {
        let static_ok = std::path::Path::new(&state.config.static_dir)
            .join("index.html")
            .exists();
        serde_json::json!(if static_ok { "static-dir" } else { "missing" })
    } else if web::embedded_index_exists() {
        serde_json::json!("embedded")
    } else {
        serde_json::json!("none")
    };
    let mut headers = HeaderMap::new();
    headers.insert(
        "timing-allow-origin",
        "*".parse().expect("static header value"),
    );
    // RADON_V1 D3：活跃平台实例数 = 供给域现场指标。
    // /health 保持非致命（DB 真链路由 /ready 负责），查询失败只记日志并回 -1。
    let provider_instances_active_total = match sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM provider_instances pi JOIN channels c ON c.id=pi.channel_id WHERE c.is_active=1",
    )
    .fetch_one(&state.pool)
    .await
    {
        Ok(n) => n,
        Err(e) => {
            tracing::warn!(error = %e, "health: active provider instance count unavailable");
            -1
        }
    };
    (
        headers,
        axum::Json(serde_json::json!({
            "status": "ok",
            // CALIFORNIUM_V1 D1(CF-02):部署角色显性化(与 /ready 同口径)
            "deployment_role": state.config.deployment_role,
            "webui": webui,
            "version": env!("CARGO_PKG_VERSION"),
            // TENNESSINE_V1 D7:构建指纹 = 部署注入的 git short sha(本地构建 = "dev"),
            // 用于判定线上是否为本轮构建(此前只能靠行为反推)。
            "build": option_env!("HERMES_ROUTER_BUILD_ID").unwrap_or("dev"),
            "provider_instances_active_total": provider_instances_active_total,
        })),
    )
}

#[cfg(test)]
mod curium_hot_path_scan {
    /// CURIUM D6(CU-13)静态臂:网关/路由器/目录三文件的请求路径**零** settings
    /// 点查(快照单源);白名单 = 错误文案渲染(rendered_error_message,冷路径)
    /// 与 GatewaySnapshot 类型注解/常量引用(非调用)。
    #[test]
    fn hot_path_has_zero_settings_point_queries() {
        let gw = include_str!("api/gateway.rs");
        let inv = include_str!("router/invoker.rs");
        let cat = include_str!("api/catalog.rs");
        for (name, src) in [("gateway.rs", gw), ("invoker.rs", inv), ("catalog.rs", cat)] {
            let calls = src
                .lines()
                .filter(|l| {
                    l.contains("db::settings::")
                        && !l.contains("GatewaySnapshot")
                        && !l.contains("KEY_ERROR_")
                        && !l.contains("rendered_error_message")
                })
                .count();
            assert_eq!(calls, 0, "{name} 请求路径残留 settings 点查 {calls} 处");
        }
    }
}

#[cfg(test)]
mod ready_report_tests {
    use super::*;

    #[tokio::test]
    async fn payload_carries_boot_facts_and_instance_count() {
        let pool = sqlx::SqlitePool::connect("sqlite::memory:").await.unwrap();
        sqlx::raw_sql("CREATE TABLE channels(id INTEGER PRIMARY KEY,is_active INTEGER); CREATE TABLE provider_instances (id INTEGER PRIMARY KEY, channel_id INTEGER); INSERT INTO channels VALUES (1,1),(2,1),(3,0)")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO provider_instances (channel_id) VALUES (1), (2), (3)")
            .execute(&pool)
            .await
            .unwrap();
        let boot = BootFacts {
            master_secret_source: "file".into(),
            master_secret_degraded: false,
            mail_sender_decrypt_skipped: 2,
            oauth_decrypt_skipped: 1,
        };
        let v = ready_report(&pool, &boot, "standalone", true).await;
        assert_eq!(v["ready"], serde_json::json!(true));
        assert_eq!(v["deployment_role"], serde_json::json!("standalone"));
        assert_eq!(v["provider_instances_active_total"], serde_json::json!(2));
        assert_eq!(v["master_secret_source"], serde_json::json!("file"));
        assert_eq!(v["master_secret_degraded"], serde_json::json!(false));
        assert_eq!(v["mail_sender_decrypt_skipped"], serde_json::json!(2));
        assert_eq!(v["oauth_decrypt_skipped"], serde_json::json!(1));
    }

    #[tokio::test]
    async fn missing_table_reports_minus_one_not_error() {
        let pool = sqlx::SqlitePool::connect("sqlite::memory:").await.unwrap();
        let boot = BootFacts::default();
        let v = ready_report(&pool, &boot, "standalone", true).await;
        assert_eq!(v["provider_instances_active_total"], serde_json::json!(-1));
        assert_eq!(v["ready"], serde_json::json!(true));
    }
}
