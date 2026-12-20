//! 虚拟模型 embeddings 调用链（UNQUADHEXIUM_V1 A-T1 自 invoker.rs 拆分）：
//! `invoke_embeddings` 与其受理执行体。逐字搬运，语义零变化。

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
    settlement_payee, settlement_payer, settlement_snapshot, DecisionKey, ModelInvoker, ProducerLeg,
};
use crate::router::record::{
    DecisionAction, DecisionLayer, FailCtx, LegRef, RequestFacts, UsageRecord, UsageStatus,
};
use hermes_core_drivers::wire::UnifiedEmbeddingsResponse;
use hermes_core_drivers::{DriverError, EgressOp, Protocol};
use hermes_core_routing::capacity::ModelCapacityPermit;
use hermes_core_routing::{LegHealth, RouteLeg};
use hermes_router_platform::error::{self as openai};

impl ModelInvoker {
    /// MENDELEVIUM_V1 D8(MD-G4 / 令⑪「主流 REST API」):Embeddings 腿
    /// (`POST /v1/embeddings`)。与 images 腿同构:授权 → 只读余额闸 → 路由/
    /// 凭据尝试序列 → 驱动透传 → token 统一计费(usage.prompt_tokens;无 usage
    /// = 0 成本语义) → 强制落账;候选全 Unsupported ⇒ 502
    /// `model_no_embedding_route`(平台配置归因,不冒充上游故障)。
    #[allow(clippy::too_many_arguments)]
    pub async fn invoke_embeddings(
        &self,
        user_id: &str,
        client_ip: &str,
        user_agent: &str,
        request_path: &'static str,
        api_key_id: Option<i64>,
        virtual_model_name: &str,
        body: &Value,
        request_id: &str,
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
                    // WO-149 T4:上行流量事实(请求体字节;受理点一次捕获)
                    request_bytes: serde_json::to_vec(body).map_or(0, |b| b.len() as i64),
                },
                self.invoke_embeddings_accepted(
                    user_id,
                    client_ip,
                    user_agent,
                    request_path,
                    api_key_id,
                    virtual_model_name,
                    body,
                    request_id,
                ),
            )
            .await?;
        drop(owner);
        Ok(value)
    }
    #[allow(clippy::too_many_arguments)]
    async fn invoke_embeddings_accepted(
        &self,
        user_id: &str,
        client_ip: &str,
        user_agent: &str,
        request_path: &'static str,
        api_key_id: Option<i64>,
        virtual_model_name: &str,
        body: &Value,
        request_id: &str,
    ) -> Result<Value, GatewayError> {
        let admitted = Instant::now();
        // 业主令②③：余额闸延迟到首次非 own 出站前。
        let mut balance_gate_done = false;
        // MOSCOVIUM_V1 D1(令②):受理入册(排队中;embeddings 腿恒非流式)。
        let facts = RequestFacts {
            path: request_path,
            stream: false,
            reasoning_effort: None,
            // WO-149 T4:上行流量事实(请求体字节;受理点一次捕获)
            request_bytes: serde_json::to_vec(body).map_or(0, |b| b.len() as i64),
        };
        let policy = self.outbound_policy().await;
        let cooldown_secs = self.gateway_settings.load().leg_cooldown_secs;
        // 1. 授权(与 chat/images 同门:目录开放,零订阅前置)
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
        // 2. 只读余额闸(embeddings 无补全轴 ⇒ 上界 0;不冻结资金)
        let capacity_generation = self.inflight.capacity.generation();
        let (briefing, route_rows, target_rows, rt) = tokio::join!(
            self.resolve_billing(user_id, &vm, request_id, Some(0)),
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

        // 3. 尝试序列(策略同 chat/images)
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
        let route_kind = self.resolve_route_kind(&vm).await;
        let order = self.order_routable_by_kind(
            &route_kind,
            vm.id,
            &routes.iter().map(route_leg_of).collect::<Vec<_>>(),
            &vm.price_book(),
            &targets,
            Some(user_id),
        );
        let conversion = self.gateway_settings.load().protocol_conversion_enabled;
        let mut had_candidate = false;
        let mut last_err: Option<GatewayError> = None;
        let mut last_leg: Option<LegRef> = None;
        let mut pending: VecDeque<RouteLeg> = order.into_iter().collect();
        let mut yielded: Vec<i64> = Vec::new();
        // UNBITRIUM_V1 D4:重撮合上限(embeddings 链同 chat 链同尺)。
        let rematch_max = self.gateway_settings.load().rematch_max_attempts;
        let mut attempts_consumed: i64 = 0;
        'capacity_embedding_routes: loop {
            let mut capacity_blocked = false;
            let mut blocked_routes = VecDeque::new();
            'embedding_routes: while let Some(route) = pending.pop_front() {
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
                    continue 'embedding_routes;
                }
                let driver = match self.channel_driver(channel).await {
                    Ok(d) => d,
                    Err(e) => {
                        self.metrics.record_upstream_error();
                        last_err = Some(e);
                        had_candidate = true;
                        continue;
                    }
                };
                // 原生协议门禁:embeddings 入口方言 = openai-completions
                // (转换启用态取有效集首项;原生态要求有效集含该方言)
                let narrowing = channel.protocols_set();
                let effective =
                    crate::api::protocols::effective_protocols(driver.manifest(), &narrowing);
                let egress = if conversion {
                    effective.first().copied()
                } else {
                    effective
                        .iter()
                        .copied()
                        .find(|p| *p == Protocol::OpenAiCompletions)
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
                    Some(&rt.params),
                );
                had_candidate = true;
                let physical = pm.to_domain(driver.name());
                let mut route_charged = false;
                for attempt in attempts {
                    // UNBITRIUM_V1 D4(业主令⑦⑩):单请求尝试总数上限 —— 达到即停,
                    // 落到耗尽终态(503 no_available_upstream / 客户端错如实)。
                    if attempts_consumed >= rematch_max {
                        break 'embedding_routes;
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
                        // UNTRITRIUM 批3R(Q7):embeddings 腿非流式且仅 completions
                        // 出口可达(support 分发闭集)。
                        upstream_path: egress_upstream_path(
                            &attempt.credential.base_url,
                            egress,
                            EgressOp::Embeddings,
                            &physical.name,
                            false,
                        ),
                    };
                    let start = Instant::now();
                    self.ensure_balance_gate(
                        user_id,
                        request_id,
                        Some(0),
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
                        Some(0),
                        &vm,
                    )
                    .await?;
                    self.live_attempt_begin(request_id, who.clone()).await?;
                    match driver
                        .embed(&attempt.credential, &physical, body, egress, &policy)
                        .await
                        // UNBITRIUM_V1 D4(业主令⑤):200-空向量 ≠ 成功(换腿判据同 chat)。
                        .and_then(|resp| {
                            validate_embeddings_semantics(&resp)?;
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
                            let prompt = resp.usage.map_or(0, |u| u.prompt_tokens);
                            let metering = hermes_router_commerce::billing::TokenMetering {
                                prompt: i64::from(prompt),
                                completion: 0,
                                cached: 0,
                                cache_write: 0,
                                cache_write_1h: 0,
                            };
                            let book = vm.price_book();
                            let quote =
                                hermes_router_commerce::billing::quote_micros(&metering, &book);
                            // FLEROVIUM D3:生产者 = 凭证提交者;有身份即记录生产腿
                            let producer = attempt.owner_user_id.as_ref().map(|uid| ProducerLeg {
                                user_id: uid.clone(),
                                list_micros: quote.list_micros,
                                multiplier_ppm: book.purchase_multiplier_ppm,
                                quote_micros: quote.purchase_micros,
                            });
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
                            self.record_leg_success(
                                channel.id,
                                Some(pm.id),
                                attempt.endpoint_id,
                                attempt.credential_id,
                                Some(&rt.params),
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
                                    prompt_tokens: i64::from(prompt),
                                    completion_tokens: 0,
                                    total_tokens: i64::from(prompt),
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
                                    ttft_ms: None,
                                    duration_ms: Some(admitted.elapsed().as_millis() as i64),
                                    status: UsageStatus::Success,
                                    http_status: Some(200), // BARIUM_V1 D2(TG09):网关响应码 200(落定码语义,TERMS §25)
                                    error_message: None,
                                    error_code: None,
                                    error_source: None,
                                    upstream_status: resp.upstream_status.map(i64::from),
                                    user_agent: user_agent.to_string(),
                                    upstream_request_id: resp.upstream_request_id.clone(),
                                    request_path: facts.path.to_string(),
                                    stream: Some(0),
                                    reasoning_effort: None,
                                    // embeddings 无估算档(上游无 usage = 0 成本语义)
                                    usage_estimated: i64::from(resp.usage.is_none()),
                                    bill_estimated: self
                                        .gateway_settings
                                        .load()
                                        .billing_bill_estimated_usage
                                        == 1,
                                    client_ip: client_ip.to_string(),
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
                            // 驱动声明本协议腿无 embeddings 端点(custom/anthropic 腿等)
                            // ⇒ 候选出局;全出局 = 502 model_no_embedding_route。
                            if matches!(e, DriverError::Unsupported(_)) {
                                continue;
                            }
                            // UNBITRIUM_V1 D4:空向量重撮合吃开关。
                            let empty_hit = is_empty_success_driver_error(&e);
                            let mut ge = map_driver_error(e, driver.manifest().error_signals);
                            if empty_hit && !self.gateway_settings.load().rematch_on_empty {
                                ge = ge.with_no_rematch();
                            }
                            let rule_hit = match_error_rule(&rt, &ge, &rt.rules).map(|r| {
                                apply_rule_class(&mut ge, r);
                                r.id
                            });
                            if let Some(rid) = rule_hit {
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
                                "embedding candidate failed, trying next endpoint/route"
                            );
                            self.maybe_demote_with_params(
                                &ge,
                                &rt,
                                vm.id,
                                channel.id,
                                Some(pm.id),
                                attempt.endpoint_id,
                                attempt.credential_id,
                                cooldown_secs,
                            )
                            .await;
                            if let Some(win) = self
                                .maybe_demote_account(
                                    &ge,
                                    &rt,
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
                                    rule_id: rule_hit,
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
                            break 'capacity_embedding_routes;
                        }
                    }
                }
                if !tokio::time::timeout_at(capacity_deadline, capacity_changed.changed())
                    .await
                    .is_ok_and(|result| result.is_ok())
                {
                    last_err = Some(GatewayError::provider_capacity_exhausted());
                    break 'capacity_embedding_routes;
                }
                targets = route_targets::invocation_targets(&self.pool, vm.id).await?;
                self.reporter
                    .transition(request_id, InflightState::Requesting, None)
                    .await
                    .map_err(lifecycle_error)?;
                pending = blocked_routes;
                continue 'capacity_embedding_routes;
            }
            break 'capacity_embedding_routes;
        }

        let e = match (had_candidate, last_err) {
            (false, _) => GatewayError::new(
                axum::http::StatusCode::BAD_GATEWAY,
                openai::ApiError::new(
                    "No eligible upstream route is available for the embeddings endpoint on this \
                     platform model; ask your administrator to check routing and provider legs"
                        .to_string(),
                    openai::ERROR_TYPE_SERVER,
                )
                .with_code("model_no_embedding_route"),
            ),
            // UNBITRIUM_V1 D4:耗尽终态 = 网关自有 503(客户端错保持)。
            (true, Some(e)) => e,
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

/// UNBITRIUM_V1 D4(业主令⑤):向量 200-空响应语义校验。
/// `data` 缺席/空数组/任一项缺非空 `embedding` = 空成功 ⇒ ParseResponse 换腿。
pub(crate) fn validate_embeddings_semantics(
    resp: &UnifiedEmbeddingsResponse,
) -> Result<(), DriverError> {
    let ok = resp
        .envelope
        .get("data")
        .and_then(Value::as_array)
        .is_some_and(|items| {
            !items.is_empty()
                && items.iter().all(|it| {
                    it.get("embedding")
                        .and_then(Value::as_array)
                        .is_some_and(|e| !e.is_empty())
                })
        });
    if ok {
        return Ok(());
    }
    Err(DriverError::ParseResponse(
        "upstream returned a 2xx embeddings response with empty vectors (empty success)".into(),
    ))
}
