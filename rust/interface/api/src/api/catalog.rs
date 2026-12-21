//! 模型目录的用户面富化(GERMANIUM_V1 D5 / D6,业主令③;V161 / V165)。
//! **ZINC_V1 D4/D5 改判**(第八十一次业主令⑤⑥;ADR-ZN-03/04):目录面 = 全量活跃平台
//! 模型 + 状态器;方言面 `/v1/models` 逐字节不变。
//!
//! 为什么另起一面而不是扩 `/v1/models`:
//! `/v1/models` 是 **OpenAI 方言面**,出参 = 官方 Model 对象四字段
//! `{id, object, created, owned_by}`(VERTEX_V1 D1 + VANTAGE_V1 D10/V16,臂 `VX-2a`)。
//! 往里塞价格/倍率/可用性 = 破坏方言互操作(SDK 解析器直吃该形状),
//! 而上游同类网关同样把这类 meta 放在**自有面**。故:
//!
//! * 方言面 `/v1/models` 逐字节不动(令③ 的「删除归属方」= 门户不再渲染它,
//!   字段本身仍是 OpenAI 契约的一部分,出参保留);
//! * 自有面 `GET /v1/catalog/models` 走本站单一错误契约(V11)。
//!
//! ## 两面的集合关系（ZINC_V1 D4；INV-ZN-05）
//!
//! | 面 | 集合 | 为什么 |
//! |---|---|---|
//! | `/v1/models`（SDK 调） | `is_active ∧ routable`（`ROUTABLE_WHERE`） | 列出来的**必须能调**（V303；放宽 = V140 死广告回潮） |
//! | `/v1/catalog/models`（人看） | `is_active` **全量** | 发现与诊断：平台上有哪些模型、为什么不可用 |
//!
//! 旧形态两面同谓词 ⇒ 零腿模型从目录里整个消失 ⇒ 业主只能猜「是不是没有上游对接」
//! （令⑤ 的原话）。这不是数据为空，是**读面选错集合**。
//!
//! 出参每行:名称 + 三价(USD/1M)+ 倍率 + 可用率(可服务腿/登记腿)+ 近窗请求数
//! 与成功率 + **状态器** `status{state,window_hours,calls,success_rate,legs_*}`。
//!
//! 状态器的成功率口径 = **平台公开聚合**（`UsageSpec::for_public`），不是观察者自身
//! （旧形态登录用户吃 `for_user` ⇒ 新用户/低频用户恒「—」，同一模型不同用户看到不同
//! 值；审计 ZN-20）。

use axum::extract::{Query, State};
use axum::routing::get;
use axum::{Json, Router};
use hermes_router_usage_sqlite::UsageSpecExec;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::db::catalog::UptimeDayRow;
use hermes_router_http_auth::OptionalGatewayAuth;
use hermes_router_usage_sqlite::spec as usage_spec;

use crate::db::{self, route_targets, virtual_models};
use crate::BusinessState;
use hermes_router_platform::error::GatewayError;

// 目录指标窗（小时）。延迟/吞吐/成功率/状态四指标同窗（UNTRITRIUM 批4 令⑫a /
// 业主 Q5 裁决单键）；数值随出参下发 `window_hours`,前端不得自己写死第二份(禁假精度)。
// HYDRARGYUM_V1 D4:原常量升为设置键 `catalog_window_days`;UNTRITRIUM 批4:
// 小时化换代为 `catalog_window_hours`(出厂 3,域 1..=2160),本处零常量。

/// **状态器样本下限**（ZINC_V1 D5；ADR-ZN-04 / Q-4 A：常量化，零迁移）。
///
/// 低于此样本量：有腿 ⇒ 「未知」，无腿 ⇒ 「不可用」（结构事实优先于统计事实）。
/// 20 = 默认 3H 窗（UNTRITRIUM 批4 令⑫a；每 5 分钟一次的健康检查 ≈ 36 样本）
/// 仍可达的下界；窗口可配时保持常数判据（Q-4 裁定 A：先固定，避免配置面成为第二判据）。
pub const STATUS_MIN_SAMPLES: i64 = 20;

/// 「不可用」的成功率上界（严格小于）：`< 0.90` ⇒ 不可用。
pub const STATUS_DOWN_RATE: f64 = 0.90;

/// 「正常」的成功率下界（含）：`>= 0.99` ⇒ 正常；`[0.90, 0.99)` ⇒ 波动。
pub const STATUS_HEALTHY_RATE: f64 = 0.99;

/// 目录状态四态（令⑥：正常 / 波动 / 不可用 / 未知）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelStatus {
    Healthy,
    Flapping,
    Down,
    Unknown,
}

impl ModelStatus {
    /// wire 值（前端按此映射五语文案；**状态判定不在前端**）。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Healthy => "healthy",
            Self::Flapping => "flapping",
            Self::Down => "down",
            Self::Unknown => "unknown",
        }
    }
}

