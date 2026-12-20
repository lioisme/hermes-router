//! 虚拟模型 images 调用链（UNQUADHEXIUM_V1 A-T1 自 invoker.rs 拆分）：
//! `invoke_images` 与其受理执行体。逐字搬运，语义零变化。

use crate::db::{route_targets, virtual_models};
use hermes_router_platform::error::GatewayError;
use serde_json::Value;
use std::collections::VecDeque;
use std::time::{Duration, Instant};
// Core routing supplies decision primitives; call facts and accounting stay here.
use super::chat::is_empty_success_driver_error;
use super::session::{
    apply_rule_class, egress_upstream_path, lifecycle_error, map_driver_error, match_error_rule,
    route_leg_of, should_advance, terminal_ctx,
};
use crate::router::inflight::{AttemptRef, InflightBegin, InflightState};
use crate::router::invoker::{
    settlement_payee, settlement_payer, settlement_snapshot, DecisionKey, ModelInvoker,
    ProducerLeg, WALLET_GATE_DEFAULT_COMPLETION_TOKENS,
};
use crate::router::record::{
    DecisionAction, DecisionLayer, FailCtx, LegRef, RequestFacts, UsageRecord, UsageStatus,
};
use hermes_core_drivers::wire::openai::ImagesGenerationRequest;
use hermes_core_drivers::wire::UnifiedImagesResponse;
use hermes_core_drivers::{DriverError, EgressOp, Protocol};
use hermes_core_routing::capacity::ModelCapacityPermit;
use hermes_core_routing::{LegHealth, RouteLeg};
use hermes_router_platform::error::{self as openai};

