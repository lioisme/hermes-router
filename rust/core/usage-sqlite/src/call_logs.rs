//! Call log records, SQL persistence, and rollup maintenance for Hermes Router.
//! 本模块 = 落账路径 + rollup 维护 + 行查询 + DDL 词汇 + 测试(等值迁移)。

use crate::attribution::{AttributionExistence, AttributionMask};
use hermes_core_data::{Outcome, TimeStamp};
use hermes_core_primitives::money::micros_to_usd;

/// 记录类型(FLEROVIUM_V1 D1;令④;UNQUADPENTIUM_V1 令④⑤增 `Own`):
/// 同表三记录,调用/消费/生产。
///
/// * `Consumption` = 消费模型 —— 行行为人 `user_id` = 调用者;
/// * `Production` = 生产模型 —— 行行为人 `user_id` = 凭证所有者。
///
/// 自有凭证直呼**不是第三种类型**(UNPENTSEPTIUM_V1/WO-155 D4/T3):它是一次普通
/// 消费行 + 归属标注 [`CredentialOwnership::Own`],免费、零账务腿。
/// 类型在受理时定型,运行期不可变(基线触发器 `trg_call_logs_own_retired` +
/// `trg_call_logs_identity_frozen` 守)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum RecordType {
    Consumption,
    Production,
}

impl RecordType {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Consumption => "consumption",
            Self::Production => "production",
        }
    }
}

/// UNPENTSEPTIUM_V1(WO-155 D4/T3):凭证归属 —— 调用事实的治理标注。
/// `Own` = 自有凭证直呼(免费、零账务腿);`Other` = 经平台他人凭证。
/// 受理选腿时定型;终态后冻结(基线 `trg_call_logs_terminal_frozen`)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CredentialOwnership {
    Own,
    Other,
}

impl CredentialOwnership {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Own => "own",
            Self::Other => "other",
        }
    }
}

/// 一次调用的日志行(写模型;GRANITE D2 批量单源 / PRISM D5 上游归因 /
/// GRANITE D10 真实 IP;APOGEE V2/V3:epoch + 整数成本;
/// FLEROVIUM_V1 D1:同表两记录 + 原价/倍率/应结额分列)。
#[derive(Debug, Clone, Serialize)]
pub struct CallLog {
    pub request_id: String,
    pub record_type: RecordType,
    pub credential_ownership: CredentialOwnership,
    pub attempt_no: Option<i64>,
    pub settlement_ref: Option<String>,
    pub started_at_source: String,
    /// 行行为人:消费行 = 调用者;生产行 = 凭证所有者(资金归属)。
    pub user_id: String,
    /// 令③:调用方(发起者)用户 —— 消费/生产两行同值;「用户」列的数据源。
    pub caller_user_id: Option<String>,
    /// 令③:调用方密钥行 —— 两行同值(生产行不再置空);「Key 名称」列数据源。
    pub caller_api_key_id: Option<i64>,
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
    /// 本行适用倍率(消费 = 出售倍率;生产 = 收购倍率;1_000_000 = 1×)
    pub multiplier_ppm: i64,
    /// 定价应结额 = round(原价 × 倍率):消费 = 应扣;生产 = 应收
    pub quote_micros: i64,
    /// 计价模式(15D D02 / 迁移 074):`per_token` | `per_request`
    /// —— 落账快照,账本回放对账;存量行 = per_token 为事实(不回填)。
    /// (FERRUM_V1 D5:`billing_tier`/`rate_multiplier_permille` 随订阅域退役)
    pub billing_mode: String,
    /// 费率快照(PLATINUM_V2 D6;改价后历史可复算;存量 NULL)
    pub rate_input_micros: Option<i64>,
    pub rate_output_micros: Option<i64>,
    pub rate_cache_read_micros: Option<i64>,
    pub rate_cache_write_micros: Option<i64>,
    /// 转换诊断(仅跨协议;同协议/未转换 = None)
    pub conversion_json: Option<String>,
    pub latency_ms: Option<i64>,
    /// 首 Token 延迟(HORIZON_V1 D11 / V-6:仅流式有值,非流式与 images 恒
    /// NULL —— 「无首 Token 语义」≠ 0;GALLIUM_V1 D4/V149:锚点 = **出站发送**
    /// → 首个内容帧,含建连+TTFB)
    pub ttft_ms: Option<i64>,
    /// 端到端耗时(OSMIUM_V1 D10:网关受理 → 落账,含排队与 failover 全程;
    /// 与 `latency_ms`(上游段)、`ttft_ms`(首字)三值互异 —— 一指标一名一值)
    pub duration_ms: Option<i64>,
    /// 估算诚实位(GALLIUM_V1 D9 / 迁移 048 / V150):该行任一 token 值经
    /// 估算档(`estimated_completion_tokens`)补全 = 1;精确行 0。估算只进
    /// 账本与计费,响应体保持上游原样(V10)。
    pub usage_estimated: i64,
    pub status: Outcome,
    pub error_message: Option<String>,
    /// 令④:受理锚点(epoch 秒)—— 与进行时快照 `started_at` 同轴,列表按此排序。
    pub started_at: i64,
    /// ── CADMIUM_V1 R4(V141「一失败一主责」;审计 V-003/V-013/V-015)──────
    /// 失败行历史上缺的三件事实:**什么码**、**谁的主责**、**试过哪条腿**。
    ///
    /// 旧形态 `CallLog::error` 把 `physical_model_id/channel_id/credential_id/
    /// latency_ms/duration_ms` 恒置 None(签名里根本没有这些入参),于是生产
    /// 9 386 条失败里 9 179 条(97.8%)无渠道归因 ⇒ 管理台「上游用量」按渠道
    /// 聚合出的每条成功率在数学上不可信(显 `openrouter1 100.0%`,平台真值 33.1%),
    /// 业主点名的单条失败也无从复盘。成功路径本就带全套归因,失败路径是唯一例外
    /// —— 补齐它,不新增机制。均可空、存量不回填(宁缺毋造,同迁移 041 的 `duration_ms`)。
    /// 稳定码(`model_withdrawn` / `upstream_parse` / …;成功行 NULL)
    pub error_code: Option<String>,
    /// 主责域 `client|offer|routing|driver|upstream|platform`(单源 `GatewayError::error_source`)
    pub error_source: Option<&'static str>,
    /// 上游 HTTP 状态(仅 `source=upstream|driver` 行有值;平台自产错误 = None)
    pub upstream_status: Option<i64>,
    /// BARIUM_V1 D1(TG09 / 迁移 142):**网关→用户响应码**(消费侧事实,落定码
    /// 语义 = TERMS §25):成功行 200 / 非流式失败行 = 错误帧码(`GatewayError.status`
    /// 单源)/ 流式行 200(响应已建立;流内错误与断连 = 200 + status=error 边界
    /// 判例)/ NULL = 码未知(045 前存量与动态码不伪造)。与 `upstream_status`
    /// 分义:该列归因位仅管理面;本列用户面白名单放行。
    pub http_status: Option<i64>,
    /// 客户端真实 IP(GRANITE D10;'' = 未知)
    pub client_ip: String,
    /// 客户端 User-Agent(GERMANIUM_V1 D1 / V156,业主令①):使用记录必须答得
    /// 出「用什么发的」(控制台 / SDK / 自研客户端 + 版本)。'' = 客户端未上报,
    /// **不伪造**;超长在提取点按字符截断(客户端可控串 = 信任边界)。
    pub user_agent: String,
    /// 上游追踪单号(GERMANIUM_V1 D1 / V156):真实收到过应答(含被拒)才有值;
    /// 传输失败与平台自产错误 = None。它是「拿上游自己的单号找上游对账」的唯一凭据。
    pub upstream_request_id: Option<String>,
    /// 网关受理腿常量(SELENIUM_V1 D5 / V177,业主令④):`/v1/chat/completions`
    /// 等 INGRESS_LEGS 路径,非自由文本。存量行 '' (NULL 语义由 054 承担,此处
    /// 以空串对齐 `client_ip`/`user_agent` 的「未知」口径)。
    pub request_path: String,
    /// 是否流式(SELENIUM_V1 D5 / V177):1/0;None = 存量行不回填,禁 DEFAULT 伪造。
    pub stream: Option<i64>,
    /// 推理强度(SELENIUM_V1 D5 / V177):canonical 归一档(chat `reasoning_effort` /
    /// responses `reasoning.effort` / messages `thinking.budget_tokens` 数值串);
    /// 客户端未要求 = None。
    pub reasoning_effort: Option<String>,
    /// ── LAWRENCIUM_V1 D6/D7 + FLEROVIUM_V1 D5:状态机与归属事实(金额归钱包域)──
    /// payer/payee 是**经济归属决定**;`settlement_status` 是记录生命周期状态。
    /// 实付/实收/欠额/补贴金额不在本表(读时由钱包域只读投影)。
    pub payer_kind: String,
    pub payee_kind: String,
    pub settlement_status: String,
    pub price_version_id: Option<i64>,
    /// HYDRARGYUM_V1 D7b(第七十次业主令③ / 审计 V-016):**上游错误原文**。
    ///
    /// 业主令③「管理员在全局用量界面可以看到上游的错误信息」的唯一载体:
    /// 完整上游 `error` 对象(含供应商私有字段)或非信封体原文的 JSON 形态
    /// (`{"detail": …}`),序列化后原样落库,**不截断**。
    ///
    /// 与 `error_message` 的分工:`error_message` 是**客户端语义位**(平台渲染后
    /// 的模板串,截断 500 是呈现口径);本列是**事实位**(上游原话,供管理端取证)。
    /// 二者不得互相顶替(RFC 9110:语义位归本方、事实位归上游)。
    /// 仅上游侧失败有值;平台自产错误与成功行 = None(不伪造)。
    pub upstream_detail: Option<String>,
    /// WO-149 T4(业主令③):流量计量(字节)。上行 = 客户端请求体;下行 = 网关
    /// 实际下发。
    pub upstream_bytes: i64,
    pub downstream_bytes: i64,
    pub created_at: TimeStamp,
}

/// 明细行 INSERT 列清单(单源;insert_once/insert_batch 共列,防形态漂移)。
/// WO-150 T4(业主令①):`client_key`/`model_vendor` 名称键退役 —— 统计与展示
/// 以事实键(`user_agent` 原串 / `pm_name_snapshot`⇄vendor_model_id)分组,
/// 名称/图标/颜色由读取方经识别注册表实时匹配投影(名称 = 壳)。
const INSERT_COLS: &str = "request_id, record_type, credential_ownership, attempt_no, started_at_source, finished_at, user_id, caller_user_id, caller_api_key_id, \
     api_key_id, virtual_model_id, physical_model_id, \
     channel_id, credential_id, prompt_tokens, completion_tokens, total_tokens, cached_tokens, \
     cache_write_tokens, cache_write_1h_tokens, reasoning_tokens, \
     list_micros, multiplier_ppm, quote_micros, \
     latency_ms, ttft_ms, duration_ms, status, error_message, client_ip, created_at, started_at, \
     error_code, error_source, upstream_status, http_status, usage_estimated, user_agent, upstream_request_id, \
     request_path, stream, reasoning_effort, billing_mode, \
     rate_input_micros, rate_output_micros, rate_cache_read_micros, rate_cache_write_micros, \
     conversion_json, upstream_detail, settlement_ref, \
     payer_kind, payee_kind, settlement_status, price_version_id, \
     upstream_bytes, downstream_bytes";

/// SQLite 外键约束失败(`SQLITE_CONSTRAINT_FOREIGNKEY` = 787)。
///
/// 用量落账的正当触发面 = 调用结束前归因实体已被删除(密钥硬删 / 平台模型删 /
/// 渠道级联),持旧 id 的行被 FK 拒。**这不是错误数据,而是不可避免的竞态**:
/// 行必须落库(V1「用量零丢失」),归因按 `ON DELETE SET NULL` 同义置空。
fn is_fk_violation(e: &sqlx::Error) -> bool {
    matches!(e, sqlx::Error::Database(db) if db.code().as_deref() == Some("787"))
}

/// SQLite 瞬时锁竞争(`SQLITE_BUSY` = 5 / `SQLITE_LOCKED` = 6)。
fn is_transient_lock(e: &sqlx::Error) -> bool {
    matches!(e, sqlx::Error::Database(db) if matches!(db.code().as_deref(), Some("5" | "6")))
}
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

pub async fn insert_row(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    log: &CallLog,
    existence: &dyn AttributionExistence,
) -> Result<bool, sqlx::Error> {
    match insert_row_with(tx, log, AttributionMask::default()).await {
        Ok(n) => Ok(n),
        Err(e) if is_fk_violation(&e) => {
            let dangling = existence.dangling(&mut *tx, log).await?;
            if !dangling.any() {
                // 非归因列的 FK 拒收(理论不可达):保持原错误上抛
                return Err(e);
            }
            tracing::warn!(
                request_id = %log.request_id,
                ?dangling,
                "usage attribution entity deleted before flush; nulling dangling refs to preserve the row"
            );
            insert_row_with(tx, log, dangling).await
        }
        Err(e) => Err(e),
    }
}

/// CALL_LEDGER_DECOUPLE_V1: the async settlement worker writes the call-log
/// projection once. The trigger `trg_call_logs_settlement_projection_guard`
/// allows this only while the row is still `unsettled`; afterwards it is
/// immutable. Returns the number of rows projected.
pub async fn project_settlement(
    pool: &sqlx::SqlitePool,
    request_id: &str,
    status: &str,
    payer_kind: &str,
    payee_kind: &str,
) -> Result<u64, sqlx::Error> {
    let n = sqlx::query(
        "UPDATE call_logs SET settlement_status = ?1, \
             settlement_ref = CASE WHEN ?1 = 'zero_value' THEN settlement_ref \
                                   ELSE COALESCE(settlement_ref, ?2) END, \
             payer_kind = CASE WHEN record_type = 'consumption' THEN ?3 ELSE payer_kind END, \
             payee_kind = CASE WHEN record_type = 'consumption' THEN ?4 ELSE payee_kind END \
         WHERE request_id = ?5 AND settlement_status = 'unsettled'",
    )
    .bind(status)
    .bind(request_id)
    .bind(payer_kind)
    .bind(payee_kind)
    .bind(request_id)
    .execute(pool)
    .await?
    .rows_affected();
    Ok(n)
}

async fn insert_row_with(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    log: &CallLog,
    drop_refs: AttributionMask,
) -> Result<bool, sqlx::Error> {
    let user_id = if drop_refs.user {
        None
    } else {
        Some(log.user_id.as_str())
    };
    let api_key_id = if drop_refs.api_key {
        None
    } else {
        log.api_key_id
    };
    let vm_id = if drop_refs.virtual_model {
        None
    } else {
        log.virtual_model_id
    };
    let pm_id = if drop_refs.physical_model {
        None
    } else {
        log.physical_model_id
    };
    let channel_id = if drop_refs.channel {
        None
    } else {
        log.channel_id
    };
    let cred_id = if drop_refs.credential {
        None
    } else {
        log.credential_id
    };
    // 占位符由列数机械派生 —— 消灭「43 vs 44」式手数漂移(MENDELEVIUM D8 教训)。
    let placeholders = vec!["?"; INSERT_COLS.split(',').count()].join(", ");
    let updates = INSERT_COLS
        .split(',')
        .map(str::trim)
        .filter(|c| {
            !matches!(
                *c,
                "request_id" | "record_type" | "attempt_no" | "started_at" | "started_at_source"
            )
        })
        .map(|c| format!("{c}=excluded.{c}"))
        .collect::<Vec<_>>()
        .join(", ");
    let rows = sqlx::query(&format!(
        "INSERT INTO call_logs ({INSERT_COLS}) VALUES ({placeholders}) ON CONFLICT(request_id, record_type, attempt_no) DO UPDATE SET {updates}, phase=NULL WHERE call_logs.status IS NULL"
    ))
    .bind(&log.request_id)
    .bind(log.record_type.as_str())
    .bind(log.credential_ownership.as_str())
    .bind(log.attempt_no)
    .bind(&log.started_at_source)
    .bind(log.created_at)
    .bind(user_id)
    .bind(&log.caller_user_id)
    .bind(log.caller_api_key_id)
    .bind(api_key_id)
    .bind(vm_id)
    .bind(pm_id)
    .bind(channel_id)
    .bind(cred_id)
    .bind(log.prompt_tokens)
    .bind(log.completion_tokens)
    .bind(log.total_tokens)
    .bind(log.cached_tokens)
    .bind(log.cache_write_tokens)
    .bind(log.cache_write_1h_tokens)
    .bind(log.reasoning_tokens)
    .bind(log.list_micros)
    .bind(log.multiplier_ppm)
    .bind(log.quote_micros)
    .bind(log.latency_ms)
    .bind(log.ttft_ms)
    .bind(log.duration_ms)
    .bind(log.status.as_i64())
    .bind(&log.error_message)
    .bind(&log.client_ip)
    .bind(log.created_at)
    .bind(log.started_at)
    // CADMIUM_V1 R4 五列(与 INSERT_COLS 同序;失败行归因不再结构性缺失)
    .bind(&log.error_code)
    .bind(log.error_source)
    .bind(log.upstream_status)
    // BARIUM_V1 D1(142/TG09):网关→用户响应码(消费侧事实;与 upstream_status 分义)
    .bind(log.http_status)
    // GALLIUM_V1 D9(048):估算诚实位
    .bind(log.usage_estimated)
    // GERMANIUM_V1 D1(050):客户端上下文与上游单号
    .bind(&log.user_agent)
    .bind(&log.upstream_request_id)
    // SELENIUM_V1 D5(054):请求三伴随(与 INSERT_COLS 同序)
    .bind(&log.request_path)
    .bind(log.stream)
    .bind(&log.reasoning_effort)
    // WO-150 T4(业主令①):client_key/model_vendor 名称键退役(统计以
    // user_agent / vendor_model_id 事实键分组,名称读取时投影)。
    .bind(&log.billing_mode)
    .bind(log.rate_input_micros)
    .bind(log.rate_output_micros)
    .bind(log.rate_cache_read_micros)
    .bind(log.rate_cache_write_micros)
    .bind(&log.conversion_json)
    // HYDRARGYUM_V1 D7b(第七十次业主令③):上游错误**原文**(完整 error 对象,
    // 不截断)—— 管理员在全局用量界面据此看到上游原话(审计 V-016)。
    .bind(&log.upstream_detail)
    .bind(&log.settlement_ref)
    // LAWRENCIUM_V1 D6/D7 + FLEROVIUM_V1 D5:归属与状态机(金额归钱包域)
    .bind(&log.payer_kind)
    .bind(&log.payee_kind)
    .bind(&log.settlement_status)
    .bind(log.price_version_id)
    // WO-149 T4(业主令③):流量两列(与 INSERT_COLS 同序)
    .bind(log.upstream_bytes)
    .bind(log.downstream_bytes)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    // WO-153 令①:识别维预聚合(写时归一)。`rows_affected() == 1` 恰是「新建终态行
    // 或把排队行推到终态」这一次迁移 —— 与插入/终态触发器同一次状态变更,重写已
    // 终态行恒 0 行(DO UPDATE 带 `WHERE status IS NULL`)⇒ 不会二次累加。
    if rows == 1 {
        // 识别维预聚合与事实行同事务:**失败即整体回滚**,由调用方重试 ——
        // 不存在「事实行留下、派生聚合缺失」的中间态,故无需事后对账/重建。
        upsert_dim_rollup_row(&mut *tx, log).await?;
    }
    Ok(rows == 1)
}

