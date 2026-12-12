//! 第一性用量查询门面(APOGEE_V1 D2;不变量 V4/V5):
//!
//! * **一份谓词,双轨路由**:明细轨读 call_logs(行级),报表轨读小时预聚合
//!   (调用度量轨 `usage_call_rollup_hourly` = 消费/自有直呼;账务轨
//!   `usage_rollup_hourly` = 生产行;落账同事务维护 = 毫秒新鲜;选表单点 =
//!   `rollup_table()`);
//! * 一切用量形态(/v1 四端点、/admin 四端点、分组、额度预检/进度、账单页)
//!   只经本门面 —— db 层不存在旁路用量 WHERE(AP6);
//! * 区间界(SELENIUM_V1 D6/V178):客户端直供 **UTC epoch 整数秒**(`to` 排他);
//!   `tz_offset_minutes` 保留作日/小时**桶对齐**。明细/报表两轨消费同一区间,
//!   「筛选集即聚合界」(ZENITH D9 语义的代数保证);
//! * 出参契约:时间仍 RFC3339、cost 仍 USD 十进制(序列化边界换算,
//!   SQL 零 strftime/零 `/1000000.0`,V2/V3/AP4);
//! * 已知近似(登记):15/45 分钟偏移时区(NPT +05:45 等)下,报表轨以
//!   小时桶为最小粒度,区间边缘日最多 ±45 分钟量化差;整点偏移零误差。
//!   明细轨恒为行级精确(第一性数据)。

use hermes_core_data::{Bind, Filter, Outcome};
use serde::Serialize;
use sqlx::FromRow;

use crate::PROTECTION_REJECTION_CODES;

/// 查询域(围栏前移:用户域禁上游三维/username;admin 全域;R15)。
#[derive(Debug, Clone)]
pub enum UsageScope {
    User {
        user_id: String,
    },
    /// 公开聚合域(ZIRCONIUM_V1 D2 / ADR-ZR-1):**跨用户**聚合、结构性零 PII。
    /// 仅开放聚合维(模型/客户端/入口/流式/失败码)+ 时间区间;用户与上游身份维
    /// (`user/username/channel/physical_model/credential/api_key/vendor`)结构性禁用
    /// ([`UsageSpec::violates_public_scope`] + 端点层不收参);`cost` 不出公开面
    /// (经营信息,端点层裁剪)。总闸 = settings `usage_analytics_public`。
    Public,
    Admin,
}

/// 全维筛选集(端点层解析校验后构造;域白名单在 [`UsageSpec::violates_user_scope`] 防御)。
#[derive(Debug, Clone, Default)]
pub struct UsageDims {
    pub user_id: Option<String>,
    pub username: Option<String>,
    pub virtual_model_id: Option<i64>,
    pub status: Option<Outcome>,
    pub channel_id: Option<i64>,
    pub physical_model_id: Option<i64>,
    pub credential_id: Option<i64>,
    /// RADON_V1 D8(AC-26):按提交者筛选凭证维 ——
    /// `credential_id IN (SELECT channel_credential_id FROM provider_credentials ...)`。
    pub credential_submitter: Option<String>,
    /// CADMIUM_V1 R4(V141):主责域筛选。**只作用明细轨** —— rollup 没有这一维
    /// (与 `username` 同一处理:总数走明细计数回落,报表轨不得静默忽略它)。
    /// 只由 `with_error_source` 设置(唯一调用者 = 管理端明细端点)。
    pub error_source: Option<&'static str>,
}

/// epoch 闭开区间 [from, to)。
#[derive(Debug, Clone, Copy)]
pub struct UsageRange {
    pub from_ts: i64,
    pub to_ts: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grain {
    Hour,
    Day,
}

impl Grain {
    /// 解析粒度参数(缺省 day;非法值 None → 端点层 400)。
    pub fn parse(s: Option<&str>) -> Option<Self> {
        match s {
            None | Some("day") => Some(Self::Day),
            Some("hour") => Some(Self::Hour),
            Some(_) => None,
        }
    }
}

/// 分组维闭集(INDIUM_V1 D10 由五维扩至 11 维;vendor 维经 channels→vendors
/// 两级 LEFT JOIN,含未归因组)。每维**自带轨道声明**([`GroupDim::track`]):
/// rollup 组键内的维走聚合轨(小时桶,快),其余走明细轨(逐行,慢但准)——
/// 「这维能不能走桶」由声明单点给出,新增维度不得再手写路由(V219)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupDim {
    Channel,
    PhysicalModel,
    Credential,
    ApiKey,
    /// 平台模型(rollup 桶键;与 `summary.by_model` 同一数据、不同的呈现形状)
    Model,
    /// 用户(rollup 桶键;users.id 为 UUID 文本 ⇒ `GroupSummary.id` 恒 NULL,身份 = username)
    User,
    /// 客户端(明细轨;WO-150 T4 业主令①:组键 = **UA 原串事实**,
    /// 名称/图标/颜色由读取方经识别注册表实时匹配投影 —— 名称是壳)
    Client,
    /// 模型厂商(YTTRIUM_V1 D2/060;明细轨;WO-150 T4 改判:组键 =
    /// `vendor_model_id` 事实 —— pm_name_snapshot 快照/JOIN,名称读取时投影)。
    /// **语义 = 训练/发布作者**。FERRUM_V1 D3:
    /// 供给厂商维(旧 `GroupDim::Vendor`,渠道→vendors 名表)随 vendors 表退役 ——
    /// 「模型厂商 ≠ 供应商」的判断面上只剩本维。
    ModelVendor,
    /// 入口端点(明细轨,request_path)
    Endpoint,
    /// 流式与否(明细轨,stream 0/1/NULL)
    Stream,
    /// 稳定错误码(明细轨;成功行 = 未归因组)
    ErrorCode,
}

/// 分组轨道(INDIUM_V1 D10 / V219):维 → 取数轨的唯一路由声明位。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Track {
    /// 小时桶(`usage_rollup_hourly`)
    Rollup,
    /// 识别维桶(`usage_rollup_dim_hourly` / `usage_rollup_dim_user_hourly`;WO-153 令①)
    ///
    /// 客户端 / 模型厂商两维在 `call_logs` 上是**原串事实**(UA / 厂商快照),主 rollup
    /// 主键装不下 —— 这两维在**写入期**归一到识别条目键后落两张小表(度量 + per-user)。
    /// 读面零归一、零 `SELECT DISTINCT`、零 TEMP 表。
    ///
    /// **可用性受筛选面约束**:两表没有 vm/channel/credential/user 列 ⇒ 只有
    /// 「零维度筛选」的查询能落本轨(见 [`UsageSpec::dim_track_usable`]);
    /// 带筛选的查询回落明细轨(管理面低频,且仍走读取期映射,见 R-153-3)。
    Dim,
    /// 行级(`call_logs`)
    Detail,
}

impl GroupDim {
    /// 闭合集唯一枚举位(INDIUM_V1 批次四补):错误文案与判据都从这里派生,
    /// 新维只在 `parse`/`as_str` 登记而不进本表 = 文案对客户端说谎(第二把尺)。
    pub const ALL: [GroupDim; 11] = [
        Self::Channel,
        Self::PhysicalModel,
        Self::Credential,
        Self::ApiKey,
        Self::Model,
        Self::User,
        Self::Client,
        Self::ModelVendor,
        Self::Endpoint,
        Self::Stream,
        Self::ErrorCode,
    ];

    /// 管理端错误提示的维清单(单源;禁逐处手抄名字)。
    pub fn names_joined() -> String {
        Self::ALL
            .iter()
            .map(|d| d.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "channel" => Self::Channel,
            "physical_model" => Self::PhysicalModel,
            "credential" => Self::Credential,
            "api_key" => Self::ApiKey,
            "model" => Self::Model,
            "user" => Self::User,
            "client" => Self::Client,
            "model_vendor" => Self::ModelVendor,
            "endpoint" => Self::Endpoint,
            "stream" => Self::Stream,
            "error_code" => Self::ErrorCode,
            _ => return None,
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Channel => "channel",
            Self::PhysicalModel => "physical_model",
            Self::Credential => "credential",
            Self::ApiKey => "api_key",
            Self::Model => "model",
            Self::User => "user",
            Self::Client => "client",
            Self::ModelVendor => "model_vendor",
            Self::Endpoint => "endpoint",
            Self::Stream => "stream",
            Self::ErrorCode => "error_code",
        }
    }

    /// 轨道声明(唯一路由位):rollup 组键内的维走聚合轨;识别维(client/model_vendor)
    /// 走 dim 轨(可用性另由 [`UsageSpec::dim_track_usable`] 约束);
    /// 其余 call_logs-only 列(endpoint/stream/error_code)走明细轨。
    /// (WO-153:识别维预聚合表已就位写入,读面切换待「去重人数」口径裁决 —— 见任务书 §4 R-153-2。)
    pub fn track(self) -> Track {
        match self {
            Self::Channel
            | Self::PhysicalModel
            | Self::Credential
            | Self::ApiKey
            | Self::Model
            | Self::User => Track::Rollup,
            Self::ModelVendor | Self::Client => Track::Dim,
            Self::Endpoint | Self::Stream | Self::ErrorCode => Track::Detail,
        }
    }
}