impl ModelInvoker {
    /// 图片生成唯一入口(PORTAL_V1 §7.3):与 chat 相同的授权/failover 纪律。
    /// VERTEX_V1 D1(REQ-02,V9 能力无关):模型模态与驱动 `images` 能力位**不再
    /// 参与候选过滤** —— 生图请求与 chat 同径直达上游,上游不支持即其错误透传;
    /// 仅剩客观过滤(启停 + 方言腿存在性)。方言腿无生图端点时驱动回
    /// `Unsupported` = 出局,全出局 → 502 `model_no_image_route`(归因平台配置)。
    /// GRANITE_V1 D1:张数计量退役(022 删列),计费与计量均纯 token(§5.2)。
    #[allow(clippy::too_many_arguments)]
    pub async fn invoke_images(
        &self,
        user_id: &str,
        // 客户端真实 IP(GRANITE_V1 D10;落库与审计归因)
        client_ip: &str,
        // 客户端 User-Agent(GERMANIUM_V1 D1 / V156;'' = 客户端未上报)
        user_agent: &str,
        // 网关受理腿常量(SELENIUM_V1 D5 / V177)
        request_path: &'static str,
        api_key_id: Option<i64>,
        virtual_model_name: &str,
        request: &ImagesGenerationRequest,
        request_id: &str,
        ingress: Protocol,
    ) -> Result<Value, GatewayError> {
        let admitted_at = hermes_core_primitives::time::now_epoch();
        // UNQUADHEXIUM_V1 A-T1:受理/超时/报告共享骨架(三入口单源,见 session::guarded)。
        let (value, owner) = self
            .guarded(
                request_id,
                user_id,
                client_ip,
                user_agent,
                api_key_id,
                InflightBegin {
                    request_id: request_id.into(),
                    user_id: user_id.into(),
                    api_key_id,
                    started_at: admitted_at,
                    client_ip: client_ip.into(),
                    user_agent: user_agent.into(),
                    stream: false,
                    request_path: request_path.into(),
                    reasoning_effort: None,
                },
                RequestFacts {
                    path: request_path,
                    stream: false,
                    reasoning_effort: None,
                    // WO-149 T4:ImagesGenerationRequest 不携带原始体 ⇒ 上行 0(宁缺毋造)
                    request_bytes: 0,
                },
                self.invoke_images_accepted(
                    user_id,
                    client_ip,
                    user_agent,
                    request_path,
                    api_key_id,
                    virtual_model_name,
                    request,
                    request_id,
                    ingress,
                ),
            )
            .await?;
        drop(owner);
        Ok(value)
    }
    #[allow(clippy::too_many_arguments)]
    async fn invoke_images_accepted(
        &self,
        user_id: &str,
        // 客户端真实 IP(GRANITE_V1 D10;落库与审计归因)
        client_ip: &str,
        // 客户端 User-Agent(GERMANIUM_V1 D1 / V156;'' = 客户端未上报)
        user_agent: &str,
        // 网关受理腿常量(SELENIUM_V1 D5 / V177)
        request_path: &'static str,
        api_key_id: Option<i64>,
        virtual_model_name: &str,
        request: &ImagesGenerationRequest,
        request_id: &str,
        ingress: Protocol,
    ) -> Result<Value, GatewayError> {
        // OSMIUM_V1 D10:网关受理锚点(`duration_ms` 起点)
        let admitted = Instant::now();
        // 业主令②③：余额闸延迟到首次非 own 出站前。
        let mut balance_gate_done = false;
        // MOSCOVIUM_V1 D1(令②):受理入册(排队中;images 腿恒非流式)。
        // SELENIUM_V1 D5(V177):images 腿恒非流式、无推理档语义(请求型里
        // 没有该字段 ⇒ None,不伪造)。
        let facts = RequestFacts {
            path: request_path,
            stream: false,
            reasoning_effort: None,
            // WO-149 T4:ImagesGenerationRequest 不携带原始体 ⇒ 上行 0(宁缺毋造)
            request_bytes: 0,
        };
        // APOGEE_V1 D6.2:出站超时策略按请求构造
        let policy = self.outbound_policy().await;
        // CADMIUM_V1 R5:冷却时长快照读(CURIUM D6 CU-13;0 = 关闭本机制)
        let cooldown_secs = self.gateway_settings.load().leg_cooldown_secs;
        // 1. 授权(TOPAZ_V1 D2:目录开放,零订阅前置)
        let vm = match self.authorize(virtual_model_name, user_id).await {
            Ok(vm) => {
                // MOSCOVIUM_V1 D1:目标落位 + 匹配中(路由/凭据选择开始)。
                self.reporter
                    .transition(request_id, InflightState::Matching, Some(vm.id))
                    .await
                    .map_err(lifecycle_error)?;
                vm
            }
            Err(f) => {
                self.report_error(
                    request_id,
                    client_ip,
                    user_agent,
                    user_id,
                    api_key_id,
                    &f.err,
                    &FailCtx::pre_candidates(f.vm_id),
                    &facts,
                    None,
                )
                .await?;
                return Err(f.err);
            }
        };
        // LUTETIUM_V2 D2:同上(images 路径非流式,permit 出函数即释放)。
        // HYDRARGYUM_V1 D8(令① / 审计 V-011):余额闸上界改**按请求尺寸**估算,
        // 不再恒一个缺省补全上界(与请求无关 ⇒ 大图估算不足;POLONIUM_V1 D8b 起
        // 该上界只喂只读余额闸,不再冻任何资金)。
        let hold_hint = images_completion_bound(request, WALLET_GATE_DEFAULT_COMPLETION_TOKENS);
        let capacity_generation = self.inflight.capacity.generation();
        let (briefing, route_rows, target_rows, rt_img) = tokio::join!(
            self.resolve_billing(user_id, &vm, request_id, Some(hold_hint)),
            virtual_models::list_routes(&self.pool, vm.id),
            route_targets::invocation_targets(&self.pool, vm.id),
            self.routing_runtime(),
        );
        let briefing = match briefing {
            Ok(b) => b,
            Err(ge) => {
                self.report_error(
                    request_id,
                    client_ip,
                    user_agent,
                    user_id,
                    api_key_id,
                    &ge,
                    &FailCtx::pre_candidates(Some(vm.id)),
                    &facts,
                    Some(&vm),
                )
                .await?;
                return Err(ge);
            }
        };
        let rates = briefing.rates;

        // 3. 尝试序列(策略同 chat),逐候选过滤驱动能力与原生协议
        let routes = route_rows?;
        let mut targets = target_rows?;
        let capacity_snapshot = self.gateway_settings.load_full();
        let capacity_deadline = tokio::time::Instant::now()
            + Duration::from_millis(capacity_snapshot.capacity_queue_wait_ms as u64);
        let model_permit = Some(
            match ModelCapacityPermit::acquire_observed(
                self.inflight.clone(),
                vm.id,
                targets.capacity_limit()?,
                Duration::from_millis(capacity_snapshot.capacity_queue_wait_ms as u64),
                capacity_snapshot.capacity_queue_max_waiters as usize,
                capacity_generation,
            )
            .await
            {
                Ok(permit) => permit,
                Err(_) => {
                    let error = GatewayError::provider_capacity_exhausted();
                    self.report_error(
                        request_id,
                        client_ip,
                        user_agent,
                        user_id,
                        api_key_id,
                        &error,
                        &FailCtx::pre_candidates(Some(vm.id)),
                        &facts,
                        Some(&vm),
                    )
                    .await?;
                    return Err(error);
                }
            },
        );
        if model_permit
            .as_ref()
            .is_some_and(ModelCapacityPermit::was_queued)
        {
            targets = route_targets::invocation_targets(&self.pool, vm.id).await?;
        }
        let mut capacity_changed = self.inflight.capacity.subscribe_availability();
        let mut capacity_waiter = None;
        // PRASEODYMIUM_V1 D1:images 链同 chat —— 注册表判定单点。
        let route_kind_img = self.resolve_route_kind(&vm).await;
        let order = self.order_routable_by_kind(
            &route_kind_img,
            vm.id,
            &routes.iter().map(route_leg_of).collect::<Vec<_>>(),
            &vm.price_book(),
            &targets,
            Some(user_id),
        );
        let conversion = self.gateway_settings.load().protocol_conversion_enabled;
        let mut had_candidate = false;
        let mut last_err: Option<GatewayError> = None;
        // CADMIUM_V1 R4(AC-05):同推理链 —— 终臂透传上游错误时带走那条腿的身份。
        let mut last_leg: Option<LegRef> = None;
        // CADMIUM_V1 R4(V-013):本次请求**实际尝试过**的候选腿,随失败行落库。
        // 旧形态每请求只留「最终跳」一行 ⇒ 上游抖动与路由选错腿在数据上不可区分。
        // CADMIUM_V1 R5(V144):与 chat 链同构的冷却让位(判据单源,零第二份规则)。
        let mut pending: VecDeque<RouteLeg> = order.into_iter().collect();
        let mut yielded: Vec<i64> = Vec::new();
        // UNBITRIUM_V1 D4:重撮合上限(images 链同 chat 链同尺)。
        let rematch_max = self.gateway_settings.load().rematch_max_attempts;
        let mut attempts_consumed: i64 = 0;
        // UNQUADHEXIUM_V1 A-T2:上游请求每请求一次深克隆;尝试循环内仅差量改写。
        let mut upstream_req = request.clone();
        'capacity_image_routes: loop {
            let mut capacity_blocked = false;
            let mut blocked_routes = VecDeque::new();
            'image_routes: while let Some(route) = pending.pop_front() {
                let route_id = route.id;
                let Some(pm) = targets.models.get(&route.physical_model_id) else {
                    continue;
                };
                if pm.is_active == 0 {
                    continue;
                }
                if targets.blocked_models.contains(&pm.id) {
                    continue;
                }
                let Some(channel) = targets.channels.get(&pm.channel_id) else {
                    continue;
                };
                // C5 ghost-audit 收口(WO-111 G14,令㉒):服役闸与目录同尺(实例行存在性)。
                // UNBIOCTIUM 令⑨⑫⑬:实例开放性可见性闸摘除(与 chat 链同判)。
                if !targets.instances.contains_key(&channel.id) {
                    continue;
                }
                if !channel.is_active() {
                    continue;
                }
                if cooldown_secs > 0
                    && !yielded.contains(&route_id)
                    && self
                        .leg_health
                        .is_cooling(LegHealth::key(channel.id, None, None))
                {
                    yielded.push(route_id);
                    pending.push_back(route);
                    continue 'image_routes;
                }
                // RADON_V1 D4:images 路径同 chat 路径口径(按实例驱动解析)。
                let driver = match self.channel_driver(channel).await {
                    Ok(d) => d,
                    Err(e) => {
                        self.metrics.record_upstream_error();
                        last_err = Some(e);
                        had_candidate = true;
                        continue;
                    }
                };
                // NOVA_V1 D4:原生协议门禁(images 入口方言 = openai-completions;
                // 模型协议集 = 驱动声明集 ∩ 连接协议集,同 chat 路径口径)
                let narrowing = channel.protocols_set();
                let effective =
                    crate::api::protocols::effective_protocols(driver.manifest(), &narrowing);
                let egress = if conversion {
                    effective.first().copied()
                } else {
                    effective.iter().copied().find(|p| *p == ingress)
                };
                let Some(egress) = egress else {
                    continue;
                };
                let attempts = self.live_attempts(
                    match self
                        .resolve_channel_attempts(
                            channel,
                            egress,
                            user_agent,
                            &targets,
                            Some(user_id),
                        )
                        .await
                    {
                        Ok(a) => a,
                        Err(e) => {
                            self.metrics.record_upstream_error();
                            last_leg = Some(LegRef {
                                physical_model_id: pm.id,
                                channel_id: channel.id,
                                credential_id: None,
                            });
                            last_err = Some(e);
                            continue;
                        }
                    },
                    channel.id,
                    cooldown_secs,
                    Some(&rt_img.params),
                );
                had_candidate = true;
                let physical = pm.to_domain(driver.name());
                // CADMIUM_V1 R9b(V-011 / AC-17)立面 + YTTRIUM_V1 D1.7(ROUTING P6
                // 收编):游标计费在**实际尝试落点** —— 本地过滤器全部通过、凭据序列
                // 就绪、**闸获取成功之后**(闸读取/排队失败分支不再空耗权重)、路由
                // 真正发起出站尝试之前才记一次轮转;计划期(select_order)纯 peek:
                // 尝试了谁,谁的一票才入账。
                let mut route_charged = false;
                for attempt in attempts {
                    // UNBITRIUM_V1 D4(业主令⑦⑩):单请求尝试总数上限 —— 达到即停,
                    // 落到耗尽终态(503 no_available_upstream / 客户端错如实)。
                    if attempts_consumed >= rematch_max {
                        break 'image_routes;
                    }
                    let mut capacity_permit = match self.acquire_capacity(route.id, &attempt) {
                        Ok(permit) => permit,
                        Err(error) => {
                            if error.error.code.as_deref() == Some("provider_capacity_exhausted") {
                                capacity_blocked = true;
                                if !blocked_routes
                                    .iter()
                                    .any(|blocked: &RouteLeg| blocked.id == route.id)
                                {
                                    blocked_routes.push_back(route);
                                }
                            }
                            if last_err.is_none()
                                || last_err.as_ref().is_some_and(|e| {
                                    matches!(
                                        e.error.code.as_deref(),
                                        Some(
                                            "provider_capacity_exhausted"
                                                | "provider_credential_cooling"
                                        )
                                    )
                                })
                            {
                                last_err = Some(error);
                            }
                            continue;
                        }
                    };
                    capacity_waiter.take();
                    attempts_consumed += 1;
                    if !route_charged {
                        self.rotation.charge(vm.id, route.id);
                        route_charged = true;
                    }
                    // CADMIUM_V1 R4:失败行归因用 —— 物理模型 / 渠道 / 本次取用的凭据
                    let leg = LegRef {
                        physical_model_id: pm.id,
                        channel_id: channel.id,
                        credential_id: attempt.credential_id,
                    };
                    // MOSCOVIUM_V1 D1:本尝试身份(轨迹/呈现两用)。
                    let who = AttemptRef {
                        physical_model_id: pm.id,
                        channel_id: channel.id,
                        endpoint_id: attempt.endpoint_id,
                        credential_id: attempt.credential_id,
                        producer_user_id: attempt.owner_user_id.clone(),
                        // UNTRITRIUM 批3R(Q7):images 腿非流式(gemini 出口不可达)。
                        upstream_path: egress_upstream_path(
                            &attempt.credential.base_url,
                            egress,
                            EgressOp::Images,
                            &physical.name,
                            false,
                        ),
                    };
                    // RECTIFY_V1 D4:wire 锚 = vendor_model_id(A-T2 差量改写;
                    // 深载荷由每请求单次克隆共享)
                    upstream_req.model = physical.name.clone();

                    // HYDRARGYUM_V1 D4(L-14):images 链**无 `max_tokens` 轴**
                    // (`ImagesGenerationRequest` 不含该字段)⇒ 驱动的协议收敛对本链
                    // 结构性不适用,故此处不发射收敛事件(不写噪声)。
                    let start = Instant::now();
                    self.ensure_balance_gate(
                        user_id,
                        request_id,
                        Some(hold_hint),
                        &vm,
                        who.producer_user_id.as_deref(),
                        &mut balance_gate_done,
                    )
                    .await?;
                    // MOSCOVIUM_V1 D1:尝试开站(请求中;当前上游身份挂呈现位)。
                    // WO-150 T1(业主令②③):冻结随腿落位(own 腿免冻)。
                    self.attempt_hold(
                        user_id,
                        request_id,
                        who.producer_user_id.as_deref(),
                        Some(hold_hint),
                        &vm,
                    )
                    .await?;
                    self.live_attempt_begin(request_id, who.clone()).await?;
                    match driver
                        .generate_images(
                            &attempt.credential,
                            &physical,
                            &upstream_req,
                            egress,
                            &policy,
                        )
                        .await
                        // UNBITRIUM_V1 D4(业主令⑤):200-空图 ≠ 成功(换腿判据同 chat)。
                        .and_then(|resp| {
                            validate_images_semantics(&resp)?;
                            Ok(resp)
                        }) {
                        Ok(resp) => {
                            capacity_permit.finish(false);
                            // MOSCOVIUM_V1 D1:尝试收站(成功承接)+ 结算中。
                            self.live_attempt_end(
                                request_id,
                                who.clone(),
                                true,
                                resp.upstream_status.map(i64::from),
                                Some(200),
                                None,
                                None,
                                None,
                                start,
                            )
                            .await?;
                            self.reporter
                                .transition(request_id, InflightState::Settling, None)
                                .await
                                .map_err(lifecycle_error)?;
                            // MOSCOVIUM_V1 D2:收站取回轨迹(随行落 call_matches)。
                            let live_trail = Vec::new();
                            let latency_ms = start.elapsed().as_millis() as i64;
                            // YTTRIUM_V1 D1.3(V231):成功腿 = 三层键闭合(探测成功
                            // → Closed;streak 清零;无记忆 = 零写放大)。
                            let (prompt, completion) = resp
                                .usage
                                .map(|u| (u.prompt_tokens, u.completion_tokens))
                                .unwrap_or((0, 0));
                            // CALIBER_V1 D6:images 端点按 token 计费(统一公式);
                            // 经典上游无 usage → cost 0(免费语义)。
                            // TOPAZ_V1 D1:双层计费(应付/实付)
                            let metering = hermes_router_commerce::billing::TokenMetering {
                                prompt: i64::from(prompt),
                                completion: i64::from(completion),
                                cached: 0,
                                cache_write: 0,
                                cache_write_1h: 0,
                            };
                            let book = vm.price_book();
                            let quote =
                                hermes_router_commerce::billing::quote_micros(&metering, &book);
                            // FLEROVIUM D3(令②④):生产者 = 凭证提交者;有身份即记录生产腿
                            // (零营收仍记录供给事实,不再以 quote>0 作为身份前提)。
                            let producer = attempt.owner_user_id.as_ref().map(|uid| ProducerLeg {
                                user_id: uid.clone(),
                                list_micros: quote.list_micros,
                                multiplier_ppm: book.purchase_multiplier_ppm,
                                quote_micros: quote.purchase_micros,
                            });
                            // POLONIUM_V1 D8b(令⑥):结算 = 按实际用量单次扣款 + usage 流水
                            // (幂等锚 = request_id;重放返回既有金额,不再扣款)
                            // LAWRENCIUM_V1 D6(令⑩):payer 由档位决定(free/test = 平台代付)
                            let payer = settlement_payer(&vm);
                            let payee = settlement_payee(producer.as_ref());
                            let settle_outcome = None;
                            let snap = settlement_snapshot(
                                payer,
                                payee,
                                quote.sale_micros,
                                settle_outcome.as_ref(),
                            );
                            // YTTRIUM_V1 D1.3(V231):成功腿 = 三层键闭合。
                            self.record_leg_success(
                                channel.id,
                                Some(pm.id),
                                attempt.endpoint_id,
                                attempt.credential_id,
                                Some(&rt_img.params),
                            );
                            self.reporter
                                .finalize(UsageRecord {
                                    request_id: request_id.to_string(),
                                    user_id: user_id.to_string(),
                                    credential_ownership: if producer
                                        .as_ref()
                                        .is_some_and(|p| p.user_id == user_id)
                                    {
                                        hermes_router_usage_sqlite::CredentialOwnership::Own
                                    } else {
                                        hermes_router_usage_sqlite::CredentialOwnership::Other
                                    },
                                    api_key_id,
                                    virtual_model_id: Some(vm.id),
                                    physical_model_id: Some(pm.id),
                                    channel_id: Some(channel.id),
                                    credential_id: attempt.credential_id,
                                    prompt_tokens: prompt as i64,
                                    completion_tokens: completion as i64,
                                    total_tokens: (prompt + completion) as i64,
                                    // images 上游无缓存命中口径
                                    cached_tokens: 0,
                                    cache_write_tokens: 0,
                                    cache_write_1h_tokens: 0,
                                    reasoning_tokens: 0,
                                    list_micros: quote.list_micros,
                                    sale_quote_micros: quote.sale_micros,
                                    sale_multiplier_ppm: book.sale_multiplier_ppm,
                                    purchase_multiplier_ppm: book.purchase_multiplier_ppm,
                                    // T3:own 调用零账务腿。
                                    production: if producer
                                        .as_ref()
                                        .is_some_and(|p| p.user_id == user_id)
                                    {
                                        None
                                    } else {
                                        producer.as_ref().map(|p| {
                                            crate::router::record::ProductionRecord {
                                                user_id: p.user_id.clone(),
                                                list_micros: p.list_micros,
                                                multiplier_ppm: p.multiplier_ppm,
                                                quote_micros: p.quote_micros,
                                            }
                                        })
                                    },
                                    payer_kind: snap.payer_kind,
                                    payee_kind: snap.payee_kind,
                                    settlement_status: snap.settlement_status,
                                    price_version_id: vm.price_version_id,
                                    billing_mode: vm.billing_rates().pricing_mode.as_str(),
                                    rate_input_micros: rates.input_per_mtok,
                                    rate_output_micros: rates.output_per_mtok,
                                    rate_cache_read_micros: rates.cache_per_mtok,
                                    rate_cache_write_micros: rates.cache_write_per_mtok,
                                    conversion_json: None,
                                    latency_ms: Some(latency_ms),
                                    // HORIZON_V1 D11 / V-6:images 路径无首 Token 语义 → 恒 NULL(禁 0)
                                    ttft_ms: None,
                                    duration_ms: Some(admitted.elapsed().as_millis() as i64),
                                    status: UsageStatus::Success,
                                    http_status: Some(200), // BARIUM_V1 D2(TG09):网关响应码 200(落定码语义,TERMS §25)
                                    error_message: None,
                                    // CADMIUM_V1 R4:成功行无失败归因可言(五列 NULL 单点形态)
                                    error_code: None,
                                    error_source: None,
                                    upstream_status: resp.upstream_status.map(i64::from),
                                    // GERMANIUM_V1 D1:图片行同样是使用记录(同维补齐)。
                                    user_agent: user_agent.to_string(),
                                    upstream_request_id: resp.upstream_request_id.clone(),
                                    // SELENIUM_V1 D5(V177):三伴随(images 恒非流式/无推理档)
                                    request_path: facts.path.to_string(),
                                    stream: Some(0),
                                    reasoning_effort: None,
                                    // D9:images 链无估算档(上游无 usage = 免费/0 成本语义)
                                    usage_estimated: i64::from(resp.usage.is_none()),
                                    bill_estimated: self
                                        .gateway_settings
                                        .load()
                                        .billing_bill_estimated_usage
                                        == 1,
                                    client_ip: client_ip.to_string(),
                                    // HYDRARGYUM_V1 D7b(令③):成功行无上游错误原文(不伪造)
                                    upstream_detail: None,
                                    // WO-149 T4(业主令③):真实流量两列(下行 = 实收信封实测)
                                    upstream_bytes: facts.request_bytes,
                                    downstream_bytes: serde_json::to_vec(&resp.envelope)
                                        .map_or(0, |b| b.len() as i64),
                                    // MOSCOVIUM_V1 D2(令①):撮合轨迹随行(收站取回)。
                                    video_task: None,
                                    matches: live_trail,
                                    upstream_path: None,
                                    created_at: hermes_core_primitives::time::now_epoch(),
                                })
                                .await
                                .map_err(lifecycle_error)?;
                            return Ok(resp.envelope);
                        }
                        Err(e) => {
                            self.metrics.record_upstream_error();
                            // VERTEX_V1 D1:驱动声明「本协议腿无生图端点」(如 custom
                            // 的 anthropic 腿)→ 候选出局,继续下一候选;全部出局时
                            // 收敛为 502 model_no_image_route(平台配置归因)。
                            if matches!(e, DriverError::Unsupported(_)) {
                                continue;
                            }
                            // UNBITRIUM_V1 D4:空图重撮合吃开关(images 无流式形态)。
                            let empty_hit = is_empty_success_driver_error(&e);
                            let mut ge = map_driver_error(e, driver.manifest().error_signals);
                            if empty_hit && !self.gateway_settings.load().rematch_on_empty {
                                ge = ge.with_no_rematch();
                            }
                            // PRASEODYMIUM_V1 D6:DB 规则表一线改写(images 链)。
                            let rule_hit_img =
                                match_error_rule(&rt_img, &ge, &rt_img.rules).map(|r| {
                                    apply_rule_class(&mut ge, r);
                                    r.id
                                });
                            if let Some(rid) = rule_hit_img {
                                // NEPTUNIUM_V1 D10c:命中入进程内聚合(零 spawn / 零写窗口)。
                                crate::db::routing_policies::record_error_rule_hit(rid);
                            }
                            // MOSCOVIUM_V1 D1:尝试收站(失败;归因三件随行)。
                            Self::finish_capacity(&mut capacity_permit, &ge);
                            let (up_status, gw_status, fclass, client_msg, detail) =
                                Self::live_failure_of(&ge);
                            self.live_attempt_end(
                                request_id,
                                who.clone(),
                                false,
                                up_status,
                                gw_status,
                                fclass,
                                client_msg,
                                detail,
                                start,
                            )
                            .await?;
                            // 4xx 客户端错误不 failover,直接透传并记错误日志
                            if !should_advance(&ge) {
                                self.report_error(
                                    request_id,
                                    client_ip,
                                    user_agent,
                                    user_id,
                                    api_key_id,
                                    &ge,
                                    &FailCtx::at_leg(
                                        vm.id,
                                        leg,
                                        admitted.elapsed().as_millis() as i64,
                                        Some(start.elapsed().as_millis() as i64),
                                    ),
                                    &facts,
                                    Some(&vm),
                                )
                                .await?;
                                return Err(ge);
                            }
                            tracing::warn!(
                                physical_model_id = pm.id,
                                channel_id = channel.id,
                                error = %ge.error,
                                "image candidate failed, trying next endpoint/route"
                            );
                            // CADMIUM_V1 R5(V144):容量/凭据/配额/传输类失败 → 降级这条腿一段时间
                            // (PRASEODYMIUM_V1 D3:v2 开 = 参数化公式,关 = 旧公式直通)
                            self.maybe_demote_with_params(
                                &ge,
                                &rt_img,
                                vm.id,
                                channel.id,
                                Some(pm.id),
                                attempt.endpoint_id,
                                attempt.credential_id,
                                cooldown_secs,
                            )
                            .await;
                            // PRASEODYMIUM_V1 D5:images 链同 chat —— 429 细分归因 → 账号窗
                            if let Some(win) = self
                                .maybe_demote_account(
                                    &ge,
                                    &rt_img,
                                    channel.id,
                                    attempt.account_key.as_deref(),
                                    attempt.credential_id,
                                    cooldown_secs,
                                    driver.manifest().error_signals,
                                )
                                .await
                            {
                                self.emit_decision(DecisionKey {
                                    request_id: request_id.to_string(),
                                    vm_id: Some(vm.id),
                                    layer: DecisionLayer::Attempt,
                                    route_id: Some(route.id),
                                    channel_id: Some(channel.id),
                                    endpoint_id: attempt.endpoint_id,
                                    credential_id: attempt.credential_id,
                                    action: DecisionAction::Demote,
                                    failure_class: Some("quota".to_string()),
                                    rule_id: rule_hit_img,
                                    detail: Some(win.to_string()),
                                    elapsed_ms: Some(start.elapsed().as_millis() as i64),
                                })
                                .await;
                            }
                            last_leg = Some(leg);
                            last_err = Some(ge);
                            continue;
                        }
                    }
                }
            }