/// **状态判定纯函数**（ADR-ZN-04；单源，可单测、可复算）。
///
/// 判据**优先级**（从上到下，先命中先返回 —— 顺序本身是判据的一部分）：
///  1. `legs_routable == 0` ⇒ **不可用**（结构事实：一条可服务腿都没有，
///     与样本量无关；旧形态这类行根本不进目录 ⇒「不可用」态永不可达）；
///  2. `calls >= MIN` ∧ `rate < 0.90` ⇒ **不可用**（统计事实：窗口内确实在失败）；
///  3. `0 < legs_routable < legs_total` ∨ (`calls >= MIN` ∧ `rate < 0.99`) ⇒ **波动**
///     （腿退化 = 登记 N 条只活 k 条：结构上的部分失效，样本不足也**已经**是坏消息）；
///  4. `calls < MIN` ∧ `legs_routable > 0` ⇒ **未知**（零流量不伪装成 0% —— V58 同律）；
///  5. 其余（`calls >= MIN` ∧ `rate >= 0.99` ∧ `legs_routable == legs_total`）⇒ **正常**。
///
/// UNTRITRIUM 批4（业主令⑪）：`success_rate = None` = 窗口内分母为 0（无网关责任
/// 样本，全部被 client/protection/billing 扣除）——率判据不可用：腿退化仍「波动」，
/// 其余落「未知」（不把「没量」伪装成测量结果）。
///
/// 为什么腿退化排在「未知」之前：样本量不足是「不知道」，腿退化是「知道有一半死了」——
/// 已知的坏消息不该被「样本不足」掩盖。
pub fn model_status(
    legs_routable: i64,
    legs_total: i64,
    calls: i64,
    success_rate: Option<f64>,
) -> ModelStatus {
    let routable = legs_routable.max(0);
    let total = legs_total.max(0);
    let samples = calls.max(0);
    if routable == 0 {
        return ModelStatus::Down;
    }
    match success_rate {
        Some(rate) => {
            if samples >= STATUS_MIN_SAMPLES && rate < STATUS_DOWN_RATE {
                return ModelStatus::Down;
            }
            if routable < total || (samples >= STATUS_MIN_SAMPLES && rate < STATUS_HEALTHY_RATE) {
                return ModelStatus::Flapping;
            }
            // 样本足、腿全活、率 ≥ HEALTHY ⇒ 健康(黄金向量③;该分支曾在
            // UNTRITRIUM 批4 重构中丢失 ⇒ 状态器恒不出 healthy,本批恢复)。
            if samples >= STATUS_MIN_SAMPLES {
                return ModelStatus::Healthy;
            }
        }
        None => {
            if routable < total {
                return ModelStatus::Flapping;
            }
        }
    }
    ModelStatus::Unknown
}

pub fn routes() -> Router<BusinessState> {
    Router::new()
        // BERKELIUM_V1 D7(第九十四次业主令⑥):日桶 Uptime 随主数据**内嵌出行**,
        // 独立端点 `/v1/catalog/models/uptime` 退役(状态与目录同帧到达,零第二请求)。
        .route("/catalog/models", get(model_catalog))
        .route("/catalog/tags", get(model_tags))
}

/// `GET /v1/catalog/models` 的视图参数（ASTATINE_V1 D9 → PROTACTINIUM_V1 D6 改判）。
///
/// * 缺省 = `platform`：全量活跃模型 + 可用率/状态器（管理/目录消费面）。
///   **PROTACTINIUM_V1 D6 改判（WO-90 令⑦）：平台消费面（含调试台）一律吃
///   本视图 —— 「只要有平台模型就要求是支持使用的，和有没有映射上游模型无关」；
///   零映射模型的调用 = 诚实错误（`no_physical_models_routed`）+ 就地引导，
///   禁以列表事前隐藏代替（业主点名禁止的逻辑）。
/// * `selectable` = 当前可服务集（按 `routable > 0` 过滤），并剥离
///   `availability`/`status` —— 语义收窄为**方言面/SDK 消费专属**（V303
///   「列出来的都能调」同律；平台内已零消费）。
#[derive(Debug, Default, Deserialize)]
pub struct CatalogQuery {
    view: Option<String>,
    /// UNTRIPENTIUM_V1(133次令⑤):按请求指标时间窗(小时,1..=2160)。
    /// 缺省 = 设置键 `catalog_window_hours`(出厂 3;管理台可调,热生效)。
    window_hours: Option<i64>,
}

/// **日桶状态纯函数**（INV-BR-03；ADR-BR-03）。
///
/// 分母与 `usage_spec::AGG_METRICS` 同源：`calls − client_error_calls − protection_rejected_calls − billing_error_calls`
/// （UNBITRIUM_V1 D5 业主令⑨:billing 扣除同尺）。
/// 样本不足（`calls < STATUS_MIN_SAMPLES`）或分母 ≤ 0 ⇒ `unknown`（零流量不伪装成 0%）。
/// 阈值复用 `STATUS_MIN_SAMPLES` / `STATUS_DOWN_RATE` / `STATUS_HEALTHY_RATE`，
/// **前端零阈值**（AC-13）。
pub fn day_status(
    calls: i64,
    success: i64,
    client_error_calls: i64,
    protection_rejected_calls: i64,
    billing_error_calls: i64,
) -> ModelStatus {
    let samples = calls.max(0);
    if samples < STATUS_MIN_SAMPLES {
        return ModelStatus::Unknown;
    }
    let denominator = samples
        - client_error_calls.max(0)
        - protection_rejected_calls.max(0)
        - billing_error_calls.max(0);
    if denominator <= 0 {
        return ModelStatus::Unknown;
    }
    let rate = success.max(0) as f64 / denominator as f64;
    if rate < STATUS_DOWN_RATE {
        ModelStatus::Down
    } else if rate < STATUS_HEALTHY_RATE {
        ModelStatus::Flapping
    } else {
        ModelStatus::Healthy
    }
}