/// 时区入参解析错误(消息即 400 文案;呈现端点层单点映射网关错误信封)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TzParseError(String);

impl std::fmt::Display for TzParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for TzParseError {}

/// LIKE 模式转义(中性助手;与宿主 `db::like_escape` 同实现 —— username 维
/// 模糊筛选用;零宿主依赖,两域共用一份纯函数语义)。
pub fn like_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for c in input.chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// 本地时区偏移日程(STACK_V1 DA-04)。
///
/// `base` = `tz_offset_minutes` 基准偏移(东为正);`steps` = 升序切换点
/// `(自该 epoch 起改用该偏移)`。**由持有时区数据库的一端(浏览器 `Date#getTimezoneOffset`)
/// 就查询区间算出后上送**,服务端只做纯整数算术、不推断任何本地时区 ⇒
/// R13「后端仅 UTC」与 V2「时间单源」一律不破,零新依赖。
///
/// 缺省(无 steps)= 恒定偏移 = 旧行为,SQL 片段逐字节等价(纯字面量),
/// 既有调用方与测试零扰动。**旧契约的缺陷正在于此**:一个瞬时偏移套整段区间,
/// 区间跨夏令时切换 ⇒ 前后半段日界与小时桶错一小时(pt/en/ja/ko 用户每年两次命中)。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TzRules {
    base: i64,
    steps: Vec<(i64, i64)>,
}

impl TzRules {
    /// 切换点上限(任何时区一年最多两次 DST;8 已远超合法区间所能含的切换数)。
    const MAX_STEPS: usize = 8;
    /// 与旧 `validate_tz` 同域:后端契约 `tz_offset_minutes ∈ -840..=840`。
    const LIMIT: i64 = 840;

    /// 恒定偏移(等价于旧 `tz_offset_minutes` 单值契约)。
    pub fn fixed(offset_minutes: i64) -> Self {
        Self {
            base: offset_minutes,
            steps: Vec::new(),
        }
    }

    /// 解析查询参数对 `tz_offset_minutes` + `tz_transitions="epoch:off,epoch:off"`。
    /// 任一项不合形即 400(**不静默降级**:悄悄退回单偏移 = 用户以为看到的是对的日界)。
    pub fn parse(offset_minutes: i64, transitions: Option<&str>) -> Result<Self, TzParseError> {
        Self::check_offset(offset_minutes)?;
        let raw = transitions.unwrap_or("").trim();
        let mut steps: Vec<(i64, i64)> = Vec::new();
        if !raw.is_empty() {
            for item in raw.split(',') {
                let (at, off) = item
                    .split_once(':')
                    .ok_or_else(|| Self::bad_transitions("expected epoch:offset_minutes"))?;
                let at: i64 = at
                    .trim()
                    .parse()
                    .map_err(|_| Self::bad_transitions("epoch"))?;
                let off: i64 = off
                    .trim()
                    .parse()
                    .map_err(|_| Self::bad_transitions("offset"))?;
                if at <= 0 {
                    return Err(Self::bad_transitions("epoch must be positive"));
                }
                Self::check_offset(off)?;
                if let Some(&(prev, _)) = steps.last() {
                    if prev >= at {
                        return Err(Self::bad_transitions("epochs must strictly ascend"));
                    }
                }
                steps.push((at, off));
                if steps.len() > Self::MAX_STEPS {
                    return Err(Self::bad_transitions("too many transitions"));
                }
            }
        }
        Ok(Self {
            base: offset_minutes,
            steps,
        })
    }

    fn bad_transitions(why: &str) -> TzParseError {
        TzParseError(format!(
            "tz_transitions must be ascending \"epoch:offset_minutes\" pairs, offsets within -{}..={}: {why}",
            Self::LIMIT,
            Self::LIMIT
        ))
    }

    fn check_offset(offset_minutes: i64) -> Result<(), TzParseError> {
        if (-Self::LIMIT..=Self::LIMIT).contains(&offset_minutes) {
            Ok(())
        } else {
            Err(TzParseError(
                "tz_offset_minutes must be between -840 and 840".to_string(),
            ))
        }
    }

    /// 基准偏移 = 客户端**此刻**的偏移(日程只服务被查询的区间;「今天」这类
    /// 区间外语义一律吃基准,不得去日程里查一个可能过期的切换点)。
    pub fn base(&self) -> i64 {
        self.base
    }

    /// `ts`(epoch 秒)时刻生效的偏移(分钟,东为正)。
    pub fn offset_at(&self, ts: i64) -> i64 {
        let mut off = self.base;
        for &(at, o) in &self.steps {
            if ts >= at {
                off = o;
            } else {
                break;
            }
        }
        off
    }

    /// 作用在 epoch 列上的偏移 SQL 片段。无 steps ⇒ 纯字面量(与旧形态逐字节相同);
    /// 有 steps ⇒ `CASE`(升序区间,首段取基准偏移)。
    pub fn offset_sql(&self, col: &str) -> String {
        if self.steps.is_empty() {
            return self.base.to_string();
        }
        let mut s = format!("CASE WHEN {col} < {} THEN {}", self.steps[0].0, self.base);
        for (i, &(_, off)) in self.steps.iter().enumerate() {
            match self.steps.get(i + 1) {
                Some(&(next, _)) => s.push_str(&format!(" WHEN {col} < {next} THEN {off}")),
                None => s.push_str(&format!(" ELSE {off}")),
            }
        }
        s.push_str(" END");
        s
    }

    /// 由「本地挂钟 epoch」反解真实 utc 瞬时所用的偏移(定点两轮:
    /// `utc = local - off*60` 的不动点;切换点间隔以小时计,两轮必收敛)。
    /// 零填充轨(`reports::expected_buckets`)与聚合轨(`format_bucket`)必须同吃此式,
    /// 否则跨夏令时的 hour 序列会因后缀不一致而join不上。
    pub fn offset_for_local(&self, local_epoch: i64) -> i64 {
        let mut off = self.offset_at(local_epoch);
        for _ in 0..2 {
            off = self.offset_at(local_epoch - off * 60);
        }
        off
    }
}

impl From<i64> for TzRules {
    fn from(offset_minutes: i64) -> Self {
        Self::fixed(offset_minutes)
    }
}

impl From<i32> for TzRules {
    fn from(offset_minutes: i32) -> Self {
        Self::fixed(i64::from(offset_minutes))
    }
}

/// 唯一用量查询规格。构造点 = 端点层一次 `UsageSpec::new(...)`,之后按形态
/// 调用方法;轨道裁决(明细 vs rollup)封装在方法内,对调用方不可见。
#[derive(Debug, Clone)]
pub struct UsageSpec {
    scope: UsageScope,
    dims: UsageDims,
    range: Option<UsageRange>,
    /// 账单方向维（FERRUM_V1 D8；缺省消费 = 存量行为）
    direction: Direction,
    /// CURIUM CU-26(令⑤):append-only 面**游标**(keyset)分页 —— `id < after_id`
    /// （与 `ORDER BY created_at DESC, id DESC` 同序,零 offset 漂移）。缺省 =
    /// offset 分页存量行为逐字节不变。
    after_id: Option<i64>,
    /// WO-141 令⑫:模型档位筛选(类型;normal/test/free)。rollup 无 tier 列 ⇒
    /// 经 virtual_models EXISTS 子查询(两轨同谓词,与 by_model 的 JOIN 同表)。
    tier: Option<String>,
    /// WO-151(业主令②):聚合面 `all` 口径 = **调用侧全量**(`record_type =
    /// 'consumption'`,含 own 标注) —— 一次调用恰一行调用侧记录(消费行或 own 行),
    /// 生产行是同一调用的另一面,计入即双计。明细列表(all)仍三型全显。
    call_side: bool,
    /// UNHEXHEXIUM_V1 W7(令③):明细/明细轨聚合是否包含「理应失败」噪音。
    /// 缺省 = Effective(排除);显式 status=error / error_source 筛选自动 = All
    /// (诊断入口仍可查全量)。
    outcome_scope: OutcomeScope,
    tz: TzRules,
}

/// 明细读面噪音口径(UNHEXHEXIUM_V1 W7)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OutcomeScope {
    /// 有效调用(排除请求侧预期失败:client/offer/routing/driver + 上游 4xx)。
    #[default]
    Effective,
    /// 全量(诊断/失败排查)。
    All,
}

/// WO-152 令① 身份映射临时表(执行面在同连接建表并 JOIN;池连接复用 ⇒
/// 每次执行前重建,防跨请求串读)。
pub(crate) const IDENTITY_TEMP_TABLE: &str = "wo152_identity_map";

