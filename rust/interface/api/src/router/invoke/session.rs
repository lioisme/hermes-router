//! invoker 共享骨架（UNQUADHEXIUM_V1 A-T1 自 invoker.rs 拆分）：受理/超时/报告/结算
//! 与路由尝试序列等跨操作单源。逐字搬运，语义零变化。

use crate::db::settings;
use crate::db::{channels, physical_models, route_targets, virtual_models};
use hermes_core_drivers::fault::FailureClass;
use hermes_router_platform::error::GatewayError;
use serde_json::Value;
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;
// Core routing supplies decision primitives; call facts and accounting stay here.
use crate::router::inflight::{AttemptRef, InflightBegin};
use crate::router::invoker::{
    settlement_payer, Attempt, AuthorizeFailure, BillingBriefing, BillingRates, DecisionKey,
    ModelInvoker, ProducerLeg, RoutingRuntime, SettlementSnapshot, ACCOUNT_EXHAUSTION_PHRASES,
    DEFAULT_ROUTE_KIND, WALLET_GATE_DEFAULT_COMPLETION_TOKENS, WALLET_GATE_PROMPT_BOUND_TOKENS,
};
use crate::router::record::{
    DecisionEvent, FailCtx, LegRef, RequestFacts, RequestGuard, UsageRecord, UsageStatus,
};
use hermes_core_drivers::wire::UnifiedResponse;
use hermes_core_drivers::{ChannelCredential, Driver, DriverError, Protocol};
use hermes_core_routing::capacity::{CapacityPermit, CapacityRejection};
use hermes_core_routing::planning::{
    attempt_policy, plan_attempts, AttemptPolicyKind, EndpointSlot,
};
use hermes_core_routing::policy::{route_policy, PolicyCtx, RoutePolicyKind};
use hermes_core_routing::resilience::{BackoffGrowth, ResilienceParams, RetryBudget};
use hermes_core_routing::{demote_key_for, LegHealth, RouteLeg};
use hermes_router_platform::error::{
    self as openai, ApiError, ERROR_CODE_INVALID_PAYLOAD, ERROR_CODE_UNSUPPORTED_PARAMETER,
    ERROR_CODE_UPSTREAM_BILLING, ERROR_CODE_UPSTREAM_QUOTA,
};

impl ModelInvoker {
    /// UNQUADHEXIUM_V1 A-T1:受理/超时/报告共享骨架(三入口单源)——
    /// `begin` 入册 → 出站超时包裹 → 超时归因 `request_deadline_error` →
    /// 失败经 [`Self::report_error`] 以受理前视角落终态(`FailCtx::pre_candidates`,
    /// model = None)后收站;成功把返回值连同在途守卫交还调用方(chat 流式腿把守卫
    /// 移交流生成器随连接存活,非流式腿立即收站)。
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn guarded<T>(
        &self,
        request_id: &str,
        user_id: &str,
        client_ip: &str,
        user_agent: &str,
        api_key_id: Option<i64>,
        begin: InflightBegin,
        facts: RequestFacts,
        fut: impl Future<Output = Result<T, GatewayError>>,
    ) -> Result<(T, RequestGuard), GatewayError> {
        let owner = self.reporter.begin(begin).await.map_err(lifecycle_error)?;
        let deadline = self.outbound_policy().await.request;
        match tokio::time::timeout(deadline, fut)
            .await
            .unwrap_or_else(|_| Err(request_deadline_error()))
        {
            Ok(value) => Ok((value, owner)),
            Err(error) => {
                self.report_error(
                    request_id,
                    client_ip,
                    user_agent,
                    user_id,
                    api_key_id,
                    &error,
                    &FailCtx::pre_candidates(None),
                    &facts,
                    None,
                )
                .await?;
                drop(owner);
                Err(error)
            }
        }
    }

    pub(crate) async fn live_attempt_begin(
        &self,
        request_id: &str,
        who: AttemptRef,
    ) -> Result<(), GatewayError> {
        self.reporter
            .attempt(request_id, who)
            .await
            .map_err(lifecycle_error)
    }
    // WO-122 令⑤b:8 参 = UsageSink::attempt_outcome 的直通转发(尝试事实轨原样过桥;
    // 合 struct 只会把同一组值换个载体)。
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn live_attempt_end(
        &self,
        request_id: &str,
        who: AttemptRef,
        matched: bool,
        upstream_status: Option<i64>,
        gateway_status: Option<i64>,
        failure_class: Option<String>,
        client_message: Option<String>,
        detail: Option<String>,
        attempt_started: std::time::Instant,
    ) -> Result<(), GatewayError> {
        self.reporter
            .attempt_outcome(
                request_id,
                who,
                matched,
                upstream_status,
                gateway_status,
                failure_class,
                client_message,
                detail,
                attempt_started.elapsed().as_millis() as i64,
            )
            .await
            .map_err(lifecycle_error)
    }
    /// MOSCOVIUM_V1 D1:失败归因三件单点(GatewayError → 轨迹;原文截断 512)。
    pub(crate) fn live_failure_of(ge: &GatewayError) -> LiveFailure {
        // UNBITRIUM_V1 D4(业主令⑥):五件 = 上游状态 / 网关状态 / 失败类 /
        // 客户端文案(网关固定串,用户面)/ 上游原文(管理端)。两状态分列。
        (
            ge.upstream_status_column(),
            Some(i64::from(ge.status.as_u16())),
            ge.fault.clone(),
            Some(ge.error.message.clone()),
            ge.raw_error
                .as_ref()
                .map(|value| value.to_string())
                .or_else(|| Some(ge.error.message.clone())),
        )
    }
    /// APOGEE_V1 D6.2:出站超时策略按请求构造(settings 键每请求读库,
    /// 管理员改完即生效;DB 故障回退内置缺省 = 现硬编码值,行为不变)。
    pub(crate) async fn outbound_policy(&self) -> hermes_core_drivers::OutboundPolicy {
        // CURIUM D6(CU-13):快照读(admin 写后热交换;语义 = 既有 getter 的
        // clamp/回缺省,装载时已归一,此处零回源)
        let snap = self.gateway_settings.load();
        hermes_core_drivers::OutboundPolicy {
            request: Duration::from_secs(snap.upstream_request_timeout_secs.max(1) as u64),
            list: Duration::from_secs(snap.upstream_list_timeout_secs.max(1) as u64),
            // RHENIUM_V1 T5.1:两项都是**宿主策略** —— 本网关计量需要 usage 帧,
            // 会话亲和是本网关的产品行为;Core 不再预设。
            include_usage: true,
            session_affinity: true,
            ..Default::default()
        }
    }
    /// PRASEODYMIUM_V1 D3/D4(ADR-P2/P5):路由运行时上下文每请求装载
    /// (判定在核心、查数经组合根 —— 与 cooldown 地板同范式;DB 故障回缺省
    /// = 现状等值,fail-open)。UNQUADPENTIUM_V1 令⑪:ADR-P8 总开关退役,
    /// 新路由体系无条件生效。
    pub(crate) async fn routing_runtime(&self) -> RoutingRuntime {
        let snapshot = self.gateway_settings.load();
        RoutingRuntime {
            params: ResilienceParams {
                cooldown_floor_secs: snapshot.leg_cooldown_secs,
                backoff_multiplier_permille: snapshot.resilience_backoff_multiplier_permille,
                backoff_cap_secs: snapshot.resilience_backoff_cap_secs,
                growth: BackoffGrowth::from_setting(&snapshot.resilience_backoff_growth),
                max_cooldowns: snapshot.resilience_max_cooldowns,
                failure_threshold: snapshot.resilience_failure_threshold,
                half_open_probes: snapshot.resilience_half_open_probes,
                error_rate_window_secs: snapshot.resilience_error_rate_window_secs,
                error_rate_min_samples: snapshot.resilience_error_rate_min_samples,
                error_rate_threshold_permille: snapshot.resilience_error_rate_threshold_permille,
            },
            budget: RetryBudget {
                route_layer_max: 0,
                channel_layer_max: 0,
                same_leg_max: snapshot.retry_same_leg_max,
                total_time_budget_ms: snapshot.retry_total_time_budget_ms,
            },
            rules_enabled: snapshot.attribution_rules_enabled == 1,
            rules: crate::db::routing_policies::active_error_rules(&self.pool)
                .await
                .unwrap_or_default(),
        }
    }
    /// PRASEODYMIUM_V1 D7:决策事件单点发射(采样/缓冲在 Sink 适配器内;
    /// 观测面零反压 —— 发射即返回)。入参 = 决策键组(单结构,禁 13 位置参)。
    /// UNTRIBIUM_V1 F5:同步入队,删除 per-event `tokio::spawn`(高频下纯
    /// 分配 churn;入队 = 锁内 push + notify,零阻塞点)。
    pub(crate) fn emit_decision(&self, d: DecisionKey) {
        let event = DecisionEvent {
            request_id: d.request_id,
            virtual_model_id: d.vm_id,
            layer: Some(d.layer),
            route_id: d.route_id,
            channel_id: d.channel_id,
            endpoint_id: d.endpoint_id,
            credential_id: d.credential_id,
            action: Some(d.action),
            failure_class: d.failure_class,
            rule_id: d.rule_id,
            detail: d.detail,
            elapsed_ms: d.elapsed_ms,
            created_at: hermes_core_primitives::time::now_epoch(),
        };
        self.decisions.record(event);
    }
    /// PRASEODYMIUM_V1 D1:平台模型生效路由策略 kind(注册表判定单点)。
    /// UNQUADPENTIUM_V1 令⑪:旧列兜底随 `routing_strategy` 退役;
    /// NULL 策略行 = 缺省 [`DEFAULT_ROUTE_KIND`]。
    pub(crate) async fn resolve_route_kind(&self, vm: &virtual_models::VirtualModelRow) -> String {
        match vm.routing_policy_id {
            Some(pid) => {
                crate::db::routing_policies::resolve_route_kind(
                    &self.pool,
                    Some(pid),
                    DEFAULT_ROUTE_KIND,
                )
                .await
            }
            None => DEFAULT_ROUTE_KIND.to_string(),
        }
    }
    /// 业主令（2026-12-11 第二批）：容量感知选路。
    ///
    /// 策略序仍由 `order_by_kind` 单源生成（旋转态语义不变）；本件把“已知繁忙”
    /// 的腿移到队尾：路由/凭据健康、实例/凭据余量、private 可见性、上游容量繁忙
    /// 标记。全部繁忙时 fail-open 回退策略序，由既有容量队列与重试环处理。
    pub(crate) fn order_routable_by_kind(
        &self,
        kind: &str,
        vm_id: i64,
        routes: &[RouteLeg],
        book: &hermes_router_commerce::billing::PriceBook,
        targets: &route_targets::InvocationTargets,
        caller: Option<&str>,
    ) -> Vec<RouteLeg> {
        let ordered = self.order_by_kind(kind, vm_id, routes, book);
        let now = hermes_core_primitives::time::now_epoch();
        let busy = self.busy_models(now);
        let mut available = Vec::with_capacity(ordered.len());
        let mut blocked = Vec::new();
        for leg in ordered {
            if Self::leg_has_capacity(&leg, targets, caller, &busy, now, &self.inflight.capacity) {
                available.push(leg);
            } else {
                blocked.push(leg);
            }
        }
        if available.is_empty() {
            // 全部已知繁忙/冷却：不硬拒绝，按策略序放行并交给容量队列。
            blocked
        } else {
            available.extend(blocked);
            available
        }
    }