/// 目录状态序列单源(BERKELIUM_V1 D7 内嵌;**UNTRIHEXIUM_V1 令⑨改判 IODINE D1/D7
/// 目录面**:状态随 `window_hours` 同窗 —— 48h 及以下小时桶(rollup 原生粒度),
/// 超过 48h 日桶(window_hours/24 天);`uptime_window_days` 退役出目录面,
/// 模型详情长窗可用性面保留该键)。
///
/// **UNTRISEPTIUM_V1 令⑭改判**:短窗细分 —— ≤6h 走**一刻钟桶**(聚合 `call_logs`,
/// 3h 缺省窗 = 12 根而非 3 根);6–48h 小时桶;>48h 日桶(不变)。
///
/// 供 `/v1/catalog/models` **内嵌**每行 `uptime` 用:一次 set-based 聚合出
/// `{grain, window_hours, window_days, buckets, summary}` per model —— 状态与
/// 目录**同源同帧**到达,零第二请求、零滚动懒挂。缺桶填 `unknown`(零流量不伪装
/// 成 0%)。summary 键**粒度中性**(`healthy/observed`),粒度自述 = 出参 `grain`。
const CATALOG_STATUS_QUARTER_WINDOW_MAX: i64 = 6;
const CATALOG_STATUS_HOUR_WINDOW_MAX: i64 = 48;

async fn uptime_series(
    pool: &sqlx::SqlitePool,
    window_hours: i64,
    model_ids: &[i64],
) -> Result<std::collections::HashMap<i64, Value>, GatewayError> {
    let now = crate::db::now_epoch().epoch();
    let tz = usage_spec::TzRules::from(0);
    let quarterly = window_hours <= CATALOG_STATUS_QUARTER_WINDOW_MAX;
    let hourly = !quarterly && window_hours <= CATALOG_STATUS_HOUR_WINDOW_MAX;
    // 桶键 = 刻钟号(quarter 粒度)/ 小时号(hour 粒度)/ 日号(day 粒度);
    // format_bucket / format_quarter_bucket 按粒度消费键号
    let (bucket_secs, keys): (i64, Vec<i64>) = if quarterly {
        let cur = now.div_euclid(900);
        let n = window_hours * 4;
        let first = cur - n + 1;
        (900, (first..=cur).collect())
    } else if hourly {
        let cur = now.div_euclid(3600);
        let first = cur - window_hours + 1;
        (3600, (first..=cur).collect())
    } else {
        let days = (window_hours + 23) / 24;
        let today = now.div_euclid(hermes_core_primitives::time::DAY_SECS);
        let first = today - days + 1;
        (
            hermes_core_primitives::time::DAY_SECS,
            (first..=today).collect(),
        )
    };
    let grain = if quarterly {
        "quarter_hour"
    } else if hourly {
        "hour"
    } else {
        "day"
    };
    let from_ts = keys[0] * bucket_secs;
    let to_ts = (keys[keys.len() - 1] + 1) * bucket_secs;
    let rows = if quarterly {
        crate::db::catalog::uptime_quarters(pool, from_ts, to_ts).await?
    } else if hourly {
        crate::db::catalog::uptime_hours(pool, from_ts, to_ts).await?
    } else {
        crate::db::catalog::uptime_days(pool, from_ts, to_ts).await?
    };

    let mut by_model: std::collections::HashMap<
        i64,
        std::collections::HashMap<i64, &UptimeDayRow>,
    > = std::collections::HashMap::new();
    for row in &rows {
        by_model
            .entry(row.virtual_model_id)
            .or_default()
            .insert(row.day, row);
    }

    Ok(model_ids
        .iter()
        .map(|id| {
            let empty = std::collections::HashMap::new();
            let model_buckets = by_model.get(id).unwrap_or(&empty);
            let mut healthy = 0;
            let mut flapping = 0;
            let mut down = 0;
            let mut unknown = 0;
            let buckets: Vec<Value> = keys
                .iter()
                .map(|&key| {
                    let row = model_buckets.get(&key);
                    let calls = row.map(|r| r.calls).unwrap_or(0);
                    let success = row.map(|r| r.success).unwrap_or(0);
                    let client_error = row.map(|r| r.client_error_calls).unwrap_or(0);
                    let protection = row.map(|r| r.protection_rejected_calls).unwrap_or(0);
                    let billing = row.map(|r| r.billing_error_calls).unwrap_or(0);
                    let state = day_status(calls, success, client_error, protection, billing);
                    match state {
                        ModelStatus::Healthy => healthy += 1,
                        ModelStatus::Flapping => flapping += 1,
                        ModelStatus::Down => down += 1,
                        ModelStatus::Unknown => unknown += 1,
                    }
                    let denominator = calls - client_error - protection - billing;
                    // UNTRITRIUM 批4:分母 0 ⇒ null(不把「没量」伪装成 0%)
                    let rate = if denominator > 0 {
                        Some(success as f64 / denominator as f64)
                    } else {
                        None
                    };
                    json!({
                        "date": if quarterly {
                            format_quarter_bucket(key)
                        } else {
                            usage_spec::format_bucket(
                                key,
                                if hourly { usage_spec::Grain::Hour } else { usage_spec::Grain::Day },
                                &tz,
                            )
                        },
                        "calls": calls,
                        "success_rate": rate,
                        "state": state.as_str(),
                        // UNQUADUNIUM_V1 令⑤:桶起止(epoch 秒)—— 前端把窗口均分 N 槽
                        // 时按重叠时长聚合,而不是「只给窗口末尾 N 根针」
                        "start_epoch": key * bucket_secs,
                        "end_epoch": (key + 1) * bucket_secs,
                    })
                })
                .collect();
            let observed = healthy + flapping + down;
            let uptime_ratio = if observed > 0 {
                healthy as f64 / observed as f64
            } else {
                0.0
            };
            let summary = json!({
                "healthy": healthy,
                "flapping": flapping,
                "down": down,
                "unknown": unknown,
                "observed": observed,
                "uptime_ratio": uptime_ratio,
            });
            let window_days = if hourly || quarterly {
                Value::Null
            } else {
                json!(keys.len() as i64)
            };
            (
                *id,
                json!({
                    "grain": grain,
                    "window_hours": window_hours,
                    "window_days": window_days,
                    "window_start": now - window_hours * 3600,
                    "window_end": now,
                    "buckets": buckets,
                    "summary": summary,
                }),
            )
        })
        .collect())
}