            if capacity_blocked && tokio::time::Instant::now() < capacity_deadline {
                // 业主令③：所有候选通道均因容量被拒 = 真实排队中。
                self.reporter
                    .transition(request_id, InflightState::Queued, None)
                    .await
                    .map_err(lifecycle_error)?;
                if capacity_waiter.is_none() {
                    match model_permit
                        .as_ref()
                        .expect("model slot retained while selecting candidates")
                        .reserve_waiter(capacity_snapshot.capacity_queue_max_waiters as usize)
                    {
                        Ok(waiter) => capacity_waiter = Some(waiter),
                        Err(_) => {
                            last_err = Some(GatewayError::provider_capacity_exhausted());
                            break 'capacity_image_routes;
                        }
                    }
                }
                if !tokio::time::timeout_at(capacity_deadline, capacity_changed.changed())
                    .await
                    .is_ok_and(|result| result.is_ok())
                {
                    last_err = Some(GatewayError::provider_capacity_exhausted());
                    break 'capacity_image_routes;
                }
                targets = route_targets::invocation_targets(&self.pool, vm.id).await?;
                self.reporter
                    .transition(request_id, InflightState::Requesting, None)
                    .await
                    .map_err(lifecycle_error)?;
                pending = blocked_routes;
                continue 'capacity_image_routes;
            }
            break 'capacity_image_routes;
        }

        // 无任何客观合格候选 → 502 `model_no_image_route`(平台配置归因,
        // VERTEX D1:不再有「模型未声明 image」这一层本地预判);
        // 有候选但全部上游失败 → 最后一个上游错误(透传)
        let e = match (had_candidate, last_err) {
            (false, _) => GatewayError::new(
                axum::http::StatusCode::BAD_GATEWAY,
                openai::ApiError::new(
                    "No eligible upstream route is available for the image endpoint on this \
                     platform model; ask your administrator to check routing and provider legs"
                        .to_string(),
                    openai::ERROR_TYPE_SERVER,
                )
                .with_code("model_no_image_route"),
            ),
            // UNBITRIUM_V1 D4:耗尽终态 = 网关自有 503(客户端错保持)。
            (true, Some(e)) => e,
            // VELUM_V1 D4(VE-04):平台配置缺陷,与「上游坏了」不同结论
            (true, None) => GatewayError::service_unavailable(
                "No available upstream is able to serve this request right now.",
            )
            .with_code("no_available_upstream"),
        };
        self.report_error(
            request_id,
            client_ip,
            user_agent,
            user_id,
            api_key_id,
            &e,
            &terminal_ctx(vm.id, admitted.elapsed().as_millis() as i64, last_leg),
            &facts,
            Some(&vm),
        )
        .await?;
        Err(e)
    }
}

