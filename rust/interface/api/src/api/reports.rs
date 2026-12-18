//! 用量报表共享辅助(PORTAL_V1 §8.1/§8.2):区间归一、粒度、零填充序列。
//! 网关(/v1/usage/*)与管理端(/admin/usage/*)镜像端点共用同一套口径。

use hermes_router_usage_sqlite::UsageSpecExec;
use serde::Deserialize;
use serde_json::{json, Value};

use hermes_router_platform::error::GatewayError;
use hermes_router_usage_sqlite::spec as usage_spec;
use hermes_router_usage_sqlite::spec::{format_bucket, Grain};

/// 报表区间查询(SELENIUM_V1 D6/V178):`from`/`to` = **UTC epoch 整数秒**
/// (`to` 排他);YMD/RFC3339 入参零兼容退役(非整数串 → 400 `invalid_usage_range`)。
/// tz_offset_minutes 整数(-840..840,默认 0=UTC)保留作日/小时桶对齐;
/// granularity=day|hour。ZENITH_V1 D9:增 virtual_model/status 筛选(用户域)。
#[derive(Debug, Default, Deserialize)]
pub struct RangeQuery {
    #[serde(default)]
    pub from: Option<String>,
    #[serde(default)]
    pub to: Option<String>,
    #[serde(default)]
    pub tz_offset_minutes: Option<i32>,
    /// DA-04:切换点日程(升序 `epoch:offset` 逗号串;缺省 = 恒定偏移 = 旧契约不变)
    #[serde(default)]
    pub tz_transitions: Option<String>,
    #[serde(default)]
    pub granularity: Option<String>,
    #[serde(default)]
    pub virtual_model: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    /// ASTATINE_V1 D8：用户日明细方向维（consumed|produced|all；缺省 consumed）。
    #[serde(default)]
    pub direction: Option<String>,
}

/// 管理端镜像:区间(字段平铺)+ 可选 user_id(None = 全局)。
/// (Query 提取器对 serde flatten 的 URL 反序列化不可靠,故平铺声明)
/// ZENITH_V1 D9:筛选全维度 —— KPI 与明细同界(summary/daily 吃同一筛选集)。
#[derive(Debug, Default, Deserialize)]
pub struct AdminRangeQuery {
    #[serde(default)]
    pub from: Option<String>,
    #[serde(default)]
    pub to: Option<String>,
    #[serde(default)]
    pub tz_offset_minutes: Option<i32>,
    /// DA-04:切换点日程(升序 `epoch:offset` 逗号串;缺省 = 恒定偏移 = 旧契约不变)
    #[serde(default)]
    pub tz_transitions: Option<String>,
    #[serde(default)]
    pub granularity: Option<String>,
    #[serde(default)]
    pub user_id: Option<String>,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub virtual_model: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub channel_id: Option<i64>,
    #[serde(default)]
    pub physical_model_id: Option<i64>,
    #[serde(default)]
    pub credential_id: Option<i64>,
    /// ASTATINE_V1 D8：管理端日明细方向维（consumed|produced|all；缺省 all）。
    #[serde(default)]
    pub direction: Option<String>,
    /// WO-141 令⑫:模型档位筛选(类型;normal/test/free)。
    #[serde(default)]
    pub model_tier: Option<String>,
}

/// status 筛选闭集校验(ZENITH_V1 D9;APOGEE D1.2:Outcome 终态):
/// success|error|空;非法 400。
pub fn validate_status(
    status: &Option<String>,
) -> Result<Option<hermes_core_data::Outcome>, GatewayError> {
    match status.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(s) => hermes_core_data::Outcome::parse(s)
            .map(Some)
            .ok_or_else(|| {
                GatewayError::bad_request("status must be 'success' or 'error'")
                    .with_code("invalid_usage_status")
            }),
    }
}

// APOGEE_V1 D6.1:原 `MAX_RANGE_DAYS = 366` 硬编码常量物理退役 —— 上限改为
// settings 键 `usage_max_range_days`(域 7..=3660,每请求读库即时生效),
// 由调用方(端点层)读取后经 `normalize_range` 形参注入。