/// 一刻钟桶键 → ISO 本地挂钟串(目录面 tz 恒 UTC = `TzRules::from(0)`;
/// 形态与 `usage_spec::format_bucket` 的 Hour 档对齐:`YYYY-MM-DDTHH:MM:00+00:00`)。
fn format_quarter_bucket(bucket_idx: i64) -> String {
    chrono::DateTime::from_timestamp(bucket_idx * 900, 0)
        .map(|dt| format!("{}:00+00:00", dt.naive_utc().format("%Y-%m-%dT%H:%M")))
        .unwrap_or_default()
}

/// `GET /v1/catalog/models` —— **全量活跃平台模型** + 经营指标 + 状态器。
///
/// 三次批量查询组行,零 N+1:`catalog_platform_models`(集合,活跃全量)、
/// `routable_leg_counts` / `registered_leg_counts`(可用率分子分母)、
/// `summary.by_model`(近窗逐模型请求数与成功率)。
///
/// STRONTIUM_V1 D6(V366,业主令⑦):与 `/v1/models` 同吃访问闸单源
/// `ensure_models_access` —— 总闸 `models_public` 关 = 匿名 401(现状兼容),
/// 开 = 匿名放行。
///
/// **ZINC_V1 D5**:近窗聚合**恒**走 `UsageSpec::for_public`（平台公开聚合）——
/// 目录列表达的是「这个模型健康吗」，不是「我用得多不多」。旧形态登录腿吃
/// `for_user`（消费用户维）⇒ 新用户看到的每个模型都是「—」，且同一模型在不同用户
/// 眼里值不同（审计 ZN-20）。`cost` 不出公开面（公开域守卫），本面只用
/// `calls` / `success_rate` 两枚。
/// `GET /v1/catalog/tags` —— 公共标签库(启用项;目录筛选候选集)。
/// 与目录同吃 `models_public` 访问闸。
pub async fn model_tags(
    State(app): State<BusinessState>,
    auth: OptionalGatewayAuth,
) -> Result<Json<Value>, GatewayError> {
    let _ = super::gateway::ensure_models_access(&app.gateway_settings, auth.0.as_ref()).await?;
    let rows = crate::db::model_tags::list_active(&app.pool).await?;
    Ok(Json(json!({
        "model_tags": rows.iter().map(|r| json!({
            "id": r.id,
            "name": r.name,
            "color": r.color,
            "sort_order": r.sort_order,
        })).collect::<Vec<_>>()
    })))
}

