//! WO-164 令③:调试模式原始报文留存。
//!
//! **默认关闭**;开启后对推理入口(`/v1` 协议面)抓取客户端请求/响应原文
//! (含头/体),独立有界 writer 落 `debug_captures`(gzip body),按
//! `N=500` + 单条 8MB + 总量 512MB 三阈值淘汰最旧。仅 Admin 端点可读。
//!
//! **边界**:网关不可见驱动内部出站头(驱动契约不外露),故 `upstream_*`
//! 列留空;`request_body` = 客户端原文,`response_body` = 客户端收流原文。
//! 完整保留敏感头是业主裁决(§0.1 Q3),UI/运维文档必须提示备份泄露风险。

use std::io::{Read, Write};
use std::sync::Arc;

use axum::{
    body::{Body, Bytes},
    extract::{Request, State},
    http::HeaderMap,
    middleware::Next,
    response::Response,
};
use flate2::{read::GzDecoder, write::GzEncoder, Compression};
use futures::StreamExt;
use serde_json::{json, Map, Value};
use sqlx::SqlitePool;
use tokio::sync::mpsc;
use tracing::warn;

use crate::BusinessState;

const QUEUE_DEPTH: usize = 64;

#[derive(Clone)]
pub struct Handle {
    tx: mpsc::Sender<Capture>,
}

impl Handle {
    /// 装配期调用一次:独立 writer(独立 SQLite 连接上的短事务)。
    pub fn spawn(pool: SqlitePool) -> Self {
        let (tx, mut rx) = mpsc::channel::<Capture>(QUEUE_DEPTH);
        tokio::spawn(async move {
            while let Some(c) = rx.recv().await {
                if let Err(e) = insert(&pool, &c).await {
                    warn!(request_id = %c.request_id, error = %e, "debug capture write failed");
                }
            }
        });
        Self { tx }
    }

    fn try_send(&self, c: Capture) {
        if self.tx.try_send(c).is_err() {
            warn!("debug capture queue full; capture dropped");
        }
    }
}

#[derive(Debug)]
struct Capture {
    request_id: String,
    created_at: i64,
    method: String,
    path: String,
    request_headers: String,
    request_body: Vec<u8>,
    request_truncated: bool,
    response_headers: String,
    response_body: Vec<u8>,
    response_truncated: bool,
    upstream_status: i64,
    body_bytes: i64,
    retain_count: i64,
    retain_bytes: i64,
}

/// 推理入口判定(仅模型调用面;管理/身份/公开面不抓)。
pub fn is_capture_path(path: &str) -> bool {
    path.starts_with("/v1/chat/completions")
        || path.starts_with("/v1/responses")
        || path.starts_with("/v1/messages")
        || path.starts_with("/v1/embeddings")
        || path.starts_with("/v1/images")
        || path.starts_with("/v1beta/")
}

fn gzip(data: &[u8]) -> Vec<u8> {
    let mut enc = GzEncoder::new(Vec::new(), Compression::fast());
    if enc.write_all(data).is_ok() {
        enc.finish().unwrap_or_default()
    } else {
        Vec::new()
    }
}

fn gunzip(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut dec = GzDecoder::new(data);
    if dec.read_to_end(&mut out).is_err() {
        return data.to_vec();
    }
    out
}

fn headers_json(headers: &HeaderMap) -> String {
    let mut map = Map::new();
    for (name, value) in headers {
        let key = name.as_str().to_string();
        let val = value.to_str().unwrap_or("").to_string();
        match map.get_mut(&key) {
            Some(Value::Array(list)) => list.push(Value::String(val)),
            _ => {
                map.insert(key, Value::Array(vec![Value::String(val)]));
            }
        }
    }
    Value::Object(map).to_string()
}

fn append_capped(buf: &mut Vec<u8>, chunk: &Bytes, cap: usize, truncated: &mut bool) {
    let room = cap.saturating_sub(buf.len());
    if room == 0 {
        *truncated = true;
        return;
    }
    if chunk.len() > room {
        buf.extend_from_slice(&chunk[..room]);
        *truncated = true;
    } else {
        buf.extend_from_slice(chunk);
    }
}

