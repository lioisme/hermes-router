//! 公开排行榜口径与信封(TECHNETIUM_V1 D1 立面 + YTTRIUM_V1 D2/D3 重构;
//! XENON_V1 V251/V252 语义分维与榜头总量;NEODYMIUM_V1 ADR-ND-2 迁址
//! D-16 —— **口径属事实不属呈现**:名次、两级 share/bucket_share、榜级
//! 区间全量与补零桶集全部服务端直出,呈现层零自算)。
//!
//! 本模块是**纯函数层**(契约测试直打,零 HTTP):端点面(总闸/节流/
//! 区间入参解析/JSON 组装)住网关 `api::analytics`,按三维调
//! [`ranking_envelope`] 组装一次请求的三榜信封。

use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};

use crate::spec::{GroupDim, GroupUsersRow, SeriesCell, TzRules};

/// 榜长(事实口径,单点声明并随出参回显;禁呈现层传参 —— VU-03/V223)。
pub const RANK_TOP: usize = 5;

/// 名次/占比口径闭集(YTTRIUM_V1 D3;calls = 请求量,tokens = Token 用量;
/// UNBIHEXIUM_V1 D4/业主令⑤:users = **去重使用人数** —— 模型/模型厂商/客户端
/// 各维的窗口去重 `COUNT(DISTINCT user_id)`,桶内 = 该桶去重人数)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RankMetric {
    Calls,
    Tokens,
    Users,
}

impl RankMetric {
    pub fn parse(s: Option<&str>) -> Option<Self> {
        match s {
            None | Some("calls") => Some(Self::Calls),
            Some("tokens") => Some(Self::Tokens),
            Some("users") => Some(Self::Users),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Calls => "calls",
            Self::Tokens => "tokens",
            Self::Users => "users",
        }
    }
}

/// 榜行展示名投影(单一实现,两信封共用)。WO-152 令①:客户端/厂商维组键
/// 已是**识别管理条目键**(读取期映射,统计按条目合并),名称/图标/颜色直接
/// 按键投影(名称 = 壳,改名只换壳不分裂历史);未登记键(哨兵)回原键,由
/// 哨兵过滤并入「其它」。其余维 = 查询名(服务端权威,零前端词典)。
fn projected_name(dim: GroupDim, key: &str, fallback: Option<&str>) -> Option<String> {
    match dim {
        GroupDim::ModelVendor => crate::vendor_registry::name_of(key)
            .map(|n| n.display_name)
            .or_else(|| fallback.map(str::to_string))
            .or_else(|| Some(key.to_string())),
        GroupDim::Client => crate::client_registry::name_of(key)
            .map(|n| n.display_name)
            .or_else(|| fallback.map(str::to_string))
            .or_else(|| Some(key.to_string())),
        _ => fallback.map(str::to_string),
    }
}

/// 模型维行级 `vendor_key` 呈现投影(OPAL_V1 D9;榜色按厂商,模型/厂商两维柱色
/// 同吃这枚键;厂商维键即 key,客户端维无此投影)。
/// UNQUADQUADIUM 令②:改走识别管理注册表快照(单源;原编译期常量分类退役)
/// —— 非名单内模型一律 `other`,与落账键面同源。
fn projected_vendor_key(dim: GroupDim, key: &str) -> Option<String> {
    match dim {
        GroupDim::Model => Some(crate::vendor_registry::classify(key).to_string()),
        _ => None,
    }
}

/// 客户端维行级展示色(OPAL_V1 D11:白名单条目 `color`,管理可改;None →
/// 前端落 `deriveColorOf(key)`)。WO-152 令①:键 = 识别条目键,颜色按键直取。
fn projected_client_color(dim: GroupDim, key: &str) -> Option<String> {
    match dim {
        GroupDim::Client => crate::client_registry::name_of(key).and_then(|n| n.color),
        _ => None,
    }
}

/// WO-152 令①:行级 `icon_key` = 识别条目键本身(前端图标池按键取图标 ——
/// 名称是壳,图标同律;哨兵/空 = None,前端落默认图标)。
fn projected_icon_key(dim: GroupDim, key: &str) -> Option<String> {
    match dim {
        GroupDim::Client | GroupDim::ModelVendor => {
            (!SENTINEL_KEYS.contains(&key)).then(|| key.to_string())
        }
        _ => None,
    }
}

/// 哨兵键集(TOPAZ_V1 D7 / NICKEL_V1 D2 / V333):末位兜底段恒不入前五 ——
/// `other`(未收录)/ `unknown`(无锚)/ 空键一律剔出后并入 `rest`。
const SENTINEL_KEYS: [&str; 3] = ["other", "unknown", ""];