pub async fn model_catalog(
    State(app): State<BusinessState>,
    auth: OptionalGatewayAuth,
    Query(q): Query<CatalogQuery>,
) -> Result<Json<Value>, GatewayError> {
    let user_id =
        super::gateway::ensure_models_access(&app.gateway_settings, auth.0.as_ref()).await?;
    let is_tester = match &user_id {
        Some(uid) => crate::db::user_is_tester(&app.pool, uid).await,
        None => false,
    };
    let vms = super::gateway::catalog_platform_models(&app.pool, is_tester).await?;
    let routable = route_targets::routable_leg_counts(&app.pool).await?;
    let registered = route_targets::registered_leg_counts(&app.pool).await?;
    let selectable = match q.view.as_deref() {
        None | Some("") | Some("platform") => false,
        Some("selectable") => true,
        Some(_) => {
            return Err(
                GatewayError::bad_request("view must be one of: platform, selectable")
                    .with_code("invalid_catalog_view"),
            )
        }
    };

    // BERKELIUM_V1 D7(第九十四次业主令⑥):日桶 Uptime 随行**内嵌** —— 与目录同查询、
    // 同响应、同帧到达(前端零第二接口、零滚动懒挂)。
    // UNTRIHEXIUM_V1 令⑨(改判 IODINE D1/D7 目录面):状态序列随 `window_hours`
    // 同窗(≤48h 小时桶 / >48h 日桶);`uptime_window_days` 退役出目录面。
    // 近窗指标:报表轨唯一门面(V4),与账单/趋势同一把尺;无流量 = null。
    // ZINC_V1 D5:恒公开聚合域(零用户维) —— 见本函数注。
    // HYDRARGYUM_V1 D4(令① / L-12):窗口升设置键;UNTRITRIUM 批4(令⑫a / 业主 Q5
    // 裁决单键):小时化 `catalog_window_hours`,延迟/吞吐/成功率/状态四指标同窗。
    // UNTRIPENTIUM_V1(133次令⑤):窗口支持**按请求设置** —— 显式 `window_hours`
    // 入参优先(域 1..=2160,越界 400 `invalid_catalog_window`),缺省回落设置键
    // (出厂 3 = 近 3 小时)。
    let window_hours = match q.window_hours {
        Some(h) if (1..=2160).contains(&h) => h,
        Some(_) => {
            return Err(
                GatewayError::bad_request("window_hours must be between 1 and 2160")
                    .with_code("invalid_catalog_window"),
            )
        }
        None => app.gateway_settings.load().catalog_window_hours,
    };
    let model_ids: Vec<i64> = vms.iter().map(|vm| vm.id).collect();
    let uptime = uptime_series(&app.pool, window_hours, &model_ids).await?;
    let tz = usage_spec::TzRules::from(0);
    let range = usage_spec::UsageRange {
        from_ts: crate::db::now_epoch().epoch() - window_hours * 3600,
        to_ts: i64::MAX,
    };
    let spec = usage_spec::UsageSpec::for_public(Some(range), tz);
    let summary = spec.summary(&app.pool).await?;
    let by_model: std::collections::HashMap<i64, &usage_spec::ModelSummary> = summary
        .by_model
        .iter()
        .map(|m| (m.virtual_model_id, m))
        .collect();
    // WO-126 令⑥:延迟/吞吐出数(窗口 = catalog_window_hours 同尺;仅成功消费行)。
    let latency_stats = route_targets::catalog_latency_stats(&app.pool, range.from_ts).await?;

    let data: Vec<Value> = vms
        .iter()
        .filter(|vm| !selectable || routable.get(&vm.id).copied().unwrap_or(0) > 0)
        .map(|vm| {
            let mut row = catalog_row(vm, &routable, &registered, &by_model, window_hours);
            // 延迟 = Σlatency/Σcalls(平均毫秒);吞吐 = Σcompletion/Σlatency×1000
            // (tokens/s);零流量或零耗时 = null(禁假精度,V58 同律)。
            if let Some(&(calls, latency, completion)) = latency_stats.get(&vm.id) {
                let latency_ms = if calls > 0 && latency > 0 {
                    serde_json::json!(latency / calls)
                } else {
                    Value::Null
                };
                let throughput_tps = if latency > 0 {
                    serde_json::json!(completion as f64 * 1000.0 / latency as f64)
                } else {
                    Value::Null
                };
                if let Value::Object(ref mut m) = row {
                    m.insert("latency_ms".to_string(), latency_ms);
                    m.insert("throughput_tps".to_string(), throughput_tps);
                }
            }
            if let (Value::Object(ref mut m), Some(u)) = (&mut row, uptime.get(&vm.id)) {
                m.insert("uptime".to_string(), u.clone());
            }
            if selectable {
                // 消费角色不得感知「平台有没有映射上游」：可用率/状态器/日桶只住目录面。
                if let Value::Object(ref mut m) = row {
                    m.remove("availability");
                    m.remove("status");
                    m.remove("uptime");
                    m.remove("latency_ms");
                    m.remove("throughput_tps");
                }
            }
            row
        })
        .collect();
    Ok(Json(json!({
        "object": "list",
        "window_hours": window_hours,
        // 目录面与方言面不是同一集合（INV-ZN-05）—— 出参自述，前端与判据都读它。
        "scope": if selectable { "selectable" } else { "platform" },
        "data": data,
        "total": data.len(),
    })))
}