    /// One candidate leg's known availability. Read-only: never consumes a
    /// half-open probe (the candidate loop owns `LegHealth` transitions).
    fn leg_has_capacity(
        leg: &RouteLeg,
        targets: &route_targets::InvocationTargets,
        caller: Option<&str>,
        busy_models: &std::collections::HashSet<i64>,
        now: i64,
        capacity: &hermes_core_routing::capacity::CapacityState,
    ) -> bool {
        if busy_models.contains(&leg.physical_model_id) {
            return false;
        }
        let Some(pm) = targets.models.get(&leg.physical_model_id) else {
            return false;
        };
        if pm.is_active == 0 || !targets.active_models.contains(&pm.id) {
            return false;
        }
        if targets.blocked_models.contains(&pm.id) {
            return false;
        }
        let Some(channel) = targets.channels.get(&pm.channel_id) else {
            return false;
        };
        if !channel.is_active() || !targets.instances.contains_key(&channel.id) {
            return false;
        }
        if targets.endpoints.get(&channel.id).is_some_and(|pool| {
            !pool.is_empty() && pool.iter().all(|endpoint| !endpoint.is_active())
        }) {
            return false;
        }
        let all = targets
            .credentials
            .get(&channel.id)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let limits = targets
            .capacity
            .get(&channel.id)
            .copied()
            .unwrap_or_default();
        // 容量计数与许可同键：`CapacityPermit`/`resolve_channel_attempts` 用
        // `provider_instances.id`，候选排序必须同源（channel.id 与 instance.id
        // 在删除重建/迁移后可能不相等）。
        let instance_id = targets
            .instances
            .get(&channel.id)
            .map_or(-channel.id, |instance| instance.id);
        if all.is_empty() {
            // Anonymous channel: only the instance slot applies.
            return capacity.headroom(instance_id, &[], limits).instance_free;
        }
        // 与 `resolve_channel_attempts` 同判据：active/未过期/非 disabled/
        // private 仅权利人；全冷却时 fail-open 交给既有让位逻辑。
        let eligible = targets.eligible_credential_ids(channel.id, caller, now);
        if eligible.is_empty() {
            return false;
        }
        let live: Vec<i64> = eligible
            .iter()
            .copied()
            .filter(|id| !targets.cooling_credentials.contains(id))
            .collect();
        let candidates = if live.is_empty() { eligible } else { live };
        let headroom = capacity.headroom(instance_id, &candidates, limits);
        headroom.instance_free && headroom.credential_free
    }
    /// PRASEODYMIUM_V1 D1:按 kind 出候选序(注册表单消费点;swrr 族吃旋转态,
    /// least_inflight 吃在途计数,least_cost 吃 PriceBook sale 价观测)。
    /// 调用点两链共用 —— 序生成唯一入口。
    pub(crate) fn order_by_kind(
        &self,
        kind: &str,
        vm_id: i64,
        routes: &[RouteLeg],
        book: &hermes_router_commerce::billing::PriceBook,
    ) -> Vec<RouteLeg> {
        let policy_kind = RoutePolicyKind::parse(kind);
        match policy_kind {
            RoutePolicyKind::PriorityWeight
            | RoutePolicyKind::WeightedRoundRobin
            | RoutePolicyKind::Failover
            | RoutePolicyKind::Random => {
                // 旋转态族:经注册表走新实现(等值性由 D12 等值测试集钉住)
                let ctx = PolicyCtx::new(vm_id, &self.rotation);
                route_policy(policy_kind).order(routes, &ctx)
            }
            RoutePolicyKind::LeastInflight => {
                let ctx = PolicyCtx::new(vm_id, &self.rotation).with_inflight(&self.inflight);
                route_policy(policy_kind).order(routes, &ctx)
            }
            RoutePolicyKind::LeastCost => {
                // WO-146 C-T5:PriceBook sale 价观测注入(并列回 SWRR 由策略保证)
                let prices = least_cost_price_map(book, routes);
                let ctx = PolicyCtx::new(vm_id, &self.rotation).with_prices(&prices);
                route_policy(policy_kind).order(routes, &ctx)
            }
        }
    }
    pub(crate) fn acquire_capacity(
        &self,
        route_id: i64,
        attempt: &Attempt,
    ) -> Result<CapacityPermit, GatewayError> {
        CapacityPermit::acquire(
            self.inflight.clone(),
            route_id,
            attempt.instance_id,
            attempt.credential_id,
            attempt.capacity,
        )
        .map_err(|rejection| match rejection {
            CapacityRejection::Cooling { retry_after_secs } => {
                let mut error = GatewayError::provider_credential_cooling();
                error.retry_after_secs = Some(retry_after_secs);
                error
            }
            CapacityRejection::InstanceFull | CapacityRejection::CredentialFull => {
                GatewayError::provider_capacity_exhausted()
            }
        })
    }
    pub(crate) fn finish_capacity(permit: &mut CapacityPermit, error: &GatewayError) {
        let cool_down = error
            .fault
            .as_deref()
            .and_then(fault_class_from_str)
            .is_some_and(FailureClass::cool_down);
        permit.finish(cool_down);
    }
    /// CADMIUM_V1 R5(V144):冷却过滤 + fail-open。
    ///
    /// 全在冷却时**原样返回**入参 —— 运维态不得变成对用户的硬拒绝;
    /// 冷却时长为 0(关闭位)时同样原样返回,零额外开销。
    pub(crate) fn live_attempts(
        &self,
        attempts: Vec<Attempt>,
        channel_id: i64,
        cooldown_secs: i64,
        rate: Option<&ResilienceParams>,
    ) -> Vec<Attempt> {
        // PRASEODYMIUM_V1 D5:账号窗过滤**先于**腿窗(资金语义 fail-closed,
        // V-RG6 例外 —— 账号窗不在 fail-open 之列:撞已耗尽的账号只会再收一张
        // 同款 429,让位是唯一正确动作)。窗口关闭 + 腿窗关闭位时零开销短路。
        let (live_accounts, _blocked_accounts): (Vec<Attempt>, Vec<Attempt>) =
            attempts.into_iter().partition(|a| {
                a.account_key.as_deref().is_none_or(|k| {
                    !self
                        .leg_health
                        .is_account_cooling(channel_id, Some(k.to_string()))
                })
            });
        if live_accounts.is_empty() {
            // 该渠道整账号域都在窗内 = 让位(非 fail-open:资金窗撞了也无益)
            return Vec::new();
        }
        let attempts = live_accounts;
        // PLATINUM_V2 D7 / AC-10:渠道级错误率窗 Open ⇒ 本渠道让位(与三态
        // 熔断正交;窗口滑出即自动恢复)。全候选窗开仍由上层 fail-open 处理。
        if let Some(p) = rate {
            if p.error_rate_window_secs > 0
                && self.leg_health.is_channel_error_rate_open(
                    channel_id,
                    p.error_rate_min_samples,
                    p.error_rate_threshold_permille,
                )
            {
                return Vec::new();
            }
        }
        if cooldown_secs <= 0 {
            return attempts;
        }
        let is_cooled = |a: &Attempt| {
            let ch_open = self
                .leg_health
                .is_cooling(LegHealth::key(channel_id, None, None));
            let ep_open = a.endpoint_id.is_some_and(|ep| {
                self.leg_health
                    .is_cooling(LegHealth::key(channel_id, Some(ep), None))
            });
            let cred_open = a.credential_id.is_some_and(|c| {
                self.leg_health
                    .is_cooling(LegHealth::key(channel_id, None, Some(c)))
            });
            ch_open || ep_open || cred_open
        };
        let (live, cooled): (Vec<Attempt>, Vec<Attempt>) =
            attempts.into_iter().partition(|a| !is_cooled(a));
        // fail-open(CADMIUM 在册立场):全冷却照常放行。
        if live.is_empty() {
            cooled
        } else {
            live
        }
    }
    /// 尝试成功 = 渠道/接入点熔断闭合 + 凭证/模型健康复位。
    /// DB 写入走节流(稳态行零写);模型/凭证各归各域。
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn record_leg_success(
        &self,
        channel_id: i64,
        physical_model_id: Option<i64>,
        endpoint_id: Option<i64>,
        credential_id: Option<i64>,
        rate: Option<&ResilienceParams>,
    ) {
        if let Some(pm) = physical_model_id {
            self.clear_model_busy(pm);
        }
        if let Some(p) = rate {
            self.leg_health
                .note_channel_outcome(channel_id, true, p.error_rate_window_secs);
        }
        self.leg_health
            .record_success(LegHealth::key(channel_id, None, None));
        if let Some(ep) = endpoint_id {
            self.leg_health
                .record_success(LegHealth::key(channel_id, Some(ep), None));
        }
        let now = hermes_core_primitives::time::now_epoch();
        if let Some(c) = credential_id {
            let pool = self.pool.clone();
            tokio::spawn(async move {
                if let Err(error) =
                    crate::db::provider_credential_health::record_success(&pool, c, now).await
                {
                    tracing::warn!(%error, credential_id = c, "credential health success write failed");
                }
            });
        }
        if let Some(pm) = physical_model_id {
            let pool = self.pool.clone();
            tokio::spawn(async move {
                if let Err(error) =
                    crate::db::virtual_model_route_health::record_success_for_physical_model(
                        &pool, pm, now,
                    )
                    .await
                {
                    tracing::warn!(%error, physical_model_id = pm, "route health success write failed");
                }
            });
        }
    }
    /// 失败责任分层(TELLURIUM_V1;业主令⑥):
    /// * `Credential`/`Billing`/`Quota` → 凭证健康(DB,按类落 disabled/cooling);
    /// * `ModelUnavailable` → 上游模型健康(DB,只冷该 physical model);
    /// * `Capacity`/`UpstreamServerError`/`Transport`/`Parse`/`EnvelopeUnrecognized`
    ///   → 接入点/渠道进程内熔断(不写凭证,不写模型)。
    ///
    /// 参数方言分歧/客户端请求错误零健康写入(责任在用户/请求)。
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn maybe_demote_with_params(
        &self,
        e: &GatewayError,
        rt: &RoutingRuntime,
        virtual_model_id: i64,
        channel_id: i64,
        physical_model_id: Option<i64>,
        endpoint_id: Option<i64>,
        credential_id: Option<i64>,
        secs: i64,
    ) {
        let Some(class) = e.fault.as_deref().and_then(fault_class_from_str) else {
            return;
        };
        // Billing 不在 cool_down 闭集,但必须落凭证/账号停用;其余按 cool_down。
        if class != FailureClass::Billing && !FailureClass::cool_down(class) {
            return;
        }
        // 容量饱和是模型级事实，不是渠道劣化：不喂渠道错误率窗，也不开渠道熔断，
        // 避免一个模型的容量失败连坐同渠道其他模型。
        if class != FailureClass::Capacity {
            self.leg_health.note_channel_outcome(
                channel_id,
                false,
                rt.params.error_rate_window_secs,
            );
        }
        let now = hermes_core_primitives::time::now_epoch();
        let mut params = rt.params;
        params.cooldown_floor_secs = secs;
        match class {
            FailureClass::Credential | FailureClass::Billing | FailureClass::Quota => {
                if let Some(credential_id) = credential_id {
                    if let Err(error) = crate::db::provider_credential_health::record_failure(
                        &self.pool,
                        credential_id,
                        class,
                        e.upstream_retry_after,
                        now,
                        &params,
                    )
                    .await
                    {
                        tracing::warn!(
                            %error,
                            credential_id,
                            "credential health failure write failed"
                        );
                    }
                }
            }
            FailureClass::ModelUnavailable => {
                if let Some(physical_model_id) = physical_model_id {
                    match crate::db::virtual_model_route_health::route_id_for(
                        &self.pool,
                        virtual_model_id,
                        physical_model_id,
                    )
                    .await
                    {
                        Ok(Some(route_id)) => {
                            if let Err(error) =
                                crate::db::virtual_model_route_health::record_failure(
                                    &self.pool,
                                    route_id,
                                    e.upstream_retry_after,
                                    now,
                                    &params,
                                )
                                .await
                            {
                                tracing::warn!(
                                    %error,
                                    route_id,
                                    "route health failure write failed"
                                );
                            }
                        }
                        Ok(None) => {}
                        Err(error) => {
                            tracing::warn!(%error, "route health lookup failed");
                        }
                    }
                }
            }
            _ => {
                // 上游宕机/传输/解析/信封:接入点或渠道层,与凭证/模型无关。
                // 业主令（2026-12-11 第二批）：容量类失败额外写短 TTL 繁忙标记，
                // 使后续请求直接避开该上游模型（不升级退役）。
                if class == FailureClass::Capacity {
                    if let Some(pm) = physical_model_id {
                        let ttl = self.gateway_settings.load().capacity_busy_ttl_secs;
                        if ttl > 0 {
                            self.mark_model_busy(pm, now.saturating_add(ttl.min(300)));
                        }
                    }
                } else {
                    let key = demote_key_for(class, channel_id, endpoint_id, credential_id);
                    self.leg_health.demote_with(
                        key,
                        &params,
                        secs,
                        e.upstream_retry_after.map(u64::from),
                    );
                }
            }
        }
    }
    /// PRASEODYMIUM_V1 D4(ADR-P5):同腿瞬态重试判据(三分共识的第三动作,
    /// 上游网关 `shouldRetryUpstreamError` 形态)。
    /// * 瞬态类 = Transport | Parse(连接抖动/响应截断 —— 同 Key 同端点立即
    ///   重试可省一次跨腿成本);
    /// * 预算内(`same_leg_max > 0` 且未耗尽)且时间预算允许 ⇒ true。
    pub(crate) fn should_retry_same_leg(
        e: &GatewayError,
        rt: &RoutingRuntime,
        same_leg_consumed: i64,
        elapsed_ms: i64,
    ) -> bool {
        let transient = matches!(e.fault.as_deref(), Some("transport") | Some("parse"));
        transient
            && rt.budget.same_leg_allowed(same_leg_consumed)
            && rt.budget.time_allowed(elapsed_ms)
    }
    /// PRASEODYMIUM_V1 D5:429 细分归因的账号窗动作(ADR-P4 状态机双窗):
    /// * 资金/配额耗尽类(RA 缺失 + 余额语义词)→ `block_account`(人工解除);
    /// * 瞬时限流类(429 其余形态)→ `cool_account`(TTL = max(地板, RA))。
    ///
    /// 仅 v2 开 + 凭据带 account_key 才有账号域(NULL = 现状,逐字节等值)。
    /// HYDRARGYUM_V1 D5(第七十次业主令① / 审计 V-006):资金窗**落库**
    /// (`upstream_account_blocks`,DB 为准)⇒ 跨重启不失忆、管理端可见可解除。
    /// TTL 窗仍住进程内(瞬态、到期自愈;管理端如实标注「本实例视图」)。
    #[allow(clippy::too_many_arguments)] // B-T4:厂商短语声明随参透传(同 success_usage_record 惯例)
    pub(crate) async fn maybe_demote_account(
        &self,
        e: &GatewayError,
        _rt: &RoutingRuntime,
        channel_id: i64,
        account_key: Option<&str>,
        credential_id: Option<i64>,
        floor_secs: i64,
        signals: Option<&hermes_core_drivers::ErrorSignalSpec>,
    ) -> Option<&'static str> {
        let key = account_key?;
        let billing = matches!(e.fault.as_deref(), Some("billing"));
        let quota = matches!(e.fault.as_deref(), Some("quota"));
        if !billing && !quota {
            return None;
        }
        // 402/余额耗尽 = 账号态,重试清不掉 ⇒ 账号禁用窗(人工解除)。
        let exhausted = if billing {
            true
        } else {
            let failure = e.upstream_failure.as_deref()?;
            let msg = failure.message.to_ascii_lowercase();
            // UNQUADSEPTIUM_V1 B-T4:谓词 = 共享英文兜底 ∪ 厂商自述短语。
            e.upstream_retry_after.is_none()
                && (ACCOUNT_EXHAUSTION_PHRASES.iter().any(|w| msg.contains(w))
                    || signals.is_some_and(|spec| spec.message_exhausted(&msg)))
        };
        if exhausted {
            self.leg_health
                .block_account(channel_id, Some(key.to_string()));
            // DB 为准:内存窗先臂(本进程立即生效);落库失败只记日志、不回滚内存
            // —— 宁可「本实例严于库」,也不放过一次已知耗尽账号的重撞。
            if let Err(err) = crate::db::account_blocks::upsert(
                &self.pool,
                channel_id,
                key,
                credential_id,
                "account_blocked",
                None,
            )
            .await
            {
                tracing::error!(
                    error = %err,
                    channel_id,
                    "account block persist failed (in-memory window still armed)"
                );
            }
            Some("account_blocked")
        } else {
            let ttl = e
                .upstream_retry_after
                .map(u64::from)
                .unwrap_or(0)
                .max(floor_secs.max(0) as u64);
            self.leg_health
                .cool_account(channel_id, Some(key.to_string()), ttl as i64);
            Some("account_cooling")
        }
    }
    /// UNQUADPENTIUM_V1 令⑥(A2):成功行构造单源 —— 主路径与同腿重试路径共用。
    /// 旧两份 ~140 行逐字重复,计费字段改动须双写,漂移即资金 bug;现装配
    /// (价格书/倍率/快照派生)只此一份,调用方仅供当次事实(resp/attempt/轨迹)。
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn success_usage_record(
        &self,
        request_id: &str,
        user_id: &str,
        api_key_id: Option<i64>,
        vm: &virtual_models::VirtualModelRow,
        pm: &physical_models::PhysicalModelRow,
        channel: &channels::ChannelRow,
        attempt: &Attempt,
        resp: &UnifiedResponse,
        quote: &hermes_router_commerce::billing::CallQuote,
        producer: Option<&ProducerLeg>,
        snap: &SettlementSnapshot,
        facts: &crate::router::record::RequestFacts,
        usage_estimated: i64,
        latency_ms: i64,
        admitted: std::time::Instant,
        user_agent: &str,
        client_ip: &str,
        live_trail: Vec<crate::router::inflight::MatchAttempt>,
    ) -> UsageRecord {
        let book = vm.price_book();
        let rates = vm.billing_rates();
        // WO-149 T4(业主令③):非流式下行 = 客户端实收信封(原生直传体优先,
        // 否则规范化信封)的序列化字节。上行 = 请求体。
        let downstream_source = resp.raw_envelope.as_ref().or(resp.envelope.as_ref());
        let downstream_bytes = match downstream_source {
            Some(v) => serde_json::to_vec(v).unwrap_or_default().len() as i64,
            None => 0,
        };
        UsageRecord {
            request_id: request_id.to_string(),
            user_id: user_id.to_string(),
            // WO-155 T3:自有凭证直呼 = 归属 own(不再靠生产腿改判);生产腿此时不生成。
            credential_ownership: if producer.is_some_and(|p| p.user_id == user_id) {
                hermes_router_usage_sqlite::CredentialOwnership::Own
            } else {
                hermes_router_usage_sqlite::CredentialOwnership::Other
            },
            api_key_id,
            virtual_model_id: Some(vm.id),
            physical_model_id: Some(pm.id),
            channel_id: Some(channel.id),
            credential_id: attempt.credential_id,
            prompt_tokens: resp.prompt_tokens as i64,
            completion_tokens: resp.completion_tokens as i64,
            total_tokens: resp.total_tokens() as i64,
            cached_tokens: resp.cached_tokens as i64,
            cache_write_tokens: resp.cache_write_tokens as i64,
            cache_write_1h_tokens: resp.cache_write_1h_tokens as i64,
            reasoning_tokens: resp.reasoning_tokens as i64,
            // FLEROVIUM D2(令⑥):原价 / 应扣 / 倍率三事实分列
            list_micros: quote.list_micros,
            sale_quote_micros: quote.sale_micros,
            sale_multiplier_ppm: book.sale_multiplier_ppm,
            purchase_multiplier_ppm: book.purchase_multiplier_ppm,
            // T3:own 调用零账务腿(生产腿只在「他人凭证交易」形态生成)。
            production: if producer.is_some_and(|p| p.user_id == user_id) {
                None
            } else {
                producer.map(|p| crate::router::record::ProductionRecord {
                    user_id: p.user_id.clone(),
                    list_micros: p.list_micros,
                    multiplier_ppm: p.multiplier_ppm,
                    quote_micros: p.quote_micros,
                })
            },
            payer_kind: snap.payer_kind,
            payee_kind: snap.payee_kind,
            settlement_status: snap.settlement_status,
            price_version_id: vm.price_version_id,
            billing_mode: rates.pricing_mode.as_str(),
            rate_input_micros: rates.input_per_mtok,
            rate_output_micros: rates.output_per_mtok,
            rate_cache_read_micros: rates.cache_per_mtok,
            rate_cache_write_micros: rates.cache_write_per_mtok,
            conversion_json: None,
            latency_ms: Some(latency_ms),
            // HORIZON_V1 D11 / V-6:非流式无首 Token 语义 → 恒 NULL(禁 0)
            ttft_ms: None,
            duration_ms: Some(admitted.elapsed().as_millis() as i64),
            status: UsageStatus::Success,
            http_status: Some(200), // BARIUM_V1 D2(TG09):网关响应码 200(落定码语义,TERMS §25)
            error_message: None,
            // CADMIUM_V1 R4:成功行无失败归因可言(四列 NULL);R8 身份列例外
            error_code: None,
            error_source: None,
            upstream_status: resp.upstream_status.map(i64::from),
            // GERMANIUM_V1 D1(V156):「用什么发的 / 上游哪一次」。
            user_agent: user_agent.to_string(),
            upstream_request_id: resp.upstream_request_id.clone(),
            // SELENIUM_V1 D5(V177):三伴随(facts 单点)
            request_path: facts.path.to_string(),
            stream: Some(i64::from(facts.stream)),
            reasoning_effort: facts.reasoning_effort.clone(),
            usage_estimated,
            bill_estimated: self.gateway_settings.load().billing_bill_estimated_usage == 1,
            client_ip: client_ip.to_string(),
            // HYDRARGYUM_V1 D7b(令③):成功行无上游错误原文(不伪造)
            upstream_detail: None,
            // MOSCOVIUM_V1 D2(令①):撮合轨迹随行(收站取回)。
            video_task: None,
            matches: live_trail,
            // WO-149 T4(业主令③):真实流量两列(上行 = 请求体事实,随 facts 单源)
            upstream_bytes: facts.request_bytes,
            downstream_bytes,
            created_at: hermes_core_primitives::time::now_epoch(),
        }
    }
    /// WO-156 D9:实例 UA 策略 → 凭据初值(built_in = 空,交由 prepare 链;
    /// gateway_default = RC 网关 UA;custom = 渠道值;passthrough = 空,由预填注入)。
    fn channel_user_agent(channel: &channels::ChannelRow) -> String {
        match channel.ua_strategy() {
            "gateway_default" => hermes_core_drivers::proxy::gateway_user_agent().to_string(),
            "custom" => channel.user_agent.clone(),
            _ => String::new(),
        }
    }

    pub(crate) fn prefill_passthrough_ua(
        manifest: Option<&hermes_core_drivers::DriverManifest>,
        channel: &channels::ChannelRow,
        cred: &mut ChannelCredential,
        client_ua: &str,
    ) {
        if channel.ua_strategy() != "passthrough" {
            return;
        }
        if let Some(m) = manifest {
            if matches!(
                m.user_agent_policy,
                hermes_core_drivers::UserAgentPolicy::Passthrough
            ) && !client_ua.trim().is_empty()
            {
                cred.user_agent = client_ua.trim().to_string();
            }
        }
    }
    /// 凭据尝试序列(RECTIFY_V1 D3):接入点(priority ASC, id ASC)× Key
    /// (进程内每请求轮询)。笛卡尔序:每个接入点取用「下一个」轮询 Key,
    /// 同一请求内多个接入点错开取 Key,避免同一 Key 绑定同一故障接入点。
    ///
    /// CRAFT_V1 D2 协议作用域:仅服务本次出站协议(NOVA_V1 D4:`egress` 形参,
    /// 调用期按「入口方言 ∈ 供应商有效集」解析)的接入点参与转移;
    /// `protocols` 为 NULL 的行不限协议(存量/custom)。
    ///
    /// CRAFT_V1 D1 内置 UA 兜底:凭据组装期应用 —— 渠道 `user_agent` 列 >
    /// `manifest.built_in.user_agent` > 全局默认(bootstrap)。
    ///
    /// 零接入点行 ⇒ 驱动自描述 `fallback_base_url` 单次尝试(带真实凭据时归因到该
    /// 凭据;零凭据时匿名),无声明 ⇒ fail-closed(409 `credential_not_set` /
    /// 503 `endpoint_leg_unavailable`,VELUM_V1 D1);
    /// 主密钥缺失/密文损坏 → 502(错误信息不含密文,C-6)。
    /// MEITNERIUM_V1 D3(M12/TG03):Passthrough 档「用户透传」装配方预填 ——
    /// 入站客户端 UA 非空时置入 `cred.user_agent`(出站 sanitize 统一由
    /// `apply_user_agent` 守卫执行:≤256/控制字符丢弃);空入站 ⇒ 不动,
    /// prepare_credential 走 Driver 链兜底(内置 > 全局默认)。
    pub(crate) async fn resolve_channel_attempts(
        &self,
        channel: &channels::ChannelRow,
        egress: Protocol,
        client_ua: &str,
        targets: &route_targets::InvocationTargets,
        caller: Option<&str>,
    ) -> Result<Vec<Attempt>, GatewayError> {
        // RADON_V1 D4（令②④）：实例唯一 Base URL + N 凭证 —— 固定 endpoint，
        // 迭代 provider_credentials（活跃）→ channel_credentials；禁 endpoint ×
        // credential 笛卡尔（跨主机组合）。
        let effective_protocol = egress.as_str();
        let all_endpoints = targets
            .endpoints
            .get(&channel.id)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let active_endpoints: Vec<_> = all_endpoints
            .iter()
            .filter(|ep| ep.is_active() && ep.serves_protocol(effective_protocol))
            .cloned()
            .collect();
        // ACTINIUM_V1 D3(第八十八次业主令⑤「全驱动支持多 BaseURL … 且支持排序」):
        // **改判** RADON_V1 D4 的「实例恰一条活跃执行腿」。旧形态在此 `.take(1)`
        // 把池截断成一条 ⇒ 排序在运行期零语义(假排序),且与
        // `channel_endpoints.rs` 的「按 priority ASC 逐级故障转移」自述矛盾。
        // 现:整池交尝试规划器(`plan_attempts` 的 credential-major × endpoint
        // priority 序,已被 `upstream_attempt_cap` 截断)⇒ 恢复声明序 = 优先级序。
        // 仍**禁 endpoint × credential 笛卡尔**:规划器按「凭据主序、接入点错位」出序列,
        // 每个 Attempt 恰一条腿 + 一把凭据(跨主机组合不可构造)。
        let endpoints: Vec<_> = active_endpoints;
        let all_keys = targets
            .credentials
            .get(&channel.id)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let now = hermes_core_primitives::time::now_epoch();
        // UNQUADPENTIUM_V1 令③:private 凭证仅权利人可被撮合 —— 撮合候选期过滤,
        // 非权利人的请求永不命中该凭据(public/缺省 = 不限)。
        let eligible: Vec<_> = all_keys
            .iter()
            .filter(|key| key.is_active() && !key.is_expired(now))
            .filter(|key| {
                targets
                    .credential_visibility
                    .get(&key.id)
                    .map(|v| {
                        v.as_str() != "private"
                            || caller.is_some_and(|c| {
                                Some(c) == targets.submitters.get(&key.id).map(String::as_str)
                            })
                    })
                    .unwrap_or(true)
            })
            .cloned()
            .collect();
        // 持久健康:disabled 永不选中;cooling 到期前让位,仅「全部可用腿都在冷却」
        // 时 fail-open(CADMIUM 在册立场)。disabled 不吃 fail-open。
        let available: Vec<_> = eligible
            .iter()
            .filter(|key| !targets.disabled_credentials.contains(&key.id))
            .cloned()
            .collect();
        let live: Vec<_> = available
            .iter()
            .filter(|key| !targets.cooling_credentials.contains(&key.id))
            .cloned()
            .collect();
        let cooling: Vec<_> = available
            .iter()
            .filter(|key| targets.cooling_credentials.contains(&key.id))
            .cloned()
            .collect();
        let keys: Vec<_> = if live.is_empty() { cooling } else { live };
        let submitters = &targets.submitters;
        let account_keys = &targets.account_keys;
        // OSMIUM_V1 D11(业主要求⑧「模型不可用」根因；不变量 V22 的可用性侧）：
        // **池本来为空**与**池非空而全部被过滤掉**是两件事。旧形态把两者混为一谈，
        // 继续用空 `base_url` / 空 `api_key` 发出这一次尝试 ⇒ 内置厂商的
        // `fallback_base_url` 与协议腿默认 host 会把它打到**别的厂商主机**上，
        // 用户读到的就是「管理台旗标全绿却调不通」。同一缺陷在目录腿早已被判为
        // 历史缺陷并 fail-closed（见 `list_channel_models` 的
        // `upstream_catalog_unavailable`），推理/图像两腿漏了 —— 不对称即 bug。
        // 调用点(`invoke_virtual_model`)对 Err 的处置是「记因由、续下一候选」⇒
        // 此处 fail-closed 不会屏蔽同模型的其他可用路由腿。
        if endpoints.is_empty() && !all_endpoints.is_empty() {
            return Err(GatewayError::new(
                axum::http::StatusCode::SERVICE_UNAVAILABLE,
                openai::ApiError::new(
                    "This channel has endpoint rows, but none is active for the outbound protocol; enable an endpoint or widen its protocol scope.",
                    openai::ERROR_TYPE_SERVER,
                )
                .with_code("endpoint_leg_unavailable"),
            ));
        }
        // 池非空但全部 disabled ⇒ 上游凭据不可得,绝不退化成匿名出站。
        // (池本来为空 = 免凭据渠道,仍允许匿名;两种形态由 `all_keys` 区分。)
        if available.is_empty() && !eligible.is_empty() {
            return Err(GatewayError::new(
                axum::http::StatusCode::SERVICE_UNAVAILABLE,
                openai::ApiError::new(
                    "This channel's upstream credentials are all disabled; an administrator must re-enable one.",
                    openai::ERROR_TYPE_SERVER,
                )
                .with_code("credential_unavailable"),
            ));
        }
        if keys.is_empty() && !all_keys.is_empty() {
            // 行存在却全不活跃/全过期(OBSIDIAN_V2 D5 的 `list_active` 按 expires_at 筛)
            // ⇒ 上游凭据不可得，而非「该渠道免凭据」
            return Err(GatewayError::new(
                axum::http::StatusCode::SERVICE_UNAVAILABLE,
                openai::ApiError::new(
                    "This channel's upstream credentials are all inactive or expired; refresh or re-add a credential.",
                    openai::ERROR_TYPE_SERVER,
                )
                .with_code("credential_unavailable"),
            ));
        }
        // RADON_V1 D3:厂商表单答案回到**实例**轴(平台创建实例时按驱动
        // form_schema 校验落库);调用期按执行腿取实例 config,零用户所有权。
        // 旧代直建渠道(无实例行)按无限制运行；负 channel_id 与实例 id 域隔离。
        let (instance_id, config) = match targets.instances.get(&channel.id) {
            Some(instance) => (
                instance.id,
                serde_json::from_str::<Value>(&instance.config).map_err(|_| {
                    GatewayError::bad_gateway("provider instance config is invalid")
                })?,
            ),
            None => (-channel.id, Value::Object(serde_json::Map::new())),
        };
        let capacity = crate::router::capacity::capacity_limits(&config)?;
        let mut vendor_config = crate::router::capacity::without_capacity(config);
        // 驱动实例一次解析:出站规格装配(FORGE_V1 D2)+ 协议腿前缀(ORION_V1 D2)
        let driver = self.channel_driver(channel).await.ok();
        // FORGE_V1 D2:出站规格声明引用 —— 凭据组装期 prepare_credential
        // 机械执行 UA 策略 / 匿名凭据 / 内嵌凭据 / 厂商恒发头(零厂商名感知)
        let manifest = driver.as_ref().map(|d| d.manifest());
        // COPERNICIUM_V1 S03(G2-T1,令⑧):门面区域固化 —— 基座区域 Select 退役
        // 后,realm/region 由门面 manifest 声明缺省注入(解析序 = 显式 config >
        // 声明缺省,`default_account_kind` 同律);合并单源 = `apply_default_config`,
        // 铸造路径(upstream_oauth)同件。oauth_meta 嵌套键不冲突(headers.rs 链序
        // oauth_meta.realm > vendor_config.realm 原样保持)。
        if let Some(m) = manifest {
            m.apply_default_config(&mut vendor_config);
        }
        // ORION_V1 D2:协议腿前缀(声明式)—— 接入点 base_url 拼接腿路径,
        // Base URL 与接口协议解耦(deepseek /anthropic 先例;声明缺省 = 无前缀)
        let leg_suffix = driver
            .as_ref()
            .and_then(|d| d.protocol_base_suffix(egress))
            .unwrap_or("");
        // VELUM_V1 D1(VE-01):零接入点行 ⇒ **不得**交出空 `base_url` —— 协议层会以
        // 出厂主机兜底(`unwrap_or(DEFAULT_BASE_URL)`),渠道 A 的凭据就被发往无关第三方
        // (凭据外泄)。唯一豁免 = 驱动自描述 `fallback_base_url`(VENDOR_V1 D9,
        // 该声明的存在理由就是「自描述默认接入点」);无声明 ⇒ fail-closed 503,
        // 与目录腿 `upstream_catalog_unavailable` 同口径。OSMIUM_V1 D11 已封
        // 「行存在而被筛空」的半区(:739 守卫),本闸补上「一行都没有」的另一半。
        if endpoints.is_empty() {
            let fallback = self.channel_driver(channel).await.ok().and_then(|d| {
                d.fallback_base_url(&ChannelCredential {
                    proxy_url: None,
                    base_url: String::new(),
                    api_key: String::new(),
                    user_agent: Self::channel_user_agent(channel),
                    vendor_config: vendor_config.clone(),
                    // CERASUS_V1 D2:invoker 不设签名;FORGE_V1 D2 后签名由
                    // prepare_credential 按内嵌凭据声明装配
                    signing: None,
                    envelope: None,
                    // FOUNDRY_V1 D3:响应信封声明位(invoker 不置;prepare_credential 装配)
                    response_envelope: None,
                })
            });
            if fallback.is_none() {
                // 保持既有契约(RECTIFY_V1 D3):零凭据且无自描述默认 = 409
                // `credential_not_set`;有凭据却无处可发 = 503 `endpoint_leg_unavailable`
                // (配置缺陷归渠道,不外泄凭据)。
                if keys.is_empty() {
                    return Err(GatewayError::new(
                        axum::http::StatusCode::CONFLICT,
                        openai::ApiError::new(
                            "No credential is configured for this channel.",
                            openai::ERROR_TYPE_INVALID_REQUEST,
                        )
                        .with_code("credential_not_set"),
                    ));
                }
                return Err(GatewayError::new(
                    axum::http::StatusCode::SERVICE_UNAVAILABLE,
                    openai::ApiError::new(
                        "This channel has no active endpoint; add an endpoint row or use a vendor that declares a built-in default endpoint.",
                        openai::ERROR_TYPE_SERVER,
                    )
                    .with_code("endpoint_leg_unavailable"),
                ));
            }
            // 渠道带真实凭据 ⇒ 凭据尝试(落账归因到该凭据);零凭据 ⇒ 匿名单次尝试。
            // fallback 恒为**该驱动自己的**默认接入点 ⇒ 在此发凭据不构成外泄。
            let master_secret = self.channel_secret.read().clone();
            let credential_keys = manifest
                .map(|m| m.credential_field_keys())
                .unwrap_or_default();
            let start = self.key_rotation.start_index(channel.id, keys.len());
            let mut attempts = Vec::with_capacity(keys.len().max(1));
            for offset in 0..keys.len().max(1) {
                let key = (!keys.is_empty()).then(|| &keys[(start + offset) % keys.len()]);
                let api_key = match key {
                    Some(key) => {
                        if master_secret.is_empty() {
                            return Err(GatewayError::bad_gateway(
                                "channel credential decryption failed",
                            ));
                        }
                        hermes_router_platform::crypto::credential_secret::decrypt(
                            &master_secret,
                            key.id,
                            &key.key_cipher,
                        )
                        .map_err(|_| {
                            GatewayError::bad_gateway("channel credential decryption failed")
                        })?
                    }
                    None => String::new(),
                };
                let mut credential = ChannelCredential {
                    proxy_url: None,
                    base_url: String::new(),
                    api_key,
                    user_agent: Self::channel_user_agent(channel),
                    vendor_config: key.map_or_else(
                        || vendor_config.clone(),
                        |key| with_oauth_meta(&vendor_config, &key.oauth_meta, &credential_keys),
                    ),
                    signing: None,
                    envelope: None,
                    response_envelope: None,
                };
                Self::prefill_passthrough_ua(manifest, channel, &mut credential, client_ua);
                if let Some(manifest) = manifest {
                    manifest.prepare_credential(&mut credential);
                }
                attempts.push(Attempt {
                    instance_id,
                    capacity,
                    endpoint_id: None,
                    credential_id: key.map(|key| key.id),
                    credential,
                    account_key: key.and_then(|key| account_keys.get(&key.id).cloned()),
                    owner_user_id: key.and_then(|key| submitters.get(&key.id).cloned()),
                });
            }
            return Ok(attempts);
        }
        // 解密全部活跃 Key(主密钥缺失/损坏 → 502;C-6:错误不含密文)
        // PINNACLE_V1 D0:循环外取一次主密钥快照(同请求内解密口径一致)
        let master_secret = self.channel_secret.read().clone();
        let mut plain_keys = Vec::with_capacity(keys.len());
        for k in &keys {
            if master_secret.is_empty() {
                return Err(GatewayError::bad_gateway(
                    "channel credential decryption failed",
                ));
            }
            plain_keys.push(
                hermes_router_platform::crypto::credential_secret::decrypt(
                    &master_secret,
                    k.id,
                    &k.key_cipher,
                )
                .map_err(|_| GatewayError::bad_gateway("channel credential decryption failed"))?,
            );
        }
        // YTTRIUM_V1 D1.1(V233;历史审计 P1 修复)+ NEODYMIUM_V1
        // ADR-ND-1:尝试序列 = **凭据主序**(Key 从轮询起点回卷穷尽)× 接入点
        // priority 序,截断到 `upstream_attempt_cap` —— 决策原语迁址 D-15
        // (`routing::plan_attempts`),Key 游标住核心 `KeyRotation`(等概率
        // 分摊:分发性质由轮询起点保留;失败转移覆盖恢复 = 同请求内先穷尽凭据,
        // 再经路由层换候选)。本处只做凭据组装(解密/prepare_credential/
        // 协议腿前缀/OAuth meta 合并),零密文入核心。
        //
        // PRASEODYMIUM_V1 D2(ADR-P1 同构):序列形态由渠道行 `attempt_policy_id`
        // 挂策略注册表决定(NULL / 未知 kind / v2 关 = credential_major,现状
        // 等值;v2 关走旧 `plan_attempts` 直通 —— ADR-P8 回滚位)。
        let cap = self.gateway_settings.load().upstream_attempt_cap as usize;
        let ep_slots: Vec<EndpointSlot> = endpoints
            .iter()
            .map(|ep| EndpointSlot { id: ep.id })
            .collect();
        // UNQUADPENTIUM_V1 令⑪:ADR-P8 总开关退役,注册表判定无条件生效。
        let attempt_kind = match channel.attempt_policy_id {
            Some(pid) => AttemptPolicyKind::parse(
                &crate::db::routing_policies::resolve_route_kind(
                    &self.pool,
                    Some(pid),
                    "credential_major",
                )
                .await,
            ),
            None => AttemptPolicyKind::CredentialMajor,
        };
        let slots = if attempt_kind == AttemptPolicyKind::CredentialMajor {
            plan_attempts(
                channel.id,
                plain_keys.len(),
                &ep_slots,
                &self.key_rotation,
                cap,
            )
        } else {
            attempt_policy(attempt_kind).plan(
                channel.id,
                plain_keys.len(),
                &ep_slots,
                &self.key_rotation,
                cap,
            )
        };
        let mut attempts: Vec<Attempt> = Vec::with_capacity(slots.len());
        // PROTACTINIUM_V1 D1(令①):声明的凭证字段键集(调用期根级提升单源)
        let credential_keys: Vec<&'static str> = manifest
            .map(|m| m.credential_field_keys())
            .unwrap_or_default();
        for slot in slots {
            let (api_key, oauth_meta, credential_id) = match slot.credential_pos {
                Some(ki) => (
                    plain_keys[ki].clone(),
                    with_oauth_meta(&vendor_config, &keys[ki].oauth_meta, &credential_keys),
                    Some(keys[ki].id),
                ),
                // 零凭据渠道(匿名通道):不指名凭据,渠道配置原样
                None => (String::new(), vendor_config.clone(), None),
            };
            // PROTACTINIUM_V1 D1(令①):接入点行若仍是 URL 模板(`{field}` 占位,
            // 种入期配置缺值 ⇒ 占位保留),调用期按**合成后 vendor_config** 解析 ——
            // 凭证字段已提升到根(凭证值优先),遗留 config 同名值为兜底。
            let raw_base = format!(
                "{}{}",
                endpoints
                    .iter()
                    .find(|ep| ep.id == slot.endpoint_id)
                    .expect("attempt slot references an endpoint from the same filtered pool")
                    .base_url,
                leg_suffix
            );
            let mut cred = ChannelCredential {
                proxy_url: None,
                // ORION_V1 D2:协议腿前缀拼接单点(声明式;空后缀 = 零改写)
                base_url: if raw_base.contains('{') {
                    hermes_core_drivers::resolve_url_template(&raw_base, &oauth_meta)
                } else {
                    raw_base
                },
                api_key,
                user_agent: Self::channel_user_agent(channel),
                // OAuth 元数据随 Key 行走(FOUNDRY_V1:token 落同一 key_cipher 列)
                vendor_config: oauth_meta,
                signing: None,
                envelope: None,
                // FOUNDRY_V1 D3:响应信封声明位(invoker 不置;prepare_credential 装配)
                response_envelope: None,
            };
            Self::prefill_passthrough_ua(manifest, channel, &mut cred, client_ua);
            if let Some(m) = manifest {
                m.prepare_credential(&mut cred);
            }
            attempts.push(Attempt {
                instance_id,
                capacity,
                endpoint_id: Some(slot.endpoint_id),
                credential_id,
                credential: cred,
                // PRASEODYMIUM_V1 D5:账号边界随 Key 行(ADR-P4;NULL = 独立)
                account_key: match slot.credential_pos {
                    Some(ki) => account_keys.get(&keys[ki].id).cloned(),
                    None => None,
                },
                // MENDELEVIUM_V1 D2:生产腿归属 = 该腿所用凭证的提交者
                owner_user_id: slot
                    .credential_pos
                    .and_then(|ki| submitters.get(&keys[ki].id).cloned()),
            });
        }
        Ok(attempts)
    }
    /// 渠道 → 驱动实例(RADON_V1 D4:按实例 `driver_name` 解析;无实例行的
    /// 历史腿回落 `custom` —— 迁移兜底,新实例创建强制驱动 ∈ 注册表)。
    pub(crate) async fn channel_driver(
        &self,
        channel: &channels::ChannelRow,
    ) -> Result<Arc<dyn Driver>, GatewayError> {
        let name = channel.resolved_driver_name();
        let tls_verify = channel.tls_verify();
        self.drivers
            .get_for(name, tls_verify)
            .or_else(|| self.drivers.get_for("custom", tls_verify))
            .ok_or_else(|| {
                GatewayError::new(
                    axum::http::StatusCode::UNPROCESSABLE_ENTITY,
                    openai::ApiError::new(
                        format!("provider instance driver '{name}' is not registered"),
                        openai::ERROR_TYPE_INVALID_REQUEST,
                    )
                    .with_code("instance_driver_unknown"),
                )
            })
    }
    /// BP §6.2 步骤 1:订阅 → 套餐 → 虚拟模型权限。
    ///
    /// CADMIUM_V1 R1(V138/V140):**三态分码,不再压成一枚 404**。
    /// 旧形态把启停条件内联进 JOIN(单条 SQL 只返回「全条件成立」的行),
    /// 把「名字不存在」「管理员已停这个平台模型」「无权限」三种事实合成同一个
    /// `model_not_found` —— 那句话对第二种情形**在事实上为假**(模型确实存在),
    /// 客户端拿到「不存在」却看到目录里有这个名字,于是无限重试
    /// (生产取证:`glm-5.3-flash-free` 被停后 3 天 3 866 条失败,
    /// 占当时窗口失败的 74.6%)。
    ///
    /// 现口径(TOPAZ_V1 D2 / V303:目录开放后零订阅门槛,一名一码,防枚举面不扩大):
    /// * 名字不存在 → `404 model_not_found`;
    /// * 存在但平台模型已停用 → `503 model_withdrawn`(客户端无法修,是服务端状态);
    /// * 存在且活跃 → 交给候选循环,由它给出**更精确的两码**:
    ///   无任何活跃路由行 = `no_physical_models_routed`,路由行在但承载模型/渠道
    ///   全停用 = `model_inactive`(既有语义,ORION D14)。目录侧由
    ///   [`crate::db::route_targets::routable_virtual_model_ids`] 用同一条「能否服务」
    ///   谓词剔除这两类死广告(V140),故此处无需重复判定 —— 一个事实一个判定位。
    ///
    /// V16「订阅即目录」在本期整体退役:旧形态先查订阅、不在计划内即 404 —— 业主令②
    /// 要求全用户可调用全平台模型,该前置被推翻;订阅角色下沉到 D1 的双层计费。
    pub(crate) async fn authorize(
        &self,
        virtual_model_name: &str,
        user_id: &str,
    ) -> Result<virtual_models::VirtualModelRow, AuthorizeFailure> {
        let vm: Option<virtual_models::VirtualModelRow> =
            sqlx::query_as("SELECT * FROM virtual_models WHERE name = ?")
                .bind(virtual_model_name)
                .fetch_optional(&self.pool)
                .await
                .map_err(|e| AuthorizeFailure::from(GatewayError::from(e)))?;
        self.authorize_model(virtual_model_name, user_id, vm).await
    }
    pub(crate) async fn authorize_model(
        &self,
        virtual_model_name: &str,
        user_id: &str,
        vm: Option<virtual_models::VirtualModelRow>,
    ) -> Result<virtual_models::VirtualModelRow, AuthorizeFailure> {
        match vm {
            Some(vm) if vm.is_active == 0 => {
                let vm_id = vm.id;
                Err(AuthorizeFailure {
                    err: self.err_model_withdrawn(virtual_model_name).await,
                    vm_id: Some(vm_id),
                })
            }
            // COBALT_V1 D14(V355):测试档仅测试人员可调(403 `model_test_only`)。
            // 与目录隐藏同尺 —— 隐藏即不可调;查数失败 fail-closed(非测试人员)。
            Some(vm)
                if vm.model_tier == "test"
                    && !crate::db::user_is_tester(&self.pool, user_id).await =>
            {
                let vm_id = vm.id;
                Err(AuthorizeFailure {
                    err: GatewayError::forbidden("this model is available to testers only")
                        .with_code("model_test_only"),
                    vm_id: Some(vm_id),
                })
            }
            // IRIDIUM_V1 令⑨/⑬：模型访问规则（"限制调用模型"）已物理删除 ——
            // 可服务集 = 目录可见集 = `is_active ∧ 有活跃腿`，无二级门禁。
            Some(vm) => Ok(vm),
            None => Err(self.err_model_not_found(virtual_model_name).await.into()),
        }
    }

    // LUTETIUM_V2 D1:旧 `resolve_allowance`(TOPAZ_V1 D1 订阅含额度视图)
    // 随免费额度退役 —— 档位判定与倍率装配在 D2 的权益阶
    // (`resolve_billing`)一处完成,本组件不再持有第二份额度口径。

    // ─── ORION_V1 D14:推理响应文案(settings `error_*` 键组)──────────────
    // code/type 面与标准变体逐字段一致,仅 message 可由管理员覆盖;
    // 缺行/空白回落内置标准英文(读取侧 fail-open,渲染不阻断错误响应)。
    /// 404 model_not_found(不存在 ∧ 不属于订阅计划 ∧ 无权,统一防枚举语义)。
    pub(crate) async fn err_model_not_found(&self, model: &str) -> GatewayError {
        let message = settings::rendered_error_message(
            &self.pool,
            settings::KEY_ERROR_MODEL_NOT_FOUND,
            &[("model", model.to_string())],
        )
        .await;
        GatewayError::new(
            axum::http::StatusCode::NOT_FOUND,
            openai::ApiError::new(message, openai::ERROR_TYPE_INVALID_REQUEST)
                .with_param("model")
                .with_code(hermes_router_platform::error::ERROR_CODE_MODEL_NOT_FOUND),
        )
    }
    /// 503 no_physical_models_routed(路由序为空)。
    pub(crate) async fn err_model_no_route(&self) -> GatewayError {
        let message =
            settings::rendered_error_message(&self.pool, settings::KEY_ERROR_MODEL_NO_ROUTE, &[])
                .await;
        GatewayError::new(
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            openai::ApiError::new(message, openai::ERROR_TYPE_SERVER)
                .with_code("no_physical_models_routed"),
        )
    }
    /// 503 model_inactive(候选全停用 —— ORION_V1 D14 新增稳定 code)。
    pub(crate) async fn err_model_inactive(&self) -> GatewayError {
        let message =
            settings::rendered_error_message(&self.pool, settings::KEY_ERROR_MODEL_INACTIVE, &[])
                .await;
        GatewayError::new(
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            openai::ApiError::new(message, openai::ERROR_TYPE_SERVER).with_code("model_inactive"),
        )
    }
    /// 503 model_withdrawn(**CADMIUM_V1 R1**)—— 平台模型存在且在调用者计划内,
    /// 但管理员已把它停用。与 `model_not_found`(目录里就没有)和
    /// `no_physical_models_routed`(活跃却零腿)三码分立:客户端能据此区分
    /// 「换模型」/「等恢复」/「找管理员」三种动作。
    /// 状态码取 5xx:这是**服务端状态**,客户端无从修(4xx 会诱发无效重试)。
    pub(crate) async fn err_model_withdrawn(&self, model: &str) -> GatewayError {
        let message = settings::rendered_error_message(
            &self.pool,
            settings::KEY_ERROR_MODEL_WITHDRAWN,
            &[("model", model.to_string())],
        )
        .await;
        GatewayError::new(
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            openai::ApiError::new(message, openai::ERROR_TYPE_SERVER)
                .with_param("model")
                .with_code("model_withdrawn"),
        )
    }
    /// 400 protocol_not_supported_by_model(原生协议门禁,转换停用)。
    /// 503 protocol_not_supported_by_model(**CADMIUM_V1 R3**,原 400)。
    ///
    /// 状态码语义更正的依据 = **这句话的主语是平台配置**:`protocol_conversion_enabled`
    /// 停用(缺省)+ 该模型的活跃腿不服务入口方言 ⇒ 服务端无法服务,而客户端
    /// 什么也没做错(它用的是被 advertise 的合法协议)。生产取证:7 天 22 条
    /// `no native route for protocol 'openai-responses'…(protocol conversion is
    /// disabled)` 全部以 `invalid_request_error` 返回 = 把平台缺陷报成调用方错误
    /// (P1 · RFC 9110 §15)。稳定码保持不变 ⇒ 按码分支的客户端零影响。
    pub(crate) async fn err_protocol_unsupported_by_model(&self, ingress: &str) -> GatewayError {
        let message = settings::rendered_error_message(
            &self.pool,
            settings::KEY_ERROR_PROTOCOL_UNSUPPORTED,
            &[("protocol", ingress.to_string())],
        )
        .await;
        GatewayError::new(
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            openai::ApiError::new(message, openai::ERROR_TYPE_SERVER)
                .with_code("protocol_not_supported_by_model"),
        )
    }
    /// 计费简报(IRIDIUM_V1 D2;ADR-IR-05)——**单档**:标准价 × 计价模式。
    ///
    /// 旧形在此做「计划档 / 按量档」二分 + 四轴准入(RPM → TPM → 额度窗 →
    /// 并发)。业主令⑨ 明确**禁止任何模型调用限制**,故:
    /// * 订阅计划、计划倍率、额度窗、计划并发、平台默认限额全部物理删除;
    /// * 本函数只剩两件事:取标准价快照、做**只读余额闸**(402;不发上游,
    ///   零写行)。限额判定不再存在于任何路径。
    pub(crate) async fn resolve_billing(
        &self,
        user_id: &str,
        vm: &virtual_models::VirtualModelRow,
        request_id: &str,
        // 余额闸估算的补全上界来源(`max_tokens`;images 等无该字段的路径 = None)
        max_tokens_hint: Option<u32>,
    ) -> Result<BillingBriefing, GatewayError> {
        let book = vm.price_book();
        // 业主令②③:余额闸**延迟到选腿后**。选腿前无法知道是否使用自有凭证，
        // 提前 402 会把「调用模型」错误地卷进消费环节。首次非 own 出站前由
        // [`Self::ensure_balance_gate`] 执行一次；本函数只取价。
        let _ = (user_id, request_id, max_tokens_hint);
        Ok(BillingBriefing { rates: book.base })
    }

    /// 只读余额闸的延迟执行（业主令②③）。
    ///
    /// * `own` 腿（凭证提交者 == 调用者）永不触发：自有凭证直呼只是调用模型；
    /// * 平台买单档（`free`/`test`）与命中的奖励额度卡同样跳过；
    /// * 每请求最多执行一次（`done` 由调用方的候选循环持有）。
    pub(crate) async fn ensure_balance_gate(
        &self,
        user_id: &str,
        request_id: &str,
        max_tokens_hint: Option<u32>,
        vm: &virtual_models::VirtualModelRow,
        producer_user_id: Option<&str>,
        done: &mut bool,
    ) -> Result<(), GatewayError> {
        if *done || producer_user_id == Some(user_id) {
            return Ok(());
        }
        if settlement_payer(vm) != hermes_router_commerce::wallet::Payer::User
            || self.reward_card_available(user_id, vm.id).await
        {
            *done = true;
            return Ok(());
        }
        self.gate_balance(user_id, request_id, max_tokens_hint, &vm.price_book())
            .await?;
        *done = true;
        Ok(())
    }

    /// WO-162(令②):本请求是否命中一张可用奖励额度卡(只读索引点查;失败按无卡处理
    /// —— 退回钱包闸 = 安全侧)。调用/冻结两处共用,禁第二套判据。
    async fn reward_card_available(&self, user_id: &str, virtual_model_id: i64) -> bool {
        match hermes_router_reward::eligible_card(
            &self.pool,
            user_id,
            virtual_model_id,
            hermes_core_primitives::time::now_epoch(),
        )
        .await
        {
            Ok(pick) => pick.is_some(),
            Err(e) => {
                tracing::warn!(error = %e, "reward card lookup failed; falling back to wallet gate");
                false
            }
        }
    }
    /// POLONIUM_V1 D8b(第七十二次业主令⑥;ADR-PO-06):**只读余额准入**。
    ///
    /// UNTRIHEXIUM_V1(134次令⑪;ADR-UH-01,改判 POLONIUM):业主明令复活冻结机制
    /// —— 余额闸通过后按同一上界**冻结一笔虚拟预留**。
    /// **WO-150 T1(业主令②③)改判**:冻结从本闸**移到选腿后**
    /// ([`Self::attempt_hold`])—— own 与否要等凭据选出才知道,选腿前冻结会把
    /// 自有凭证调用也卷进交易环节;本闸只保留只读 402 判据(语义不变)。
    /// 「不长期冻结」的根 = 终态事务实扣消费(settle,差额退)+ 无结算路径零额
    /// 释放(sink)+ TTL 到期维护回收(maintenance);开关/TTL 读热路径快照,
    /// 每请求零点查。
    ///
    /// 余额/可用额不足 ⇒ **402**(请求不发上游),错误码/文案与旧冻结路径的拒付
    /// 分支逐字相同(文案键 `error_insufficient_balance` 单源);零价档(估算 0)
    /// ⇒ 闸恒开、免冻结。估算只决定「放不放行」,实扣永远在结算点按实际用量发生。
    pub(crate) async fn gate_balance(
        &self,
        user_id: &str,
        request_id: &str,
        max_tokens_hint: Option<u32>,
        book: &hermes_router_commerce::billing::PriceBook,
    ) -> Result<(), GatewayError> {
        let completion_bound = max_tokens_hint
            .map(i64::from)
            .unwrap_or(WALLET_GATE_DEFAULT_COMPLETION_TOKENS);
        let metering = hermes_router_commerce::billing::TokenMetering {
            prompt: WALLET_GATE_PROMPT_BOUND_TOKENS,
            completion: completion_bound,
            cached: 0,
            cache_write: 0,
            cache_write_1h: 0,
        };
        // FLEROVIUM D2:上界估算同吃价格书报价单点(原价 × 出售倍率),
        // 否则出售倍率 > 1 时余额闸低估应扣。
        let required = hermes_router_commerce::billing::quote_micros(&metering, book).sale_micros;
        // P4-⑤:余额闸经端口(组合根注入;纯读不变式同 wallet::check_balance)
        let gate = self
            .billing
            .check_balance(user_id, required)
            .await
            .map_err(GatewayError::from)?;
        if !gate.sufficient {
            tracing::debug!(
                request_id,
                user_id,
                required_micros = required,
                balance_micros = gate.balance_micros,
                "wallet balance gate rejected the request (402; read-only check, zero rows written)"
            );
            return Err(self
                .err_insufficient_balance(request_id, user_id, required)
                .await);
        }
        // UNTRIHEXIUM 令⑪ → WO-150 T1 改判:冻结移至 `attempt_hold`(选腿后)。
        Ok(())
    }
    /// WO-150 T1(业主令②③):**冻结随腿落位** —— 选腿后才知道 own 与否。
    /// own 腿(凭证提交者==调用者)不参与消费/生产交易环节 = **免冻结**;
    /// 非 own 腿按同一上界冻结虚拟预留(条件 INSERT;同请求号幂等,换腿不重复;
    /// `wallet_hold_enabled` 停用 = 纯只读)。平台买单档与 `resolve_billing`
    /// 同口径不冻结。402 只读闸仍在选腿前的 `gate_balance`(语义不变)。
    pub(crate) async fn attempt_hold(
        &self,
        caller_user_id: &str,
        request_id: &str,
        producer_user_id: Option<&str>,
        max_tokens_hint: Option<u32>,
        vm: &virtual_models::VirtualModelRow,
    ) -> Result<(), GatewayError> {
        if producer_user_id == Some(caller_user_id) {
            // own:自有凭证直呼,零交易环节(冻结/释放都不发生)
            return Ok(());
        }
        if settlement_payer(vm) != hermes_router_commerce::wallet::Payer::User {
            // 平台买单(free/test):与 resolve_billing 同口径,闸与冻结均不适用
            return Ok(());
        }
        // WO-162:奖励额度卡可用 ⇒ 零冻结(与 resolve_billing 同判据)。
        if self.reward_card_available(caller_user_id, vm.id).await {
            return Ok(());
        }
        let book = vm.price_book();
        let completion_bound = max_tokens_hint
            .map(i64::from)
            .unwrap_or(WALLET_GATE_DEFAULT_COMPLETION_TOKENS);
        let metering = hermes_router_commerce::billing::TokenMetering {
            prompt: WALLET_GATE_PROMPT_BOUND_TOKENS,
            completion: completion_bound,
            cached: 0,
            cache_write: 0,
            cache_write_1h: 0,
        };
        // FLEROVIUM D2:上界估算同吃价格书报价单点(原价 × 出售倍率)。
        let required = hermes_router_commerce::billing::quote_micros(&metering, &book).sale_micros;
        // UNTRIHEXIUM 令⑪:冻结虚拟预留(available = balance − Σheld;0 行 = 402)
        let snapshot = self.gateway_settings.load();
        if snapshot.wallet_hold_enabled && required > 0 {
            let hold = self
                .billing
                .place_hold(
                    caller_user_id,
                    request_id,
                    required,
                    snapshot.wallet_hold_ttl_secs,
                    hermes_core_data::TimeStamp::now(),
                )
                .await
                .map_err(GatewayError::from)?;
            if !hold.placed {
                tracing::debug!(
                    request_id,
                    caller_user_id,
                    required_micros = required,
                    balance_micros = hold.balance_micros,
                    "wallet hold gate rejected the request (402; balance fully reserved by in-flight holds)"
                );
                return Err(self
                    .err_insufficient_balance(request_id, caller_user_id, required)
                    .await);
            }
        }
        Ok(())
    }
    /// 402 拒付(文案单源 = settings 键;余额闸与冻结闸共用同一分支)。
    pub(crate) async fn err_insufficient_balance(
        &self,
        request_id: &str,
        user_id: &str,
        required_micros: i64,
    ) -> GatewayError {
        self.metrics.record_wallet_insufficient();
        let msg = crate::db::settings::rendered_error_message(
            &self.pool,
            crate::db::settings::KEY_ERROR_INSUFFICIENT_BALANCE,
            &[],
        )
        .await;
        tracing::debug!(request_id, user_id, required_micros, "wallet gate 402");
        GatewayError::payment_required(&msg)
    }
    /// 失败落账(CADMIUM_V1 R4 / 不变量 V141)。
    ///
    /// 归因上下文由调用点给出:**进入候选循环后的三处必须带当前腿**
    /// (`LegRef` = 物理模型 / 渠道 / 凭据),循环前的判决用 `pre_candidates`,
    /// 全候选耗尽用 `exhausted`(有尝试轨迹,无单一「最终腿」)。
    /// 稳定码与主责域不在这里传 —— 由错误本体单点派生
    /// ([`GatewayError::error_source`]),免得同一事实两处各写一遍。
    // 五枚请求身份事实(request_id / IP / UA / user / key)按参数直传:`FailCtx` 装的是
    // **失败**上下文,把请求身份塞进去会让两个不同事实同居一结构(同
    // `invoke_virtual_model` 的在册取舍)。
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn report_error(
        &self,
        request_id: &str,
        client_ip: &str,
        user_agent: &str,
        user_id: &str,
        api_key_id: Option<i64>,
        e: &GatewayError,
        ctx: &FailCtx,
        facts: &RequestFacts,
        // 15D D02 + FLEROVIUM D3:平台模型事实单源(计价/倍率/档位);授权前失败
        // 无模型 = FREE 价书 + 不计费。
        model: Option<&virtual_models::VirtualModelRow>,
    ) -> Result<(), GatewayError> {
        // MOSCOVIUM_V1 D2:错误路径进行时收站 + 轨迹取回(单出口;失败行带全轨迹,
        // 重匹配过谁可审计。此前散点 finish 收敛至此 —— 收站幂等,零行为差)。
        let matches = Vec::new();
        let pricing = model.map_or(BillingRates::FREE, |v| v.billing_rates());
        let sale_multiplier_ppm = model
            .map_or(hermes_router_commerce::billing::MULTIPLIER_PPM_ONE, |v| {
                v.sale_multiplier_ppm
            });
        // HYDRARGYUM_V1 D6(第七十次业主令③ / 审计 V-010):**错误契约越界组合校验**。
        //
        // 判据:本次实际归域(`error_source()`,唯一事实源)必须落在登记簿为该码声明的
        // `allowed_sources` 内。越界 ⇒ 计数 + error 级留痕 —— 这正是「一名多义」
        // (同一稳定码承载两种责任域)从**未定义**变成**被检查**的那一步。
        // 只观测不改判:归域仍是单源,登记簿缺行 = fail-open(不阻断推理)。
        if let Some(code) = e.error.code.as_deref() {
            let source = e.error_source();
            let registry =
                hermes_router_platform::db::error_registry::ErrorRegistry::load(&self.pool)
                    .await
                    .ok();
            if let Some((row, violated)) = registry
                .as_ref()
                .and_then(|r| r.source_violation(code, source))
            {
                if violated {
                    tracing::error!(
                        code,
                        source,
                        allowed = %row.allowed_sources,
                        "error code observed outside its registered responsibility domains (V-010)"
                    );
                    self.metrics.record_registry_violation(code, source);
                }
            }
        }
        // POLONIUM_V1 D8b(第七十二次业主令⑥;ADR-PO-06):失败出口**不再有
        // 「释放冻结」这一步** —— 预扣制退役后请求前零冻结,未扣款即未扣款。
        // 旧形 `settle_wallet(request_id, user_id, 0)` = 全额释放预授权 ⇒ 整体删除
        // (若此处代之以 `charge_usage(0)`,反而会抢先落一条 amount 0 的幂等锚,
        // 让后续合法的实扣变成重放 —— 那是资金缺陷,不是保险)。
        // 失败行零结算(无失败费);倍率仍随行留痕,供历史复算。
        self.reporter
            .finalize(error_record(
                request_id,
                client_ip,
                user_agent,
                user_id.to_string(),
                api_key_id,
                e,
                ctx,
                facts,
                &pricing,
                sale_multiplier_ppm,
                matches,
            ))
            .await
            .map_err(lifecycle_error)?;
        Ok(())
    }
}