/// 识别维预聚合的写入期维护(WO-153 令①;与 `usage_rollup_dim_hourly` 一一对应)。
///
/// 三条归一键在**这里**一次算定(读面零归一、零 `SELECT DISTINCT`、零 TEMP 表):
/// * `client` —— `user_agent` 经客户端识别规则表 → 条目键(未命中 = `other`);
/// * `model_vendor` —— `COALESCE(pm_name_snapshot, physical_models.vendor_model_id)` 事实
///   经厂商规则表 → 条目键(未命中 = `other`);
/// * `error_source` —— 成功行 = 空串(不参与失败分诊);失败行 = 主责域,未标注 = `unattributed`。
///
/// 基数有界:三键都取自**闭集条目**(规则表 + other / 域闭集),不随 UA 原串或上游
/// 模型名增长 —— 这是「恶意 UA 洪泛不得撑爆预聚合表」的结构性保证。
async fn upsert_dim_rollup_row(
    conn: &mut sqlx::SqliteConnection,
    log: &CallLog,
) -> Result<(), sqlx::Error> {
    let attempt_no = log.attempt_no;
    let record_type = log.record_type.as_str();
    // 事实列:客户端 UA 与厂商事实(快照优先;物理模型已删则快照仍可判)。
    let (ua, vendor_fact): (Option<String>, Option<String>) = sqlx::query_as(
        "SELECT l.user_agent, \
                NULLIF(COALESCE(NULLIF(l.pm_name_snapshot, ''), pm.vendor_model_id), '') \
         FROM call_logs l LEFT JOIN physical_models pm ON pm.id = l.physical_model_id \
         WHERE l.request_id = ? AND l.record_type = ? AND l.attempt_no IS ?",
    )
    .bind(&log.request_id)
    .bind(record_type)
    .bind(attempt_no)
    .fetch_one(&mut *conn)
    .await?;
    // 统计面口径(WO-152):空 UA = **未命中** ⇒ 归 `other`;
    // `classify("")` 的 `unknown` 是落账行语义,不参与统计分组(两轨必须同值)。
    let client_key = match ua.as_deref().map(str::trim) {
        Some(ua) if !ua.is_empty() => crate::client_registry::classify(ua),
        _ => "other".to_string(),
    };
    let vendor_key = match vendor_fact.as_deref() {
        Some(fact) if !fact.is_empty() => crate::vendor_registry::classify(fact).to_string(),
        _ => "other".to_string(),
    };
    let error_key = if log.status.as_i64() == 1 {
        String::new()
    } else {
        log.error_source.unwrap_or("unattributed").to_string()
    };
    // 度量表达式与触发器逐字同式(单行来源 = call_logs;禁 Rust 侧重算,防两处漂移)。
    // UNPENTSEPTIUM_V1(T2):调用事实行 → 调用度量轨(主键无 record_type);
    // 账务腿(production)→ 账务轨(原表)。两表列集相同,仅主键与去向不同。
    let call_side = record_type == RecordType::Consumption.as_str();
    let (dim_table, dim_conflict, rt_name) = if call_side {
        (
            "usage_call_rollup_dim_hourly",
            "dim, dim_key, hour_ts, status",
            "credential_ownership",
        )
    } else {
        (
            "usage_rollup_dim_hourly",
            "dim, dim_key, record_type, hour_ts, status",
            "record_type",
        )
    };
    sqlx::query(&format!(
        "INSERT INTO {dim_table} (dim, dim_key, hour_ts, {rt_name}, status, \
             calls, prompt_tokens, completion_tokens, total_tokens, cached_tokens, cost_micros, \
             payable_micros, client_error_calls, protection_rejected_calls, billing_error_calls, \
             latency_ms_total, upstream_bytes, downstream_bytes) \
         SELECT d.dim, d.dim_key, l.created_at / 3600 * 3600, l.{rt_name}, l.status, 1, \
                l.prompt_tokens, l.completion_tokens, l.total_tokens, l.cached_tokens, \
                l.quote_micros, COALESCE(l.list_micros, 0), \
                CASE WHEN l.status = 0 AND (l.error_source IN ('client','offer','routing','driver') OR (l.error_source = 'upstream' AND l.http_status BETWEEN 400 AND 499 AND COALESCE(l.error_code,'') <> 'upstream_billing')) THEN 1 ELSE 0 END, \
                CASE WHEN l.status = 0 AND l.error_source = 'platform' \
                          AND l.error_code IN ('rate_limit_exceeded', 'quota_exceeded', \
                                               'concurrency_limit_exceeded', \
                                               'provider_capacity_exhausted', \
                                               'provider_credential_cooling') \
                     THEN 1 ELSE 0 END, \
                CASE WHEN l.status = 0 AND l.error_code = 'upstream_billing' THEN 1 ELSE 0 END, \
                COALESCE(l.latency_ms, 0), l.upstream_bytes, l.downstream_bytes \
         FROM call_logs l \
         CROSS JOIN (SELECT ?1 AS dim, ?2 AS dim_key \
                     UNION ALL SELECT ?3, ?4 \
                     UNION ALL SELECT ?5, ?6) d \
         WHERE l.request_id = ?7 AND l.record_type = ?8 AND l.attempt_no IS ?9 \
         ON CONFLICT({dim_conflict}) DO UPDATE SET \
             calls = {dim_table}.calls + excluded.calls, \
             prompt_tokens = {dim_table}.prompt_tokens + excluded.prompt_tokens, \
             completion_tokens = {dim_table}.completion_tokens \
                 + excluded.completion_tokens, \
             total_tokens = {dim_table}.total_tokens + excluded.total_tokens, \
             cached_tokens = {dim_table}.cached_tokens + excluded.cached_tokens, \
             cost_micros = {dim_table}.cost_micros + excluded.cost_micros, \
             payable_micros = {dim_table}.payable_micros + excluded.payable_micros, \
             client_error_calls = {dim_table}.client_error_calls \
                 + excluded.client_error_calls, \
             protection_rejected_calls = {dim_table}.protection_rejected_calls \
                 + excluded.protection_rejected_calls, \
             billing_error_calls = {dim_table}.billing_error_calls \
                 + excluded.billing_error_calls, \
             latency_ms_total = {dim_table}.latency_ms_total \
                 + excluded.latency_ms_total, \
             upstream_bytes = {dim_table}.upstream_bytes + excluded.upstream_bytes, \
             downstream_bytes = {dim_table}.downstream_bytes \
                 + excluded.downstream_bytes"
    ))
    .bind("client")
    .bind(&client_key)
    .bind("model_vendor")
    .bind(&vendor_key)
    .bind("error_source")
    .bind(&error_key)
    .bind(&log.request_id)
    .bind(record_type)
    .bind(attempt_no)
    .execute(&mut *conn)
    .await?;
    // 第二张表:识别维 × **用户**(WO-153 令①业主裁决 A)。
    // 用途 = `COUNT(DISTINCT user_id)`(公开榜 metric=users 与桶内人数)—— 该量
    // 不可由小时聚合相加得出,只能落 per-user 行;行数随真实活跃用户走。
    let (user_table, user_conflict, user_rt) = if call_side {
        (
            "usage_call_rollup_dim_user_hourly",
            "dim, dim_key, user_id, hour_ts",
            "credential_ownership",
        )
    } else {
        (
            "usage_rollup_dim_user_hourly",
            "dim, dim_key, user_id, record_type, hour_ts",
            "record_type",
        )
    };
    sqlx::query(&format!(
        "INSERT INTO {user_table} \
             (dim, dim_key, user_id, hour_ts, {user_rt}, calls, total_tokens) \
         SELECT d.dim, d.dim_key, COALESCE(l.user_id, ''), l.created_at / 3600 * 3600, \
                l.{user_rt}, 1, l.total_tokens \
         FROM call_logs l \
         CROSS JOIN (SELECT ?1 AS dim, ?2 AS dim_key \
                     UNION ALL SELECT ?3, ?4) d \
         WHERE l.request_id = ?5 AND l.record_type = ?6 AND l.attempt_no IS ?7 \
           AND l.status = 1 \
         ON CONFLICT({user_conflict}) DO UPDATE SET \
             calls = {user_table}.calls + excluded.calls, \
             total_tokens = {user_table}.total_tokens + excluded.total_tokens"
    ))
    .bind("client")
    .bind(&client_key)
    .bind("model_vendor")
    .bind(&vendor_key)
    .bind(&log.request_id)
    .bind(record_type)
    .bind(attempt_no)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// 写入一行(request_id UNIQUE INSERT OR IGNORE 幂等,绝不静默失败丢日志;
/// rollup 增量由 030 `trg_call_logs_rollup` AFTER INSERT 触发器同事务维护 ——
/// V5 恒等 DB 强制,幂等命中跳过行不触发)。TPM 记账(GRANITE D2)边界单点。
///
/// 瞬时锁竞争(`SQLITE_BUSY`/`LOCKED`;WAL checkpoint TRUNCATE 或大批量写并发)
/// 退避重试至多 3 次 —— 落账是 V1 的最后一环,不能用「重试已用尽」换丢行。
///
/// **NEPTUNIUM_V1 D10b(业主令⑧ / 审计 S-02)**:「退避」与「持锁」在类型上互斥 ——
/// 一次尝试收进 [`try_insert_once`],**事务的作用域 = 该函数的作用域**;`tx` 在
/// 函数返回前已 commit 或被 `Drop` 回滚归还连接,故本函数的 `sleep` 全程
/// **零连接、零未析构事务**。旧形把 `tx` 放在 loop body 内、失败分支不消费它 ⇒
/// 析构只在作用域末 ⇒ 100/200/400ms 退避全程占着连接;缺省
/// `db_max_connections = 1` 下 = 全进程 DB 停顿(退避恰在锁竞争时发生,
/// 把拥塞放大成停顿)。
/// 速度聚合读数(PLATINUM_V2 D6 / AC-05):精确档 = 代理行(有真实首字、
/// completion ≥ 100、生成期 latency−ttft ≥ 100ms);估算档 = 会话导入行
/// (completion ≥ 200、latency ≥ 1000ms,分母含首字等待)。**和除口径**:
/// 调用方按 `Σ output / (Σ generation_ms / 1000)` 计算,禁逐条平均。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SpeedAggregate {
    pub exact_output_tokens: i64,
    pub exact_generation_ms: i64,
    pub exact_samples: i64,
    pub estimated_output_tokens: i64,
    pub estimated_duration_ms: i64,
    pub estimated_samples: i64,
    pub exact_ttft_samples: i64,
    pub estimated_ttft_samples: i64,
}

/// 速度口径维度筛选(UNBIOCTIUM 批5 令⑧):速度/首字统计随管理端筛选器,
/// 而非固定「近 7 天」。字段与 `UsageDims` 同列同名;None = 不过滤。
/// username 维与 `UsageSpec` 同尺 = users 表 LIKE 匹配( ESCAPE 转义同源)。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SpeedFilter {
    pub user_id: Option<String>,
    pub username: Option<String>,
    pub virtual_model_id: Option<i64>,
    pub channel_id: Option<i64>,
}

/// 速度两查共用的 WHERE 段(时间窗两界占位符在最前,由调用方先绑;
/// 维度占位符按 user_id → username → virtual_model_id → channel_id 序追加)。
fn speed_where(filter: &SpeedFilter) -> String {
    let mut w = String::from(
        "FROM call_logs WHERE record_type = 'consumption' AND status IS NOT NULL \
         AND created_at >= ? AND created_at < ?",
    );
    if filter.user_id.is_some() {
        w.push_str(" AND user_id = ?");
    }
    if filter.username.is_some() {
        w.push_str(" AND user_id IN (SELECT id FROM users WHERE username LIKE ? ESCAPE '\\')");
    }
    if filter.virtual_model_id.is_some() {
        w.push_str(" AND virtual_model_id = ?");
    }
    if filter.channel_id.is_some() {
        w.push_str(" AND channel_id = ?");
    }
    w
}

/// 读取时间窗内的速度聚合(单条 set-based 语句;禁 N+1 行扫描)。
pub async fn speed_aggregate(
    pool: &sqlx::SqlitePool,
    from: i64,
    to: i64,
    filter: &SpeedFilter,
) -> Result<SpeedAggregate, sqlx::Error> {
    let sql = format!(
        "SELECT \
           COALESCE(SUM(CASE WHEN usage_estimated = 0 AND ttft_ms IS NOT NULL \
             AND completion_tokens >= 100 AND latency_ms - ttft_ms >= 100 \
             THEN completion_tokens ELSE 0 END), 0), \
           COALESCE(SUM(CASE WHEN usage_estimated = 0 AND ttft_ms IS NOT NULL \
             AND completion_tokens >= 100 AND latency_ms - ttft_ms >= 100 \
             THEN latency_ms - ttft_ms ELSE 0 END), 0), \
           COALESCE(COUNT(CASE WHEN usage_estimated = 0 AND ttft_ms IS NOT NULL \
             AND completion_tokens >= 100 AND latency_ms - ttft_ms >= 100 THEN 1 END), 0), \
           COALESCE(SUM(CASE WHEN usage_estimated = 1 AND completion_tokens >= 200 \
             AND latency_ms >= 1000 THEN completion_tokens ELSE 0 END), 0), \
           COALESCE(SUM(CASE WHEN usage_estimated = 1 AND completion_tokens >= 200 \
             AND latency_ms >= 1000 THEN latency_ms ELSE 0 END), 0), \
           COALESCE(COUNT(CASE WHEN usage_estimated = 1 AND completion_tokens >= 200 \
             AND latency_ms >= 1000 THEN 1 END), 0), \
           COALESCE(COUNT(CASE WHEN usage_estimated = 0 AND ttft_ms IS NOT NULL \
             AND status = 1 THEN 1 END), 0), \
           COALESCE(COUNT(CASE WHEN usage_estimated = 1 AND ttft_ms IS NOT NULL THEN 1 END), 0) \
         {w}",
        w = speed_where(filter)
    );
    let mut q = sqlx::query_as::<_, (i64, i64, i64, i64, i64, i64, i64, i64)>(&sql)
        .bind(from)
        .bind(to);
    if let Some(u) = filter.user_id.as_deref() {
        q = q.bind(u);
    }
    if let Some(un) = filter.username.as_deref() {
        q = q.bind(format!("%{}%", crate::spec::like_escape(un)));
    }
    if let Some(vm) = filter.virtual_model_id {
        q = q.bind(vm);
    }
    if let Some(ch) = filter.channel_id {
        q = q.bind(ch);
    }
    let row = q.fetch_one(pool).await?;
    let (
        exact_output_tokens,
        exact_generation_ms,
        exact_samples,
        estimated_output_tokens,
        estimated_duration_ms,
        estimated_samples,
        exact_ttft_samples,
        estimated_ttft_samples,
    ) = row;
    Ok(SpeedAggregate {
        exact_output_tokens,
        exact_generation_ms,
        exact_samples,
        estimated_output_tokens,
        estimated_duration_ms,
        estimated_samples,
        exact_ttft_samples,
        estimated_ttft_samples,
    })
}

/// 首字中位数样本(精确 / 估算两档;调用方排序取中位数)。
/// 上限 10000 行 = 有界读,防单次管理查询拉爆内存。
pub async fn ttft_samples(
    pool: &sqlx::SqlitePool,
    from: i64,
    to: i64,
    estimated: bool,
    filter: &SpeedFilter,
) -> Result<Vec<Option<i64>>, sqlx::Error> {
    let sql = format!(
        "SELECT ttft_ms {w} \
           AND usage_estimated = ? AND ttft_ms IS NOT NULL LIMIT 10000",
        w = speed_where(filter)
    );
    let mut q = sqlx::query_scalar::<_, Option<i64>>(&sql)
        .bind(from)
        .bind(to);
    if let Some(u) = filter.user_id.as_deref() {
        q = q.bind(u);
    }
    if let Some(un) = filter.username.as_deref() {
        q = q.bind(format!("%{}%", crate::spec::like_escape(un)));
    }
    if let Some(vm) = filter.virtual_model_id {
        q = q.bind(vm);
    }
    if let Some(ch) = filter.channel_id {
        q = q.bind(ch);
    }
    q.bind(i64::from(estimated)).fetch_all(pool).await
}

pub async fn insert_once(
    pool: &sqlx::SqlitePool,
    existence: &dyn AttributionExistence,
    log: &CallLog,
) -> Result<(), sqlx::Error> {
    let mut attempt = 0u32;
    loop {
        match try_insert_once(pool, existence, log).await {
            Ok(()) => return Ok(()),
            Err(e) if is_transient_lock(&e) && attempt < 3 => {}
            Err(e) => return Err(e),
        }
        attempt += 1;
        // 走到这里 = 上一次尝试的事务已提交或已随 `Drop` 回滚**(并归还连接)**;
        // `insert_row` 的事务内失败经 `?` 早退,同样先于本次 sleep。
        tokio::time::sleep(std::time::Duration::from_millis(50 * (1 << attempt))).await;
    }
}

