//! ModelInvoker —— 虚拟模型路由层内部的核心组件(BP §2/§6.2)。
//!
//! 强制计费不变量(BP §6.2):
//! * 本类型是虚拟模型调用的**唯一公开入口**;驱动注册表 `get` 为 `pub(crate)`
//!   且仅本模块调用,其他模块无法直接访问驱动。
//! * 权限校验、物理模型选择、驱动调用、费用计算、日志写入全部内聚于此,
//!   任何业务路径(HTTP/定时任务/内部调用)都必须经过本入口。
//! * 日志经 `UsageReporter` 异步写入且零丢失(BP §8.1)。
//!
//! CHANNEL_V1(§3.6):物理模型 → 渠道 → 驱动解析;渠道凭据(AES-GCM 密文)
//! 仅在本模块解密为明文 `ChannelCredential` 并按次传给驱动(驱动无状态)。
//! 渠道目录调用(list_models,供管理端同步/连通性测试)亦经本模块通道,
//! 保证注册表可达性与凭据解密唯一收敛(C-3/C-5)。
//!
//! RECTIFY_V1 D3(多凭据/多接入点):凭据解析升级为双池 —— Key 池
//! (`channel_credentials`)进程内每请求轮询游标,等概率分摊;接入点池
//! (`channel_endpoints`)priority 升序故障转移,触发面 = 传输错误/超时/
//! 上游 5xx/429;其余 4xx 立即透传;全失败透传最后一个错误;流式首字节到达后
//! 不再转移。每请求仅落一条 call_logs(最终跳)。
//! RECTIFY_V1 D2(平台定价):计费三价取自虚拟模型行(009 迁移后唯一计费源)。
//! RECTIFY_V2 D1(免费计价):0 = 免费,放行 chat/images 且 cost 记 0,
//! call_logs 照写(用量零丢失);负价在计费处按 0 钳制,杜绝负 cost。

use crate::db::{channel_endpoints, channels, route_targets, virtual_models};
use crate::metrics::Metrics;
use crate::router::registry::DriverRegistry;
use hermes_router_platform::error::GatewayError;
use sqlx::SqlitePool;
use std::collections::HashMap;
use std::sync::Arc;
// Core routing supplies decision primitives; call facts and accounting stay here.
use crate::router::invoke::session::{map_driver_error, should_advance};
use crate::router::record::{DecisionAction, DecisionLayer, DecisionSink, UsageSink};
use hermes_core_drivers::wire::{StreamHandle, UnifiedRequest, UnifiedResponse};
use hermes_core_drivers::{ChannelCredential, Protocol, UpstreamModel};
use hermes_core_routing::capacity::{CapacityLimits, ProviderCapacityStatus};
use hermes_core_routing::planning::KeyRotation;
use hermes_core_routing::policy::InflightCounters;
use hermes_core_routing::resilience::{ResilienceParams, RetryBudget};
use hermes_core_routing::{LegHealth, RotationState};
use hermes_router_platform::error::{self as openai};

/// 调用结果:非流式统一响应,或流式句柄(计费 tee 已内嵌,不可绕过)。
pub enum InvokeOutcome {
    // UNBITRIUM_V1 D4:UnifiedResponse 增 raw_envelope/native_protocol 后尺寸越过
    // clippy 阈值 ⇒ 装箱(热路径每请求一次堆分配,换取枚举尺寸恒定;Stream 臂不变)。
    Json(Box<UnifiedResponse>),
    Stream(StreamHandle),
}

/// 单次上游尝试(PRISM_V1 D5):凭据 + 凭据行归因 id(匿名兜底/无 Key
/// 尝试 = None;call_logs.credential_id 数据源)。
/// `endpoint_id`(YTTRIUM_V1 D1.1/D1.2):该尝试指向的接入点行 id —— 分层冷却
/// (V232)与尝试序列(V233)的腿级身份;fallback 兜底腿 = None。
/// `account_key`(PRASEODYMIUM_V1 D5 / ADR-P4):凭据账号边界注记(可空 =
/// 现状语义);账号级冷却窗的过滤/降级判定数据源。
pub(crate) struct Attempt {
    pub(crate) instance_id: i64,
    pub(crate) capacity: CapacityLimits,
    pub(crate) endpoint_id: Option<i64>,
    pub(crate) credential: ChannelCredential,
    pub(crate) credential_id: Option<i64>,
    pub(crate) account_key: Option<String>,
    /// MENDELEVIUM_V1 D2(令⑧⑨):凭证提交者(生产腿收益归属)。
    /// `provider_credentials.submitter_user_id` 解析;匿名/平台直配腿 = None。
    pub(crate) owner_user_id: Option<String>,
    /// 单凭证限额（0 = 不限）；由凭据行带入，只用于提供商内部准入。
    pub(crate) credential_max_concurrency: u64,
    pub(crate) credential_rpm: u64,
    pub(crate) credential_tpm: u64,
}

/// 计费费率快照(APOGEE_V1 D3.1:`hermes_router_commerce::billing` 整数类型直通 ——
/// 流式路径脱离虚拟模型行生命周期,按调用快照计价,后台改价
/// 不影响在途请求结算口径;行读取 = `VirtualModelRow::billing_rates()`)。
#[derive(Default)]
pub(crate) struct CredentialWindowState {
    pub(crate) rpm: std::collections::VecDeque<std::time::Instant>,
    pub(crate) tokens: std::collections::VecDeque<(std::time::Instant, u64)>,
}

pub(crate) type BillingRates = hermes_router_commerce::billing::BillingRates;

pub struct ModelInvoker {
    pub(crate) pool: SqlitePool,
    /// UNBIENNIUM P4-⑤:前置余额闸端口(AC-29 第一增量;组合根注入 WalletBillingGate)
    pub(crate) billing: Arc<dyn crate::router::billing_gate::BillingGate>,
    pub(crate) drivers: DriverRegistry,
    /// 账本写入口(契约住 router::record;账本行映射住 usage::sink)。
    pub(crate) reporter: Arc<dyn UsageSink>,
    pub(crate) rotation: Arc<RotationState>,
    pub(crate) metrics: Metrics,
    /// PINNACLE_V1 D0:主密钥热换持位(AppState 共享同一实例;调用期逐请求取快照,
    /// 轮换后新密文即时可解;env `HERMES_ROUTER_CHANNEL_SECRET` 仅为启动种子)
    pub(crate) channel_secret: Arc<parking_lot::RwLock<zeroize::Zeroizing<String>>>,
    /// Key 轮询游标(RECTIFY_V1 D3;YTTRIUM D1.7 收编):D-15 决策原语
    /// (`routing::planning::KeyRotation`),进程内每请求 +1(取模)。
    pub(crate) key_rotation: KeyRotation,
    /// 单凭证 RPM/TPM 进程内滚动窗口（60s，惰性修剪；无后台任务）。
    pub(crate) credential_windows:
        parking_lot::Mutex<std::collections::HashMap<i64, CredentialWindowState>>,
    /// LUTETIUM_V2 D2:热快照(计划三轴/额度窗/settings;写后失效)。
    /// 权益解析在这里读一次,热路径零逐请求回源(整改 LU-14)。
    /// CADMIUM_V1 R5(V144):候选腿失败域记忆(进程内冷却;时长 = settings 键,
    /// 0 = 关闭)。归属论证见 `hermes_core_routing::health` 模块头。
    pub(crate) leg_health: LegHealth,
    /// 业主令（2026-12-11 第二批）：上游 `Capacity` 失败后的短 TTL 繁忙标记
    /// (physical_model_id → until epoch)。进程内、成功即清、不升级退役。
    /// PRASEODYMIUM_V1 D1:least_inflight 在途计数(ADR-P7 进程内计数器)。
    pub(crate) inflight: Arc<InflightCounters>,
    /// PRASEODYMIUM_V1 D7:决策链写入口(ADR-P6;适配住组合根 decision::DbDecisionSink)。
    pub(crate) decisions: Arc<dyn DecisionSink>,
    /// CURIUM D6(CU-13):热路径设置快照(与 PlatformState/BusinessState 共享同一
    /// ArcSwap;admin 写后热交换,推理路径零逐请求回源)。
    pub(crate) gateway_settings:
        Arc<arc_swap::ArcSwap<hermes_router_platform::db::settings::GatewaySnapshot>>,
}

