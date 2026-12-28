//! 虚拟模型 chat 调用链（UNQUADHEXIUM_V1 A-T1 自 invoker.rs 拆分）：四协议统一入口
//! `invoke_virtual_model` 与其受理执行体。逐字搬运，语义零变化。

use crate::db::{route_targets, virtual_models};
use bytes::Bytes;
use futures::StreamExt;
use hermes_router_platform::error::GatewayError;
use serde_json::Value;
use std::collections::VecDeque;
use std::sync::atomic::Ordering;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
// Core routing supplies decision primitives; call facts and accounting stay here.
use super::session::{
    apply_rule_class, egress_upstream_path, is_candidate_busy, is_requirement_refusal,
    is_route_refusal, lifecycle_error, map_driver_error, match_error_rule,
    no_available_upstream_error, route_leg_of, should_advance, terminal_ctx,
};
use crate::api::guardrail_runtime::{guard_stream, GuardrailContext, InstanceGuardrails};
use crate::router::inflight::{AttemptRef, InflightBegin, InflightState};
use crate::router::invoker::{
    settlement_payee, settlement_payer, settlement_snapshot, DecisionKey, InvokeOutcome,
    ModelInvoker, ProducerLeg,
};
use crate::router::record::{
    DecisionAction, DecisionLayer, DeliveredUsage, FailCtx, LegRef, RequestFacts, RequestGuard,
    UsageRecord, UsageSink, UsageStatus,
};
use hermes_core_drivers::wire::{StreamHandle, UnifiedRequest, UnifiedResponse, UsageSlot};
use hermes_core_drivers::{DriverError, EgressOp, Protocol};
use hermes_core_guardrail::Stage;
use hermes_core_routing::capacity::{CapacityPermit, ModelCapacityPermit};
use hermes_core_routing::RouteLeg;
use hermes_router_platform::error::{self as openai};

