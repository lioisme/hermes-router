//! Gateway call facts, accounting snapshots and persistence contracts.
//!
//! `UsageRecord → CallLog` projection lives in `crate::usage::sink`.
//!
//! [`UsageSink`] = 账本写入口(report/flush/shutdown/dropped/queued):
//! 实现必须保证不丢失(异步路径失败时同步兜底;INSERT OR IGNORE 幂等,
//! 双落账路径经 `settled` 抢占恰好一行)。

use async_trait::async_trait;
use hermes_router_usage_sqlite::CredentialOwnership;

/// 调用终态(决策面两值;持久化投影 = 账本侧整数轨道)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsageStatus {
    Success,
    Error,
}

impl UsageStatus {
    /// 账本行整数口径(1 = 成功 / 0 = 失败;与统计核心 `Outcome` 同值域,
    /// 映射唯一住址在组合根)。
    pub fn as_i64(self) -> i64 {
        match self {
            Self::Success => 1,
            Self::Error => 0,
        }
    }
}

/// 一条候选腿的身份(CADMIUM_V1 R4):失败行也须说得出「是谁服务的 / 谁拒的」。
/// WO-150 T4(业主令①):`model_vendor` 归一键随落账列退役 —— 厂商归因改由
/// 读取方经识别注册表对 `vendor_model_id` 事实实时投影(不随腿携带)。
///
/// **NEPTUNIUM_V1 D10d** 历史注:旧 `Arc<str>` 键句柄形态随该键一并退役。
#[derive(Debug, Clone)]
pub struct LegRef {
    pub physical_model_id: i64,
    pub channel_id: i64,
    pub credential_id: Option<i64>,
}

/// 请求三伴随(SELENIUM_V1 D5 / V177,业主令④):受理点一次捕获、全落账臂
/// 共用的请求侧事实 —— 禁在各落账点手抄(CD-17d「估算式禁手抄」同律)。
/// `path` = INGRESS_LEGS 受理路径常量;`reasoning_effort` = 客户端要求的归一档。
#[derive(Debug, Clone)]
pub struct RequestFacts {
    pub path: &'static str,
    pub stream: bool,
    pub reasoning_effort: Option<String>,
    /// WO-149 T4(业主令③):客户端请求体字节数(上行流量事实;受理点一次捕获)
    pub request_bytes: i64,
}

/// 失败落账的归因上下文(CADMIUM_V1 R4 / V141)。
///
/// **刻意不做成 12 个位置参数**:调用点只需说「我知道到哪条腿、花了多久、
/// 试过哪些」,主责域与稳定码由错误本体在组合根派生(单源),免得同一事实
/// 在两处各写一遍。
#[derive(Debug, Clone, Default)]
pub struct FailCtx {
    pub vm_id: Option<i64>,
    pub leg: Option<LegRef>,
    pub duration_ms: Option<i64>,
    /// GALLIUM_V1 D3(V-012):该次失败尝试的实测耗时(调用点 `start.elapsed()`
    /// 可得);`exhausted` / `pre_candidates` = None。落 `latency_ms` 列 ⇒
    /// 腿级延迟分析不再缺失败半边。
    pub attempt_ms: Option<i64>,
}

impl FailCtx {
    /// 未进入候选阶段(订阅/目录/权限判决)。
    pub fn pre_candidates(vm_id: Option<i64>) -> Self {
        Self {
            vm_id,
            ..Self::default()
        }
    }

    /// 已选定某条腿后失败;`attempt_ms` =
    /// 该次失败尝试的实测耗时(D3:失败行 `latency_ms` 的唯一来源)。
    pub fn at_leg(vm_id: i64, leg: LegRef, duration_ms: i64, attempt_ms: Option<i64>) -> Self {
        Self {
            vm_id: Some(vm_id),
            leg: Some(leg),
            duration_ms: Some(duration_ms),
            attempt_ms,
        }
    }