/// WO-164 令③ 捕获中间件(关闭时零开销直接放行)。
pub async fn capture_middleware(
    State(state): State<BusinessState>,
    req: Request,
    next: Next,
) -> Response {
    let snap = state.gateway_settings.load();
    if !snap.debug_capture_enabled || !is_capture_path(req.uri().path()) {
        return next.run(req).await;
    }
    let request_id = req
        .headers()
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    if request_id.is_empty() {
        return next.run(req).await;
    }
    let method = req.method().to_string();
    let path = req.uri().path().to_string();
    let request_headers = headers_json(req.headers());
    let cap = (snap.debug_capture_body_max_kb.clamp(16, 8192) as usize) * 1024;
    let retain_count = snap.debug_capture_limit.clamp(1, 5000);
    let retain_bytes = snap.debug_capture_total_mb.clamp(16, 4096) * 1024 * 1024;

    let (parts, body) = req.into_parts();
    let bytes = match axum::body::to_bytes(body, 64 * 1024 * 1024).await {
        Ok(b) => b,
        Err(_) => {
            return axum::response::Response::builder()
                .status(axum::http::StatusCode::PAYLOAD_TOO_LARGE)
                .body(Body::empty())
                .unwrap_or_else(|_| axum::response::Response::new(Body::empty()))
        }
    };
    let mut request_body = Vec::new();
    let mut request_truncated = false;
    append_capped(&mut request_body, &bytes, cap, &mut request_truncated);
    let req = Request::from_parts(parts, Body::from(bytes));
    let resp = next.run(req).await;
    let (rparts, rbody) = resp.into_parts();
    let upstream_status = rparts.status.as_u16() as i64;
    let response_headers = headers_json(&rparts.headers);
    let handle = state.debug_capture.clone();
    let created_at = crate::db::now_epoch().epoch();
    let body_stream = {
        let stream = rbody.into_data_stream();
        async_stream::stream! {
            let mut buf = Vec::new();
            let mut truncated = false;
            futures::pin_mut!(stream);
            while let Some(item) = stream.next().await {
                if let Ok(chunk) = &item {
                    append_capped(&mut buf, chunk, cap, &mut truncated);
                }
                yield item;
            }
            let req_gz = gzip(&request_body);
            let resp_gz = gzip(&buf);
            handle.try_send(Capture {
                request_id,
                created_at,
                method,
                path,
                request_headers,
                request_body: req_gz.clone(),
                request_truncated,
                response_headers,
                response_body: resp_gz.clone(),
                response_truncated: truncated,
                upstream_status,
                body_bytes: (req_gz.len() + resp_gz.len()) as i64,
                retain_count,
                retain_bytes,
            });
        }
    };
    Response::from_parts(rparts, Body::from_stream(body_stream))
}

async fn insert(pool: &SqlitePool, c: &Capture) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    sqlx::query(
        "INSERT INTO debug_captures \
         (request_id, created_at, method, path, request_headers, request_body, \
          request_truncated, upstream_status, response_headers, response_body, \
          response_truncated, body_bytes) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) \
         ON CONFLICT(request_id) DO UPDATE SET \
          created_at = excluded.created_at, method = excluded.method, path = excluded.path, \
          request_headers = excluded.request_headers, request_body = excluded.request_body, \
          request_truncated = excluded.request_truncated, upstream_status = excluded.upstream_status, \
          response_headers = excluded.response_headers, response_body = excluded.response_body, \
          response_truncated = excluded.response_truncated, body_bytes = excluded.body_bytes",
    )
    .bind(&c.request_id)
    .bind(c.created_at)
    .bind(&c.method)
    .bind(&c.path)
    .bind(&c.request_headers)
    .bind(&c.request_body)
    .bind(c.request_truncated)
    .bind(c.upstream_status)
    .bind(&c.response_headers)
    .bind(&c.response_body)
    .bind(c.response_truncated)
    .bind(c.body_bytes)
    .execute(&mut *tx)
    .await?;
    // 条数上限(保留最新 N 条)
    sqlx::query(
        "DELETE FROM debug_captures WHERE id NOT IN \
         (SELECT id FROM debug_captures ORDER BY id DESC LIMIT ?)",
    )
    .bind(c.retain_count)
    .execute(&mut *tx)
    .await?;
    // 总量上限(最旧优先淘汰;单条 set-based 语句,禁事务内 N+1 循环)
    sqlx::query(
        "DELETE FROM debug_captures WHERE id IN (\
         SELECT id FROM (\
             SELECT id, SUM(body_bytes) OVER (ORDER BY id DESC) AS running \
             FROM debug_captures\
         ) WHERE running > ?\
         )",
    )
    .bind(c.retain_bytes)
    .execute(&mut *tx)
    .await?;
    tx.commit().await
}