/// 单次落账尝试(事务只活在本函数体内;成功 = `commit` 消费 `tx`,失败 = `?` 早退
/// 触发 `Drop for Transaction` 回滚并归还池连接)—— 调用方的退避 sleep 因此
/// 结构性地拿不到「未析构事务」。
async fn try_insert_once(
    pool: &sqlx::SqlitePool,
    existence: &dyn AttributionExistence,
    log: &CallLog,
) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let inserted = insert_row(&mut tx, log, existence).await?;
    // IRIDIUM_V1 D2.3(IR-B07):`INSERT OR IGNORE` 命中重复 request_id 时，
    // 新用量行被静默吞掉且 rollup 触发器不触发 = 「调用成功但账单没有」。
    // request_id 已改由服务端生成(UUIDv7)，此告警是撞键的**可观测兜底**：
    // 一旦出现即说明上游存在重复键源（旧客户端头/并发缺陷），必须取证。
    if !inserted {
        tracing::warn!(
            request_id = %log.request_id,
            user_id = %log.user_id,
            "call_logs duplicate request_id ignored (row not recorded; investigate key source)"
        );
    }
    tx.commit().await?;
    // J-10(NEODYMIUM_V1):TPM 记账由装配层注入的 TokenAccounting
    // 承载(reporter 层),账本模块零限流感知
    Ok(())
}

/// 批量写入(单事务原子;触发器逐行维护 rollup,提交后 TPM 记账;
/// MOSCOVIUM_V1 D2:撮合轨迹同事务 —— 账本行与轨迹共享单写锁窗口)。
///
/// 事务内**执行态失败**走保守路径:批量整体成功仅一次提交;任一非瞬时失败
/// (除锁竞争外)直接上抛,由 reporter 逐行兜底(`insert_once` 自带锁退避),
/// 逐行路径不会放大成「批量重试 × N 行」。
pub async fn insert_batch(
    pool: &sqlx::SqlitePool,
    existence: &dyn AttributionExistence,
    batch: &[CallLog],
    matches: &[crate::call_matches::CallMatchRow],
) -> Result<(), sqlx::Error> {
    if batch.is_empty() {
        return Ok(());
    }
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    for log in batch {
        insert_row(&mut tx, log, existence).await?;
    }
    crate::call_matches::insert_matches_tx(&mut tx, matches).await?;
    tx.commit().await?;
    // J-10:TPM 记账在 reporter 层经注入的 TokenAccounting 承载
    Ok(())
}

/// 归因删除同步(D1.3 矩阵):实体硬删后,rollup 该归因值整体并入文本哨兵 ''。
/// 两步单事务 = ①按剩余键分组合并(ON CONFLICT 累加)②删除原键行。
/// CURIUM D5(CU-12):池版降为薄包装(独立事务);**删除路径一律走 [`unbind_rollup_user_tx`]
/// 并入实体删除事务** —— 旧「提交后另起事务解绑」存在崩溃窗(detail 已并哨兵
/// 而 rollup 仍带原键),须等 3600s 巡检才显形。
pub async fn unbind_rollup_user(pool: &sqlx::SqlitePool, user_id: &str) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    unbind_rollup_user_tx(&mut tx, user_id).await?;
    tx.commit().await?;
    Ok(())
}

/// 事务内归因删除同步(用户维;调用方持事务边界,CURIUM D5 / CU-12)。
pub async fn unbind_rollup_user_tx(
    conn: &mut sqlx::SqliteConnection,
    user_id: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO usage_rollup_hourly AS r (hour_ts, user_id, api_key_id, virtual_model_id, \
             channel_id, physical_model_id, credential_id, status, record_type, calls, prompt_tokens, \
             completion_tokens, total_tokens, cached_tokens, cost_micros, payable_micros, \
             client_error_calls, protection_rejected_calls, billing_error_calls, latency_ms_total, \
             upstream_bytes, downstream_bytes) \
         SELECT hour_ts, '', api_key_id, virtual_model_id, channel_id, physical_model_id, \
                credential_id, status, record_type, SUM(calls), SUM(prompt_tokens), SUM(completion_tokens), \
                SUM(total_tokens), SUM(cached_tokens), SUM(cost_micros), SUM(payable_micros), \
                SUM(client_error_calls), SUM(protection_rejected_calls), \
                SUM(billing_error_calls), SUM(latency_ms_total), SUM(upstream_bytes), \
                SUM(downstream_bytes) \
         FROM usage_rollup_hourly WHERE user_id = ? \
         GROUP BY hour_ts, api_key_id, virtual_model_id, channel_id, physical_model_id, \
                  credential_id, status, record_type \
         ON CONFLICT(hour_ts, user_id, api_key_id, virtual_model_id, channel_id, \
             physical_model_id, credential_id, status, record_type) DO UPDATE SET \
             calls = r.calls + excluded.calls, \
             prompt_tokens = r.prompt_tokens + excluded.prompt_tokens, \
             completion_tokens = r.completion_tokens + excluded.completion_tokens, \
             total_tokens = r.total_tokens + excluded.total_tokens, \
             cached_tokens = r.cached_tokens + excluded.cached_tokens, \
             cost_micros = r.cost_micros + excluded.cost_micros, \
             payable_micros = r.payable_micros + excluded.payable_micros, \
             client_error_calls = r.client_error_calls + excluded.client_error_calls, \
             protection_rejected_calls = r.protection_rejected_calls \
                 + excluded.protection_rejected_calls, \
             billing_error_calls = r.billing_error_calls + excluded.billing_error_calls, \
             latency_ms_total = r.latency_ms_total + excluded.latency_ms_total, \
             upstream_bytes = r.upstream_bytes + excluded.upstream_bytes, \
             downstream_bytes = r.downstream_bytes + excluded.downstream_bytes",
    )
    .bind(user_id)
    .execute(&mut *conn)
    .await?;
    sqlx::query("DELETE FROM usage_rollup_hourly WHERE user_id = ?")
        .bind(user_id)
        .execute(&mut *conn)
        .await?;
    // UNPENTSEPTIUM_V1(T2/T3):调用度量轨同律(user 维墓碑;归属取 MAX)。
    sqlx::query(
        "INSERT INTO usage_call_rollup_hourly AS r (hour_ts, user_id, api_key_id, virtual_model_id, \
             channel_id, physical_model_id, credential_id, status, credential_ownership, calls, prompt_tokens, \
             completion_tokens, total_tokens, cached_tokens, cost_micros, payable_micros, \
             client_error_calls, protection_rejected_calls, billing_error_calls, latency_ms_total, \
             upstream_bytes, downstream_bytes) \
         SELECT hour_ts, '', api_key_id, virtual_model_id, channel_id, physical_model_id, \
                credential_id, status, MAX(credential_ownership), SUM(calls), SUM(prompt_tokens), \
                SUM(completion_tokens), SUM(total_tokens), SUM(cached_tokens), \
                SUM(cost_micros), SUM(payable_micros), SUM(client_error_calls), \
                SUM(protection_rejected_calls), SUM(billing_error_calls), SUM(latency_ms_total), SUM(upstream_bytes), \
                SUM(downstream_bytes) \
         FROM usage_call_rollup_hourly WHERE user_id = ? \
         GROUP BY hour_ts, api_key_id, virtual_model_id, channel_id, physical_model_id, \
                  credential_id, status \
         ON CONFLICT(hour_ts, user_id, api_key_id, virtual_model_id, channel_id, \
             physical_model_id, credential_id, status) DO UPDATE SET \
             calls = r.calls + excluded.calls, \
             prompt_tokens = r.prompt_tokens + excluded.prompt_tokens, \
             completion_tokens = r.completion_tokens + excluded.completion_tokens, \
             total_tokens = r.total_tokens + excluded.total_tokens, \
             cached_tokens = r.cached_tokens + excluded.cached_tokens, \
             cost_micros = r.cost_micros + excluded.cost_micros, \
             payable_micros = r.payable_micros + excluded.payable_micros, \
             client_error_calls = r.client_error_calls + excluded.client_error_calls, \
             protection_rejected_calls = r.protection_rejected_calls \
                 + excluded.protection_rejected_calls, \
             billing_error_calls = r.billing_error_calls + excluded.billing_error_calls, \
             latency_ms_total = r.latency_ms_total + excluded.latency_ms_total, \
             upstream_bytes = r.upstream_bytes + excluded.upstream_bytes, \
             downstream_bytes = r.downstream_bytes + excluded.downstream_bytes",
    )
    .bind(user_id)
    .execute(&mut *conn)
    .await?;
    sqlx::query("DELETE FROM usage_call_rollup_hourly WHERE user_id = ?")
        .bind(user_id)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// 归因维枚举(列名常量白名单;SQL 拼接面封闭)。
#[derive(Debug, Clone, Copy)]
pub enum UnbindDim {
    ApiKey,
    VirtualModel,
    Channel,
    PhysicalModel,
    Credential,
}

impl UnbindDim {
    fn column(self) -> &'static str {
        match self {
            Self::ApiKey => "api_key_id",
            Self::VirtualModel => "virtual_model_id",
            Self::Channel => "channel_id",
            Self::PhysicalModel => "physical_model_id",
            Self::Credential => "credential_id",
        }
    }
    /// CASE 替换标记:目标维 → 0,其余保持
    fn markers(self) -> (i64, i64, i64, i64, i64) {
        match self {
            Self::ApiKey => (0, 1, 1, 1, 1),
            Self::VirtualModel => (1, 0, 1, 1, 1),
            Self::Channel => (1, 1, 0, 1, 1),
            Self::PhysicalModel => (1, 1, 1, 0, 1),
            Self::Credential => (1, 1, 1, 1, 0),
        }
    }
}

/// 整数归因维统一并入 0 哨兵(删除矩阵单源;调用点 = 各仓储删除路径)。
/// CURIUM D5(CU-12):池版降为薄包装(独立事务);删除路径一律走 [`unbind_rollup_dim_tx`]
/// 并入实体删除事务(理由同 [`unbind_rollup_user`])。
pub async fn unbind_rollup_dim(
    pool: &sqlx::SqlitePool,
    dim: UnbindDim,
    id: i64,
) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    unbind_rollup_dim_tx(&mut tx, dim, id).await?;
    tx.commit().await?;
    Ok(())
}