/// 期望桶集(基准偏移折算)∪ 实得桶 —— 并集保证 DST 边缘 ±1 桶的实测数据
/// 永不被丢;`to` 排他(末桶取 `to-1`)。
fn bucket_union(
    gran: SeriesGranularity,
    tz: &TzRules,
    from: Option<i64>,
    to: Option<i64>,
    merged_keys: impl Iterator<Item = i64>,
) -> BTreeSet<i64> {
    let mut buckets: BTreeSet<i64> = BTreeSet::new();
    let off = tz.base() * 60;
    if let (Some(f), Some(t)) = (from, to) {
        let div = gran.bucket_div();
        let b0 = (f + off).div_euclid(div);
        let b1 = (t - 1 + off).div_euclid(div);
        for idx in b0..=b1 {
            buckets.insert(gran.bucket_of(idx));
        }
    }
    for b in merged_keys {
        buckets.insert(b);
    }
    buckets
}

/// series 粒度档(MOLYBDENUM_V1 D15 立面;YTTRIUM_V1 D3 扩 hour —— 业主令⑤
/// 「今天/近 24 小时」档)。≠ 统计门面 `Grain`(hour|day)—— 这是**公开呈现档**:
/// 周/月不落 SQL,而在日桶索引(偏移后民用日序数)上做整数归并;hour 在秒级
/// 序数上整除 3600 —— 全部天然跨夏令时正确,SQL 零 `strftime`(V2/AP4 不破,R13 不破)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeriesGranularity {
    Hour,
    Day,
    Week,
    Month,
}

impl SeriesGranularity {
    pub fn parse(s: Option<&str>) -> Option<Self> {
        match s {
            None | Some("day") => Some(Self::Day),
            Some("hour") => Some(Self::Hour),
            Some("week") => Some(Self::Week),
            Some("month") => Some(Self::Month),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Hour => "hour",
            Self::Day => "day",
            Self::Week => "week",
            Self::Month => "month",
        }
    }

    /// SQL 桶除数:hour = 秒级小时序数,其余 = 偏移后民用日序数
    /// (`grouped_series` 的 `bucket_div`;周/月归并仍以日序数为输入)。
    pub fn bucket_div(self) -> i64 {
        match self {
            Self::Hour => 3_600,
            Self::Day | Self::Week | Self::Month => hermes_core_primitives::time::DAY_SECS,
        }
    }

    /// 民用日序数 → 桶序数:hour/day 恒等;周 = 周一锚定(1970-01-01 = 周四 ⇒
    /// `(idx+3) mod 7`),月 = 该日所在月的月首日(chrono 全 UTC civil 运算)。
    pub fn bucket_of(self, day_idx: i64) -> i64 {
        use chrono::Datelike as _;
        match self {
            Self::Hour | Self::Day => day_idx,
            Self::Week => day_idx - (day_idx + 3).rem_euclid(7),
            Self::Month => {
                let date = chrono::DateTime::from_timestamp(
                    day_idx * hermes_core_primitives::time::DAY_SECS,
                    0,
                )
                .map(|dt| dt.date_naive())
                .unwrap_or_default();
                let first = chrono::NaiveDate::from_ymd_opt(date.year(), date.month(), 1)
                    .unwrap_or_default();
                // CURIUM D9(CU-24):serving 面禁 panic —— 1970-01-01 是 chrono 常量,
                // 用 from_timestamp 域内不可能 None 的显式路径替代 unwrap。
                first
                    .signed_duration_since(
                        chrono::NaiveDate::from_ymd_opt(1970, 1, 1).unwrap_or_default(),
                    )
                    .num_days()
            }
        }
    }

    /// 桶序数 → 标签(民用日期串):hour = `MM-DD HH:00`,day/week = `YYYY-MM-DD`,
    /// month = `YYYY-MM`(轴上紧凑词表归前端 `formatAxis*` 单源,这里是权威串)。
    pub fn label_of(self, bucket_idx: i64) -> String {
        match self {
            Self::Hour => chrono::DateTime::from_timestamp(bucket_idx * 3_600, 0)
                .map(|dt| dt.format("%m-%d %H:00").to_string())
                .unwrap_or_default(),
            Self::Day | Self::Week | Self::Month => chrono::DateTime::from_timestamp(
                bucket_idx * hermes_core_primitives::time::DAY_SECS,
                0,
            )
            .map(|dt| {
                let d = dt.date_naive();
                match self {
                    Self::Month => d.format("%Y-%m").to_string(),
                    _ => d.format("%Y-%m-%d").to_string(),
                }
            })
            .unwrap_or_default(),
        }
    }
}

/// 归并后的组(跨桶同键;首见名 = 展示名,键 = 稳定标识)。
#[derive(Debug, Clone)]
struct Group {
    name: Option<String>,
    calls: i64,
    total_tokens: i64,
}