pub async fn status(pool: &SqlitePool) -> Result<(i64, i64), sqlx::Error> {
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM debug_captures")
        .fetch_one(pool)
        .await?;
    let bytes: i64 = sqlx::query_scalar("SELECT COALESCE(SUM(body_bytes),0) FROM debug_captures")
        .fetch_one(pool)
        .await?;
    Ok((count, bytes))
}

type CaptureListRow = (i64, String, i64, String, String, i64, i64, i64, i64, i64);
type CaptureDetailRow = (
    i64,
    String,
    i64,
    String,
    String,
    String,
    Vec<u8>,
    i64,
    Option<i64>,
    String,
    Vec<u8>,
    i64,
    i64,
);

pub async fn list(
    pool: &SqlitePool,
    limit: i64,
    before_id: Option<i64>,
) -> Result<Vec<Value>, sqlx::Error> {
    let rows: Vec<CaptureListRow> = sqlx::query_as(
        "SELECT id, request_id, created_at, method, path, COALESCE(upstream_status, 0), \
                body_bytes, request_truncated, response_truncated, 0 \
         FROM debug_captures WHERE (? IS NULL OR id < ?) \
         ORDER BY id DESC LIMIT ?",
    )
    .bind(before_id)
    .bind(before_id)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, rid, at, method, path, status, bytes, rt, pt, _)| {
            json!({
                "id": id,
                "request_id": rid,
                "created_at": at,
                "method": method,
                "path": path,
                "status": status,
                "body_bytes": bytes,
                "request_truncated": rt != 0,
                "response_truncated": pt != 0,
            })
        })
        .collect())
}

pub async fn detail(pool: &SqlitePool, request_id: &str) -> Result<Option<Value>, sqlx::Error> {
    let row: Option<CaptureDetailRow> = sqlx::query_as(
        "SELECT id, request_id, created_at, method, path, request_headers, request_body, \
                request_truncated, upstream_status, response_headers, response_body, \
                response_truncated, body_bytes \
         FROM debug_captures WHERE request_id = ?",
    )
    .bind(request_id)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(
        |(
            id,
            rid,
            at,
            method,
            path,
            req_headers,
            req_body,
            req_trunc,
            status,
            resp_headers,
            resp_body,
            resp_trunc,
            bytes,
        )| {
            let headers = |raw: String| serde_json::from_str::<Value>(&raw).unwrap_or(json!({}));
            json!({
                "id": id,
                "request_id": rid,
                "created_at": at,
                "method": method,
                "path": path,
                "request_headers": headers(req_headers),
                "request_body": String::from_utf8_lossy(&gunzip(&req_body)),
                "request_truncated": req_trunc != 0,
                "upstream_status": status,
                "response_headers": headers(resp_headers),
                "response_body": String::from_utf8_lossy(&gunzip(&resp_body)),
                "response_truncated": resp_trunc != 0,
                "body_bytes": bytes,
            })
        },
    ))
}

pub async fn cleanup(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    let n = sqlx::query("DELETE FROM debug_captures")
        .execute(pool)
        .await?
        .rows_affected();
    Ok(n as i64)
}

/// 设置更新(4 键;校验在 handler,写后 reload 快照)。
pub async fn write_settings(
    pool: &SqlitePool,
    enabled: Option<bool>,
    limit: Option<i64>,
    body_max_kb: Option<i64>,
    total_mb: Option<i64>,
) -> Result<(), sqlx::Error> {
    if let Some(v) = enabled {
        hermes_router_platform::db::settings::set(
            pool,
            hermes_router_platform::db::settings::KEY_DEBUG_CAPTURE_ENABLED,
            if v { "true" } else { "false" },
        )
        .await?;
    }
    if let Some(v) = limit {
        hermes_router_platform::db::settings::set(
            pool,
            hermes_router_platform::db::settings::KEY_DEBUG_CAPTURE_LIMIT,
            &v.to_string(),
        )
        .await?;
    }
    if let Some(v) = body_max_kb {
        hermes_router_platform::db::settings::set(
            pool,
            hermes_router_platform::db::settings::KEY_DEBUG_CAPTURE_BODY_MAX_KB,
            &v.to_string(),
        )
        .await?;
    }
    if let Some(v) = total_mb {
        hermes_router_platform::db::settings::set(
            pool,
            hermes_router_platform::db::settings::KEY_DEBUG_CAPTURE_TOTAL_MB,
            &v.to_string(),
        )
        .await?;
    }
    Ok(())
}