/// 事务内整数归因维并 0 哨兵(调用方持事务边界,CURIUM D5 / CU-12)。
pub async fn unbind_rollup_dim_tx(
    conn: &mut sqlx::SqliteConnection,
    dim: UnbindDim,
    id: i64,
) -> Result<(), sqlx::Error> {
    let col = dim.column();
    let (a, v, c, p, r) = dim.markers();
    let sql = format!(
        "INSERT INTO usage_rollup_hourly AS r (hour_ts, user_id, api_key_id, virtual_model_id, \
             channel_id, physical_model_id, credential_id, status, record_type, calls, prompt_tokens, \
             completion_tokens, total_tokens, cached_tokens, cost_micros, payable_micros, \
             client_error_calls, protection_rejected_calls, billing_error_calls, latency_ms_total, \
             upstream_bytes, downstream_bytes) \
         SELECT hour_ts, user_id, \
                CASE WHEN ?1 = 0 THEN 0 ELSE api_key_id END, \
                CASE WHEN ?2 = 0 THEN 0 ELSE virtual_model_id END, \
                CASE WHEN ?3 = 0 THEN 0 ELSE channel_id END, \
                CASE WHEN ?4 = 0 THEN 0 ELSE physical_model_id END, \
                CASE WHEN ?5 = 0 THEN 0 ELSE credential_id END, \
                status, record_type, SUM(calls), SUM(prompt_tokens), SUM(completion_tokens), \
                SUM(total_tokens), SUM(cached_tokens), SUM(cost_micros), SUM(payable_micros), \
                SUM(client_error_calls), SUM(protection_rejected_calls), \
                SUM(billing_error_calls), SUM(latency_ms_total), SUM(upstream_bytes), \
                SUM(downstream_bytes) \
         FROM usage_rollup_hourly WHERE {col} = ?6 \
         GROUP BY hour_ts, user_id, \
                CASE WHEN ?1 = 0 THEN 0 ELSE api_key_id END, \
                CASE WHEN ?2 = 0 THEN 0 ELSE virtual_model_id END, \
                CASE WHEN ?3 = 0 THEN 0 ELSE channel_id END, \
                CASE WHEN ?4 = 0 THEN 0 ELSE physical_model_id END, \
                CASE WHEN ?5 = 0 THEN 0 ELSE credential_id END, \
                status, record_type \
         ON CONFLICT(hour_ts, user_id, api_key_id, virtual_model_id, channel_id, \
             physical_model_id, credential_id, status, record_type) DO UPDATE SET \
             calls = r.calls + excluded.calls, \
             prompt_tokens = r.prompt_tokens + excluded.prompt_tokens, \
             completion_tokens = r.completion_tokens + excluded.completion_tokens, \
             total_tokens = r.total_tokens + excluded.total_tokens, \
             cached_tokens = r.cached_tokens + excluded.cached_tokens, \
             cost_micros = r.cost_micros + excluded.cost_micros, \
             payable_micros = r.payable_micros + excluded.payable_micros, \
             client_error_calls = r.client_error_calls + excluded.client_error_calls, \
             protection_rejected_calls = r.protection_rejected_calls \
                 + excluded.protection_rejected_calls, \
             billing_error_calls = r.billing_error_calls + excluded.billing_error_calls, \
             latency_ms_total = r.latency_ms_total + excluded.latency_ms_total, \
             upstream_bytes = r.upstream_bytes + excluded.upstream_bytes, \
             downstream_bytes = r.downstream_bytes + excluded.downstream_bytes"
    );
    sqlx::query(&sql)
        .bind(a)
        .bind(v)
        .bind(c)
        .bind(p)
        .bind(r)
        .bind(id)
        .execute(&mut *conn)
        .await?;
    sqlx::query(&format!("DELETE FROM usage_rollup_hourly WHERE {col} = ?"))
        .bind(id)
        .execute(&mut *conn)
        .await?;
    // UNPENTSEPTIUM_V1(T2/T3):调用度量轨同律(归属取 MAX;聚合键不含归属)。
    let sql_call = format!(
        "INSERT INTO usage_call_rollup_hourly AS r (hour_ts, user_id, api_key_id, virtual_model_id, \
             channel_id, physical_model_id, credential_id, status, credential_ownership, calls, prompt_tokens, \
             completion_tokens, total_tokens, cached_tokens, cost_micros, payable_micros, \
             client_error_calls, protection_rejected_calls, billing_error_calls, latency_ms_total, \
             upstream_bytes, downstream_bytes) \
         SELECT hour_ts, user_id, \
                CASE WHEN ?1 = 0 THEN 0 ELSE api_key_id END, \
                CASE WHEN ?2 = 0 THEN 0 ELSE virtual_model_id END, \
                CASE WHEN ?3 = 0 THEN 0 ELSE channel_id END, \
                CASE WHEN ?4 = 0 THEN 0 ELSE physical_model_id END, \
                CASE WHEN ?5 = 0 THEN 0 ELSE credential_id END, \
                status, MAX(credential_ownership), SUM(calls), SUM(prompt_tokens), SUM(completion_tokens), \
                SUM(total_tokens), SUM(cached_tokens), SUM(cost_micros), SUM(payable_micros), \
                SUM(client_error_calls), SUM(protection_rejected_calls), \
                SUM(billing_error_calls), SUM(latency_ms_total), SUM(upstream_bytes), \
                SUM(downstream_bytes) \
         FROM usage_call_rollup_hourly WHERE {col} = ?6 \
         GROUP BY hour_ts, user_id, \
                CASE WHEN ?1 = 0 THEN 0 ELSE api_key_id END, \
                CASE WHEN ?2 = 0 THEN 0 ELSE virtual_model_id END, \
                CASE WHEN ?3 = 0 THEN 0 ELSE channel_id END, \
                CASE WHEN ?4 = 0 THEN 0 ELSE physical_model_id END, \
                CASE WHEN ?5 = 0 THEN 0 ELSE credential_id END, \
                status \
         ON CONFLICT(hour_ts, user_id, api_key_id, virtual_model_id, channel_id, \
             physical_model_id, credential_id, status) DO UPDATE SET \
             calls = r.calls + excluded.calls, \
             prompt_tokens = r.prompt_tokens + excluded.prompt_tokens, \
             completion_tokens = r.completion_tokens + excluded.completion_tokens, \
             total_tokens = r.total_tokens + excluded.total_tokens, \
             cached_tokens = r.cached_tokens + excluded.cached_tokens, \
             cost_micros = r.cost_micros + excluded.cost_micros, \
             payable_micros = r.payable_micros + excluded.payable_micros, \
             client_error_calls = r.client_error_calls + excluded.client_error_calls, \
             protection_rejected_calls = r.protection_rejected_calls \
                 + excluded.protection_rejected_calls, \
             billing_error_calls = r.billing_error_calls + excluded.billing_error_calls, \
             latency_ms_total = r.latency_ms_total + excluded.latency_ms_total, \
             upstream_bytes = r.upstream_bytes + excluded.upstream_bytes, \
             downstream_bytes = r.downstream_bytes + excluded.downstream_bytes"
    );
    sqlx::query(&sql_call)
        .bind(a)
        .bind(v)
        .bind(c)
        .bind(p)
        .bind(r)
        .bind(id)
        .execute(&mut *conn)
        .await?;
    sqlx::query(&format!(
        "DELETE FROM usage_call_rollup_hourly WHERE {col} = ?"
    ))
    .bind(id)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// 明细读 DTO(报表轨在 usage_spec;本型仅 logs 明细分页消费)。
/// `cost`(USD 契约出参)在 fetch 后于 Rust 侧除回(V3:SQL 零 `/1000000.0`)。
#[derive(Debug, Clone, FromRow, Serialize)]
pub struct CallLogRow {
    pub id: i64,
    pub request_id: String,
    /// 记录类型(FLEROVIUM_V1 D1):`consumption` | `production` —— 行事实,直出。
    pub record_type: String,
    pub credential_ownership: String,
    /// 行行为人(消费 = 调用者 / 生产 = 凭证所有者)
    pub user_id: Option<String>,
    /// 调用方(发起者)—— 令③:两型同源;派生列 COALESCE(本列, 行为人)
    #[sqlx(default)]
    pub caller_user_id: Option<String>,
    /// 调用方密钥行(令③:生产行同样有值)
    #[sqlx(default)]
    pub caller_api_key_id: Option<i64>,
    pub api_key_id: Option<i64>,
    pub virtual_model_id: Option<i64>,
    pub physical_model_id: Option<i64>,
    /// 上游归因(PRISM D5;NULL = 未归因/实体已删)
    pub channel_id: Option<i64>,
    pub credential_id: Option<i64>,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub total_tokens: i64,
    pub cached_tokens: i64,
    /// 原价(micro-USD;令⑥:仅计价模式 + 模型价,零倍率)
    #[serde(skip)]
    pub list_micros: Option<i64>,
    /// 本行适用倍率(消费 = 出售;生产 = 收购)
    #[serde(skip)]
    pub multiplier_ppm: i64,
    /// 定价应结额 = 原价 × 倍率(消费 = 应扣;生产 = 应收)
    #[serde(skip)]
    pub quote_micros: i64,
    /// 契约出参(原价 USD 十进制;序列化边界填充)
    #[sqlx(default)]
    pub list: Option<f64>,
    /// 契约出参(折后应结额 USD 十进制)
    #[sqlx(default)]
    pub quote: f64,
    pub latency_ms: Option<i64>,
    /// 首 Token 延迟(HORIZON_V1 D11 / V-6:仅流式行有值;非流式/图片 NULL)
    pub ttft_ms: Option<i64>,
    /// 端到端耗时(OSMIUM_V1 D10;NULL = 存量行,该列引入前落账)
    pub duration_ms: Option<i64>,
    pub status: Option<Outcome>,
    #[serde(skip)]
    pub settlement_ref: Option<String>,
    pub phase: Option<String>,
    pub attempt_no: Option<i64>,
    pub finished_at: Option<TimeStamp>,
    pub started_at_source: String,
    pub error_message: Option<String>,
    /// CADMIUM_V1 R4 五枚失败归因列(与 `CallLog` 写侧同名单源;V145:
    /// **只准管理面消费**,`api::gateway::user_usage_rows` 白名单不得收录)。
    pub error_code: Option<String>,
    pub error_source: Option<String>,
    pub upstream_status: Option<i64>,
    /// BARIUM_V1 D3(TG09 / 迁移 142):**网关→用户响应码**(消费侧事实,落定码
    /// 语义 = TERMS §25)。与 upstream_status 分义:该列 = 上游应答码(归因位,
    /// 仅管理面);本列 = 用户面白名单放行(码属用户可见事实,GERMANIUM V156 同律
    /// —— 归因五件仍不出)。NULL = 码未知(存量/动态码,前端兜底词面)。
    #[sqlx(default)]
    pub http_status: Option<i64>,
    /// HYDRARGYUM_V1 D7b(第七十次业主令③ / 审计 V-016):上游错误**原文**
    /// (完整 error 对象 JSON,不截断)。与上面五枚同律:**只准管理面消费**
    /// —— `api::gateway::user_usage_rows` 白名单不得收录(上游原话是运维事实,
    /// 不是客户端语义位;用户面文案另由 `error_message` 承载)。
    #[sqlx(default)]
    pub upstream_detail: Option<String>,
    /// 估算诚实位(GALLIUM_V1 D9 / V150;048 前存量行 = 0。管理面直下发出参;
    /// 用户面经 `user_usage_rows` 白名单附带 —— 计量位非归因位,不禁)
    pub usage_estimated: i64,
    /// 客户端真实 IP(GRANITE D10;'' = 未知)
    pub client_ip: String,
    /// 客户端 UA 与上游追踪单号(GERMANIUM_V1 D1 / V156;050 前存量行 = NULL / 空串)。
    /// 两枚都是「谁发的 / 上游哪一次」的事实,非归因位 ⇒ 用户面白名单可收录。
    #[sqlx(default)]
    pub user_agent: String,
    #[sqlx(default)]
    pub upstream_request_id: Option<String>,
    /// ── LAWRENCIUM_V1 D6/D7 + FLEROVIUM_V1 D5:归属与状态机(金额归钱包域)──
    #[sqlx(default)]
    pub payer_kind: String,
    #[sqlx(default)]
    pub payee_kind: String,
    #[sqlx(default)]
    pub settlement_status: String,
    #[sqlx(default)]
    pub price_version_id: Option<i64>,
    /// 请求三伴随(SELENIUM_V1 D5 / V177;054 前存量行 = 空串 / NULL / NULL)。
    /// 「从哪条腿 / 是否流式 / 什么推理档」是调用事实非归因位 ⇒ 用户面白名单可收录。
    #[sqlx(default)]
    pub request_path: String,
    #[sqlx(default)]
    pub stream: Option<i64>,
    #[sqlx(default)]
    pub reasoning_effort: Option<String>,
    /// 计价模式(15D D02/D05:读侧字段;存量或无投影点走 sqlx default)
    #[sqlx(default)]
    pub billing_mode: String,
    pub created_at: TimeStamp,
    /// 受理锚点(令④;迁移 147 前存量行 = created_at - duration)。
    pub started_at: TimeStamp,
    /// 派生列(LEFT JOIN virtual_models):日志直接显示模型名,前端免二次映射
    pub virtual_model_name: Option<String>,
    /// 派生列(LEFT JOIN api_keys):账单"密钥名称"列(PORTAL_V2 §5.3)
    pub api_key_name: Option<String>,
    /// 派生列(LEFT JOIN users):管理端用量展示用户名(UTC_UI_V1 W5)
    pub username: Option<String>,
    /// 派生列(LEFT JOIN channels):上游归因显示名(PRISM D5)
    pub channel_slug: Option<String>,
    /// 派生位(THALLIUM_V1 D6.1/V248):渠道所挂**厂商**的图标键 —— 非 DB 列,
    /// 由 `admin_usage_logs` 在序列化前经 `registry.manifest_of` 注入(图标键是
    /// 编译期声明事实,不走 SQL;None = 无渠道/厂商无声明,前端不渲染)。
    /// `#[sqlx(default)]` 让 FromRow 在零注入的构造点(单测/非管理读)零扰动。
    #[sqlx(default)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channel_vendor_icon: Option<String>,
    /// 派生列(LEFT JOIN channel_credentials;label 空串归一 None)
    pub credential_label: Option<String>,
    /// 派生列(LEFT JOIN physical_models):上游模型 wire 名(STRATUM_V1 D3 要求③ ——
    /// 明细弹窗要呈现「这次打到哪个上游模型」，仅有内部自增 id 对用户/运维都无意义)。
    /// 仅 `usage_spec::logs` 装载;`#[sqlx(default)]` 让其它读型构造点零扰动。
    #[sqlx(default)]
    pub physical_model_name: Option<String>,
    /// 出站端点路径真值(UNTRITRIUM 批3R/Q7/追加令②:写侧 `upstream_path` 尝试
    /// 开站落库 = 接入点 base_url 含腿前缀 path 段 + RC 脚手架单源;wire 列名
    /// `upstream_endpoint` 保持契约稳定,批3 C4 的 base_url 语义退役 —— API
    /// Base URL 属商业机密)。存量行/未出站 = NULL(诚实缺位,禁伪造)。
    /// 仅 `usage_spec::logs` 装载;`#[sqlx(default)]` 让其它读型构造点零扰动。
    #[sqlx(default)]
    pub upstream_endpoint: Option<String>,
}

/// 序列化边界填充:list/quote = micros ÷ 1e6(唯一除点,V3)。
pub fn finalize_rows(rows: &mut [CallLogRow]) {
    for r in rows {
        r.list = r.list_micros.map(micros_to_usd);
        r.quote = micros_to_usd(r.quote_micros);
    }
}

/// 明细分页行的终态化单源(WO-147 D-T6):未结行时长回填 + micros→USD 出参。
/// `logs_tx` / `logs_tx_user` 共用一份泛型分页助手,行型只需实现本 trait。
pub(crate) trait LogRowOps {
    fn finish_page_row(&mut self, now: i64);
}

impl LogRowOps for CallLogRow {
    fn finish_page_row(&mut self, now: i64) {
        if self.status.is_none() {
            self.duration_ms = Some((now - self.started_at.epoch()).max(0) * 1000);
        }
        finalize_rows(std::slice::from_mut(self));
    }
}

/// 用户面瘦行(WO-147 D-T6 列裁剪):只装用户白名单投影实际读取的列;
/// `upstream_detail` 等归因/内部列在 SQL 投影层即不取 —— 白名单由
/// 「行型无此字段」结构性保证(STRATUM_V1 D3 不再依赖读面挑键)。
/// 字段类型与 [`CallLogRow`] 同名同型;序列化由 api 层白名单 wire 型承担。
#[derive(Debug, FromRow)]
pub struct UserCallLogRow {
    pub id: i64,
    pub request_id: String,
    pub record_type: String,
    pub credential_ownership: String,
    /// 行行为人(资金事实 `me` 锚)
    pub user_id: Option<String>,
    pub api_key_id: Option<i64>,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub total_tokens: i64,
    pub cached_tokens: i64,
    pub list_micros: Option<i64>,
    pub multiplier_ppm: i64,
    pub quote_micros: i64,
    #[sqlx(default)]
    pub list: Option<f64>,
    #[sqlx(default)]
    pub quote: f64,
    pub latency_ms: Option<i64>,
    pub ttft_ms: Option<i64>,
    pub duration_ms: Option<i64>,
    pub status: Option<Outcome>,
    pub settlement_ref: Option<String>,
    pub phase: Option<String>,
    pub attempt_no: Option<i64>,
    pub finished_at: Option<TimeStamp>,
    pub started_at_source: String,
    pub error_message: Option<String>,
    #[sqlx(default)]
    pub http_status: Option<i64>,
    pub usage_estimated: i64,
    pub client_ip: String,
    #[sqlx(default)]
    pub user_agent: String,
    #[sqlx(default)]
    pub request_path: String,
    #[sqlx(default)]
    pub stream: Option<i64>,
    #[sqlx(default)]
    pub reasoning_effort: Option<String>,
    #[sqlx(default)]
    pub billing_mode: String,
    #[sqlx(default)]
    pub payer_kind: String,
    #[sqlx(default)]
    pub payee_kind: String,
    #[sqlx(default)]
    pub settlement_status: String,
    pub created_at: TimeStamp,
    pub started_at: TimeStamp,
    pub virtual_model_name: Option<String>,
    pub api_key_name: Option<String>,
    pub username: Option<String>,
    #[sqlx(default)]
    pub upstream_endpoint: Option<String>,
}

impl LogRowOps for UserCallLogRow {
    fn finish_page_row(&mut self, now: i64) {
        if self.status.is_none() {
            self.duration_ms = Some((now - self.started_at.epoch()).max(0) * 1000);
        }
        self.list = self.list_micros.map(micros_to_usd);
        self.quote = micros_to_usd(self.quote_micros);
    }
}

/// 引用计数(删除预检展示;029/030 后 FK SET NULL,计数仅用于级联预览)。
pub async fn count_by_physical_model(
    pool: &sqlx::SqlitePool,
    physical_model_id: i64,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT COUNT(*) FROM call_logs WHERE physical_model_id = ?")
        .bind(physical_model_id)
        .fetch_one(pool)
        .await
}

pub async fn count_by_virtual_model(
    pool: &sqlx::SqlitePool,
    virtual_model_id: i64,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT COUNT(*) FROM call_logs WHERE virtual_model_id = ?")
        .bind(virtual_model_id)
        .fetch_one(pool)
        .await
}

/// 全量重建 rollup(DELETE + GROUP BY 回填;单事务,**仅升级后一次性回填**)。
///
/// 日常写入由触发器同事务维护,identify 维由应用同事务维护且失败即整体回滚 ——
/// 本函数不再是管理员动作,也不是漂移修复入口;只服务 schema 升级后的派生表回填。
///
/// UNPENTSEPTIUM_V1(WO-155 T2):双轨重建 —— 调用事实行(consumption/own)回填调用
/// 度量轨(主键去 `record_type`),production 回填账务轨;与触发器同一判据。
/// 同时保留流量三列(旧形态重建会把 upstream/downstream/gz 清零,
/// 与触发器口径不一致 = 重建即失真)。
pub async fn rebuild_rollup(pool: &sqlx::SqlitePool) -> Result<i64, sqlx::Error> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    // COLD_ARCHIVE_V1: archived rows are no longer in call_logs. Only rebuild
    // the hot window; rollups below the watermark are immutable history.
    let watermark: i64 = sqlx::query_scalar(
        "SELECT COALESCE((SELECT watermark_created_at FROM archive_state \
                          WHERE table_name = 'call_logs'), 0)",
    )
    .fetch_one(&mut *tx)
    .await?;
    let hour_floor = watermark.div_euclid(3600) * 3600;
    let hot_since = if watermark > 0 { hour_floor + 3600 } else { 0 };
    sqlx::query("DELETE FROM usage_rollup_hourly WHERE hour_ts > ?")
        .bind(hour_floor)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM usage_call_rollup_hourly WHERE hour_ts > ?")
        .bind(hour_floor)
        .execute(&mut *tx)
        .await?;
    // CADMIUM_V1 R7:重建与触发器同一判据(失败 ∧ 主责域 = client);
    // SQL 文本内不写 `--` 注释 —— 字符串里的行续接会把注释吞掉后续全部 SQL。
    // UNBITRIUM_V1 D5:billing_error_calls 同批重建(判据 = error_code 单码)。
    // UNPENTSEPTIUM_V1(T2):账务腿(production)→ 原表;调用事实行 → 调用度量轨
    // (主键无 record_type;同键类型恒同,类型取 MAX 只为满足非聚合列约束)。
    let res = sqlx::query(
        "INSERT INTO usage_rollup_hourly (hour_ts, user_id, api_key_id, virtual_model_id, \
            channel_id, physical_model_id, credential_id, status, record_type, calls, \
            prompt_tokens, \
            completion_tokens, total_tokens, cached_tokens, cost_micros, \
            client_error_calls, protection_rejected_calls, billing_error_calls, payable_micros, \
            latency_ms_total, upstream_bytes, downstream_bytes) \
         SELECT created_at / 3600 * 3600, COALESCE(user_id, ''), COALESCE(api_key_id, 0), \
                COALESCE(virtual_model_id, 0), COALESCE(channel_id, 0), \
                COALESCE(physical_model_id, 0), COALESCE(credential_id, 0), status, record_type, \
                COUNT(*), SUM(prompt_tokens), SUM(completion_tokens), SUM(total_tokens), \
                SUM(cached_tokens), SUM(quote_micros), \
                SUM(CASE WHEN status = 0 AND (error_source IN ('client','offer','routing','driver') OR (error_source = 'upstream' AND http_status BETWEEN 400 AND 499 AND COALESCE(error_code,'') <> 'upstream_billing')) THEN 1 ELSE 0 END), \
                SUM(CASE WHEN status = 0 AND error_source = 'platform' \
                          AND error_code IN ('rate_limit_exceeded', 'quota_exceeded', \
                                             'concurrency_limit_exceeded', \
                                             'provider_capacity_exhausted', \
                                             'provider_credential_cooling') \
                     THEN 1 ELSE 0 END), \
                SUM(CASE WHEN status = 0 AND error_code = 'upstream_billing' \
                     THEN 1 ELSE 0 END), \
                COALESCE(SUM(list_micros), 0), COALESCE(SUM(latency_ms), 0), \
                COALESCE(SUM(upstream_bytes), 0), COALESCE(SUM(downstream_bytes), 0) \
         FROM call_logs \
         WHERE record_type = 'production' AND status IS NOT NULL AND created_at >= ? \
         GROUP BY 1, 2, 3, 4, 5, 6, 7, 8, 9 \
         ON CONFLICT(hour_ts, user_id, api_key_id, virtual_model_id, channel_id, \
             physical_model_id, credential_id, status, record_type) DO UPDATE SET \
             calls = excluded.calls, prompt_tokens = excluded.prompt_tokens, \
             completion_tokens = excluded.completion_tokens, \
             total_tokens = excluded.total_tokens, cached_tokens = excluded.cached_tokens, \
             cost_micros = excluded.cost_micros, payable_micros = excluded.payable_micros, \
             client_error_calls = excluded.client_error_calls, \
             protection_rejected_calls = excluded.protection_rejected_calls, \
             billing_error_calls = excluded.billing_error_calls, \
             latency_ms_total = excluded.latency_ms_total, \
             upstream_bytes = excluded.upstream_bytes, \
             downstream_bytes = excluded.downstream_bytes",
    )
    .bind(hot_since)
    .execute(&mut *tx)
    .await?;
    let mut changed = res.rows_affected();
    let res = sqlx::query(
        "INSERT INTO usage_call_rollup_hourly (hour_ts, user_id, api_key_id, virtual_model_id, \
            channel_id, physical_model_id, credential_id, status, credential_ownership, calls, \
            prompt_tokens, \
            completion_tokens, total_tokens, cached_tokens, cost_micros, \
            client_error_calls, protection_rejected_calls, billing_error_calls, payable_micros, \
            latency_ms_total, upstream_bytes, downstream_bytes) \
         SELECT created_at / 3600 * 3600, COALESCE(user_id, ''), COALESCE(api_key_id, 0), \
                COALESCE(virtual_model_id, 0), COALESCE(channel_id, 0), \
                COALESCE(physical_model_id, 0), COALESCE(credential_id, 0), status, \
                MAX(credential_ownership), \
                COUNT(*), SUM(prompt_tokens), SUM(completion_tokens), SUM(total_tokens), \
                SUM(cached_tokens), SUM(quote_micros), \
                SUM(CASE WHEN status = 0 AND (error_source IN ('client','offer','routing','driver') OR (error_source = 'upstream' AND http_status BETWEEN 400 AND 499 AND COALESCE(error_code,'') <> 'upstream_billing')) THEN 1 ELSE 0 END), \
                SUM(CASE WHEN status = 0 AND error_source = 'platform' \
                          AND error_code IN ('rate_limit_exceeded', 'quota_exceeded', \
                                             'concurrency_limit_exceeded', \
                                             'provider_capacity_exhausted', \
                                             'provider_credential_cooling') \
                     THEN 1 ELSE 0 END), \
                SUM(CASE WHEN status = 0 AND error_code = 'upstream_billing' \
                     THEN 1 ELSE 0 END), \
                COALESCE(SUM(list_micros), 0), COALESCE(SUM(latency_ms), 0), \
                COALESCE(SUM(upstream_bytes), 0), COALESCE(SUM(downstream_bytes), 0) \
         FROM call_logs \
         WHERE record_type = 'consumption' AND status IS NOT NULL AND created_at >= ? \
         GROUP BY 1, 2, 3, 4, 5, 6, 7, 8 \
         ON CONFLICT(hour_ts, user_id, api_key_id, virtual_model_id, channel_id, \
             physical_model_id, credential_id, status) DO UPDATE SET \
             credential_ownership = excluded.credential_ownership, \
             calls = excluded.calls, prompt_tokens = excluded.prompt_tokens, \
             completion_tokens = excluded.completion_tokens, \
             total_tokens = excluded.total_tokens, cached_tokens = excluded.cached_tokens, \
             cost_micros = excluded.cost_micros, payable_micros = excluded.payable_micros, \
             client_error_calls = excluded.client_error_calls, \
             protection_rejected_calls = excluded.protection_rejected_calls, \
             billing_error_calls = excluded.billing_error_calls, \
             latency_ms_total = excluded.latency_ms_total, \
             upstream_bytes = excluded.upstream_bytes, \
             downstream_bytes = excluded.downstream_bytes",
    )
    .bind(hot_since)
    .execute(&mut *tx)
    .await?;
    changed += res.rows_affected();
    rebuild_dim_rollup_tx(&mut tx, watermark).await?;
    tx.commit().await?;
    Ok(changed as i64)
}

