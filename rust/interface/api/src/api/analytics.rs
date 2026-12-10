//! 公开使用排行榜(TECHNETIUM_V1 D1 立面 + YTTRIUM_V1 D2/D3 重构;第三十七/三十八次
//! 业主后令):「站内的模型使用情况、模型厂商使用情况、客户端 Agent 使用情况,
//! 以专业柱状统计图呈现 —— 排行榜;纵轴百分比、横轴时间、每根柱内是排名前五」。
//!
//! 契约(仅 JWT,同 `/v1/keys` 口径拒 API 密钥 —— 分析面是控制台功能):
//! * `GET /v1/analytics/rankings?granularity&metric&from&to&tz_*` — **一次请求
//!   三维并出**(模型 / 模型厂商 / 客户端;ADR-TK4:一 HTTP、一处四相位、零 N+1
//!   前端编排)。
//!
//! YTTRIUM_V1 增量(业主令⑤②的口径半边):
//! * `granularity` 闭集扩 **`hour`**(今天/24h 档 = 小时柱;窗口 > 2 天 400
//!   `invalid_analytics_granularity_range` fail-closed —— hour 桶 × 长区间 =
//!   明细轨全扫,既慢又把横轴挤回「挤压在一起」的病灶);
//! * 新参数 **`metric ∈ {calls, tokens}`**(缺省 calls):名次、`share`、
//!   `bucket_share` 的**口径随 metric 切换**,两枚原始值恒并出(V223 扩面:
//!   口径属事实 —— 分母属服务端,呈现层零自算);
//! * 榜维模型厂商(N-09 注释正名;NEODYMIUM_V1):本端点**无 `dim` 入参** ——
//!   三维闭集在服务端一次并出;模型厂商维组键 = **vendor_model_id 事实**
//!   (`pm_name_snapshot` 快照/JOIN;WO-150 T4 改判,业主令①「名称是壳」),
//!   出参 `dim` 走 `GroupDim::as_str()`(= `model_vendor`);榜行 `name` =
//!   注册表对事实实时匹配的展示名,`key` = 事实键,`icon_key` = 匹配 slug。
//!   管理端 `/admin/usage/summary` 的供给厂商维已随 FERRUM_V1 D3
//!   vendors 名表退役(闭集 11 维,wire 对照表见 TERMS §18)。
//!
//! 围栏(结构性,非约定):
//! * 总闸 = settings `usage_analytics_public`(058 播种 true;关 ⇒ 403
//!   `analytics_disabled`);per-user 节流键已于 SILICON_V1 D7 整条退役(V272)
//!   (0 = 不限)经 `RateGovernor` 唯一关节(V7);
//! * 域 = `UsageScope::Public`(跨用户聚合;身份维 `user|username|channel|
//!   credential|api_key` 与金额轴结构性禁入 —— 出参键集由行为用例钉死,AC-05);
//! * 两个占比两个名(V224):`share` = 区间占比(榜单行,分母 = 区间全量),
//!   `bucket_share` = 桶内占比(堆叠百分比柱,分母 = 该桶全量,Σ段+rest ≡ 1.0);
//!   恒 0..1,唯一表达式住址 = `ranking_envelope`。
//!
//! 数据轨:复用 `UsageSpec` 单一查询门面(V4)—— `grouped_series` ×3(模型走
//! rollup 轨;模型厂商/客户端走明细轨 + `idx_call_logs_created_at`;WO-150 T4
//! 起两维组键 = 事实键,名称/图标读取时投影);
//! 日/周/月是「用户日历」语义 ⇒ 桶归并在日序数上做整数算术,hour 桶同式整除
//! 3600(天然跨夏令时,SQL 零 `strftime`,V2/AP4/R13 不破)。
//!
//! **COBALT_V1 D2(V342,第四十九次业主后令②)**:榜面信封 = **单一实现**。
//! 口径(名次 / 两级占比 / 补零桶集 / **哨兵过滤** / 展示投影)唯一住址 =
//! `hermes_router_usage_sqlite::rankings::ranking_envelope`(纯函数层);本端点只做
//! 「总闸 + 区间入参解析 + 取数 + 交信封」。旧形态存在一份**本地副本**
//! (本文件内的本地 `ranking_envelope` 实现 + 本地 `RankMetric`/`SeriesGranularity`/
//! `Group`),它**漏了哨兵过滤** ⇒ 生产路径 `other` 桶可占前五一行、与前端尾段
//! 重复成「other + 其它」双段(P0,审计 V-025/V-026/V-027)。副本已**物理删除**,
//! 本地 `RankMetric`/`SeriesGranularity` 枚举亦随之下沉至 core 单一实现。