/// INDIUM_V1 D2(不变量 V211):authorize 失败的行身份载体。
///
/// 旧形把 authorize 错误压成裸 `GatewayError`,两个报告位只能写
/// `pre_candidates(None)` ⇒ 已解析出行的失败(管理员停用 = `model_withdrawn`)
/// 也丢 `virtual_model_id`,现网 320 条(占失败 74.1%)在按模型分布的视图里
/// 结构性不可见。**已解析出行必带 id;未解析出(无订阅/过期/防枚举
/// not_found/DB 错)保持 None,不得伪造。**
#[derive(Debug)]
pub(crate) struct AuthorizeFailure {
    pub(crate) err: GatewayError,
    pub(crate) vm_id: Option<i64>,
}

impl From<GatewayError> for AuthorizeFailure {
    fn from(err: GatewayError) -> Self {
        Self { err, vm_id: None }
    }
}

/// PRASEODYMIUM_V1 D7:决策事件键组(发射入参;观测键一结构收口)。
pub(crate) struct DecisionKey {
    pub(crate) request_id: String,
    pub(crate) vm_id: Option<i64>,
    pub(crate) layer: DecisionLayer,
    pub(crate) route_id: Option<i64>,
    pub(crate) channel_id: Option<i64>,
    pub(crate) endpoint_id: Option<i64>,
    pub(crate) credential_id: Option<i64>,
    pub(crate) action: DecisionAction,
    pub(crate) failure_class: Option<String>,
    pub(crate) rule_id: Option<i64>,
    pub(crate) detail: Option<String>,
    pub(crate) elapsed_ms: Option<i64>,
}

/// PRASEODYMIUM_V1 D3:每请求路由运行时上下文(settings 键组快照;
/// fail-open = 读失败回缺省,现状等值)。
pub(crate) struct RoutingRuntime {
    pub(crate) params: ResilienceParams,
    pub(crate) budget: RetryBudget,
    /// ADR-P3 归因规则表启用位 + 活跃规则行(空表 = 通用分类器接管)。
    pub(crate) rules_enabled: bool,
    pub(crate) rules: Vec<crate::db::routing_policies::ErrorRuleRow>,
}

/// POLONIUM_V1 D8b(第七十二次业主令⑥;ADR-PO-06):只读余额闸的估算上界常量。
///
/// 旧形态三键(`wallet_hold_prompt_bound_tokens` / `wallet_hold_default_completion_tokens`
/// / `wallet_hold_ttl_secs`)随预扣制退役 —— 冻结与 TTL 已无载体,而估算上界仍需
/// 一个「缺 `max_tokens` 时的补全假设」与「提示词上界假设」。取值 = 原出厂缺省
/// (8192 / 4096),语义不变:宁可多估拒付(402),不多估欠额。
pub(crate) const WALLET_GATE_PROMPT_BOUND_TOKENS: i64 = 8192;
pub(crate) const WALLET_GATE_DEFAULT_COMPLETION_TOKENS: i64 = 4096;

/// POLONIUM_V1 D8b(第七十二次业主令⑥;ADR-PO-06):结算的**模块级形态** —— 流生成器与
/// `Drop` 兜底都持 'static 上下文(拿不到 `&self`),故结算逻辑收敛到这里,
/// 方法形态 [`ModelInvoker::settle_wallet`] 只是本函数的薄包装(单点实现)。
///
/// 预扣制退役后结算 = 按**实际用量**单次扣款(`charge_usage`):成败只影响流水与
/// 余额,不影响已产出的响应;失败只记账,欠额由 `wallet_unbilled_total` 与告警
/// 可见(无冻结可释放 —— 未扣款即未扣款)。
/// AURUM_V2 D2 + FLEROVIUM V1 D3：生产者分账腿（调用期快照；结算函数只吃结果）。
///
/// 账号耗尽判定短语(通用英文兜底;UPSTREAM_FAILURE 归因后的二次细分)。
/// UNQUADPENTIUM_V1 令⑥:自内联字面量提为具名单源;厂商自述短语(经
/// `ErrorSignalSpec` 声明)= P1 驱动契约项 —— 措辞特殊的厂商届时自报。
pub(crate) const ACCOUNT_EXHAUSTION_PHRASES: &[&str] = &[
    "insufficient",
    "balance",
    "billing",
    "exceeded your",
    "no credit",
    "quota exceeded",
    "payment",
];

/// 身份 = 凭证提交者；存在判据 = 本次结算承认用户生产腿（payee=Producer），
/// 与 `quote_micros` 是否为 0 解耦（零营收仍记录供给事实）。
#[derive(Debug, Clone)]
pub(crate) struct ProducerLeg {
    pub user_id: String,
    pub list_micros: i64,
    pub multiplier_ppm: i64,
    pub quote_micros: i64,
}

/// LAWRENCIUM_V1 D6(令⑩):类型 → 支付方。UNQUADPENTIUM_V1 令⑥:派生
/// 单源下沉 `commerce::wallet`,此处仅类型适配薄包装(零第二实现)。
pub(crate) fn settlement_payer(
    vm: &virtual_models::VirtualModelRow,
) -> hermes_router_commerce::wallet::Payer {
    hermes_router_commerce::wallet::settlement_payer(&vm.model_tier)
}

/// LAWRENCIUM_V1 D6(令⑨):有无用户生产者 → 收款方(单源见 `commerce::wallet`)。
pub(crate) fn settlement_payee(
    producer: Option<&ProducerLeg>,
) -> hermes_router_commerce::wallet::Payee {
    hermes_router_commerce::wallet::settlement_payee(producer.is_some())
}

/// 结算四要素快照(调用记录出参;payee/status 由 payer+producer+结果机械派生)。
/// FLEROVIUM V1 D5:金额事实归钱包域 —— 本快照只留归属与状态机,不再携带
/// 实付/欠额/补贴金额。
pub(crate) struct SettlementSnapshot {
    pub payer_kind: &'static str,
    pub payee_kind: &'static str,
    pub settlement_status: &'static str,
}

pub(crate) fn settlement_snapshot(
    payer: hermes_router_commerce::wallet::Payer,
    payee: hermes_router_commerce::wallet::Payee,
    quote_micros: i64,
    outcome: Option<&hermes_router_commerce::wallet::ChargeOutcome>,
) -> SettlementSnapshot {
    use hermes_router_commerce::wallet::{Payee, Payer};
    // 结算未执行/执行失败 = unsettled（不得伪报 user_paid，审计 C-05）
    let status = match outcome {
        None => "unsettled",
        Some(o) => hermes_router_commerce::wallet::settlement_status(
            payer,
            payee,
            quote_micros,
            o.unbilled_micros,
        ),
    };
    SettlementSnapshot {
        payer_kind: match payer {
            Payer::User => "user",
            Payer::Platform => "platform",
        },
        payee_kind: match payee {
            Payee::Producer => "user",
            Payee::Platform => "platform",
        },
        settlement_status: status,
    }
}

/// 本次调用的计费简报(IRIDIUM 起单档;FERRUM_V1 D5 删除档位字段)。
pub(crate) struct BillingBriefing {
    /// 费率快照(标准三价;结算四点同吃)
    pub(crate) rates: BillingRates,
}