/// 识别维预聚合的**单独重建**(WO-153 令①:识别规则改动的回填腿)。
///
/// 为什么需要:识别维在**写入期**归一(读面零归一),代价是「规则改动」不再自动
/// 回溯历史 —— 旧口径(读取期映射)天然「规则一改历史即刻正确」。为保住这条语义,
/// 规则保存后须重算两张维表(事实仍在 `call_logs` 里,重算 = 一次 set-based 归并)。
///
/// 成本 = 扫一遍 `call_logs` 的终态行(百万级 ≈ 秒级);**只在管理员改识别规则时**
/// 触发(低频人工动作),不在任何读请求路径上。
pub async fn rebuild_dim_rollup(pool: &sqlx::SqlitePool) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let watermark: i64 = sqlx::query_scalar(
        "SELECT COALESCE((SELECT watermark_created_at FROM archive_state \
                          WHERE table_name = 'call_logs'), 0)",
    )
    .fetch_one(&mut *tx)
    .await?;
    rebuild_dim_rollup_tx(&mut tx, watermark).await?;
    tx.commit().await?;
    Ok(())
}

/// 识别维预聚合的全量重建(WO-153 令①;离线运维口,不在请求路径)。
///
/// 归一必须走 Rust 规则表 ⇒ 先按窗口内**去重事实**建 TEMP 映射(离线一次性,
/// 与已退役的读取期 TEMP 映射不同:这里是重建作业,不是每请求),再用一条
/// set-based 聚合回填三张维。TEMP 表在事务提交时自动消失。
async fn rebuild_dim_rollup_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    watermark: i64,
) -> Result<(), sqlx::Error> {
    let hour_floor = watermark.div_euclid(3600) * 3600;
    let hot_since = if watermark > 0 { hour_floor + 3600 } else { 0 };
    sqlx::query("DELETE FROM usage_rollup_dim_hourly WHERE hour_ts > ?")
        .bind(hour_floor)
        .execute(&mut **tx)
        .await?;
    sqlx::query("DELETE FROM usage_rollup_dim_user_hourly WHERE hour_ts > ?")
        .bind(hour_floor)
        .execute(&mut **tx)
        .await?;
    sqlx::query("DELETE FROM usage_call_rollup_dim_hourly WHERE hour_ts > ?")
        .bind(hour_floor)
        .execute(&mut **tx)
        .await?;
    sqlx::query("DELETE FROM usage_call_rollup_dim_user_hourly WHERE hour_ts > ?")
        .bind(hour_floor)
        .execute(&mut **tx)
        .await?;
    // 事实去重集(三型终态行;只扫热窗口)。
    let uas: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT COALESCE(user_agent, '') FROM call_logs \
         WHERE status IS NOT NULL AND created_at >= ? \
           AND record_type IN ('consumption', 'production', 'own')",
    )
    .bind(hot_since)
    .fetch_all(&mut **tx)
    .await?;
    // 厂商事实可能整体缺位(无物理模型/快照为空)⇒ 必须按可空解,否则 NULL 行
    // 会让整个重建作业解码失败。
    let vendors: Vec<String> = sqlx::query_scalar::<_, Option<String>>(
        "SELECT DISTINCT COALESCE(NULLIF(l.pm_name_snapshot, ''), pm.vendor_model_id) \
         FROM call_logs l LEFT JOIN physical_models pm ON pm.id = l.physical_model_id \
         WHERE l.status IS NOT NULL \
           AND l.created_at >= ? \
           AND l.record_type IN ('consumption', 'production', 'own')",
    )
    .bind(hot_since)
    .fetch_all(&mut **tx)
    .await?
    .into_iter()
    .flatten()
    .collect();
    sqlx::query(
        "CREATE TEMP TABLE IF NOT EXISTS dim_rebuild_map ( \
             dim TEXT NOT NULL, fact TEXT NOT NULL, key TEXT NOT NULL, \
             PRIMARY KEY (dim, fact)) WITHOUT ROWID",
    )
    .execute(&mut **tx)
    .await?;
    sqlx::query("DELETE FROM dim_rebuild_map")
        .execute(&mut **tx)
        .await?;
    let mut pairs: Vec<(&str, String, String)> = uas
        .into_iter()
        .filter(|f| !f.trim().is_empty())
        .map(|f| ("client", crate::client_registry::classify_historical(&f), f))
        .map(|(d, k, f)| (d, f, k))
        .collect();
    pairs.extend(vendors.into_iter().filter(|f| !f.is_empty()).map(|f| {
        let key = crate::vendor_registry::classify(&f).to_string();
        ("model_vendor", f, key)
    }));
    for chunk in pairs.chunks(200) {
        let mut qb = sqlx::QueryBuilder::<sqlx::Sqlite>::new(
            "INSERT OR REPLACE INTO dim_rebuild_map (dim, fact, key) ",
        );
        qb.push_values(chunk, |mut b, (dim, fact, key)| {
            b.push_bind(*dim).push_bind(fact).push_bind(key);
        });
        qb.build().execute(&mut **tx).await?;
    }
    // 三条维 = 三条 set-based 聚合(度量表达式与触发器/写入路径同式)。
    // UNPENTSEPTIUM_V1(T2):每次聚合跑两轨 —— 账务腿入原表(类型入键),
    // 调用事实行入调用度量轨(主键去 record_type,类型取 MAX 满足非聚合列)。
    for (dim, key_expr, join) in DIM_REBUILD_SHAPES {
        for (table, where_rt, group_by, rt_col, rt_expr) in [
            (
                "usage_rollup_dim_hourly",
                "l.record_type = 'production'",
                "2, 3, 4, 5",
                "record_type",
                "l.record_type",
            ),
            (
                "usage_call_rollup_dim_hourly",
                "l.record_type = 'consumption'",
                "2, 3, 5",
                "credential_ownership",
                "MAX(l.credential_ownership)",
            ),
        ] {
            let sql = format!(
                "INSERT INTO {table} (dim, dim_key, hour_ts, {rt_col}, status, \
                     calls, prompt_tokens, completion_tokens, total_tokens, cached_tokens, cost_micros, \
                     payable_micros, client_error_calls, protection_rejected_calls, \
                     billing_error_calls, latency_ms_total, upstream_bytes, downstream_bytes) \
                 SELECT '{dim}', {key_expr}, l.created_at / 3600 * 3600, {rt_expr}, l.status, \
                        COUNT(*), COALESCE(SUM(l.prompt_tokens),0), \
                        COALESCE(SUM(l.completion_tokens),0), COALESCE(SUM(l.total_tokens),0), \
                        COALESCE(SUM(l.cached_tokens),0), COALESCE(SUM(l.quote_micros),0), \
                        COALESCE(SUM(l.list_micros),0), \
                        COALESCE(SUM(CASE WHEN l.status = 0 AND (l.error_source IN ('client','offer','routing','driver') OR (l.error_source = 'upstream' AND l.http_status BETWEEN 400 AND 499 AND COALESCE(l.error_code,'') <> 'upstream_billing')) \
                                          THEN 1 ELSE 0 END),0), \
                        COALESCE(SUM(CASE WHEN l.status = 0 AND l.error_source = 'platform' \
                                           AND l.error_code IN ('rate_limit_exceeded', \
                                               'quota_exceeded', 'concurrency_limit_exceeded', \
                                               'provider_capacity_exhausted', \
                                               'provider_credential_cooling') \
                                          THEN 1 ELSE 0 END),0), \
                        COALESCE(SUM(CASE WHEN l.status = 0 AND l.error_code = 'upstream_billing' \
                                          THEN 1 ELSE 0 END),0), \
                        COALESCE(SUM(l.latency_ms),0), COALESCE(SUM(l.upstream_bytes),0), \
                        COALESCE(SUM(l.downstream_bytes),0) \
                 FROM call_logs l {join} \
                 WHERE l.status IS NOT NULL \
                   AND l.created_at >= ? \
                   AND {where_rt} \
                 GROUP BY {group_by}"
            );
            sqlx::query(&sql).bind(hot_since).execute(&mut **tx).await?;
        }
    }
    // 用户维表同源重建(仅 client / model_vendor 两维需要 per-user 行)。
    for (dim, key_expr, join) in DIM_USER_REBUILD_SHAPES {
        for (table, where_rt, group_by, rt_col, rt_expr) in [
            (
                "usage_rollup_dim_user_hourly",
                "l.record_type = 'production'",
                "2, 3, 4, 5",
                "record_type",
                "l.record_type",
            ),
            (
                "usage_call_rollup_dim_user_hourly",
                "l.record_type = 'consumption'",
                "2, 3, 4",
                "credential_ownership",
                "MAX(l.credential_ownership)",
            ),
        ] {
            let sql = format!(
                "INSERT INTO {table} \
                     (dim, dim_key, user_id, hour_ts, {rt_col}, calls, total_tokens) \
                 SELECT '{dim}', {key_expr}, COALESCE(l.user_id, ''), \
                        l.created_at / 3600 * 3600, {rt_expr}, COUNT(*), \
                        COALESCE(SUM(l.total_tokens),0) \
                 FROM call_logs l {join} \
                 WHERE l.status IS NOT NULL \
                   AND l.created_at >= ? \
                   AND {where_rt} \
                   AND l.status = 1 \
                 GROUP BY {group_by}"
            );
            sqlx::query(&sql).bind(hot_since).execute(&mut **tx).await?;
        }
    }
    sqlx::query("DROP TABLE IF EXISTS dim_rebuild_map")
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// 用户维表的重建形态:(dim, 组键表达式, JOIN)。键归一复用小表的 TEMP 映射。
const DIM_USER_REBUILD_SHAPES: [(&str, &str, &str); 2] = [
    (
        "client",
        "COALESCE(cm.key, 'other')",
        "LEFT JOIN dim_rebuild_map cm ON cm.dim = 'client' \
         AND cm.fact = COALESCE(l.user_agent, '')",
    ),
    (
        "model_vendor",
        "COALESCE(cm.key, 'other')",
        "LEFT JOIN physical_models pm ON pm.id = l.physical_model_id \
         LEFT JOIN dim_rebuild_map cm ON cm.dim = 'model_vendor' \
         AND cm.fact = COALESCE(NULLIF(l.pm_name_snapshot, ''), pm.vendor_model_id)",
    ),
];

/// 三张识别维的重建形态:(dim, 组键表达式, 额外 JOIN)。
/// `model_vendor` 必须带 physical_models 联接才能取到 `vendor_model_id` 事实。
const DIM_REBUILD_SHAPES: [(&str, &str, &str); 3] = [
    (
        "client",
        "COALESCE(cm.key, 'other')",
        "LEFT JOIN dim_rebuild_map cm ON cm.dim = 'client' \
         AND cm.fact = COALESCE(l.user_agent, '')",
    ),
    (
        "model_vendor",
        "COALESCE(cm.key, 'other')",
        "LEFT JOIN physical_models pm ON pm.id = l.physical_model_id \
         LEFT JOIN dim_rebuild_map cm ON cm.dim = 'model_vendor' \
         AND cm.fact = COALESCE(NULLIF(l.pm_name_snapshot, ''), pm.vendor_model_id)",
    ),
    (
        "error_source",
        "CASE WHEN l.status = 1 THEN '' ELSE COALESCE(l.error_source, 'unattributed') END",
        "",
    ),
];

/// COLD_ARCHIVE_V1:热窗口水位(重建/巡检夹具的最小表形)。
#[cfg(test)]
pub(crate) const ARCHIVE_STATE_DDL: &str = "CREATE TABLE archive_state ( \
                table_name TEXT PRIMARY KEY, watermark_id INTEGER NOT NULL DEFAULT 0, \
                watermark_created_at INTEGER NOT NULL DEFAULT 0, \
                archived_rows INTEGER NOT NULL DEFAULT 0, \
                updated_at INTEGER NOT NULL)";

/// 测试夹具的 rollup 表形与触发器(**与 030 + 046 同构**):`call_logs` 与
/// `usage_spec` 两处夹具共用这一份 ⇒ 度量列增删只改这里,夹具不可能各自漂移
/// (046 落地时旧形态正是「两处手抄、逐处漏列」)。
#[cfg(test)]
pub(crate) const ROLLUP_TABLE_DDL: &str = "CREATE TABLE usage_rollup_hourly ( \
                hour_ts INTEGER NOT NULL, user_id TEXT NOT NULL DEFAULT '', \
                api_key_id INTEGER NOT NULL DEFAULT 0, virtual_model_id INTEGER NOT NULL DEFAULT 0, \
                channel_id INTEGER NOT NULL DEFAULT 0, physical_model_id INTEGER NOT NULL DEFAULT 0, \
                credential_id INTEGER NOT NULL DEFAULT 0, status INTEGER NOT NULL, \
                record_type TEXT NOT NULL DEFAULT 'consumption', \
                calls INTEGER NOT NULL DEFAULT 0, prompt_tokens INTEGER NOT NULL DEFAULT 0, \
                completion_tokens INTEGER NOT NULL DEFAULT 0, total_tokens INTEGER NOT NULL DEFAULT 0, \
                cached_tokens INTEGER NOT NULL DEFAULT 0, cost_micros INTEGER NOT NULL DEFAULT 0, \
                payable_micros INTEGER NOT NULL DEFAULT 0, \
                client_error_calls INTEGER NOT NULL DEFAULT 0, \
                protection_rejected_calls INTEGER NOT NULL DEFAULT 0, \
                billing_error_calls INTEGER NOT NULL DEFAULT 0, \
                latency_ms_total INTEGER NOT NULL DEFAULT 0, \
                upstream_bytes INTEGER NOT NULL DEFAULT 0, \
                downstream_bytes INTEGER NOT NULL DEFAULT 0, \
                PRIMARY KEY (hour_ts, user_id, api_key_id, virtual_model_id, channel_id, \
                             physical_model_id, credential_id, status, record_type)) WITHOUT ROWID";

/// 识别维预聚合表形(WO-153 令①;与基线 `usage_rollup_dim_hourly` 同构)。
#[cfg(test)]
pub(crate) const ROLLUP_DIM_TABLE_DDL: &str = "CREATE TABLE usage_rollup_dim_hourly ( \
                dim TEXT NOT NULL, dim_key TEXT NOT NULL, hour_ts INTEGER NOT NULL, \
                record_type TEXT NOT NULL DEFAULT 'consumption', status INTEGER NOT NULL, \
                calls INTEGER NOT NULL DEFAULT 0, prompt_tokens INTEGER NOT NULL DEFAULT 0, \
                completion_tokens INTEGER NOT NULL DEFAULT 0, total_tokens INTEGER NOT NULL DEFAULT 0, \
                cached_tokens INTEGER NOT NULL DEFAULT 0, cost_micros INTEGER NOT NULL DEFAULT 0, \
                payable_micros INTEGER NOT NULL DEFAULT 0, \
                client_error_calls INTEGER NOT NULL DEFAULT 0, \
                protection_rejected_calls INTEGER NOT NULL DEFAULT 0, \
                billing_error_calls INTEGER NOT NULL DEFAULT 0, \
                latency_ms_total INTEGER NOT NULL DEFAULT 0, \
                upstream_bytes INTEGER NOT NULL DEFAULT 0, \
                downstream_bytes INTEGER NOT NULL DEFAULT 0, \
                PRIMARY KEY (dim, dim_key, record_type, hour_ts, status)) WITHOUT ROWID";

/// 识别维 × 用户预聚合表形(WO-153 令①;与基线 `usage_rollup_dim_user_hourly` 同构)。
#[cfg(test)]
pub(crate) const ROLLUP_DIM_USER_TABLE_DDL: &str = "CREATE TABLE usage_rollup_dim_user_hourly ( \
                dim TEXT NOT NULL, dim_key TEXT NOT NULL, user_id TEXT NOT NULL DEFAULT '', \
                hour_ts INTEGER NOT NULL, record_type TEXT NOT NULL DEFAULT 'consumption', \
                calls INTEGER NOT NULL DEFAULT 0, total_tokens INTEGER NOT NULL DEFAULT 0, \
                PRIMARY KEY (dim, dim_key, user_id, record_type, hour_ts)) WITHOUT ROWID";

