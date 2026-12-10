//! UNTRIPENTIUM_V1(133次令⑧)读面并发治理:**同键单飞合并**。
//!
//! 业主令⑧:「同一类的请求并发 10000 次和并发 1 次几乎是相同的内存和负载占用」
//! ⇒ 相同键的并发请求合并为**一次计算**:领导者跑真查询,跟随者等同一份响应
//! 字节(`Arc` 指针拷贝,零深拷贝、零逐请求重算)。负载与内存不随同键并发放大。
//!
//! 纪律:
//!  * **只读 GET 聚合面**(路径闭集见 [`SINGLEFLIGHT_PATHS`]);写面/流式/SSE 不入。
//!  * 键 = 方法 + 路径 + 查询串 + **身份哈希**(裸 Authorization 头哈希,不入原文)
//!    —— 不同用户不共享,同用户并发合并;漏身份 = 跨用户串读。
//!  * **错误响应也共享**(同键同瞬间的同一错误 = 正确语义);但领导者**被取消**
//!    (客户端断连)⇒ 跟随者自行重算,永不吃到半截结果。
//!  * 零 TTL、零陈旧:顺序请求恒重算(读己之写一致性不动);本件只折叠
//!    「同时到达的相同请求」。
//!  * 响应体缓冲上限 [`MAX_BUFFER_BODY`];超限(现面不可达,防御位)= 不共享,
//!    跟随者各自重算。

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::{header, HeaderValue, Request, StatusCode};
use axum::middleware::Next;
use axum::response::Response;
use tokio::sync::watch;

/// 单飞覆盖的只读聚合面(精确路径;GET)。
const SINGLEFLIGHT_PATHS: [&str; 10] = [
    "/api/v1/catalog/models",
    "/api/v1/analytics/rankings",
    "/api/v1/usage/summary",
    "/api/v1/usage/timeseries",
    "/api/v1/usage/daily",
    // WO-147 D-T6:明细列表页同样只读且页深有界,并发同页合并(审计「无单飞」收口)。
    "/api/v1/usage/logs",
    "/admin/usage/summary",
    "/admin/usage/timeseries",
    "/admin/usage/daily",
    "/admin/usage/speed",
];

/// 单飞响应体缓冲上限(这些面都是服务端聚合 JSON,行数有界;16MB = 兜底防御位)。
const MAX_BUFFER_BODY: usize = 16 * 1024 * 1024;

/// 共享的已完成响应(状态码 + content-type + 字节;状态码必须随体共享 ——
/// 错误响应同样单飞,重建时不得篡改状态)。
type SharedResponse = Result<Arc<(StatusCode, HeaderValue, Bytes)>, ()>;

/// 同键在飞单飞枢纽(进程级;`Arc` 挂 [`crate::BusinessState`])。
pub struct ReadSingleFlight {
    inflight: Mutex<HashMap<String, Arc<watch::Receiver<Option<SharedResponse>>>>>,
}

impl Default for ReadSingleFlight {
    fn default() -> Self {
        Self::new()
    }
}

impl ReadSingleFlight {
    pub fn new() -> Self {
        Self {
            inflight: Mutex::new(HashMap::new()),
        }
    }

    /// 同键合并取数:`compute` 全局至多一个在飞执行;返回共享响应体。
    /// 跟随者收到 `Err`(领导者计算失败/被取消)时由本函数内部**自行重算**,
    /// 调用方只会拿到自己那次计算的结果(错误不跨请求转交)。
    pub async fn get_or_compute<F, Fut>(&self, key: &str, compute: F) -> SharedResponse
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = SharedResponse>,
    {
        loop {
            // ① 在飞命中 ⇒ 等领导者结果(先看现值再等变更:clone 晚于 send 时
            //    changed() 会干等下一次变更,必须先 borrow 探一次)。
            let rx = self
                .inflight
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(key)
                .cloned();
            if let Some(rx) = rx {
                let mut rx = rx.as_ref().clone();
                loop {
                    {
                        let borrow = rx.borrow();
                        match borrow.as_ref() {
                            Some(Ok(shared)) => return Ok(Arc::clone(shared)),
                            // 领导者计算失败(现面 = 体超限)⇒ 跟随者自行重算
                            Some(Err(())) => break,
                            None => {}
                        }
                    }
                    if rx.changed().await.is_err() {
                        // 领导者被取消(tx 弃)⇒ 结果不可得 ⇒ 自行重算
                        break;
                    }
                }
                continue;
            }
            // ② 成为本键领导者(竞态败者回 ① 等它)
            let (tx, rx) = watch::channel(None);
            {
                let mut inflight = self.inflight.lock().unwrap_or_else(|e| e.into_inner());
                if inflight.contains_key(key) {
                    continue;
                }
                inflight.insert(key.to_string(), Arc::new(rx));
            }
            // 守卫:正常完成或中途取消都摘除在飞登记(残留 = 该键永久假命中)
            let shared = {
                let _guard = InflightGuard {
                    map: &self.inflight,
                    key,
                };
                let shared = compute().await;
                // 先广播后摘除:跟随者要么 borrow 到结果,要么 changed() 醒来再看
                let _ = tx.send(Some(shared.clone()));
                shared
            };
            return shared;
        }
    }
}

/// 在飞登记守卫: Drop 即摘键(领导者正常完成与被取消两路都走这里)。
struct InflightGuard<'a> {
    map: &'a Mutex<HashMap<String, Arc<watch::Receiver<Option<SharedResponse>>>>>,
    key: &'a str,
}

impl Drop for InflightGuard<'_> {
    fn drop(&mut self) {
        self.map
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(self.key);
    }
}

/// 读面单飞中间件(挂业务聚合路由;路径闭集外零成本直通)。
pub async fn read_singleflight_middleware(
    State(singleflight): State<Arc<ReadSingleFlight>>,
    req: Request<Body>,
    next: Next,
) -> Response {
    let path = req.uri().path();
    if req.method() != axum::http::Method::GET || !SINGLEFLIGHT_PATHS.contains(&path) {
        return next.run(req).await;
    }
    // 键 = 路径 + 查询串 + 身份哈希(裸 Authorization 头哈希;原文不入键不落盘)
    let auth_hash = req.headers().get(header::AUTHORIZATION).map(|v| {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::hash::DefaultHasher::new();
        v.as_bytes().hash(&mut hasher);
        hasher.finish()
    });
    let key = format!(
        "{}?{}:{:?}",
        path,
        req.uri().query().unwrap_or(""),
        auth_hash
    );
    let shared = singleflight
        .get_or_compute(&key, || async {
            let resp = next.run(req).await;
            let (parts, body) = resp.into_parts();
            match axum::body::to_bytes(body, MAX_BUFFER_BODY).await {
                Ok(bytes) => {
                    let content_type = parts
                        .headers
                        .get(header::CONTENT_TYPE)
                        .cloned()
                        .unwrap_or_else(|| HeaderValue::from_static("application/json"));
                    Ok(Arc::new((parts.status, content_type, bytes)))
                }
                // 体超限/读体失败:本键不共享(跟随者自行重算);领导者回 500
                Err(_) => Err(()),
            }
        })
        .await;
    match shared {
        Ok(shared) => {
            let (status, content_type, bytes) = shared.as_ref();
            Response::builder()
                .status(*status)
                .header(header::CONTENT_TYPE, content_type.clone())
                .body(Body::from(bytes.clone()))
                .unwrap()
        }
        Err(()) => Response::builder()
            .status(StatusCode::INTERNAL_SERVER_ERROR)
            .body(Body::empty())
            .unwrap(),
    }
}