/// UNTRITRIUM 批3R(Q7/追加令②):出站端点路径真值 = 接入点 base_url(含腿前缀,
/// 凭证组装期已完成模板解析)的 path 段 + RC 脚手架单源(`egress_scaffold_path`,
/// 与协议层 `endpoint()` 同一函数族,禁第二份字面量)。已知限界:Custom 签名机
/// `authed_url` 追加 URL 后缀的极角例以实际发送为准,本列取协议层单源拼接。
/// base_url 无 scheme/解析失败 = None(诚实缺位,禁伪造)。
pub(crate) fn egress_upstream_path(
    base_url: &str,
    egress: Protocol,
    op: hermes_core_drivers::EgressOp,
    physical_model: &str,
    stream: bool,
) -> Option<String> {
    let path = reqwest::Url::parse(base_url)
        .ok()?
        .path()
        .trim_end_matches('/')
        .to_string();
    Some(format!(
        "{}/{}",
        path,
        hermes_core_drivers::egress_scaffold_path(egress, op, physical_model, stream)
    ))
}

/// fault 字符串 → FailureClass(`FailureClass::as_str` 的逆映射;字符串
/// 形态住 platform error 后本 crate 判定消费。GADOLINIUM_V1 D4)。
pub(crate) fn fault_class_from_str(s: &str) -> Option<hermes_core_drivers::fault::FailureClass> {
    use hermes_core_drivers::fault::FailureClass as F;
    Some(match s {
        "credential" => F::Credential,
        "quota" => F::Quota,
        "capacity" => F::Capacity,
        // 两侧词表兼收:主流写入 = `FailureClass::as_str()`(snake);error_rules
        // DB 行历史存值 = camelCase 形(P3 期)。
        "model_unavailable" | "modelUnavailable" => F::ModelUnavailable,
        "unsupported_param" | "unsupportedParam" => F::UnsupportedParam,
        "invalid_payload" | "invalidPayload" => F::InvalidPayload,
        "upstream_server_error" | "upstreamServerError" => F::UpstreamServerError,
        "transport" => F::Transport,
        "parse" => F::Parse,
        "build_request" | "buildRequest" => F::BuildRequest,
        "unsupported" => F::Unsupported,
        "envelope_unrecognized" | "envelopeUnrecognized" => F::EnvelopeUnrecognized,
        // UNBITRIUM_V1 D4:历史行的 "unknown" 类别归 `UpstreamRejected`
        // (闭集收口;旧值不再产出,读取面单向兼容)。
        "unknown" => F::UpstreamRejected,
        "upstream_rejected" | "upstreamRejected" => F::UpstreamRejected,
        "billing" => F::Billing,
        _ => return None,
    })
}