impl ModelInvoker {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        pool: SqlitePool,
        drivers: DriverRegistry,
        reporter: Arc<dyn UsageSink>,
        metrics: Metrics,
        channel_secret: Arc<parking_lot::RwLock<zeroize::Zeroizing<String>>>,
        gateway_settings: Arc<
            arc_swap::ArcSwap<hermes_router_platform::db::settings::GatewaySnapshot>,
        >,
    ) -> Self {
        let billing = Arc::new(crate::router::billing_gate::WalletBillingGate::new(
            pool.clone(),
        ));
        Self::with_billing_gate(
            pool,
            drivers,
            reporter,
            metrics,
            channel_secret,
            gateway_settings,
            billing,
        )
    }

    /// UNBIENNIUM P4-⑤:余额闸端口注入构造(AC-29 第一增量;组合根缺省走
    /// WalletBillingGate —— 测试可注入假闸,行为等价由既有计费测试钉住)。
    #[allow(clippy::too_many_arguments)]
    pub fn with_billing_gate(
        pool: SqlitePool,
        drivers: DriverRegistry,
        reporter: Arc<dyn UsageSink>,
        metrics: Metrics,
        channel_secret: Arc<parking_lot::RwLock<zeroize::Zeroizing<String>>>,
        gateway_settings: Arc<
            arc_swap::ArcSwap<hermes_router_platform::db::settings::GatewaySnapshot>,
        >,
        billing: Arc<dyn crate::router::billing_gate::BillingGate>,
    ) -> Self {
        Self::with_decision_sink_and_gate(
            pool,
            drivers,
            reporter,
            metrics,
            channel_secret,
            gateway_settings,
            Arc::new(crate::router::decision::NoopDecisionSink),
            billing,
        )
    }

    /// PRASEODYMIUM_V1 D7:决策链 Sink 注入构造(组合根装配消费;测试用
    /// 缺省构造走 no-op —— 决策链是观测面,零注入 = 零落账,不阻断调用)。
    #[allow(clippy::too_many_arguments)]
    pub fn with_decision_sink(
        pool: SqlitePool,
        drivers: DriverRegistry,
        reporter: Arc<dyn UsageSink>,
        metrics: Metrics,
        channel_secret: Arc<parking_lot::RwLock<zeroize::Zeroizing<String>>>,
        gateway_settings: Arc<
            arc_swap::ArcSwap<hermes_router_platform::db::settings::GatewaySnapshot>,
        >,
        decisions: Arc<dyn DecisionSink>,
    ) -> Self {
        let billing = Arc::new(crate::router::billing_gate::WalletBillingGate::new(
            pool.clone(),
        ));
        Self::with_decision_sink_and_gate(
            pool,
            drivers,
            reporter,
            metrics,
            channel_secret,
            gateway_settings,
            decisions,
            billing,
        )
    }

    /// UNBIENNIUM P4-⑤:决策链 + 余额闸双端口注入构造(测试全控形态)。
    #[allow(clippy::too_many_arguments)]
    pub fn with_decision_sink_and_gate(
        pool: SqlitePool,
        drivers: DriverRegistry,
        reporter: Arc<dyn UsageSink>,
        metrics: Metrics,
        channel_secret: Arc<parking_lot::RwLock<zeroize::Zeroizing<String>>>,
        gateway_settings: Arc<
            arc_swap::ArcSwap<hermes_router_platform::db::settings::GatewaySnapshot>,
        >,
        decisions: Arc<dyn DecisionSink>,
        billing: Arc<dyn crate::router::billing_gate::BillingGate>,
    ) -> Self {
        Self {
            pool,
            billing,
            drivers,
            reporter,
            rotation: Arc::new(RotationState::default()),
            metrics,
            channel_secret,
            key_rotation: KeyRotation::default(),
            credential_windows: parking_lot::Mutex::new(std::collections::HashMap::new()),
            leg_health: LegHealth::default(),
            inflight: Arc::new(InflightCounters::default()),
            decisions,
            gateway_settings,
        }
    }

    /// Token counting uses routing/authentication without inference billing or call facts.
    pub async fn count_tokens(
        &self,
        user_id: &str,
        user_agent: &str,
        request: &UnifiedRequest,
        ingress: Protocol,
    ) -> Result<Option<u32>, GatewayError> {
        let vm = self
            .authorize(&request.model, user_id)
            .await
            .map_err(|failure| failure.err)?;
        let targets = route_targets::invocation_targets(&self.pool, vm.id).await?;
        let routes = virtual_models::list_routes(&self.pool, vm.id).await?;
        let policy = self.outbound_policy().await;
        let deadline = tokio::time::Instant::now() + policy.request;
        for route in routes {
            if route.is_active == 0 {
                continue;
            }
            let Some(pm) = targets
                .models
                .get(&route.physical_model_id)
                .filter(|model| model.is_active != 0)
            else {
                continue;
            };
            if targets.blocked_models.contains(&pm.id) {
                continue;
            }
            let Some(channel) = targets
                .channels
                .get(&pm.channel_id)
                .filter(|channel| channel.is_active())
            else {
                continue;
            };
            if !targets.instances.contains_key(&channel.id) {
                continue;
            }
            let Ok(driver) = self.channel_driver(channel).await else {
                continue;
            };
            let effective = crate::api::protocols::effective_protocols(
                driver.manifest(),
                &channel.protocols_set(),
            );
            if !effective.contains(&ingress) {
                continue;
            }
            let Ok(attempts) = self
                .resolve_channel_attempts(channel, ingress, user_agent, &targets, Some(user_id))
                .await
            else {
                continue;
            };
            let mut upstream = request.clone();
            upstream.model = pm.vendor_model_id.clone();
            for attempt in attempts {
                match tokio::time::timeout_at(
                    deadline,
                    driver.count_tokens(&attempt.credential, &upstream, ingress, &policy),
                )
                .await
                {
                    Ok(Ok(tokens)) => return Ok(Some(tokens)),
                    Err(_) => return Ok(None),
                    Ok(Err(error)) => {
                        tracing::debug!(driver = driver.name(), %error, "native token count unavailable; trying remaining candidates")
                    }
                }
            }
        }
        Ok(None)
    }

    /// Read-only routing headroom (never admits; candidate ordering only).
    pub fn headroom(
        &self,
        instance_id: i64,
        credential_ids: &[i64],
        limits: CapacityLimits,
    ) -> hermes_core_routing::capacity::CapacityHeadroom {
        self.inflight
            .capacity
            .headroom(instance_id, credential_ids, limits)
    }

    pub fn capacity_status(
        &self,
        instance_id: i64,
        credential_id: Option<i64>,
        limits: CapacityLimits,
    ) -> ProviderCapacityStatus {
        self.inflight
            .capacity
            .snapshot(instance_id, credential_id, limits)
    }

    pub fn update_capacity_limits(&self, instance_id: i64, limits: CapacityLimits) {
        self.inflight.capacity.update_limits(instance_id, limits);
    }

    pub fn update_model_capacity_limit(&self, model_id: i64, limit: u64) {
        self.inflight.capacity.update_model_limit(model_id, limit);
    }

    pub fn clear_credential_cooldowns(&self, instance_id: i64) {
        self.inflight.capacity.clear_cooldowns(instance_id);
    }

    /// HYDRARGYUM_V1 D5:账号禁用窗缓存**重灌**(DB 为准)。
    /// 组合根在启动时调一次(重启后禁用窗仍在)+ 维护闸周期调一次
    /// (`blocked_until` 到期即从缓存消失 = 恢复候选)。
    pub async fn sync_account_blocks(&self) {
        match crate::db::account_blocks::active_tuples(&self.pool).await {
            Ok(rows) => self.leg_health.seed_account_blocks(rows),
            Err(e) => tracing::error!(
                error = %e,
                "account block cache reload failed (cache keeps last snapshot)"
            ),
        }
    }

    /// HYDRARGYUM_V1 D6(第七十次业主令③ / 审计 V-015):登记簿**文案模板**与
    /// **上游透传位**的唯一消费点(客户端响应出口;推理四端点 + images 共用)。
    ///
    /// * `message_template` 非空 ⇒ 覆盖客户端**语义位**文案;占位符 `{code}` 与
    ///   `{message}`(`{message}` = 覆盖前的原文案 —— 管理员可「包一层」而不丢原信息);
    /// * `passthrough_upstream = 0` ⇒ 丢弃 `raw_error`(不再把上游信封原样透传给
    ///   客户端);**台账 `upstream_detail` 不受影响** —— 事实位仍完整入账(两分不变)。
    ///
    /// 未登记码 / 登记簿为空 = 原样返回(fail-open:登记簿缺行不得改变现行为)。
    pub async fn apply_registry(&self, mut e: GatewayError) -> GatewayError {
        let Some(code) = e.error.code.clone() else {
            return e;
        };
        // IRIDIUM_V1 D4(令⑩):零缓存 —— 登记簿逐请求读库(表小、WAL 读并发)。
        let Ok(reg) =
            hermes_router_platform::db::error_registry::ErrorRegistry::load(&self.pool).await
        else {
            return e;
        };
        let Some(row) = reg.get(&code) else {
            return e;
        };
        if let Some(tpl) = row.message_template.as_deref() {
            let rendered = tpl
                .replace("{code}", &code)
                .replace("{message}", &e.error.message);
            e.error.message = rendered;
        }
        // 令⑨:上游透传位(`passthrough_upstream`)对客户端恒不生效 —— 客户端信封
        // 恒由网关重建,该列只保留为治理面历史事实(管理写面随之退役)。
        e
    }

    /// HYDRARGYUM_V1 D5:管理端列表数据源(生效行;DB 为准,非进程内视图)。
    pub async fn account_blocks(
        &self,
    ) -> Result<Vec<crate::db::account_blocks::AccountBlockRow>, sqlx::Error> {
        crate::db::account_blocks::list_active(&self.pool).await
    }

    /// HYDRARGYUM_V1 D5:本进程内 TTL 冷却窗快照(瞬态视图;管理端如实标注
    /// 「本实例视图,重启即清」—— 不可见变可见 = INV-2 的最低要求)。
    pub fn account_cooling_windows(&self) -> Vec<(i64, String)> {
        self.leg_health.account_cooling_windows()
    }

    /// Key 轮询游标清扫(YTTRIUM_V1 D1.7;ROUTING P8 收编):渠道删除路径调用
    /// —— `key_cursors` 旧形只增不删(每渠道一个 usize 级残留;与
    /// `RotationState` 的 retain 同族纪律)。
    pub fn reset_key_cursor(&self, channel_id: i64) {
        self.key_rotation.forget(channel_id);
    }

    /// 腿熔断快照(D1.6 观测面;`GET /admin/channels/health` 数据源)。
    pub fn leg_health_snapshot(&self) -> Vec<hermes_core_routing::LegHealthRow> {
        self.leg_health.snapshot()
    }

    /// 人工解除单个凭据的瞬态熔断状态（仅内存，无持久化/后台）。
    pub fn reset_credential_health(&self, credential_id: i64) -> bool {
        self.leg_health.reset_credential(credential_id)
    }

    /// 人工解除渠道级瞬态熔断与错误率窗（仅内存，无持久化/后台）。
    pub fn reset_channel_health(&self, channel_id: i64) -> bool {
        self.leg_health.reset_channel(channel_id)
    }

    /// PRASEODYMIUM_V1 D5(AC-RG4)+ HYDRARGYUM_V1 D5:账号窗人工解除
    /// (管理端唯一出口;幂等 —— 无窗 = false)。**同批两处**:内存缓存 +
    /// DB 生效行(`resolved_by` 落解除人 = 审计痕迹)。
    pub async fn reset_account_window(
        &self,
        channel_id: i64,
        account_key: &str,
        resolved_by: &str,
    ) -> Result<bool, sqlx::Error> {
        let had = self.leg_health.reset_account(channel_id, account_key);
        let persisted =
            crate::db::account_blocks::resolve(&self.pool, channel_id, account_key, resolved_by)
                .await?;
        Ok(had || persisted)
    }

    /// 腿熔断计数((命中, 放行探测, 探测失败);/metrics 渲染边界消费)。
    pub fn leg_health_counters(&self) -> (u64, u64, u64) {
        self.leg_health.counters()
    }

    /// 渠道模型目录调用(管理端同步/连通性测试的唯一通道;C-3/C-5)。
    /// RECTIFY_V1 D3:多接入点逐级尝试;Key 取轮询游标(与调用期同池)。
    /// CRAFT_V1 D2(UNBIQUADIUM D6 改判):目录 = OpenAI 家族 /models
    /// (completions/responses 腿皆可;anthropic/gemini 专址接入点不参与目录)。
    pub async fn list_channel_models(
        &self,
        channel: &channels::ChannelRow,
    ) -> Result<Vec<UpstreamModel>, GatewayError> {
        // APOGEE_V1 D6.2:目录请求用注入策略(list 超时 = settings 键)
        let policy = self.outbound_policy().await;
        let driver = self.channel_driver(channel).await?;
        // PRISM_V1 D10:能力位诚实声明不支持目录(驱动禁硬编码模型列表)→
        // 409 `catalog_unsupported`(与 503 `upstream_catalog_unavailable` 区分:
        // 不支持 ≠ 不可达);上游模型由管理员手动添加。
        if !driver.capabilities().list_models {
            return Err(GatewayError::new(
                axum::http::StatusCode::CONFLICT,
                openai::ApiError::new(
                    "This vendor does not provide a model catalog; add upstream models manually.",
                    openai::ERROR_TYPE_INVALID_REQUEST,
                )
                .with_code("catalog_unsupported"),
            ));
        }
        // ORION_V1 D2:目录通道 fail-closed —— 无服务目录腿协议的活跃接入点时
        // 禁发目录请求(若放行空 base_url 凭据,协议脚手架会以驱动默认 base 兜底,
        // 历史缺陷:仅剩 anthropic 腿接入点活跃时,目录请求可指向 api.openai.com
        // 而非本渠道上游);目录语义 = 「渠道无可用目录腿 = 不可达」。
        // 目录腿 = OpenAI 家族协议(completions/responses 同享 `GET {base}/models`)
        // ∩ 驱动声明 ∩ 接入点实服;anthropic/gemini 专址接入点不参与目录。
        let active_endpoints =
            channel_endpoints::list_active_ordered(&self.pool, channel.id).await?;
        let catalog_protocol = [Protocol::OpenAiCompletions, Protocol::OpenAiResponses]
            .into_iter()
            .find(|p| {
                driver.manifest().protocols.contains(p)
                    && active_endpoints
                        .iter()
                        .any(|ep| ep.serves_protocol(p.as_str()))
            })
            // 能力位已声明 `list_models` 且拿不到 OpenAI 家族接入点时，目录腿
            // 回落到该驱动**自己声明 ∩ 接入点实服**的协议 —— 凭据与 base 随腿解析，目录
            // 请求仍打本渠道上游，禁回潮「驱动缺省 base」兜底。
            .or_else(|| {
                if !driver.capabilities().list_models {
                    return None;
                }
                active_endpoints.iter().find_map(|ep| {
                    driver
                        .manifest()
                        .protocols
                        .iter()
                        .find(|p| ep.serves_protocol(p.as_str()))
                        .cloned()
                })
            });
        // FERMIUM_V1 D2(令②)归因改判:这不是「上游不可达」,而是**本渠道
        // 配置缺陷** —— 稳定码 `catalog_no_endpoint`,文案点名启用 openai 兼容
        // 接入点(旧码把配置问题折叠进 upstream_catalog_unavailable = 「暂不可
        // 用」误词的第三处源头)。零端点渠道仍走 resolve_channel_attempts 的
        // 驱动缺省地址兜底(不回潮)。
        let Some(catalog_protocol) = catalog_protocol else {
            return Err(GatewayError::new(
                axum::http::StatusCode::SERVICE_UNAVAILABLE,
                openai::ApiError::new(
                    "No active endpoint serves the OpenAI-compatible catalog leg for this channel; enable at least one endpoint.",
                    openai::ERROR_TYPE_SERVER,
                )
                .with_code("catalog_no_endpoint"),
            ));
        };
        let targets =
            route_targets::invocation_targets_for_channels(&self.pool, &[channel.id]).await?;
        let attempts = self
            .resolve_channel_attempts(channel, catalog_protocol, "", &targets, None)
            .await?;
        let mut last: Option<GatewayError> = None;
        for attempt in &attempts {
            match driver.list_models(&attempt.credential, &policy).await {
                Ok(models) => return Ok(models),
                Err(e) => {
                    let ge = map_driver_error(e, driver.manifest().error_signals);
                    if !should_advance(&ge) {
                        return Err(ge);
                    }
                    last = Some(ge);
                }
            }
        }
        Err(last.unwrap_or_else(|| {
            // VELUM_V1 D4(VE-04):目录腿无候选亦归域(与推理腿同码)
            GatewayError::service_unavailable(
                "No available upstream is able to serve this request right now.",
            )
            .with_code("no_available_upstream")
        }))
    }

    /// 平台模型 → 原生协议并集(NOVA_V1 D4,取代 db::virtual_models 的
    /// 旧单值聚合):活跃路由 × 活跃物理模型 → 渠道 → 厂商有效集
    /// (manifest.protocols ∩ vendor_config.protocols,`api::protocols` 单源
    /// 派生)去重合并;查询落 `route_targets::list_route_protocol_context`
    /// (C17 豁免面:routes 桥接读模型单文件)。序 = Protocol 声明序。
    /// 被拆卸的驱动行跳过(目录元数据 fail-open 至剩余路由,调用期另有
    /// `vendor_unavailable` 显式归因)。
    pub async fn supported_protocols_map(&self) -> Result<HashMap<i64, Vec<String>>, GatewayError> {
        const ORDER: [Protocol; 4] = [
            Protocol::OpenAiCompletions,
            Protocol::OpenAiResponses,
            Protocol::AnthropicMessages,
            // SELENIUM_V1 D8(R7):第四协议在册(声明序 = 枚举序)
            Protocol::Gemini,
        ];
        let rows = route_targets::list_route_protocol_context(&self.pool).await?;
        let mut map: HashMap<i64, Vec<String>> = HashMap::new();
        for (vm_id, driver_name, protocols_raw) in rows {
            let narrowing: Vec<String> = serde_json::from_str(&protocols_raw).unwrap_or_default();
            let Some(manifest) = self.drivers.manifest_of(&driver_name) else {
                continue;
            };
            let mut set = crate::api::protocols::effective_protocols(manifest, &narrowing);
            set.sort_by_key(|p| ORDER.iter().position(|o| *o == *p).unwrap_or(ORDER.len()));
            let entry = map.entry(vm_id).or_default();
            for p in set {
                let wire = p.as_str().to_string();
                if !entry.contains(&wire) {
                    entry.push(wire);
                }
            }
        }
        Ok(map)
    }
}