    /// 候选全灭 / 终臂(知道平台模型,但没有单一「最终腿」可指;attempt_ms = None)。
    pub fn exhausted(vm_id: i64, duration_ms: i64) -> Self {
        Self {
            vm_id: Some(vm_id),
            leg: None,
            duration_ms: Some(duration_ms),
            attempt_ms: None,
        }
    }
}

/// 一次调用的事实行(决策面;账本行 = 其持久化投影,映射住组合根)。
/// 字段语义与账本行逐一同名同义(写入模型注释见统计核心 `CallLog`);
/// 差异仅两处投影位:`status` = [`UsageStatus`]、`created_at` = epoch 整数秒。
#[derive(Debug, Clone)]
pub struct UsageRecord {
    pub request_id: String,
    pub user_id: String,
    /// WO-155 T3:凭证归属 —— 受理选腿时定型(own = 自有凭证直呼:零账务腿/零计费)。
    pub credential_ownership: CredentialOwnership,
    /// sk- 调用的密钥归因(JWT 调用为 None;账单"密钥名称"列数据源)
    pub api_key_id: Option<i64>,
    pub virtual_model_id: Option<i64>,
    pub physical_model_id: Option<i64>,
    /// 实际执行的渠道(上游归因,PRISM D5;故障转移以最终成功 attempt 为准)
    pub channel_id: Option<i64>,
    /// 实际使用的渠道凭据(进程内每请求轮询,历史不可再现 → 不回填)
    pub credential_id: Option<i64>,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub total_tokens: i64,
    /// 缓存命中 tokens(canonical prompt 包含;计费公式缓存项)
    pub cached_tokens: i64,
    /// 缓存写入 tokens(canonical prompt 包含;PLATINUM_V2 D6)
    pub cache_write_tokens: i64,
    /// 1 小时 TTL 缓存写入子集(Anthropic;其余 = 0)
    pub cache_write_1h_tokens: i64,
    /// 思考 tokens(已含在 completion;仅观测)
    pub reasoning_tokens: i64,
    /// 原价(micro-USD;仅计价模式 + 模型价,零倍率) —— 令⑥
    pub list_micros: i64,
    /// 消费者应扣 = 原价 × 出售倍率(余额封顶前的定价额)
    pub sale_quote_micros: i64,
    /// 价格书快照(调价后历史可复算)。
    pub sale_multiplier_ppm: i64,
    pub purchase_multiplier_ppm: i64,
    /// 生产记录腿(有用户生产腿时 = Some;零营收仍记录)
    pub production: Option<ProductionRecord>,
    /// LAWRENCIUM_V1 D6/D7 + FLEROVIUM_V1 D5:归属与状态机(金额归钱包域)。
    pub payer_kind: &'static str,
    pub payee_kind: &'static str,
    pub settlement_status: &'static str,
    /// 价格版本行。
    pub price_version_id: Option<i64>,
    /// 计价模式快照。
    pub billing_mode: &'static str,
    /// 费率快照。
    pub rate_input_micros: i64,
    pub rate_output_micros: i64,
    pub rate_cache_read_micros: i64,
    pub rate_cache_write_micros: i64,
    /// 转换诊断(仅跨协议;同协议/未转换 = None)
    pub conversion_json: Option<String>,
    pub latency_ms: Option<i64>,
    /// 首 Token 延迟(HORIZON_V1 D11 / V-6:仅流式有值,非流式与 images 恒
    /// NULL —— 「无首 Token 语义」≠ 0)
    pub ttft_ms: Option<i64>,
    /// 端到端耗时(OSMIUM_V1 D10:网关受理 → 落账,含排队与 failover 全程)
    pub duration_ms: Option<i64>,
    /// 估算诚实位(GALLIUM_V1 D9 / V150):该行任一 token 值经估算档补全 = 1
    pub usage_estimated: i64,
    /// UNQUADPENTIUM_V1 令⑤(业主裁决):估算用量计费开关快照(设置键
    /// `billing_bill_estimated_usage`,缺省开)。true = 估算行照常计费
    /// (行仍带 `usage_estimated=1` 诚实标记);false = 估算行落 zero_value。
    pub bill_estimated: bool,
    pub status: UsageStatus,
    pub error_message: Option<String>,
    /// CADMIUM_V1 R4 五枚失败归因事实(稳定码 / 主责域 / 上游状态)
    pub error_code: Option<String>,
    /// 主责域 `client|offer|routing|driver|upstream|platform`(组合根单源派生)
    pub error_source: Option<&'static str>,
    pub upstream_status: Option<i64>,
    /// BARIUM_V1 D2(TG09 / TERMS §25):**网关→用户响应码**(消费侧事实,落定码
    /// 语义:成功行 200 / 非流式失败行 = 错误帧码(组合根错误本体的 `status`
    /// 单源) / 流式行 200 已建立——流内错误与断连 = 200 + status=error 边界判例)。
    /// 与 `upstream_status` 分义:该枚归因位仅管理面;本枚用户面白名单放行。
    /// None = 码未知(存量路径不伪造)。
    pub http_status: Option<i64>,
    /// 客户端真实 IP(GRANITE D10;'' = 未知)
    pub client_ip: String,
    /// 客户端 User-Agent(GERMANIUM_V1 D1 / V156;'' = 客户端未上报,不伪造)
    pub user_agent: String,
    /// 上游追踪单号(GERMANIUM_V1 D1 / V156;传输失败与平台自产错误 = None)
    pub upstream_request_id: Option<String>,
    /// 网关受理腿常量(SELENIUM_V1 D5 / V177;INGRESS_LEGS 路径,非自由文本)
    pub request_path: String,
    /// 上游出站路径真值（None = 未出站）
    pub upstream_path: Option<String>,
    /// 是否流式(SELENIUM_V1 D5 / V177):1/0;None = 存量行不回填,禁伪造
    pub stream: Option<i64>,
    /// 推理强度(SELENIUM_V1 D5 / V177):canonical 归一档;客户端未要求 = None
    pub reasoning_effort: Option<String>,
    /// HYDRARGYUM_V1 D7b(第七十次业主令③ / 审计 V-016):上游错误**原文**
    /// (完整 `raw_error` 对象 JSON;仅上游侧失败有值,不截断)。管理端取证位
    /// —— 与 `error_message`(客户端语义位)分工不得互相顶替。
    pub upstream_detail: Option<String>,
    /// WO-149 T4(业主令③):真实流量字节。上行 = 客户端请求体;
    /// 下行 = 网关实际下发。非流式成功行按信封实测;流式行由泵任务计数器
    /// 回填;失败/中断行 0。
    pub upstream_bytes: i64,
    pub downstream_bytes: i64,
    pub created_at: i64,
    /// 与账本行同一事务落库的附属事实(视频建单);None = 无。
    /// 同一事务保证「扣款 ⇄ 任务」原子:任一失败整单回滚。
    pub video_task: Option<crate::db::video_tasks::NewVideoTask>,
    /// MOSCOVIUM_V1 D2(令①):撮合尝试轨迹(每次上游尝试一行;失败尝试零资金)。
    /// 进行时状态不在此列(记录外实时域,TERMS §25 改判)—— 本表只落已收站终值。
    pub matches: Vec<super::inflight::MatchAttempt>,
}