/// 单行投影(纯函数 ⇒ 可单测;三价与倍率的换算轨与 `public_virtual` 同名单源)。
fn catalog_row(
    vm: &virtual_models::VirtualModelRow,
    routable: &std::collections::HashMap<i64, i64>,
    registered: &std::collections::HashMap<i64, i64>,
    by_model: &std::collections::HashMap<i64, &usage_spec::ModelSummary>,
    window_hours: i64,
) -> Value {
    let legs_routable = routable.get(&vm.id).copied().unwrap_or(0);
    let legs_total = registered.get(&vm.id).copied().unwrap_or(0);
    let stats = by_model.get(&vm.id);
    let calls = stats.map(|s| s.calls).unwrap_or(0);
    // 零流量/分母零 = null(UNTRITRIUM 批4:分母 0 返 null,ZENITH D3 数值 0.0
    // 退役);UI 依 status.state = unknown 落中性占位,不得把「没量」渲染成
    // 「成功率 0%」(V58 行恒定 + 禁假精度)。
    let success_rate = stats.and_then(|s| s.success_rate);
    let state = model_status(legs_routable, legs_total, calls, success_rate);
    // WO-120 令⑨:厂商归因 = 识别管理白名单(注册表格);不在白名单 = other
    let (derived_vendor, derived_name) =
        hermes_router_usage_sqlite::vendor_registry::classify_with_name(&vm.name);
    let (vendor, vendor_display_name) = match vm
        .vendor_key
        .as_deref()
        .map(str::trim)
        .filter(|k| !k.is_empty())
    {
        Some(key) => (
            Some(key.to_string()),
            if derived_vendor.as_ref() == key {
                derived_name
            } else {
                key.to_string()
            },
        ),
        None => {
            let key = derived_vendor.to_string();
            ((!key.is_empty()).then_some(key), derived_name)
        }
    };
    // LAWRENCIUM_V1 D5(令⑧):目录出参 = **有效售价**(基准 × 出售倍率)。
    // 收购价/收购倍率属平台成本,公共目录不披露;基准价与倍率同出以保持价格可解释。
    let sale = vm.effective_sale_rates();
    let opt_list = |raw: &Option<String>| -> Value {
        raw.as_deref()
            .and_then(|s| serde_json::from_str::<Vec<String>>(s).ok())
            .unwrap_or_default()
            .into()
    };
    let tags = serde_json::from_str::<Vec<String>>(&vm.tags).unwrap_or_default();
    json!({
        "id": vm.id,
        "name": vm.name,
        "description": vm.description,
        "input_price": db::money::micros_to_usd(sale.input_per_mtok),
        "output_price": db::money::micros_to_usd(sale.output_per_mtok),
        "cache_price": db::money::micros_to_usd(sale.cache_per_mtok),
        // URANIUM D5(业主第九十一次令⑥):缓存写价出参(094 落库)
        "cache_write_price": db::money::micros_to_usd(sale.cache_write_per_mtok),
        // LAWRENCIUM D5:基准价 + 出售倍率(价格可解释;1_000_000 ppm = 1×)
        "base_input_price": db::money::micros_to_usd(vm.input_price),
        "base_output_price": db::money::micros_to_usd(vm.output_price),
        "base_cache_price": db::money::micros_to_usd(vm.cache_price),
        "base_cache_write_price": db::money::micros_to_usd(vm.cache_write_price),
        "sale_multiplier": hermes_router_commerce::billing::ppm_to_ratio(vm.sale_multiplier_ppm),
        // 15D D02:双计价(目录面随行出 —— per_request 模型的展示价 = 按次价)
        "pricing_mode": vm.pricing_mode,
        "price_per_request": db::money::micros_to_usd(sale.price_per_request_micros),
        // FLEROVIUM D6(令⑥):按次原价(与按次有效价并排呈现)
        "base_price_per_request": db::money::micros_to_usd(vm.price_per_request_micros),
        // PLUTONIUM_V1 D4：备注元数据（上下文/最大输出不参与路由/计费）
        // FERRUM_V1 D5：倍率槽位随订阅倍率域退役（101 迁移）。
        "context_window": vm.context_window,
        "max_output_tokens": vm.max_output_tokens,
        // WO-164 令④⑤:同步模态 + 公开标签(标签由管理员负责内容)
        "input_modalities": opt_list(&vm.input_modalities),
        "output_modalities": opt_list(&vm.output_modalities),
        "tags": tags,
        // FRANCIUM_V1 D2(令①):移动卡身份行副标题 = 厂商;归因引擎单源,
        // 哨兵(其他/未知)出空串,前端回落不显示。
        "vendor_key": vendor.as_ref(),
        "vendor_display_name": vendor_display_name,
        // COBALT_V1 D14(V355):档位(普通/测试/免费)随目录快照出
        "model_tier": vm.model_tier,
        "availability": { "legs_routable": legs_routable, "legs_total": legs_total },
        "requests": calls,
        "success_rate": success_rate,
        // ZINC_V1 D5（令⑥；ADR-ZN-04）：状态器 = 服务端单源四态。
        // 前端只渲染，零阈值、零成功率算术（AC-20 静态扫描守）。
        "status": {
            "state": state.as_str(),
            "window_hours": window_hours,
            "calls": calls,
            "success_rate": success_rate,
            "legs_routable": legs_routable,
            "legs_total": legs_total,
        },
        "is_active": vm.is_active != 0,
    })
}

// ─── PLATINUM_V2 D2/D4:目录管理面出参(纯呈现单源;与 db 行一一对应)──────────
// 住本模块而不是 admin.rs:AX6 臂把「物理模型 source 展示」列为禁止回潮面,
// 目录 `source` 是**另一个概念**(来源优先级),以独立领域模块承载避免词面误判。