/// V5 恒等的 AFTER INSERT 触发器(判据与迁移 046 逐字同:失败 ∧ 主责域 = client)。
#[cfg(test)]
pub(crate) const ROLLUP_TRIGGER_DDL: &str = "CREATE TRIGGER trg_call_logs_rollup \
                AFTER INSERT ON call_logs \
                WHEN NEW.record_type = 'production' \
                     AND NEW.status IS NOT NULL BEGIN \
               INSERT INTO usage_rollup_hourly (hour_ts, user_id, api_key_id, virtual_model_id, \
                   channel_id, physical_model_id, credential_id, status, record_type, calls, \
                   prompt_tokens, \
                   completion_tokens, total_tokens, cached_tokens, cost_micros, payable_micros, \
                   client_error_calls, protection_rejected_calls, billing_error_calls, latency_ms_total, \
                   upstream_bytes, downstream_bytes) \
               VALUES (NEW.created_at / 3600 * 3600, COALESCE(NEW.user_id, ''), \
                   COALESCE(NEW.api_key_id, 0), COALESCE(NEW.virtual_model_id, 0), \
                   COALESCE(NEW.channel_id, 0), COALESCE(NEW.physical_model_id, 0), \
                   COALESCE(NEW.credential_id, 0), NEW.status, NEW.record_type, 1, \
                   NEW.prompt_tokens, NEW.completion_tokens, NEW.total_tokens, \
                   NEW.cached_tokens, NEW.quote_micros, COALESCE(NEW.list_micros, 0), \
                   CASE WHEN NEW.status = 0 AND (NEW.error_source IN ('client','offer','routing','driver') OR (NEW.error_source = 'upstream' AND NEW.http_status BETWEEN 400 AND 499 AND COALESCE(NEW.error_code,'') <> 'upstream_billing')) THEN 1 ELSE 0 END, \
                   CASE WHEN NEW.status = 0 AND NEW.error_source = 'platform' \
                             AND NEW.error_code IN ('rate_limit_exceeded', \
                                                    'quota_exceeded', \
                                                    'concurrency_limit_exceeded', \
                                                    'provider_capacity_exhausted', \
                                                    'provider_credential_cooling') \
                        THEN 1 ELSE 0 END, \
                   CASE WHEN NEW.status = 0 AND NEW.error_code = 'upstream_billing' \
                        THEN 1 ELSE 0 END, COALESCE(NEW.latency_ms, 0), \
                   NEW.upstream_bytes, NEW.downstream_bytes) \
               ON CONFLICT(hour_ts, user_id, api_key_id, virtual_model_id, channel_id, \
                   physical_model_id, credential_id, status, record_type) DO UPDATE SET \
                   calls = usage_rollup_hourly.calls + 1, \
                   prompt_tokens = usage_rollup_hourly.prompt_tokens + excluded.prompt_tokens, \
                   completion_tokens = usage_rollup_hourly.completion_tokens + excluded.completion_tokens, \
                   total_tokens = usage_rollup_hourly.total_tokens + excluded.total_tokens, \
                   cached_tokens = usage_rollup_hourly.cached_tokens + excluded.cached_tokens, \
                   cost_micros = usage_rollup_hourly.cost_micros + excluded.cost_micros, \
                   payable_micros = usage_rollup_hourly.payable_micros + excluded.payable_micros, \
                   client_error_calls = usage_rollup_hourly.client_error_calls \
                       + excluded.client_error_calls, \
                   protection_rejected_calls = usage_rollup_hourly.protection_rejected_calls \
                       + excluded.protection_rejected_calls, \
                   billing_error_calls = usage_rollup_hourly.billing_error_calls \
                       + excluded.billing_error_calls, \
                   latency_ms_total = usage_rollup_hourly.latency_ms_total \
                       + excluded.latency_ms_total, \
                   upstream_bytes = usage_rollup_hourly.upstream_bytes + excluded.upstream_bytes, \
                   downstream_bytes = usage_rollup_hourly.downstream_bytes \
                       + excluded.downstream_bytes; \
             END";

/// UNPENTSEPTIUM_V1(T2)夹具:调用度量轨三表(与基线同名同形,主键去 record_type)。
#[cfg(test)]
pub(crate) const CALL_ROLLUP_TABLE_DDL: &str = "CREATE TABLE usage_call_rollup_hourly ( \
                hour_ts INTEGER NOT NULL, user_id TEXT NOT NULL DEFAULT '', \
                api_key_id INTEGER NOT NULL DEFAULT 0, virtual_model_id INTEGER NOT NULL DEFAULT 0, \
                channel_id INTEGER NOT NULL DEFAULT 0, physical_model_id INTEGER NOT NULL DEFAULT 0, \
                credential_id INTEGER NOT NULL DEFAULT 0, status INTEGER NOT NULL, \
                credential_ownership TEXT NOT NULL DEFAULT 'other', \
                calls INTEGER NOT NULL DEFAULT 0, prompt_tokens INTEGER NOT NULL DEFAULT 0, \
                completion_tokens INTEGER NOT NULL DEFAULT 0, total_tokens INTEGER NOT NULL DEFAULT 0, \
                cached_tokens INTEGER NOT NULL DEFAULT 0, cost_micros INTEGER NOT NULL DEFAULT 0, \
                payable_micros INTEGER NOT NULL DEFAULT 0, \
                client_error_calls INTEGER NOT NULL DEFAULT 0, \
                protection_rejected_calls INTEGER NOT NULL DEFAULT 0, \
                billing_error_calls INTEGER NOT NULL DEFAULT 0, \
                latency_ms_total INTEGER NOT NULL DEFAULT 0, \
                upstream_bytes INTEGER NOT NULL DEFAULT 0, \
                downstream_bytes INTEGER NOT NULL DEFAULT 0, \
                PRIMARY KEY (hour_ts, user_id, api_key_id, virtual_model_id, channel_id, \
                             physical_model_id, credential_id, status)) WITHOUT ROWID; \
            CREATE TABLE usage_call_rollup_dim_hourly ( \
                dim TEXT NOT NULL, dim_key TEXT NOT NULL, hour_ts INTEGER NOT NULL, \
                credential_ownership TEXT NOT NULL DEFAULT 'other', status INTEGER NOT NULL, \
                calls INTEGER NOT NULL DEFAULT 0, prompt_tokens INTEGER NOT NULL DEFAULT 0, \
                completion_tokens INTEGER NOT NULL DEFAULT 0, total_tokens INTEGER NOT NULL DEFAULT 0, \
                cached_tokens INTEGER NOT NULL DEFAULT 0, cost_micros INTEGER NOT NULL DEFAULT 0, \
                payable_micros INTEGER NOT NULL DEFAULT 0, \
                client_error_calls INTEGER NOT NULL DEFAULT 0, \
                protection_rejected_calls INTEGER NOT NULL DEFAULT 0, \
                billing_error_calls INTEGER NOT NULL DEFAULT 0, \
                latency_ms_total INTEGER NOT NULL DEFAULT 0, \
                upstream_bytes INTEGER NOT NULL DEFAULT 0, \
                downstream_bytes INTEGER NOT NULL DEFAULT 0, \
                PRIMARY KEY (dim, dim_key, hour_ts, status)) WITHOUT ROWID; \
            CREATE TABLE usage_call_rollup_dim_user_hourly ( \
                dim TEXT NOT NULL, dim_key TEXT NOT NULL, user_id TEXT NOT NULL DEFAULT '', \
                hour_ts INTEGER NOT NULL, credential_ownership TEXT NOT NULL DEFAULT 'other', \
                calls INTEGER NOT NULL DEFAULT 0, total_tokens INTEGER NOT NULL DEFAULT 0, \
                PRIMARY KEY (dim, dim_key, user_id, hour_ts)) WITHOUT ROWID";

/// UNPENTSEPTIUM_V1(T2)夹具:调用事实行触发器(主键无 record_type)。
#[cfg(test)]
pub(crate) const CALL_ROLLUP_TRIGGER_DDL: &str = "CREATE TRIGGER trg_call_logs_call_rollup \
                AFTER INSERT ON call_logs \
                WHEN NEW.record_type = 'consumption' \
                     AND NEW.status IS NOT NULL BEGIN \
               INSERT INTO usage_call_rollup_hourly (hour_ts, user_id, api_key_id, virtual_model_id, \
                   channel_id, physical_model_id, credential_id, status, credential_ownership, calls, \
                   prompt_tokens, completion_tokens, total_tokens, cached_tokens, cost_micros, \
                   payable_micros, client_error_calls, protection_rejected_calls, \
                   billing_error_calls, latency_ms_total, upstream_bytes, downstream_bytes) \
               VALUES (NEW.created_at / 3600 * 3600, COALESCE(NEW.user_id, ''), \
                   COALESCE(NEW.api_key_id, 0), COALESCE(NEW.virtual_model_id, 0), \
                   COALESCE(NEW.channel_id, 0), COALESCE(NEW.physical_model_id, 0), \
                   COALESCE(NEW.credential_id, 0), NEW.status, NEW.credential_ownership, 1, \
                   NEW.prompt_tokens, NEW.completion_tokens, NEW.total_tokens, \
                   NEW.cached_tokens, NEW.quote_micros, COALESCE(NEW.list_micros, 0), \
                   CASE WHEN NEW.status = 0 AND (NEW.error_source IN ('client','offer','routing','driver') OR (NEW.error_source = 'upstream' AND NEW.http_status BETWEEN 400 AND 499 AND COALESCE(NEW.error_code,'') <> 'upstream_billing')) THEN 1 ELSE 0 END, \
                   CASE WHEN NEW.status = 0 AND NEW.error_source = 'platform' \
                             AND NEW.error_code IN ('rate_limit_exceeded', \
                                                    'quota_exceeded', \
                                                    'concurrency_limit_exceeded', \
                                                    'provider_capacity_exhausted', \
                                                    'provider_credential_cooling') \
                        THEN 1 ELSE 0 END, \
                   CASE WHEN NEW.status = 0 AND NEW.error_code = 'upstream_billing' \
                        THEN 1 ELSE 0 END, COALESCE(NEW.latency_ms, 0), \
                   NEW.upstream_bytes, NEW.downstream_bytes) \
               ON CONFLICT(hour_ts, user_id, api_key_id, virtual_model_id, channel_id, \
                   physical_model_id, credential_id, status) DO UPDATE SET \
                   credential_ownership = excluded.credential_ownership, \
                   calls = usage_call_rollup_hourly.calls + 1, \
                   prompt_tokens = usage_call_rollup_hourly.prompt_tokens + excluded.prompt_tokens, \
                   completion_tokens = usage_call_rollup_hourly.completion_tokens \
                       + excluded.completion_tokens, \
                   total_tokens = usage_call_rollup_hourly.total_tokens + excluded.total_tokens, \
                   cached_tokens = usage_call_rollup_hourly.cached_tokens + excluded.cached_tokens, \
                   cost_micros = usage_call_rollup_hourly.cost_micros + excluded.cost_micros, \
                   payable_micros = usage_call_rollup_hourly.payable_micros + excluded.payable_micros, \
                   client_error_calls = usage_call_rollup_hourly.client_error_calls \
                       + excluded.client_error_calls, \
                   protection_rejected_calls = usage_call_rollup_hourly.protection_rejected_calls \
                       + excluded.protection_rejected_calls, \
                   billing_error_calls = usage_call_rollup_hourly.billing_error_calls \
                       + excluded.billing_error_calls, \
                   latency_ms_total = usage_call_rollup_hourly.latency_ms_total \
                       + excluded.latency_ms_total, \
                   upstream_bytes = usage_call_rollup_hourly.upstream_bytes + excluded.upstream_bytes, \
                   downstream_bytes = usage_call_rollup_hourly.downstream_bytes \
                       + excluded.downstream_bytes; \
             END";

/// CADMIUM_V1 R4:五枚失败观测列的 DDL 片段(**生产与测试夹具的唯一声明位**)。
///
/// 三处测试夹具各自手抄 `call_logs` 表形,045 落地时两处漏列 ⇒ 插入报
/// 「no column named error_code」(实跑照出)。片段单源 ⇒ 再加观测列时夹具
/// 不可能再漂移。
#[cfg(test)]
pub(crate) const FAILURE_OBSERVATION_DDL: &str = "error_code TEXT, error_source TEXT, \
     upstream_status INTEGER, http_status INTEGER, user_agent TEXT, upstream_request_id TEXT";

/// WO-149 T4(业主令③):流量三列的 DDL 片段(与 FAILURE_OBSERVATION_DDL 同理,
/// 测试夹具单源防漏列)。
#[cfg(test)]
pub(crate) const TRAFFIC_BYTES_DDL: &str = "upstream_bytes INTEGER NOT NULL DEFAULT 0, \
     downstream_bytes INTEGER NOT NULL DEFAULT 0";

/// SELENIUM_V1 D5(054):请求三伴随列的 DDL 片段(与 FAILURE_OBSERVATION_DDL 同理
/// —— 测试夹具手抄 call_logs 表形,片段单源防漏列)。
#[cfg(test)]
pub(crate) const REQUEST_FACTS_DDL: &str =
    "request_path TEXT, stream INTEGER, reasoning_effort TEXT";

/// FLEROVIUM_V1 D1(145):定价三列 + 记录类型列的 DDL 片段(与 MODEL_VENDOR_DDL
/// 同理 —— 测试夹具手抄 call_logs 表形,片段单源防漏列)。
#[cfg(test)]
pub(crate) const PAYABLE_DDL: &str = "list_micros INTEGER DEFAULT 0, \
     multiplier_ppm INTEGER NOT NULL DEFAULT 1000000, \
     quote_micros INTEGER NOT NULL DEFAULT 0, \
     record_type TEXT NOT NULL DEFAULT 'consumption'";

/// 15D D02(074):计价模式列的 DDL 片段(与 PAYABLE_DDL 同理
/// —— 测试夹具手抄 call_logs 表形,片段单源防漏列)。
#[cfg(test)]
pub(crate) const BILLING_MODE_DDL: &str = "billing_mode TEXT NOT NULL DEFAULT 'per_token'";

/// GALLIUM_V1 D9(048):估算诚实位列的 DDL 片段(与 FAILURE_OBSERVATION_DDL 同理
/// —— 测试夹具手抄 call_logs 表形,片段单源防漏列)。
#[cfg(test)]
pub(crate) const ESTIMATION_DDL: &str = "usage_estimated INTEGER NOT NULL DEFAULT 0";

/// HYDRARGYUM_V1 D7b(085):上游错误原文列(与 FAILURE_OBSERVATION_DDL 同理
/// —— 测试夹具手抄 call_logs 表形,片段单源防漏列)。
#[cfg(test)]
pub(crate) const UPSTREAM_DETAIL_DDL: &str = "upstream_detail TEXT";