/// 归并 + top-N + 两级占比 + 补零 → 单维榜信封(纯函数:契约测试直打这一层,零 HTTP)。
///
/// YTTRIUM_V1 D3:占比与名次口径随 [`RankMetric`] 切换(分母 = 该口径的区间/桶
/// 全量;两枚原始值恒并出 —— 换口径不需要重新请求);模型厂商/客户端维的行名 =
/// 识别注册表对事实键(vendor_model_id / UA)实时匹配的展示名(WO-150 T4;
/// `other`/`unknown` 哨兵键原样下发,由前端 i18n 投影,与 `clientLabelOf` 同律)。
///
/// 补零桶集 = 期望桶(基准偏移折算)∪ 实得桶 —— 并集保证 DST 边缘 ±1 桶的
/// 实测数据**永不被丢**;`to` 排他(末桶取 `to-1`)。占比表达式唯一住址 =
/// 本函数两处(`share` / `bucket_share`),前端零自算(V219/GE-08 同律)。
pub fn ranking_envelope(
    dim: GroupDim,
    gran: SeriesGranularity,
    metric: RankMetric,
    tz: &TzRules,
    from: Option<i64>,
    to: Option<i64>,
    cells: &[SeriesCell],
) -> Value {
    // 榜行展示名投影 = 共享自由函数(两信封单一实现)
    let display_name = |key: &str, fallback: Option<&str>| -> Option<String> {
        projected_name(dim, key, fallback)
    };
    // OPAL_V1 D9(第四十三次业主后令⑨):模型维每行增 `vendor_key` 呈现投影
    // (= `classify(vm.name)`,不动统计口径)。榜色按厂商:模型/厂商两维的柱色
    // 同吃这枚键(前端 `seriesColorsOf` 单源);厂商维键即 key,客户端维无此投影。
    let resolve_vendor_key = |k: &str| -> Option<String> { projected_vendor_key(dim, k) };
    // OPAL_V1 D11:客户端维行级展示色(白名单条目 `color`,管理可改;None →
    // 前端落 `deriveColorOf(key)`,与 D8/D9 单源同律)。
    let resolve_client_color = |k: &str| -> Option<String> { projected_client_color(dim, k) };
    // ① 桶 → 目标桶归并(键缺省 = 名缺省 = 空串哨位;空键组 = 「未知」)
    let mut groups: HashMap<String, Group> = HashMap::new();
    let mut merged: HashMap<(i64, String), (i64, i64)> = HashMap::new();
    for c in cells {
        let k = c.key.clone().or_else(|| c.name.clone()).unwrap_or_default();
        let g = groups.entry(k.clone()).or_insert_with(|| Group {
            name: display_name(&k, c.name.as_deref()),
            calls: 0,
            total_tokens: 0,
        });
        g.calls += c.calls;
        g.total_tokens += c.total_tokens;
        let e = merged
            .entry((gran.bucket_of(c.bucket_idx), k.clone()))
            .or_default();
        e.0 += c.calls;
        e.1 += c.total_tokens;
    }
    // ② 区间名次(口径值降序,名序为次键;`groups` 无序 ⇒ 次键保证可重现)
    //    Users 口径不由本信封承载(端点层改投 [`users_ranking_envelope`] ——
    //    去重人数不可跨桶求和);防御臂回落 calls(禁 panic,CU-24)。
    let metric_val = |v: (i64, i64)| match metric {
        RankMetric::Calls | RankMetric::Users => v.0,
        RankMetric::Tokens => v.1,
    };
    let mut ranked: Vec<(String, i64, i64)> = groups
        .iter()
        .map(|(k, g)| (k.clone(), g.calls, g.total_tokens))
        .collect();
    ranked.sort_by(|a, b| {
        metric_val((b.1, b.2))
            .cmp(&metric_val((a.1, a.2)))
            .then_with(|| a.0.cmp(&b.0))
    });
    // TOPAZ_V1 D7(令⑧ / V307)+ NICKEL_V1 D2(令② / V333):**末位兜底段恒不入前五** ——
    // 哨兵集(`other` 未收录 / `unknown` 无锚)与空键一律剔出后并入 `rest`。
    // 两维同规:后端 SQL 已把 `unknown`/空键并入 `other`(usage_spec 单源,V332),
    // 此处再对哨兵集整体设闸 = **防御性第二道**(纯函数直打时同样恒真,契约测试覆盖)。
    // ⇒ 榜面段集 = 前五 + 唯一一枚「其它」,共至多 6 段(业主令②口径)。
    let top: Vec<(String, i64, i64)> = ranked
        .into_iter()
        .filter(|(k, _, _)| !SENTINEL_KEYS.contains(&k.as_str()))
        .take(RANK_TOP)
        .collect();
    // ③ 区间全量与榜行(share 分母 = 区间口径全量;rest = 未入榜合计)
    let window_calls: i64 = groups.values().map(|g| g.calls).sum();
    let window_tokens: i64 = groups.values().map(|g| g.total_tokens).sum();
    let window_total = metric_val((window_calls, window_tokens));
    let top_calls: i64 = top.iter().map(|(_, c, _)| c).sum();
    let top_tokens: i64 = top.iter().map(|(_, _, t)| t).sum();
    let top_total = metric_val((top_calls, top_tokens));
    let share = |v: i64| {
        if window_total > 0 {
            v as f64 / window_total as f64
        } else {
            0.0
        }
    };
    let rank: Vec<Value> = top
        .iter()
        .map(|(k, c, t)| {
            let g = &groups[k];
            let mut row = json!({
                "name": g.name,
                "key": k,
                "calls": c,
                "total_tokens": t,
                "share": share(metric_val((*c, *t))),
            });
            // OPAL_V1 D9:模型维条件注入(非模型维**无此键**,零 wire 噪声)
            if let Some(vk) = resolve_vendor_key(k) {
                row["vendor_key"] = Value::String(vk);
            }
            // OPAL_V1 D11:客户端维条件注入展示色(白名单 `color`;None → 前端落
            // `deriveColorOf`,非客户端维**无此键**)
            if let Some(color) = resolve_client_color(k) {
                row["color"] = Value::String(color);
            }
            // WO-150 T4(业主令①):客户端/厂商维条件注入 icon_key(识别注册表
            // 对事实键实时匹配的规则 slug;名称是壳,图标同律)
            if let Some(ik) = projected_icon_key(dim, k) {
                row["icon_key"] = Value::String(ik);
            }
            row
        })
        .collect();
    // ④ 桶集(期望 ∪ 实得;期望界按粒度基准单位折算 —— hour = 小时序数,
    //    day/week/month = 民用日序数;并集算法单一实现 = `bucket_union`)
    let buckets = bucket_union(gran, tz, from, to, merged.keys().map(|(b, _)| *b));
    // ⑤ 每桶 = top 段(rank 序)+ rest;bucket_share 分母 = 该桶口径全量(Σ ≡ 1.0)
    let mut points = Vec::with_capacity(buckets.len());
    for b in buckets {
        let mut seg_calls = vec![0_i64; top.len()];
        let mut seg_tokens = vec![0_i64; top.len()];
        let mut rest_calls = 0_i64;
        let mut rest_tokens = 0_i64;
        let mut total_calls = 0_i64;
        let mut total_tokens = 0_i64;
        for ((bb, k), (calls, tokens)) in &merged {
            if *bb != b {
                continue;
            }
            total_calls += calls;
            total_tokens += tokens;
            match top.iter().position(|(tk, _, _)| tk == k) {
                Some(i) => {
                    seg_calls[i] += calls;
                    seg_tokens[i] += tokens;
                }
                None => {
                    rest_calls += calls;
                    rest_tokens += tokens;
                }
            }
        }
        let bucket_total = metric_val((total_calls, total_tokens));
        let bshare = |v: i64| {
            if bucket_total > 0 {
                v as f64 / bucket_total as f64
            } else {
                0.0
            }
        };
        let segments: Vec<Value> = top
            .iter()
            .enumerate()
            .map(|(i, (k, _, _))| {
                let g = &groups[k];
                json!({
                    "name": g.name,
                    "key": k,
                    "calls": seg_calls[i],
                    "total_tokens": seg_tokens[i],
                    "bucket_share": bshare(metric_val((seg_calls[i], seg_tokens[i]))),
                })
            })
            .collect();
        points.push(json!({
            "label": gran.label_of(b),
            // OPAL_V1 D10(第四十三次业主后令⑩):桶空 ⇔ 该桶**调用数为 0** ——
            // 与口径 metric **正交**(tokens=0 但有调用 = 有数据,不得标空;
            // 旧判据 `bucket_total == 0` 在 metric=tokens 且零 token 调用时误标空)。
            "empty": total_calls == 0,
            "total_calls": total_calls,
            "total_tokens": total_tokens,
            "segments": segments,
            "rest": {
                "calls": rest_calls,
                "total_tokens": rest_tokens,
                "bucket_share": bshare(metric_val((rest_calls, rest_tokens))),
            },
        }));
    }
    json!({
        "dim": dim.as_str(),
        // XENON_V1 D3/V252(业主第四十次后令⑨「模型榜右上角展示总 Token 用量」):
        // 榜级**区间全量**直出 —— 这两枚量本就在上面算好(share 的分母),此前
        // 只作内部使用;呈现层禁对 buckets 求和自算(V223/V224 口径属事实)。
        "total_calls": window_calls,
        "total_tokens": window_tokens,
        "rank": rank,
        "rest": {
            "calls": window_calls - top_calls,
            "total_tokens": window_tokens - top_tokens,
            "share": 1.0 - share(top_total),
        },
        "buckets": points,
    })
}