impl ModelInvoker {
    /// APOGEE_V1 D6.2:流式空闲超时(env 键升格 settings;每流建立读取)。
    async fn stream_idle_timeout(&self) -> Duration {
        // CURIUM D6(CU-13):快照读(零回源;装载时已 clamp/回缺省)
        Duration::from_secs(self.gateway_settings.load().stream_idle_timeout_secs.max(1) as u64)
    }
    /// 唯一的虚拟模型调用入口(BP §6.2)。
    /// NOVA_V1 D4:`ingress` = 入口方言;模型协议集 = **提供商有效集**
    /// (manifest.protocols ∩ channel vendor_config.protocols,运行时派生)。
    /// `protocol_conversion_enabled` 停用(默认)= 原生直连:ingress ∈ 有效集
    /// 才算候选,egress = ingress;启用 = 任意入口经 canonical 转换,egress =
    /// 有效集首项(manifest 声明序)。无候选 ∈ 有效集 → 400
    /// `protocol_not_supported_by_model`。
    #[allow(clippy::too_many_arguments)]
    pub async fn invoke_virtual_model(
        &self,
        user_id: &str,
        // 客户端真实 IP(GRANITE_V1 D10;落库与审计归因)
        client_ip: &str,
        // 客户端 User-Agent(GERMANIUM_V1 D1 / V156;'' = 客户端未上报)
        user_agent: &str,
        // 网关受理腿常量(SELENIUM_V1 D5 / V177;INGRESS_LEGS 路径,落 request_path)
        request_path: &'static str,
        api_key_id: Option<i64>,
        virtual_model_name: &str,
        request: &UnifiedRequest,
        request_id: &str,
        ingress: Protocol,
    ) -> Result<InvokeOutcome, GatewayError> {
        let admitted_at = hermes_core_primitives::time::now_epoch();
        // WO-149 T2(业主令①):流式终态哨(泵任务 ⇄ 计费流共享)—— 协议终止符或
        // 流内错误帧一经产出,流尾 finalize 即属协议事实;客户端随后的正常断开
        // (SSE 客户端收完即断)不得中断落账,否则误记 client_disconnected(根因 A1b)。
        let terminal_seen = Arc::new(std::sync::atomic::AtomicBool::new(false));
        // WO-149 T4(业主令③):流量计数器(泵任务累计 → 流尾行回填;与守卫估算同源)。
        let traffic = StreamTraffic {
            sent: Arc::new(std::sync::atomic::AtomicU64::new(0)),
        };
        // UNQUADHEXIUM_V1 A-T1:受理/超时/报告共享骨架(三入口单源,见 session::guarded)。
        let (result, owner) = self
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
                    stream: request.stream,
                    request_path: request_path.into(),
                    reasoning_effort: request.reasoning_effort.clone(),
                },
                RequestFacts {
                    path: request_path,
                    stream: request.stream,
                    reasoning_effort: request.reasoning_effort.clone(),
                    // WO-149 T4:上行流量事实(请求体字节;受理点一次捕获)
                    request_bytes: request
                        .raw_body
                        .as_ref()
                        .and_then(|v| serde_json::to_vec(v).ok())
                        .map_or(0, |b| b.len() as i64),
                },
                self.invoke_virtual_model_accepted(
                    user_id,
                    client_ip,
                    user_agent,
                    request_path,
                    api_key_id,
                    virtual_model_name,
                    request,
                    request_id,
                    ingress,
                    terminal_seen.clone(),
                    traffic.clone(),
                ),
            )
            .await?;
        match result {
            InvokeOutcome::Stream(mut handle) => {
                // UNQUADQUADIUM 令④⑤:断连径估算收站。泵任务独占持有 `StreamTeardown`
                // (含 `owner` 守卫):Drop 内定序 = 先尽力估算(CancelUsage,已透传字节 →
                // completion 估算)后裸 Cancel(预留许可,保证终态);正常收尾由循环末尾
                // 置 settled 旗,兜底零作用。账本两写同幂等律(WHERE status IS NULL)
                // ⇒ 先到先落。
                // WO-149 T2(settle 竞态根修,业主令①):泵任务**独立于响应体寿命** ——
                // 旧形把内层流(含流尾 finalize)拴在连接上,客户端收完终止符即断开
                // (SSE 正常行为)会在「末字节已发 ⇄ finalize 落库」窗口掐断 finalize,
                // 守卫兜底把已完成调用误记 client_disconnected(生产 200 中断↔成功
                // 交替的根因 A1b)。现断连只经「接收端关闭」这一显式事实即时判定,
                // 且终止符已见后不再中断 —— 账本按协议事实落账。
                let (tx, mut rx) = tokio::sync::mpsc::channel(16);
                // 断连径 prompt 上界估算：请求体字节按同一 wire 估算器折算。
                // 实际 usage 槽有值时以槽为准（见 StreamTeardown::drop）。
                let prompt_estimate = request
                    .raw_body
                    .as_ref()
                    .and_then(|v| serde_json::to_vec(v).ok())
                    .map_or(0, |b| {
                        i64::from(hermes_core_drivers::wire::estimated_completion_tokens(
                            b.len(),
                        ))
                    });
                let mut body = handle.body;
                // WO-149 T4(业主令③):流量计数器(泵任务累计,流尾行回填)。
                let teardown = StreamTeardown {
                    sent: traffic.sent.clone(),
                    settled: Arc::new(std::sync::atomic::AtomicBool::new(false)),
                    reporter: self.reporter.clone(),
                    request_id: request_id.to_string(),
                    usage: handle.usage.clone(),
                    prompt_estimate,
                    owner: Some(owner),
                };
                let sent = traffic.sent.clone();
                let settled = teardown.settled.clone();
                tokio::spawn(async move {
                    let mut teardown = teardown;
                    loop {
                        // 断开即时感知(接收端 drop ⇒ closed() 就绪);终止符已见后
                        // 该分支被预条件解除 —— 流尾 finalize 必须跑完,不得中断。
                        let item = tokio::select! {
                            item = body.next() => item,
                            _ = tx.closed(), if !terminal_seen.load(Ordering::Acquire) => {
                                teardown.finish_disconnect().await;
                                return;
                            }
                        };
                        let Some(item) = item else { break };
                        // D13 口径:计全部透传字节(含 SSE 帧语/心跳),估算宁多勿丢。
                        if let Ok(bytes) = &item {
                            sent.fetch_add(bytes.len() as u64, Ordering::Relaxed);
                        }
                        // 接收端已消失:终止符已见 ⇒ 弃帧驱干至流尾(finalize 必达);
                        // 否则真断连 ⇒ 终止(上游连接随 body 释放)。
                        if tx.send(item).await.is_err() && !terminal_seen.load(Ordering::Acquire) {
                            teardown.finish_disconnect().await;
                            return;
                        }
                    }
                    // 内层流耗尽 = 流尾 finalize 已完成 → 正常收尾,兜底零作用。
                    settled.store(true, Ordering::Release);
                });
                handle.body = Box::pin(async_stream::stream! {
                    while let Some(item) = rx.recv().await {
                        yield item;
                    }
                });
                Ok(InvokeOutcome::Stream(handle))
            }
            value => {
                drop(owner);
                Ok(value)
            }
        }
    }
    #[allow(clippy::too_many_arguments)]
    async fn invoke_virtual_model_accepted(
        &self,
        user_id: &str,
        // 客户端真实 IP(GRANITE_V1 D10;落库与审计归因)
        client_ip: &str,
        // 客户端 User-Agent(GERMANIUM_V1 D1 / V156;'' = 客户端未上报)
        user_agent: &str,
        // 网关受理腿常量(SELENIUM_V1 D5 / V177;INGRESS_LEGS 路径,落 request_path)
        request_path: &'static str,
        api_key_id: Option<i64>,
        virtual_model_name: &str,
        request: &UnifiedRequest,
        request_id: &str,
        ingress: Protocol,
        // WO-149 T2:流式终态哨(泵任务 ⇄ 计费流共享;置位后断开不中断 finalize)
        terminal_seen: Arc<std::sync::atomic::AtomicBool>,
        // WO-149 T4:流量计数器(泵任务累计 → 流尾行回填)
        traffic: StreamTraffic,
    ) -> Result<InvokeOutcome, GatewayError> {
        // OSMIUM_V1 D10:网关受理锚点(= `duration_ms` 的起点;`latency_ms` 锚点
        // 是每次上游尝试之前,两者之差就是「慢在排队/鉴权/预检」的可见证据)。
        let admitted = Instant::now();
        // 业主令②③：余额闸延迟到首次非 own 出站前（own = 自有凭证直呼）。
        let mut balance_gate_done = false;
        // MOSCOVIUM_V1 D1(令②):受理入册(排队中 = 已受理待调度,Q-5 不伪造队列)。
        // 记录外实时域零写库;`?` 早退的行由懒惰 TTL 清扫兜底(1h 上限)。
        // SELENIUM_V1 D5(V177):请求三伴随受理点一次捕获,全部落账臂共用
        // (成功/失败/流尾/断连兜底四路同源,禁逐点手抄)。
        let facts = RequestFacts {
            path: request_path,
            stream: request.stream,
            reasoning_effort: request.reasoning_effort.clone(),
            // WO-149 T4:上行流量事实(请求体字节;受理点一次捕获)
            request_bytes: request
                .raw_body
                .as_ref()
                .and_then(|v| serde_json::to_vec(v).ok())
                .map_or(0, |b| b.len() as i64),
        };
        // APOGEE_V1 D6.2:出站超时策略按请求构造(settings 键每请求读库)
        // RHENIUM_V1 T1.1:入口方言随策略下传 —— 驱动据此决定流式直通或 canonical。
        let mut policy = self.outbound_policy().await;
        policy.ingress = Some(ingress);
        // RHENIUM_V1 T2.1/T2.2:宿主已白名单化的客户端头与 query(空 = 零变化)。
        policy.client_headers = request.forward_headers.clone();
        policy.client_query = request.forward_query.clone();
        // CADMIUM_V1 R5:冷却时长快照读(CURIUM D6 CU-13;0 = 关闭本机制)
        let cooldown_secs = self.gateway_settings.load().leg_cooldown_secs;
        // UNBIOCTIUM_V1 批4 U4-2(令⑥):别名解析随功能退役;平台模型按精确名鉴权。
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
        // 只读余额准入与费率快照；供给容量在每次真实出站前取得。
        let capacity_generation = self.inflight.capacity.generation();
        let (briefing, route_rows, target_rows, rt) = tokio::join!(
            self.resolve_billing(user_id, &vm, request_id, request.max_tokens),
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
        let _rates = briefing.rates;
        // VERTEX_V1 D1(REQ-01/02,不变量 V9):平台级输入模态门禁整体退役 ——
        // 网关不感知模型能力;上游能否消费由上游自己回答(错误透传),零本地预判。
        // 2. 根据路由策略选择物理模型(尝试序列)
        //    (RECTIFY_V2 D1:0 = 免费,价格不再拦截路由)
        let routes = route_rows?;
        let targets = target_rows?;
        let mut model_permit = Some(
            match ModelCapacityPermit::acquire_observed(
                self.inflight.clone(),
                vm.id,
                0,
                Duration::ZERO,
                0,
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
        // 平台模型不等待容量队列；容量承诺留给提供商实例内部处理。
        // PRASEODYMIUM_V1 D1:路由策略序 = 注册表判定单点(旋转态族经注册表实现,
        // D12 等值锚;UNQUADPENTIUM_V1 令⑪:旧列回落路径随开关退役)。
        let route_kind = self.resolve_route_kind(&vm);
        let order = self.order_routable_by_kind(
            &route_kind,
            vm.id,
            &routes.iter().map(route_leg_of).collect::<Vec<_>>(),
            &targets,
            Some(user_id),
        );
        if order.is_empty() {
            let e = self.err_model_no_route().await;
            self.report_error(
                request_id,
                client_ip,
                user_agent,
                user_id,
                api_key_id,
                &e,
                &FailCtx::pre_candidates(Some(vm.id)),
                &facts,
                Some(&vm),
            )
            .await?;
            return Err(e);
        }

        // 3. 获取驱动并调用(纯技术调用);
        //    双层 failover:路由候选间(策略序)+ 渠道接入点间(priority 序);
        //    接入点触发面 = 传输错误/上游 5xx/429;其余 4xx 立即透传。
        let mut last_err: Option<GatewayError> = None;
        // CADMIUM_V1 R4(AC-05):终臂透传「最后一个上游错误」时,产出它的那条腿
        // 身份必须一并落库 —— 旧形态这里恒 `leg = None`,于是「单腿渠道失败」
        // 至今仍是无渠道归因行(生产取证 9 386 条失败里 9 179 条即此形态)。
        let mut last_leg: Option<LegRef> = None;
        // CADMIUM_V1 R4(V-013):本次请求**实际尝试过**的候选腿,随失败行落库。
        // 旧形态每请求只留「最终跳」一行 ⇒ 上游抖动与路由选错腿在数据上不可区分。
        // 候选被本地过滤的原因计数:全候选不可用时错误可归因
        let mut skipped_inactive = 0usize;
        // CALIBER_V1 D5:原生协议门禁(停用态)被过滤的候选计数
        let conversion = self.gateway_settings.load().protocol_conversion_enabled;
        let mut skipped_protocol = 0usize;
        // VELUM_V1 D4(VE-05):路由腿指向已消失的行(pm/channel/vendor)= **数据腐坏**,
        // 不是「候选停用」。级联删除(`delete_cascade` 单实现)正常不留悬挂腿,
        // 可留悬挂的只有恢复/中断类异常 ⇒ 必须计数 + 留痕,否则「库坏了」被
        // 伪装成「上游抖了一下」(旧形态三处裸 `continue`,运维面零痕迹)。
        let mut skipped_missing_target = 0usize;
        // 候选按路由策略顺序各尝试一次；拒绝即换下一个，不重排、不等待。
        let mut pending: VecDeque<RouteLeg> = order.into_iter().collect();
        // 候选实例拒绝路由（Pirten 准入/安全/敏感）只影响当前请求：
        // 被拒实例的其它凭证/上游模型不再尝试，下次请求仍可正常命中。
        let mut refused_channels: Vec<i64> = Vec::new();
        // UNBITRIUM_V1 D4(业主令⑦⑩⑪):重撮合政策快照(单次点读,逐尝试消费)。
        // 尝试计数 = 跨路由/接入点/凭证的**出站尝试总数**(含首个),达上限即停;
        // 空回复开关关闭时 200-空响应仍按失败记账但不换腿(延迟敏感形态)。
        let rematch_max = self.gateway_settings.load().rematch_max_attempts;
        let rematch_on_empty = self.gateway_settings.load().rematch_on_empty;
        let mut attempts_consumed: i64 = 0;
        // UNQUADHEXIUM_V1 A-T2:上游请求**每请求一次**深克隆(旧形每尝试一次,
        // messages/tools/extra 深载荷随重试次数线性放大瞬态内存);尝试循环内
        // 仅做差量改写(rewrite_chat_upstream)。
        let mut upstream_req = request.clone();
        {
            let mut capacity_blocked = false;
            'routes: while let Some(route) = pending.pop_front() {
                // candidate loop
                let route_id = route.id;
                let Some(pm) = targets.models.get(&route.physical_model_id) else {
                    skipped_missing_target += 1;
                    tracing::warn!(
                        route_id = route.id,
                        physical_model_id = route.physical_model_id,
                        virtual_model_id = vm.id,
                        "route references a missing physical model (dangling route leg)"
                    );
                    continue;
                };
                if pm.is_active == 0 {
                    skipped_inactive += 1;
                    continue;
                }
                // 模型级熔断:该 physical model 不可用,不影响同渠道其他模型。
                if targets.blocked_models.contains(&pm.id) {
                    skipped_inactive += 1;
                    continue;
                }
                // 渠道解析(CHANNEL_V1 §3.6):模型 → 渠道 → 驱动 + 凭据
                let Some(channel) = targets.channels.get(&pm.channel_id) else {
                    skipped_missing_target += 1;
                    tracing::warn!(
                        route_id = route.id,
                        physical_model_id = pm.id,
                        channel_id = pm.channel_id,
                        "physical model references a missing channel (dangling route leg)"
                    );
                    continue;
                };
                // C5 ghost-audit 收口(WO-111 G14,令㉒):服役闸与目录同尺(实例行存在
                // 性)—— 缺实例行的幽灵腿 fail-closed(agnes 幽灵应答形态,2026-11-06
                // 取证;启停态住渠道镜像,见下)。
                // UNBIOCTIUM 令⑨⑫⑬:实例开放性(is_public)可见性闸整体摘除 —— 平台
                // 模型对用户负责,实例开放性不跨层感知;腿准入只剩结构性判据(实例行
                // 存在/启停/协议/冷却)。
                if !targets.instances.contains_key(&channel.id) {
                    skipped_inactive += 1;
                    tracing::warn!(
                    route_id = route.id,
                    channel_id = channel.id,
                    "candidate leg skipped: no provider instance row behind channel (ghost leg)"
                );
                    continue;
                }
                if !channel.is_active() {
                    skipped_inactive += 1;
                    continue;
                }
                if refused_channels.contains(&channel.id) {
                    continue;
                }
                // RADON_V1 D4:按实例 driver_name 解析驱动(未知驱动 422 显式化)。
                let driver = match self.channel_driver(channel).await {
                    Ok(d) => d,
                    Err(e) => {
                        self.metrics.record_upstream_error();
                        last_err = Some(e);
                        continue;
                    }
                };
                // NOVA_V1 D4:原生协议门禁 —— 模型协议集 = 驱动声明集 ∩ 连接协议集
                // (运行时派生,api::protocols 单源)。空集 = 连接未声明协议,防御出局。
                //
                // UNBITRIUM_V1 D2(业主令②「通常情况下走原生协议」):候选判定序改为
                // **原生优先** —— ingress ∈ 有效集 ⇒ egress = ingress(原生直连,零转换);
                // 仅当无原生腿且 `protocol_conversion_enabled` 时才回落有效集首项经
                // canonical 转换。旧形在开关开启时恒取首项,把原生腿也降级成转换
                // (Responses/Anthropic 私有字段因此丢失,业主令①症状之一)。
                let narrowing = channel.protocols_set();
                let effective =
                    crate::api::protocols::effective_protocols(driver.manifest(), &narrowing);
                let egress = effective
                    .iter()
                    .copied()
                    .find(|p| *p == ingress)
                    .or_else(|| conversion.then(|| effective.first().copied()).flatten());
                let Some(egress) = egress else {
                    skipped_protocol += 1;
                    continue;
                };
                let instance = targets
                    .instances
                    .get(&channel.id)
                    .expect("provider instance existence checked above");
                let guardrails = InstanceGuardrails::load(&self.pool, instance.id).await;
                let guard_ctx = GuardrailContext {
                    request_id: request_id.to_string(),
                    attempt_seq: attempts_consumed + 1,
                    provider_instance_id: instance.id,
                    provider_instance_name: instance.display_name.clone(),
                    upstream_model_id: pm.id,
                    upstream_model_name: pm.vendor_model_id.clone(),
                };
                if let Some(guard) = guardrails.as_ref() {
                    let input_text = serde_json::to_string(request).unwrap_or_default();
                    let decision = guard
                        .evaluate(&self.pool, &guard_ctx, Stage::Input, &input_text)
                        .await;
                    if decision.blocked {
                        self.metrics.record_upstream_error();
                        let ge = map_driver_error(
                            DriverError::RouteRefused(
                                hermes_core_drivers::fault::RouteRefusal::requirements(
                                    "guardrail_input",
                                ),
                            ),
                            driver.manifest().error_signals,
                        );
                        last_leg = Some(LegRef {
                            physical_model_id: pm.id,
                            channel_id: channel.id,
                            credential_id: None,
                        });
                        last_err = Some(ge);
                        refused_channels.push(channel.id);
                        continue 'routes;
                    }
                }
                // 凭据尝试序列(RECTIFY_V1 D3;CRAFT_V1 D2 协议作用域):接入点
                // priority 升序 × Key 轮询,仅服务本次出站协议的行参与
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
                let physical = pm.to_domain(driver.name());
                // CADMIUM_V1 R9b(V-011 / AC-17)立面 + YTTRIUM_V1 D1.7(ROUTING P6
                // 收编):游标计费在**实际尝试落点** —— 本地过滤器全部通过、凭据序列
                // 就绪、**闸获取成功之后**(闸读取/排队失败分支不再空耗权重)、路由
                // 真正发起出站尝试之前才记一次轮转;计划期(select_order)纯 peek:
                // 尝试了谁,谁的一票才入账。
                // PRASEODYMIUM_V1 D4:同腿重试计数(per attempt 循环重置于每候选)
                let mut same_leg_consumed: i64 = 0;
                let mut route_charged = false;
                for attempt in attempts {
                    // UNBITRIUM_V1 D4(业主令⑦⑩):单请求尝试总数上限 —— 达到即停,
                    // 落到耗尽终态(503 no_available_upstream / 客户端错如实)。
                    if attempts_consumed >= rematch_max {
                        break 'routes;
                    }
                    let mut capacity_permit = match self.acquire_capacity(route.id, &attempt) {
                        Ok(permit) => permit,
                        Err(error) => {
                            if error.error.code.as_deref() == Some("provider_capacity_exhausted") {
                                capacity_blocked = true;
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
                    // MOSCOVIUM_V1 D1:本尝试身份(轨迹/呈现两用;同迭代内复用)。
                    let who = AttemptRef {
                        physical_model_id: pm.id,
                        channel_id: channel.id,
                        endpoint_id: attempt.endpoint_id,
                        credential_id: attempt.credential_id,
                        producer_user_id: attempt.owner_user_id.clone(),
                        // UNTRITRIUM 批3R(Q7):出站端点路径真值随尝试开站落库。
                        upstream_path: egress_upstream_path(
                            &attempt.credential.base_url,
                            egress,
                            EgressOp::Chat,
                            &physical.name,
                            request.stream,
                        ),
                    };
                    // RECTIFY_V1 D4(wire 锚)+ UNBITRIUM_V1 D2(跨方言清 raw_body)
                    // 的差量改写单源;深载荷由每请求单次克隆共享(A-T2)。
                    rewrite_chat_upstream(
                        &mut upstream_req,
                        request,
                        &physical.name,
                        egress,
                        ingress,
                    );
                    // HYDRARGYUM_V1 D4(第七十次业主令① / 审计 L-14):`max_tokens`
                    // 协议收敛事实**逐请求入决策链** —— 此前是驱动内无声改写(客户端参数
                    // 被改而无人知晓)。判据 = 驱动声明(声明 = 实现同源);未收敛 = 零行。
                    if let Some(converged) = driver
                        .max_tokens_convergence()
                        .and_then(|c| c.describe(request.max_tokens))
                    {
                        self.emit_decision(DecisionKey {
                            request_id: request_id.to_string(),
                            vm_id: Some(vm.id),
                            layer: DecisionLayer::Attempt,
                            route_id: Some(route_id),
                            channel_id: Some(channel.id),
                            endpoint_id: attempt.endpoint_id,
                            credential_id: attempt.credential_id,
                            action: DecisionAction::Converge,
                            failure_class: None,
                            rule_id: None,
                            detail: Some(format!("max_tokens {converged}")),
                            elapsed_ms: None,
                        })
                        .await;
                    }

                    if request.stream {
                        // GALLIUM_V1 D4(V149):出站锚点 = **发送前**(attempt 循环内)。
                        // 旧形态锚在 wrap_stream 内部(上游响应头已收之后),建连+排队+TTFB
                        // 整段漏计 —— 生产实测 ttft 低估约两个数量级(GP-08,duration−latency
                        // 100% 为正)。ttft 与 latency 自此共用本锚;失败腿以 elapsed 落
                        // attempt_ms(D3:失败行 latency_ms = 该次尝试实测耗时)。
                        let upstream_started = Instant::now();
                        self.begin_attempt(
                            request_id,
                            user_id,
                            request.max_tokens,
                            &vm,
                            &who,
                            &mut balance_gate_done,
                        )
                        .await?;
                        let idle_for_prime = self.stream_idle_timeout().await;
                        // WO-150 T3(业主令⑤):prime(**首语义输出前缓冲**)从
                        // 「响应头发出前」移入流体内 —— 旧形在 prime 期间客户端
                        // 零字节,思考模型 TTFB 超反代读超时即被切断(根因 A5a,
                        // 「Responses 流每次客户端中断」的主因)。现建流成功即
                        // 受理响应(头先发),prime 在流体内进行,静默期发 `: ping`
                        // 心跳保活;prime 失败如实以流内错误帧上报(响应已承诺,
                        // 不再换腿 —— 见 wrap_stream 内 prime 段)。
                        let stream_result = tokio::time::timeout(policy.request, async {
                            driver
                                .invoke_stream(
                                    &attempt.credential,
                                    &physical,
                                    &upstream_req,
                                    egress,
                                    &policy,
                                )
                                .await
                        })
                        .await
                        .unwrap_or_else(|_| {
                            Err(DriverError::Transport(
                                "stream establishment timed out".into(),
                            ))
                        });
                        let stream_result = match stream_result {
                            Ok(handle) => match guardrails.as_ref() {
                                Some(guard) if guard.needs_output_buffer() => {
                                    match guard_stream(guard, &self.pool, &guard_ctx, handle).await
                                    {
                                        Ok(handle) => Ok(handle),
                                        Err(_) => Err(DriverError::RouteRefused(
                                            hermes_core_drivers::fault::RouteRefusal::requirements(
                                                "guardrail_output",
                                            ),
                                        )),
                                    }
                                }
                                _ => Ok(handle),
                            },
                            Err(error) => Err(error),
                        };
                        match stream_result {
                            Ok(handle) => {
                                // GERMANIUM_V1 D1:单号必须在 handle 被移走前取走。
                                let upstream_rid = handle.upstream_request_id.clone();
                                // YTTRIUM_V1 D1.3(V231):建流成功 = 该腿三层键闭合
                                // (HalfOpen 探测成功 → Closed;streak 清零)。
                                // PRASEODYMIUM_V1 D1:在途计数 +1(least_inflight 观测;
                                // 流尾 -1 由 wrap_stream 侧 Drop 同径 —— enter/leave
                                // 成对,异常路径经 Drop 兜底)。
                                // MOSCOVIUM_V1 D1:尝试收站(成功承接)+ 响应中。
                                self.live_attempt_end(
                                    request_id,
                                    who.clone(),
                                    true,
                                    Some(i64::from(handle.status)),
                                    Some(200),
                                    None,
                                    None,
                                    None,
                                    upstream_started,
                                )
                                .await?;
                                self.reporter
                                    .transition(request_id, InflightState::Responding, None)
                                    .await
                                    .map_err(lifecycle_error)?;
                                // 在途许可从出站前移动到流所有者，不重复占槽。
                                self.record_leg_success(
                                    channel.id,
                                    Some(pm.id),
                                    attempt.endpoint_id,
                                    attempt.credential_id,
                                    Some(&rt.params),
                                );
                                // 首字节已就绪,不再做接入点转移;计费 tee 内嵌。
                                // 实例/凭证供给许可随上游流存活，不涉及用户计划。
                                if let Some(model) = model_permit.take() {
                                    capacity_permit.attach_model(model);
                                }
                                return Ok(InvokeOutcome::Stream(
                                    self.wrap_stream(
                                        handle,
                                        user_id.to_string(),
                                        client_ip,
                                        api_key_id,
                                        &vm,
                                        pm.id,
                                        channel.id,
                                        attempt.credential_id,
                                        request_id,
                                        // APOGEE_V1 D6.2:每流建立读 settings 空闲键
                                        idle_for_prime,
                                        admitted,
                                        upstream_started,
                                        user_agent,
                                        upstream_rid,
                                        // SELENIUM_V1 D5(V177):三伴随随流落账(Drop 兜底行同吃)
                                        &facts,
                                        // MENDELEVIUM_V1 D2(令⑧⑨):生产腿 = 凭证提交者 ×
                                        // 平台模型收购费率快照(改判 RADON_V1 Q-1)。
                                        attempt
                                            .owner_user_id
                                            .clone()
                                            .map(|uid| (uid, vm.price_book())),
                                        // PRASEODYMIUM_V1 D1:least_inflight 在途计数
                                        Some(capacity_permit),
                                        // WO-149 T2:流式终态哨(泵任务 ⇄ 计费流共享)
                                        terminal_seen,
                                        // WO-149 T4:流量计数器(泵任务 ⇄ 流尾行共享)
                                        traffic,
                                        // RHENIUM_V1 T1.2:入口方言(流尾终帧对齐)
                                        ingress,
                                    ),
                                ));
                            }
                            Err(e) => {
                                self.metrics.record_upstream_error();
                                // UNBITRIUM_V1 D4(业主令⑤⑪):200-空流(首字节前无语义
                                // 输出)受开关控制 —— 关闭时仍按失败记账,但不换腿。
                                let empty_hit = is_empty_success_driver_error(&e);
                                let mut ge = map_driver_error(e, driver.manifest().error_signals);
                                if empty_hit && !rematch_on_empty {
                                    ge = ge.with_no_rematch();
                                }
                                let route_refusal = is_route_refusal(&ge);
                                // PRASEODYMIUM_V1 D6(ADR-P3):DB 规则表一线改写(命中计数
                                // 异步 +1;rule_id 随决策链落账)。候选实例拒绝是平台路由
                                // 事实，不接受管理员规则改写回客户端内容拒绝。
                                let rule_hit = if route_refusal {
                                    None
                                } else {
                                    match_error_rule(&rt, &ge, &rt.rules).map(|r| {
                                        apply_rule_class(&mut ge, r);
                                        r.id
                                    })
                                };
                                if let Some(rid) = rule_hit {
                                    // NEPTUNIUM_V1 D10c(业主令⑧ / 审计 S-03):命中计数改为
                                    // **进程内聚合** —— 每请求零 spawn、零 DB 写(旧形 = 一枚
                                    // 无界 spawn + 一次独立写);由既有维护闸按间隔合并成一条
                                    // set-based UPDATE(写窗口数 = f(时间) 而非 f(请求数))。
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
                                    upstream_started,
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
                                            Some(upstream_started.elapsed().as_millis() as i64),
                                        ),
                                        &facts,
                                        Some(&vm),
                                    )
                                    .await?;
                                    return Err(ge);
                                }
                                if route_refusal {
                                    if last_err.as_ref().is_some_and(|e| !is_route_refusal(e)) {
                                        // 已有真实上游错误时保留它，不被路由拒绝覆盖。
                                    } else {
                                        last_err = Some(ge.clone());
                                        last_leg = Some(leg);
                                    }
                                    if is_requirement_refusal(&ge) {
                                        refused_channels.push(channel.id);
                                    }
                                    break;
                                }
                                // CADMIUM_V1 R5(V144):容量/凭据/配额/传输类失败 → 降级这条腿一段时间
                                // (PRASEODYMIUM_V1 D3:v2 开 = 参数化公式,关 = 旧公式直通)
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
                                // PRASEODYMIUM_V1 D5:429 细分归因 → 账号窗(TTL/禁用)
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
                                        elapsed_ms: Some(
                                            upstream_started.elapsed().as_millis() as i64
                                        ),
                                    })
                                    .await;
                                }
                                last_leg = Some(leg);
                                last_err = Some(ge);
                                continue;
                            }
                        }
                    }

                    let start = Instant::now();
                    self.begin_attempt(
                        request_id,
                        user_id,
                        request.max_tokens,
                        &vm,
                        &who,
                        &mut balance_gate_done,
                    )
                    .await?;
                    let mut result = driver
                        .invoke(
                            &attempt.credential,
                            &physical,
                            &upstream_req,
                            egress,
                            &policy,
                        )
                        .await
                        .and_then(|resp| {
                            // MEITNERIUM_V1 D4(M17):成功信封形状 + 非流式语义完整性
                            // 双校验(空 content 成功 ⇒ ParseResponse 候选换腿)。
                            validate_success_envelope(&resp)?;
                            validate_non_stream_semantics(&resp)?;
                            Ok(resp)
                        });
                    if let Ok(resp) = result.as_ref() {
                        if let Some(guard) = guardrails.as_ref() {
                            if guard.needs_output_buffer() {
                                let output_text = serde_json::to_string(resp).unwrap_or_default();
                                let decision = guard
                                    .evaluate(&self.pool, &guard_ctx, Stage::Output, &output_text)
                                    .await;
                                if decision.blocked {
                                    result = Err(DriverError::RouteRefused(
                                        hermes_core_drivers::fault::RouteRefusal::requirements(
                                            "guardrail_output",
                                        ),
                                    ));
                                }
                            }
                        }
                    }
                    match result {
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
                            // 5. 计算费用(CALIBER_V1 D3:1M 三价含缓存拆分;
                            // PRISM_V1 D1:× 倍率,`hermes_router_commerce::billing::cost_micros` 唯一计算点)
                            // CADMIUM_V1 V-017(业主点名「报成功却 0 token」):非流式腿的
                            // 计量原样取上游 `usage`,而免费/边缘上游常**整份不回 usage**
                            // ⇒ 旧形态按 0 计费 0 落账,客户端却拿到完整回答
                            // (生产 30 天 386 条此类行,平均耗时 3.8s~244s = 真在生成)。
                            // 补与流式腿同一档估算(单源 `wire::estimated_completion_tokens`)。
                            // GALLIUM_V1 D9(V150):估算档施加位 → usage_estimated 诚实位
                            let usage_estimated = i64::from(
                                resp.usage_estimated
                                    || (resp.prompt_tokens == 0 && resp.completion_tokens == 0),
                            );
                            let latency_ms = start.elapsed().as_millis() as i64;
                            // TOPAZ_V1 D1:双层计费(应付 = 定价×倍率;实付按订阅含额度分叉)
                            let metering = hermes_router_commerce::billing::TokenMetering {
                                prompt: i64::from(resp.prompt_tokens),
                                completion: i64::from(resp.completion_tokens),
                                cached: i64::from(resp.cached_tokens),
                                cache_write: i64::from(resp.cache_write_tokens),
                                cache_write_1h: i64::from(resp.cache_write_1h_tokens),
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
                                Some(&rt.params),
                            );
                            // 6. 构造日志并写入(异步,不阻塞响应;BP §6.2;P-9 决策面事实)
                            self.reporter
                                .finalize(self.success_usage_record(
                                    request_id,
                                    user_id,
                                    api_key_id,
                                    &vm,
                                    pm,
                                    channel,
                                    &attempt,
                                    &resp,
                                    &quote,
                                    producer.as_ref(),
                                    &snap,
                                    &facts,
                                    usage_estimated,
                                    latency_ms,
                                    admitted,
                                    user_agent,
                                    client_ip,
                                    live_trail,
                                ))
                                .await
                                .map_err(lifecycle_error)?;
                            return Ok(InvokeOutcome::Json(Box::new(resp)));
                        }
                        Err(e) => {
                            self.metrics.record_upstream_error();
                            // UNBITRIUM_V1 D4(业主令⑤⑪):200-空回复(语义完整性校验命中)
                            // 受开关控制 —— 关闭时仍按失败记账,但不换腿。
                            let empty_hit = is_empty_success_driver_error(&e);
                            let mut ge = map_driver_error(e, driver.manifest().error_signals);
                            if empty_hit && !rematch_on_empty {
                                ge = ge.with_no_rematch();
                            }
                            let route_refusal = is_route_refusal(&ge);
                            // PRASEODYMIUM_V1 D6(ADR-P3):DB 规则表一线改写(chat 非流臂)。
                            // 候选实例拒绝不可被管理员规则改写回客户端内容拒绝。
                            let rule_hit = if route_refusal {
                                None
                            } else {
                                match_error_rule(&rt, &ge, &rt.rules).map(|r| {
                                    apply_rule_class(&mut ge, r);
                                    r.id
                                })
                            };
                            if let Some(rid) = rule_hit {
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
                            // 客户端错误(4xx)不 failover,直接透传并记错误日志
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
                                "upstream candidate failed, trying next endpoint/route"
                            );
                            if route_refusal {
                                tracing::info!(
                                    physical_model_id = pm.id,
                                    channel_id = channel.id,
                                    requirement = is_requirement_refusal(&ge),
                                    "candidate refused route; advancing"
                                );
                                if last_err.as_ref().is_some_and(|e| !is_route_refusal(e)) {
                                    // 已有真实上游错误时保留它，不被路由拒绝覆盖。
                                } else {
                                    last_err = Some(ge.clone());
                                    last_leg = Some(leg);
                                }
                                if is_requirement_refusal(&ge) {
                                    refused_channels.push(channel.id);
                                }
                                break;
                            }
                            // CADMIUM_V1 R5(V144):容量/凭据/配额/传输类失败 → 降级这条腿一段时间
                            // (PRASEODYMIUM_V1 D3:v2 开 = 参数化公式,关 = 旧公式直通)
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
                            // PRASEODYMIUM_V1 D5:429 细分归因 → 账号窗(TTL/禁用)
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
                            // PRASEODYMIUM_V1 D4(ADR-P5):同腿瞬态重试 —— 瞬态类
                            // (Transport/Parse)在预算内原 Key 原接入点重打一次(AC-RG7);
                            // 换腿路径零 sleep(V-RG7),仅此内联重试,不等待。
                            if attempt.capacity.credential_cooldown_secs == 0
                                && Self::should_retry_same_leg(
                                    &ge,
                                    &rt,
                                    same_leg_consumed,
                                    admitted.elapsed().as_millis() as i64,
                                )
                            {
                                capacity_permit = match self.acquire_capacity(route.id, &attempt) {
                                    Ok(permit) => permit,
                                    Err(_) => {
                                        last_leg = Some(leg);
                                        last_err = Some(ge);
                                        continue;
                                    }
                                };
                                same_leg_consumed += 1;
                                self.emit_decision(DecisionKey {
                                    request_id: request_id.to_string(),
                                    vm_id: Some(vm.id),
                                    layer: DecisionLayer::Attempt,
                                    route_id: Some(route.id),
                                    channel_id: Some(channel.id),
                                    endpoint_id: attempt.endpoint_id,
                                    credential_id: attempt.credential_id,
                                    action: DecisionAction::RetrySame,
                                    failure_class: ge.fault.clone(),
                                    rule_id: rule_hit,
                                    detail: Some("transient same-leg retry".into()),
                                    elapsed_ms: Some(start.elapsed().as_millis() as i64),
                                })
                                .await;
                                let start_retry = Instant::now();
                                self.begin_attempt(
                                    request_id,
                                    user_id,
                                    request.max_tokens,
                                    &vm,
                                    &who,
                                    &mut balance_gate_done,
                                )
                                .await?;
                                let result = driver
                                    .invoke(
                                        &attempt.credential,
                                        &physical,
                                        &upstream_req,
                                        egress,
                                        &policy,
                                    )
                                    .await
                                    .and_then(|resp| {
                                        // MEITNERIUM_V1 D4(M17):成功信封形状 + 非流式语义完整性
                                        // 双校验(空 content 成功 ⇒ ParseResponse 候选换腿)。
                                        validate_success_envelope(&resp)?;
                                        validate_non_stream_semantics(&resp)?;
                                        Ok(resp)
                                    });
                                match result {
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
                                            start_retry,
                                        )
                                        .await?;
                                        self.reporter
                                            .transition(request_id, InflightState::Settling, None)
                                            .await
                                            .map_err(lifecycle_error)?;
                                        // MOSCOVIUM_V1 D2:收站取回轨迹(随行落 call_matches)。
                                        let live_trail = Vec::new();
                                        let usage_estimated = i64::from(
                                            resp.usage_estimated
                                                || (resp.prompt_tokens == 0
                                                    && resp.completion_tokens == 0),
                                        );
                                        let latency_ms = start_retry.elapsed().as_millis() as i64;
                                        let metering =
                                            hermes_router_commerce::billing::TokenMetering {
                                                prompt: i64::from(resp.prompt_tokens),
                                                completion: i64::from(resp.completion_tokens),
                                                cached: i64::from(resp.cached_tokens),
                                                cache_write: i64::from(resp.cache_write_tokens),
                                                cache_write_1h: i64::from(
                                                    resp.cache_write_1h_tokens,
                                                ),
                                            };
                                        let book = vm.price_book();
                                        let quote = hermes_router_commerce::billing::quote_micros(
                                            &metering, &book,
                                        );
                                        // FLEROVIUM D3:生产者 = 凭证提交者;有身份即记录生产腿
                                        let producer =
                                            attempt.owner_user_id.as_ref().map(|uid| ProducerLeg {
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
                                        self.record_leg_success(
                                            channel.id,
                                            Some(pm.id),
                                            attempt.endpoint_id,
                                            attempt.credential_id,
                                            Some(&rt.params),
                                        );
                                        self.reporter
                                            .finalize(self.success_usage_record(
                                                request_id,
                                                user_id,
                                                api_key_id,
                                                &vm,
                                                pm,
                                                channel,
                                                &attempt,
                                                &resp,
                                                &quote,
                                                producer.as_ref(),
                                                &snap,
                                                &facts,
                                                usage_estimated,
                                                latency_ms,
                                                admitted,
                                                user_agent,
                                                client_ip,
                                                live_trail,
                                            ))
                                            .await
                                            .map_err(lifecycle_error)?;
                                        return Ok(InvokeOutcome::Json(Box::new(resp)));
                                    }
                                    Err(error) => {
                                        // UNBITRIUM_V1 D4:同腿重试腿上的空回复同样吃开关。
                                        let empty_hit = is_empty_success_driver_error(&error);
                                        ge = map_driver_error(
                                            error,
                                            driver.manifest().error_signals,
                                        );
                                        if empty_hit && !rematch_on_empty {
                                            ge = ge.with_no_rematch();
                                        }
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
                                            start_retry,
                                        )
                                        .await?;
                                        // 同腿重试仍败 ⇒ 落入正常换腿路径(last_err 已置)
                                    }
                                }
                            }
                            if is_route_refusal(&ge) {
                                if last_err.as_ref().is_some_and(|e| !is_route_refusal(e)) {
                                    // 已有真实上游错误时保留它，不被路由拒绝覆盖。
                                } else {
                                    last_err = Some(ge.clone());
                                    last_leg = Some(leg);
                                }
                                if is_requirement_refusal(&ge) {
                                    refused_channels.push(channel.id);
                                }
                                break;
                            }
                            last_leg = Some(leg);
                            last_err = Some(ge);
                            continue;
                        }
                    }
                }
                // 该路由的全部接入点耗尽 → 下一路由候选
                continue 'routes;
            }

            if capacity_blocked {
                last_err = Some(GatewayError::provider_capacity_exhausted());
            }
        }

        // 全部候选失败:保留最后一个上游错误;候选尽为本地过滤时归因。
        // CALIBER_V1 D5:存在路由但无原生协议候选 → 400 protocol_not_supported_by_model
        // (与 protocol_not_supported_by_vendor 对仗;启用开关即恢复)。
        // ORION_V1 D14:文案 settings 化;候选全停用 → 503 新稳定 code `model_inactive`。
        let e = match last_err {
            // 候选繁忙/要求不符拒绝都只表达“没有可用上游”，不伪装成用户请求被拒。
            Some(e) if is_candidate_busy(&e) || is_route_refusal(&e) => {
                no_available_upstream_error()
            }
            Some(e) => e,
            None => {
                // 归因优先级:数据腐坏 > 协议门禁 > 候选停用 > 配置缺陷。
                if skipped_missing_target > 0 {
                    GatewayError::new(
                        axum::http::StatusCode::SERVICE_UNAVAILABLE,
                        openai::ApiError::new(
                            "A route on this model references a missing target; repair the route or re-seed the affected entity.",
                            openai::ERROR_TYPE_SERVER,
                        )
                        .with_code("route_target_missing"),
                    )
                } else if skipped_protocol > 0 {
                    self.err_protocol_unsupported_by_model(ingress.as_str())
                        .await
                } else if skipped_inactive > 0 {
                    self.err_model_inactive().await
                } else {
                    // VELUM_V1 D4(VE-04):专属码而非共用 upstream_unavailable ——
                    // 这是**平台配置缺陷**(路由存在却无可用候选),与「上游坏了」
                    // 对用户/运维是不同结论。UNBITRIUM D4:502 → 503(服务不可用
                    // 语义;502 保留给「上游应答不可读」)。
                    GatewayError::service_unavailable(
                        "No available upstream is able to serve this request right now.",
                    )
                    .with_code("no_available_upstream")
                }
            }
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
    /// 流式计费包装:字节透传给客户端,流结束时读用量槽并强制落日志。
    /// 计费逻辑内聚于 invoker,句柄离开本模块即已绑定记账 —— 无法绕过。
    /// 客户端中途断连(流被 drop)时由 `StreamBilling` 的 Drop 兜底落账,
    /// 保证"用量零丢失"不变量:正常路径与 Drop 路径经 `settled` 抢占,恰好一方记账。
    #[allow(clippy::too_many_arguments)]
    fn wrap_stream(
        &self,
        handle: StreamHandle,
        user_id: String,
        client_ip: &str,
        api_key_id: Option<i64>,
        vm: &virtual_models::VirtualModelRow,
        pm_id: i64,
        channel_id: i64,
        credential_id: Option<i64>,
        request_id: &str,
        // APOGEE_V1 D6.2:空闲超时 = settings 键每流建立读取(调用点 await 后传入)
        idle: Duration,
        // OSMIUM_V1 D10:网关受理锚点(= `duration_ms` 起点,与 `upstream_started`
        // 的上流锚点互异)
        admitted: Instant,
        // GALLIUM_V1 D4(V149):出站锚点 = attempt 循环内 `invoke_stream` 调用**前**,
        // ttft 与 latency 的共同起点(含建连+TTFB;旧形态锚在响应头已收后 = GP-08)
        upstream_started: Instant,
        // GERMANIUM_V1 D1(V156):客户端上下文随流落账(Drop 兜底行同吃)
        user_agent: &str,
        upstream_request_id: Option<String>,
        // SELENIUM_V1 D5(V177):三伴随随流落账(流尾行 + Drop 兜底行共用)
        facts: &RequestFacts,
        // AURUM_V2 D2:生产者分账快照（用户 id + 价格书；None = 无生产者腿）
        producer: Option<(String, hermes_router_commerce::billing::PriceBook)>,
        // PRASEODYMIUM_V1 D1:least_inflight 计数句柄(route_id;None = 不计数)
        inflight: Option<CapacityPermit>,
        // WO-149 T2:流式终态哨(泵任务 ⇄ 计费流共享;置位后断开不中断 finalize)
        terminal_seen: Arc<std::sync::atomic::AtomicBool>,
        // WO-149 T4:流量计数器(泵任务累计 → 流尾行回填)
        traffic: StreamTraffic,
        // RHENIUM_V1 T1.2:入口方言 —— 流尾终帧必须与客户端方言一致。
        ingress: Protocol,
    ) -> StreamHandle {
        let reporter = self.reporter.clone();
        // UNQUADPENTIUM_V1 令⑤:估算计费开关随流快照(move 块内不可及 self)。
        let bill_estimated = self.gateway_settings.load().billing_bill_estimated_usage == 1;
        // LUTETIUM_V2 D3:结算池(生成器 + Drop 兜底共用;两处均 'static)
        let request_id = request_id.to_string();
        let client_ip = client_ip.to_string();
        let user_agent = user_agent.to_string();
        let facts = facts.clone();
        let vm_id = vm.id;
        // LAWRENCIUM_V1 D5:价格书按调用快照(基准价 + 双倍率;唯一算术位 =
        // `commerce::billing::quote_micros`)
        let book = vm.price_book();
        // LAWRENCIUM_V1 D6(令⑩):流式两条出口同吃 payer 快照
        let payer = settlement_payer(vm);
        let price_version_id = vm.price_version_id;
        // RHENIUM_V1 T1.3(业主裁决):流式**无总时长上限** —— 只有 idle 超时
        // (nginx `proxy_read_timeout` 语义);长 Agent 任务不再被 600s 腰斩。
        // HORIZON_V1 D11:TTFT 一次性闩锁(请求域,起点 = 出站发送,D4/V149)。
        // 流式首个内容帧单写,正常落账与 Drop 兜底共享读取;未闩锁 → NULL(V-6)。
        let ttft: Arc<OnceLock<i64>> = Arc::new(OnceLock::new());
        let actual_upstream_status = i64::from(handle.status);
        let usage_slot = handle.usage.clone();
        // INDIUM_V1 D3(V212):首字判据 = 协议腿置位的 `first_content` 哨
        // (真正解析帧的一方给「是不是内容」的事实;本函数持计时锚
        // `upstream_started`,V149 出站锚点语义不变)。旧形为字节级帧启发,
        // 把 `delta:{role}` 空内容首帧判成首字 ⇒ ttft 系统性谎报。
        let first_content = handle.first_content.clone();
        // 生成器按 move 捕获 ⇒ 哨兵拆两份(读腿 / 重装句柄各一)。
        let first_content_gen = first_content.clone();
        let mut inner = handle.body;
        // GALLIUM_V1 D13(V-019/GP-07):网关侧已透传字符计数 —— 断连落账时
        // usage 槽可能为空(终帧永不到),以同一估算档按已透传字符补全。

        let mut billing = StreamBilling { inflight };
        // CADMIUM_V1 R7:流内终态也要进 `/metrics`(生成器持 'static,故克隆计数器组)
        let metrics = self.metrics.clone();

        // 流生成器按 move 捕获 ⇒ 单号先克隆一份供流内终态行使用。
        let stream_rid = upstream_request_id.clone();
        // MOSCOVIUM_V1 D2:流内终态收站句柄(轨迹随流尾行落 call_matches;
        // Drop 兜底行同吃 —— 收站幂等,两出口恰一方取回)。
        let body = async_stream::stream! {
            // CADMIUM_V1 R7(V141 / V-004):流内终态 ∈ {正常收尾, 上游造成}。
            // 旧形态只有「空闲超时」记 ERROR —— 上游在流里回 error 信封时
            // `timed_out` 被显式置回 false ⇒ 落一行 SUCCESS,账本对「上游半途坏」
            // 与「正常收尾」给同一个答案(平台成功率被虚高;V-004 的 P0 半区)。
            // 客户端断连不在这里记:那是 `StreamBilling::drop`(主责域 = client)。
            // (稳定码, 文案, 主责域)——HYDRARGYUM_V1 D7b(V-012):来源随分支事实,
            // 不再由消费点硬编码(平台空闲超时 ⇄ 上游流内错误是两件事)。
            let mut settle: Option<(String, String, &'static str)> = None;
            // IRIDIUM_V1 D3.1(IR-R10 / 令⑮):**应用层 SSE 心跳**。任何开启
            // `proxy_buffering` 的反代都会把「思考期零字节」判成读超时并切断
            // 上游链(`proxy_read_timeout=60s`),网关侧只看到 body 被 Drop ⇒
            // 落成 `client_disconnected`(把代理/平台问题算在客户端头上)。
            // 心跳帧是 SSE 注释(`: ping`),按 RFC 被所有客户端与解析器忽略,
            // 不计入 content / `sent_chars` / 计费解析,但让代理始终有字节可读。
            let heartbeat = (idle / 3).clamp(Duration::from_secs(1), Duration::from_secs(20));
            let mut last_frame = Instant::now();
            let mut terminal = StreamTerminal::default();
            let mut record_gate = SseRecordGate::default();

            // ── WO-150 T3(业主令⑤):prime 期移入流体(响应头已发)──────────
            // RHENIUM_V1 T1.4:首语义输出前**不再缓冲** —— 收到即下发,心跳只补
            // 静默;旧形态最多攒 256 KiB 且失败时整批丢弃(= 首字延迟 + 空 200)。
            // 首帧前错误仍如实落 settle;响应已承诺,不再换腿。
            let mut prime_err_frame = false;
            let mut prime_text = String::new();
            'prime: loop {
                match tokio::time::timeout(heartbeat, inner.next()).await {
                    Ok(Some(Ok(chunk))) => {
                        last_frame = Instant::now();
                        // 首帧前错误扫描(单源 = `prime_line_error`,跨 chunk 攒行):
                        // 成功信封内错误 / response.failed|error 事件 ⇒ 如实失败。
                        prime_text.push_str(&String::from_utf8_lossy(&chunk));
                        // RHENIUM_V1 T1.7:无换行超长行是异常上游/攻击面 —— 有界失败。
                        if prime_text.len() > 1024 * 1024 {
                            settle = Some((
                                "upstream_stream_too_large".into(),
                                "upstream SSE line exceeds 1 MiB limit".into(),
                                "upstream",
                            ));
                            prime_err_frame = true;
                            break 'prime;
                        }
                        while let Some(pos) = prime_text.find('\n') {
                            let line: String = prime_text.drain(..=pos).collect();
                            let payload = line.trim();
                            let payload = payload
                                .strip_prefix("data:")
                                .map(str::trim)
                                .unwrap_or(payload);
                            if payload.is_empty() || payload == "[DONE]" {
                                continue;
                            }
                            if let Some(msg) = prime_line_error(payload) {
                                settle = Some((
                                    "upstream_stream_error".into(),
                                    msg,
                                    "upstream",
                                ));
                                prime_err_frame = true;
                                break 'prime;
                            }
                        }
                        // RHENIUM_V1 T1.4 + T1.2:收到即下发(不再攒批),但按
                        // SSE 记录边界先判错误 —— 上游错误记录整条丢弃。
                        let mut bad = false;
                        for record in record_gate.feed(&chunk) {
                            terminal.feed(&record);
                            if terminal.failed {
                                bad = true;
                                break;
                            }
                            if terminal.complete {
                                terminal_seen.store(true, Ordering::Release);
                            }
                            if ttft.get().is_none() && first_content_gen.load(Ordering::Relaxed) {
                                let _ = ttft.set(upstream_started.elapsed().as_millis() as i64);
                            }
                            yield Ok(record);
                        }
                        if record_gate.overflowed {
                            settle = Some((
                                "upstream_stream_too_large".into(),
                                "upstream SSE record exceeds 4 MiB limit".into(),
                                "upstream",
                            ));
                            prime_err_frame = true;
                            break 'prime;
                        }
                        if bad {
                            settle = Some(("upstream_stream_error".into(), "upstream stream error".into(), "upstream"));
                            prime_err_frame = true;
                            break 'prime;
                        }
                        if first_content_gen.load(Ordering::Relaxed) {
                            break;
                        }
                    }
                    Ok(Some(Err(e))) => {
                        terminal_seen.store(true, Ordering::Release);
                        settle = Some((
                            e.code.clone().unwrap_or_else(|| "upstream_stream_error".into()),
                            e.message,
                            "upstream",
                        ));
                        prime_err_frame = true;
                        break;
                    }
                    Ok(None) => {
                        settle = Some(("upstream_stream_incomplete".into(), "upstream ended without a completion marker".into(), "upstream"));
                        break;
                    }
                    Err(_) => {
                        // 心跳周期到:仍未到空闲上限 ⇒ 发注释帧续命,继续等上游。
                        if last_frame.elapsed() < idle {
                            yield Ok(Bytes::from_static(b": ping\n\n"));
                            continue;
                        }
                        settle = Some(("stream_idle_timeout".into(), "stream idle timeout".into(), "platform"));
                        break;
                    }
                }
            }
            if prime_err_frame {
                // RHENIUM_V1 T1.2:流内错误统一由流尾**单点**发方言终帧
                // (此处不再自造 OpenAI 形态帧 —— 非 chat 入口会错方言)。
                terminal_seen.store(true, Ordering::Release);
            }
            let prime_failed = settle.is_some();

            loop {
                if prime_failed {
                    // prime 失败:不进主循环(settle 已定,流尾 finalize 如实落账)。
                    break;
                }
                let next = {
                    tokio::time::timeout(heartbeat, inner.next()).await
                };
                match next {
                    Ok(Some(item)) => match item {
                        Ok(bytes) => {
                            last_frame = Instant::now();
                            // HORIZON_V1 D11:首个内容帧闩锁(V-6)—— 判据由协议腿
                            // 的 `first_content` 哨给出(V212),本处只取时刻。
                            // RHENIUM_V1 T1.2:输出对齐 SSE 记录边界,错误记录先判后放行。
                            let mut bad = false;
                            for record in record_gate.feed(&bytes) {
                                terminal.feed(&record);
                                if terminal.failed {
                                    bad = true;
                                    break;
                                }
                                if terminal.complete {
                                    terminal_seen.store(true, Ordering::Release);
                                }
                                if ttft.get().is_none() && first_content_gen.load(Ordering::Relaxed) {
                                    let _ = ttft.set(upstream_started.elapsed().as_millis() as i64);
                                }
                                yield Ok(record);
                            }
                            if record_gate.overflowed {
                                settle = Some((
                                    "upstream_stream_too_large".into(),
                                    "upstream SSE record exceeds 4 MiB limit".into(),
                                    "upstream",
                                ));
                                break;
                            }
                            if bad {
                                terminal_seen.store(true, Ordering::Release);
                                settle = Some(("upstream_stream_error".into(), "upstream stream error".into(), "upstream"));
                                break;
                            }
                        }
                        Err(api_err) => {
                            // 令⑨:流内错误帧只带网关自有码 + 固定文案 —— 上游原始
                            // error 对象(含提供商私有字段/原文)不出线,完整 JSON 经
                            // `settle` 落台账(管理端可见)。RHENIUM_V1 T1.2:帧由流尾
                            // 单点按入口方言发,此处只定 settle。
                            terminal_seen.store(true, Ordering::Release);
                            settle = Some((
                                api_err
                                    .code
                                    .clone()
                                    .unwrap_or_else(|| "upstream_stream_error".to_string()),
                                api_err.message,
                                "upstream",
                            ));
                            break;
                        }
                    },
                    Ok(None) => {
                        // RHENIUM_V1 T1.2:尾记录同样过门(错误记录不出线)。
                        if let Some(record) = record_gate.finish() {
                            terminal.feed(&record);
                            if terminal.failed {
                                settle = Some(("upstream_stream_error".into(), "upstream stream error".into(), "upstream"));
                            } else {
                                yield Ok(record);
                            }
                        }
                        break;
                    }
                    Err(_) => {
                        // 心跳周期到:仍未到空闲上限 ⇒ 发注释帧续命,继续等上游。
                        if last_frame.elapsed() < idle {
                            yield Ok(Bytes::from_static(b": ping\n\n"));
                            continue;
                        }
                        // HYDRARGYUM_V1 D7b(V-012 / 审计 P1):空闲超时是**平台侧事实**
                        // (网关自己的等待上限),旧形态与上游流内错误共用硬编码 `upstream`
                        // ⇒ 平台超时被记成上游故障。归域随分支事实落账。
                        settle = Some((
                            "stream_idle_timeout".to_string(),
                            "stream idle timeout".to_string(),
                            "platform",
                        ));
                        break;
                    }
                }
            }
            // RHENIUM_V1 T1.2:超时/上游错误路径的尾记录也要过门(仍不出线上游错误)。
            if let Some(record) = record_gate.finish() {
                terminal.feed(&record);
                if terminal.failed {
                    settle = Some(("upstream_stream_error".into(), "upstream stream error".into(), "upstream"));
                } else {
                    yield Ok(record);
                }
            }
            drop(inner);
            terminal.finish();
            if settle.is_none() && !terminal.complete {
                settle = Some(("upstream_stream_incomplete".into(), "upstream ended without a completion marker".into(), "upstream"));
            }
            if terminal.failed { settle = Some(("upstream_stream_error".into(), "upstream stream failed".into(), "upstream")); }
            // RHENIUM_V1 T1.2:非正常收尾**必发方言终帧** —— 客户端拿到本方言的
            // 终止事件才能收敛;禁静默 EOF,禁伪造 `end_turn`/`STOP`。
            if let Some((code, _, _)) = settle.as_ref() {
                yield Ok(dialect_terminal(ingress, code));
            }

            if let Some(mut permit) = billing.inflight.take() {
                permit.finish(settle.as_ref().is_some_and(|(_, _, source)| *source == "upstream"));
            }
            // 记账:先投递(成功行入队),再置 settled。若恰在两步之间被 drop,
            // Drop 兜底会再投一条同 request_id 的行;落库为 INSERT OR IGNORE,
            // 通道 FIFO 保证成功行先落、兜底行被幂等忽略 → 最终恰好一条正确日志。
            // GALLIUM_V1 D4(V149):latency = 出站发送 → 流尾(上游交互段;
            // 含客户端背压消费,与旧语义的差异只在起点 —— 锚点前移)
            let latency_ms = upstream_started.elapsed().as_millis() as i64;
            // D9/V150:估算诚实位随槽位走(驱动侧估算档置位)。
            // INDIUM_V1 D1-b(V213):收尾径与断连径(Drop 兜底)**同一估算式** ——
            // 旧形收尾径在槽位为空时写 (0,0,0,0) 且估算位 0,而 Drop 径按
            // `sent_chars` 估算 ⇒ 同一条流的两个出口对「上游没报 usage」给出
            // 两个答案,「成功但零量」由此形(现网历史 151 条即此形状的时代
            // 证据)。估算口径不变(`wire::estimated_completion_tokens` 单源)。
            let (prompt, completion, cached, cache_write, cache_write_1h, reasoning, usage_estimated) =
                match usage_slot.take() {
                    Some(u) if !u.estimated => (
                        u.prompt_tokens as i64,
                        u.completion_tokens as i64,
                        u.cached_tokens as i64,
                        u.cache_write_tokens as i64,
                        u.cache_write_1h_tokens as i64,
                        u.reasoning_tokens as i64,
                        i64::from(u.estimated),
                    ),
                    _ => (0, 0, 0, 0, 0, 0, 1)
                };
            // TOPAZ_V1 D1:双层计费(应付 = 定价×倍率;实付按订阅含额度分叉)
            let metering = hermes_router_commerce::billing::TokenMetering {
                prompt,
                completion,
                cached,
                cache_write,
                cache_write_1h,
            };
            let quote = hermes_router_commerce::billing::quote_micros(&metering, &book);
            let producer_leg = producer.as_ref().map(|(uid, _)| ProducerLeg {
                user_id: uid.clone(),
                list_micros: quote.list_micros,
                multiplier_ppm: book.purchase_multiplier_ppm,
                quote_micros: quote.purchase_micros,
            });
            // POLONIUM_V1 D8b(令⑥):流尾结算(成功/流内错误同径;实付 0 = 无扣款,
            // 幂等锚仍落一条 amount 0 的 usage 流水)
            // LAWRENCIUM_V1 D6:payer/payee 显式,结算结果回填调用记录
            let payee = settlement_payee(producer_leg.as_ref());
            let settle_outcome = None;
            let snap = settlement_snapshot(
                payer,
                payee,
                quote.sale_micros,
                settle_outcome.as_ref(),
            );
            let status = if settle.is_some() {
                UsageStatus::Error
            } else {
                UsageStatus::Success
            };
            // /metrics 与账本同一口径:旧形态流内错误既不记失败行也不计
            // `upstream_errors_total` ⇒ 两条观测轨一起虚高(AC-20 的同值前提)。
            // 观测口径同归域:只有**上游侧**流内失败计入 upstream_errors
            // (平台空闲超时不是上游故障 —— 同 V-012 的一处两判)
            if settle.as_ref().is_some_and(|(_, _, src)| *src == "upstream") {
                metrics.record_upstream_error();
            }
            // MOSCOVIUM_V1 D2:流内终态收站取回轨迹(断连兜底的取回位在 Drop)。
            let live_trail = Vec::new();
            if let Err(error) = reporter
                .finalize(UsageRecord {
                    request_id,
                    user_id: user_id.clone(),
                    credential_ownership: if producer_leg
                        .as_ref()
                        .is_some_and(|p| p.user_id == user_id)
                    {
                        hermes_router_usage_sqlite::CredentialOwnership::Own
                    } else {
                        hermes_router_usage_sqlite::CredentialOwnership::Other
                    },
                    api_key_id,
                    virtual_model_id: Some(vm_id),
                    physical_model_id: Some(pm_id),
                    channel_id: Some(channel_id),
                    credential_id,
                    prompt_tokens: prompt,
                    completion_tokens: completion,
                    total_tokens: prompt + completion,
                    cached_tokens: cached,
                    cache_write_tokens: cache_write,
                    cache_write_1h_tokens: cache_write_1h,
                    reasoning_tokens: reasoning,
                    list_micros: quote.list_micros,
                    sale_quote_micros: quote.sale_micros,
                    sale_multiplier_ppm: book.sale_multiplier_ppm,
                    purchase_multiplier_ppm: book.purchase_multiplier_ppm,
                    // T3:own 调用零账务腿。
                    production: if producer_leg
                        .as_ref()
                        .is_some_and(|p| p.user_id == user_id)
                    {
                        None
                    } else {
                        producer_leg.as_ref().map(|p| {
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
                    price_version_id,
                    billing_mode: book.base.pricing_mode.as_str(),
                    rate_input_micros: book.base.input_per_mtok,
                    rate_output_micros: book.base.output_per_mtok,
                    rate_cache_read_micros: book.base.cache_per_mtok,
                    rate_cache_write_micros: book.base.cache_write_per_mtok,
                    conversion_json: None,
                    latency_ms: Some(latency_ms),
                    ttft_ms: ttft.get().copied(),
                    duration_ms: Some(admitted.elapsed().as_millis() as i64),
                    usage_estimated,
                    bill_estimated,
                    status,
                    // BARIUM_V1 D2(TG09):流式行 = 200 已建立(落定码语义,TERMS §25);
                    // 流内错误与断连 = 200 + status=error 边界判例(Q-3「200·中断」)。
                    http_status: Some(actual_upstream_status),
                    error_message: settle.as_ref().map(|(_, m, _)| m.clone()),
                    // CADMIUM_V1 R4/R7:流式失败行同样携归因列。主责域单点 =
                    // 「流内终态由上游造成」这一处判定(客户端断连在 Drop 分支);
                    // `upstream_status` 恒 NULL —— 流以 200 建立,网关没有可如实
                    // 上报的上游状态码,填 502 就是伪造。
                    error_code: settle.as_ref().map(|(c, _, _)| c.clone()),
                    // V-012:归域随分支事实(上游流内错误 ⇄ 平台空闲超时),零硬编码
                    error_source: settle.as_ref().map(|(_, _, src)| *src),
                    upstream_status: Some(actual_upstream_status),
                    // GERMANIUM_V1 D1(V156):流内终态行同带客户端上下文。
                    user_agent: user_agent.clone(),
                    upstream_request_id: stream_rid.clone(),
                    // SELENIUM_V1 D5(V177):流式行三伴随(流恒 true)。
                    request_path: facts.path.to_string(),
                    upstream_path: None,
                    stream: Some(1),
                    reasoning_effort: facts.reasoning_effort.clone(),
                    client_ip: client_ip.clone(),
                    // HYDRARGYUM_V1 D7b(令③):成功行无上游错误原文(不伪造)
                    upstream_detail: None,
                    // WO-149 T4(业主令③):真实流量两列 —— 上行 = 请求体(facts 单源);
                    // 下行 = 泵任务计数器(透传字节)。
                    upstream_bytes: facts.request_bytes,
                    downstream_bytes: traffic.sent.load(Ordering::Relaxed) as i64,
                    // MOSCOVIUM_V1 D2(令①):撮合轨迹随行(流尾取回)。
                    video_task: None,
                    matches: live_trail,
                    created_at: hermes_core_primitives::time::now_epoch(),
                }).await { tracing::error!(%error, "stream finalize failed"); }
            // 正常路径已记账,guard drop 为 no-op
            drop(billing);
        };

        StreamHandle {
            status: handle.status,
            body: Box::pin(body),
            usage: handle.usage,
            // 单号自上游句柄透传到网关侧重装的句柄(同一应答的两次包装)。
            upstream_request_id: upstream_request_id.clone(),
            first_content,
            // 直通事实由驱动声明;网关重装句柄不得改写(RHENIUM_V1 T1.1)。
            passthrough: handle.passthrough,
        }
    }
}

/// UNQUADQUADIUM 令④⑤:流式断连径的估算收站(外层生成器持有的 Drop 兜底)。
/// 同一 Drop 内定序:先尽力估算(`cancel_with_usage` = 已透传字节按
/// `wire::estimated_completion_tokens` 单源折算,try_send 尽力入队),再落
/// 裸 Cancel(`RequestGuard` 预留许可,保证终态)。账本两写同幂等律
/// (`WHERE status IS NULL`)⇒ 先到先落、后到零作用;正常收尾由外层生成器
/// 在内层流耗尽后置 settled 旗,兜底零作用。
pub(crate) struct StreamTeardown {
    pub(crate) sent: Arc<std::sync::atomic::AtomicU64>,
    pub(crate) settled: Arc<std::sync::atomic::AtomicBool>,
    pub(crate) reporter: Arc<dyn UsageSink>,
    pub(crate) request_id: String,
    /// 上游流结束时写入的最终 usage；断连时优先于字节估算。
    pub(crate) usage: UsageSlot,
    /// 请求体折算的 prompt 上界估算（无 usage 槽时使用）。
    pub(crate) prompt_estimate: i64,
    pub(crate) owner: Option<RequestGuard>,
}

impl StreamTeardown {
    fn take_delivered(&mut self) -> DeliveredUsage {
        let actual = self
            .usage
            .take()
            .filter(|u| u.prompt_tokens > 0 || u.completion_tokens > 0);
        if let Some(usage) = actual {
            DeliveredUsage {
                prompt: i64::from(usage.prompt_tokens),
                completion: i64::from(usage.completion_tokens),
                estimated: usage.estimated,
            }
        } else {
            let chars = self.sent.load(Ordering::Relaxed) as usize;
            let completion = i64::from(hermes_core_drivers::wire::estimated_completion_tokens(
                chars,
            ));
            DeliveredUsage {
                prompt: self.prompt_estimate,
                completion,
                estimated: true,
            }
        }
    }

    async fn finish_disconnect(&mut self) {
        if self.settled.load(Ordering::Acquire) {
            return;
        }
        let delivered = self.take_delivered();
        if delivered.is_billable() {
            if let Err(e) = self
                .reporter
                .finalize_disconnect(&self.request_id, delivered)
                .await
            {
                tracing::warn!(request_id = %self.request_id, error = %e, "disconnect billing failed");
            }
        }
        self.settled.store(true, Ordering::Release);
    }
}

impl Drop for StreamTeardown {
    fn drop(&mut self) {
        let _ = self.take_delivered();
        drop(self.owner.take());
    }
}

/// 流式计费兜底:流未完成即被 drop(客户端断连/服务端提前终止)时,
/// 在 Drop 中补记一条 error 日志,守住"用量零丢失"不变量。
/// 与正常路径经 `settled` 抢占;同 request_id 落库幂等(INSERT OR IGNORE)。
pub(crate) struct StreamBilling {
    pub(crate) inflight: Option<CapacityPermit>,
}

/// WO-149 T4(业主令③):流式流量计数器(泵任务累计 → 流尾行回填)。
/// `sent` = 全部透传字节(与断连估算同源)。
#[derive(Clone)]
pub(crate) struct StreamTraffic {
    pub(crate) sent: Arc<std::sync::atomic::AtomicU64>,
}

impl Drop for StreamBilling {
    fn drop(&mut self) {
        if let Some(mut permit) = self.inflight.take() {
            permit.finish(false);
        }
    }
}

#[derive(Default)]
pub(crate) struct StreamTerminal {
    pub(crate) parser: hermes_core_drivers::sse::SseSideParser,
    pub(crate) complete: bool,
    pub(crate) failed: bool,
}

impl StreamTerminal {
    fn payload(&mut self, data: &str) {
        if data.trim() == "[DONE]" {
            self.complete = true;
            return;
        }
        // UNTRIQUADIUM_V1 F-B:快速预筛 —— 仅含终止/错误标记的帧才做完整 JSON
        // 解析(内容 delta 帧占绝大多数,逐帧解析是流式路径的最大分配源)。
        // 预筛为超集匹配:凡会置位下方标志的帧必含其一,语义不变。
        if !(data.contains("\"message_stop\"")
            || data.contains("\"response.completed\"")
            || data.contains("\"response.failed\"")
            || data.contains("\"response.incomplete\"")
            || data.contains("finishReason")
            || data.contains("\"error\""))
        {
            return;
        }
        let Ok(v) = serde_json::from_str::<Value>(data) else {
            return;
        };
        let kind = v.get("type").and_then(Value::as_str);
        // 只有**非 null** 的 error 才是错误帧(部分上游每帧都带 `"error": null`)。
        if v.get("error").is_some_and(|e| !e.is_null())
            || matches!(
                kind,
                Some("error" | "response.failed" | "response.incomplete")
            )
        {
            self.failed = true;
        }
        if kind == Some("message_stop")
            || (kind == Some("response.completed")
                && v.pointer("/response/status")
                    .and_then(Value::as_str)
                    .is_none_or(|s| s == "completed"))
        {
            self.complete = true;
        }
        // Gemini streams are canonicalized by the driver; native finishReason also proves a terminal.
        if v.get("candidates")
            .and_then(Value::as_array)
            .is_some_and(|cs| {
                !cs.is_empty()
                    && cs.iter().all(|c| {
                        c.get("finishReason")
                            .and_then(Value::as_str)
                            .is_some_and(|r| matches!(r, "STOP" | "MAX_TOKENS"))
                    })
            })
        {
            self.complete = true;
        }
    }
    pub(crate) fn feed(&mut self, bytes: &[u8]) {
        for p in self.parser.feed_bytes(bytes) {
            self.payload(&p.data);
        }
        if self.parser.overflowed() {
            self.failed = true;
        }
    }
    pub(crate) fn finish(&mut self) {
        if let Some(p) = self.parser.finish() {
            self.payload(&p.data);
        }
    }
}

/// RHENIUM_V1 T1.2:SSE 记录级门 —— 上游 error 记录**不得出线**。
///
/// 直通模式下驱动按字节转发,错误记录会先到达客户端再被终态检测发现。
/// 本门把输出对齐到 SSE 记录边界(空行),先判错误再放行:命中即丢弃整条
/// 记录,由流尾单点发网关方言终帧(ERROR_TAXONOMY_V1 §6)。
#[derive(Default)]
pub(crate) struct SseRecordGate {
    buf: Vec<u8>,
    overflowed: bool,
}

impl SseRecordGate {
    pub(crate) fn feed(&mut self, chunk: &[u8]) -> Vec<Bytes> {
        self.buf.extend_from_slice(chunk);
        let mut out = Vec::new();
        loop {
            let lf = self
                .buf
                .windows(2)
                .position(|w| w == b"\n\n")
                .map(|p| p + 2);
            let crlf = self
                .buf
                .windows(4)
                .position(|w| w == b"\r\n\r\n")
                .map(|p| p + 4);
            let end = match (lf, crlf) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (Some(a), None) => Some(a),
                (None, Some(b)) => Some(b),
                (None, None) => None,
            };
            let Some(end) = end else { break };
            out.push(Bytes::from(self.buf.drain(..end).collect::<Vec<_>>()));
        }
        if self.buf.len() > 4 * 1024 * 1024 {
            self.overflowed = true;
            self.buf.clear();
        }
        out
    }

    pub(crate) fn finish(&mut self) -> Option<Bytes> {
        let rest = std::mem::take(&mut self.buf);
        (!rest.is_empty()).then(|| Bytes::from(rest))
    }
}

/// 2xx 业务错误信封识别(PLATINUM_V2 D7 / AT-RT-01)。
///
/// 上游可能用 HTTP 200 承载错误(Anthropic `{type:error,error}`;Responses
/// `{status:failed|cancelled,error}`;部分聚合商 `{error}`)。判失败以便换腿,
/// 不把错误体当成功响应透传。
/// WO-150 T3:prime 期首帧前错误扫描单源(旧 prime_stream 同判据,提纯可测):
/// 成功信封内错误 / `response.failed`|`error` 事件 ⇒ Some(归因消息);正常
/// 增量/空行/[DONE] ⇒ None。调用点 = 流体内 prime 段(逐行;跨 chunk 攒行)。
/// 方言终帧(RHENIUM_V1 T1.2):网关/上游非正常收尾时,让客户端收到**本方言**
/// 的终止事件。文案只取网关固定串,上游原文永不入帧(令⑨ / ERROR_TAXONOMY_V1)。
fn dialect_terminal(ingress: Protocol, code: &str) -> Bytes {
    let message = stream_terminal_message(code);
    let (etype, status) = stream_terminal_type(code);
    match ingress {
        Protocol::OpenAiCompletions => Bytes::from(format!(
            "data: {}\n\ndata: [DONE]\n\n",
            serde_json::json!({"error": {"message": message, "type": etype, "code": code}})
        )),
        Protocol::OpenAiResponses => Bytes::from(format!(
            "event: response.failed\ndata: {}\n\n",
            serde_json::json!({
                "type": "response.failed",
                "response": {"status": "failed", "error": {"code": code, "message": message}}
            })
        )),
        Protocol::AnthropicMessages => Bytes::from(format!(
            "event: error\ndata: {}\n\n",
            serde_json::json!({"type": "error", "error": {"type": etype, "message": message}})
        )),
        Protocol::Gemini => Bytes::from(format!(
            "data: {}\n\n",
            serde_json::json!({"error": {"code": status, "message": message, "status": "UNAVAILABLE"}})
        )),
    }
}

fn stream_terminal_message(code: &str) -> &'static str {
    match code {
        "stream_idle_timeout" => "The model did not produce output within the idle timeout.",
        "request_timeout" => "The request exceeded the gateway time limit.",
        "upstream_stream_incomplete" => "The upstream stream ended before completion.",
        "upstream_stream_too_large" => "The upstream stream exceeded the gateway frame limit.",
        _ => "The upstream service failed while streaming.",
    }
}

fn stream_terminal_type(code: &str) -> (&'static str, u16) {
    let client = matches!(
        code,
        "context_length_exceeded" | "max_tokens_exceeded" | "invalid_param" | "unsupported_feature"
    );
    if client {
        ("invalid_request_error", 400)
    } else {
        ("api_error", 503)
    }
}

pub(crate) fn prime_line_error(payload: &str) -> Option<String> {
    let v = serde_json::from_str::<serde_json::Value>(payload).ok()?;
    success_envelope_error(&v)
        .map(|m| format!("upstream stream failed before output: {m}"))
        .or_else(|| {
            matches!(
                v.get("type").and_then(serde_json::Value::as_str),
                Some("response.failed" | "error")
            )
            .then(|| {
                v.pointer("/response/error/message")
                    .or_else(|| v.pointer("/error/message"))
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("upstream stream failed before output")
                    .to_string()
            })
        })
}

pub(crate) fn success_envelope_error(envelope: &serde_json::Value) -> Option<String> {
    let message_of = |err: &serde_json::Value| -> String {
        err.get("message")
            .and_then(serde_json::Value::as_str)
            .or_else(|| err.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("upstream returned an error envelope with HTTP 2xx")
            .to_string()
    };
    if let Some(err) = envelope.get("error").filter(|e| !e.is_null()) {
        return Some(message_of(err));
    }
    if envelope.get("type").and_then(serde_json::Value::as_str) == Some("error") {
        return Some(message_of(envelope));
    }
    if matches!(
        envelope.get("status").and_then(serde_json::Value::as_str),
        Some("failed" | "cancelled" | "incomplete")
    ) {
        return Some(
            envelope
                .get("error")
                .map(message_of)
                .unwrap_or_else(|| "upstream response status failed/cancelled".to_string()),
        );
    }
    if envelope.get("success").and_then(serde_json::Value::as_bool) == Some(false) {
        return Some("upstream reported success=false".to_string());
    }
    None
}

pub(crate) fn validate_success_envelope(resp: &UnifiedResponse) -> Result<(), DriverError> {
    let Some(env) = &resp.envelope else {
        return Ok(());
    };
    match success_envelope_error(env) {
        Some(msg) => Err(DriverError::ParseResponse(format!(
            "upstream returned a 2xx error envelope: {msg}"
        ))),
        None => Ok(()),
    }
}

/// MEITNERIUM_V1 D4(M17/TG04):非流式**语义完整性**校验 —— 「HTTP 200 即成功」
/// 的残留面:200 + 空 content 且无任何语义输出 ≠ 成功。豁免集:
///   * tool_calls 形态(content 合法为空;finish_reason=tool_calls 同豁免);
///   * reasoning 形态(思考型输出住 envelope 的 reasoning_content/reasoning,
///     `UnifiedResponse.content` 不含它 —— 聚合器分流先例)。
///
/// 命中 ⇒ `ParseResponse`(候选换腿;与流式 `prime_stream`「无语义输出」同判据)。
pub(crate) fn validate_non_stream_semantics(resp: &UnifiedResponse) -> Result<(), DriverError> {
    // FENCE_V1:上游 200 明确拒答（content_filter / message.refusal）不是空成功，
    // 也不是正常答案；归为 ModelRefusal 让通用路由换下一条候选（不冷却）。
    let refusal = resp.finish_reason.as_deref() == Some("content_filter")
        || resp
            .envelope
            .as_ref()
            .and_then(|env| env.pointer("/choices/0/message/refusal"))
            .and_then(serde_json::Value::as_str)
            .is_some_and(|s| !s.trim().is_empty());
    if refusal {
        return Err(DriverError::Upstream {
            status: resp.upstream_status.unwrap_or(200),
            message: "upstream model refused the request".to_string(),
            error_type: "invalid_request_error".to_string(),
            param: None,
            code: Some("content_policy_violation".to_string()),
            raw_error: resp.envelope.clone().map(Box::new),
            request_id: resp.upstream_request_id.clone().map(Box::new),
            retry_after: None,
        });
    }
    let has_tool_calls = resp
        .tool_calls
        .as_ref()
        .and_then(|t| t.as_array())
        .map(|a| !a.is_empty())
        .unwrap_or(false)
        || resp.finish_reason.as_deref() == Some("tool_calls");
    if has_tool_calls {
        return Ok(());
    }
    if !resp.content.trim().is_empty() {
        return Ok(());
    }
    let reasoning_present = resp
        .envelope
        .as_ref()
        .and_then(|env| env.pointer("/choices/0/message"))
        .map(|msg| {
            ["reasoning_content", "reasoning"].iter().any(|k| {
                msg.get(*k)
                    .and_then(serde_json::Value::as_str)
                    .map(|s| !s.trim().is_empty())
                    .unwrap_or(false)
            })
        })
        .unwrap_or(false);
    if reasoning_present {
        return Ok(());
    }
    Err(DriverError::ParseResponse(
        "upstream returned a 2xx response with empty content and no tool_calls (empty success)"
            .into(),
    ))
}

/// UNBITRIUM_V1 D4(业主令⑤):空回复类失败判别(开关消费位)。
///
/// 判据 = `ParseResponse` 且错误串带语义校验/prime_stream 的固定标记 ——
/// 与其他「响应不可读」(真坏 JSON/信封)区分:后者恒重撮合,前者吃
/// `rematch_on_empty` 开关。
pub(crate) fn is_empty_success_driver_error(e: &DriverError) -> bool {
    matches!(e, DriverError::ParseResponse(m)
        if m.contains("empty success")
            || m.contains("no semantic output")
            || m.contains("ended before semantic output"))
}

/// UNQUADHEXIUM_V1 A-T2:「上游请求差量改写」单源 —— 旧「每尝试全量克隆后改写」
/// (原 invoker.rs 1117–1126)的逐字段等价。仅模型名/信封字段重建:
/// `model` ← 物理模型 vendor 名(RECTIFY_V1 D4 wire 锚);原生字节只属于**同方言**
/// 出站(UNBITRIUM_V1 D2)—— `egress == ingress` 还原原始 `raw_body`,跨方言清空,
/// 杜绝 ingress 私有键(Responses 的 store/include、Anthropic 的 thinking/cache_control)
/// 被当作目标方言字段序列化给上游。深载荷(messages/tools/extra)由调用方每请求
/// 克隆一次共享,不再随尝试次数线性复制。等价性由
/// `chat_upstream_rewrite_matches_full_clone` 钉死。
pub(crate) fn rewrite_chat_upstream(
    base: &mut UnifiedRequest,
    origin: &UnifiedRequest,
    model: &str,
    egress: Protocol,
    ingress: Protocol,
) {
    base.model = model.to_owned();
    base.raw_body = if egress == ingress {
        origin.raw_body.clone()
    } else {
        None
    };
}

#[cfg(test)]
mod terminal_frame_tests {
    use super::dialect_terminal;
    use hermes_core_drivers::Protocol;

    #[test]
    fn chat_terminal_has_error_and_done() {
        let out = String::from_utf8(
            dialect_terminal(Protocol::OpenAiCompletions, "stream_idle_timeout").to_vec(),
        )
        .unwrap();
        assert!(out.contains("\"error\""));
        assert!(out.contains("\"code\":\"stream_idle_timeout\""));
        assert!(out.trim_end().ends_with("data: [DONE]"));
    }

    #[test]
    fn anthropic_terminal_is_an_error_event_without_done() {
        let out = String::from_utf8(
            dialect_terminal(Protocol::AnthropicMessages, "upstream_stream_error").to_vec(),
        )
        .unwrap();
        assert!(out.starts_with("event: error\ndata: "));
        assert!(!out.contains("[DONE]"), "Anthropic 规范无 [DONE]");
    }

    #[test]
    fn responses_and_gemini_terminals_use_their_own_shapes() {
        let r = String::from_utf8(
            dialect_terminal(Protocol::OpenAiResponses, "upstream_stream_error").to_vec(),
        )
        .unwrap();
        assert!(r.contains("response.failed"));
        let g =
            String::from_utf8(dialect_terminal(Protocol::Gemini, "stream_idle_timeout").to_vec())
                .unwrap();
        assert!(g.contains("\"error\"") && g.contains("\"status\":\"UNAVAILABLE\""));
    }

    #[test]
    fn client_signal_codes_stay_4xx_semantics() {
        let out = String::from_utf8(
            dialect_terminal(Protocol::OpenAiCompletions, "context_length_exceeded").to_vec(),
        )
        .unwrap();
        assert!(out.contains("invalid_request_error"));
    }
}