/// 图像生成的补全 token 上界估算(HYDRARGYUM_V1 D8 / 第七十次业主令① / 审计 V-011)。
///
/// 为什么不是「恒缺省键」:旧形态对 `256x256` 与 `2048x2048` 用同一个数 ——
/// 大图**估算不足**(实扣可能超过估算 = 欠额),而按次计价的模型由
/// `billing::cost_micros` 的 per-request 分支定价(与本估算无关),故本估算只对
/// **按 token 计价**的图像模型生效。
///
/// POLONIUM_V1 D8b(令⑥):该上界现只喂**只读余额闸**(`gate_balance`),
/// 不再冻结任何资金 —— 估算偏差的代价从「欠冻/多冻」变为「402 误拒 / 欠额」。
///
/// 判据 = `n`(缺省 1,官方域 1..=10)× 面积 ÷ `PIXELS_PER_OUTPUT_TOKEN`,
/// 并钳到 `[缺省键, 缺省键 × 16]`:
/// * 地板 = 缺省键 ⇒ **零回归**(旧形态的估算量仍是下界,不会因改判而少估);
/// * 顶 = 缺省键 × 16 ⇒ 畸形 `size` 不得把闸门放大成 DoS 面(上游体与客户端参数
///   都是不可信输入)。
///
/// `size` 缺省/不可解析(如 `auto`)= **不猜**,回落缺省键。
pub(crate) fn images_completion_bound(
    request: &ImagesGenerationRequest,
    default_bound: i64,
) -> u32 {
    /// 每枚输出 token 对应的像素量(≈1024 px/token;1024×1024 图 ≈ 1024 token)。
    /// 这是**估算上界的量级锚**,不是计价口径 —— 计价永远走 `billing::cost_micros` 单点。
    const PIXELS_PER_OUTPUT_TOKEN: i64 = 1_024;
    let n = i64::from(request.n.unwrap_or(1).clamp(1, 10));
    let floor = default_bound.max(1);
    let Some(pixels) = request.size.as_deref().and_then(parse_image_size_pixels) else {
        return u32::try_from(floor).unwrap_or(u32::MAX);
    };
    let est = n.saturating_mul(pixels) / PIXELS_PER_OUTPUT_TOKEN;
    u32::try_from(est.clamp(floor, floor.saturating_mul(16))).unwrap_or(u32::MAX)
}