/// UNBIHEXIUM_V1 D4(业主令⑤):`metric=users` 榜信封 —— **去重使用人数**口径。
///
/// 与 [`ranking_envelope`] 同形(名次 / 两级占比 / 补零桶集 / 哨兵过滤 / 展示
/// 投影,共享 `projected_*`/`SENTINEL_KEYS`/`bucket_union` 单源),差异只在值
/// 语义:名次与 `share` 分母 = **窗口级去重人数**([`GroupUsersRow`],跨桶去重,
/// 禁由桶级值求和派生 —— 跨桶重复计人);桶内值 = 该桶去重人数
/// ([`SeriesCell::users`]),`bucket_share` 分母 = 该桶各组去重人数之和。
/// `calls`/`total_tokens` 两枚原值恒并出(V223 口径属事实);桶空判据与口径
/// 正交(`total_calls == 0`,OPAL D10)。
pub fn users_ranking_envelope(
    dim: GroupDim,
    gran: SeriesGranularity,
    tz: &TzRules,
    from: Option<i64>,
    to: Option<i64>,
    window: &[GroupUsersRow],
    cells: &[SeriesCell],
) -> Value {
    // ① 桶 → 目标桶归并(键缺省 = 名缺省 = 空串哨位;三元 = calls/tokens/users)
    let mut merged: HashMap<(i64, String), (i64, i64, i64)> = HashMap::new();
    for c in cells {
        let k = c.key.clone().or_else(|| c.name.clone()).unwrap_or_default();
        let e = merged.entry((gran.bucket_of(c.bucket_idx), k)).or_default();
        e.0 += c.calls;
        e.1 += c.total_tokens;
        e.2 += c.users;
    }
    // ② 窗口名次(窗口去重人数降序,键序次键;哨兵集恒不入前五 —— 两道闸同前)
    let mut ranked: Vec<&GroupUsersRow> = window.iter().collect();
    ranked.sort_by(|a, b| b.users.cmp(&a.users).then_with(|| a.key.cmp(&b.key)));
    let top: Vec<&GroupUsersRow> = ranked
        .into_iter()
        .filter(|r| !SENTINEL_KEYS.contains(&r.key.as_deref().unwrap_or("")))
        .take(RANK_TOP)
        .collect();
    // ③ 区间全量与榜行(share 分母 = Σ 各组窗口去重人数;rest = 未入榜合计;
    //    calls/tokens 两枚原值随行并出 —— hasTailOf/tooltip 消费面零分叉)
    let total_users: i64 = window.iter().map(|r| r.users).sum();
    let window_calls: i64 = window.iter().map(|r| r.calls).sum();
    let window_tokens: i64 = window.iter().map(|r| r.total_tokens).sum();
    let top_users: i64 = top.iter().map(|r| r.users).sum();
    let top_calls: i64 = top.iter().map(|r| r.calls).sum();
    let top_tokens: i64 = top.iter().map(|r| r.total_tokens).sum();
    let share = |v: i64| {
        if total_users > 0 {
            v as f64 / total_users as f64
        } else {
            0.0
        }
    };
    let rank: Vec<Value> = top
        .iter()
        .map(|r| {
            let k = r.key.as_deref().unwrap_or("");
            let mut row = json!({
                "name": projected_name(dim, k, r.name.as_deref()),
                "key": r.key,
                "calls": r.calls,
                "total_tokens": r.total_tokens,
                "users": r.users,
                "share": share(r.users),
            });
            if let Some(vk) = projected_vendor_key(dim, k) {
                row["vendor_key"] = Value::String(vk);
            }
            if let Some(ik) = projected_icon_key(dim, k) {
                row["icon_key"] = Value::String(ik);
            }
            if let Some(color) = projected_client_color(dim, k) {
                row["color"] = Value::String(color);
            }
            row
        })
        .collect();
    // ④ 桶集(期望 ∪ 实得;单一实现 = `bucket_union`)
    let buckets = bucket_union(gran, tz, from, to, merged.keys().map(|(b, _)| *b));
    // ⑤ 每桶 = top 段(rank 序)+ rest;bucket_share 分母 = 该桶各组去重人数之和;
    //    calls/tokens 原值逐桶并出(桶空判据与呈现面同源,零前端自算)
    let mut points = Vec::with_capacity(buckets.len());
    for b in buckets {
        let mut seg_users = vec![0_i64; top.len()];
        let mut seg_calls = vec![0_i64; top.len()];
        let mut seg_tokens = vec![0_i64; top.len()];
        let mut rest_users = 0_i64;
        let mut rest_calls = 0_i64;
        let mut rest_tokens = 0_i64;
        let mut total_calls = 0_i64;
        let mut total_users = 0_i64;
        for ((bb, k), (calls, tokens, users)) in &merged {
            if *bb != b {
                continue;
            }
            total_calls += calls;
            total_users += users;
            match top.iter().position(|r| r.key.as_deref().unwrap_or("") == k) {
                Some(i) => {
                    seg_users[i] += users;
                    seg_calls[i] += calls;
                    seg_tokens[i] += tokens;
                }
                None => {
                    rest_users += users;
                    rest_calls += calls;
                    rest_tokens += tokens;
                }
            }
        }
        let bshare = |v: i64| {
            if total_users > 0 {
                v as f64 / total_users as f64
            } else {
                0.0
            }
        };
        let segments: Vec<Value> = top
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let k = r.key.as_deref().unwrap_or("");
                json!({
                    "name": projected_name(dim, k, r.name.as_deref()),
                    "key": r.key,
                    "calls": seg_calls[i],
                    "total_tokens": seg_tokens[i],
                    "users": seg_users[i],
                    "bucket_share": bshare(seg_users[i]),
                })
            })
            .collect();
        points.push(json!({
            "label": gran.label_of(b),
            // 桶空 ⇔ 该桶调用数为 0(与口径 metric 正交,OPAL D10 同律)
            "empty": total_calls == 0,
            "total_calls": total_calls,
            "total_users": total_users,
            "segments": segments,
            "rest": {
                "calls": rest_calls,
                "total_tokens": rest_tokens,
                "users": rest_users,
                "bucket_share": bshare(rest_users),
            },
        }));
    }
    json!({
        "dim": dim.as_str(),
        "total_calls": window_calls,
        "total_tokens": window_tokens,
        "total_users": total_users,
        "rank": rank,
        "rest": {
            "calls": window_calls - top_calls,
            "total_tokens": window_tokens - top_tokens,
            "users": total_users - top_users,
            "share": 1.0 - share(top_users),
        },
        "buckets": points,
    })
}