/// 校验并取 `tz_offset_minutes`(缺省 0=UTC;越界 400)。
/// UTC_UI_V1 W4:供 logs 类非区间端点(daily/summary 已内含同规则)复用。
pub fn validate_tz(
    tz_offset_minutes: Option<i32>,
    tz_transitions: Option<&str>,
) -> Result<usage_spec::TzRules, GatewayError> {
    // 统计核心产出领域错误(TzParseError),呈现层单点映射 400 信封(消息即文案)
    usage_spec::TzRules::parse(i64::from(tz_offset_minutes.unwrap_or(0)), tz_transitions)
        .map_err(|e| GatewayError::bad_request(&e.to_string()))
}

/// 归一后的报表区间(SELENIUM_V1 D6/V178:epoch 整数秒,`to` 排他)。
#[derive(Debug, Clone)]
pub struct Range {
    pub from: Option<i64>,
    pub to: Option<i64>,
    /// DA-04:基准偏移 + 可选切换点日程(跨夏令时区间的日界与小时桶靠它对齐)。
    pub tz: usage_spec::TzRules,
}

impl Range {
    pub fn as_tuple(&self) -> (Option<i64>, Option<i64>, usage_spec::TzRules) {
        (self.from, self.to, self.tz.clone())
    }
}

/// 区间入参解析单点(`from`/`to` 必须是 UTC epoch 整数秒;非法 → 400
/// `invalid_usage_range` —— YMD 串退役后没有静默降级路径)。
pub fn parse_epoch_bound(v: &Option<String>) -> Result<Option<i64>, GatewayError> {
    v.as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| {
            s.parse::<i64>().map_err(|_| {
                GatewayError::bad_request("from/to must be UTC epoch seconds")
                    .with_code("invalid_usage_range")
            })
        })
        .transpose()
}

/// 校验并归一报表区间(SELENIUM_V1 D6/V178):非整数界 / from > to /
/// 区间超 `max_range_days` 天 → 400 `invalid_usage_range`。
/// `default_days = Some(n)`:缺省区间 = 偏移后时区的近 n 天(含今天,右界 =
/// 明日零点,排他 —— 与旧 YMD 折算语义逐秒等价);
/// `default_days = None`(汇总口径,D9):缺省 = 全期(行为不变)。
pub fn normalize_range(
    from_raw: &Option<String>,
    to_raw: &Option<String>,
    tz_offset_minutes: Option<i32>,
    tz_transitions: Option<&str>,
    default_days: Option<i64>,
    max_range_days: i64,
) -> Result<Range, GatewayError> {
    let tz = validate_tz(tz_offset_minutes, tz_transitions)?;
    normalize_range_values(
        parse_epoch_bound(from_raw)?,
        parse_epoch_bound(to_raw)?,
        tz,
        default_days,
        max_range_days,
    )
}

/// 同上,但输入已是 epoch(`admin_open_range` 的有界全期腿直接走这里)。
pub fn normalize_range_values(
    from: Option<i64>,
    to: Option<i64>,
    tz: usage_spec::TzRules,
    default_days: Option<i64>,
    max_range_days: i64,
) -> Result<Range, GatewayError> {
    if let (Some(f), Some(t)) = (from, to) {
        if t < f {
            return Err(
                GatewayError::bad_request("to must be >= from").with_code("invalid_usage_range")
            );
        }
    }
    // 「本地今日零点」:挂钟折算一次(基准偏移;切换点日程只为被查询区间服务)。
    let now = crate::db::now_epoch().epoch();
    let today_start = {
        let off = tz.base() * 60;
        (now + off).div_euclid(hermes_core_primitives::time::DAY_SECS)
            * hermes_core_primitives::time::DAY_SECS
            - off
    };
    let mut from = from;
    let mut to = to;
    if let Some(days) = default_days {
        let days = days.max(1);
        match (from, to) {
            (None, None) => {
                from = Some(today_start - (days - 1) * hermes_core_primitives::time::DAY_SECS);
                to = Some(today_start + hermes_core_primitives::time::DAY_SECS);
            }
            (Some(f), None) => to = Some(f + days * hermes_core_primitives::time::DAY_SECS),
            (None, Some(t)) => from = Some(t - days * hermes_core_primitives::time::DAY_SECS),
            _ => {}
        }
    }
    let span = match (from, to) {
        (Some(f), Some(t)) => t - f,
        (Some(f), None) => (now - f).max(0),
        (None, Some(t)) => (t - now).max(0),
        (None, None) => 0,
    };
    if span > max_range_days * hermes_core_primitives::time::DAY_SECS {
        return Err(GatewayError::bad_request(&format!(
            "date range must not exceed {max_range_days} days"
        ))
        .with_code("invalid_usage_range"));
    }
    Ok(Range { from, to, tz })
}