/// UNBITRIUM_V1 D4:尝试失败归因五件(上游状态 / 网关状态 / 失败类 / 客户端文案 /
/// 上游原文)—— 单点载体,禁止调用点手写五元组(clippy type_complexity 具名化)。
pub(crate) type LiveFailure = (
    Option<i64>,
    Option<i64>,
    Option<String>,
    Option<String>,
    Option<String>,
);

pub(crate) fn request_deadline_error() -> GatewayError {
    GatewayError::new(
        axum::http::StatusCode::GATEWAY_TIMEOUT,
        ApiError::new(
            "The upstream request exceeded its deadline.",
            hermes_router_platform::error::ERROR_TYPE_SERVER,
        )
        .with_code("request_timeout"),
    )
}

pub(crate) fn lifecycle_error(message: String) -> GatewayError {
    tracing::error!(%message, "call lifecycle write failed");
    GatewayError::new(
        axum::http::StatusCode::INTERNAL_SERVER_ERROR,
        ApiError::new(
            "Call lifecycle persistence failed.",
            hermes_router_platform::error::ERROR_TYPE_SERVER,
        )
        .with_code("call_lifecycle_failed"),
    )
}

/// 第一百一十九次业主令⑨:上游失败的**客户端错误面**投影(单源)。
///
/// 客户端只拿网关自有稳定码 + 固定文案 + HTTP 状态码;上游 message/type/param/code
/// 一律不出线(它们留在 `GatewayError::raw_error` → 台账 `upstream_detail`,管理端
/// 全局用量可见)。
/// UNBITRIUM_V1 D4(业主令⑤):闭集扩至 `Billing` / `UpstreamRejected`,
/// 「未知」类别退役;码面 = 网关自有闭集,文案恒网关固定串。
/// RHENIUM_V1 T3.2:客户端细信号的固定文案(上游原文永不出线)。
fn client_signal_message(sig: hermes_core_drivers::fault::ClientSignal) -> &'static str {
    use hermes_core_drivers::fault::ClientSignal;
    match sig {
        ClientSignal::ContextLength => "The request exceeds the model's context window.",
        ClientSignal::MaxTokens => "The requested max output tokens exceed the model's limit.",
        ClientSignal::ContentPolicy => "The request was rejected by the provider's content policy.",
        ClientSignal::UnsupportedFeature => {
            "The model does not support a feature used by this request."
        }
    }
}