/// 账本写入口(BP §8.1;P-9 消费方持有契约)。实现必须保证不丢失:
/// 异步路径失败时同步兜底,`dropped_count` 理论恒 0(>0 即缺陷,暴露 /metrics)。
/// A reserved, bounded cancellation message owns every accepted request.
pub struct RequestGuard {
    cancel: Option<Box<dyn FnOnce() + Send + Sync>>,
}

impl RequestGuard {
    pub fn new(cancel: impl FnOnce() + Send + Sync + 'static) -> Self {
        Self {
            cancel: Some(Box::new(cancel)),
        }
    }
    pub fn disarm(&mut self) {
        self.cancel.take();
    }
}

impl Drop for RequestGuard {
    fn drop(&mut self) {
        if let Some(cancel) = self.cancel.take() {
            cancel();
        }
    }
}

pub type UsageResult<T = ()> = Result<T, String>;

/// 客户端断连时**已经交付给客户端**的上游用量。`prompt`/`completion` 为 0
/// 表示没有可计费交付（裸断连/关停）。
#[derive(Debug, Clone, Copy, Default)]
pub struct DeliveredUsage {
    pub prompt: i64,
    pub completion: i64,
    pub estimated: bool,
}

impl DeliveredUsage {
    pub fn is_billable(&self) -> bool {
        self.prompt > 0 || self.completion > 0
    }
}