/// WO-153 令①:序列**桶数预算**(读面防御半区)。
///
/// 细粒度 × 长区间会把响应铺成上万单元(JSON 构造与传输都被区间放大),而这类
/// 请求可以匿名打(公开榜)。超预算 **fail-closed 400**,不静默降采样 ——
/// 降采样等于横轴单位说谎(V227 同律)。
pub const MAX_SERIES_BUCKETS: i64 = 1500;

pub fn ensure_bucket_budget(
    from: Option<i64>,
    to: Option<i64>,
    bucket_secs: i64,
    now: i64,
) -> Result<(), GatewayError> {
    let (f, t) = match (from, to) {
        (Some(f), Some(t)) => (f, t),
        (Some(f), None) => (f, now),
        (None, Some(t)) => (t - bucket_secs, t),
        (None, None) => return Ok(()),
    };
    let buckets = (t - f).max(0) / bucket_secs.max(1) + 1;
    if buckets > MAX_SERIES_BUCKETS {
        return Err(GatewayError::bad_request(&format!(
            "too many buckets ({buckets} > {MAX_SERIES_BUCKETS}); shorten the range or coarsen the granularity"
        ))
        .with_code("invalid_usage_range"));
    }
    Ok(())
}

/// 管理端「不设日期」的**有界全期**(STRATUM_V1 D2,业主要求②)。
///
/// 台账/汇总轨天然接受无界(range=None);但日桶与趋势轨必须先有界才能出桶。
/// 这里把「无日期」解析成 `[最早有数据日本地零点, 明日本地零点)`(epoch,排他),
/// 并以 `usage_max_range_days` 作左界保护(与显式跨度的同一把尺)。
pub async fn admin_open_range(
    pool: &sqlx::SqlitePool,
    from_raw: &Option<String>,
    to_raw: &Option<String>,
    tz: &usage_spec::TzRules,
) -> Result<(Option<i64>, Option<i64>), GatewayError> {
    let given = |v: &Option<String>| !v.as_deref().map(str::trim).unwrap_or_default().is_empty();
    if given(from_raw) || given(to_raw) {
        return Ok((parse_epoch_bound(from_raw)?, parse_epoch_bound(to_raw)?));
    }
    let Some(oldest) = usage_spec::UsageSpec::oldest_bucket_epoch(pool).await? else {
        // 空库:无桶可出,保持「不设日期」语义(结果集为空即正确)
        return Ok((None, None));
    };
    let max_days = crate::db::settings::usage_max_range_days(pool).await?;
    let now = crate::db::now_epoch().epoch();
    let off_now = tz.base() * 60;
    let today_start = (now + off_now).div_euclid(hermes_core_primitives::time::DAY_SECS)
        * hermes_core_primitives::time::DAY_SECS
        - off_now;
    // 最早有数据那一侧在历史里 ⇒ 吃日程当时生效的偏移(DA-04)
    let off_oldest = tz.offset_at(oldest) * 60;
    let oldest_day_start = (oldest + off_oldest).div_euclid(hermes_core_primitives::time::DAY_SECS)
        * hermes_core_primitives::time::DAY_SECS
        - off_oldest;
    let floor = today_start - (max_days.saturating_sub(1)) * hermes_core_primitives::time::DAY_SECS;
    Ok((
        Some(oldest_day_start.max(floor)),
        Some(today_start + hermes_core_primitives::time::DAY_SECS),
    ))
}