pub(crate) fn gateway_client_error(class: FailureClass) -> ApiError {
    use hermes_core_drivers::fault::FailureClass;
    // 码面 = 字面量 with_code(登记簿 parity 的抽取形态);文案恒固定串。
    match class {
        FailureClass::Transport => ApiError::new(
            "The upstream service could not be reached.",
            hermes_router_platform::error::ERROR_TYPE_SERVER,
        )
        .with_code("upstream_transport"),
        FailureClass::Parse => ApiError::new(
            "The upstream service returned an unreadable response.",
            hermes_router_platform::error::ERROR_TYPE_SERVER,
        )
        .with_code("upstream_parse"),
        FailureClass::EnvelopeUnrecognized => ApiError::new(
            "The upstream service returned an unrecognized error.",
            hermes_router_platform::error::ERROR_TYPE_SERVER,
        )
        .with_code("upstream_envelope_unrecognized"),
        FailureClass::Billing => ApiError::new(
            "The upstream provider cannot serve this request at the moment.",
            hermes_router_platform::error::ERROR_TYPE_SERVER,
        )
        .with_code(ERROR_CODE_UPSTREAM_BILLING),
        // UNTRIHEXIUM_V1 令⑬:配额/限流耗尽单列码(生产取证 2026-11-19:匿名档
        // 上游免费额度失败全桶 = 429 FreeUsageLimitError;旧泛码不可读 → 业主
        // 误读为「非官方客户端被拒」。语义 = 稍后重试可恢复,503 可重试族)。
        FailureClass::Quota => ApiError::new(
            "The upstream provider's usage quota is exhausted; try again later.",
            hermes_router_platform::error::ERROR_TYPE_SERVER,
        )
        .with_code(ERROR_CODE_UPSTREAM_QUOTA),
        FailureClass::InvalidPayload => ApiError::new(
            "The request was rejected by the upstream service.",
            hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
        )
        .with_code(ERROR_CODE_INVALID_PAYLOAD),
        FailureClass::UnsupportedParam => ApiError::new(
            "The upstream service does not accept one of the request parameters.",
            hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
        )
        .with_code(ERROR_CODE_UNSUPPORTED_PARAMETER),
        _ => ApiError::new(
            "The upstream service returned an error.",
            hermes_router_platform::error::ERROR_TYPE_SERVER,
        )
        .with_code("upstream_error"),
    }
}