#[async_trait]
pub trait UsageSink: Send + Sync {
    async fn begin(&self, begin: super::inflight::InflightBegin) -> UsageResult<RequestGuard>;
    async fn transition(
        &self,
        request_id: &str,
        phase: super::inflight::InflightState,
        virtual_model_id: Option<i64>,
    ) -> UsageResult;
    async fn attempt(&self, request_id: &str, identity: super::inflight::AttemptRef)
        -> UsageResult;
    // `elapsed_ms` = 尝试实测耗时(调用点 `Instant` 单源;秒级差值反推 = 亚秒截零)。
    // WO-122 令⑤b:8 参 = 单次尝试的完整事实轨(身份/匹配/上游状态/失败类/明细/耗时),
    // 拆 struct 只是把同一组值换个搬运层;实现面仅 sink 两处。
    // UNBITRIUM_V1 D4(业主令⑥):`gateway_status` = 网关自有状态(客户端可见),
    // 与 `upstream_status`(上游真实,仅管理端)分列 —— 两码不再同源。
    #[allow(clippy::too_many_arguments)]
    async fn attempt_outcome(
        &self,
        request_id: &str,
        identity: super::inflight::AttemptRef,
        matched: bool,
        upstream_status: Option<i64>,
        gateway_status: Option<i64>,
        failure_class: Option<String>,
        client_message: Option<String>,
        detail: Option<String>,
        elapsed_ms: i64,
    ) -> UsageResult;
    async fn finalize(&self, record: UsageRecord) -> UsageResult;
    /// 当前请求存活期内的内存预留总额（排除本请求；过期项惰性忽略）。
    async fn held_micros(&self, _user_id: &str, _excluding_request_id: &str, _now: i64) -> i64 {
        0
    }
    /// 记录本请求的内存预留；随请求守卫/终态释放，无数据库行、无后台回收。
    async fn place_hold(&self, _request_id: &str, _micros: i64, _expires_at: i64) {}
    /// 断连收站（异步路径）：在泵任务内直接收口，不依赖 Drop 内磁盘 I/O。
    async fn finalize_disconnect(&self, _request_id: &str, _usage: DeliveredUsage) -> UsageResult {
        Ok(())
    }
    /// 客户端断连的已交付用量收站（流式 Drop 径）。`estimated = true` 表示
    /// prompt/completion 由请求体/已透传字节估算；实际 usage 槽有值时为 false。
    /// 尽力而为的同步入队；保证级终态 = `begin()` 预留许可的裸 Cancel 兜底。
    fn cancel_with_usage(&self, request_id: &str, usage: DeliveredUsage) {
        let _ = (request_id, usage);
    }
    async fn shutdown(&self) -> UsageResult;
    async fn flush(&self) -> UsageResult;
    fn dropped_count(&self) -> u64 {
        0
    }
    fn queued_count(&self) -> u64 {
        0
    }
}

// ─── 决策链落账(ADR-P6;PRASEODYMIUM_V1 D7)────────────────────────────────
//
// 决策链行 ≠ 计费行(两表两 Sink,禁合流 —— ROUTING_GOVERNANCE §4 边界):
// UsageSink 写计费事实,DecisionSink 写路由决策轨迹。决策链回答「每一次决策
// 都要能回答为什么」(z.md §9.3):候选为何被跳过、归因命中哪条规则、耗时几何。