pub(crate) fn entry_json(r: &crate::db::catalog::CatalogEntryRow) -> Value {
    let list = |raw: &Option<String>| -> Value {
        raw.as_deref()
            .and_then(|s| serde_json::from_str::<Value>(s).ok())
            .unwrap_or_else(|| json!([]))
    };
    json!({
        "normalized_id": r.normalized_id,
        "canonical_id": r.canonical_id,
        "vendor_key": r.vendor_key,
        "family_key": r.family_key,
        "display_name": r.display_name,
        "context_window": r.context_window,
        "max_output_tokens": r.max_output_tokens,
        "input_modalities": list(&r.input_modalities),
        "output_modalities": list(&r.output_modalities),
        "reasoning": r.reasoning.map(|v| v != 0),
        "reasoning_efforts": list(&r.reasoning_efforts),
        "release_date": r.release_date,
        "deprecated": r.deprecated != 0,
        "source": r.source,
        "source_ref": r.source_ref,
        "source_priority": r.source_priority,
        "confidence": r.confidence,
        "fetched_at": r.fetched_at,
        "updated_at": r.updated_at,
    })
}

pub(crate) fn source_json(s: &crate::db::catalog::CatalogSourceRow) -> Value {
    json!({
        "kind": s.kind,
        "enabled": s.enabled != 0,
        "url": s.url,
        "priority": s.priority,
        "unit": s.unit,
        "parser": s.parser,
        "last_run_at": s.last_run_at,
        "last_error": s.last_error,
    })
}

pub(crate) fn sync_result_json(source: &str, updated: usize) -> Value {
    json!({ "source": source, "updated": updated })
}

#[cfg(test)]
mod tests {
    use super::*;
    use hermes_core_data::TimeStamp;

    fn vm(id: i64, name: &str) -> virtual_models::VirtualModelRow {
        virtual_models::VirtualModelRow {
            routing_policy: "ordered".into(),
            vendor_key: None,
            id,
            name: name.into(),
            description: String::new(),
            input_price: 1_500_000,
            output_price: 3_000_000,
            cache_price: 200_000,
            cache_write_price: 0,
            // LAWRENCIUM_V1 D5(令⑧):价格书双倍率(测试缺省 1×)
            sale_multiplier_ppm: 1_000_000,
            purchase_multiplier_ppm: 1_000_000,
            price_version_id: None,
            publisher_user_id: None,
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
            created_at: TimeStamp::ZERO,
        }
    }

    /// 换算轨与契约同形(micro-USD/1M → USD;档位直出),
    /// 且零流量行的两枚比率位不得伪装成测量结果。
    #[test]
    fn catalog_row_projects_money_and_honest_zero_traffic() {
        let empty: std::collections::HashMap<i64, i64> = std::collections::HashMap::new();
        let no_stats: std::collections::HashMap<i64, &usage_spec::ModelSummary> =
            std::collections::HashMap::new();
        let row = catalog_row(&vm(7, "gpt-x"), &empty, &empty, &no_stats, 3);
        assert_eq!(row["input_price"], 1.5);
        // 15D D02:双计价随目录行出(缺省 per_token / 按次 0)
        assert_eq!(row["cache_write_price"], 0.0);
        assert_eq!(row["pricing_mode"], "per_token");
        assert_eq!(row["price_per_request"], 0.0);
        // COBALT_V1 D14:档位直出(旧 price_multiplier 随计价单轨化退役,V352)
        assert_eq!(row["model_tier"], "normal");
        assert_eq!(row["availability"]["legs_routable"], 0);
        assert_eq!(row["requests"], 0);
        // UNTRITRIUM 批4:零流量率位 = null(ZENITH D3 数值 0.0 改判退役)
        assert!(row["success_rate"].is_null());
        // ZINC_V1 D5:零腿 ⇒ 不可用(结构事实优先于样本量;旧形态该态永不可达)
        assert_eq!(row["status"]["state"], "down");

        let mut routable = std::collections::HashMap::new();
        routable.insert(7, 1);
        let mut registered = std::collections::HashMap::new();
        registered.insert(7, 3);
        let row = catalog_row(&vm(7, "gpt-x"), &routable, &registered, &no_stats, 3);
        assert_eq!(
            row["availability"],
            json!({ "legs_routable": 1, "legs_total": 3 }),
            "可用率 = 可服务腿 / 登记腿(两数同表两聚合,零第二把尺)"
        );
        // 腿退化(1/3)⇒ 波动;样本不足也不掩盖「已知有一半死了」
        assert_eq!(row["status"]["state"], "flapping");
        assert_eq!(row["status"]["legs_total"], 3);
        assert_eq!(row["status"]["window_hours"], 3);
    }

