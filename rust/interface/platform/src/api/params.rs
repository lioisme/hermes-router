//! 呈现层中性请求助手(PLATINUM_V1 D7):分页窗口与批量基建 —— 平台域与
//! 业务域呈现模块共同消费的**非领域**原语(分页/批量契约),单源住本模块,
//! 禁再回 admin.rs 单文件私藏(platform/oauth.rs 旧 `crate::api::admin::`
//! 跨域引用随之归位)。

use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::db;
use crate::error::GatewayError;

/// 渠道列表项:汇总计数(接入点/凭据数);明细经 GET 单查嵌入。
/// 列表分页参数(AURUM_V1 D10):page ≥1 缺省 1;page_size 缺省 20,上限 =
/// settings 键 `page_size_max`(APOGEE_V1 D6.1 单源,`db::settings::clamp_page_size`)。
/// `channel_id` 仅 physical-models 消费(上游模型页筛选下推服务端)。
#[derive(Debug, Default, serde::Deserialize)]
pub struct ListPageQuery {
    pub page: Option<i64>,
    pub page_size: Option<i64>,
    /// 渠道筛选(仅 physical-models 消费)
    pub channel_id: Option<i64>,
    /// 模糊搜索(PRISM_V1 D10/D11 + ORION_V1 D6:physical-models 与
    /// virtual-models 消费;LIKE,通配符转义单源 db::like_escape)
    pub q: Option<String>,
    /// WO-141 令⑬:厂商筛选(仅 virtual-models 消费;名称派生归因,白名单单源)
    pub vendor: Option<String>,
}

/// YTTRIUM_V1 D4.4(V241):上游模型列表 = 分页参数 + 统计直出开关。
/// `stats=1` 时行内嵌 `stats{calls,total_tokens,success_rate}`(窗口 = 固定近
/// 30 天,TERMS 登记)—— 列表 API 一次性完整数据,禁前端独立聚合拼装。
#[derive(Debug, Deserialize)]
pub struct PhysicalModelsQuery {
    /// serde_urlencoded flatten 陷阱的绕行:扁平提取后其余键必须仍被内层
    /// 接住 —— 直接**继承**四个字段而非 flatten(PhysicalModelsQuery 独占
    /// physical-models 端点,无第二消费面,展开零漂移风险)。
    #[serde(default)]
    pub page: Option<i64>,
    #[serde(default)]
    pub page_size: Option<i64>,
    #[serde(default)]
    pub channel_id: Option<i64>,
    #[serde(default)]
    pub q: Option<String>,
    /// `stats=1`/`stats=true` = 行内嵌统计开关(手解;flatten 陷阱在册:
    /// serde_html_form 对扁平合并的 bool 值解析会 400)。
    #[serde(default)]
    pub stats: Option<String>,
}

pub async fn page_window(
    pool: &sqlx::SqlitePool,
    q: &ListPageQuery,
) -> Result<(i64, i64, i64, i64), GatewayError> {
    let page = hermes_core_data::clamp_page_depth(q.page.unwrap_or(1));
    let page_size = db::settings::clamp_page_size(pool, q.page_size).await?;
    Ok((page_size, (page - 1) * page_size, page, page_size))
}

// ─── 批量管理(PORTAL_V2 §5.4)与用户启停(§5.5)────────────────────────────

#[derive(Debug, Deserialize)]
pub struct BatchRequest {
    /// RECTIFY_V3 P6:users id 为 UUIDv7 文本,其余资源仍为数字 ——
    /// untagged 双形态接收(内部按资源解析),对外契约向后兼容。
    pub ids: Vec<BatchId>,
    /// enable | disable | delete(users 的 delete = 逻辑删除即停用,非范围 B-7)
    pub op: String,
}

/// 批量 id 双形态(数字资源旧契约 = 数字;users 新契约 = UUIDv7 文本)。
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum BatchId {
    Numeric(i64),
    Text(String),
}