/// PLATINUM_V2 D6:四桶 + 费率快照 + 转换诊断(与迁移 094 同构)。
#[cfg(test)]
pub(crate) const RATE_SNAPSHOT_DDL: &str = "cache_write_tokens INTEGER NOT NULL DEFAULT 0, \
     cache_write_1h_tokens INTEGER NOT NULL DEFAULT 0, reasoning_tokens INTEGER NOT NULL DEFAULT 0, \
     rate_input_micros INTEGER, rate_output_micros INTEGER, rate_cache_read_micros INTEGER, \
     rate_cache_write_micros INTEGER, conversion_json TEXT";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::attribution::{AttributionExistence, AttributionMask};

    /// 测试桩:探活恒空(FK 拒收路径在这些用例不可达;详情见 attribution.rs)。
    fn noop_existence() -> std::sync::Arc<dyn AttributionExistence> {
        std::sync::Arc::new(NoopAttribution)
    }

    struct NoopAttribution;
    #[async_trait::async_trait]
    impl AttributionExistence for NoopAttribution {
        async fn dangling(
            &self,
            _tx: &mut sqlx::SqliteConnection,
            _log: &CallLog,
        ) -> Result<AttributionMask, sqlx::Error> {
            Ok(AttributionMask::default())
        }
    }

    /// FK 竞态用例的真实探活桩:对测试自建的六张归因表逐列 EXISTS
    /// (与组合根适配器同构;BOHRIUM D9 步骤③端口化后此路径经端口注入)。
    struct TestTableExistence;
    #[async_trait::async_trait]
    impl AttributionExistence for TestTableExistence {
        async fn dangling(
            &self,
            tx: &mut sqlx::SqliteConnection,
            log: &CallLog,
        ) -> Result<AttributionMask, sqlx::Error> {
            let row: (i64, i64, i64, i64, i64, i64) = sqlx::query_as(
                "SELECT EXISTS(SELECT 1 FROM users WHERE id = ?1), \
                        EXISTS(SELECT 1 FROM api_keys WHERE id = ?2), \
                        EXISTS(SELECT 1 FROM virtual_models WHERE id = ?3), \
                        EXISTS(SELECT 1 FROM physical_models WHERE id = ?4), \
                        EXISTS(SELECT 1 FROM channels WHERE id = ?5), \
                        EXISTS(SELECT 1 FROM channel_credentials WHERE id = ?6)",
            )
            .bind(&log.user_id)
            .bind(log.api_key_id)
            .bind(log.virtual_model_id)
            .bind(log.physical_model_id)
            .bind(log.channel_id)
            .bind(log.credential_id)
            .fetch_one(&mut *tx)
            .await?;
            Ok(AttributionMask {
                user: row.0 == 0,
                api_key: row.1 == 0,
                virtual_model: row.2 == 0,
                physical_model: row.3 == 0,
                channel: row.4 == 0,
                credential: row.5 == 0,
            })
        }
    }

    fn table_existence() -> std::sync::Arc<dyn AttributionExistence> {
        std::sync::Arc::new(TestTableExistence)
    }

    /// 相对“现在”的时间基准(避免固定 epoch 与运行时刻脱离导致巡检窗口为空)
    /// 桶锚点确定性地落在**整点**:旧形态 `now - 3600` 让同小时的相邻两行(+0/+60)
    /// 有 60/3600 概率跨小时界 ⇒ V5 恒等用例每小时边界附近随机红(2026-09-29 03:59Z 实测)。
    fn ts_base() -> i64 {
        let now = TimeStamp::now().epoch();
        now - now.rem_euclid(3600)
    }

    fn sample(request_id: &str, ts_offset: i64, cost: i64) -> CallLog {
        CallLog {
            request_id: request_id.into(),
            record_type: RecordType::Consumption,
            credential_ownership: CredentialOwnership::Other,
            attempt_no: Some(0),
            settlement_ref: None,
            started_at_source: "captured".into(),
            user_id: "u1".into(),
            caller_user_id: Some("u1".into()),
            caller_api_key_id: Some(7),
            api_key_id: Some(7),
            virtual_model_id: Some(2),
            physical_model_id: Some(3),
            channel_id: Some(4),
            credential_id: Some(5),
            prompt_tokens: 100,
            completion_tokens: 50,
            total_tokens: 150,
            cached_tokens: 10,
            cache_write_tokens: 0,
            cache_write_1h_tokens: 0,
            reasoning_tokens: 0,
            list_micros: cost,
            multiplier_ppm: 1_000_000,
            quote_micros: cost,
            payer_kind: "user".into(),
            payee_kind: "platform".into(),
            settlement_status: "user_paid".into(),
            price_version_id: None,
            billing_mode: "per_token".into(),
            rate_input_micros: Some(0),
            rate_output_micros: Some(0),
            rate_cache_read_micros: Some(0),
            rate_cache_write_micros: Some(0),
            conversion_json: None,
            latency_ms: Some(120),
            ttft_ms: None,
            duration_ms: Some(130),
            usage_estimated: 0,
            status: Outcome::SUCCESS,
            error_message: None,
            started_at: ts_base() + ts_offset,
            error_code: None,
            error_source: None,
            upstream_status: None,
            http_status: Some(200), // 测试样例默认成功行(BARIUM_V1 迁移 142 落定码语义)
            user_agent: String::new(),
            upstream_request_id: None,
            request_path: String::new(),
            stream: Some(0),
            reasoning_effort: None,
            client_ip: "10.0.0.1".into(),
            upstream_detail: None,
            upstream_bytes: 0,
            downstream_bytes: 0,
            created_at: TimeStamp(ts_base() + ts_offset),
        }
    }

    async fn pool() -> (sqlx::SqlitePool, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let p = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(
                sqlx::sqlite::SqliteConnectOptions::new()
                    .filename(dir.path().join("t.db"))
                    .create_if_missing(true)
                    .foreign_keys(false),
            )
            .await
            .unwrap();
        install_schema(&p).await;
        (p, dir)
    }

    /// 落账面最小 schema(call_logs + rollup 表/触发器;与 030 迁移同构)。
    async fn install_schema(p: &sqlx::SqlitePool) {
        // 五枚失败观测列走单源片段(与 030 + 045 同构)
        let call_logs_ddl = format!(
            "CREATE TABLE call_logs (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                request_id TEXT NOT NULL,
                user_id TEXT, api_key_id INTEGER, virtual_model_id INTEGER,
                physical_model_id INTEGER, channel_id INTEGER, credential_id INTEGER,
                -- WO-119 147:调用方(两行皆 = 发起人)与实体身份快照 + 受理锚点
                caller_user_id TEXT, caller_api_key_id INTEGER, credential_ownership TEXT NOT NULL DEFAULT 'other',
                vm_name_snapshot TEXT, pm_name_snapshot TEXT,
                channel_slug_snapshot TEXT, credential_label_snapshot TEXT,
                started_at INTEGER NOT NULL DEFAULT 0,
                attempt_no INTEGER NOT NULL DEFAULT 0, started_at_source TEXT NOT NULL DEFAULT 'unknown', finished_at INTEGER, phase TEXT, settlement_ref TEXT,
                prompt_tokens INTEGER NOT NULL DEFAULT 0, completion_tokens INTEGER NOT NULL DEFAULT 0,
                total_tokens INTEGER NOT NULL DEFAULT 0, cached_tokens INTEGER NOT NULL DEFAULT 0,
                latency_ms INTEGER,
                ttft_ms INTEGER CHECK (ttft_ms >= 0),
                duration_ms INTEGER CHECK (duration_ms >= 0),
                status INTEGER NOT NULL DEFAULT 1 CHECK (status IN (0,1)),
                error_message TEXT, {}, {}, {}, {}, {}, {}, {}, {},
                created_at INTEGER NOT NULL, client_ip TEXT NOT NULL DEFAULT '',
                payer_kind TEXT NOT NULL DEFAULT 'user',
                payee_kind TEXT NOT NULL DEFAULT 'platform',
                settlement_status TEXT NOT NULL DEFAULT 'unsettled',
                price_version_id INTEGER,
                UNIQUE (request_id, record_type, attempt_no))",
            FAILURE_OBSERVATION_DDL,
            ESTIMATION_DDL,
            REQUEST_FACTS_DDL,
            PAYABLE_DDL,
            BILLING_MODE_DDL,
            UPSTREAM_DETAIL_DDL,
            RATE_SNAPSHOT_DDL,
            TRAFFIC_BYTES_DDL
        );
        for ddl in [
            &call_logs_ddl,
            // WO-153 令①:识别维维护要读物理模型的厂商事实(最小形)。
            "CREATE TABLE physical_models (id INTEGER PRIMARY KEY, vendor_model_id TEXT NOT NULL)",
            ROLLUP_TABLE_DDL,
            ROLLUP_DIM_TABLE_DDL,
            ROLLUP_DIM_USER_TABLE_DDL,
            CALL_ROLLUP_TABLE_DDL,
            ROLLUP_TRIGGER_DDL,
            CALL_ROLLUP_TRIGGER_DDL,
            ARCHIVE_STATE_DDL,
        ] {
            sqlx::query(ddl).execute(p).await.unwrap();
        }
    }

    /// **NEPTUNIUM_V1 D10b(AC-20,结果级)**:退避期间**连接必须可用**。
    ///
    /// 造法:另开一条连接持写锁(`BEGIN IMMEDIATE`)⇒ [`insert_once`] 必得
    /// `SQLITE_BUSY`(忙等 0 ⇒ 即时返回,不掩盖)并进入 100ms 退避;在该窗口内
    /// 从请求面连接池(生产档 `db_max_connections` 缺省 8,UNQUADTRIHEXIUM
    /// 事故批前为 1)取连接 ——
    /// 取到即证明事务已析构。旧形(tx 在 loop body 内、失败分支不消费)此处
    /// 必然超时:连接要到睡眠结束、作用域末才归还。
    ///
    /// 尾部再断言「阻塞解除后同一行落库恰一次」= 退避重试语义零回退。
    #[tokio::test]
    async fn backoff_does_not_hold_pool_connection() {
        use sqlx::Connection;

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        let opts = || {
            sqlx::sqlite::SqliteConnectOptions::new()
                .filename(&path)
                .create_if_missing(true)
                .foreign_keys(false)
                .journal_mode(sqlx::sqlite::SqliteJournalMode::Wal)
                // 忙等 0:锁竞争立即暴露成 SQLITE_BUSY(退避路径的触发器;
                // 忙等 >0 会把判据变成「等一会儿就好了」)
                .busy_timeout(std::time::Duration::from_millis(0))
        };
        let p = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(opts())
            .await
            .unwrap();
        install_schema(&p).await;

        // 第二连接 = 持写锁的「另一进程/另一写者」替身
        let mut blocker = sqlx::SqliteConnection::connect_with(&opts()).await.unwrap();
        sqlx::query("BEGIN IMMEDIATE")
            .execute(&mut blocker)
            .await
            .unwrap();
        // 负控:写锁确实生效(否则下面的「退避期可取连接」是空判据)
        let probe = try_insert_once(&p, &*noop_existence(), &sample("r-probe", 0, 1))
            .await
            .expect_err("写锁被持 ⇒ 一次尝试必须失败");
        assert!(
            is_transient_lock(&probe),
            "须是 SQLITE_BUSY/LOCKED(退避路径的触发器):{probe:?}"
        );

        let pool = p.clone();
        let ex = noop_existence();
        let task =
            tokio::spawn(
                async move { insert_once(&pool, &*ex, &sample("r-backoff", 0, 100)).await },
            );
        // 第一次尝试已失败并进入退避(100ms 窗)
        tokio::time::sleep(std::time::Duration::from_millis(30)).await;
        assert!(
            !task.is_finished(),
            "用例前提:插入必须在退避中(写锁仍被 blocker 持有)"
        );
        // 退避窗内取连接 + 读库:事务若未析构,此处必然超时
        let mut conn = tokio::time::timeout(std::time::Duration::from_millis(60), p.acquire())
            .await
            .expect("退避 sleep 期间池连接被未析构事务占住(旧形 S-02)")
            .unwrap();
        let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM call_logs")
            .fetch_one(&mut *conn)
            .await
            .unwrap();
        assert_eq!(rows, 0, "退避期间不得有半截事务落行");
        drop(conn);

        // 解除阻塞 ⇒ 后续尝试成功;恰好一行
        sqlx::query("ROLLBACK").execute(&mut blocker).await.unwrap();
        drop(blocker);
        task.await.unwrap().expect("阻塞解除后落账必须成功");
        let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM call_logs")
            .fetch_one(&p)
            .await
            .unwrap();
        assert_eq!(rows, 1);
        // 幂等:同 request_id 再落一次 = 仍一行(INSERT OR IGNORE)
        insert_once(&p, &*noop_existence(), &sample("r-backoff", 0, 100))
            .await
            .unwrap();
        let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM call_logs")
            .fetch_one(&p)
            .await
            .unwrap();
        assert_eq!(rows, 1);
    }

    /// WO-153 令①:识别维预聚合在**写入路径**落三行(客户端/厂商/错误来源),
    /// 键 = 归一后条目键(未命中统一 `other` ⇒ 基数有界)。
    ///
    /// 本用例同时是「维度维护失败被吞掉」这条防御设计的守门人:维护 SQL 一旦写坏,
    /// 事实行照旧落库(零丢失)但这里必红 —— 静默失败不得伪装成绿。
    #[tokio::test]
    async fn dim_rollup_written_for_client_vendor_and_error_source() {
        let (p, _d) = pool().await;
        // 厂商事实(physical_models.vendor_model_id)→ 厂商规则表命中 `claude`
        sqlx::query(
            "INSERT INTO physical_models (id, vendor_model_id) VALUES (3, 'claude-3-5-sonnet')",
        )
        .execute(&p)
        .await
        .unwrap();
        let mut ok = sample("dim-ok", 0, 1000);
        ok.user_agent = "totally-unknown-agent/1.0".into(); // 未命中 = other(有界哨兵)
        insert_once(&p, &*noop_existence(), &ok).await.unwrap();

        let mut bad = sample("dim-bad", 0, 0);
        bad.status = Outcome::ERROR;
        bad.error_source = Some("upstream");
        bad.error_code = Some("upstream_billing".to_string());
        insert_once(&p, &*noop_existence(), &bad).await.unwrap();

        let rows: Vec<(String, String, i64)> = sqlx::query_as(
            "SELECT dim, dim_key, SUM(calls) FROM usage_call_rollup_dim_hourly \
             GROUP BY dim, dim_key ORDER BY dim, dim_key",
        )
        .fetch_all(&p)
        .await
        .unwrap();
        let dims: std::collections::HashSet<&str> =
            rows.iter().map(|(d, _, _)| d.as_str()).collect();
        assert_eq!(
            dims,
            ["client", "error_source", "model_vendor"]
                .into_iter()
                .collect(),
            "三张识别维必须落齐:{rows:?}"
        );
        // 错误来源:成功行落空串(不参与失败分诊),失败行落主责域。
        let mut err: Vec<(String, i64)> = rows
            .iter()
            .filter(|(d, _, _)| d == "error_source")
            .map(|(_, k, c)| (k.clone(), *c))
            .collect();
        err.sort();
        assert_eq!(
            err,
            vec![(String::new(), 1), ("upstream".into(), 1)],
            "错误来源维必须成败分列:{rows:?}"
        );
        // 客户端/厂商维的键 = **归一后条目键**(禁原串):两行各归一键,且都不等于
        // 原串(未命中 SSD 哨兵 `other`/`unknown`),证明分类器真的在写入期跑过。
        for dim in ["client", "model_vendor"] {
            let keys: Vec<&str> = rows
                .iter()
                .filter(|(d, _, _)| d == dim)
                .map(|(_, k, _)| k.as_str())
                .collect();
            assert!(
                !keys.is_empty()
                    && keys
                        .iter()
                        .all(|k| *k != "totally-unknown-agent/1.0" && *k != "claude-3-5-sonnet"),
                "{dim} 维必须存条目键而非事实原串:{rows:?}"
            );
        }
        let model_vendor_calls: i64 = rows
            .iter()
            .filter(|(d, _, _)| d == "model_vendor")
            .map(|(_, _, c)| *c)
            .sum();
        assert_eq!(model_vendor_calls, 2, "两行同一厂商事实必归同一键:{rows:?}");
        // 重建同源:重建后与写入路径逐行一致(禁两套口径)。
        rebuild_rollup(&p).await.unwrap();
        let after: Vec<(String, String, i64)> = sqlx::query_as(
            "SELECT dim, dim_key, SUM(calls) FROM usage_call_rollup_dim_hourly \
             GROUP BY dim, dim_key ORDER BY dim, dim_key",
        )
        .fetch_all(&p)
        .await
        .unwrap();
        assert_eq!(after, rows, "rebuild_rollup 的识别维必须与写入路径同源");
    }

    #[tokio::test]
    async fn insert_same_transaction_upserts_rollup() {
        let (p, _d) = pool().await;
        insert_once(&p, &*noop_existence(), &sample("r1", 0, 1000))
            .await
            .unwrap();
        insert_batch(
            &p,
            &*noop_existence(),
            &[sample("r2", 60, 2000), sample("r3", 7200, 500)],
            &[],
        )
        .await
        .unwrap();
        // r2 与 r1 同小时 → rollup 该元组合并行 calls=2;r3 独立小时
        let (rows, calls, cost): (i64, i64, i64) = sqlx::query_as(
            "SELECT COUNT(*), COALESCE(SUM(calls),0), COALESCE(SUM(cost_micros),0) FROM usage_call_rollup_hourly",
        )
        .fetch_one(&p)
        .await
        .unwrap();
        assert_eq!((rows, calls, cost), (2, 3, 3500));
    }

    /// UNPENTSEPTIUM_V1(T2)正控:调用事实行只入调用度量轨,production 只入账务轨。
    #[tokio::test]
    async fn t2_fact_rows_land_in_call_track_only() {
        let (p, _d) = pool().await;
        let mut prod = sample("p1", 0, 900);
        prod.record_type = RecordType::Production;
        let mut own = sample("o1", 60, 0);
        own.credential_ownership = CredentialOwnership::Own;
        insert_batch(
            &p,
            &*noop_existence(),
            &[sample("c1", 0, 1000), own, prod],
            &[],
        )
        .await
        .unwrap();

        // 调用轨:同桶事实合并为 1 行,calls=2;账务轨只有 production 1 行。
        let (ct, cc): (i64, i64) =
            sqlx::query_as("SELECT COUNT(*), COALESCE(SUM(calls),0) FROM usage_call_rollup_hourly")
                .fetch_one(&p)
                .await
                .unwrap();
        assert_eq!((ct, cc), (1, 2), "facts merge by bucket");
        let (lt, lc, rt): (i64, i64, String) = sqlx::query_as(
            "SELECT COUNT(*), COALESCE(SUM(calls),0), MAX(record_type) FROM usage_rollup_hourly",
        )
        .fetch_one(&p)
        .await
        .unwrap();
        assert_eq!((lt, lc, rt.as_str()), (1, 1, "production"));
    }

    /// UNPENTSEPTIUM_V1(T2):升级后一次性重建覆盖双轨。
    #[tokio::test]
    async fn t2_rebuild_covers_both_tracks() {
        let (p, _d) = pool().await;
        let mut prod = sample("p1", 0, 900);
        prod.record_type = RecordType::Production;
        insert_batch(
            &p,
            &*noop_existence(),
            &[sample("c1", 0, 1000), sample("c2", 3600, 2000), prod],
            &[],
        )
        .await
        .unwrap();
        let n = rebuild_rollup(&p).await.unwrap();
        assert_eq!(n, 3);
        let (call_rows, call_calls): (i64, i64) =
            sqlx::query_as("SELECT COUNT(*), COALESCE(SUM(calls),0) FROM usage_call_rollup_hourly")
                .fetch_one(&p)
                .await
                .unwrap();
        assert_eq!((call_rows, call_calls), (2, 2));
        let (prod_rows, prod_calls): (i64, i64) =
            sqlx::query_as("SELECT COUNT(*), COALESCE(SUM(calls),0) FROM usage_rollup_hourly")
                .fetch_one(&p)
                .await
                .unwrap();
        assert_eq!((prod_rows, prod_calls), (1, 1));
    }

    #[tokio::test]
    async fn idempotent_reinsert_does_not_double_rollup() {
        let (p, _d) = pool().await;
        let log = sample("dup", 0, 4242);
        insert_once(&p, &*noop_existence(), &log).await.unwrap();
        insert_once(&p, &*noop_existence(), &log).await.unwrap(); // INSERT OR IGNORE 命中
        let calls: i64 =
            sqlx::query_scalar("SELECT COALESCE(SUM(calls),0) FROM usage_call_rollup_hourly")
                .fetch_one(&p)
                .await
                .unwrap();
        assert_eq!(calls, 1, "same request_id must aggregate exactly once");
    }

    #[tokio::test]
    async fn user_unbind_merges_into_sentinel() {
        let (p, _d) = pool().await;
        insert_once(&p, &*noop_existence(), &sample("u-a", 0, 100))
            .await
            .unwrap();
        let mut other = sample("u-b", 3600, 200);
        other.user_id = "u2".into();
        insert_once(&p, &*noop_existence(), &other).await.unwrap();
        unbind_rollup_user(&p, "u1").await.unwrap();
        let remaining: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM usage_call_rollup_hourly WHERE user_id = 'u1'",
        )
        .fetch_one(&p)
        .await
        .unwrap();
        assert_eq!(remaining, 0);
        let sentinel_calls: i64 = sqlx::query_scalar(
            "SELECT COALESCE(SUM(calls),0) FROM usage_call_rollup_hourly WHERE user_id = ''",
        )
        .fetch_one(&p)
        .await
        .unwrap();
        assert_eq!(sentinel_calls, 1);
    }

    #[tokio::test]
    async fn dim_unbind_collapses_to_zero() {
        let (p, _d) = pool().await;
        insert_once(&p, &*noop_existence(), &sample("d1", 0, 10))
            .await
            .unwrap();
        unbind_rollup_dim(&p, UnbindDim::Credential, 5)
            .await
            .unwrap();
        let (n, calls): (i64, i64) = sqlx::query_as(
            "SELECT COUNT(*), COALESCE(SUM(calls),0) FROM usage_call_rollup_hourly WHERE credential_id = 0",
        )
        .fetch_one(&p)
        .await
        .unwrap();
        assert_eq!((n, calls), (1, 1));
    }

    async fn rollup_snapshot(pool: &sqlx::SqlitePool) -> Vec<String> {
        sqlx::query_scalar(
            "SELECT json_array(hour_ts, user_id, api_key_id, virtual_model_id, channel_id, \
             physical_model_id, credential_id, status, calls, prompt_tokens, completion_tokens, \
             total_tokens, cached_tokens, cost_micros, payable_micros, client_error_calls, \
             protection_rejected_calls, billing_error_calls, latency_ms_total) \
             FROM usage_call_rollup_hourly ORDER BY 1",
        )
        .fetch_all(pool)
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn unbind_preserves_billing_latency_and_all_other_measures() {
        use sqlx::Row;
        for dim in [
            None,
            Some(UnbindDim::ApiKey),
            Some(UnbindDim::VirtualModel),
            Some(UnbindDim::Channel),
            Some(UnbindDim::PhysicalModel),
            Some(UnbindDim::Credential),
        ] {
            let (p, _d) = pool().await;
            for index in 0..3 {
                let mut log = sample(&format!("merge-{index}"), 0, 10 + index);
                log.status = Outcome::ERROR;
                log.error_source = Some("upstream");
                log.error_code = Some("upstream_billing".into());
                log.latency_ms = Some(100 + index);
                if index == 0 {
                    match dim {
                        None => log.user_id.clear(),
                        Some(UnbindDim::ApiKey) => log.api_key_id = None,
                        Some(UnbindDim::VirtualModel) => log.virtual_model_id = None,
                        Some(UnbindDim::Channel) => log.channel_id = None,
                        Some(UnbindDim::PhysicalModel) => log.physical_model_id = None,
                        Some(UnbindDim::Credential) => log.credential_id = None,
                    }
                }
                insert_once(&p, &*noop_existence(), &log).await.unwrap();
            }
            let totals_sql = "SELECT SUM(calls), SUM(prompt_tokens), SUM(completion_tokens), \
                SUM(total_tokens), SUM(cached_tokens), SUM(cost_micros), SUM(payable_micros), \
                SUM(client_error_calls), SUM(protection_rejected_calls), SUM(billing_error_calls), \
                SUM(latency_ms_total) FROM usage_call_rollup_hourly";
            let before = sqlx::query(totals_sql).fetch_one(&p).await.unwrap();
            let before: Vec<i64> = (0..11).map(|i| before.get(i)).collect();
            assert_eq!(before, [3, 300, 150, 450, 30, 33, 33, 0, 0, 3, 303]);
            if let Some(dim) = dim {
                let id = match dim {
                    UnbindDim::ApiKey => 7,
                    UnbindDim::VirtualModel => 2,
                    UnbindDim::Channel => 4,
                    UnbindDim::PhysicalModel => 3,
                    UnbindDim::Credential => 5,
                };
                unbind_rollup_dim(&p, dim, id).await.unwrap();
            } else {
                unbind_rollup_user(&p, "u1").await.unwrap();
            }
            let after = sqlx::query(totals_sql).fetch_one(&p).await.unwrap();
            let after: Vec<i64> = (0..11).map(|i| after.get(i)).collect();
            assert_eq!(after, before, "lost a measure merging {dim:?}");
            let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM usage_call_rollup_hourly")
                .fetch_one(&p)
                .await
                .unwrap();
            assert_eq!(
                count, 1,
                "source must merge into the existing sentinel: {dim:?}"
            );
        }
    }

    #[tokio::test]
    async fn rebuild_preserves_all_measures_and_nullable_list_prices() {
        let (p, _d) = pool().await;
        for (index, (source, code)) in [
            ("client", "client_disconnected"),
            ("platform", "provider_capacity_exhausted"),
            ("platform", "provider_credential_cooling"),
            ("upstream", "upstream_billing"),
            ("platform", "internal_error"),
        ]
        .into_iter()
        .enumerate()
        {
            let mut log = sample(&format!("rebuild-{index}"), 0, 10 + index as i64);
            log.status = Outcome::ERROR;
            log.error_source = Some(source);
            log.error_code = Some(code.into());
            log.latency_ms = Some(100 + index as i64);
            insert_once(&p, &*noop_existence(), &log).await.unwrap();
        }
        // An entire historical bucket can have unknown list price and latency.
        sqlx::query(
            "INSERT INTO call_logs (request_id, list_micros, latency_ms, status, created_at) \
             VALUES ('unknown-price', NULL, NULL, 1, 1757100000)",
        )
        .execute(&p)
        .await
        .unwrap();
        let before = rollup_snapshot(&p).await;
        assert_eq!(before.len(), 2);
        let measures: (i64, i64, i64, i64, i64) = sqlx::query_as(
            "SELECT SUM(client_error_calls), SUM(protection_rejected_calls), \
             SUM(billing_error_calls), SUM(latency_ms_total), SUM(payable_micros) \
             FROM usage_call_rollup_hourly",
        )
        .fetch_one(&p)
        .await
        .unwrap();
        assert_eq!(measures, (1, 2, 1, 510, 60));
        assert_eq!(rebuild_rollup(&p).await.unwrap(), 2);
        assert_eq!(rollup_snapshot(&p).await, before);
    }

    #[tokio::test]
    async fn rebuild_full_backfill_equivalence() {
        let (p, _d) = pool().await;
        insert_once(&p, &*noop_existence(), &sample("b1", 0, 7))
            .await
            .unwrap();
        insert_batch(
            &p,
            &*noop_existence(),
            &[sample("b2", 0, 11), sample("b3", 86400, 13)],
            &[],
        )
        .await
        .unwrap();
        // CADMIUM_V1 R7:再插一条**客户端主责**的失败行(直插 SQL = 走触发器轨),
        // 重建后扣除量必须等值 ⇒ 「触发器增量式」与「回填全量式」两处判据不得漂移。
        sqlx::query(
            "INSERT INTO call_logs (request_id, user_id, prompt_tokens, completion_tokens, \
             total_tokens, cached_tokens, quote_micros, status, error_source, created_at) \
             VALUES ('b4', 'u1', 0, 0, 0, 0, 0, 0, 'client', 1757100000)",
        )
        .execute(&p)
        .await
        .unwrap();
        let before: i64 = sqlx::query_scalar(
            "SELECT COALESCE(SUM(client_error_calls),0) FROM usage_call_rollup_hourly",
        )
        .fetch_one(&p)
        .await
        .unwrap();
        assert_eq!(before, 1, "触发器须把客户端主责失败计进扣除量");

        let rows = rebuild_rollup(&p).await.unwrap();
        assert_eq!(rows, 3);
        let (calls, cost, client): (i64, i64, i64) = sqlx::query_as(
            "SELECT SUM(calls), SUM(cost_micros), SUM(client_error_calls) \
             FROM usage_call_rollup_hourly",
        )
        .fetch_one(&p)
        .await
        .unwrap();
        assert_eq!((calls, cost), (4, 31));
        assert_eq!(
            client, before,
            "重建轨必须与触发器轨同判据(V5 于新度量同样成立)"
        );
    }

    /// V1「用量零丢失」的关键路径:调用结束与落账之间,归因实体被删除
    /// (密钥硬删/平台模型删/渠道级联)。行**必须**落库,失效归因置空。
    ///
    /// 本测试自建 FK 启用库(默认 `pool()` 关闭 FK,无法覆盖此路径)。
    #[tokio::test]
    async fn dangling_attribution_row_is_preserved() {
        let dir = tempfile::tempdir().unwrap();
        let p = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(
                sqlx::sqlite::SqliteConnectOptions::new()
                    .filename(dir.path().join("fk.db"))
                    .create_if_missing(true)
                    .foreign_keys(true),
            )
            .await
            .unwrap();
        // 与 030 + 045 同构:归因全 ON DELETE SET NULL,五枚失败观测列走单源片段
        let call_logs_ddl = format!(
            "CREATE TABLE call_logs (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                request_id TEXT NOT NULL,
                user_id TEXT REFERENCES users(id) ON DELETE SET NULL,
                api_key_id INTEGER REFERENCES api_keys(id) ON DELETE SET NULL,
                virtual_model_id INTEGER REFERENCES virtual_models(id) ON DELETE SET NULL,
                physical_model_id INTEGER REFERENCES physical_models(id) ON DELETE SET NULL,
                channel_id INTEGER REFERENCES channels(id) ON DELETE SET NULL,
                credential_id INTEGER REFERENCES channel_credentials(id) ON DELETE SET NULL,
                -- WO-119 147:调用方/快照/受理锚点(与真实迁移同列集)
                caller_user_id TEXT, caller_api_key_id INTEGER, credential_ownership TEXT NOT NULL DEFAULT 'other',
                vm_name_snapshot TEXT, pm_name_snapshot TEXT,
                channel_slug_snapshot TEXT, credential_label_snapshot TEXT,
                started_at INTEGER NOT NULL DEFAULT 0,
                attempt_no INTEGER NOT NULL DEFAULT 0, started_at_source TEXT NOT NULL DEFAULT 'unknown', finished_at INTEGER, phase TEXT, settlement_ref TEXT,
                prompt_tokens INTEGER NOT NULL DEFAULT 0, completion_tokens INTEGER NOT NULL DEFAULT 0,
                total_tokens INTEGER NOT NULL DEFAULT 0, cached_tokens INTEGER NOT NULL DEFAULT 0,
                latency_ms INTEGER,
                ttft_ms INTEGER CHECK (ttft_ms >= 0),
                duration_ms INTEGER CHECK (duration_ms >= 0),
                status INTEGER NOT NULL DEFAULT 1, error_message TEXT,
                {}, {}, {}, {}, {}, {}, {}, {},
                client_ip TEXT NOT NULL DEFAULT '', created_at INTEGER NOT NULL,
                payer_kind TEXT NOT NULL DEFAULT 'user',
                payee_kind TEXT NOT NULL DEFAULT 'platform',
                settlement_status TEXT NOT NULL DEFAULT 'unsettled',
                price_version_id INTEGER,
                UNIQUE (request_id, record_type, attempt_no))",
            FAILURE_OBSERVATION_DDL,
            ESTIMATION_DDL,
            REQUEST_FACTS_DDL,
            PAYABLE_DDL,
            BILLING_MODE_DDL,
            UPSTREAM_DETAIL_DDL,
            RATE_SNAPSHOT_DDL,
            TRAFFIC_BYTES_DDL
        );
        for ddl in [
            "CREATE TABLE users (id TEXT PRIMARY KEY)",
            "CREATE TABLE api_keys (id INTEGER PRIMARY KEY)",
            "CREATE TABLE virtual_models (id INTEGER PRIMARY KEY)",
            "CREATE TABLE physical_models (id INTEGER PRIMARY KEY, vendor_model_id TEXT NOT NULL)",
            "CREATE TABLE channels (id INTEGER PRIMARY KEY)",
            "CREATE TABLE channel_credentials (id INTEGER PRIMARY KEY)",
            &call_logs_ddl,
            ROLLUP_TABLE_DDL,
            ROLLUP_DIM_TABLE_DDL,
            ROLLUP_DIM_USER_TABLE_DDL,
            CALL_ROLLUP_TABLE_DDL,
            ROLLUP_TRIGGER_DDL,
            CALL_ROLLUP_TRIGGER_DDL,
            ARCHIVE_STATE_DDL,
        ] {
            sqlx::query(ddl).execute(&p).await.unwrap();
        }
        // 归因实体:仅用户存活(其余已删 = 悬空)
        sqlx::query("INSERT INTO users (id) VALUES ('u1')")
            .execute(&p)
            .await
            .unwrap();

        // sample() 的归因 = user u1(存活)+ 五个已删 id
        let log = sample("dangling-1", 0, 42);
        insert_once(&p, &*table_existence(), &log).await.unwrap();

        let (user_id, api_key_id, vm_id, quote): (Option<String>, Option<i64>, Option<i64>, i64) =
            sqlx::query_as(
                "SELECT user_id, api_key_id, virtual_model_id, quote_micros \
                 FROM call_logs WHERE request_id = 'dangling-1'",
            )
            .fetch_one(&p)
            .await
            .unwrap();
        assert_eq!(user_id.as_deref(), Some("u1"), "存活归因须保留");
        assert_eq!(api_key_id, None, "悬空归因须置空");
        assert_eq!(vm_id, None, "悬空归因须置空");
        assert_eq!(quote, 42, "费用必须逐微保真(零丢失的核心)");
    }
    /// UNPENTENNIUM D6(令⑤,业主令⑤「设计上不漂移」):三方等值 fixture 门禁 ——
    /// 同批事实行在**三种 rollup 维护形态**下逐列相等(全 15 度量列含 bytes):
    /// ① 触发器(落账同事务)② rebuild(GROUP BY 回填)③ unbind(实体删除并入哨兵)。
    /// 列集漂移即红 —— 解绑漏 bytes 三列 = 实体硬删后流量静默清零(旧 12 列巡检
    /// 看不见的沉默失真,GP-16 族);本用例钉死「列集三方同源」。
    #[tokio::test]
    async fn three_way_trigger_rebuild_unbind_column_parity() {
        let (p, _d) = pool().await;
        for index in 0..3usize {
            let mut log = sample(&format!("parity-{index}"), 0, 40 + index as i64);
            if index == 0 {
                // 行 0 = production(账务轨):unbind 的账务轨 INSERT 路径必须在射程内
                log.record_type = RecordType::Production;
            }
            log.upstream_bytes = 111;
            log.downstream_bytes = 222;
            insert_once(&p, &*noop_existence(), &log).await.unwrap();
        }
        // 全表 15 度量快照(两轨并集;json_array 单行串 = 同构等值比较,既有 helper 同技)
        async fn snapshot(pool: &sqlx::SqlitePool) -> String {
            sqlx::query_scalar::<_, String>(
                "SELECT json_array( \
                     (SELECT COALESCE(SUM(calls),0) FROM usage_rollup_hourly), \
                     (SELECT COALESCE(SUM(cost_micros),0) FROM usage_rollup_hourly), \
                     (SELECT COALESCE(SUM(payable_micros),0) FROM usage_rollup_hourly), \
                     (SELECT COALESCE(SUM(calls),0) FROM usage_call_rollup_hourly), \
                     (SELECT COALESCE(SUM(cost_micros),0) FROM usage_call_rollup_hourly), \
                     (SELECT COALESCE(SUM(upstream_bytes),0) FROM usage_rollup_hourly), \
                     (SELECT COALESCE(SUM(downstream_bytes),0) FROM usage_rollup_hourly), \
                     (SELECT COALESCE(SUM(upstream_bytes),0) FROM usage_call_rollup_hourly), \
                     (SELECT COALESCE(SUM(downstream_bytes),0) FROM usage_call_rollup_hourly))",
            )
            .fetch_one(pool)
            .await
            .unwrap()
        }
        // 形态①:触发器(落账同事务已维护);bytes 之和须保真(3 行 × 111/222 起步)
        let via_trigger = snapshot(&p).await;
        // 行 0 = production(账务轨)+ 行 1/2 = consumption(调用轨):
        // 两轨 bytes 均须保真(账务轨 111/222;调用轨 222/444)
        assert_eq!(
            via_trigger, "[1,40,40,2,83,111,222,222,444]",
            "触发器形态两轨 15 度量须保真: {via_trigger}"
        );
        // 形态②:rebuild(GROUP BY 回填)后逐列相等
        rebuild_rollup(&p).await.unwrap();
        let via_rebuild = snapshot(&p).await;
        assert_eq!(
            via_trigger, via_rebuild,
            "触发器 ⇄ rebuild 必须逐列相等(含 bytes)"
        );
        // 形态③:unbind(u1 全部并入 '' 哨兵)后 bytes 总和不变
        let mut tx = p.begin().await.unwrap();
        unbind_rollup_user_tx(&mut tx, "u1").await.unwrap();
        tx.commit().await.unwrap();
        let via_unbind = snapshot(&p).await;
        assert_eq!(
            via_trigger, via_unbind,
            "unbind 后快照必须逐列相等(bytes 不清零)"
        );
    }

    /// 识别维预聚合与事实行同事务:dim 写入失败必须整体回滚,不留「有事实、无聚合」
    /// 的中间态。这是删除对账/重建巡检的结构性前提。
    #[tokio::test]
    async fn dim_rollup_failure_rolls_back_fact_row() {
        let (p, _dir) = pool().await;
        sqlx::query(
            "CREATE TRIGGER abort_dim BEFORE INSERT ON usage_call_rollup_dim_hourly \
             BEGIN SELECT RAISE(ABORT, 'dim failure'); END",
        )
        .execute(&p)
        .await
        .unwrap();
        let err = insert_once(&p, &*noop_existence(), &sample("dim-fail", 0, 10)).await;
        assert!(err.is_err(), "dim 维护失败必须使落账失败");
        let facts: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM call_logs")
            .fetch_one(&p)
            .await
            .unwrap();
        assert_eq!(facts, 0, "dim 失败后事实行不得残留");
        let dim: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM usage_call_rollup_dim_hourly")
            .fetch_one(&p)
            .await
            .unwrap();
        assert_eq!(dim, 0, "dim 失败后不得有半写聚合行");
    }
}