/// 成功率/指标聚合 SQL 片段单源(D2.6;报表轨 = rollup,calls 为行计数之和;
/// status 整型化后唯一表达式,1 = success)。
///
/// **UNHEXHEXIUM_V1 W7(令③)口径改判**:「理应失败」的调用**不进入任何统计
/// 范畴**——`calls` 输出 = 有效调用(calls − client_error_calls −
/// protection_rejected_calls − billing_error_calls);Token 只计成功行
/// (`status = 1`)。`client_error_calls` 的写侧判据已扩展为**请求侧预期失败
/// 全集**(client/offer/routing/driver + 上游 4xx 请求拒绝,见触发器),列名
/// 沿用历史(兼容存量读面),语义 = `request_error_calls`。
/// 成功率分母 = 有效调用;零分母 ⇒ null(无网关责任样本)。
const AGG_METRICS: &str = "COALESCE(SUM({p}.calls),0) - COALESCE(SUM({p}.client_error_calls),0) \
       - COALESCE(SUM({p}.protection_rejected_calls),0) \
       - COALESCE(SUM({p}.billing_error_calls),0) AS calls, \
     COALESCE(SUM(CASE WHEN {p}.status = 1 THEN {p}.prompt_tokens ELSE 0 END),0) AS prompt_tokens, \
     COALESCE(SUM(CASE WHEN {p}.status = 1 THEN {p}.completion_tokens ELSE 0 END),0) AS completion_tokens, \
     COALESCE(SUM(CASE WHEN {p}.status = 1 THEN {p}.total_tokens ELSE 0 END),0) AS total_tokens, \
     COALESCE(SUM(CASE WHEN {p}.status = 1 THEN {p}.cached_tokens ELSE 0 END),0) AS cached_tokens, \
     COALESCE(SUM(CASE WHEN {p}.status = 1 THEN {p}.calls ELSE 0 END),0) AS success_count, \
     COALESCE(SUM({p}.client_error_calls),0) AS client_error_calls, \
     COALESCE(SUM({p}.protection_rejected_calls),0) AS protection_rejected_calls, \
     COALESCE(SUM({p}.billing_error_calls),0) AS billing_error_calls, \
     (COALESCE(SUM({p}.calls),0) - COALESCE(SUM({p}.client_error_calls),0) \
       - COALESCE(SUM({p}.protection_rejected_calls),0) \
       - COALESCE(SUM({p}.billing_error_calls),0)) \
       - COALESCE(SUM(CASE WHEN {p}.status = 1 THEN {p}.calls ELSE 0 END),0) AS error_count, \
     CASE \
       WHEN COALESCE(SUM({p}.calls),0) - COALESCE(SUM({p}.client_error_calls),0) \
            - COALESCE(SUM({p}.protection_rejected_calls),0) \
            - COALESCE(SUM({p}.billing_error_calls),0) <= 0 THEN NULL \
       ELSE COALESCE(SUM(CASE WHEN {p}.status = 1 THEN {p}.calls ELSE 0 END),0) * 1.0 / \
            (COALESCE(SUM({p}.calls),0) - COALESCE(SUM({p}.client_error_calls),0) \
             - COALESCE(SUM({p}.protection_rejected_calls),0) \
             - COALESCE(SUM({p}.billing_error_calls),0)) \
     END AS success_rate, \
     COALESCE(SUM({p}.cost_micros),0) AS cost_micros, \
     COALESCE(SUM({p}.upstream_bytes),0) AS upstream_bytes, \
     COALESCE(SUM({p}.downstream_bytes),0) AS downstream_bytes";

pub fn fill_metrics(prefix: &str) -> String {
    AGG_METRICS.replace("{p}", prefix)
}

/// 汇总(BP §8.3 契约形态;cost 在序列化边界除回)。
#[derive(Debug, Clone, Serialize)]
pub struct UsageSummary {
    pub calls: i64,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub total_tokens: i64,
    pub cached_tokens: i64,
    pub success_count: i64,
    pub error_count: i64,
    /// GALLIUM_V1 D2(业主令②):客户端主责失败数(= calls − success − error;
    /// 用户视角「我自己的取消/参数错」明示位,M-U 的责任副行数据源)
    pub client_failure_count: i64,
    /// UNTRITRIUM 批4(业主令⑪):扣除量并列可见 —— 保护性拒绝/计费扣除合计
    /// 随率同行出参(读的是 `AGG_METRICS` 单源自产列,非第二把尺)。
    pub protection_rejected_calls: i64,
    /// UNTRITRIUM 批4(业主令⑪):计费扣除合计(同上;用户面由 strip_responsibility_keys 剥离)
    pub billing_error_calls: i64,
    /// GALLIUM_V1 D2 / V154:缓存命中率唯一计算点 = 报表轨(SUM(cached)/SUM(prompt),
    /// 分母含 cached;零流量/零 prompt = 0.0,ADR-G4/Q4)。前端 cacheHitRate() 退役
    pub cache_hit_rate: f64,
    /// 成功率 0..1(分母 0 = null;UNTRITRIUM 批4 改判,ZENITH D3「数值禁 null」退役)
    pub success_rate: Option<f64>,
    /// 活跃天数:有调用记录(含 error 行)的去重本地日数
    pub active_days: i64,
    /// WO-141 令⑦:窗口内**单日** Token 峰值(本地日桶 SUM(total_tokens) 的 MAX;
    /// 0 = 窗口无量。与活跃天数同尺度 = 日桶)
    pub peak_tokens: i64,
    /// CALL_LEDGER_DECOUPLE_V1:窗口内单日请求峰值
    /// (本地日桶 SUM(calls) 的 MAX;与 peak_tokens 同口径)
    pub peak_requests: i64,
    /// WO-141 令⑧:窗口内去重活跃用户数(管理面;用户面由 strip 剥除)
    pub active_users: i64,
    /// WO-141 令⑧:单日活跃用户峰值(逐日 COUNT(DISTINCT user_id) 的 MAX;
    /// 人数不可跨桶求和,窗口值与峰值分口径 — 管理面;用户面 strip 剥除)
    pub peak_active_users: i64,
    pub cost: f64,
    /// WO-149 T4(业主令③):真实流量字节(上行 + 下行)
    pub upstream_bytes: i64,
    pub downstream_bytes: i64,
    pub by_model: Vec<ModelSummary>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ModelSummary {
    pub virtual_model_id: i64,
    pub model: String,
    pub calls: i64,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub total_tokens: i64,
    pub success_count: i64,
    pub error_count: i64,
    /// 分母 0 = null(UNTRITRIUM 批4;ZENITH D3 退役)
    pub success_rate: Option<f64>,
    pub cost: f64,
}

/// GALLIUM_V1 D6(ADR-G3):失败分诊聚合出参 —— 六值恒六行(V151,零值行纪律
/// 同 mail_outbox gauge 先例)+ 未归因合计(045 前存量失败行,不可回填,R-07)
/// + 保护性拒绝合计(D10/ADR-G2:扣除量必须可见,否则扣除 = 隐账)。
#[derive(Debug, Clone, Serialize)]
pub struct UsageSources {
    pub sources: Vec<UsageSourceRow>,
    pub unattributed: i64,
    pub protection_rejected: i64,
    /// UNBITRIUM_V1 D5(业主令⑨):上游余额/额度耗尽合计(成功率分母扣除量,
    /// 可见性配对)。
    pub provider_billing: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct UsageSourceRow {
    /// 主责域六值闭集(单源 = crate 根 `ERROR_SOURCES`;网关侧关联常量委托同源)
    pub source: &'static str,
    /// 该主责域的失败行数
    pub calls: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct GroupSummary {
    /// 分组实体 id(None = 未归因组/实体已删;INDIUM 的 user/client 等文本维恒 NULL)
    pub id: Option<i64>,
    pub name: Option<String>,
    pub calls: i64,
    /// 占比(后端 share 窗口式直出,分母 = LIMIT 前全部分组;前端零自算)
    pub share: f64,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub total_tokens: i64,
    pub cached_tokens: i64,
    pub success_count: i64,
    pub error_count: i64,
    /// 分母 0 = null(UNTRITRIUM 批4;ZENITH D3 退役)
    pub success_rate: Option<f64>,
    pub cost: f64,
}

/// 趋势点位(契约形态:day 桶 `YYYY-MM-DD`;hour 桶 `YYYY-MM-DDTHH:00:00±HH:MM`)。
#[derive(Debug, Clone, Serialize)]
pub struct UsagePoint {
    pub bucket: String,
    pub calls: i64,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub total_tokens: i64,
    pub cached_tokens: i64,
    pub success_count: i64,
    pub error_count: i64,
    /// GALLIUM_V1 D2:客户端主责失败数 + 缓存命中率(V154 报表轨单点;零流量 0.0)
    pub client_failure_count: i64,
    /// UNTRITRIUM 批4(业主令⑪):扣除量并列可见(与率同行出参;用户面剥离)
    pub protection_rejected_calls: i64,
    pub billing_error_calls: i64,
    pub cache_hit_rate: f64,
    /// 分母 0 = null(UNTRITRIUM 批4;ZENITH D3 退役)
    pub success_rate: Option<f64>,
    pub cost: f64,
}

/// `grouped_day_series` 查询行(MOLYBDENUM_V1 D15:桶索引 + 组名 + 两枚公开度量;
/// TECHNETIUM_V1 D1 补 `key` = 分组的**稳定标识列**(vendor 维 = 厂商技术名,
/// 供呈现层图标/展示名投影;模型/客户端维与 `name` 同值)。
#[derive(Debug, Clone, FromRow)]
pub struct SeriesCell {
    /// 偏移后民用日序数(自 1970-01-01 起)
    pub bucket_idx: i64,
    pub name: Option<String>,
    pub key: Option<String>,
    pub calls: i64,
    pub total_tokens: i64,
    /// UNBIHEXIUM_V1 D4(业主令⑤):该桶该组的**去重使用人数**
    /// (`COUNT(DISTINCT user_id)`;rollup 轨 `''` 哨兵不计)。公开榜 `metric=users`
    /// 的桶内值;窗口级名次走 `UsageSpec::grouped_users_window` 的窗口去重
    /// (桶去重跨桶求和会重复计人,不得用作名次)。
    pub users: i64,
}

/// `grouped_users_window` 查询行(UNBIHEXIUM_V1 D4):窗口级去重人数 + 随行
/// 两枚原值(呈现面零自算,V223 同律)。
#[derive(Debug, Clone, FromRow)]
pub struct GroupUsersRow {
    pub name: Option<String>,
    pub key: Option<String>,
    pub calls: i64,
    pub total_tokens: i64,
    pub users: i64,
}

/// 桶键格式化单点(day = `YYYY-MM-DD`;hour = 本地挂钟 + 显式偏移后缀)。
pub fn format_bucket(bucket_idx: i64, grain: Grain, tz: &TzRules) -> String {
    match grain {
        Grain::Day => {
            chrono::DateTime::from_timestamp(bucket_idx * hermes_core_primitives::time::DAY_SECS, 0)
                .map(|dt| dt.date_naive().format("%Y-%m-%d").to_string())
                .unwrap_or_default()
        }
        Grain::Hour => {
            // 桶索引 = (hour_ts + off*60)/3600 → 本地挂钟;后缀显式标注**该桶当时**的偏移
            // (DA-04:跨夏令时的区间里,同一张图上前后半段可以差一小时,后缀必须各自对)
            let local = chrono::DateTime::from_timestamp(bucket_idx * 3600, 0)
                .map(|dt| dt.naive_utc())
                .unwrap_or_default();
            let off = tz.offset_for_local(bucket_idx * 3600);
            let sign = if off < 0 { '-' } else { '+' };
            let m = off.abs();
            let offset = format!("{sign}{:02}:{:02}", m / 60, m % 60);
            format!("{}:00:00{offset}", local.format("%Y-%m-%dT%H"))
        }
    }
}

/// 账单方向维（FERRUM_V1 D8；业主令⑨⑫）：
/// * [`Direction::Consumed`]（缺省）= 消费模型 —— 我调用平台的模型（`user_id = 我`）；
/// * [`Direction::Produced`] = 生产模型 —— 我的模型被平台调用（`producer_user_id = 我`）；
/// * [`Direction::Called`] = 调用模型 —— 自有凭证直呼
///   （`record_type = 'consumption' AND credential_ownership = 'own'`;零费用）;
/// * [`Direction::All`] = 一份账单多向合一（明细轨 OR 谓词；summary 走合并视图）。
///
/// 缺省 `Consumed` = 存量行为逐字节不变（旧调用点零改动）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Direction {
    #[default]
    Consumed,
    Produced,
    /// UNQUADPENTIUM_V1 令④⑤:调用模型(自有凭证免费直呼)。
    Called,
    All,
}

impl Direction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Consumed => "consumed",
            Self::Produced => "produced",
            Self::Called => "called",
            Self::All => "all",
        }
    }

    /// 反解析（非法值 = None，不猜；端点层据此 400 `invalid_direction`）。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "consumed" => Some(Self::Consumed),
            "produced" => Some(Self::Produced),
            "called" => Some(Self::Called),
            "all" => Some(Self::All),
            _ => None,
        }
    }
}