#[cfg(test)]
mod tests {
    use super::{ranking_envelope, users_ranking_envelope, RankMetric, SeriesGranularity};
    use crate::spec::{GroupDim, GroupUsersRow, SeriesCell};
    use chrono::NaiveDate;

    /// 民用日 → 日序数(与 SQL `(ts + off*60)/86400` 同尺的 UTC 民用日)。
    fn day(y: i32, m: u32, d: u32) -> i64 {
        NaiveDate::from_ymd_opt(y, m, d)
            .expect("valid date")
            .signed_duration_since(NaiveDate::from_ymd_opt(1970, 1, 1).expect("epoch"))
            .num_days()
    }

    /// 日序数 → `YYYY-MM-DD`(仅用于把桶读回成人能核对的串)。
    fn label(gran: SeriesGranularity, bucket: i64) -> String {
        gran.label_of(bucket)
    }

    #[test]
    fn week_buckets_anchor_on_monday_across_year_boundary() {
        // 2025-12-29 = 周一,2026-01-04 = 周日 ⇒ 同一周桶(跨年不得裂成两桶)
        let mon = day(2025, 12, 29);
        for offset in 0..7 {
            assert_eq!(
                SeriesGranularity::Week.bucket_of(mon + offset),
                mon,
                "周内第 {offset} 天应归同一周桶"
            );
        }
        assert_eq!(label(SeriesGranularity::Week, mon), "2025-12-29");
        // 次日 = 2026-01-05(周一)= 新桶
        assert_eq!(
            SeriesGranularity::Week.bucket_of(day(2026, 1, 5)),
            day(2026, 1, 5)
        );
    }