/// 解析粒度参数(缺省 day;非法值 400)。
pub fn granularity_of(q: &RangeQuery) -> Result<&'static str, GatewayError> {
    match q.granularity.as_deref() {
        None | Some("day") => Ok("day"),
        Some("hour") => Ok("hour"),
        Some(_) => Err(GatewayError::bad_request(
            "granularity must be 'day' or 'hour'",
        )),
    }
}

/// 粒度入参 → 桶宽(秒)。与 series SQL 的整除同源(日 = DAY_SECS / 小时 = 3600);
/// 非法值由 [`granularity_of`] 先行拒绝,这里只做「宽/细」二选。
pub fn granularity_bucket_secs(raw: &Option<String>) -> i64 {
    match raw.as_deref() {
        Some("hour") => 3600,
        _ => hermes_core_primitives::time::DAY_SECS,
    }
}

fn point_json(r: usage_spec::UsagePoint) -> Value {
    // UNTRITRIUM 批4(业主令⑪):三枚扣除量随率并列出参(用户面由
    // strip_responsibility_keys 递归剥离 —— 同一结构服务两面)。
    json!({
        "date": r.bucket,
        "calls": r.calls,
        "prompt_tokens": r.prompt_tokens,
        "completion_tokens": r.completion_tokens,
        "total_tokens": r.total_tokens,
        "cached_tokens": r.cached_tokens,
        "success_count": r.success_count,
        "error_count": r.error_count,
        "client_failure_count": r.client_failure_count,
        "protection_rejected_calls": r.protection_rejected_calls,
        "billing_error_calls": r.billing_error_calls,
        "success_rate": r.success_rate,
        "cost": r.cost,
    })
}

/// 日粒度载荷(APOGEE_V1 D2.3 终态):points 族统一信封
/// `{object, granularity, points, total}` —— `data` + 区间合计旧信封物理退役
/// (区间合计职责归 summary;GRANITE_V1 D3 成功率一等指标由 point_json 承载)。
/// 与 timeseries 同径经 [`series_payload`]:空桶补零语义两族一致。
pub fn daily_payload(rows: Vec<usage_spec::UsagePoint>, range: &Range) -> Value {
    series_payload(rows, range, "day")
}

/// 生成区间内期望的本地桶序列(空桶补零,时间轴连续)。
/// day:`YYYY-MM-DD`;hour:偏移后本地时 RFC3339 `YYYY-MM-DDTHH:00:00±HH:MM`
/// (UTC_UI_V1 W4:与聚合桶同格式,前端 new Date() 可正确转本地)。
/// SELENIUM_V1 D6/V178:区间界 = epoch(`to` 排他),按**墙钟**逐桶枚举 ——
/// DA-04:每桶后缀各算各的(一枚后缀套整段 ⇒ 跨夏令时区间里切换点之后的
/// 期望桶与聚合桶 `format_bucket` 对不上,零填充轨丢点)。
/// 缺侧(None)= 全期口径,零填充无意义 → 空表。
pub fn expected_buckets(range: &Range, granularity: &str) -> Vec<String> {
    let (Some(from), Some(to)) = (range.from, range.to) else {
        return Vec::new();
    };
    let tz = &range.tz;
    let (step, grain) = if granularity == "hour" {
        (3_600, Grain::Hour)
    } else {
        (hermes_core_primitives::time::DAY_SECS, Grain::Day)
    };
    // 首桶 = 区间起点所在**本地墙钟**桶(定点解:墙钟本身参与偏移判定)
    let off0 = tz.offset_for_local(from) * 60;
    let mut wall = (from + off0).div_euclid(step) * step;
    let mut out = Vec::new();
    loop {
        let epoch = wall - tz.offset_for_local(wall) * 60;
        if epoch >= to {
            break;
        }
        out.push(format_bucket(wall.div_euclid(step), grain, tz));
        wall += step;
    }
    out
}