impl BatchId {
    pub fn to_norm_string(&self) -> String {
        match self {
            BatchId::Numeric(n) => n.to_string(),
            BatchId::Text(s) => s.clone(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BatchOp {
    Enable,
    Disable,
    Delete,
}

/// 单项执行结果(部分成功契约:引用保护逐项生效,永不因单项失败中断)。
#[derive(Debug, serde::Serialize)]
pub struct BatchItem {
    // RECTIFY_V3 P6:users id 为 UUIDv7 文本;其余资源保持数字(统一字符串承载)
    pub id: String,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// 校验并规整批量请求:op 合法性 + ids 去重 + `batch_limit` 上限(400
/// `batch_limit_exceeded`;APOGEE D6.3-G10 修正注释漂移;APOGEE D6.1 升格
/// settings 键 —— 上限由调用方读取后经形参注入,常量物理退役)。
pub fn validate_batch(
    body: &BatchRequest,
    limit: i64,
) -> Result<(Vec<String>, BatchOp), GatewayError> {
    let op = match body.op.as_str() {
        "enable" => BatchOp::Enable,
        "disable" => BatchOp::Disable,
        "delete" => BatchOp::Delete,
        _ => {
            // STRONTIUM D10 契约:闭集外 op = 400 `batch_op_rejected`(测试钉)
            return Err(
                GatewayError::bad_request("op must be one of enable/disable/delete")
                    .with_code("batch_op_rejected"),
            );
        }
    };
    let mut ids: Vec<String> = body.ids.iter().map(|id| id.to_norm_string()).collect();
    ids.sort_unstable();
    ids.dedup();
    if ids.is_empty() {
        return Err(
            GatewayError::bad_request("ids must not be empty").with_code("batch_op_rejected")
        );
    }
    if ids.len() as i64 > limit {
        return Err(GatewayError::new(
            axum::http::StatusCode::BAD_REQUEST,
            crate::error::ApiError::new(
                format!("batch limit exceeded: at most {limit} ids per request"),
                crate::error::ERROR_TYPE_INVALID_REQUEST,
            )
            .with_code("batch_limit_exceeded"),
        ));
    }
    Ok((ids, op))
}

/// 汇总逐项结果为部分成功契约响应。
pub fn batch_response(results: Vec<BatchItem>) -> Json<Value> {
    let succeeded = results.iter().filter(|r| r.ok).count();
    let failed = results.len() - succeeded;
    Json(json!({ "results": results, "succeeded": succeeded, "failed": failed }))
}

#[macro_export]
macro_rules! batch_results {
    ($pool:expr, $ids:expr, $op:expr, $runner:ident) => {{
        let mut results: Vec<BatchItem> = Vec::with_capacity($ids.len());
        for id in $ids {
            match $runner($pool, id, $op).await {
                Ok(()) => results.push($crate::api::params::BatchItem {
                    id: id.to_string(),
                    ok: true,
                    error: None,
                }),
                Err(msg) => results.push($crate::api::params::BatchItem {
                    id: id.to_string(),
                    ok: false,
                    error: Some(msg),
                }),
            }
        }
        $crate::api::params::batch_response(results)
    }};
}

/// 批量 id 解析:数字资源(id 序列化后仍为数字文本)转 i64;
/// 非法载荷 → 400 `batch_invalid_id`。
pub fn parse_numeric_ids(ids: Vec<String>) -> Result<Vec<i64>, GatewayError> {
    ids.into_iter()
        .map(|s| {
            s.trim().parse::<i64>().map_err(|_| {
                GatewayError::new(
                    axum::http::StatusCode::BAD_REQUEST,
                    crate::error::ApiError::new(
                        "batch ids must be numeric for this resource",
                        crate::error::ERROR_TYPE_INVALID_REQUEST,
                    )
                    .with_code("batch_invalid_id"),
                )
            })
        })
        .collect()
}