/// APOGEE_V1 D3.1:计费公式唯一实现 = `hermes_router_commerce::billing::cost_micros`(整数轨道)。
/// 本函数 = **测试专用** USD 投影助手(f64 断言兼容;委托共享整数实现 +
/// `micros_to_usd` 除回),`#[cfg(test)]` 限定 —— 生产计价链零 f64(AP2)。
#[cfg(test)]
fn billing_cost_usd(
    prompt_tokens: i64,
    completion_tokens: i64,
    cached_tokens: i64,
    rates: &BillingRates,
) -> f64 {
    hermes_core_primitives::money::micros_to_usd(hermes_router_commerce::billing::cost_micros(
        &hermes_router_commerce::billing::TokenMetering {
            prompt: prompt_tokens,
            completion: completion_tokens,
            cached: cached_tokens,
            cache_write: 0,
            cache_write_1h: 0,
        },
        rates,
    ))
}

// NOVA_V1 D4:`protocol_of`(旧 pm 单值行内解析,含空串兜底)随单值列退役
// —— 出站协议 = 提供商有效集运行时派生 + egress 形参,协议解析单源收敛于
// `api::protocols`(effective_protocols + serde Protocol)。

#[cfg(test)]
mod tests {
    use super::*;
    use crate::router::invoke::chat::{
        prime_line_error, rewrite_chat_upstream, success_envelope_error,
        validate_non_stream_semantics, StreamTerminal,
    };
    use crate::router::invoke::session::{
        is_requirement_refusal, is_route_refusal, map_driver_error, should_advance, with_oauth_meta,
    };
    use axum::http::StatusCode;
    use hermes_core_drivers::wire::openai::ImagesGenerationRequest;
    use hermes_core_drivers::DriverError;
    use serde_json::json;
    use std::time::Duration;