    #[test]
    fn month_buckets_use_civil_first_of_month_including_leap_day() {
        // 闰日必须与 2 月同日桶(chrono civil 运算,非 30.44 天近似)
        let feb29 = day(2024, 2, 29);
        assert_eq!(SeriesGranularity::Month.bucket_of(feb29), day(2024, 2, 1));
        assert_eq!(label(SeriesGranularity::Month, feb29), "2024-02");
        assert_eq!(
            SeriesGranularity::Month.bucket_of(day(2024, 3, 1)),
            day(2024, 3, 1)
        );
        assert_eq!(label(SeriesGranularity::Month, day(2024, 3, 1)), "2024-03");
        // 2 月天数 = 29 ⇒ 2/1 与 3/1 相邻月桶且互不吞并
        assert_eq!(
            SeriesGranularity::Month.bucket_of(day(2024, 2, 1)) + 29,
            SeriesGranularity::Month.bucket_of(day(2024, 3, 1))
        );
        // 非闰年同位 ⇒ 28 天
        assert_eq!(
            SeriesGranularity::Month.bucket_of(day(2025, 2, 1)) + 28,
            SeriesGranularity::Month.bucket_of(day(2025, 3, 1))
        );
    }

    #[test]
    fn day_granularity_is_identity_and_labels_are_civil() {
        let d = day(2026, 3, 5);
        assert_eq!(SeriesGranularity::Day.bucket_of(d), d);
        assert_eq!(label(SeriesGranularity::Day, d), "2026-03-05");
        // 年份字段由桶派生而非写死(跨年 12-31 → 01-01 各归其位)
        assert_eq!(
            label(SeriesGranularity::Day, day(2025, 12, 31)),
            "2025-12-31"
        );
        assert_eq!(label(SeriesGranularity::Day, day(2026, 1, 1)), "2026-01-01");
    }

    /// YTTRIUM_V1 D3:hour 档 = 秒级小时序数恒等 + 权威标签民用化。
    #[test]
    fn hour_granularity_is_identity_on_hour_ordinals() {
        let h = day(2026, 3, 5) * 24 + 9;
        assert_eq!(SeriesGranularity::Hour.bucket_of(h), h);
        assert_eq!(SeriesGranularity::Hour.bucket_div(), 3_600);
        assert_eq!(
            SeriesGranularity::Day.bucket_div(),
            hermes_core_primitives::time::DAY_SECS
        );
        assert_eq!(label(SeriesGranularity::Hour, h), "03-05 09:00");
        // 午夜桶与 23 点桶相邻不吞并(24 桶/天 = 「今天/24h」档的柱数)
        assert_eq!(
            SeriesGranularity::Hour.bucket_of(h) + 1,
            SeriesGranularity::Hour.bucket_of(h + 1)
        );
    }