/// 时间序列载荷:按期望桶零填充后输出(PORTAL_V1 §8.1)。
pub fn series_payload(
    rows: Vec<usage_spec::UsagePoint>,
    range: &Range,
    granularity: &str,
) -> Value {
    use std::collections::HashMap;
    // WO-147 D-T6:行按值入 Map(消旧 `iter().cloned()` 的整点全量克隆 ——
    // 行自 SQL 物化后即归此唯一搬运;bucket 键串仍需克隆作键)。
    let mut by_bucket: HashMap<String, usage_spec::UsagePoint> =
        rows.into_iter().map(|p| (p.bucket.clone(), p)).collect();
    let points: Vec<Value> = expected_buckets(range, granularity)
        .into_iter()
        .map(|bucket| match by_bucket.remove(&bucket) {
            Some(p) => {
                let mut v = point_json(p);
                if granularity == "hour" {
                    // WO-147 D-T6:date 值 move 改名为 datetime(消旧 clone)。
                    if let Some(obj) = v.as_object_mut() {
                        if let Some(d) = obj.remove("date") {
                            obj.insert("datetime".to_string(), d);
                        }
                    }
                }
                v
            }
            None => {
                // UNTRITRIUM 批4:空桶 = 没量 ⇒ success_rate null(ZENITH D3 补 0.0 退役);
                // 扣除量 = 0(无流量自然无扣除),形状与 point_json 同构。
                if granularity == "hour" {
                    json!({ "datetime": bucket, "calls": 0, "prompt_tokens": 0,
                            "completion_tokens": 0, "total_tokens": 0, "cached_tokens": 0,
                            "success_count": 0, "error_count": 0, "client_failure_count": 0,
                            "protection_rejected_calls": 0, "billing_error_calls": 0,
                            "success_rate": null,
                            "cost": 0.0 })
                } else {
                    json!({ "date": bucket, "calls": 0, "prompt_tokens": 0,
                            "completion_tokens": 0, "total_tokens": 0, "cached_tokens": 0,
                            "success_count": 0, "error_count": 0, "client_failure_count": 0,
                            "protection_rejected_calls": 0, "billing_error_calls": 0,
                            "success_rate": null,
                            "cost": 0.0 })
                }
            }
        })
        .collect();
    let total = points.len();
    json!({ "object": "list", "granularity": granularity, "points": points, "total": total })
}

/// 分组趋势的「其它/未归因」哨兵(与前端 `OTHER_MODELS_KEY` 同值)。
/// rollup `virtual_model_id=0`(未归因/模型已删)的 LEFT JOIN NULL、空串与
/// 字面 `other`/`unknown` 一律归入本键 —— 线上不再出现空 label。
pub const GROUPED_MODEL_OTHER: &str = "__other_models__";

/// 分组趋势直出的真实模型上限(其余并入「其它」;前端只呈现 Top5+其它)。
pub const MAX_GROUPED_MODELS: usize = 64;

/// 桶×模型点数硬顶:模型上限按桶数反比收敛,但至少保留 Top5+其它六条线
/// (桶数本身由 `ensure_bucket_budget` 在 handler 侧 fail-closed 收敛)。
pub const MAX_GROUPED_POINTS: usize = 12_000;

/// 模型名 → 稳定分组键(空/NULL/哨兵别名 → 其它;其余去首尾空白)。
fn grouped_model_key(name: Option<&str>) -> &str {
    let Some(name) = name.map(str::trim).filter(|s| !s.is_empty()) else {
        return GROUPED_MODEL_OTHER;
    };
    if name.eq_ignore_ascii_case("other")
        || name.eq_ignore_ascii_case("unknown")
        || name.eq_ignore_ascii_case(GROUPED_MODEL_OTHER)
    {
        GROUPED_MODEL_OTHER
    } else {
        name
    }
}