/// `"1024x1024"` → 像素数(大小写与空白宽容;非 `WxH` 正整数形态 = None)。
pub(crate) fn parse_image_size_pixels(size: &str) -> Option<i64> {
    let (w, h) = size.trim().split_once(['x', 'X'])?;
    let w: i64 = w.trim().parse().ok()?;
    let h: i64 = h.trim().parse().ok()?;
    (w > 0 && h > 0).then(|| w.saturating_mul(h))
}

/// UNBITRIUM_V1 D4(业主令⑤):图像 200-空响应语义校验。
/// `data` 缺席/空数组/全空项(url 与 b64_json 均缺)= 空成功 ⇒ ParseResponse 换腿。
pub(crate) fn validate_images_semantics(resp: &UnifiedImagesResponse) -> Result<(), DriverError> {
    let ok = resp
        .envelope
        .get("data")
        .and_then(Value::as_array)
        .is_some_and(|items| {
            !items.is_empty()
                && items.iter().any(|it| {
                    it.get("url")
                        .and_then(Value::as_str)
                        .is_some_and(|s| !s.trim().is_empty())
                        || it
                            .get("b64_json")
                            .and_then(Value::as_str)
                            .is_some_and(|s| !s.trim().is_empty())
                })
        });
    if ok {
        return Ok(());
    }
    Err(DriverError::ParseResponse(
        "upstream returned a 2xx images response with no data items (empty success)".into(),
    ))
}