    /// YTTRIUM_V1 D3:名次/占比口径随 metric 切换;模型厂商维行名 = 注册表对
    /// **事实键**(vendor_model_id)实时匹配的展示名(WO-150 T4 业主令①,名称 =
    /// 壳);哨兵键(other/unknown)原样下发。
    #[tokio::test]
    async fn envelope_metric_axis_and_vendor_display_projection() {
        // 注册表按本测库热重建(进程内单例;规则 = 识别管理的厂商规则行)
        let dir = tempfile::tempdir().unwrap();
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(
                sqlx::sqlite::SqliteConnectOptions::new()
                    .filename(dir.path().join("t.db"))
                    .create_if_missing(true),
            )
            .await
            .unwrap();
        sqlx::query(
            "CREATE TABLE model_vendor_rules (id INTEGER PRIMARY KEY AUTOINCREMENT, \
             name TEXT NOT NULL UNIQUE COLLATE NOCASE, display_name TEXT NOT NULL, \
             match_pattern TEXT NOT NULL, priority INTEGER NOT NULL DEFAULT 0, \
             is_active INTEGER NOT NULL DEFAULT 1, color TEXT NULL, \
             builtin INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL)",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO model_vendor_rules (name, display_name, match_pattern, priority, is_active, color, builtin, created_at) \
             VALUES ('chatglm', 'ChatGLM (智谱)', 'starts:chatglm', 100, 1, NULL, 1, 0)",
        )
        .execute(&pool)
        .await
        .unwrap();
        crate::vendor_registry::reload(&pool).await.unwrap();
        let cells = |pairs: &[(&str, i64, i64)]| {
            pairs
                .iter()
                .map(|(k, calls, tokens)| SeriesCell {
                    bucket_idx: 0,
                    name: Some((*k).to_string()),
                    key: Some((*k).to_string()),
                    calls: *calls,
                    total_tokens: *tokens,
                    users: 0,
                })
                .collect::<Vec<_>>()
        };
        let board = |m| {
            ranking_envelope(
                GroupDim::ModelVendor,
                SeriesGranularity::Day,
                m,
                &Default::default(),
                None,
                None,
                &cells(&[
                    ("chatglm", 10, 1_000),
                    ("openai", 5, 50_000),
                    ("other", 1, 10),
                ]),
            )
        };
        // tokens 口径:openai(50k)第一;calls 口径:zhipu(10)第一
        let by_tokens = board(RankMetric::Tokens);
        let by_calls = board(RankMetric::Calls);
        assert_eq!(by_tokens["rank"][0]["key"], "openai");
        assert_eq!(by_calls["rank"][0]["key"], "chatglm");
        // share 分母随口径切换(tokens:50_000/51_010;calls:10/16)
        let share = by_tokens["rank"][0]["share"].as_f64().unwrap();
        assert!((share - 50_000.0 / 51_010.0).abs() < 1e-9);
        let share = by_calls["rank"][0]["share"].as_f64().unwrap();
        assert!((share - 10.0 / 16.0).abs() < 1e-9);
        // 模型厂商维行名 = 目录权威展示名;哨兵键原样(前端 i18n 投影)
        assert_eq!(by_tokens["rank"][1]["name"], "ChatGLM (智谱)");
        assert_eq!(by_tokens["rank"][1]["key"], "chatglm");
        // TOPAZ_V1 D7(V307):「其它」恒不入前五 ⇒ 不在 `rank` 行内,其量并入 `rest`
        assert!(
            by_tokens["rank"]
                .as_array()
                .unwrap()
                .iter()
                .all(|r| r["key"] != "other"),
            "other 不得入前五: {}",
            by_tokens["rank"]
        );
        // rest 段计入 other 的量(tokens 口径:other 的 10 落 rest)
        assert!(by_tokens["rest"]["total_tokens"].as_i64().unwrap() >= 10);
    }

