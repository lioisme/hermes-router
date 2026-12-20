//! Single-shot non-streaming media chains: OpenAI audio speech + video create.
//!
//! Speech and video share the same acceptance skeleton (authorize → billing →
//! route/credential attempts → driver call → usage record). Video additionally
//! persists the upstream task so polling/content are host-owned (driver is
//! stateless).

use crate::db::{route_targets, video_tasks, virtual_models};
use crate::router::inflight::{AttemptRef, InflightBegin, InflightState};
use crate::router::invoker::{
    settlement_payee, settlement_payer, settlement_snapshot, ModelInvoker, ProducerLeg,
};
use crate::router::record::{FailCtx, LegRef, RequestFacts, UsageRecord, UsageStatus};
use hermes_core_drivers::wire::{
    RawMediaRequest, RawMediaResponse, SpeechRequest, SpeechResponse, VideoContent,
    VideoCreateRequest, VideoTask, VideoTaskStatus,
};
use hermes_core_drivers::{DriverError, EgressOp, Protocol};
use hermes_core_routing::capacity::ModelCapacityPermit;
use hermes_router_platform::error::{self as openai, GatewayError};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

use super::session::{
    egress_upstream_path, lifecycle_error, map_driver_error, should_advance, terminal_ctx,
};

pub(crate) enum MediaCall<'a> {
    Speech(&'a SpeechRequest),
    Video(&'a VideoCreateRequest),
    /// RHENIUM_V1 T4.1:原样中继(转写/翻译/重排/图像编辑)。
    Raw {
        op: EgressOp,
        request: &'a RawMediaRequest,
    },
}

pub(crate) enum MediaOutcome {
    Speech(SpeechResponse),
    Video(VideoTask),
    Raw(RawMediaResponse),
}

impl ModelInvoker {
    /// POST /v1/audio/speech — billed per request (no token usage on the wire).
    #[allow(clippy::too_many_arguments)]
    pub async fn invoke_speech(
        &self,
        user_id: &str,
        client_ip: &str,
        user_agent: &str,
        request_path: &'static str,
        api_key_id: Option<i64>,
        virtual_model_name: &str,
        request: &SpeechRequest,
        request_id: &str,
    ) -> Result<SpeechResponse, GatewayError> {
        match self
            .invoke_media(
                user_id,
                client_ip,
                user_agent,
                request_path,
                api_key_id,
                virtual_model_name,
                MediaCall::Speech(request),
                request_id,
            )
            .await?
        {
            MediaOutcome::Speech(response) => Ok(response),
            MediaOutcome::Video(_) | MediaOutcome::Raw(_) => {
                unreachable!("speech chain returned another media kind")
            }
        }
    }

    /// POST /v1/videos — billed once at submit (owner decision, 2026-12-04).
    #[allow(clippy::too_many_arguments)]
    pub async fn invoke_video_create(
        &self,
        user_id: &str,
        client_ip: &str,
        user_agent: &str,
        request_path: &'static str,
        api_key_id: Option<i64>,
        virtual_model_name: &str,
        request: &VideoCreateRequest,
        request_id: &str,
    ) -> Result<VideoTask, GatewayError> {
        match self
            .invoke_media(
                user_id,
                client_ip,
                user_agent,
                request_path,
                api_key_id,
                virtual_model_name,
                MediaCall::Video(request),
                request_id,
            )
            .await?
        {
            MediaOutcome::Video(task) => Ok(task),
            MediaOutcome::Speech(_) | MediaOutcome::Raw(_) => {
                unreachable!("video chain returned another media kind")
            }
        }
    }

    /// RHENIUM_V1 T4.1:原样中继腿(转写/翻译/重排/图像编辑)。
    #[allow(clippy::too_many_arguments)]
    pub async fn invoke_raw_media(
        &self,
        user_id: &str,
        client_ip: &str,
        user_agent: &str,
        request_path: &'static str,
        api_key_id: Option<i64>,
        virtual_model_name: &str,
        op: EgressOp,
        request: &RawMediaRequest,
        request_id: &str,
    ) -> Result<RawMediaResponse, GatewayError> {
        match self
            .invoke_media(
                user_id,
                client_ip,
                user_agent,
                request_path,
                api_key_id,
                virtual_model_name,
                MediaCall::Raw { op, request },
                request_id,
            )
            .await?
        {
            MediaOutcome::Raw(response) => Ok(response),
            _ => unreachable!("raw media chain returned another media kind"),
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn invoke_media(
        &self,
        user_id: &str,
        client_ip: &str,
        user_agent: &str,
        request_path: &'static str,
        api_key_id: Option<i64>,
        virtual_model_name: &str,
        call: MediaCall<'_>,
        request_id: &str,
    ) -> Result<MediaOutcome, GatewayError> {
        let admitted_at = hermes_core_primitives::time::now_epoch();
        let request_bytes = match &call {
            MediaCall::Speech(request) => serde_json::to_vec(request).map_or(0, |b| b.len() as i64),
            MediaCall::Video(request) => serde_json::to_vec(request).map_or(0, |b| b.len() as i64),
            MediaCall::Raw { request, .. } => request.body.len() as i64,
        };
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
                    request_bytes,
                },
                self.invoke_media_accepted(
                    user_id,
                    client_ip,
                    user_agent,
                    request_path,
                    api_key_id,
                    virtual_model_name,
                    call,
                    request_id,
                ),
            )
            .await?;
        drop(owner);
        Ok(value)
    }

    #[allow(clippy::too_many_arguments)]
    async fn invoke_media_accepted(
        &self,
        user_id: &str,
        client_ip: &str,
        user_agent: &str,
        request_path: &'static str,
        api_key_id: Option<i64>,
        virtual_model_name: &str,
        call: MediaCall<'_>,
        request_id: &str,
    ) -> Result<MediaOutcome, GatewayError> {
        let admitted = Instant::now();
        // 业主令②③：余额闸延迟到首次非 own 出站前。
        let mut balance_gate_done = false;
        let facts = RequestFacts {
            path: request_path,
            stream: false,
            reasoning_effort: None,
            request_bytes: match &call {
                MediaCall::Speech(request) => {
                    serde_json::to_vec(request).map_or(0, |b| b.len() as i64)
                }
                MediaCall::Video(request) => {
                    serde_json::to_vec(request).map_or(0, |b| b.len() as i64)
                }
                MediaCall::Raw { request, .. } => request.body.len() as i64,
            },
        };
        let egress_op = match &call {
            MediaCall::Speech(_) => EgressOp::Speech,
            MediaCall::Video(_) => EgressOp::Video,
            MediaCall::Raw { op, .. } => *op,
        };
        let policy = self.outbound_policy().await;
        let cooldown_secs = self.gateway_settings.load().leg_cooldown_secs;

        let vm = match self.authorize(virtual_model_name, user_id).await {
            Ok(vm) => {
                self.reporter
                    .transition(request_id, InflightState::Matching, Some(vm.id))
                    .await
                    .map_err(lifecycle_error)?;
                vm
            }
            Err(failure) => {
                self.report_error(
                    request_id,
                    client_ip,
                    user_agent,
                    user_id,
                    api_key_id,
                    &failure.err,
                    &FailCtx::pre_candidates(failure.vm_id),
                    &facts,
                    None,
                )
                .await?;
                return Err(failure.err);
            }
        };

        let (briefing, route_rows, target_rows) = tokio::join!(
            self.resolve_billing(user_id, &vm, request_id, Some(0)),
            virtual_models::list_routes(&self.pool, vm.id),
            route_targets::invocation_targets(&self.pool, vm.id),
        );
        let briefing = match briefing {
            Ok(briefing) => briefing,
            Err(error) => {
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
        };
        let rates = briefing.rates;
        let routes = route_rows?;
        let mut targets = target_rows?;
        let capacity_snapshot = self.gateway_settings.load_full();
        let model_permit = Some(
            ModelCapacityPermit::acquire_observed(
                self.inflight.clone(),
                vm.id,
                targets.capacity_limit()?,
                Duration::from_millis(capacity_snapshot.capacity_queue_wait_ms as u64),
                capacity_snapshot.capacity_queue_max_waiters as usize,
                self.inflight.capacity.generation(),
            )
            .await
            .map_err(|_| GatewayError::provider_capacity_exhausted())?,
        );
        let conversion = self.gateway_settings.load().protocol_conversion_enabled;
        let route_kind = self.resolve_route_kind(&vm).await;
        // 2026-12-12 业主令②:媒体链与 chat/images/embeddings 同尺 —— 重撮合
        // 尝试上限与失败降级不能缺席。
        let rt = self.routing_runtime().await;
        let rematch_max = self.gateway_settings.load().rematch_max_attempts;
        let ordered = self.order_routable_by_kind(
            &route_kind,
            vm.id,
            &routes
                .iter()
                .map(super::session::route_leg_of)
                .collect::<Vec<_>>(),
            &vm.price_book(),
            &targets,
            Some(user_id),
        );

        let mut had_candidate = false;
        let mut last_err: Option<GatewayError> = None;
        let mut last_leg: Option<LegRef> = None;
        let mut pending: VecDeque<hermes_core_routing::RouteLeg> = ordered.into_iter().collect();
        let mut yielded: Vec<i64> = Vec::new();
        let mut attempts_consumed: i64 = 0;
        let capacity_deadline = tokio::time::Instant::now()
            + Duration::from_millis(capacity_snapshot.capacity_queue_wait_ms as u64);
        let mut capacity_changed = self.inflight.capacity.subscribe_availability();
        let mut capacity_waiter = None;

        'capacity_media: loop {
            let mut capacity_blocked = false;
            let mut blocked_routes: VecDeque<hermes_core_routing::RouteLeg> = VecDeque::new();
            'media_routes: while let Some(route) = pending.pop_front() {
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
                if !targets.instances.contains_key(&channel.id) || !channel.is_active() {
                    continue;
                }
                if cooldown_secs > 0
                    && !yielded.contains(&route_id)
                    && self
                        .leg_health
                        .is_cooling(hermes_core_routing::LegHealth::key(channel.id, None, None))
                {
                    yielded.push(route_id);
                    pending.push_back(route);
                    continue 'media_routes;
                }
                let driver = match self.channel_driver(channel).await {
                    Ok(driver) => driver,
                    Err(error) => {
                        self.metrics.record_upstream_error();
                        last_err = Some(error);
                        had_candidate = true;
                        continue;
                    }
                };
                let narrowing = channel.protocols_set();
                let effective =
                    crate::api::protocols::effective_protocols(driver.manifest(), &narrowing);
                let egress = if conversion {
                    effective.first().copied()
                } else {
                    effective
                        .iter()
                        .copied()
                        .find(|protocol| *protocol == Protocol::OpenAiCompletions)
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
                        Ok(attempts) => attempts,
                        Err(error) => {
                            self.metrics.record_upstream_error();
                            last_leg = Some(LegRef {
                                physical_model_id: pm.id,
                                channel_id: channel.id,
                                credential_id: None,
                            });
                            last_err = Some(error);
                            continue;
                        }
                    },
                    channel.id,
                    cooldown_secs,
                    None,
                );
                had_candidate = true;
                let physical = pm.to_domain(driver.name());

                for attempt in attempts {
                    // 2026-12-12 业主令②:单请求出站尝试总数上限（与 chat 同尺）。
                    if attempts_consumed >= rematch_max {
                        break 'media_routes;
                    }
                    let leg = LegRef {
                        physical_model_id: pm.id,
                        channel_id: channel.id,
                        credential_id: attempt.credential_id,
                    };
                    // H2.4:媒体与 chat 同尺 —— 凭证/实例容量满即换下一腿。
                    let mut capacity_permit = match self.acquire_capacity(route_id, &attempt) {
                        Ok(permit) => permit,
                        Err(error) => {
                            // 业主令③：容量拒绝先换下一条腿；全部腿都满才进入排队。
                            if error.error.code.as_deref() == Some("provider_capacity_exhausted") {
                                capacity_blocked = true;
                                if !blocked_routes.iter().any(|blocked| blocked.id == route.id) {
                                    blocked_routes.push_back(route);
                                }
                            }
                            last_leg = Some(leg);
                            last_err = Some(error);
                            continue;
                        }
                    };
                    attempts_consumed += 1;
                    let who = AttemptRef {
                        physical_model_id: pm.id,
                        channel_id: channel.id,
                        endpoint_id: attempt.endpoint_id,
                        credential_id: attempt.credential_id,
                        producer_user_id: attempt.owner_user_id.clone(),
                        upstream_path: egress_upstream_path(
                            &attempt.credential.base_url,
                            egress,
                            egress_op,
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
                    self.attempt_hold(
                        user_id,
                        request_id,
                        who.producer_user_id.as_deref(),
                        Some(0),
                        &vm,
                    )
                    .await?;
                    self.live_attempt_begin(request_id, who.clone()).await?;

                    let outcome = match &call {
                        MediaCall::Speech(request) => driver
                            .generate_speech(
                                &attempt.credential,
                                &physical,
                                request,
                                egress,
                                &policy,
                            )
                            .await
                            .map(MediaOutcome::Speech),
                        MediaCall::Video(request) => driver
                            .create_video(&attempt.credential, &physical, request, egress, &policy)
                            .await
                            .map(MediaOutcome::Video),
                        MediaCall::Raw { op, request } => {
                            // 每条腿的物理锚不同 ⇒ 在尝试点把 model 换成该腿锚点。
                            let outbound = rewrite_raw_model(request, &physical.name);
                            driver
                                .invoke_raw(&attempt.credential, &physical, &outbound, *op, &policy)
                                .await
                                .map(MediaOutcome::Raw)
                        }
                    };

                    match outcome {
                        Ok(outcome) => {
                            let upstream_status = match &outcome {
                                MediaOutcome::Speech(response) => response.upstream_status,
                                MediaOutcome::Video(task) => {
                                    Some(if task.status.is_terminal() { 200 } else { 202 })
                                }
                                MediaOutcome::Raw(response) => Some(response.upstream_status),
                            };
                            self.live_attempt_end(
                                request_id,
                                who.clone(),
                                true,
                                upstream_status.map(i64::from),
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
                            let latency_ms = start.elapsed().as_millis() as i64;
                            let metering = hermes_router_commerce::billing::TokenMetering {
                                prompt: 0,
                                completion: 0,
                                cached: 0,
                                cache_write: 0,
                                cache_write_1h: 0,
                            };
                            let book = vm.price_book();
                            let quote =
                                hermes_router_commerce::billing::quote_micros(&metering, &book);
                            let producer = attempt.owner_user_id.as_ref().map(|uid| ProducerLeg {
                                user_id: uid.clone(),
                                list_micros: quote.list_micros,
                                multiplier_ppm: book.purchase_multiplier_ppm,
                                quote_micros: quote.purchase_micros,
                            });
                            // 业主令②③：own 视频任务不携带消费报价。
                            let own = producer.as_ref().is_some_and(|p| p.user_id == user_id);
                            let payer = settlement_payer(&vm);
                            let payee = settlement_payee(producer.as_ref());
                            let snap = settlement_snapshot(payer, payee, quote.sale_micros, None);
                            let (downstream_bytes, upstream_request_id) = match &outcome {
                                MediaOutcome::Speech(response) => (
                                    response.bytes.len() as i64,
                                    response.upstream_request_id.clone(),
                                ),
                                MediaOutcome::Video(task) => {
                                    (serde_json::to_vec(task).map_or(0, |b| b.len() as i64), None)
                                }
                                MediaOutcome::Raw(response) => (
                                    response.bytes.len() as i64,
                                    response.upstream_request_id.clone(),
                                ),
                            };
                            // H1.1:任务插入随 finalize 同一事务落库(载荷随 UsageRecord 走)。
                            let video_task = match &outcome {
                                MediaOutcome::Video(task) => Some(video_tasks::NewVideoTask {
                                    id: format!("video_{request_id}"),
                                    user_id: user_id.to_string(),
                                    api_key_id,
                                    virtual_model_id: Some(vm.id),
                                    physical_model_id: Some(pm.id),
                                    channel_id: Some(channel.id),
                                    credential_id: attempt.credential_id,
                                    endpoint_id: attempt.endpoint_id,
                                    request_id: request_id.to_string(),
                                    upstream_task_id: task.id.clone(),
                                    upstream_request_id: None,
                                    model: task
                                        .model
                                        .clone()
                                        .unwrap_or_else(|| pm.vendor_model_id.clone()),
                                    status: task.status.as_str().to_string(),
                                    seconds: task.seconds,
                                    size: task.size.clone(),
                                    quote_micros: if own { 0 } else { quote.sale_micros },
                                    expires_at: hermes_router_platform::db::now_epoch().0 + 86_400,
                                }),
                                MediaOutcome::Speech(_) | MediaOutcome::Raw(_) => None,
                            };
                            self.record_leg_success(
                                channel.id,
                                Some(pm.id),
                                attempt.endpoint_id,
                                attempt.credential_id,
                                None,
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
                                    prompt_tokens: 0,
                                    completion_tokens: 0,
                                    total_tokens: 0,
                                    cached_tokens: 0,
                                    cache_write_tokens: 0,
                                    cache_write_1h_tokens: 0,
                                    reasoning_tokens: 0,
                                    list_micros: quote.list_micros,
                                    sale_quote_micros: quote.sale_micros,
                                    sale_multiplier_ppm: book.sale_multiplier_ppm,
                                    purchase_multiplier_ppm: book.purchase_multiplier_ppm,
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
                                    http_status: Some(200),
                                    error_message: None,
                                    error_code: None,
                                    error_source: None,
                                    upstream_status: upstream_status.map(i64::from),
                                    user_agent: user_agent.to_string(),
                                    upstream_request_id,
                                    request_path: facts.path.to_string(),
                                    stream: Some(0),
                                    reasoning_effort: None,
                                    usage_estimated: 0,
                                    bill_estimated: self
                                        .gateway_settings
                                        .load()
                                        .billing_bill_estimated_usage
                                        == 1,
                                    client_ip: client_ip.to_string(),
                                    upstream_detail: None,
                                    upstream_bytes: facts.request_bytes,
                                    downstream_bytes,
                                    video_task,
                                    matches: Vec::new(),
                                    upstream_path: None,
                                    created_at: hermes_core_primitives::time::now_epoch(),
                                })
                                .await
                                .map_err(lifecycle_error)?;
                            return Ok(outcome);
                        }
                        Err(error) => {
                            self.metrics.record_upstream_error();
                            if matches!(error, DriverError::Unsupported(_)) {
                                continue;
                            }
                            let ge = map_driver_error(error, driver.manifest().error_signals);
                            Self::finish_capacity(&mut capacity_permit, &ge);
                            let (up_status, gw_status, fclass, client_msg, detail) =
                                Self::live_failure_of(&ge);
                            self.live_attempt_end(
                                request_id, who, false, up_status, gw_status, fclass, client_msg,
                                detail, start,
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
                            // 2026-12-12 业主令②:上游责任失败必须喂健康域，媒体链
                            // 不再「只换腿不降级」。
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
                            let _ = self
                                .maybe_demote_account(
                                    &ge,
                                    &rt,
                                    channel.id,
                                    attempt.account_key.as_deref(),
                                    attempt.credential_id,
                                    cooldown_secs,
                                    driver.manifest().error_signals,
                                )
                                .await;
                            tracing::warn!(
                                physical_model_id = pm.id,
                                channel_id = channel.id,
                                error = %ge.error,
                                "media candidate failed, trying next endpoint/route"
                            );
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
                            break 'capacity_media;
                        }
                    }
                }
                if !tokio::time::timeout_at(capacity_deadline, capacity_changed.changed())
                    .await
                    .is_ok_and(|result| result.is_ok())
                {
                    last_err = Some(GatewayError::provider_capacity_exhausted());
                    break 'capacity_media;
                }
                targets = route_targets::invocation_targets(&self.pool, vm.id).await?;
                self.reporter
                    .transition(request_id, InflightState::Requesting, None)
                    .await
                    .map_err(lifecycle_error)?;
                pending = blocked_routes;
                continue 'capacity_media;
            }
            break 'capacity_media;
        }

        let no_route = match &call {
            MediaCall::Speech(_) => "model_no_speech_route",
            MediaCall::Video(_) => "model_no_video_route",
            MediaCall::Raw { .. } => "model_no_raw_route",
        };
        let error = match (had_candidate, last_err) {
            (false, _) => GatewayError::new(
                axum::http::StatusCode::BAD_GATEWAY,
                openai::ApiError::new(
                    "No eligible upstream route is available for this media endpoint on this \
                     platform model; ask your administrator to check routing and provider legs"
                        .to_string(),
                    openai::ERROR_TYPE_SERVER,
                )
                .with_code(no_route),
            ),
            (true, Some(error)) => error,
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
            &error,
            &terminal_ctx(vm.id, admitted.elapsed().as_millis() as i64, last_leg),
            &facts,
            Some(&vm),
        )
        .await?;
        Err(error)
    }
}

impl ModelInvoker {
    /// GET /v1/videos/{id}: refresh an in-flight task from the upstream once.
    pub async fn invoke_video_query(
        &self,
        user_id: &str,
        user_agent: &str,
        task_id: &str,
    ) -> Result<serde_json::Value, GatewayError> {
        let row = video_tasks::get_for_user(&self.pool, task_id, user_id)
            .await?
            .ok_or_else(video_not_found)?;
        let status = parse_video_status(&row.status);
        if status.is_terminal() {
            return Ok(video_view(&row, &stored_video_task(&row)));
        }
        let (driver, attempt, physical, egress) = self
            .resolve_video_attempt(&row, user_id, user_agent)
            .await?;
        let policy = self.outbound_policy().await;
        let task = driver
            .query_video(
                &attempt.credential,
                &physical,
                &row.upstream_task_id,
                egress,
                &policy,
            )
            .await
            .map_err(|error| map_driver_error(error, driver.manifest().error_signals))?;
        video_tasks::update_status(
            &self.pool,
            &row.id,
            task.status.as_str(),
            task.progress.map(i64::from),
            task.error.as_deref(),
            task.completed_at,
        )
        .await?;
        Ok(video_view(&row, &task))
    }

    /// GET /v1/videos/{id}/content: proxy the completed upstream artifact.
    pub async fn invoke_video_content(
        &self,
        user_id: &str,
        user_agent: &str,
        task_id: &str,
    ) -> Result<VideoContent, GatewayError> {
        let row = video_tasks::get_for_user(&self.pool, task_id, user_id)
            .await?
            .ok_or_else(video_not_found)?;
        if row.status != VideoTaskStatus::Completed.as_str() {
            return Err(GatewayError::bad_request("video task is not completed")
                .with_code("video_not_completed"));
        }
        let (driver, attempt, physical, egress) = self
            .resolve_video_attempt(&row, user_id, user_agent)
            .await?;
        let policy = self.outbound_policy().await;
        driver
            .fetch_video_content(
                &attempt.credential,
                &physical,
                &row.upstream_task_id,
                egress,
                &policy,
            )
            .await
            .map_err(|error| map_driver_error(error, driver.manifest().error_signals))
    }

    /// Rebuild the stored task's channel/credential/egress from current routing
    /// rows. Deleted credentials or channels fail closed with an explicit code.
    async fn resolve_video_attempt(
        &self,
        row: &video_tasks::VideoTaskRow,
        user_id: &str,
        user_agent: &str,
    ) -> Result<
        (
            std::sync::Arc<dyn hermes_core_drivers::Driver>,
            crate::router::invoker::Attempt,
            hermes_core_drivers::wire::PhysicalModel,
            Protocol,
        ),
        GatewayError,
    > {
        let Some(vm_id) = row.virtual_model_id else {
            return Err(stale_video_route());
        };
        let vm: Option<virtual_models::VirtualModelRow> =
            sqlx::query_as("SELECT * FROM virtual_models WHERE id = ?")
                .bind(vm_id)
                .fetch_optional(&self.pool)
                .await?;
        let Some(vm) = vm else {
            return Err(stale_video_route());
        };
        let targets = route_targets::invocation_targets(&self.pool, vm.id).await?;
        let Some(pm) = row.physical_model_id.and_then(|id| targets.models.get(&id)) else {
            return Err(stale_video_route());
        };
        let Some(channel) = row.channel_id.and_then(|id| targets.channels.get(&id)) else {
            return Err(stale_video_route());
        };
        let driver = self.channel_driver(channel).await?;
        let conversion = self.gateway_settings.load().protocol_conversion_enabled;
        let effective =
            crate::api::protocols::effective_protocols(driver.manifest(), &channel.protocols_set());
        let egress = if conversion {
            effective.first().copied()
        } else {
            effective
                .iter()
                .copied()
                .find(|protocol| *protocol == Protocol::OpenAiCompletions)
        }
        .ok_or_else(|| {
            GatewayError::service_unavailable(
                "the stored video channel has no eligible protocol leg",
            )
            .with_code("video_route_unavailable")
        })?;
        let mut attempts = self
            .resolve_channel_attempts(channel, egress, user_agent, &targets, Some(user_id))
            .await?;
        if attempts.is_empty() {
            return Err(stale_video_route());
        }
        let index = match row.credential_id {
            Some(id) => attempts
                .iter()
                .position(|attempt| attempt.credential_id == Some(id)),
            None => Some(0),
        }
        .ok_or_else(stale_video_route)?;
        let attempt = attempts.swap_remove(index);
        let physical = pm.to_domain(driver.name());
        Ok((driver, attempt, physical, egress))
    }
}

fn parse_video_status(status: &str) -> VideoTaskStatus {
    match status {
        "queued" => VideoTaskStatus::Queued,
        "in_progress" => VideoTaskStatus::InProgress,
        "completed" => VideoTaskStatus::Completed,
        _ => VideoTaskStatus::Failed,
    }
}

fn stored_video_task(row: &video_tasks::VideoTaskRow) -> VideoTask {
    VideoTask {
        id: row.upstream_task_id.clone(),
        status: parse_video_status(&row.status),
        progress: row.progress.map(|value| value.clamp(0, 100) as u8),
        created_at: Some(row.created_at),
        completed_at: row.completed_at,
        error: row.error.clone(),
        model: Some(row.model.clone()),
        seconds: row
            .seconds
            .map(|value| value.clamp(0, u32::MAX as i64) as u32),
        size: row.size.clone(),
    }
}

fn video_view(row: &video_tasks::VideoTaskRow, task: &VideoTask) -> serde_json::Value {
    serde_json::json!({
        "id": row.id,
        "object": "video",
        "created_at": row.created_at,
        "status": task.status.as_str(),
        "model": row.model,
        "progress": task.progress,
        "seconds": task.seconds,
        "size": task.size,
        "error": task.error,
        "completed_at": task.completed_at,
    })
}

fn video_not_found() -> GatewayError {
    GatewayError::not_found(
        openai::ApiError::new(
            "video task not found".to_string(),
            openai::ERROR_TYPE_INVALID_REQUEST,
        )
        .with_code("video_not_found"),
    )
}

fn stale_video_route() -> GatewayError {
    GatewayError::service_unavailable(
        "the video task's channel or credential is no longer available",
    )
    .with_code("video_route_unavailable")
}

// ─── RHENIUM_V1 T4.1:原样中继的 model 抽取与按腿改写 ──────────────────────────
//
// Core 不解析 multipart/JSON:宿主取 `model` 用于路由,并在**每次尝试**把
// `model` 换成该腿的物理锚(不同腿锚点可不同)。除该字段外字节不动。

/// 从请求体取 `model`。multipart 走 `name="model"` 段的字节扫描;JSON 走解析。
pub(crate) fn raw_model_of(body: &[u8], content_type: &str) -> Option<String> {
    if content_type
        .to_ascii_lowercase()
        .starts_with("multipart/form-data")
    {
        let (start, end) = multipart_model_range(body)?;
        String::from_utf8(body[start..end].to_vec())
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    } else {
        serde_json::from_slice::<serde_json::Value>(body)
            .ok()?
            .get("model")?
            .as_str()
            .map(str::to_string)
    }
}

/// 把请求体里的 `model` 换成目标腿的物理锚;其余字节原样。
pub(crate) fn rewrite_raw_model(request: &RawMediaRequest, model: &str) -> RawMediaRequest {
    let ct = request.content_type.to_ascii_lowercase();
    let body = if ct.starts_with("multipart/form-data") {
        match multipart_model_range(&request.body) {
            Some((start, end)) => {
                let mut out = Vec::with_capacity(request.body.len() + model.len());
                out.extend_from_slice(&request.body[..start]);
                out.extend_from_slice(model.as_bytes());
                out.extend_from_slice(&request.body[end..]);
                bytes::Bytes::from(out)
            }
            None => request.body.clone(),
        }
    } else {
        match serde_json::from_slice::<serde_json::Value>(&request.body) {
            Ok(mut v) if v.get("model").is_some() => {
                v["model"] = serde_json::json!(model);
                serde_json::to_vec(&v)
                    .map(bytes::Bytes::from)
                    .unwrap_or_else(|_| request.body.clone())
            }
            _ => request.body.clone(),
        }
    };
    RawMediaRequest {
        body,
        content_type: request.content_type.clone(),
    }
}

/// multipart 中 `name="model"` 段的**值字节区间**(不含行尾 CRLF)。
///
/// shortcut: 只认首个 `name="model"` 段头 —— 正常客户端每表单恰一枚;
/// 若将来出现同名多值/嵌套表单,升级为完整 multipart 解析。
fn multipart_model_range(body: &[u8]) -> Option<(usize, usize)> {
    const NEEDLE: &[u8] = b"name=\"model\"";
    let head = body.windows(NEEDLE.len()).position(|w| w == NEEDLE)?;
    let after = head + NEEDLE.len();
    let sep = body[after..].windows(4).position(|w| w == b"\r\n\r\n")?;
    let start = after + sep + 4;
    let end = body[start..].windows(2).position(|w| w == b"\r\n")? + start;
    (start <= end).then_some((start, end))
}

#[cfg(test)]
mod raw_model_tests {
    use super::*;

    const CT: &str = "multipart/form-data; boundary=B";

    fn multipart_body() -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(b"--B\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\n");
        b.extend_from_slice(b"whisper-1");
        b.extend_from_slice(b"\r\n--B\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a.wav\"\r\nContent-Type: audio/wav\r\n\r\n");
        b.extend_from_slice(b"\x00\x01RAW");
        b.extend_from_slice(b"\r\n--B--\r\n");
        b
    }

    #[test]
    fn multipart_model_is_extracted_and_rewritten_byte_faithfully() {
        let body = multipart_body();
        assert_eq!(raw_model_of(&body, CT).as_deref(), Some("whisper-1"));
        let req = RawMediaRequest {
            body: bytes::Bytes::from(body.clone()),
            content_type: CT.to_string(),
        };
        let out = rewrite_raw_model(&req, "vendor-anchor");
        let text = String::from_utf8(out.body.to_vec()).unwrap();
        assert!(text.contains("\"model\"\r\n\r\nvendor-anchor\r\n"));
        // 其余字段与文件字节原样
        assert!(text.contains("filename=\"a.wav\""));
        assert!(out.body.windows(3).any(|w| w == b"RAW"));
        assert!(text.ends_with("--B--\r\n"));
    }

    #[test]
    fn json_model_is_extracted_and_rewritten() {
        let body = br#"{"model":"bge-reranker","query":"q","documents":["a","b"]}"#.to_vec();
        assert_eq!(
            raw_model_of(&body, "application/json").as_deref(),
            Some("bge-reranker")
        );
        let req = RawMediaRequest {
            body: bytes::Bytes::from(body),
            content_type: "application/json".to_string(),
        };
        let out = rewrite_raw_model(&req, "anchor");
        let v: serde_json::Value = serde_json::from_slice(&out.body).unwrap();
        assert_eq!(v["model"], "anchor");
        assert_eq!(v["documents"][1], "b");
    }
}