/// 快照重载(设置写后立即生效;平台半边的 reload 供同进程业务半边只读消费)。
pub async fn reload_snapshot(state: &BusinessState) -> Result<(), sqlx::Error> {
    let snap = hermes_router_platform::db::settings::load_gateway_snapshot(&state.pool).await?;
    state.gateway_settings.store(Arc::new(snap));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn memory_pool() -> SqlitePool {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::query(
            "CREATE TABLE debug_captures (\
             id INTEGER PRIMARY KEY AUTOINCREMENT, request_id TEXT NOT NULL UNIQUE, \
             created_at INTEGER NOT NULL, method TEXT NOT NULL DEFAULT '', \
             path TEXT NOT NULL DEFAULT '', request_headers TEXT NOT NULL DEFAULT '{}', \
             request_body BLOB, request_truncated INTEGER NOT NULL DEFAULT 0, \
             upstream_body BLOB, upstream_truncated INTEGER NOT NULL DEFAULT 0, \
             upstream_status INTEGER, response_headers TEXT NOT NULL DEFAULT '{}', \
             response_body BLOB, response_truncated INTEGER NOT NULL DEFAULT 0, \
             body_bytes INTEGER NOT NULL DEFAULT 0)",
        )
        .execute(&pool)
        .await
        .unwrap();
        pool
    }

    fn cap(id: &str, bytes: usize) -> Capture {
        Capture {
            request_id: id.to_string(),
            created_at: 1,
            method: "POST".into(),
            path: "/v1/chat/completions".into(),
            request_headers: "{}".into(),
            request_body: gzip(b"req"),
            request_truncated: false,
            response_headers: "{}".into(),
            response_body: gzip(&vec![b'r'; bytes]),
            response_truncated: false,
            upstream_status: 200,
            body_bytes: (gzip(b"req").len() + gzip(&vec![b'r'; bytes]).len()) as i64,
            retain_count: 2,
            retain_bytes: 1024 * 1024,
        }
    }

    #[test]
    fn path_filter_and_truncation() {
        assert!(is_capture_path("/v1/chat/completions"));
        assert!(is_capture_path("/v1beta/models/gemini:generateContent"));
        assert!(!is_capture_path("/v1/models"));
        assert!(!is_capture_path("/api/v1/admin/usage/logs"));
        let mut buf = Vec::new();
        let mut truncated = false;
        append_capped(&mut buf, &Bytes::from_static(b"abcdef"), 3, &mut truncated);
        assert_eq!(buf, b"abc");
        assert!(truncated);
    }

    #[tokio::test]
    async fn retention_keeps_latest_n_and_cleanup() {
        let pool = memory_pool().await;
        for id in ["a", "b", "c"] {
            insert(&pool, &cap(id, 16)).await.unwrap();
        }
        let (count, _) = status(&pool).await.unwrap();
        assert_eq!(count, 2, "N=2 只保留最新两条");
        let rows = list(&pool, 10, None).await.unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["request_id"], "c");
        assert_eq!(cleanup(&pool).await.unwrap(), 2);
        assert_eq!(status(&pool).await.unwrap().0, 0);
    }

    /// 生产档实测(WO-164 令③验收):600 次调用 ⇒ 保留最新 500;清理一次清空。
    #[tokio::test]
    async fn retention_600_calls_keeps_latest_500() {
        let pool = memory_pool().await;
        for i in 0..600 {
            let mut c = cap(&format!("r{i}"), 16);
            c.retain_count = 500;
            insert(&pool, &c).await.unwrap();
        }
        let (count, _) = status(&pool).await.unwrap();
        assert_eq!(count, 500);
        let rows = list(&pool, 1, None).await.unwrap();
        assert_eq!(rows[0]["request_id"], "r599", "最新一条必须在");
        assert_eq!(cleanup(&pool).await.unwrap(), 500);
        assert_eq!(status(&pool).await.unwrap().0, 0);
    }
}