use axum::extract::{Query, State};
use axum::routing::get;
use axum::{Json, Router};
use hermes_router_usage_sqlite::UsageSpecExec;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::auth::OptionalAuth;
use hermes_router_usage_sqlite::spec as usage_spec;

use crate::BusinessState;
use hermes_router_platform::error::GatewayError;

/// 榜维闭集 = 业主点名三维(模型 / 模型厂商 / 客户端)。厂商维(YTTRIUM_V1 起)
/// 组名 = `shared::modelvendor` 目录权威展示名(服务端直出),键 = 闭集 =
/// lobe 池基名;界面词归界面(前端零词典投影,AC-07),wire 零话术。
const RANK_DIMS: [usage_spec::GroupDim; 3] = [
    usage_spec::GroupDim::Model,
    usage_spec::GroupDim::ModelVendor,
    usage_spec::GroupDim::Client,
];

// 榜长(事实口径,单点声明并随出参回显;禁呈现层传参 —— VU-03/V223)。
// 单一实现在 core(见文件头注);此处 re-export 保持既有引用面零改动。
pub use hermes_router_usage_sqlite::rankings::RANK_TOP;
use hermes_router_usage_sqlite::rankings::{
    ranking_envelope, users_ranking_envelope, RankMetric, SeriesGranularity,
};

// hour 档窗口上限(业主令⑤「今天/近 24 小时」档的形态边界):超窗 400,
// 不静默降级(降级 = 横轴单位说谎,V227 同律)。
// HYDRARGYUM_V1 D4(令① / 审计 L-12):数值升为设置键
// `analytics_hour_max_window_secs`(出厂 172800 = 原常量逐字不变),本处零常量。

pub fn routes() -> Router<BusinessState> {
    Router::new().route("/analytics/rankings", get(analytics_rankings))
}

#[derive(Debug, Default, Deserialize)]
struct RankingsQuery {
    #[serde(default)]
    granularity: Option<String>,
    #[serde(default)]
    metric: Option<String>,
    #[serde(default)]
    from: Option<String>,
    #[serde(default)]
    to: Option<String>,
    #[serde(default)]
    tz_offset_minutes: Option<i32>,
    #[serde(default)]
    tz_transitions: Option<String>,
}