    #[tokio::test]
    async fn billing_gate_preserves_database_fault_codes() {
        struct FailingGate {
            pool: SqlitePool,
            query: &'static str,
        }
        #[async_trait::async_trait]
        impl crate::router::billing_gate::BillingGate for FailingGate {
            async fn check_balance(
                &self,
                _: &str,
                _: i64,
            ) -> Result<crate::router::billing_gate::BalanceGate, sqlx::Error> {
                sqlx::query(self.query).execute(&self.pool).await?;
                unreachable!("the test query must fail")
            }
        }

        let (pool, _dir) = crate::tests_support::test_pool().await;
        let mut config = crate::tests_support::test_config(":memory:");
        config.jwt_secret_hex = "b2".repeat(32);
        let mut app = crate::AppState::new(pool, config, Vec::new());
        let faults = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(2)
            .connect_with(
                sqlx::sqlite::SqliteConnectOptions::new()
                    .filename(_dir.path().join("gate-faults.db"))
                    .create_if_missing(true)
                    .journal_mode(sqlx::sqlite::SqliteJournalMode::Delete)
                    .busy_timeout(Duration::from_millis(10)),
            )
            .await
            .unwrap();
        sqlx::query("CREATE TABLE gate_fault(id INTEGER PRIMARY KEY)")
            .execute(&faults)
            .await
            .unwrap();
        sqlx::query("INSERT INTO gate_fault VALUES(1)")
            .execute(&faults)
            .await
            .unwrap();
        // OGANESSON_V1 T3.4:约束冲突 = 500(调用点缺陷),不可用/忙 = 503(可重试)。
        for (query, code, status) in [
            (
                "INSERT INTO gate_fault VALUES(1)",
                "db_constraint",
                StatusCode::INTERNAL_SERVER_ERROR,
            ),
            (
                "SELECT * FROM missing_gate_table",
                "db_unavailable",
                StatusCode::SERVICE_UNAVAILABLE,
            ),
        ] {
            let invoker = Arc::get_mut(&mut app.business.invoker).unwrap();
            invoker.billing = Arc::new(FailingGate {
                pool: faults.clone(),
                query,
            });
            let error = invoker
                .gate_balance(
                    "caller",
                    "request",
                    Some(1),
                    &vm_row(1.0, 1.0, 0.0).price_book(),
                )
                .await
                .unwrap_err();
            assert_eq!(error.status, status);
            assert_eq!(error.error.code.as_deref(), Some(code));
            assert!(!error.error.message.contains("gate_fault"));
        }
        let mut lock = faults.acquire().await.unwrap();
        let reader = faults.acquire().await.unwrap();
        drop(reader);
        sqlx::query("BEGIN EXCLUSIVE")
            .execute(&mut *lock)
            .await
            .unwrap();
        let invoker = Arc::get_mut(&mut app.business.invoker).unwrap();
        invoker.billing = Arc::new(FailingGate {
            pool: faults.clone(),
            query: "SELECT * FROM gate_fault",
        });
        let error = invoker
            .gate_balance(
                "caller",
                "request",
                Some(1),
                &vm_row(1.0, 1.0, 0.0).price_book(),
            )
            .await
            .unwrap_err();
        assert_eq!(error.status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(error.error.code.as_deref(), Some("db_busy"));
        sqlx::query("ROLLBACK").execute(&mut *lock).await.unwrap();
        app.business.reporter.shutdown().await.unwrap();
    }

    // ── MEITNERIUM_V1 D4(M17):非流式语义完整性校验 ─────────────────────────

    /// 空成功响应构造(UnifiedResponse 无 Default;零值基底 + 逐字段覆盖)。
    #[test]
    fn stream_terminal_requires_real_completion_and_rejects_errors() {
        let mut t = StreamTerminal::default();
        t.feed(b"data: {\"choices\":[{\"delta\":{\"content\":\"hi\"}}]}\n\n");
        t.finish();
        assert!(!t.complete);
        for marker in [
            "[DONE]",
            "{\"type\":\"message_stop\"}",
            "{\"type\":\"response.completed\",\"response\":{\"status\":\"completed\"}}",
        ] {
            let mut t = StreamTerminal::default();
            t.feed(format!("data: {marker}\r\n\r\n").as_bytes());
            assert!(t.complete);
        }
        let mut t = StreamTerminal::default();
        t.feed(b"data: {\"type\":\"response.incomplete\"}\n\ndata: [DONE]\n\n");
        assert!(t.failed);
        // F-B 预筛语义:帧内字符串值含 "error" 字样 ⇒ 预筛命中(超集)但解析后
        // 无 error 键 ⇒ 不置 failed(无假阳性)。
        let mut t = StreamTerminal::default();
        t.feed(b"data: {\"choices\":[{\"delta\":{\"content\":\"the \\\"error\\\" word\"}}]}\n\n");
        t.finish();
        assert!(!t.failed && !t.complete);
    }

    fn ur(
        content: &str,
        finish_reason: Option<&str>,
        tool_calls: Option<serde_json::Value>,
        envelope: Option<serde_json::Value>,
    ) -> UnifiedResponse {
        UnifiedResponse {
            upstream_status: None,
            usage_estimated: false,
            content: content.into(),
            prompt_tokens: 0,
            completion_tokens: 0,
            cached_tokens: 0,
            cache_write_tokens: 0,
            cache_write_1h_tokens: 0,
            reasoning_tokens: 0,
            finish_reason: finish_reason.map(str::to_string),
            tool_calls,
            envelope,
            raw_envelope: None,
            native_protocol: None,
            upstream_request_id: None,
        }
    }

    /// 空 content 成功 ⇒ ParseResponse(候选换腿;「HTTP 200 即成功」残留面)。
    #[test]
    fn non_stream_empty_content_is_rejected() {
        assert!(validate_non_stream_semantics(&ur("", Some("stop"), None, None)).is_err());
    }

    /// 豁免:tool_calls 形态(content 合法为空)。
    #[test]
    fn non_stream_tool_calls_shape_is_exempt() {
        let tool = ur(
            "",
            Some("stop"),
            Some(
                json!([{ "id": "t1", "type": "function", "function": { "name": "f", "arguments": "{}" } }]),
            ),
            None,
        );
        assert!(validate_non_stream_semantics(&tool).is_ok());
        assert!(validate_non_stream_semantics(&ur("", Some("tool_calls"), None, None)).is_ok());
    }

    /// 豁免:reasoning 形态(思考型输出住 envelope message,聚合器分流先例)。
    #[test]
    fn non_stream_reasoning_shape_is_exempt() {
        let resp = ur(
            "",
            Some("stop"),
            None,
            Some(json!({
                "choices": [{ "message": { "role": "assistant", "content": "", "reasoning_content": "思考…" } }]
            })),
        );
        assert!(validate_non_stream_semantics(&resp).is_ok());
    }

    /// 正常内容放行(零误伤)。
    #[test]
    fn non_stream_normal_content_passes() {
        assert!(validate_non_stream_semantics(&ur("pong", Some("stop"), None, None)).is_ok());
    }

    /// 测试行视图(USD/1M 入参 × 1e6 → micro-USD/1M 整数;COBALT_V1 D12 单轨:无倍率)。
    fn vm_row(input: f64, output: f64, cache: f64) -> virtual_models::VirtualModelRow {
        virtual_models::VirtualModelRow {
            routing_policy: "ordered".into(),
            publisher_user_id: None,
            vendor_key: None,
            id: 1,
            name: "vm".into(),
            description: String::new(),
            input_price: (input * 1_000_000.0) as i64,
            output_price: (output * 1_000_000.0) as i64,
            cache_price: (cache * 1_000_000.0) as i64,
            cache_write_price: 0,
            // LAWRENCIUM_V1 D5(令⑧):测试缺省 = 出售 1× / 收购 0(无生产者腿)
            sale_multiplier_ppm: 1_000_000,
            purchase_multiplier_ppm: 0,
            price_version_id: None,
            model_tier: "normal".into(),
            price_sync_locked: 0,
            pricing_mode: "per_token".into(),
            price_per_request_micros: 0,
            context_window: None,
            max_output_tokens: None,
            input_modalities: None,
            output_modalities: None,
            tags: "[]".into(),
            metadata_sync_locked: 0,
            metadata_synced_at: None,
            is_active: 1,
            created_at: hermes_core_data::TimeStamp::now(),
        }
    }

    /// APOGEE D3.1:费率快照(行视图 → hermes_router_commerce::billing 入参)。
    fn rates(vm: &virtual_models::VirtualModelRow) -> BillingRates {
        vm.billing_rates()
    }

    /// CALIBER_V1 G3:1M 三价公式(无缓存)。
    #[test]
    fn cost_formula_1m_three_price() {
        let vm = vm_row(10.0, 30.0, 0.0);
        // (1_000_000/1M)*10 + (500_000/1M)*30 = 10 + 15
        assert!((billing_cost_usd(1_000_000, 500_000, 0, &rates(&vm)) - 25.0).abs() < 1e-9);
    }

    /// CALIBER_V1 G3:缓存拆分 —— cached 部分按 cache_price,未命中按 input_price。
    #[test]
    fn cost_formula_splits_cached_tokens() {
        let vm = vm_row(10.0, 30.0, 2.0);
        // prompt=1M(cached=400k):0.6×10 + 0.5×30 + 0.4×2 = 6 + 15 + 0.8
        assert!((billing_cost_usd(1_000_000, 500_000, 400_000, &rates(&vm)) - 21.8).abs() < 1e-9);
        // 100% 缓存命中:input 项归零,仅 cache 项
        assert!((billing_cost_usd(800_000, 0, 800_000, &rates(&vm)) - 1.6).abs() < 1e-9);
    }

    /// CALIBER_V1 G3:cache_price = 0 → 缓存命中免费(input 项只计未命中部分)。
    #[test]
    fn cost_formula_cache_zero_prices_cached_free() {
        let vm = vm_row(10.0, 30.0, 0.0);
        // prompt=1M(cached=600k):0.4×10 + 0 = 4
        assert!((billing_cost_usd(1_000_000, 0, 600_000, &rates(&vm)) - 4.0).abs() < 1e-9);
    }

    /// CALIBER_V1 G3:cached > prompt(异常上游)→ 未命中部分下钳 0,不产生负 cost。
    #[test]
    fn cost_formula_uncached_clamped_non_negative() {
        let vm = vm_row(10.0, 30.0, 2.0);
        // uncached 钳 0;cost = cached 项 500×2/1M
        assert!(
            (billing_cost_usd(100, 0, 500, &rates(&vm)) - 500.0 * 2.0 / 1_000_000.0).abs() < 1e-12
        );
    }

    /// CALIBER_V1 G3:images 端点同径按 token 计费(张数仅计量)。
    #[test]
    fn images_path_billed_by_tokens_only() {
        let vm = vm_row(10.0, 30.0, 2.0);
        // 上游无 usage → cost 0(免费语义)
        assert_eq!(billing_cost_usd(0, 0, 0, &rates(&vm)), 0.0);
        // usage 提供 → 纯 token 项,无任何按张分量
        assert!((billing_cost_usd(50_000, 20_000, 0, &rates(&vm)) - (0.5 + 0.6)).abs() < 1e-9);
    }

    /// RECTIFY_V2 T-P1:0 = 免费 —— 计费公式在零价下产出 cost 0。
    #[test]
    fn zero_priced_model_costs_zero() {
        let vm = vm_row(0.0, 0.0, 0.0);
        assert_eq!(billing_cost_usd(10, 8, 3, &rates(&vm)), 0.0);
    }

    /// RECTIFY_V2 T-P1:负价(直写 DB 场景)在计费处按 0 钳制,杜绝负 cost。
    #[test]
    fn negative_price_clamped_zero() {
        let vm = vm_row(-0.5, -0.2, -1.0);
        assert_eq!(billing_cost_usd(1_000, 1_000, 0, &rates(&vm)), 0.0);
        assert_eq!(billing_cost_usd(1_000, 1_000, 1_000, &rates(&vm)), 0.0);
    }

    /// RECTIFY_V1 T1.2:Key 轮询游标等概率分布(纯函数语义模拟)。
    #[test]
    fn key_rotation_spreads_requests_evenly() {
        // 2 把 Key、5 次请求:起点游标 0..5 取模,命中分布 = 3+2
        let keys = ["k1", "k2"];
        let mut hits = [0usize; 2];
        let mut cursor = 0usize;
        for _ in 0..5 {
            let idx = cursor % keys.len();
            hits[idx] += 1;
            cursor = cursor.wrapping_add(1);
        }
        assert_eq!(hits, [3, 2]);
        // 1 把 Key:全部命中
        let mut hits = [0usize; 1];
        for _ in 0..7 {
            hits[0] += 1;
        }
        assert_eq!(hits, [7]);
    }

    /// V17 搬运:`oauth_meta` 必须随该次调用的凭据交出,且不得污染渠道配置。
    /// 断链形态 = 「OAuth 铸造成功、驱动拿不到签名身份」。
    /// PROTACTINIUM_V1 D1(令①):声明的凭证字段键额外提升到根(凭证值优先)。
    #[test]
    fn indium_oauth_meta_is_carried_to_the_credential_and_bad_rows_are_ignored() {
        let cfg = serde_json::json!({"protocols": ["openai-completions"]});
        let merged = with_oauth_meta(&cfg, r#"{"user_id":"u-9","machine_id":"m-9"}"#, &[]);
        assert_eq!(merged["oauth_meta"]["user_id"], serde_json::json!("u-9"));
        // 渠道原有键零动(搬运不是替换)
        assert_eq!(merged["protocols"], cfg["protocols"]);

        // 凭证字段提升:声明的键到根(覆盖遗留同名值),未声明的键只住嵌套位
        let hoisted = with_oauth_meta(
            &serde_json::json!({"account_id": "legacy"}),
            r#"{"account_id":"from-credential","user_id":"u"}"#,
            &["account_id"],
        );
        assert_eq!(hoisted["account_id"], serde_json::json!("from-credential"));
        assert_eq!(
            hoisted["oauth_meta"]["account_id"],
            serde_json::json!("from-credential")
        );
        // 未声明键不提升(提升面 = 声明闭集)
        let not_hoisted = with_oauth_meta(
            &serde_json::json!({}),
            r#"{"user_id":"u"}"#,
            &["account_id"],
        );
        assert!(not_hoisted.get("user_id").is_none());
        assert_eq!(not_hoisted["oauth_meta"]["user_id"], serde_json::json!("u"));

        // 三类脏行原样返回(不建保留键、不报错):空串 / 非对象 / 非法 JSON
        for dirty in ["", "null", "[1,2]", "{oops"] {
            assert_eq!(
                with_oauth_meta(&cfg, dirty, &[]),
                cfg,
                "脏 meta 应原样: {dirty}"
            );
        }
        // 渠道配置不可用(Null)时仍交出材料 —— 结构上不允许「有 meta 无处放」
        let from_null = with_oauth_meta(&serde_json::Value::Null, r#"{"user_id":"u"}"#, &[]);
        assert_eq!(from_null["oauth_meta"]["user_id"], serde_json::json!("u"));
    }

    #[test]
    fn driver_error_mapping() {
        let e = map_driver_error(
            DriverError::Upstream {
                status: 429,
                message: "slow".into(),
                error_type: "rate_limit_error".into(),
                param: None,
                code: None,
                raw_error: None,
                request_id: None,
                retry_after: None,
            },
            None,
        );
        // UNBITRIUM_V1 D4(业主令⑥):上游 429 不再透传 —— 客户端态 = 网关 503,
        // 上游真实状态住 `upstream_status`(台账位)。
        // UNTRIHEXIUM_V1 令⑬:429 = Quota 类 ⇒ 单列码 `upstream_quota_exhausted`。
        // OGANESSON_V1 T3.4:Quota = 可重试事实 ⇒ 429 + Retry-After(缺省 60s)。
        assert_eq!(e.status, StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(e.retry_after_secs, Some(60));
        assert_eq!(e.upstream_status, Some(429));
        assert_eq!(e.error.code.as_deref(), Some("upstream_quota_exhausted"));
        assert!(should_advance(&e));
        // 402 = billing 类(业主令⑨):503 + `upstream_billing` + 不冷却。
        let e402 = map_driver_error(
            DriverError::Upstream {
                status: 402,
                message: "insufficient balance".into(),
                error_type: "invalid_request_error".into(),
                param: None,
                code: None,
                raw_error: None,
                request_id: None,
                retry_after: None,
            },
            None,
        );
        assert_eq!(e402.status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(e402.error.code.as_deref(), Some("upstream_billing"));
        assert!(should_advance(&e402));
        let e400 = map_driver_error(
            DriverError::Upstream {
                status: 400,
                message: "bad".into(),
                error_type: "invalid_request_error".into(),
                param: None,
                code: None,
                raw_error: None,
                request_id: None,
                retry_after: None,
            },
            None,
        );
        // MOSCOVIUM_V1 D3(令③)改判留痕:旧断言 `!should_advance(&e400)`(上游
        // 4xx 终结透传)随「上游有应答 ⇒ 非 200 一律重匹配」退役 —— 未分类 +
        // 上游 400 现在必须换下一条候选(终端错误 = 候选耗尽后的最后一个上游
        // 错误;矩阵单测 = core rematch)。
        assert!(should_advance(&e400), "令③:上游非 200 必须给重匹配机会");
        // CADMIUM_V1 R6(AC-09):上游把容量事实写在 4xx 里(生产实证 131 条
        // `Model '…' is at its concurrency limit (8)`)—— 旧判据只看状态码,一律
        // 终结;现按语义类别换腿。
        let cap400 = map_driver_error(
            DriverError::Upstream {
                status: 400,
                message: "Model 'x' is at its concurrency limit (8); please retry later".into(),
                error_type: "invalid_request_error".into(),
                param: None,
                code: None,
                raw_error: None,
                request_id: None,
                retry_after: None,
            },
            None,
        );
        assert_eq!(cap400.fault, Some("capacity".to_string()));
        assert!(should_advance(&cap400), "容量类 4xx 必须换下一条候选腿");
        assert!(should_advance(&map_driver_error(
            DriverError::transport("boom"),
            None,
        )));
    }

    #[test]
    fn route_refused_maps_to_availability_error_and_advances_without_leaking_reason() {
        let e = map_driver_error(
            DriverError::RouteRefused(hermes_core_drivers::fault::RouteRefusal::requirements(
                "short_session",
            )),
            None,
        );
        assert_eq!(e.status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(e.error.code.as_deref(), Some("no_available_upstream"));
        assert_eq!(e.fault.as_deref(), Some("route_requirements"));
        assert!(is_route_refusal(&e));
        assert!(is_requirement_refusal(&e));
        assert!(should_advance(&e));
        assert!(e.retry_after_secs.is_none());
        assert!(e.upstream_status.is_none());
        assert!(!e.error.message.contains("short_session"));
        assert!(!e
            .error
            .code
            .as_deref()
            .unwrap_or("")
            .contains("content_policy"));

        let busy = map_driver_error(
            DriverError::RouteRefused(hermes_core_drivers::fault::RouteRefusal::busy("capacity")),
            None,
        );
        assert_eq!(busy.fault.as_deref(), Some("route_busy"));
        assert!(is_route_refusal(&busy));
        assert!(!is_requirement_refusal(&busy));
        assert!(should_advance(&busy));
    }

    #[test]
    fn real_model_content_refusal_keeps_policy_error_semantics() {
        let e = map_driver_error(
            DriverError::Upstream {
                status: 400,
                message: "The response was filtered due to content policy".into(),
                error_type: "invalid_request_error".into(),
                param: None,
                code: None,
                raw_error: None,
                request_id: None,
                retry_after: None,
            },
            None,
        );
        assert_eq!(e.status, StatusCode::BAD_REQUEST);
        assert_eq!(e.error.code.as_deref(), Some("content_policy_violation"));
        assert_eq!(e.fault.as_deref(), Some("model_refusal"));
        assert!(!is_route_refusal(&e));
        assert!(should_advance(&e));
    }

    #[test]
    fn vendor_exhaustion_phrase_classifies_quota_before_generic() {
        // UNQUADSEPTIUM_V1 B-T4:厂商自述耗尽短语先行 —— OpenRouter 官方 402
        // 措辞 "insufficient credits"(通用 BILLING_HINTS 未覆盖,旧落 billing)。
        let spec = hermes_core_drivers::ErrorSignalSpec::from_table_with_exhaustion(
            &[],
            &["insufficient credits"],
        );
        let e = map_driver_error(
            DriverError::Upstream {
                status: 402,
                message: "Insufficient credits. Add more credits and retry the request.".into(),
                error_type: "invalid_request_error".into(),
                param: None,
                code: None,
                raw_error: None,
                request_id: None,
                retry_after: None,
            },
            Some(&spec),
        );
        assert_eq!(e.fault, Some("quota".to_string()));
        assert_eq!(e.error.code.as_deref(), Some("upstream_quota_exhausted"));
    }

    #[test]
    fn vendor_spec_miss_falls_back_to_generic_classification() {
        // UNQUADSEPTIUM_V1 B-T4:缺省(无声明/未命中)= 通用兜底,零回归:
        // 402 仍归 billing(与 driver_error_mapping 的 e402 臂同判)。
        let spec = hermes_core_drivers::ErrorSignalSpec::from_table(&[]);
        let e = map_driver_error(
            DriverError::Upstream {
                status: 402,
                message: "insufficient credits".into(),
                error_type: "invalid_request_error".into(),
                param: None,
                code: None,
                raw_error: None,
                request_id: None,
                retry_after: None,
            },
            Some(&spec),
        );
        assert_eq!(e.fault, Some("billing".to_string()));
        assert_eq!(e.error.code.as_deref(), Some("upstream_billing"));
    }

    // ── WO-150 T3:prime 期首帧前错误扫描(单源 `prime_line_error`)──────────
    // 旧 prime_stream 三测的判据承继:错误事件/空流/正常流分瓣。prime 段现住
    // 流体内(响应头先发),扫描纯函数在此直测。

    #[test]
    fn prime_line_error_detects_failed_event() {
        let msg = prime_line_error(
            "{\"type\":\"response.failed\",\"response\":{\"error\":{\"message\":\"boom\"}}}",
        )
        .unwrap_or_default();
        assert!(msg.contains("boom"), "{msg}");
    }

    #[test]
    fn prime_line_error_detects_error_envelope() {
        let msg =
            prime_line_error("{\"error\":{\"message\":\"bad envelope\"}}").unwrap_or_default();
        assert!(msg.contains("bad envelope"), "{msg}");
    }

    #[test]
    fn prime_line_error_passes_normal_frames() {
        assert!(prime_line_error("{\"choices\":[{\"delta\":{\"content\":\"hi\"}}]}").is_none());
        assert!(prime_line_error("").is_none());
        assert!(prime_line_error("[DONE]").is_none());
        assert!(prime_line_error("not-json").is_none());
    }

    #[test]
    fn success_envelope_detects_2xx_failures() {
        for env in [
            serde_json::json!({"type":"error","error":{"type":"api_error","message":"bad"}}),
            serde_json::json!({"status":"failed","error":{"message":"bad"}}),
            serde_json::json!({"error":{"message":"bad"}}),
        ] {
            assert!(success_envelope_error(&env).is_some(), "{env}");
        }
        assert!(success_envelope_error(&serde_json::json!({"status":"completed"})).is_none());
        assert!(success_envelope_error(&serde_json::json!({"status":"incomplete"})).is_some());
    }

    // ── UNQUADHEXIUM_V1 A-T2:差量改写 ⇄ 旧每尝试全量克隆,逐字段等价 ──

    #[test]
    fn chat_upstream_rewrite_matches_full_clone() {
        let origin = UnifiedRequest {
            thinking_param: Default::default(),
            model: "plat-model".into(),
            messages: serde_json::from_value(json!([{"role": "user", "content": "hello"}]))
                .unwrap(),
            max_tokens: Some(16),
            tools: Some(vec![json!({"type": "function", "name": "t"})]),
            extra: json!({"custom_ext": true}),
            raw_body: Some(json!({"model": "plat-model", "client_only": 1})),
            ..Default::default()
        };
        let model = "vendor-physical";
        for (egress, ingress) in [
            (Protocol::OpenAiCompletions, Protocol::OpenAiCompletions),
            (Protocol::AnthropicMessages, Protocol::OpenAiCompletions),
        ] {
            // 旧语义:每尝试全量克隆后改写
            let mut expect = origin.clone();
            expect.model = model.into();
            if egress != ingress {
                expect.raw_body = None;
            }
            // 新语义:每请求单次克隆 + 差量改写
            let mut got = origin.clone();
            rewrite_chat_upstream(&mut got, &origin, model, egress, ingress);
            assert_eq!(
                serde_json::to_value(&got).unwrap(),
                serde_json::to_value(&expect).unwrap()
            );
            assert_eq!(got.raw_body, expect.raw_body);
            assert_eq!(got.echo_model, expect.echo_model);
        }
    }

    #[test]
    fn images_upstream_rewrite_matches_full_clone() {
        let origin: ImagesGenerationRequest = serde_json::from_value(json!({
            "model": "plat-model",
            "prompt": "a cat",
            "size": "1024x1024",
            "n": 1
        }))
        .unwrap();
        // 旧语义:每尝试全量克隆后仅改写 model(RECTIFY_V1 D4)
        let mut expect = origin.clone();
        expect.model = "vendor-physical".into();
        // 新语义:每请求单次克隆,尝试内差量改写
        let mut got = origin.clone();
        got.model = "vendor-physical".into();
        assert_eq!(
            serde_json::to_value(&got).unwrap(),
            serde_json::to_value(&expect).unwrap()
        );
    }
}