/// UNBITRIUM_V1 D4(业主令⑥):失败类别 → **网关自有** HTTP 状态。
///
/// 客户端面与上游状态解耦:上游 401/402/429/5xx 不再透传(A10 根因);
/// 网关按「谁的责任」给状态 —— 上游不可用 503 / 上游响应不可读 502 /
/// 请求本身不合法 400。真实上游状态只进 `GatewayError::upstream_status`
/// (管理端台账位)。
pub(crate) fn gateway_status_for(
    class: FailureClass,
    upstream_status: u16,
) -> axum::http::StatusCode {
    use hermes_core_drivers::fault::FailureClass;
    match class {
        FailureClass::Parse | FailureClass::EnvelopeUnrecognized => {
            axum::http::StatusCode::BAD_GATEWAY
        }
        // UNTRIHEXIUM_V1 令⑬:配额耗尽 = 可恢复服务态(503;显式臂防回退默认臂漂移)
        FailureClass::Quota => axum::http::StatusCode::SERVICE_UNAVAILABLE,
        // 请求面问题(参数/载荷)与「上游 4xx 明确拒绝且无可归类语义」⇒ 网关 400
        // (客户端可据此修请求;文案恒网关自有,上游码只进台账)。
        FailureClass::InvalidPayload | FailureClass::UnsupportedParam => {
            axum::http::StatusCode::BAD_REQUEST
        }
        FailureClass::UpstreamRejected if (400..500).contains(&upstream_status) => {
            axum::http::StatusCode::BAD_REQUEST
        }
        _ => axum::http::StatusCode::SERVICE_UNAVAILABLE,
    }
}