    /// NICKEL_V1 D2(第四十八次业主后令② / V333):**前五恒不含哨兵集**
    /// (`other` 未收录 / `unknown` 无锚 / 空键),其量全部并入 `rest`
    /// ⇒ 榜面段集 = 前五 + 唯一一枚「其它」,共至多 6 段。
    ///
    /// 这是**纯函数层**的第二道闸:后端 SQL 已把 `unknown`/空键并入 `other`
    /// (usage_spec 单源,V332),本用例直打 `ranking_envelope` 喂入哨兵集,
    /// 证明即便上游漏合并,榜面也不会多出「未知/无名」段。
    #[test]
    fn top_five_excludes_every_sentinel_key() {
        let cells = |pairs: &[(&str, i64, i64)]| {
            pairs
                .iter()
                .map(|(k, calls, tokens)| SeriesCell {
                    bucket_idx: 0,
                    name: if k.is_empty() {
                        None
                    } else {
                        Some((*k).to_string())
                    },
                    key: if k.is_empty() {
                        None
                    } else {
                        Some((*k).to_string())
                    },
                    calls: *calls,
                    total_tokens: *tokens,
                    users: 0,
                })
                .collect::<Vec<_>>()
        };
        let board = ranking_envelope(
            GroupDim::ModelVendor,
            SeriesGranularity::Day,
            RankMetric::Calls,
            &Default::default(),
            None,
            None,
            &cells(&[
                ("a1", 90, 900),
                ("a2", 80, 800),
                ("other", 70, 700),
                ("unknown", 60, 600),
                ("", 50, 500),
                ("a3", 40, 400),
                ("a4", 30, 300),
                ("a5", 20, 200),
            ]),
        );
        let rank = board["rank"].as_array().unwrap();
        assert_eq!(rank.len(), crate::rankings::RANK_TOP.min(5));
        for r in rank {
            let k = r["key"].as_str().unwrap();
            assert!(
                !matches!(k, "other" | "unknown" | ""),
                "哨兵键/空键不得入前五: {rank:?}"
            );
        }
        // 前五 = a1/a2/a3/a4/a5(哨兵被剔后按量补位),段集恒 ≤ 6
        assert_eq!(rank[0]["key"], "a1");
        assert_eq!(rank[4]["key"], "a5");
        // 段集 = 前五 + 唯一尾段 ⇒ 前五行至多 5(总段数至多 6,业主令②口径)
        assert!(rank.len() <= 5, "前五行至多 5:{}", rank.len());
        // 哨兵量全部落 rest(70+60+50 = 180)
        assert_eq!(board["rest"]["calls"].as_i64().unwrap(), 180);
        // 区间全量仍是全体之和(分母不失真)
        assert_eq!(board["total_calls"].as_i64().unwrap(), 440);
    }

    /// UNBIHEXIUM_V1 D4(业主令⑤):users 口径信封 —— 名次按**窗口去重人数**,
    /// share 分母 = Σ 各组窗口去重人数;桶内值 = 该桶去重人数(不跨桶求和);
    /// 哨兵集(other)不入前五、落 rest。
    #[test]
    fn users_envelope_ranks_by_window_distinct_users() {
        let window = vec![
            GroupUsersRow {
                name: Some("alpha".into()),
                key: Some("alpha".into()),
                calls: 30,
                total_tokens: 300,
                users: 7,
            },
            GroupUsersRow {
                name: Some("beta".into()),
                key: Some("beta".into()),
                calls: 20,
                total_tokens: 200,
                users: 4,
            },
            GroupUsersRow {
                name: Some("other".into()),
                key: Some("other".into()),
                calls: 5,
                total_tokens: 50,
                users: 2,
            },
        ];
        let cells = vec![
            SeriesCell {
                bucket_idx: 0,
                name: Some("alpha".into()),
                key: Some("alpha".into()),
                calls: 10,
                total_tokens: 100,
                users: 3,
            },
            SeriesCell {
                bucket_idx: 1,
                name: Some("alpha".into()),
                key: Some("alpha".into()),
                calls: 20,
                total_tokens: 200,
                users: 5,
            },
            SeriesCell {
                bucket_idx: 0,
                name: Some("beta".into()),
                key: Some("beta".into()),
                calls: 20,
                total_tokens: 200,
                users: 4,
            },
            SeriesCell {
                bucket_idx: 1,
                name: Some("other".into()),
                key: Some("other".into()),
                calls: 5,
                total_tokens: 50,
                users: 2,
            },
        ];
        let board = users_ranking_envelope(
            GroupDim::Model,
            SeriesGranularity::Day,
            &Default::default(),
            None,
            None,
            &window,
            &cells,
        );
        // 名次 = 窗口去重人数(alpha 7 > beta 4);哨兵 other 不入前五
        assert_eq!(board["rank"][0]["key"], "alpha");
        assert_eq!(board["rank"][0]["users"], 7);
        assert_eq!(board["rank"][1]["key"], "beta");
        // share 分母 = Σ 各组窗口去重人数(7+4+2 = 13;other 计入分母、量落 rest)
        let share = board["rank"][0]["share"].as_f64().unwrap();
        assert!((share - 7.0 / 13.0).abs() < 1e-9);
        // 桶内值 = 该桶去重人数(alpha:桶0 = 3、桶1 = 5,不跨桶并算);
        // bucket_share 分母 = 该桶各组人数之和(桶0 = 3+4 = 7)
        let buckets = board["buckets"].as_array().unwrap();
        assert_eq!(buckets[0]["segments"][0]["users"], 3);
        assert_eq!(buckets[0]["segments"][1]["users"], 4);
        let bs = buckets[0]["segments"][0]["bucket_share"].as_f64().unwrap();
        assert!((bs - 3.0 / 7.0).abs() < 1e-9);
        // rest = 未入榜组的窗口去重人数(other 的 2);合计在册
        assert_eq!(board["rest"]["users"].as_i64().unwrap(), 2);
        assert_eq!(board["total_users"].as_i64().unwrap(), 13);
    }
}