/// GET /v1/analytics/rankings:三维一次并出(ADR-TK4);缺省区间 = 近 30 天。
///
/// OPAL_V1 D7(公网开放,默认关):提取器换 [`OptionalAuth`] —— 无凭证 = 匿名
/// 腿;有凭证 = 原 JWT 语义(SILICON_V1 D7 起本函数不再消费身份,仅门)。
/// 两级总闸 AND:匿名可读 ⇔ `rankings_public ∧ usage_analytics_public`;
/// `rankings_public=false` 时匿名 → 401 缺凭证文案(逐字节兼容 JWT-only 现状,
/// 不泄露公开面存在)。
/// 坏凭证仍 401 fail-closed(糊 token ≠ 匿名,OptionalAuth 提取器语义)。
async fn analytics_rankings(
    State(app): State<BusinessState>,
    auth: OptionalAuth,
    Query(q): Query<RankingsQuery>,
) -> Result<Json<Value>, GatewayError> {
    let is_anon = auth.0.is_none();
    // 总闸公共面(运营决定;关 = 403,中性态归呈现层)。
    // UNTRIPENTIUM_V1(133次令⑧):热路径设置走 GatewaySnapshot 快照(零每请求点查)。
    let snap = app.gateway_settings.load();
    if !snap.usage_analytics_public {
        return Err(
            GatewayError::forbidden("usage analytics is disabled").with_code("analytics_disabled")
        );
    }
    if is_anon {
        // 匿名另需公网开放总闸(出厂关;关态 = 现状 JWT-only 的 401 缺凭证)
        if !snap.rankings_public {
            return Err(GatewayError::unauthorized(
                hermes_router_platform::error::err_invalid_api_key(
                    "you didn't provide an api key. you need to provide your api key in an \
                     authorization header using bearer auth (i.e. authorization: bearer YOUR_KEY).",
                ),
            ));
        }
    }
    let Some(gran) = SeriesGranularity::parse(q.granularity.as_deref()) else {
        return Err(GatewayError::bad_request(
            "granularity must be one of: hour, day, week, month",
        )
        .with_code("invalid_analytics_granularity"));
    };
    let Some(metric) = RankMetric::parse(q.metric.as_deref()) else {
        return Err(
            GatewayError::bad_request("metric must be one of: calls, tokens, users")
                .with_code("invalid_analytics_metric"),
        );
    };
    // UNTRIPENTIUM_V1(133次令⑧):max_days / hour 窗上限走快照(零每请求点查)。
    let max_days = snap.usage_max_range_days;
    let range = super::reports::normalize_range(
        &q.from,
        &q.to,
        q.tz_offset_minutes,
        q.tz_transitions.as_deref(),
        Some(30),
        max_days,
    )?;
    let (from, to, tz) = range.as_tuple();
    // WO-153 令①:桶数预算(匿名面可打 ⇒ 细粒度×长区间必须 fail-closed)
    super::reports::ensure_bucket_budget(
        from,
        to,
        gran.bucket_div(),
        crate::db::now_epoch().epoch(),
    )?;
    // hour 档窗口守卫(fail-closed,不静默降级;上限 = 设置键单源)
    if gran == SeriesGranularity::Hour {
        if let (Some(f), Some(t)) = (from, to) {
            let hour_max_window_secs = snap.analytics_hour_max_window_secs;
            if t - f > hour_max_window_secs {
                return Err(GatewayError::bad_request(
                    "granularity=hour requires a window of at most 2 days",
                )
                .with_code("invalid_analytics_granularity_range"));
            }
        }
    }
    let spec =
        usage_spec::UsageSpec::for_public(usage_spec::UsageSpec::range_from(from, to), tz.clone());
    let mut boards = Vec::with_capacity(RANK_DIMS.len());
    for dim in RANK_DIMS {
        let cells = spec
            .grouped_series(&app.pool, dim, gran.bucket_div())
            .await?;
        // UNBIHEXIUM_V1 D4(业主令⑤):users 口径 = 窗口级去重人数(名次/share
        // 分母单源 = `grouped_users_window`;桶内值吃 series 的 `users` 列)——
        // 去重计数不可跨桶求和,故与 calls/tokens 分信封。
        let board = if metric == RankMetric::Users {
            let window = spec.grouped_users_window(&app.pool, dim).await?;
            users_ranking_envelope(dim, gran, &tz, from, to, &window, &cells)
        } else {
            ranking_envelope(dim, gran, metric, &tz, from, to, &cells)
        };
        boards.push(board);
    }
    Ok(Json(json!({
        "object": "list",
        "granularity": gran.as_str(),
        "rank_by": metric.as_str(),
        "top": RANK_TOP,
        "boards": boards,
    })))
}