impl UsageSpec {
    /// WO-152 令①(业主 2026-11-26):身份维的**事实列**与必要 JOIN。
    ///
    /// 客户端 = UA 原串;模型厂商 = `vendor_model_id`(写时快照列优先、物理模型
    /// JOIN 兜底)。执行面用它与本 spec 的过滤集取 `SELECT DISTINCT`,再经识别
    /// 注册表归一出「事实 → 条目键」映射(同连接 TEMP 表,见 [`IDENTITY_TEMP_TABLE`])。
    pub fn identity_fact(&self, dim: GroupDim) -> Option<(&'static str, &'static str)> {
        match dim {
            GroupDim::Client => Some(("NULLIF(l.user_agent, '')", "")),
            GroupDim::ModelVendor => Some((
                "COALESCE(NULLIF(l.pm_name_snapshot, ''), NULLIF(pm.vendor_model_id, ''))",
                "LEFT JOIN physical_models pm ON pm.id = l.physical_model_id",
            )),
            _ => None,
        }
    }

    /// 端点构造入口(全参;scope 决定维度白名单)。
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        scope: UsageScope,
        user_id: Option<String>,
        username: Option<String>,
        virtual_model_id: Option<i64>,
        status: Option<Outcome>,
        channel_id: Option<i64>,
        physical_model_id: Option<i64>,
        credential_id: Option<i64>,
        range: Option<UsageRange>,
        tz: impl Into<TzRules>,
    ) -> Self {
        let dims = UsageDims {
            user_id,
            username,
            virtual_model_id,
            status,
            channel_id,
            physical_model_id,
            credential_id,
            credential_submitter: None,
            // CADMIUM_V1 R4:明细专属维,只由 `with_error_source` 设置
            error_source: None,
        };
        // ZINC_V1 D2b：域感知缺省（见 `default_direction` 注）—— **必须在 `Self{}`
        // 之前求值**：`scope` 是首个字段，先移动后借用不成立。
        let direction = Self::default_direction(&scope);
        // W7:显式失败筛选 = 诊断面 ⇒ 自动含噪音;其余(默认/成功筛选)= 有效调用。
        let outcome_scope = if status == Some(Outcome::ERROR) {
            OutcomeScope::All
        } else {
            OutcomeScope::Effective
        };
        Self {
            scope,
            dims,
            range,
            direction,
            after_id: None,
            tier: None,
            call_side: false,
            outcome_scope,
            tz: tz.into(),
        }
    }

    /// WO-141 令⑫:模型档位筛选(类型;管理面全局用量四路同界)。
    pub fn with_tier(mut self, tier: Option<String>) -> Self {
        self.tier = tier;
        self
    }

    /// RADON_V1 D8:提交者筛选(仅管理域;用户域守卫拒绝)。
    pub fn with_credential_submitter(mut self, submitter: Option<String>) -> Self {
        self.dims.credential_submitter = submitter;
        self
    }

    /// **方向维的域感知缺省**（ZINC_V1 D2b；第八十一次业主令②；ADR-ZN-02 / Q-3 A）。
    ///
    /// 用户域缺省 = 消费（FERRUM D8 存量行为，逐字节不变）；管理/公开域缺省 = **全量**。
    /// 为什么不能只有一个缺省：管理端「全局用量台账」若缺省筛消费，**生产行会被静默
    /// 隐藏**（一份账单只看到一半）；而 `/admin/usage/sources` 等报表轨端点从不设
    /// 方向维 ⇒ 一个缺省会被两个语义同时消费 = 静默改行为。
    fn default_direction(scope: &UsageScope) -> Direction {
        match scope {
            UsageScope::User { .. } => Direction::Consumed,
            UsageScope::Admin | UsageScope::Public => Direction::All,
        }
    }

    /// 用户域便捷构造(仅本人 + 模型/状态/区间;R15 围栏天然满足)。
    pub fn for_user(
        user_id: String,
        virtual_model_id: Option<i64>,
        status: Option<Outcome>,
        range: Option<UsageRange>,
        tz: impl Into<TzRules>,
    ) -> Self {
        Self::new(
            UsageScope::User { user_id },
            None,
            None,
            virtual_model_id,
            status,
            None,
            None,
            None,
            range,
            tz,
        )
    }

    /// 公开聚合域便捷构造(ZIRCONIUM_V1 D2):仅区间,零维度筛选 —— 用户/上游
    /// 身份维结构性禁入(不设形参 = 编译期不可能;运行期守卫见
    /// [`UsageSpec::violates_public_scope`],防未来形参演化时静默开口)。
    pub fn for_public(range: Option<UsageRange>, tz: impl Into<TzRules>) -> Self {
        Self::new(
            UsageScope::Public,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            range,
            tz,
        )
    }

    /// **方向维设置位**（FERRUM_V1 D8；**ZINC_V1 D2b 扩到管理域**）。
    ///
    /// 语义随域（ADR-ZN-02 / Q-3 A）：
    ///  * **用户域** = 「我在这一行的角色」——消费（`user_id = 我`）/ 生产
    ///    （`producer_user_id = 我`）/ 合一；
    ///  * **管理域** = 「这一行是不是生产行」——`Produced` ⇒ `producer_user_id IS NOT NULL`、
    ///    `Consumed` ⇒ `producer_user_id IS NULL`、`All`（缺省）⇒ 零谓词；
    ///  * **公开域** = 恒 `All`（公开聚合面无行级方向面；本设置位对它无效果，
    ///    不是「暂时留着」——`violates_public_scope` 同律：公开域的身份维结构性禁入）。
    pub fn with_direction(mut self, direction: Direction) -> Self {
        self.direction = direction;
        self
    }

    /// WO-151(业主令②):聚合面入口统一切换 —— `all` = **调用侧全量**
    /// (`record_type IN ('consumption','own')`;一次调用恰一行调用侧记录,
    /// 生产行是同一调用的另一面,计入即双计)。明细列表不经过本方法(三型全显)。
    /// 供 `summary/series/grouped/grouped_series` 聚合入口自切;显式方向
    /// (consumed/produced/called)不受影响。
    pub fn call_side_if_all(mut self) -> Self {
        if self.direction == Direction::All {
            self.call_side = true;
        }
        self
    }

    /// WO-151:调用侧口径是否生效(执行面分派用;字段私有,此为唯一读口)。
    pub fn is_call_side(&self) -> bool {
        self.call_side
    }

    /// CURIUM CU-26:游标分页(keyset;`id < after_id`,与排序同序)。
    pub fn with_after_id(mut self, after_id: Option<i64>) -> Self {
        self.after_id = after_id;
        self
    }

    /// P4-④:字段访问器(usage-sqlite 执行面跨 crate 读口径字段;封装面不变)
    pub fn tz(&self) -> &TzRules {
        &self.tz
    }

    /// P4-④:同上(scope 域)
    pub fn scope(&self) -> UsageScope {
        self.scope.clone()
    }

    pub fn direction(&self) -> Direction {
        self.direction
    }

    /// CADMIUM_V1 R4:管理端明细筛选的唯一设置位。
    ///
    /// 刻意做成 builder 而不是构造函数入参:报表轨(summary/daily/timeseries/grouped)
    /// 无此维度,若任何调用者都能顺手设,就会静默产出一份「筛了但没筛」的报表。
    /// P4-④:builder 族扩展(跨 crate 测试/派生用;与 with_direction 同族)
    pub fn with_range(mut self, range: Option<UsageRange>) -> Self {
        self.range = range;
        self
    }

    pub fn with_dims_status(mut self, status: Option<Outcome>) -> Self {
        self.dims.status = status;
        self
    }

    pub fn with_dims_virtual_model(mut self, id: Option<i64>) -> Self {
        self.dims.virtual_model_id = id;
        self
    }

    pub fn with_dims_channel(mut self, id: Option<i64>) -> Self {
        self.dims.channel_id = id;
        self
    }

    pub fn with_error_source(mut self, source: Option<&'static str>) -> Self {
        // W7:显式错误来源筛选 = 失败诊断面 ⇒ 自动含噪音(明细/明细轨聚合)。
        if source.is_some() {
            self.outcome_scope = OutcomeScope::All;
        }
        self.dims.error_source = source;
        self
    }

    /// UNHEXHEXIUM_V1 W7:显式口径(诊断面/聚合面可分)。
    pub fn with_outcome_scope(mut self, scope: OutcomeScope) -> Self {
        self.outcome_scope = scope;
        self
    }

    /// SELENIUM_V1 D6(V178):报表区间 = 客户端直供 **UTC epoch 整数秒**(`to`
    /// 排他)—— 旧 `date_from/date_to` YMD/RFC3339 入参退役;`tz_offset_minutes`
    /// 保留作日/小时**桶对齐**(日报语义),与传输格式正交。缺侧不界 = 0 / i64::MAX。
    pub fn range_from(from: Option<i64>, to: Option<i64>) -> Option<UsageRange> {
        match (from, to) {
            (None, None) => None,
            (f, t) => Some(UsageRange {
                from_ts: f.unwrap_or(0),
                to_ts: t.unwrap_or(i64::MAX),
            }),
        }
    }

    pub fn scope_user_id(&self) -> Option<&str> {
        match &self.scope {
            UsageScope::User { user_id } => Some(user_id),
            UsageScope::Admin | UsageScope::Public => None,
        }
    }

    /// 用户域守卫(端点解析后调用;违例 = 400 `filter_dim_forbidden`)。
    pub fn violates_user_scope(&self) -> bool {
        matches!(self.scope, UsageScope::User { .. })
            && (self.dims.channel_id.is_some()
                || self.dims.physical_model_id.is_some()
                || self.dims.credential_id.is_some()
                || self.dims.credential_submitter.is_some()
                || self.dims.username.is_some()
                || self.dims.user_id.is_some())
    }

    /// 公开域守卫(ZIRCONIUM_V1 D2 / ADR-ZR-1):公开聚合面**结构性禁**
    /// 用户与上游身份维 —— 分组维白名单在端点层闭集,维度筛选(`for_public`
    /// 恒 None)若未来演化开口,此处是运行期闸(违例 = 400,不静默忽略)。
    pub fn violates_public_scope(&self) -> bool {
        matches!(self.scope, UsageScope::Public)
            && (self.dims.user_id.is_some()
                || self.dims.username.is_some()
                || self.dims.channel_id.is_some()
                || self.dims.physical_model_id.is_some()
                || self.dims.credential_id.is_some())
    }

    /// 域 + 维度条件(username 维走 users JOIN 别名 u)。
    ///
    /// `direction_aware`(FERRUM_V1 D8):明细轨在 User 域下,方向 = 消费时谓词为
    /// `user_id = ?`(存量缺省);生产方向**不得**再 AND 消费谓词 —— 生产行是
    /// 「他人调用我的模型」,`user_id` 是调用者。合一(All)由调用点在
    /// [`UsageSpec::where_detail`] 以 `(user_id = ? OR producer_user_id = ?)` 补齐。
    /// 报表轨(rollup)恒 `direction_aware = false`(按消费用户聚合,无生产维)。
    /// Host SQL shared with the execution methods in `spec_exec`.
    pub fn scoped_conditions(&self, f: &mut Filter, a: &str) {
        match &self.scope {
            UsageScope::User { user_id } => {
                // FLEROVIUM D4:行为人谓词恒在(消费行 = 调用者;生产行 = 凭证所有者);
                // 类型由 `where_detail` 的方向谓词补足。
                f.cond(
                    &format!("{a}.user_id = ?"),
                    Some(Bind::Text(user_id.clone())),
                );
            }
            UsageScope::Public => {
                // 公开聚合域(ZIRCONIUM D2):无用户筛选;维度筛选结构性为空
                // (`for_public` 不设形参,运行期守卫 = violates_public_scope)。
                debug_assert!(
                    self.dims.user_id.is_none() && self.dims.username.is_none(),
                    "公开域禁用户维度筛选(结构性禁入)"
                );
            }
            UsageScope::Admin => {
                if let Some(uid) = &self.dims.user_id {
                    f.cond(&format!("{a}.user_id = ?"), Some(Bind::Text(uid.clone())));
                }
                if let Some(un) = &self.dims.username {
                    f.cond(
                        "u.username LIKE ? ESCAPE '\\'",
                        Some(Bind::Text(format!("%{}%", like_escape(un)))),
                    );
                }
            }
        }
        let d = &self.dims;
        f.cond_if(
            d.virtual_model_id.is_some(),
            &format!("{a}.virtual_model_id = ?"),
            d.virtual_model_id.map(Bind::I64),
        );
        f.cond_if(
            d.status.is_some(),
            &format!("{a}.status = ?"),
            d.status.map(|s| Bind::I64(s.as_i64())),
        );
        f.cond_if(
            d.channel_id.is_some(),
            &format!("{a}.channel_id = ?"),
            d.channel_id.map(Bind::I64),
        );
        f.cond_if(
            d.physical_model_id.is_some(),
            &format!("{a}.physical_model_id = ?"),
            d.physical_model_id.map(Bind::I64),
        );
        f.cond_if(
            d.credential_id.is_some(),
            &format!("{a}.credential_id = ?"),
            d.credential_id.map(Bind::I64),
        );
        // RADON_V1 D8:提交者维 = 侧表子查询(报表轨/明细轨同式)。
        f.cond_if(
            d.credential_submitter.is_some(),
            &format!(
                "{a}.credential_id IN (SELECT channel_credential_id FROM provider_credentials                  WHERE submitter_user_id = ? )"
            ),
            d.credential_submitter.clone().map(Bind::Text),
        );
    }

    /// 明细轨谓词(l = call_logs;epoch 界直绑,索引全链下推,V2)。
    /// Host SQL shared with the execution methods in `spec_exec`.
    pub fn where_detail(&self) -> Filter {
        let mut f = Filter::new();
        self.scoped_conditions(&mut f, "l");
        // FLEROVIUM_V1 D4(令④):方向 = **记录类型直谓词**,两域同尺。
        // 用户域的行谓词 `user_id = ?` 已由 scoped_conditions 落入(消费行 =
        // 调用者、生产行 = 凭证所有者,行为人语义统一),此处只补类型。
        match self.direction {
            Direction::Consumed => {
                f.cond(
                    "l.record_type = 'consumption' AND l.credential_ownership = 'other'",
                    None,
                );
            }
            Direction::Produced => {
                f.cond("l.record_type = 'production'", None);
            }
            // WO-155 T3:调用模型 = 自有凭证直呼(归属标注;不再是第三类型)。
            Direction::Called => {
                f.cond(
                    "l.record_type = 'consumption' AND l.credential_ownership = 'own'",
                    None,
                );
            }
            // WO-151(业主令②)+ T3:聚合面的 all = 调用侧全量(全部 facts);
            // 明细列表的 all 仍全显(call_side 不置位)。
            Direction::All => {
                if self.call_side {
                    f.cond("l.record_type = 'consumption'", None);
                }
            }
        }
        if let Some(src) = self.dims.error_source {
            f.cond("l.error_source = ?", Some(Bind::Text(src.to_string())));
        }
        // UNHEXHEXIUM_V1 W7(令③):有效调用口径 —— 默认排除「理应失败」噪音
        // (client/offer/routing/driver + 上游 4xx 请求拒绝);失败筛选面自动 All。
        if self.outcome_scope == OutcomeScope::Effective {
            f.cond(
                "NOT (l.status = 0 AND (COALESCE(l.error_source,'') IN ('client','offer','routing','driver') \
                 OR (COALESCE(l.error_source,'') = 'upstream' AND l.upstream_status BETWEEN 400 AND 499 \
                     AND COALESCE(l.error_code,'') <> 'upstream_billing')))",
                None,
            );
        }
        if let Some(r) = &self.range {
            f.cond("l.created_at >= ?", Some(Bind::I64(r.from_ts)));
            f.cond("l.created_at < ?", Some(Bind::I64(r.to_ts)));
        }
        // WO-141 令⑫:模型档位(类型)筛选(明细轨;与 rollup 轨同谓词形态)。
        if let Some(tier) = &self.tier {
            f.cond(
                "EXISTS (SELECT 1 FROM virtual_models vt \
                 WHERE vt.id = l.virtual_model_id AND vt.model_tier = ?)",
                Some(Bind::Text(tier.clone())),
            );
        }
        // CURIUM CU-26:游标谓词(keyset;append-only 面无 OFFSET 漂移)。
        // 令④ 起排序键 = (started_at, id) ⇒ 游标同为复合键(单 id 入参经子查询
        // 取该行锚点;旧形态 `id < ?` 与 started_at 排序不同序,会漏行/重行)。
        if let Some(after_id) = self.after_id {
            f.cond(
                "(l.started_at, l.id) < (SELECT s.started_at, s.id FROM call_logs s WHERE s.id = ?)",
                Some(Bind::I64(after_id)),
            );
        }
        f
    }

    /// 报表轨谓词(r = usage_rollup_hourly;小时桶重叠语义)。
    /// Host SQL shared with the execution methods in `spec_exec`.
    pub fn where_rollup(&self) -> Filter {
        let mut f = Filter::new();
        // 报表轨无 error_source 列:被设置还走报表 = 静默忽略筛条件(谎报)。
        // 唯一设置位是管理端明细端点(`with_error_source`),此处是防回归的闸。
        debug_assert!(
            self.dims.error_source.is_none(),
            "error_source 筛选只作用明细轨"
        );
        self.scoped_conditions(&mut f, "r");
        // WO-153 令①:预聚合表承载消费/生产两型，消费行带 own/other 归属 ⇒ 方向谓词
        // 必须在此单点落位(与 `where_detail` 同尺、同闭集)。漏加即三向互混 = 双计。
        match self.direction {
            Direction::Consumed => {
                f.cond("r.credential_ownership = 'other'", None);
            }
            Direction::Produced => {
                f.cond("r.record_type = 'production'", None);
            }
            Direction::Called => {
                f.cond("r.credential_ownership = 'own'", None);
            }
            Direction::All => {
                // T3:调用度量轨只含事实行(record_type='consumption'),聚合 all 零附加谓词。
            }
        }
        if let Some(r) = &self.range {
            // 桶重叠语义:下界取「包含 from 的桶」(整点向下对齐);上界取
            // 「桶起点早于 to」—— hour_ts 恒为整点倍数,故 `h < to` 恰含
            // `to-1` 所在桶。当前不完整小时桶必须可见(落账同事务维护 =
            // 毫秒新鲜;旧式 `h < floor(to/3600)*3600` 会系统性丢弃近一小时
            // 数据,额度预检与报表轨由此对不齐)。整点偏移时区日界对齐时与
            // 逐行等价;15/45 分偏移的边缘量化近似已登记(模块头)。
            f.cond(
                "r.hour_ts >= ?",
                Some(Bind::I64(r.from_ts.div_euclid(3600) * 3600)),
            );
            f.cond("r.hour_ts < ?", Some(Bind::I64(r.to_ts)));
        }
        // WO-141 令⑫:模型档位(类型)筛选 —— rollup 无 tier 列,经 virtual_models
        // EXISTS 子查询(与 by_model 的 JOIN 同表;明细轨同谓词,四路同界)。
        if let Some(tier) = &self.tier {
            f.cond(
                "EXISTS (SELECT 1 FROM virtual_models vt \
                 WHERE vt.id = r.virtual_model_id AND vt.model_tier = ?)",
                Some(Bind::Text(tier.clone())),
            );
        }
        f
    }

    // ── 明细分页(明细轨;行级精确)────────────────────────────────────────────

    /// 明细列表 SQL 单源(logs_tx 与计划取证面共用,零镜像漂移)。
    /// Host SQL shared with the execution methods in `spec_exec`.
    pub fn detail_list_sql(&self) -> String {
        self.detail_list_sql_scoped(false)
    }

    /// 用户域投影(WO-147 D-T6 列裁剪):同一 FROM/WHERE 单源,裁去用户面
    /// 永不下发的归因/内部列(`upstream_detail` 等 16 列)与纯取名的
    /// channels/channel_credentials/physical_models 三 JOIN —— DB 端少扫少运,
    /// 行型 [`crate::call_logs::UserCallLogRow`] 结构性兜住白名单(STRATUM_V1 D3)。
    /// Host SQL shared with the execution methods in `spec_exec`.
    pub fn detail_list_sql_user(&self) -> String {
        self.detail_list_sql_scoped(true)
    }

    fn detail_list_sql_scoped(&self, user_scope: bool) -> String {
        let f = self.where_detail();
        let (columns, joins) = if user_scope {
            (
                "l.id, l.request_id, l.record_type, l.credential_ownership, l.user_id, l.api_key_id, \
                 l.prompt_tokens, l.completion_tokens, l.total_tokens, \
                 l.cached_tokens, l.list_micros, l.multiplier_ppm, l.quote_micros, \
                 l.latency_ms, l.ttft_ms, l.duration_ms, l.status, l.error_message, l.client_ip, \
                 l.created_at, l.started_at, l.started_at_source, l.finished_at, l.phase, l.attempt_no, l.settlement_ref, \
                 l.http_status, l.usage_estimated, \
                 l.user_agent, l.request_path, l.stream, l.reasoning_effort, \
                 l.billing_mode, \
                 l.payer_kind, l.payee_kind, l.settlement_status, \
                 COALESCE(NULLIF(l.vm_name_snapshot, ''), vm.name) AS virtual_model_name, \
                 ak.name AS api_key_name, u.username AS username, \
                 l.upstream_path AS upstream_endpoint",
                "LEFT JOIN virtual_models vm ON vm.id = l.virtual_model_id \
                 LEFT JOIN api_keys ak ON ak.id = l.caller_api_key_id \
                 LEFT JOIN users u ON u.id = l.caller_user_id",
            )
        } else {
            (
                "l.id, l.request_id, l.record_type, l.credential_ownership, l.user_id, \
                 COALESCE(l.caller_user_id, l.user_id) AS caller_user_id, \
                 COALESCE(l.caller_api_key_id, l.api_key_id) AS caller_api_key_id, \
                 l.api_key_id, l.virtual_model_id, \
                 l.physical_model_id, l.channel_id, l.credential_id, \
                 l.prompt_tokens, l.completion_tokens, l.total_tokens, \
                 l.cached_tokens, l.list_micros, l.multiplier_ppm, l.quote_micros, \
                 l.latency_ms, l.ttft_ms, l.duration_ms, l.status, l.error_message, l.client_ip, \
                 l.created_at, l.started_at, l.started_at_source, l.finished_at, l.phase, l.attempt_no, l.settlement_ref, \
                 l.error_code, l.error_source, l.upstream_status, l.http_status, l.usage_estimated, \
                 l.upstream_detail, \
                 l.user_agent, l.upstream_request_id, l.request_path, l.stream, l.reasoning_effort, \
                 l.billing_mode, \
                 l.payer_kind, l.payee_kind, l.settlement_status, l.price_version_id, \
                 COALESCE(NULLIF(l.vm_name_snapshot, ''), vm.name) AS virtual_model_name, \
                 ak.name AS api_key_name, u.username AS username, \
                 COALESCE(NULLIF(l.channel_slug_snapshot, ''), c.slug) AS channel_slug, \
                 COALESCE(NULLIF(l.credential_label_snapshot, ''), NULLIF(cc.label, '')) AS credential_label, \
                 COALESCE(NULLIF(l.pm_name_snapshot, ''), pm.vendor_model_id) AS physical_model_name, \
                 l.upstream_path AS upstream_endpoint",
                "LEFT JOIN virtual_models vm ON vm.id = l.virtual_model_id \
                 LEFT JOIN api_keys ak ON ak.id = l.caller_api_key_id \
                 LEFT JOIN users u ON u.id = l.caller_user_id \
                 LEFT JOIN channels c ON c.id = l.channel_id \
                 LEFT JOIN channel_credentials cc ON cc.id = l.credential_id \
                 LEFT JOIN physical_models pm ON pm.id = l.physical_model_id",
            )
        };
        format!(
            "SELECT {columns} \
             FROM call_logs l \
             {joins} \
             {} ORDER BY l.started_at DESC, l.id DESC",
            f.where_sql()
        )
    }

    /// 方向维是否让「消费用户聚合」的 rollup 计数失效(FLEROVIUM D4)。
    ///
    /// rollup 组织 = **仅消费行**;凡请求 `produced` 或 `all`(含生产行),
    /// 计数必须回落明细轨:用户域 All 含“我的生产行”,管理域 All 含全站
    /// 生产行。`consumed` 仍吃 rollup(零行为/性能回退)。
    /// Host SQL shared with the execution methods in `spec_exec`.
    pub fn count_source(&self) -> (String, Filter, bool) {
        let f = self.where_detail();
        // WO-123 N-1(令①):COUNT 不再无条件 JOIN users —— 谓词里唯一引用 u 的
        // 是 admin 域 username 筛选(scoped_conditions),无筛选时走 call_logs
        // 纯索引计数(旧行为 = 每页请求一次 20 万行级 LEFT JOIN 全表计数,
        // 随行数线性增长)。
        let join = match (&self.scope, &self.dims.username) {
            (UsageScope::Admin, Some(_)) => " LEFT JOIN users u ON u.id=l.caller_user_id",
            _ => "",
        };
        (
            format!("SELECT COUNT(*) FROM call_logs l{join}{}", f.where_sql()),
            f,
            true,
        )
    }

    /// Host SQL shared with the execution methods in `spec_exec`.
    pub fn where_terminal_detail(&self) -> Filter {
        let mut f = self.where_detail();
        f.cond("l.status IS NOT NULL", None);
        f
    }

    // ── 汇总(报表轨)─────────────────────────────────────────────────────────

    // ── 趋势(报表轨;hour/day 双粒度)──────────────────────────────────────────

    // ── 分组聚合(报表轨;五维闭集)───────────────────────────────────────────

    /// 聚合轨分组 SQL(rollup 小时桶;原有五维 + INDIUM 的 model/user)。
    /// 返回 (SQL, 绑定过滤器) —— LIMIT 由 [`Self::grouped`] 的外层统一施加。
    ///
    /// `by_bucket`(MOLYBDENUM_V1 D15):`Some(桶表达式)` 时改产「分组 × 桶」两维
    /// 聚合(**公开 series 专用,度量收窄为 calls/total_tokens** —— 公开面最小
    /// 披露面,零 cost);表达式由调用方按**当前轨的别名**书写(`r.hour_ts`)。
    ///
    /// 公开面排序键 = `calls DESC`(TECHNETIUM_V1/ADR-TK3:榜的名次口径自述,
    /// 管理面 `cost_micros DESC` 不动 —— 公开出参零 cost ⇒ 按看不见的尺排序 = 名次不可解释)。
    /// Host SQL shared with the execution methods in `spec_exec`.
    pub fn rollup_grouped_sql(&self, dim: GroupDim, by_bucket: Option<&str>) -> (String, Filter) {
        // 维度 → (id 表达式, JOIN 子句, 键表达式, 名称表达式);rollup 归因
        // 0 哨兵 → 未归因组。users.id 为 UUID 文本 ⇒ User 维 id 恒 NULL。
        let (id_expr, join_sql, key_expr, name_expr, key_out) = match dim {
            GroupDim::Channel => (
                "c.id",
                "LEFT JOIN channels c ON c.id = r.channel_id",
                "c.id",
                "c.slug",
                "c.slug",
            ),
            GroupDim::PhysicalModel => (
                "pm.id",
                "LEFT JOIN physical_models pm ON pm.id = r.physical_model_id",
                "pm.id",
                // PINNACLE D4:分组名 = wire 锚(显示名列退役)
                "pm.vendor_model_id",
                "pm.vendor_model_id",
            ),
            GroupDim::Credential => (
                "cc.id",
                "LEFT JOIN channel_credentials cc ON cc.id = r.credential_id",
                "cc.id",
                "NULLIF(cc.label, '')",
                "cc.id",
            ),
            GroupDim::ApiKey => (
                "ak.id",
                "LEFT JOIN api_keys ak ON ak.id = r.api_key_id",
                "ak.id",
                "ak.name",
                "ak.name",
            ),
            GroupDim::Model => (
                "vm.id",
                "LEFT JOIN virtual_models vm ON vm.id = r.virtual_model_id",
                "r.virtual_model_id",
                "vm.name",
                "vm.name",
            ),
            GroupDim::User => (
                "CAST(NULL AS INTEGER)",
                "",
                "r.user_id",
                "u.username",
                "r.user_id",
            ),
            _ => unreachable!("track() 声明与本 SQL 分叉 = 第二路由(V219 禁)"),
        };
        let f = self.where_rollup();
        // UNPENTSEPTIUM_V1(T2):账务腿读账务轨,其余方向读调用度量轨
        // (聚合入口的 All 已由 `call_side_if_all` 归一为调用侧)。
        let rollup_table = match self.direction {
            Direction::Produced => "usage_rollup_hourly",
            _ => "usage_call_rollup_hourly",
        };
        let sql = match by_bucket {
            None => format!(
                "SELECT {id_expr} AS id, {name_expr} AS name, {key_out} AS key, {} \
                 , COUNT(DISTINCT CASE WHEN r.user_id = '' THEN NULL ELSE r.user_id END) AS users \
                 FROM {rollup_table} r \
                 LEFT JOIN users u ON u.id = r.user_id \
                 {join_sql}{} \
                 GROUP BY {key_expr} ORDER BY calls DESC, cost_micros DESC",
                fill_metrics("r"),
                f.where_sql()
            ),
            Some(b) => format!(
                "SELECT {b} AS bucket_idx, {name_expr} AS name, {key_out} AS key, \
                    SUM(r.calls - r.client_error_calls - r.protection_rejected_calls \
                        - r.billing_error_calls) AS calls, \
                    SUM(CASE WHEN r.status = 1 THEN r.total_tokens ELSE 0 END) AS total_tokens, \
                 COUNT(DISTINCT CASE WHEN r.user_id = '' THEN NULL ELSE r.user_id END) AS users \
                 FROM {rollup_table} r \
                 LEFT JOIN users u ON u.id = r.user_id \
                 {join_sql}{} \
                 GROUP BY bucket_idx, {key_expr} ORDER BY bucket_idx, calls DESC",
                f.where_sql()
            ),
        };
        (sql, f)
    }
    /// 识别维轨可用性(WO-153 令①):两张维表都**没有** vm/channel/credential/user 列
    /// ⇒ 只有「零维度筛选」的查询能落本轨(`status` 维可用 —— 两表都有 `status`)。
    /// 带筛选的查询回落明细轨(仍走读取期映射;管理面低频)。
    pub fn dim_track_usable(&self) -> bool {
        let d = &self.dims;
        d.user_id.is_none()
            && d.username.is_none()
            && d.virtual_model_id.is_none()
            && d.channel_id.is_none()
            && d.physical_model_id.is_none()
            && d.credential_id.is_none()
            && d.credential_submitter.is_none()
            && self.tier.is_none()
            && d.error_source.is_none()
            && self.after_id.is_none()
    }

    /// 识别维轨谓词(`d` = 维表别名;方向 = `record_type` 谓词,与两轨同尺)。
    /// Host SQL shared with the execution methods in `spec_exec`.
    pub fn where_dim(&self, dim_name: &str) -> Filter {
        let mut f = Filter::new();
        f.cond("d.dim = ?", Some(Bind::Text(dim_name.to_string())));
        match self.direction {
            Direction::Consumed => {
                f.cond("d.credential_ownership = 'other'", None);
            }
            Direction::Produced => {
                f.cond("d.record_type = 'production'", None);
            }
            Direction::Called => {
                f.cond("d.credential_ownership = 'own'", None);
            }
            Direction::All => {
                // T3:调用维轨只含事实行;聚合 all 零附加谓词。
            }
        }
        if let Some(s) = self.dims.status {
            f.cond("d.status = ?", Some(Bind::I64(s.as_i64())));
        }
        if let Some(r) = &self.range {
            f.cond(
                "d.hour_ts >= ?",
                Some(Bind::I64(r.from_ts.div_euclid(3600) * 3600)),
            );
            f.cond("d.hour_ts < ?", Some(Bind::I64(r.to_ts)));
        }
        f
    }

    /// T2 读面选表:账务腿读账务轨,其余读调用度量轨(键去 record_type)。
    pub(crate) fn rollup_table(&self) -> &'static str {
        match self.direction {
            Direction::Produced => "usage_rollup_hourly",
            _ => "usage_call_rollup_hourly",
        }
    }

    /// T2 读面选表(识别维)。
    pub(crate) fn dim_table(&self) -> &'static str {
        match self.direction {
            Direction::Produced => "usage_rollup_dim_hourly",
            _ => "usage_call_rollup_dim_hourly",
        }
    }

    /// T2 读面选表(per-user 行)。
    pub(crate) fn dim_user_table(&self) -> &'static str {
        match self.direction {
            Direction::Produced => "usage_rollup_dim_user_hourly",
            _ => "usage_call_rollup_dim_user_hourly",
        }
    }

    /// 识别维分组 SQL(完整度量,`usage_rollup_dim_hourly`)。
    /// Host SQL shared with the execution methods in `spec_exec`.
    pub fn dim_grouped_sql(&self, dim: GroupDim) -> (String, Filter) {
        let f = self.where_dim(dim.as_str());
        let table = self.dim_table();
        let sql = format!(
            "SELECT CAST(NULL AS INTEGER) AS id, d.dim_key AS name, d.dim_key AS key, {} \
             FROM {table} d{} \
             GROUP BY d.dim_key ORDER BY calls DESC, cost_micros DESC",
            fill_metrics("d"),
            f.where_sql()
        );
        (sql, f)
    }

    /// 识别维 × 桶(公开榜 `grouped_series`):度量收窄为 calls/total_tokens +
    /// **桶内去重人数**(per-user 行 ⇒ `COUNT(DISTINCT user_id)` 精确)。
    /// Host SQL shared with the execution methods in `spec_exec`.
    pub fn dim_series_sql(&self, dim: GroupDim, bucket_expr: &str) -> (String, Filter) {
        let f = self.where_dim(dim.as_str());
        let table = self.dim_user_table();
        let sql = format!(
            "SELECT {bucket_expr} AS bucket_idx, d.dim_key AS name, d.dim_key AS key, \
                    COALESCE(SUM(d.calls),0) AS calls, \
                    COALESCE(SUM(d.total_tokens),0) AS total_tokens, \
                    COUNT(DISTINCT CASE WHEN d.user_id = '' THEN NULL ELSE d.user_id END) AS users \
             FROM {table} d{} \
             GROUP BY bucket_idx, d.dim_key ORDER BY bucket_idx, calls DESC",
            f.where_sql()
        );
        (sql, f)
    }

    /// 识别维 × **窗口**去重人数(公开榜 `metric=users` 的名次面)。
    /// Host SQL shared with the execution methods in `spec_exec`.
    pub fn dim_users_window_sql(&self, dim: GroupDim) -> (String, Filter) {
        let f = self.where_dim(dim.as_str());
        let table = self.dim_user_table();
        let sql = format!(
            "SELECT d.dim_key AS name, d.dim_key AS key, \
                    COALESCE(SUM(d.calls),0) AS calls, \
                    COALESCE(SUM(d.total_tokens),0) AS total_tokens, \
                    COUNT(DISTINCT CASE WHEN d.user_id = '' THEN NULL ELSE d.user_id END) AS users \
             FROM {table} d{} \
             GROUP BY d.dim_key",
            f.where_sql()
        );
        (sql, f)
    }

    /// 明细轨分组 SQL(INDIUM_V1 D10:client/endpoint/stream/error_code 四维)。
    ///
    /// 度量表达式**零第二份** —— 内层子查询把每行投影成 rollup 的度量形状
    /// (`calls=1` + client_error/protection 逐行 0/1),外层原样复用
    /// [`AGG_METRICS`];两轨在同一数据集上的恒等由行为用例钉死(AC-03)。
    /// Host SQL shared with the execution methods in `spec_exec`.
    pub fn detail_grouped_sql(&self, dim: GroupDim, by_bucket: Option<&str>) -> (String, Filter) {
        // 保护性拒绝码 = 编译期闭集 ⇒ 内联字面量无注入面;形态与 sources() 的
        // cond_binds 等价,取 literal 是为了让 AGG_METRICS 在子查询外原样复用。
        let codes = PROTECTION_REJECTION_CODES
            .iter()
            .map(|c| format!("'{c}'"))
            .collect::<Vec<_>>()
            .join(", ");
        // W7:诊断大口径(All)不得再扣请求侧噪音,否则错误码维全为 0。
        let deduct = if self.outcome_scope == OutcomeScope::All {
            0
        } else {
            1
        };
        // FLEROVIUM D4:明细轨**全维**支持(生产向显式 produced 时不再 500)。
        // 归因维与 rollup 同名同义:组键/组名/JOIN 逐维声明,聚合度量共用外层
        // `AGG_METRICS` 单源(零第二份)。
        let (gkey_expr, gname_expr, join_sql) = match dim {
            // WO-152 令①(业主 2026-11-26,推翻 WO-150 的 UA 事实粒度):
            // 组键 = 识别管理条目键(读取期映射 `wo152_identity_map` 由执行面
            // 按本窗口事实原串构建);未命中 = `other`(入「其它」,永不占前五)。
            GroupDim::Client => (
                "COALESCE(m.key, 'other')",
                "COALESCE(m.key, 'other')",
                "LEFT JOIN wo152_identity_map m ON m.fact = NULLIF(l.user_agent, '')",
            ),
            // WO-152 令①:厂商维同律 —— 组键 = 注册表对 `vendor_model_id`
            // 归一的厂商键(快照列优先,JOIN 兜底);未命中/空 = other。
            GroupDim::ModelVendor => (
                "COALESCE(m.key, 'other')",
                "COALESCE(m.key, 'other')",
                "LEFT JOIN physical_models pm ON pm.id = l.physical_model_id \
                 LEFT JOIN wo152_identity_map m ON m.fact = \
                   COALESCE(NULLIF(l.pm_name_snapshot, ''), NULLIF(pm.vendor_model_id, ''))",
            ),
            GroupDim::Endpoint => ("l.request_path", "l.request_path", ""),
            GroupDim::Stream => (
                "CAST(l.stream AS TEXT)",
                "CASE l.stream WHEN 1 THEN 'stream' WHEN 0 THEN 'non-stream' END",
                "",
            ),
            GroupDim::ErrorCode => ("l.error_code", "l.error_code", ""),
            GroupDim::Channel => (
                "c.id",
                "c.slug",
                "LEFT JOIN channels c ON c.id = l.channel_id",
            ),
            GroupDim::PhysicalModel => (
                "pm.id",
                "pm.vendor_model_id",
                "LEFT JOIN physical_models pm ON pm.id = l.physical_model_id",
            ),
            GroupDim::Credential => (
                "cc.id",
                "NULLIF(cc.label, '')",
                "LEFT JOIN channel_credentials cc ON cc.id = l.credential_id",
            ),
            GroupDim::ApiKey => (
                "ak.id",
                "ak.name",
                "LEFT JOIN api_keys ak ON ak.id = l.api_key_id",
            ),
            GroupDim::Model => (
                "l.virtual_model_id",
                "vm.name",
                "LEFT JOIN virtual_models vm ON vm.id = l.virtual_model_id",
            ),
            GroupDim::User => ("l.user_id", "u.username", ""),
        };
        let f = self.where_terminal_detail();
        // WO-151:外层 `key` 输出 = **gname(TEXT 稳定标识)**,与 rollup 轨的
        // key_out 同语义(slug/vendor_model_id/name/username) —— 旧形直出 gkey
        // (Model/Channel/Credential/ApiKey/PhysicalModel 维 = INTEGER 列),
        // SeriesCell/GroupRaw 的 `key: Option<String>` 解码必炸(ColumnDecode
        // ⇒ db_unavailable):detail 轨分组(produced/called/all 向)自此从未
        // 成功返回过。GROUP BY 键仍 = gkey(不变),只改呈现键载体。
        let sql = match by_bucket {
            None => format!(
                "SELECT CAST(NULL AS INTEGER) AS id, g.gname AS name, g.gname AS key, {} \
                 , COUNT(DISTINCT g.user_id) AS users \
                 FROM ( \
                   SELECT l.*, l.quote_micros AS cost_micros, 1 AS calls, \
                     (CASE WHEN l.status = 1 THEN 1 ELSE 0 END) AS success_count, \
                     (CASE WHEN {deduct} = 1 AND l.status = 0 AND (COALESCE(l.error_source,'') IN ('client','offer','routing','driver') OR (COALESCE(l.error_source,'') = 'upstream' AND l.upstream_status BETWEEN 400 AND 499 AND COALESCE(l.error_code,'') <> 'upstream_billing')) THEN 1 ELSE 0 END) \
                       AS client_error_calls, \
                     (CASE WHEN {deduct} = 1 AND l.status = 0 AND l.error_source = 'platform' \
                           AND l.error_code IN ({codes}) THEN 1 ELSE 0 END) \
                       AS protection_rejected_calls, \
                     (CASE WHEN {deduct} = 1 AND l.status = 0 AND l.error_source = 'upstream' \
                           AND l.error_code = 'upstream_billing' THEN 1 ELSE 0 END) \
                       AS billing_error_calls, \
                     {gkey_expr} AS gkey, {gname_expr} AS gname \
                   FROM call_logs l \
                   LEFT JOIN users u ON u.id = l.user_id \
                   {join_sql}{} \
                 ) g \
                 GROUP BY g.gkey ORDER BY calls DESC, cost_micros DESC",
                fill_metrics("g"),
                f.where_sql()
            ),
            Some(b) => format!(
                "SELECT g.bucket_idx AS bucket_idx, g.gname AS name, g.gname AS key, \
                 SUM(g.calls) AS calls, SUM(g.total_tokens) AS total_tokens, \
                 COUNT(DISTINCT g.user_id) AS users \
                 FROM ( \
                   SELECT CASE WHEN l.status = 1 THEN l.total_tokens ELSE 0 END AS total_tokens, l.user_id, 1 AS calls, {b} AS bucket_idx, \
                     {gkey_expr} AS gkey, {gname_expr} AS gname \
                   FROM call_logs l \
                   LEFT JOIN users u ON u.id = l.user_id \
                   {join_sql}{} \
                 ) g \
                 GROUP BY g.bucket_idx, g.gkey ORDER BY g.bucket_idx, calls DESC",
                f.where_sql()
            ),
        };
        (sql, f)
    }

    // ── 失败分诊(GALLIUM_V1 D6;明细轨 COUNT,零迁移)────────────────────────
}