    /// **状态器黄金向量**（ZINC_V1 D5；AC-19）—— 四态 + 边界 + 优先级。
    #[test]
    fn model_status_golden_vectors() {
        // ① 0 腿 ⇒ 不可用（哪怕样本充足、成功率 100%：没有腿就是没有服务）
        assert_eq!(model_status(0, 0, 0, Some(0.0)), ModelStatus::Down);
        assert_eq!(model_status(0, 5, 1000, Some(1.0)), ModelStatus::Down);
        // ② calls < 20 ∧ 有腿（腿全活）⇒ 未知（零流量不伪装成 0%）
        assert_eq!(model_status(2, 2, 0, Some(0.0)), ModelStatus::Unknown);
        assert_eq!(model_status(2, 2, 19, Some(0.85)), ModelStatus::Unknown);
        // ③ 99% / 20 样本 ⇒ 正常（下界含）
        assert_eq!(model_status(2, 2, 20, Some(0.99)), ModelStatus::Healthy);
        assert_eq!(model_status(2, 2, 500, Some(1.0)), ModelStatus::Healthy);
        // ④ 85% / 20 样本 ⇒ 不可用（严格小于 0.90）
        assert_eq!(model_status(2, 2, 20, Some(0.85)), ModelStatus::Down);
        assert_eq!(model_status(2, 2, 100, Some(0.8999)), ModelStatus::Down);
        // ⑤ 95% / 20 样本 ⇒ 波动（[0.90, 0.99)）
        assert_eq!(model_status(2, 2, 20, Some(0.95)), ModelStatus::Flapping);
        assert_eq!(model_status(2, 2, 20, Some(0.90)), ModelStatus::Flapping);
        // ⑥ 腿退化 ⇒ 波动（样本不足也照样波动：已知的坏消息不被「样本不足」掩盖）
        assert_eq!(model_status(1, 3, 0, Some(0.0)), ModelStatus::Flapping);
        assert_eq!(model_status(1, 3, 100, Some(1.0)), ModelStatus::Flapping);
        // ⑦ 边界：0.90 不是不可用（< 才是）；0.99 不是波动（>= 才是）
        assert_eq!(model_status(1, 1, 20, Some(0.90)), ModelStatus::Flapping);
        assert_eq!(model_status(1, 1, 20, Some(0.9899)), ModelStatus::Flapping);
        // ⑧ 负值/脏输入不 panic（对外部输入的防御性归零）
        assert_eq!(model_status(-1, 0, -5, Some(0.0)), ModelStatus::Down);
        // ⑨ UNTRITRIUM 批4:率 = None(分母 0,无网关责任样本)——腿退化仍波动,
        //    腿全活落「未知」(不把「被扣除的没量」伪装成健康)
        assert_eq!(model_status(0, 0, 0, None), ModelStatus::Down);
        assert_eq!(model_status(1, 3, 100, None), ModelStatus::Flapping);
        assert_eq!(model_status(2, 2, 500, None), ModelStatus::Unknown);
    }

    /// 四态 wire 值 = 前端映射表的键（改动即两端同时红）。
    #[test]
    fn model_status_wire_values() {
        assert_eq!(ModelStatus::Healthy.as_str(), "healthy");
        assert_eq!(ModelStatus::Flapping.as_str(), "flapping");
        assert_eq!(ModelStatus::Down.as_str(), "down");
        assert_eq!(ModelStatus::Unknown.as_str(), "unknown");
    }

    /// **日桶状态黄金向量**（BROMINE_V1 D3；AC-12）—— 阈值边界 + 分母扣除 + 样本下限。
    #[test]
    fn day_status_golden_vectors() {
        // 样本不足 ⇒ unknown（零流量不伪装成 0%）
        assert_eq!(day_status(0, 0, 0, 0, 0), ModelStatus::Unknown);
        assert_eq!(day_status(19, 19, 0, 0, 0), ModelStatus::Unknown);
        // 99% / 20 样本 ⇒ healthy（下界含）
        assert_eq!(day_status(20, 20, 0, 0, 0), ModelStatus::Healthy);
        assert_eq!(day_status(100, 99, 0, 0, 0), ModelStatus::Healthy);
        // 89.99% ⇒ down（严格小于 0.90）
        assert_eq!(day_status(100, 89, 0, 0, 0), ModelStatus::Down);
        // 90% / 95% / 98.99% ⇒ flapping（[0.90, 0.99)）
        assert_eq!(day_status(100, 90, 0, 0, 0), ModelStatus::Flapping);
        assert_eq!(day_status(100, 95, 0, 0, 0), ModelStatus::Flapping);
        assert_eq!(day_status(100, 98, 0, 0, 0), ModelStatus::Flapping);
        // 分母扣除客户端错误 / 防护拒绝：10 次调用 5 次客户端错 + 0 成功 ⇒ 分母 5 ⇒ 0% down
        assert_eq!(
            day_status(10, 0, 0, 0, 0),
            ModelStatus::Unknown,
            "样本下限优先"
        );
        assert_eq!(
            day_status(20, 0, 10, 10, 0),
            ModelStatus::Unknown,
            "分母 ≤ 0 ⇒ unknown"
        );
        assert_eq!(
            day_status(20, 10, 10, 0, 0),
            ModelStatus::Healthy,
            "分母 10，成功 10 ⇒ 100%"
        );
        // UNBITRIUM_V1 D5:billing 扣除同尺 —— 20 调 18 成功 + 1 billing ⇒ 分母 19,
        // 94.7% ∈ [0.90, 0.99) ⇒ flapping(不扣除即 90% 边界,扣除改变分档 = 判据生效)。
        assert_eq!(
            day_status(20, 18, 0, 0, 1),
            ModelStatus::Flapping,
            "billing 计入扣除,94.7% ⇒ flapping"
        );
    }
}