/// UNBITRIUM_V1 D4(业主令⑤⑥):候选耗尽的客户端终态 = **最后一个错误本体**。
///
/// `map_driver_error` 产出的 GatewayError 已是网关自有状态/码/文案(上游状态
/// 只住 `upstream_status` 台账位),故耗尽时直接回它即可 —— 客户端见到的是
/// 503 + 网关闭集码(如 `upstream_billing`),不再是上游 401/502 原样;「无候选
/// 可用」(本地过滤耗尽)另有 `no_available_upstream` 专属码。此函数曾是
/// 「重写为 no_available_upstream」的载体,随网关自有码面落地退役(留痕)。
/// 驱动错误 → 网关错误(保留上游信封语义)
pub(crate) fn map_driver_error(
    e: DriverError,
    signals: Option<&hermes_core_drivers::ErrorSignalSpec>,
) -> GatewayError {
    use hermes_core_drivers::fault::{self, FailureClass};
    match e {
        DriverError::Upstream {
            status,
            message,
            error_type: _,
            param,
            code,
            raw_error,
            request_id,
            retry_after,
        } => {
            // CADMIUM_V1 R6(V141):语义类别在此单点判定(唯一看得懂「状态码 +
            // 上游码 + 错误文本」三者的位置),供 `should_advance` 与冷却消费。
            // YTTRIUM_V1 D1.5(V235):厂商业务码声明先行(命中即用,未命中走
            // 通用分类)—— 分类器本体零厂商名(FND-5 扩面);声明经 DriverManifest
            // 到达,底座零厂商名感知。
            let hit = signals.and_then(|spec| spec.first_match(status, code.as_deref(), &message));
            let class = match hit {
                Some(sig) => sig.class,
                None => signals
                    .and_then(|spec| {
                        // UNQUADSEPTIUM_V1 B-T4:厂商自述耗尽短语先行(措辞特殊
                        // 厂商自报;命中 = 账户耗尽族 → quota,账号窗可封禁),
                        // 未命中再走厂商函数档与通用兜底(缺省语义零回归)。
                        spec.message_exhausted(&message)
                            .then_some(FailureClass::Quota)
                            .or_else(|| spec.classify(status, code.as_deref(), &message))
                    })
                    .unwrap_or_else(|| fault::classify(status, code.as_deref(), &message)),
            };
            // 第一百一十九次业主令⑨:**只有状态码透传**。上游 message/type/param/code
            // 一律不出线(它们经 `raw_error` 全量留作台账 `upstream_detail` 事实位,
            // 管理端在全局用量查看);客户端拿到的是网关自有码 + 固定文案。
            // 旧形直接把上游四字段当客户端信封(TRANSPARENT_V1 A6 的语义位溢出),退役。
            // 厂商声明码(U322 码表)只在服务端归因面使用,不再改写客户端码。
            //
            // UNBITRIUM_V1 D4(业主令⑥):客户端状态 = **网关自有状态**——上游
            // 状态码原样透传退役(A10 根因);上游真实状态住 `upstream_status`
            // (仅管理端台账)。候选耗尽的客户端终态在编排环统一改写为
            // 503 `no_available_upstream`(见 `terminal_upstream_error`)。
            // RHENIUM_V1 T3.2:4xx 里客户端可自修的细信号(上下文/输出超限/
            // 内容策略/功能不支持)给具体码与可行动文案;401/402/403/404/429
            // 与运营方域仍走网关通用码(上游身份/余额问题不外泄)。
            let client_sig =
                fault::client_signal(status, code.as_deref(), param.as_deref(), &message).filter(
                    |_| {
                        (400..500).contains(&status)
                            && !matches!(status, 401 | 402 | 403 | 404 | 429)
                    },
                );
            let (client_status, err) = match client_sig {
                Some(sig) => (
                    axum::http::StatusCode::BAD_REQUEST,
                    ApiError::new(
                        client_signal_message(sig),
                        hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
                    )
                    .with_code(sig.code()),
                ),
                None => (
                    gateway_status_for(class, status),
                    gateway_client_error(class),
                ),
            };
            let ge = GatewayError::new(client_status, err).with_upstream_status_raw(status);
            let mut ge = ge.with_fault(class.as_str());
            ge.upstream_failure = Some(Box::new(
                hermes_router_platform::error::UpstreamFailureFacts { message, code },
            ));
            // GERMANIUM_V1 D1(V156):上游单号随错误本体到达落账点(单点搬运)。
            let ge = ge.with_upstream_request_id(request_id.map(|b| *b));
            // YTTRIUM_V1 D1.4(V234):上游明示的 Retry-After 随错误上行,
            // 冷却时长取 max(settings 地板, 本值) —— 消费点 = `maybe_demote`。
            let ge = ge.with_upstream_retry_after(retry_after);
            // FERMIUM_V1 D2(令②③):目录腿归因**不做二次改写** —— 上游真实
            // HTTP 状态已随 GatewayError 保真(401/403 = 凭据无权,404 = 目录
            // 端点不存在,其余 = 不可达;RFC 9110 语义即分桶)。
            // 上游 error 对象 = 内部事实位(客户端永不消费;见 `IntoResponse`)。
            match raw_error {
                Some(raw) => ge.with_raw_error(*raw),
                None => ge,
            }
        }
        // VELUM_V1 D4(VE-04):四条非 Upstream 臂各自归域 —— 旧形态全部落
        // 无码 502,前端连 `(code)` 尾巴都印不出(V11「错误必归域」反例)。
        // 令⑨:传输层错误详情(含上游主机名/超时串)只入服务端日志,客户端拿固定文案。
        DriverError::Transport(m) => {
            // 令⑨:传输层详情(含上游主机名/超时串)只入服务端日志,客户端拿固定文案。
            tracing::warn!(detail = %m, "upstream transport failure");
            GatewayError::new(
                axum::http::StatusCode::BAD_GATEWAY,
                ApiError::new(
                    "The upstream service could not be reached.",
                    hermes_router_platform::error::ERROR_TYPE_SERVER,
                )
                .with_code("upstream_transport"),
            )
            .with_fault(FailureClass::Transport.as_str())
        }
        DriverError::ParseResponse(_) => GatewayError::new(
            axum::http::StatusCode::BAD_GATEWAY,
            ApiError::new(
                "The upstream service returned an unreadable response.",
                hermes_router_platform::error::ERROR_TYPE_SERVER,
            )
            .with_code("upstream_parse"),
        )
        .with_fault(FailureClass::Parse.as_str()),
        DriverError::BuildRequest(m) => GatewayError::new(
            axum::http::StatusCode::BAD_GATEWAY,
            openai::err_bad_gateway(&m).with_code("driver_build_request"),
        )
        .with_fault(FailureClass::BuildRequest.as_str()),
        // MENDELEVIUM_V1 D5(令⑪):模态不可承载 = 客户端请求面问题(422),
        // 不是网关/上游故障 —— 稳定码优先于通用 driver_unsupported 档。
        DriverError::Unsupported(m) if m.starts_with("modality_unsupported") => GatewayError::new(
            axum::http::StatusCode::UNPROCESSABLE_ENTITY,
            hermes_router_platform::error::ApiError::new(
                m.trim_start_matches("modality_unsupported: ").to_string(),
                hermes_router_platform::error::ERROR_TYPE_INVALID_REQUEST,
            )
            .with_code("modality_unsupported"),
        )
        .with_fault(FailureClass::Unsupported.as_str()),
        DriverError::Unsupported(m) => GatewayError::new(
            axum::http::StatusCode::BAD_GATEWAY,
            openai::err_bad_gateway(&m).with_code("driver_unsupported"),
        )
        .with_fault(FailureClass::Unsupported.as_str()),
    }
}

/// CADMIUM_V1 R6(V138):是否换下一条候选腿。
///
/// MOSCOVIUM_V1 D3(WO-114 令③):裁决单源迁核心 [`hermes_core_routing::rematch::
/// rematch_after`] —— 已分类腿沿用类别裁决;未分类腿的旧状态码白名单
/// (5xx/429/408)按令③退役:**上游有应答 ⇒ 非 200 一律重匹配**(换下一候选,
/// 降低故障率;终端错误 = 候选耗尽后的最后一个上游错误)。断连/已建流/耗尽
/// 三例外由编排环结构性保证(见 rematch 模块头)。
pub(crate) fn should_advance(e: &GatewayError) -> bool {
    // UNBITRIUM_V1 D4(业主令⑪):空回复重撮合开关关闭 ⇒ 该失败不再换腿
    // (仍按失败记账 + 客户端收网关终态)。
    if e.no_rematch {
        return false;
    }
    let classified = e
        .fault
        .as_deref()
        .and_then(fault_class_from_str)
        .map(|c| c.advance());
    hermes_core_routing::rematch::rematch_after(classified, e.upstream_status_column())
}

/// PRASEODYMIUM_V1 D6(ADR-P3):声明式归因规则表一线匹配。
///
/// 优先级序 = `error_rules.priority` 升序首命中(仓储层出参已按序);匹配轴
/// 三选一(都空 = 恒不命中):状态码 / 上游稳定码(contains)/ 错误文本
/// 关键词(lowercase contains)。命中 ⇒ 改写 `fault` 类别(规则比通用
/// 分类器更接近管理员对上游的实证);未命中 = 原样(通用分类器保持接管)。
/// 厂商 manifest ErrorSignalSpec 先于本表(ADR-P3 现序保留,组合根
/// `map_driver_error` 已先行消费)。
///
/// 返回命中规则行(调用点负责 hit_count 异步 +1 与决策链 rule_id 落账)。
/// 总闸关(`attribution_rules_enabled=0`)或表空 = 恒 None(回滚位)。
pub(crate) fn match_error_rule<'r>(
    rt: &RoutingRuntime,
    e: &GatewayError,
    rules: &'r [crate::db::routing_policies::ErrorRuleRow],
) -> Option<&'r crate::db::routing_policies::ErrorRuleRow> {
    if !rt.rules_enabled {
        return None;
    }
    let status = e.status.as_u16() as i64;
    let code = e
        .upstream_failure
        .as_deref()
        .and_then(|facts| facts.code.as_deref())
        .or(e.error.code.as_deref())
        .unwrap_or_default();
    let msg = e
        .upstream_failure
        .as_deref()
        .map_or(e.error.message.as_str(), |facts| facts.message.as_str())
        .to_ascii_lowercase();
    rules.iter().find(|r| {
        if let Some(ms) = r.match_status {
            if ms != status {
                return false;
            }
        }
        if let Some(mc) = &r.match_code {
            if !mc.is_empty() && !code.contains(mc.as_str()) {
                return false;
            }
        }
        if let Some(mk) = &r.match_keyword {
            if !mk.is_empty() && !msg.contains(&mk.to_ascii_lowercase()) {
                return false;
            }
        }
        // 至少一根匹配轴(全空行 = 配置错误,不命中)
        r.match_status.is_some()
            || r.match_code.as_deref().is_some_and(|c| !c.is_empty())
            || r.match_keyword.as_deref().is_some_and(|k| !k.is_empty())
    })
}