/// 趋势分组维闭集(当前仅 `model`):越集一律 400,与 summary 的
/// `invalid_usage_group_by` 同码 —— 静默忽略分组参数 = 图表伪装单值轨。
pub fn timeseries_group_by(raw: Option<&str>) -> Result<Option<&str>, GatewayError> {
    match raw {
        None => Ok(None),
        Some("model") => Ok(Some("model")),
        Some(_) => {
            Err(GatewayError::bad_request("group_by must be model")
                .with_code("invalid_usage_group_by"))
        }
    }
}

/// WO-141 令⑨:按模型分组的时序载荷(`group_by=model`,趋势图 Top5+其它单源)。
/// 点位 = 期望桶 × 直出模型键(缺失 (桶,模型) 补零,时间轴与单值轨同律连续);
/// 真实模型按窗口 Token 总量降序、哨兵恒末位;超出 [`MAX_GROUPED_MODELS`] 的
/// 模型与空/NULL 归因同入 [`GROUPED_MODEL_OTHER`]。`total` = 点位**行数**
/// (桶×模型),不是度量合计。
pub fn series_payload_grouped(
    cells: Vec<usage_spec::SeriesCell>,
    range: &Range,
    granularity: &str,
) -> Value {
    let grain = if granularity == "hour" {
        Grain::Hour
    } else {
        Grain::Day
    };
    // ① 规范化模型键(空/哨兵别名 → 其它)后按 Token 总量排序(同量按名升序)
    let mut totals: std::collections::HashMap<&str, i64> = std::collections::HashMap::new();
    for c in &cells {
        *totals
            .entry(grouped_model_key(c.name.as_deref()))
            .or_insert(0) += c.total_tokens;
    }
    let mut ranked: Vec<&str> = totals.keys().copied().collect();
    ranked.sort_by(|a, b| totals[*b].cmp(&totals[*a]).then_with(|| a.cmp(b)));

    // ② 模型上限:预算按桶数反比收敛 ⇒ Top N 真实模型 + 「其它」共至多 N+1 条线
    let buckets = expected_buckets(range, granularity);
    let real_cap = (MAX_GROUPED_POINTS / buckets.len().max(1))
        .saturating_sub(1)
        .clamp(5, MAX_GROUPED_MODELS);
    let real: Vec<&str> = ranked
        .iter()
        .copied()
        .filter(|m| *m != GROUPED_MODEL_OTHER)
        .collect();
    let top: Vec<&str> = real.iter().copied().take(real_cap).collect();
    let has_other = real.len() > top.len() || ranked.contains(&GROUPED_MODEL_OTHER);
    let keys: Vec<&str> = top
        .iter()
        .copied()
        .chain(has_other.then_some(GROUPED_MODEL_OTHER))
        .collect();

    // ③ (桶,键) 聚合:未入 Top 的真实模型与空名/哨兵同归「其它」
    let mut sums: std::collections::HashMap<(String, &str), (i64, i64)> =
        std::collections::HashMap::new();
    for c in &cells {
        let name = grouped_model_key(c.name.as_deref());
        let key = if top.contains(&name) {
            name
        } else {
            GROUPED_MODEL_OTHER
        };
        let e = sums
            .entry((format_bucket(c.bucket_idx, grain, &range.tz), key))
            .or_default();
        e.0 += c.calls;
        e.1 += c.total_tokens;
    }

    // ④ 期望桶 × 键零填充(显式列面:day 只出 `date` / hour 只出 `datetime`)
    let mut points: Vec<Value> = Vec::with_capacity(buckets.len() * keys.len());
    for bucket in &buckets {
        for m in &keys {
            let (calls, total_tokens) = sums.get(&(bucket.clone(), *m)).copied().unwrap_or((0, 0));
            points.push(if granularity == "hour" {
                json!({ "datetime": bucket, "model": m, "calls": calls, "total_tokens": total_tokens })
            } else {
                json!({ "date": bucket, "model": m, "calls": calls, "total_tokens": total_tokens })
            });
        }
    }
    let total = points.len();
    json!({
        "object": "list",
        "granularity": granularity,
        "group_by": "model",
        "models": keys,
        "points": points,
        "total": total,
    })
}
