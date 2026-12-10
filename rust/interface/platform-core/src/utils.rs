//! 通用工具(BP §3.2 `utils/`):请求 ID 生成等。

use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::Value;

/// 幂等回放响应的唯一构造点(SELENIUM_V1 D7,把 V-019 的声明补全成实现)。
///
/// 「重放连状态码一起回放」此前只落在**记账**一侧:三处回放臂都写 `{ body, .. }`
/// 并回默认 200 ⇒ 首响应若是 201(创建腿),重放就是 200 —— 客户端按状态码分支
/// 会在重试路径上看到另一个数。头与码只准在这一处生成,腿内不得各写一份。
/// 库内脏值(非 100..=599)回落 500:错误体不得配 200(RFC9110 语义),宁可重放失败也不伪装成功。
pub fn idempotency_replayed(status: u16, body: Value) -> Response {
    let mut resp = (
        [(
            HeaderName::from_static("idempotency-replayed"),
            HeaderValue::from_static("true"),
        )],
        Json(body),
    )
        .into_response();
    *resp.status_mut() = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    resp
}

/// 服务端请求号(IRIDIUM_V1 D2.1 / ADR-IR-03 / IR-B01)。
///
/// **客户端 `x-request-id` 不得参与任何幂等判定**:它被直接用作计费幂等锚与
/// 调用台账唯一键场景下,同一客户端复用同一值会让「上游真实再调一次」的调用
/// 既不扣款也不进账单(可复现的「有时有调用无账单」)。现行:
/// * 内部 `request_id` = 服务端 UUIDv7(**唯一性由服务端保证**);
/// * 客户端头只作 trace 传播(响应回显 / 网关日志关联),不进任何键;
/// * 参数保留以维持调用面稳定与可读意图。
pub fn request_id_from_headers(_headers: &HeaderMap) -> String {
    uuid::Uuid::now_v7().to_string()
}

/// 可转发的客户端协议头白名单(RHENIUM_V1 T2.1)。
///
/// 只收**协议语义**头:客户端 SDK 的 beta 开关、组织/项目、Stainless 运行时
/// 指纹。鉴权/逐跳/转发链/cookie 永不出站(Core 侧还有第二道闸)。
/// 值按信任边界截断(1024 字符),空值丢弃。
pub fn forward_headers(headers: &HeaderMap) -> Vec<(String, String)> {
    const ALLOW: [&str; 12] = [
        "anthropic-beta",
        "anthropic-version",
        "openai-beta",
        "openai-organization",
        "openai-project",
        "x-stainless-arch",
        "x-stainless-lang",
        "x-stainless-os",
        "x-stainless-package-version",
        "x-stainless-retry-count",
        "x-stainless-runtime",
        "x-stainless-runtime-version",
    ];
    let mut out = Vec::new();
    for name in ALLOW {
        let Some(raw) = headers.get(name).and_then(|v| v.to_str().ok()) else {
            continue;
        };
        let value = truncate(raw.trim(), 1024);
        if !value.is_empty() {
            out.push((name.to_string(), value));
        }
    }
    out
}

/// 可转发的客户端 query 白名单(RHENIUM_V1 T2.2):只认协议开关键,
/// 其余键(含签名/追踪/私货)一律不随行。
pub fn forward_query(uri: &axum::http::Uri) -> Option<String> {
    const ALLOW: [&str; 3] = ["beta", "alt", "api-version"];
    let query = uri.query()?;
    let kept: Vec<&str> = query
        .split('&')
        .filter(|pair| {
            let key = pair.split('=').next().unwrap_or("");
            ALLOW.contains(&key)
        })
        .collect();
    (!kept.is_empty()).then(|| format!("?{}", kept.join("&")))
}

/// 客户端会话标识(PLATINUM_V2 D7 / AC-11;六类来源按优先级归一)。
///
/// 只接受**客户端自述**的会话 ID:生成 UUID 绝不写入本字段(否则每请求
/// 一个新键 = 上游缓存恒不命中)。值按可见 ASCII 截断 128 字符,空串 = 无。
/// body `metadata.session_id` 由网关侧在解析 JSON 后补齐(此处只管头)。
pub fn session_id_from_headers(headers: &HeaderMap) -> Option<String> {
    const CANDIDATES: [&str; 6] = [
        "x-claude-code-session-id",
        "claude-code-session-id",
        "session_id",
        "x-session-id",
        "x-grok-conv-id",
        "x-grok-session-id",
    ];
    for name in CANDIDATES {
        let Some(raw) = headers.get(name).and_then(|v| v.to_str().ok()) else {
            continue;
        };
        let value: String = raw
            .trim()
            .chars()
            .take_while(|c| c.is_ascii_graphic())
            .take(128)
            .collect();
        if !value.is_empty() {
            return Some(value);
        }
    }
    None
}

/// 客户端 User-Agent(GERMANIUM_V1 D1 / V156,业主令①)。
///
/// 使用记录必须答得出「用什么发的」(控制台 / SDK / 自研客户端 + 版本)。
/// 上限 256 字符:UA 是客户端可控串 ⇒ 信任边界按字符截断(非字节,防 UTF-8 撕裂);
/// 客户端未上报 = 空串,**不伪造**任何默认值。
pub fn user_agent_from_headers(headers: &HeaderMap) -> String {
    headers
        .get(axum::http::header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .map(|v| truncate(v.trim(), 256))
        .unwrap_or_default()
}

/// 按字符截断(非字节,防 UTF-8 撕裂)。
pub fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        s.chars().take(max).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncate_utf8_safe() {
        assert_eq!(truncate("héllo 世界", 7), "héllo 世");
        assert_eq!(truncate("abc", 10), "abc");
    }

    /// AC-11:六类会话头按优先级归一;空值/超长按可见 ASCII 截断。
    #[test]
    fn session_id_header_priority_and_sanitize() {
        let mut h = axum::http::HeaderMap::new();
        assert_eq!(session_id_from_headers(&h), None);
        h.insert("x-grok-session-id", "grok".parse().unwrap());
        assert_eq!(session_id_from_headers(&h).as_deref(), Some("grok"));
        h.insert("x-session-id", "second".parse().unwrap());
        assert_eq!(
            session_id_from_headers(&h).as_deref(),
            Some("second"),
            "x-session-id 优先于 grok 头"
        );
        h.insert("session_id", "  spaced  ".parse().unwrap());
        assert_eq!(
            session_id_from_headers(&h).as_deref(),
            Some("spaced"),
            "claude/标准头优先级链"
        );
        h.insert("session_id", "   ".parse().unwrap());
        assert_eq!(
            session_id_from_headers(&h).as_deref(),
            Some("second"),
            "空白值不吞掉后备来源"
        );
        let long = "a".repeat(200);
        h.insert("x-claude-code-session-id", long.parse().unwrap());
        let got = session_id_from_headers(&h).unwrap();
        assert_eq!(got.len(), 128, "会话 ID 有界");
    }
}