/// 规则命中 → 类别改写(单点;未知 failure_class 串 = 忽略,通用类别保持)。
pub(crate) fn apply_rule_class(
    e: &mut GatewayError,
    rule: &crate::db::routing_policies::ErrorRuleRow,
) {
    let class = match rule.failure_class.as_str() {
        "credential" => Some("credential"),
        "quota" => Some("quota"),
        "capacity" => Some("capacity"),
        "model_unavailable" => Some("modelUnavailable"),
        "unsupported_param" => Some("unsupportedParam"),
        "invalid_payload" => Some("invalidPayload"),
        "upstream_server_error" => Some("upstreamServerError"),
        "transport" => Some("transport"),
        "parse" => Some("parse"),
        "build_request" => Some("buildRequest"),
        "unsupported" => Some("unsupported"),
        "envelope_unrecognized" => Some("envelopeUnrecognized"),
        // UNBITRIUM_V1 D4(业主令⑤):闭集内不再有「未知」——历史规则行的
        // `unknown` 归 `upstream_rejected`(读取面单向兼容,新值闭集)。
        "unknown" => Some("upstream_rejected"),
        "upstream_rejected" => Some("upstream_rejected"),
        "billing" => Some("billing"),
        _ => None,
    };
    if let Some(c) = class {
        e.fault = Some(c.to_string());
    }
    // ── HYDRARGYUM_V1 D6d(第七十次业主令③ / 审计 V-009/V-015):三输出列 ─────────
    //
    // 为什么在这里:这是「上游原码 → 平台稳定码」的唯一改写点(驱动 manifest 未声明
    // 该码时的兜底),也是管理端唯一能管住它的地方。三列皆可空 ⇒ 空 = 现行为。
    //
    // ① 稳定码归一(空 = 不改写):上游原码(`429003` / `1302` / `ModelAccountRpm…`)
    //    就此不再原样落台账 —— 台账的码面重新变回闭集;
    if let Some(code) = rule.stable_code.as_deref().filter(|c| !c.is_empty()) {
        e.error.code = Some(code.to_string());
    }
    // ② 客户端文案覆盖(空 = 用平台渲染轨);
    if let Some(msg) = rule.message_override.as_deref().filter(|m| !m.is_empty()) {
        e.error.message = msg.to_string();
    }
    // ③ 客户端可见性 = 0 ⇒ 只出通用文案(管理端台账不受影响:`error_message` /
    //    `upstream_detail` 仍如实入账)。③ 在②之后 = 「不外泄」优先。
    //    令⑨:上游原文无论如何都不再出线(`IntoResponse` 恒发网关信封),隐藏位退役。
    if rule.client_visible == Some(0) {
        e.error.message = "The server had an error while processing your request.".to_string();
    }
}

/// V17 补全(INDIUM_V1 D9):凭据行的 `oauth_meta` 以保留键 `oauth_meta` 并入
/// **该次调用的** vendor_config。
///
/// 为什么必须补:铸造链把上游身份材料(uid / machine_id / email)写进
/// `channel_credentials.oauth_meta`(迁移 037 的列),而调用期从未交出 ⇒
/// 「OAuth 铸造成功、驱动却拿不到签名身份」= 结构性断链(需要厂商侧签名身份的
/// 驱动,其材料只出自授权应答)。底座**零解析**这些字段(厂商材料按厂商自解释),
/// 只负责搬运。
/// 非对象 / 空串 / 解析失败 = 原样返回(不污染渠道配置)。
///
/// PROTACTINIUM_V1 D1(令①)扩展:`credential_keys` 非空时,oauth_meta 中同名
/// 字段**提升到 vendor_config 根**(`{field}` URL 模板与驱动运行时读取消费根级
/// 值);凭证值**优先于**遗留 config 同名值(读序兼容,零迁移)。仅声明的键被
/// 提升(凭证面 `credential_schema` 与配置面 `form_schema` 键互斥 ⇒ 零碰撞)。
pub(crate) fn with_oauth_meta(config: &Value, meta: &str, credential_keys: &[&str]) -> Value {
    let Ok(parsed) = serde_json::from_str::<Value>(meta.trim()) else {
        return config.clone();
    };
    if !parsed.is_object() {
        return config.clone();
    }
    let mut cfg = match config {
        Value::Object(_) => config.clone(),
        // 渠道配置不可用(非法 JSON ⇒ Null)时仍需交出材料:建空对象
        _ => Value::Object(serde_json::Map::new()),
    };
    if let Some(obj) = cfg.as_object_mut() {
        obj.insert("oauth_meta".to_string(), parsed.clone());
        for key in credential_keys {
            if let Some(v) = parsed.get(*key) {
                obj.insert((*key).to_string(), v.clone());
            }
        }
    }
    cfg
}

/// CADMIUM_V1 R4(AC-05):候选全灭终臂的归因上下文(两链共用一份判定)。
///
/// 「最后一个上游错误」必然由某条具体腿产出,那条腿的身份必须随行落库 ——
/// 旧形态终臂恒 `leg = None`,单腿渠道的失败因此至今仍是无渠道归因行(生产
/// 取证 9 386 条失败里 9 179 条即此形态)。平台自产终臂(候选全被本地筛除,
/// 没有任何一次出站)没有这条腿,保持 `exhausted`,不伪造归因。
pub(crate) fn terminal_ctx(vm_id: i64, duration_ms: i64, last_leg: Option<LegRef>) -> FailCtx {
    match last_leg {
        Some(leg) => FailCtx::at_leg(vm_id, leg, duration_ms, None),
        None => FailCtx::exhausted(vm_id, duration_ms),
    }
}

/// 失败行构造(CADMIUM_V1 R4:携稳定码 / 主责域 / 已知腿身份 / 耗时;
/// SELENIUM_V1 D5:三伴随随失败行同维落库 —— 失败行与成功行同答三问)。
/// 八参 = 五枚请求身份 + 错误本体 + 失败上下文 + 请求事实(在册取舍:
/// 请求身份不进 FailCtx,免得两个不同事实同居一结构)。原 `CallLog::error`
/// 迁位至此:错误本体属网关呈现类型,决策面投影住编排环 —— 账本行构造
/// 唯一住址在组合根 `usage::sink`(ND-05 映射函数;本处禁提其符号名)。
#[allow(clippy::too_many_arguments)] // 失败行十事实:与 report_error 同形(请求身份五枚按参直传 = 在册取舍)
pub(crate) fn error_record(
    request_id: &str,
    client_ip: &str,
    user_agent: &str,
    user_id: String,
    api_key_id: Option<i64>,
    e: &GatewayError,
    ctx: &FailCtx,
    facts: &RequestFacts,
    // 15D D02:计价模式随失败行落账(按次计费与账本回放共用这枚快照)
    pricing: &BillingRates,
    // 失败行零结算;倍率仍随行留痕(历史复算用),不伪造 1.0。
    sale_multiplier_ppm: i64,
    // MOSCOVIUM_V1 D2(令①):撮合尝试轨迹(失败行也带全轨迹;重匹配可审计)
    matches: Vec<crate::router::inflight::MatchAttempt>,
) -> UsageRecord {
    UsageRecord {
        // UNQUADPENTIUM_V1 令⑤:失败行不计费,开关位不参与判定(恒 false)。
        bill_estimated: false,
        request_id: request_id.to_string(),
        user_id,
        // 失败落账(无成功腿)= 无自有凭证直呼判定 ⇒ other(零资金腿)。
        credential_ownership: hermes_router_usage_sqlite::CredentialOwnership::Other,
        api_key_id,
        virtual_model_id: ctx.vm_id,
        physical_model_id: ctx.leg.as_ref().map(|l| l.physical_model_id),
        channel_id: ctx.leg.as_ref().map(|l| l.channel_id),
        credential_id: ctx.leg.as_ref().and_then(|l| l.credential_id),
        prompt_tokens: 0,
        completion_tokens: 0,
        total_tokens: 0,
        cached_tokens: 0,
        cache_write_tokens: 0,
        cache_write_1h_tokens: 0,
        reasoning_tokens: 0,
        // FLEROVIUM D2/D3(令⑥):失败行零结算(无失败费) —— 金额归钱包域,
        // 失败行只留真实出售倍率快照(不伪造 1.0)。
        list_micros: 0,
        sale_quote_micros: 0,
        sale_multiplier_ppm,
        purchase_multiplier_ppm: hermes_router_commerce::billing::MULTIPLIER_PPM_ONE,
        // FERRUM_V1 D6/D8:失败行无生产者腿(结算只在成功腿发生)⇒ None(不伪造)。
        production: None,
        payer_kind: "none",
        payee_kind: "none",
        settlement_status: "zero_value",
        price_version_id: None,
        billing_mode: pricing.pricing_mode.as_str(),
        // 失败行档位:准入前失败无档位事实 ⇒ 按量档(与列缺省同值;
        // 准入后失败的行由调用方传入的 tier 决定,见各 report 点)
        rate_input_micros: pricing.input_per_mtok,
        rate_output_micros: pricing.output_per_mtok,
        rate_cache_read_micros: pricing.cache_per_mtok,
        rate_cache_write_micros: pricing.cache_write_per_mtok,
        conversion_json: None,
        // GALLIUM_V1 D3(V-012)语义不变:`latency_ms` = 最后一次出站尝试的
        // 实测耗时,成败皆记;`exhausted` / 未出站即失败(pre_candidates)= None。
        latency_ms: ctx.attempt_ms,
        ttft_ms: None,
        duration_ms: ctx.duration_ms,
        usage_estimated: 0,
        status: UsageStatus::Error,
        error_message: Some(crate::utils::truncate(&e.error.message, 500)),
        error_code: e.error.code.clone(),
        error_source: Some(e.error_source()),
        upstream_status: e.upstream_status_column(),
        // BARIUM_V1 D2(TG09):失败行 = 网关响应帧码(`GatewayError.status` 单源,
        // 平台自产与上游透传保真同律;TERMS §25 落定码语义)。
        http_status: Some(i64::from(e.status.as_u16())),
        client_ip: client_ip.to_string(),
        user_agent: user_agent.to_string(),
        // CADMIUM_V1 R6 归域过的非信封错误体同样带着应答头里的单号。
        upstream_request_id: e.upstream_request_id.clone(),
        // SELENIUM_V1 D5(V177):三伴随与成功行同源(RequestFacts 单点)。
        request_path: facts.path.to_string(),
        stream: Some(i64::from(facts.stream)),
        reasoning_effort: facts.reasoning_effort.clone(),
        // HYDRARGYUM_V1 D7b(第七十次业主令③ / 审计 V-016):上游错误**原文**
        // 全量落账(完整 error 对象或非信封体原文的 JSON 形态),不截断 ——
        // 管理端「全局用量」据此看到上游原话;平台自产错误 = None(不伪造)。
        upstream_detail: e.raw_error.as_ref().map(|v| v.to_string()),
        // WO-149 T4(业主令③):失败行上行 = 请求体事实;下行未完成交付 ⇒ 0。
        upstream_bytes: facts.request_bytes,
        downstream_bytes: 0,
        created_at: hermes_core_primitives::time::now_epoch(),
        video_task: None,
        matches,
    }
}

/// DB 路由行 → 决策面投影(P-5 纯数据入参形态:核心不见 SQL 行类型)。
pub(crate) fn route_leg_of(r: &virtual_models::RouteRow) -> RouteLeg {
    RouteLeg {
        id: r.id,
        physical_model_id: r.physical_model_id,
        weight: r.weight,
        priority: r.priority,
        is_active: r.is_active,
    }
}

/// WO-146 C-T5:least_cost 价观测装配 —— PriceBook sale 报价(固定参考计量
/// 1M 提示 + 1M 补全,确定性可比)映射到候选腿(`route_id -> sale micros`)。
/// 当前 PriceBook 为虚拟模型单源 ⇒ 各腿同价(并列由策略回落 SWRR);
/// per-leg 价源(`price_versions.scope='upstream_offer'`)就位后此处按腿取价。
fn least_cost_price_map(
    book: &hermes_router_commerce::billing::PriceBook,
    routes: &[RouteLeg],
) -> std::collections::HashMap<i64, i64> {
    let metering = hermes_router_commerce::billing::TokenMetering {
        prompt: 1_000_000,
        completion: 1_000_000,
        cached: 0,
        cache_write: 0,
        cache_write_1h: 0,
    };
    let sale = hermes_router_commerce::billing::quote_micros(&metering, book).sale_micros;
    routes.iter().map(|r| (r.id, sale)).collect()
}

// LUTETIUM_V2 D2(D4 单点化):旧 `view_backend_error`(端口查数失败的
// 500 面归域)随端点级端口适配退役 —— 准入侧查数失败经 `?` 直接归
// `GatewayError`(`From<sqlx::Error>`),该包装不再有调用点。

// LUTETIUM_V2 D2(D4 单点化):旧 `CommercePlanLimits`(端点级三轴视图适配,
// 逐请求回源 `plans::limits_for_user`)随准入迁址退役 —— 权益解析改走热快照
// (`hotcache::plan_for_user`),热路径零逐请求回源(整改 LU-14)。
// WO-150 T4(业主令①):厂商预分类包装随 `model_vendor`
// 落账键退役 —— 厂商归因改由读取方经 `vendor_registry`(识别注册表)对
// `vendor_model_id` 事实实时投影(见 usage-sqlite rankings/spec_exec)。

#[cfg(test)]
mod least_cost_tests {
    use super::least_cost_price_map;
    use hermes_core_routing::RouteLeg;
    use hermes_router_commerce::billing::{BillingRates, PriceBook, PricingMode};

    fn leg(id: i64) -> RouteLeg {
        RouteLeg {
            id,
            physical_model_id: id * 10,
            weight: 100,
            priority: 0,
            is_active: 1,
        }
    }

    fn book(input_per_mtok: i64, output_per_mtok: i64) -> PriceBook {
        PriceBook {
            base: BillingRates {
                input_per_mtok,
                output_per_mtok,
                cache_per_mtok: 0,
                cache_write_per_mtok: 0,
                pricing_mode: PricingMode::PerToken,
                price_per_request_micros: 0,
            },
            sale_multiplier_ppm: 1_000_000,
            purchase_multiplier_ppm: 1_000_000,
        }
    }

    /// WO-146 C-T5:价观测装配 = PriceBook sale 报价(参考计量 1M 提示 + 1M 补全)
    /// 按候选腿全量覆盖;VM 单源价 ⇒ 各腿同值(并列由 LeastCostPolicy 回落 SWRR)。
    #[test]
    fn price_map_covers_all_routes_with_sale_quote() {
        let routes = vec![leg(1), leg(2), leg(3)];
        let map = least_cost_price_map(&book(2_000, 8_000), &routes);
        assert_eq!(map.len(), 3);
        let expected = 2_000 + 8_000;
        assert!(routes.iter().all(|r| map.get(&r.id) == Some(&expected)));
    }

    #[test]
    fn price_map_reflects_sale_multiplier() {
        let routes = vec![leg(1)];
        let mut b = book(1_000, 1_000);
        b.sale_multiplier_ppm = 500_000; // 0.5x
        let map = least_cost_price_map(&b, &routes);
        assert_eq!(map.get(&1), Some(&1_000));
    }
}