/// 决策链层级(闭集;DB `routing_decisions.layer` 词表)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecisionLayer {
    /// 路由层(候选腿级)。
    Route,
    /// 渠道层(提供商内部)。
    Channel,
    /// 尝试层(凭据 × 接入点)。
    Attempt,
}

impl DecisionLayer {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Route => "route",
            Self::Channel => "channel",
            Self::Attempt => "attempt",
        }
    }
}

/// 决策动作(闭集;与 ADR §2.1 骨架四动作对齐)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecisionAction {
    /// 换下一候选(advance,0 等待)。
    Advance,
    /// 同腿瞬态重试。
    RetrySame,
    /// 降级该腿(冷却/账号窗)。
    Demote,
    /// 终结(透传客户端,层消化终止)。
    Terminal,
    /// 本地跳过(停用/协议/冷却让位/账号窗)。
    Skip,
    /// 选中执行(候选被真正发起尝试)。
    Try,
    /// HYDRARGYUM_V1 D4(第七十次业主令① / 审计 L-14):**出站参数被驱动协议收敛**
    /// (`max_tokens` 上限截断 / 缺省补全)。此前是无声改写 ⇒ 客户端参数被改而
    /// 无人知晓;现逐请求入决策链,`detail` 携 `a->b`。
    Converge,
}

impl DecisionAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Advance => "advance",
            Self::RetrySame => "retry_same",
            Self::Demote => "demote",
            Self::Terminal => "terminal",
            Self::Skip => "skip",
            Self::Try => "try",
            Self::Converge => "converge",
        }
    }
}

/// 一条决策链事件(决策面事实;持久化投影映射住组合根,ND-1 纪律)。
#[derive(Debug, Clone, Default)]
pub struct DecisionEvent {
    pub request_id: String,
    pub virtual_model_id: Option<i64>,
    /// 层级(route|channel|attempt)。
    pub layer: Option<DecisionLayer>,
    pub route_id: Option<i64>,
    pub channel_id: Option<i64>,
    pub endpoint_id: Option<i64>,
    pub credential_id: Option<i64>,
    /// 动作(advance|retry_same|demote|terminal|skip|try)。
    pub action: Option<DecisionAction>,
    /// 失败类别(稳定码,`FailureClass::as_str`;无失败 = None)。
    pub failure_class: Option<String>,
    /// 归因规则命中 id(error_rules.id;非规则命中 = None)。
    pub rule_id: Option<i64>,
    /// 自由备注(跳过原因 / 错误摘要;组合根写)。
    pub detail: Option<String>,
    /// 该决策点耗时(毫秒;尝试级实测)。
    pub elapsed_ms: Option<i64>,
    pub created_at: i64,
}

/// 决策链写入口;采样率由适配器消费。
/// 实现必须异步批量且失败不反压调用路径(观测面不得拖慢数据面)。
#[async_trait]
#[async_trait::async_trait]
pub trait DecisionSink: Send + Sync {
    /// 记录一条决策事件（请求内直接落库，无后台缓冲/协程）。
    async fn record(&self, event: DecisionEvent);

    async fn flush(&self);
}

/// 生产记录腿(FLEROVIUM_V1 D1/D3):一次调用在**同一张表**里并存的第二条记录。
///
/// 存在判据 = 本次结算承认了用户生产腿(`payee = Producer`)——与 `quote > 0`
/// 解耦:免费/测试档收购倍率为 0 时仍记录“供给事实”,不因零收入而消失。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProductionRecord {
    /// 生产者 = 凭证提交者(记录行为人)
    pub user_id: String,
    /// 原价(与消费行同源;令⑥)
    pub list_micros: i64,
    /// 收购倍率(ppm)
    pub multiplier_ppm: i64,
    /// 生产者应收 = round(原价 × 收购倍率)
    pub quote_micros: i64,
}
