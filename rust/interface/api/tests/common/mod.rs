//! 集成测试公共脚手架:内存 SQLite + 本地 mock 上游 + 种子数据 + JWT。
//! 复用 `build_app` 直连,验证网关端到端行为(BP §6.3 请求处理流程)。

#![allow(dead_code)]

use axum::routing::{get, post};
use axum::Router;
use hermes_core_drivers::Driver;
use hermes_router_account::jwt::JwtService;
use hermes_router_gateway::{
    config::Config,
    db::{channel_endpoints, channels, physical_models, users, virtual_models},
    db_init, AppState,
};
use serde_json::{json, Value};
use sqlx::SqlitePool;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

/// 测试配置:内存库 + 固定 JWT 密钥 + 环回上游放行。
pub fn test_config(db_path: &str) -> Config {
    Config {
        bind_addr: "127.0.0.1".into(),
        port: 0,
        database_url: db_path.to_string(),
        jwt_secret_hex: "b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2".into(),
        jwt_secret_old_hex: None,
        channel_secret: "abababababababababababababababababababababababababababababababab".into(),
        channel_secret_source: "explicit".into(),
        static_dir: String::new(),
        environment: "test".into(),
        deployment_role: "standalone".into(),
        trusted_proxies: Vec::new(),
        metrics_token: String::new(),
        db_max_connections: 1,
        db_busy_timeout_ms: 5000,
        // UNTRIBIUM_V1 F6:测试缺省不限(准入语义由 untribium_admission 专项覆盖)
        // HARMONY_V1 D7:集成测试默认不发 redirect_uri(GitHub 兜底语义);
        // redirect_uri 行为用例自行构造 Config 覆盖
        public_base_url: None,
        console_base_url: None,
        cors_allowed_origins: Vec::new(),
        webui_enabled: true,
    }
}

/// 建临时文件库并跑迁移(内存库在多连接下会丢 schema,故用临时文件)。
pub async fn setup_db() -> (SqlitePool, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("test.db");
    let path_str = path.to_string_lossy().to_string();
    let cfg = test_config(&path_str);
    let pool = db_init::init_pool(&cfg).await.unwrap();
    db_init::init_fresh_database(&cfg).await.unwrap();
    // RUBIDIUM_V1 D6(V365):与生产 bootstrap 装配序同形 —— init_fresh_database 已把
    // 内置 40 键种入 client_whitelist,此处热重建注册表快照(旧形态靠注册表
    // 冷启动内置面兜底,兜底已退役 ⇒ 分类仅以表 active 行为准,不 reload 即空面)。
    hermes_router_usage_sqlite::client_registry::reload(&pool)
        .await
        .unwrap();

    // HARMONY_V1 D9:默认关闭 auth 面节流(既有测试密集打 /auth/*,IP 恒
    // 127.0.0.1 会误触 429);节流行为用例在 auth_throttle.rs 自行开启。
    sqlx::query(
        "INSERT INTO system_settings(key, value, updated_at) VALUES ('auth_rate_limit_rpm', '0', 'test') \
         ON CONFLICT(key) DO UPDATE SET value = '0'",
    )
    .execute(&pool)
    .await
    .unwrap();
    // FERRUM_V1 D3(102):`legacy_vendor_drivers_enabled` 键整链删除(设置/代码/
    // 迁移三面零残留),此处不再注入 —— 测试面自 `retired_channel_create` 夹具
    // 走 owner 必填 + protocols 形态(见本文件同名 fixture)。
    (pool, dir)
}

/// STACK_V1 TY-03:单实体写信封取本体,并**同时**断言契约的两半
/// (ATLAS D3 = `{ <entity>: v }`):
/// ① 顶层恰一枚键(旧形态的 `"ok": true` 之类兼容位即红);
/// ② 键名 == 实体名(漏包 = 裸形,同样即红)。
/// 失败消息打**整个响应** ⇒ 「键名错 / 漏包 / 多兼容位」一眼可辨,
/// 不会退化成「某字段是 Null」那种绕远失败。
pub fn unw(v: &Value, key: &str) -> Value {
    envelope(v, key).clone()
}

/// STACK_V1 TY-03:只断契约、不消费本体值的写点。
/// 写响应后续无人读时用它 —— 否则 [`unw`] 的返回值会背上 unused-variable。
pub fn assert_envelope(v: &Value, key: &str) {
    envelope(v, key);
}

/// 两半判据的唯一实现(取值与只断言共用,防两条臂各漂移一套尺)。
fn envelope<'a>(v: &'a Value, key: &str) -> &'a Value {
    let obj = v
        .as_object()
        .unwrap_or_else(|| panic!("单实体写响应应为信封对象 {{ {key}: … }};实际 = {v}"));
    let keys: Vec<&str> = obj.keys().map(String::as_str).collect();
    assert_eq!(keys, [key], "信封应恰一枚顶层键 {key};实际 = {v}");
    &obj[key]
}

/// RADON_V1 测试夹具:为历史渠道补一条平台实例(执行腿唯一锚)。
/// 生产写路径只经 `/admin/provider-instances`;测试种子需要「可路由」语义时用它。
pub async fn ensure_instance(pool: &SqlitePool, channel_id: i64) {
    ensure_instance_with_driver(pool, channel_id, "custom").await;
}

pub async fn ensure_instance_with_driver(pool: &SqlitePool, channel_id: i64, driver_name: &str) {
    let slug: String = sqlx::query_scalar("SELECT slug FROM channels WHERE id = ?")
        .bind(channel_id)
        .fetch_one(pool)
        .await
        .unwrap();
    // CALIFORNIUM_V1 D7(CF-18①):`provider_instances.base_url` 列已退役 ——
    // 夹具不再写快照(读面 = 首个启用接入点派生,单源 channel_endpoints)。
    let now = hermes_router_gateway::db::now_epoch();
    sqlx::query(
        "INSERT OR IGNORE INTO provider_instances \
         (instance_uid, slug, display_name, driver_name, channel_id, config, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, '{}', ?, ?)",
    )
    // DUBNIUM_V1 D4:夹具行与生产写入同源派生专业 ID(迁移 137 只背填存量行)。
    .bind(hermes_router_gateway::db::provider_instances::new_instance_uid())
    .bind(format!("test-instance-{channel_id}"))
    .bind(&slug)
    .bind(driver_name)
    .bind(channel_id)
    .bind(now)
    .bind(now)
    .execute(pool)
    .await
    .unwrap();
}

/// 临时库文件路径(用于二次构造 Config 指向同一库)。
pub fn pool_path(dir: &tempfile::TempDir) -> String {
    dir.path().join("test.db").to_string_lossy().to_string()
}

/// 构造仅含 openai 驱动的应用状态(CHANNEL_V1 D2:驱动无凭据;上游指向由渠道配置)。
/// 测试侧经 inventory 按 manifest 名取驱动;bundle 作为 dev-dependency 强制链接全部驱动。
use hermes_driver_bundle as _;
use hermes_router_driver_bundle as _;

pub fn driver_by_name_with_client(
    name: &str,
    client: reqwest::Client,
) -> std::sync::Arc<dyn hermes_core_drivers::Driver> {
    // 强制链接 bundle(其 extern crate 触发各驱动 inventory 注册)
    hermes_router_driver_bundle::link();
    hermes_driver_bundle::link();
    let reg = hermes_core_drivers::registrations()
        .find(|r| r.manifest.name == name)
        .unwrap_or_else(|| panic!("driver {name} not registered; is driver-bundle linked?"));
    (reg.build)(client)
}

pub fn driver_by_name(name: &str) -> std::sync::Arc<dyn hermes_core_drivers::Driver> {
    driver_by_name_with_client(name, reqwest::Client::new())
}

pub fn drivers_by_name(names: &[&str]) -> Vec<std::sync::Arc<dyn hermes_core_drivers::Driver>> {
    names.iter().map(|n| driver_by_name(n)).collect()
}

pub async fn build_state(pool: SqlitePool, cfg: Config, _upstream_base: String) -> AppState {
    // RECTIFY_V3 D12:与生产同源 —— custom 厂商驱动(内部委托协议脚手架)
    let state = AppState::new(pool, cfg, vec![driver_by_name("custom")]);
    // 生产由 bootstrap 装载 GatewaySnapshot;测试同样在构造后装载一次,
    // 否则设置上限/错误登记簿/归因规则仍是 fallback 默认值。
    state.platform.reload_gateway_settings().await;
    state
}

/// 以显式驱动集合构造应用状态(FULL_V1:openai-responses 等新驱动集成用)。
pub async fn build_state_with_drivers(
    pool: SqlitePool,
    cfg: Config,
    drivers: Vec<Arc<dyn Driver>>,
) -> AppState {
    let state = AppState::new(pool, cfg, drivers);
    state.platform.reload_gateway_settings().await;
    state
}

/// 启动 mock 上游(OpenAI chat/completions 形态),返回 base_url 与命中计数。
pub struct MockUpstream {
    pub base_url: String,
    pub hits: Arc<AtomicUsize>,
    /// 最近一次请求的 User-Agent 头(渠道自定义 UA 贯通断言,HARDEN_V1 T1.5)
    pub last_user_agent: Arc<std::sync::Mutex<Option<String>>>,
    /// 最近一次请求体(TRANSPARENT_V1 透传断言:上游收到的原始 JSON)
    pub last_body: Arc<std::sync::Mutex<Value>>,
    /// 最近一次请求的全部头(SELENIUM_V1 D8 判据:上游收到的**凭证载体**由渠道凭据
    /// 决定,与客户端用的是 `Authorization` / `x-goog-api-key` / `?key=` 哪一腿无关)。
    pub last_headers: Arc<std::sync::Mutex<Vec<(String, String)>>>,
    _handle: tokio::task::JoinHandle<()>,
}

/// mock 行为:content 由请求 model 决定,便于断言路由到哪台物理模型。
pub async fn spawn_mock_upstream(mode: MockMode) -> MockUpstream {
    let hits = Arc::new(AtomicUsize::new(0));
    let hits2 = hits.clone();
    let last_ua: Arc<std::sync::Mutex<Option<String>>> = Arc::new(std::sync::Mutex::new(None));
    let ua_post = last_ua.clone();
    let ua_get = last_ua.clone();
    let last_body: Arc<std::sync::Mutex<Value>> = Arc::new(std::sync::Mutex::new(Value::Null));
    let body_post = last_body.clone();
    let last_headers: Arc<std::sync::Mutex<Vec<(String, String)>>> =
        Arc::new(std::sync::Mutex::new(Vec::new()));
    let hdrs_post = last_headers.clone();
    let app = Router::new()
        .route(
            "/{*path}",
            post(
                move |headers: axum::http::HeaderMap, JsonBody(body): JsonBody| {
                    let hits = hits2.clone();
                    let ua = ua_post.clone();
                    let cap = body_post.clone();
                    let hdrs = hdrs_post.clone();
                    async move {
                        *ua.lock().unwrap() = headers
                            .get(axum::http::header::USER_AGENT)
                            .and_then(|v| v.to_str().ok().map(String::from));
                        *hdrs.lock().unwrap() = headers
                            .iter()
                            .map(|(k, v)| {
                                (k.as_str().to_string(), v.to_str().unwrap_or("").to_string())
                            })
                            .collect();
                        *cap.lock().unwrap() = body.clone();
                        hits.fetch_add(1, Ordering::SeqCst);
                        // ORION 收口:Slow 模式先延迟再按 Ok 语义响应(并发闸饱和用例
                        // 需要首请求占住闸槽的窗口)。GALLIUM:StreamSlow(AC-06 的
                        // 建连+TTFB 段)与 SlowClient400(AC-09 的尝试耗时)同址延迟。
                        if matches!(
                            mode,
                            MockMode::Slow | MockMode::StreamSlow | MockMode::SlowClient400
                        ) {
                            tokio::time::sleep(std::time::Duration::from_millis(400)).await;
                        }
                        mode.respond(&body)
                    }
                },
            ),
        )
        // GET /models:渠道 test/sync 的模型目录数据源(PORTAL_V2 T3.6)
        .route(
            "/models",
            get(move |headers: axum::http::HeaderMap| {
                let ua = ua_get.clone();
                async move {
                    *ua.lock().unwrap() = headers
                        .get(axum::http::header::USER_AGENT)
                        .and_then(|v| v.to_str().ok().map(String::from));
                    axum::Json(json!({
                        "object": "list",
                        "data": [
                            {"id": "mock-a", "object": "model", "owned_by": "mock"},
                            // mock-b 携上游元数据:VERTEX D1 后**仅价格参考被采信**
                            // (context_length / architecture 模态 = 解析器零感知,
                            // 实证目录链路对退役字段免疫)
                            {"id": "mock-b", "object": "model", "owned_by": "mock",
                             "context_length": 128000,
                             "architecture": {"input_modalities": ["text", "image"],
                                              "output_modalities": ["text"]},
                             "pricing": {"prompt": "0.000001", "completion": "0.000002"}},
                            {"id": "mock-c", "object": "model", "owned_by": "mock"}
                        ]
                    }))
                }
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    MockUpstream {
        base_url: format!("http://{addr}"),
        hits,
        last_user_agent: last_ua,
        last_body,
        last_headers,
        _handle: handle,
    }
}

#[derive(Clone, Copy)]
pub enum MockMode {
    /// 正常返回,固定 usage(10/8)
    Ok,
    /// 富信封:多候选(n=2)+ logprobs + usage 细节(FULL_V1 T1.2 无损断言)
    Rich,
    /// 返回 500(触发 failover)
    Fail,
    /// 慢响应:延迟 400ms 后按 Ok 语义返回(ORION 收口:并发闸饱和用例)
    Slow,
    /// CADMIUM_V1 R6:生产实证的**容量类 4xx**(400 + 「at its concurrency limit」)
    /// —— 旧判据(只看状态码)一律终结,新判据必须换腿(AC-08)。
    Capacity4xx,
    /// CADMIUM_V1 R6:错误体**不是方言信封**(FastAPI `{"detail":{…}}` 形 ×131 /
    /// 反代 HTML ×4)⇒ 归域名 + 原文不占 message 位(AC-14)。
    NonEnvelope,
    /// CADMIUM_V1 R7:流先送内容帧与 usage 帧、**再断连接**(生产实证的半途失败形状)。
    /// 旧形态半途错误后收尾记账跑不到 ⇒ 行记 SUCCESS 且 usage 丢失(AC-07 的输入面)。
    StreamBreak,
    /// CADMIUM_V1 V-017:200 + **完整正文但整份无 usage**(免费/边缘代理常见形态)
    /// ⇒ 旧形态按 0 token 计费 0 落账,而客户端拿到全文(AC-25 的输入面)。
    NoUsage,
    /// GALLIUM_V1 AC-06:先延迟再正常流式收尾 —— TTFT 锚点用例的输入面。
    /// 旧锚点(响应头已收)测到 ttft≈0;新锚点(出站发送)必须含该延迟段。
    StreamSlow,
    /// GALLIUM_V1 AC-09:先延迟再回普通 4xx(非容量话术 ⇒ 不换腿,inline 落账)
    /// —— 失败行 attempt_ms(= latency_ms)用例的输入面。
    SlowClient400,
    /// MOSCOVIUM_V1 D3(令③):**立即**回未分类 400(无延迟;重匹配负控输入面)。
    Client400,
    /// GALLIUM_V1 AC-17:首帧内容后**挂起不收尾** —— 客户端断连估算档的输入面。
    StreamHang,
    /// INDIUM_V1 D3/D1-b(AC-08/AC-09 输入面):**role-only 空 delta 首帧** →
    /// 150ms 后内容帧 → `[DONE]`,整份无 usage。旧帧启发把首帧判成首字
    /// (ttft 谎报);旧收尾径对无 usage 写零(成功但零量)。
    NoUsageStream,
    /// TELLURIUM_V1:402 余额/配额耗尽(凭证或账号停用输入面)。
    PaymentRequired,
    /// TELLURIUM_V1:模型 0 返 404 model missing,其余模型正常(模型级熔断隔离输入面)。
    ModelNotFoundFirst,
    /// FENCE_V1:首候选模型返回 400 内容策略拒答,其余模型正常(拒答回退输入面)。
    ContentPolicyFirst,
    /// FENCE_V1:首候选模型返回 200 语义拒答(refusal),其余模型正常。
    Refusal200First,
}

impl MockMode {
    fn respond(self, body: &Value) -> axum::response::Response {
        use axum::response::IntoResponse;
        match self {
            // Slow 的延迟在调用方 handler 中完成;响应体语义 = Ok
            MockMode::Slow => MockMode::Ok.respond(body),
            MockMode::Fail => with_upstream_rid(
                (
                    axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({"error": {"message": "boom", "type": "server_error", "param": null, "code": null}})),
                )
                    .into_response(),
            ),
            // CADMIUM_V1 R6:容量事实写在 4xx 里(生产原话形状),旧判据按客户端错
            // 误终结 ⇒ AC-08 的输入面。
            MockMode::Capacity4xx => (
                axum::http::StatusCode::BAD_REQUEST,
                Json(json!({"error": {
                    "message": "Model 'mock-a' is at its concurrency limit (8); please retry later",
                    "type": "invalid_request_error", "param": null, "code": null,
                }})),
            )
                .into_response(),
            // CADMIUM_V1 R6:JSON 但**没有顶层 error 键**(FastAPI `{"detail":…}` 形)
            // ⇒ 方言信封解析判「看不懂」;原文只准进诊断位,不得当 message(AC-14)。
            MockMode::NoUsage => {
                let model = body.get("model").and_then(Value::as_str).unwrap_or("?");
                // 40 字符正文 ⇒ 估算档 = 10 token(字符/4,与流式腿同式)
                let text = "x".repeat(40);
                Json(json!({
                    "id": "chatcmpl-nousage", "object": "chat.completion", "created": 1,
                    "model": model,
                    "choices": [{"index": 0, "message": {"role": "assistant", "content": text},
                                "logprobs": null, "finish_reason": "stop"}],
                }))
                    .into_response()
            }
            MockMode::StreamBreak => {
                let model = body.get("model").and_then(Value::as_str).unwrap_or("?").to_string();
                let head = bytes::Bytes::from(format!(
                    "data: {}\n\n",
                    json!({"id":"chatcmpl-1","object":"chat.completion.chunk","created":1,"model":model,
                           "choices":[{"index":0,"delta":{"content":"hi"},"finish_reason":null}]})
                ));
                let tail = bytes::Bytes::from(format!(
                    "data: {}\n\n",
                    json!({"id":"chatcmpl-1","object":"chat.completion.chunk","created":1,"model":model,
                           "choices":[],"usage":{"prompt_tokens":10,"completion_tokens":8,"total_tokens":18}})
                ));
                // 帧间必须真等:同步就绪的流会让 hyper 在写出响应头之前就轮到尾端
                // 错误 ⇒ 连接在首字节前关闭,客户端拿到的是「上游不可达」而非半途断流
                // (实测 502 upstream_transport)。间隔后首帧已刷出 = 生产形状。
                let stream = async_stream::stream! {
                    yield Ok::<_, std::io::Error>(head);
                    tokio::time::sleep(std::time::Duration::from_millis(120)).await;
                    yield Ok(tail);
                    tokio::time::sleep(std::time::Duration::from_millis(120)).await;
                    yield Err(std::io::Error::new(
                        std::io::ErrorKind::ConnectionReset,
                        "mock: reset mid-stream",
                    ));
                };
                (
                    [(axum::http::header::CONTENT_TYPE, "text/event-stream")],
                    axum::body::Body::from_stream(stream),
                )
                    .into_response()
            }
            // GALLIUM_V1 AC-06:延迟发生在**响应头之前**(建连+TTFB 段的真实替身)
            MockMode::StreamSlow => {
                let model = body.get("model").and_then(Value::as_str).unwrap_or("?").to_string();
                let sse = format!(
                    "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
                    json!({"id":"chatcmpl-1","object":"chat.completion.chunk","created":1,"model":model,"choices":[{"index":0,"delta":{"content":"hi"},"finish_reason":null}]}),
                    json!({"id":"chatcmpl-1","object":"chat.completion.chunk","created":1,"model":model,"choices":[],"usage":{"prompt_tokens":10,"completion_tokens":8,"total_tokens":18}}),
                );
                let stream = async_stream::stream! {
                    yield Ok::<_, std::io::Error>(bytes::Bytes::from(sse));
                };
                (
                    [(axum::http::header::CONTENT_TYPE, "text/event-stream")],
                    axum::body::Body::from_stream(stream),
                )
                    .into_response()
            }
            // GALLIUM_V1 AC-09:延迟 + 非「换腿」4xx ⇒ inline 落账,latency_ms = 尝试实测
            MockMode::SlowClient400 => with_upstream_rid(
                (
                    axum::http::StatusCode::BAD_REQUEST,
                    Json(json!({"error": {"message": "This model's maximum context length is exceeded",
                                "type": "invalid_request_error", "param": null, "code": null}})),
                )
                    .into_response(),
            ),
            // MOSCOVIUM_V1 D3(令③):立即回**未分类** 400(无容量/模型话术 ⇒
            // 类别 = Unknown)—— 旧判据终结透传,令③「上游有应答 ⇒ 非 200 一律
            // 重匹配」的负控输入面(对照腿 = Ok)。
            MockMode::Client400 => with_upstream_rid(
                (
                    axum::http::StatusCode::BAD_REQUEST,
                    Json(json!({"error": {"message": "unrecognized upstream wording xyz",
                                "type": "invalid_request_error", "param": null, "code": null}})),
                )
                    .into_response(),
            ),
            // GALLIUM_V1 AC-17:首帧后挂起 —— 测试侧收到首帧即弃体(= 客户端断连)
            MockMode::StreamHang => {
                let model = body.get("model").and_then(Value::as_str).unwrap_or("?").to_string();
                let head = bytes::Bytes::from(format!(
                    "data: {}\n\n",
                    json!({"id":"chatcmpl-1","object":"chat.completion.chunk","created":1,"model":model,
                           "choices":[{"index":0,"delta":{"content":"hi"},"finish_reason":null}]})
                ));
                let stream = async_stream::stream! {
                    yield Ok::<_, std::io::Error>(head);
                    std::future::pending::<()>().await;
                };
                (
                    [(axum::http::header::CONTENT_TYPE, "text/event-stream")],
                    axum::body::Body::from_stream(stream),
                )
                    .into_response()
            }
            // INDIUM_V1 D3/D1-b:role-only 首帧与内容帧之间真等 150ms ⇒
            // ttft 断言可判「取的是内容帧时刻」;内容 11 字符 ⇒ 估算 = 2 token。
            MockMode::NoUsageStream => {
                let model = body.get("model").and_then(Value::as_str).unwrap_or("?").to_string();
                let role_only = bytes::Bytes::from(format!(
                    "data: {}\n\n",
                    json!({"id":"chatcmpl-1","object":"chat.completion.chunk","created":1,"model":model,
                           "choices":[{"index":0,"delta":{"role":"assistant","content":""},"finish_reason":null}]})
                ));
                let content = bytes::Bytes::from(format!(
                    "data: {}\n\ndata: [DONE]\n\n",
                    json!({"id":"chatcmpl-1","object":"chat.completion.chunk","created":1,"model":model,
                           "choices":[{"index":0,"delta":{"content":"hello world"},"finish_reason":"stop"}]})
                ));
                let stream = async_stream::stream! {
                    yield Ok::<_, std::io::Error>(role_only);
                    tokio::time::sleep(std::time::Duration::from_millis(150)).await;
                    yield Ok(content);
                };
                (
                    [(axum::http::header::CONTENT_TYPE, "text/event-stream")],
                    axum::body::Body::from_stream(stream),
                )
                    .into_response()
            }
            MockMode::PaymentRequired => with_upstream_rid(
                (
                    axum::http::StatusCode::PAYMENT_REQUIRED,
                    Json(json!({"error": {
                        "message": "You exceeded your current quota, please check your plan and billing details",
                        "type": "insufficient_quota", "param": null, "code": "insufficient_quota",
                    }})),
                )
                    .into_response(),
            ),
            MockMode::ModelNotFoundFirst => {
                let model = body.get("model").and_then(Value::as_str).unwrap_or("?");
                if model.ends_with("-0") {
                    with_upstream_rid(
                        (
                            axum::http::StatusCode::NOT_FOUND,
                            Json(json!({"error": {
                                "message": format!("The model '{model}' does not exist or is not supported"),
                                "type": "invalid_request_error", "param": null, "code": "model_not_found",
                            }})),
                        )
                            .into_response(),
                    )
                } else {
                    MockMode::Ok.respond(body)
                }
            }
            MockMode::ContentPolicyFirst => {
                let model = body.get("model").and_then(Value::as_str).unwrap_or("?");
                if model.ends_with("-0") {
                    with_upstream_rid(
                        (
                            axum::http::StatusCode::BAD_REQUEST,
                            Json(json!({"error": {
                                "message": "The request was rejected by the provider's content policy",
                                "type": "invalid_request_error", "param": null, "code": "content_policy_violation",
                            }})),
                        )
                            .into_response(),
                    )
                } else {
                    MockMode::Ok.respond(body)
                }
            }
            MockMode::Refusal200First => {
                let model = body.get("model").and_then(Value::as_str).unwrap_or("?");
                if model.ends_with("-0") {
                    with_upstream_rid(
                        Json(json!({
                            "id": "chatcmpl-refusal",
                            "object": "chat.completion",
                            "created": 1,
                            "model": model,
                            "choices": [{"index":0,"message":{"role":"assistant","content":null,"refusal":"I cannot help with that."},"logprobs":null,"finish_reason":"stop"}],
                            "usage": {"prompt_tokens":10,"completion_tokens":3,"total_tokens":13},
                        }))
                            .into_response(),
                    )
                } else {
                    MockMode::Ok.respond(body)
                }
            }
            MockMode::NonEnvelope => (
                axum::http::StatusCode::BAD_GATEWAY,
                Json(json!({"detail": {"error": {"message": "upstream exploded via proxy"}}})),
            )
                .into_response(),
            MockMode::Rich => {
                let model = body.get("model").and_then(Value::as_str).unwrap_or("?");
                Json(json!({
                    "id": "chatcmpl-rich",
                    "object": "chat.completion",
                    "created": 42,
                    "model": model,
                    "choices": [
                        {"index":0,"message":{"role":"assistant","content":"first","refusal":null},
                         "logprobs":{"content":[{"token":"a","logprob":-0.1,"top_logprobs":[]}]},"finish_reason":"stop"},
                        {"index":1,"message":{"role":"assistant","content":"second"},"logprobs":null,"finish_reason":"length"}
                    ],
                    "usage": {"prompt_tokens":10,"completion_tokens":8,"total_tokens":18,
                              "completion_tokens_details":{"reasoning_tokens":3}},
                    "system_fingerprint": "fp_1",
                }))
                .into_response()
            }
            MockMode::Ok => {
                // MENDELEVIUM_V1 D8(MD-G4):Embeddings 请求(input 特征)→ 官方信封
                if body.get("input").is_some() && body.get("messages").is_none() {
                    let model = body.get("model").and_then(Value::as_str).unwrap_or("?");
                    return with_upstream_rid(
                        Json(json!({
                            "object": "list",
                            "data": [{"object": "embedding", "index": 0,
                                      "embedding": [0.1, 0.2, 0.3]}],
                            "model": model,
                            "usage": {"prompt_tokens": 7, "total_tokens": 7},
                        }))
                        .into_response(),
                    );
                }
                // PORTAL_V1:Images 请求(prompt 特征)→ 官方 Images 信封,3 张 + usage
                if body.get("prompt").is_some() {
                    let n = body.get("n").and_then(Value::as_u64).unwrap_or(3).max(1) as usize;
                    let data: Vec<Value> = (0..n)
                        .map(|i| json!({"url": format!("https://img.example/{i}.png")}))
                        .collect();
                    return Json(json!({
                        "created": 1757000000u64,
                        "data": data,
                        "usage": {"prompt_tokens": 4, "completion_tokens": 0, "total_tokens": 4},
                    }))
                    .into_response();
                }
                let model = body.get("model").and_then(Value::as_str).unwrap_or("?");
                let stream = body.get("stream").and_then(Value::as_bool).unwrap_or(false);
                if stream {
                    let sse = format!(
                        "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
                        json!({"id":"chatcmpl-1","object":"chat.completion.chunk","created":1,"model":model,"choices":[{"index":0,"delta":{"content":"hi"},"finish_reason":null}]}),
                        json!({"id":"chatcmpl-1","object":"chat.completion.chunk","created":1,"model":model,"choices":[],"usage":{"prompt_tokens":10,"completion_tokens":8,"total_tokens":18}}),
                    );
                    (
                        [(axum::http::header::CONTENT_TYPE, "text/event-stream")],
                        sse,
                    )
                        .into_response()
                } else {
                    with_upstream_rid(
                        Json(json!({
                            "id": "chatcmpl-1",
                            "object": "chat.completion",
                            "created": 1,
                            "model": model,
                            "choices": [{"index":0,"message":{"role":"assistant","content":"hello"},"logprobs":null,"finish_reason":"stop"}],
                            "usage": {"prompt_tokens":10,"completion_tokens":8,"total_tokens":18,
                                  "prompt_tokens_details":{"cached_tokens":6}},
                        }))
                        .into_response(),
                    )
                }
            }
        }
    }
}

/// 给 mock 应答贴上上游追踪单号(GERMANIUM_V1 AC-02 / V156)。
///
/// 真实上游(OpenAI/Anthropic/Azure/中转代理)一律回该头 —— 不贴它,采集链就
/// 没有可失败性:删掉驱动的采头一行,断言当场红。
pub fn with_upstream_rid(mut r: axum::response::Response) -> axum::response::Response {
    r.headers_mut().insert(
        axum::http::HeaderName::from_static("x-request-id"),
        axum::http::HeaderValue::from_static("mock-upstream-rid-1"),
    );
    r
}

/// 极简 JSON body 提取器(mock 用)。
pub struct JsonBody(pub Value);
use axum::extract::FromRequest;
use axum::response::IntoResponse;
use axum::Json;
impl<S: Send + Sync> FromRequest<S> for JsonBody {
    type Rejection = axum::response::Response;
    async fn from_request(req: axum::extract::Request, state: &S) -> Result<Self, Self::Rejection> {
        // RHENIUM_V1 T4:原样中继腿(multipart)也走同一 mock —— 非 JSON 体记 Null,
        // 不再由 axum 的 Json 提取器回 415(那样会把测试里的正常请求变成客户端错误)。
        let bytes = axum::body::Bytes::from_request(req, state)
            .await
            .map_err(|e| e.into_response())?;
        let v = serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null);
        Ok(JsonBody(v))
    }
}

/// mock 上游(Responses 方言,FULL_V1 T3.5):非流式回 Responses JSON,
/// 流式回 Responses SSE 事件;记录最近一次请求体供翻译断言。
pub struct MockResponsesUpstream {
    pub base_url: String,
    pub last_body: Arc<std::sync::Mutex<Value>>,
    _handle: tokio::task::JoinHandle<()>,
}

pub async fn spawn_mock_responses_upstream() -> MockResponsesUpstream {
    let last_body: Arc<std::sync::Mutex<Value>> = Arc::new(std::sync::Mutex::new(Value::Null));
    let captured = last_body.clone();
    let app = Router::new().route(
        "/{*path}",
        post(move |JsonBody(body): JsonBody| {
            let captured = captured.clone();
            async move {
                use axum::response::IntoResponse;
                *captured.lock().unwrap() = body.clone();
                let model = body.get("model").and_then(Value::as_str).unwrap_or("?").to_string();
                let stream = body.get("stream").and_then(Value::as_bool).unwrap_or(false);
                if stream {
                    let sse = format!(
                        "data: {}\n\ndata: {}\n\ndata: {}\n\n",
                        json!({"type": "response.created", "response": {"id": "resp_9", "model": model, "created_at": 1717000000.0}}),
                        json!({"type": "response.output_text.delta", "delta": {"text": "hello"}}),
                        json!({"type": "response.completed", "response": {"id": "resp_9", "status": "completed", "usage": {"input_tokens": 10, "output_tokens": 8}}}),
                    );
                    (
                        [(axum::http::header::CONTENT_TYPE, "text/event-stream")],
                        sse,
                    )
                        .into_response()
                } else {
                    Json(json!({
                        "id": "resp_1", "object": "response", "created_at": 1717000000,
                        "status": "completed", "model": model,
                        "output": [{"type": "message", "content": [
                            {"type": "output_text", "text": "hi from responses"}
                        ]}],
                        "usage": {"input_tokens": 9, "output_tokens": 7,
                                  "output_tokens_details": {"reasoning_tokens": 2}},
                    }))
                    .into_response()
                }
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    MockResponsesUpstream {
        base_url: format!("http://{addr}"),
        last_body,
        _handle: handle,
    }
}

/// mock 上游(Anthropic Messages 方言,FULL_V1 T4.4):非流式回 Anthropic JSON,
/// 流式回 Anthropic SSE 事件;记录最近一次请求体供翻译断言。
pub struct MockAnthropicUpstream {
    pub base_url: String,
    pub last_body: Arc<std::sync::Mutex<Value>>,
    _handle: tokio::task::JoinHandle<()>,
}

pub async fn spawn_mock_anthropic_upstream() -> MockAnthropicUpstream {
    let last_body: Arc<std::sync::Mutex<Value>> = Arc::new(std::sync::Mutex::new(Value::Null));
    let captured = last_body.clone();
    let app = Router::new().route(
        "/{*path}",
        post(move |JsonBody(body): JsonBody| {
            let captured = captured.clone();
            async move {
                use axum::response::IntoResponse;
                *captured.lock().unwrap() = body.clone();
                let model = body.get("model").and_then(Value::as_str).unwrap_or("?").to_string();
                let stream = body.get("stream").and_then(Value::as_bool).unwrap_or(false);
                if stream {
                    let sse = format!(
                        "data: {}\n\ndata: {}\n\ndata: {}\n\ndata: {}\n\ndata: {}\n\n",
                        json!({"type": "message_start", "message": {"id": "msg_9", "model": model, "usage": {"input_tokens": 10}}}),
                        json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}}),
                        json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "hello"}}),
                        json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": 8}}),
                        json!({"type": "message_stop"}),
                    );
                    (
                        [(axum::http::header::CONTENT_TYPE, "text/event-stream")],
                        sse,
                    )
                        .into_response()
                } else {
                    Json(json!({
                        "id": "msg_1", "type": "message", "role": "assistant",
                        "model": model,
                        "content": [{"type": "text", "text": "hi from anthropic"}],
                        "stop_reason": "end_turn",
                        "usage": {"input_tokens": 9, "output_tokens": 7},
                    }))
                    .into_response()
                }
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    MockAnthropicUpstream {
        base_url: format!("http://{addr}"),
        last_body,
        _handle: handle,
    }
}

/// 种子:注册驱动目录 + 渠道(接入点=mock 上游) + 物理模型 + 虚拟模型 + 路由 + 套餐 + 用户 + 订阅。
/// LUTETIUM_V2 D3(令①⑨;ADR-LU-04):给**自行建档**的用例注资 ——
/// 推理前有预授权冻结,钱包为空的用户会拿到 402(这是产品语义,不是缺陷)。
/// `seed_full*` 系列的夹具已内置注资,本助手供不走那套夹具的用例使用。
pub async fn fund_wallet(pool: &SqlitePool, user_id: &str, micros: i64) {
    // PLUTONIUM_V1 压力冒烟整改(P0-01):夹具注资必须与生产同口径(钱包 + 复式
    // 账本同事务同额),否则夹具用户的消费扣款只在旧钱包生效、账本腿回滚 ——
    // 测到的不是生产路径。对冲账户 = PLATFORM_EQUITY(与 091 期初背书同语义)。
    // 夹具注资 = 用户钱包 + 账本 USER_WALLET 腿;平台侧无独立钱包。
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
    hermes_router_gateway::db::wallet::adjust_with_ledger_tx(
        &mut tx,
        user_id,
        micros,
        "topup",
        "test fixture funding (PLUTONIUM_V1)",
        None,
        hermes_router_gateway::db::wallet::LedgerTxnType::Adjustment,
        "wallet_adjust",
        "PLATFORM_EQUITY",
        hermes_router_gateway::db::TimeStamp::now(),
    )
    .await
    .unwrap()
    .unwrap();
    tx.commit().await.unwrap();
}

/// 夹具默认注资额($1,000,000 micro-USD 域内的 1e12):足够覆盖任何单测请求的
/// 预授权上限,又不至于让「余额不足」用例失去意义(那些用例显式精调余额)。
pub const FIXTURE_FUNDING_MICROS: i64 = 1_000_000_000_000;

/// LUTETIUM_V2 D2(令⑦⑧;ADR-LU-03):夹具侧写「超限后行为」开关。
///
/// `false` = 限额用满即 429(限制始终生效)—— 断言 429 的用例必须先关这个
/// 开关:出厂缺省是 `true`(按标准价继续 = 该请求降级为按量档),这正是
/// 令⑦「默认启用」的语义,不是缺陷。
pub async fn set_over_limit_standard_billing(_pool: &SqlitePool, _user_id: &str, _on: bool) {}

pub struct Seed {
    pub user_id: String,
    pub plan_id: i64,
    pub virtual_model_id: i64,
    pub physical_model_ids: Vec<i64>,
    pub channel_id: i64,
}

// ─── SUMMIT_V1 D1:限额测试助手(推理限额唯一事实源 = 订阅计划)───────────────

/// IRIDIUM_V1 令⑨：模型调用限额已物理删除 —— 本助手保留为**兼容空操作**
/// （存量用例仍调用它来「设定计划限额」），保证测试面无第二份限额实现。
pub async fn set_plan_rpm(_pool: &SqlitePool, _plan_id: i64, _rpm: i64) {}

// VERTEX_V1 D6:「内置默认计划」概念退役(无默认行、无回落锚),
// 原默认计划测试助手段随之一并删除。
pub async fn seed_full(
    pool: &SqlitePool,
    upstream_base: &str,
    _strategy: &str,
    n_physical: usize,
) -> Seed {
    seed_full_with_channel(pool, "custom", upstream_base, _strategy, n_physical).await
}

/// `vendor_name` 决定渠道提供商;接入点一律走渠道 base_url(CHANNEL_V1 §3.1)。
pub async fn seed_full_with_channel(
    pool: &SqlitePool,
    vendor_name: &str,
    upstream_base: &str,
    _strategy: &str,
    n_physical: usize,
) -> Seed {
    let user = users::register_auto(pool, "alice", Some("alice@example.com"), "hash")
        .await
        .unwrap();
    // LUTETIUM_V2 D3(令①⑨;ADR-LU-04):**预授权冻结需要余额** —— 推理调用前按
    // 上限估算冻结(402 拒付),所以集成夹具必须像真实用户那样先有钱。
    // 额度过大不为过:夹具断言的是「相对差额」(cost/实付/流水条数),不是余额本身;
    // 需要精确余额的用例自行 `wallet::adjust` 精调(见 wallet.rs / arsenic_subscription.rs)。
    // PLUTONIUM_V1 压力冒烟整改(P0-01):夹具注资走钱包+账本同事务(见 fund_wallet)。
    fund_wallet(pool, &user.id, FIXTURE_FUNDING_MICROS).await;
    // CALIBER_V1:计费基准价 = USD/1M(input 10 / output 30 / cache 2);
    // 几乎所有集成测试的 cost 断言按此基准推导(§8.1)。
    // PRISM_V1 D1:倍率缺省 1.0(有效价 = 单价,cost 断言不受影响)。
    // UNQUADPENTIUM_V1 令⑪:routing_strategy 列退役,创建不再携带策略身份
    // (路由身份 = routing_policy_id,NULL = 缺省 priority_weight)。
    let vm = virtual_models::create(
        pool, "my-gpt", "virtual", 10_000_000, 30_000_000, 2_000_000, "normal", true,
    )
    .await
    .unwrap();
    // FERRUM_V1 D3:vendor 表退役 —— 幂等复用按 slug 命中(如 admin_state 预置)。
    let channel = match channels::list(pool)
        .await
        .unwrap()
        .into_iter()
        .find(|c| c.slug == format!("{vendor_name}-test"))
    {
        Some(existing) => {
            // RECTIFY_V1:接入点驻子表(008),对齐最高优先接入点
            let eps = channel_endpoints::list_for_channel(pool, existing.id)
                .await
                .unwrap();
            match eps.first() {
                Some(ep) if ep.base_url != upstream_base => {
                    channel_endpoints::update(
                        pool,
                        existing.id,
                        ep.id,
                        Some(upstream_base),
                        None,
                        None,
                    )
                    .await
                    .unwrap();
                }
                None => {
                    channel_endpoints::create(pool, existing.id, upstream_base, 100, true)
                        .await
                        .unwrap();
                }
                _ => {}
            }
            channels::find_by_id(pool, existing.id)
                .await
                .unwrap()
                .unwrap()
        }
        None => {
            let ch = channels::create(
                pool,
                &format!("{vendor_name}-test"),
                &user.id,
                "",
                true,
                "[]",
            )
            .await
            .unwrap();
            channel_endpoints::create(pool, ch.id, upstream_base, 100, true)
                .await
                .unwrap();
            channels::find_by_id(pool, ch.id).await.unwrap().unwrap()
        }
    };
    ensure_instance_with_driver(pool, channel.id, vendor_name).await;
    let mut pm_ids = Vec::new();
    for i in 0..n_physical {
        let pm = physical_models::create(
            pool,
            channel.id,
            &format!("gpt-4o-{i}"),
            &json!({}),
            true,
            // NOBELIUM D3:上游模型零参数,创建面只收技术身份 + config + 启停
        )
        .await
        .unwrap();
        pm_ids.push(pm.id);
        virtual_models::create_route(pool, vm.id, pm.id, 100, i as i64, true)
            .await
            .unwrap();
    }
    Seed {
        user_id: user.id,
        plan_id: 0,
        virtual_model_id: vm.id,
        physical_model_ids: pm_ids,
        channel_id: channel.id,
    }
}

/// 兼容别名(存量测试迁移期保留)。
pub async fn seed_full_with_vendor(
    pool: &SqlitePool,
    vendor_name: &str,
    upstream_base: &str,
    _strategy: &str,
    n_physical: usize,
) -> Seed {
    seed_full_with_channel(pool, vendor_name, upstream_base, _strategy, n_physical).await
}

/// 为 user_id 签发 access token(APOGEE_V1:ver=0 匹配新注册用户的
/// token_version 缺省;改密/revoke 类断言经真实端点登录,不走本辅助)。
///
/// 2026-12-13: JWT 携 `sid`,鉴权关节逐请求校验会话行。测试 helper 在独立
/// 线程/运行时里补一行 `user_sessions`(幂等),调用点保持同步。
pub fn access_token(pool_state: &AppState, user_id: &str) -> String {
    access_token_with_version(pool_state, user_id, 0)
}

/// Same as [`access_token`] but signs an explicit `token_version` (V6 tests).
pub fn access_token_with_version(pool_state: &AppState, user_id: &str, version: i64) -> String {
    let sid = format!("test-session-{user_id}");
    let db_url = pool_state.business.config.database_url.clone();
    let uid = user_id.to_string();
    let sid_for_db = sid.clone();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("test session runtime");
        rt.block_on(async move {
            // A dedicated pool/connection: the test pool is capped at one
            // connection, so borrowing it from another runtime can time out.
            let pool = sqlx::SqlitePool::connect(&db_url)
                .await
                .expect("test session db");
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs() as i64;
            sqlx::query(
                "INSERT OR IGNORE INTO user_sessions \
                 (id, user_id, refresh_jti, user_agent, ip, created_at, last_seen_at, expires_at) \
                 VALUES (?, ?, 'test', 'test', '127.0.0.1', ?, ?, ?)",
            )
            .bind(&sid_for_db)
            .bind(&uid)
            .bind(now)
            .bind(now)
            .bind(now + 604_800)
            .execute(&pool)
            .await
            .expect("seed test session");
            pool.close().await;
        });
    })
    .join()
    .expect("seed test session thread");
    pool_state
        .platform
        .jwt
        .issue_access(user_id, version, &sid, 900)
        .unwrap()
}

/// Seed a session and return `(access, refresh)` for revocation/refresh tests.
pub async fn session_tokens(state: &AppState, user_id: &str, version: i64) -> (String, String) {
    let sid = format!("test-session-{user_id}");
    let jti = format!("test-jti-{user_id}");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    sqlx::query(
        "INSERT OR REPLACE INTO user_sessions \
         (id, user_id, refresh_jti, user_agent, ip, created_at, last_seen_at, expires_at) \
         VALUES (?, ?, ?, 'test', '127.0.0.1', ?, ?, ?)",
    )
    .bind(&sid)
    .bind(user_id)
    .bind(&jti)
    .bind(now)
    .bind(now)
    .bind(now + 604_800)
    .execute(&state.platform.pool)
    .await
    .unwrap();
    (
        state
            .platform
            .jwt
            .issue_access(user_id, version, &sid, 900)
            .unwrap(),
        state
            .platform
            .jwt
            .issue_refresh(user_id, version, &sid, &jti, 604_800)
            .unwrap(),
    )
}

/// 便捷:构造带 Bearer 的请求头。
pub fn bearer(token: &str) -> axum::http::HeaderMap {
    let mut h = axum::http::HeaderMap::new();
    h.insert(
        axum::http::header::AUTHORIZATION,
        axum::http::HeaderValue::from_str(&format!("Bearer {token}")).unwrap(),
    );
    h
}

/// 用 JwtService 直接签发(无需 AppState;APOGEE D4.3:TTL 入参移至签发调用)。
pub fn jwt_service() -> JwtService {
    JwtService::new(
        "b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2",
        None,
    )
}

/// 测试夹具主密钥(与 [`test_config`] 的 `channel_secret` 同值)。
pub const TEST_CHANNEL_SECRET: &str =
    "abababababababababababababababababababababababababababababababab";

/// FERRUM_V1 D3/D4(ADR-FR-03/04;AC-10):管理端「平台创商」面物理退役 ——
/// 存量用例的创建动作改走**仓储层替身**,返回与旧 201 同形的
/// `(201, {"channel": …})`。旧请求体里的 `vendor`/`vendor_config` 已退役,
/// 仅 `vendor_config.protocols` 被映射为新列 `channels.protocols`;
/// 未知协议不入库(白名单在实例面 `/admin/provider-instances` 校验,此处
/// 仅做夹具映射 —— 负控用例直接打生产端点)。
pub async fn retired_channel_create(
    pool: &SqlitePool,
    body: Value,
) -> (axum::http::StatusCode, Value) {
    use axum::http::StatusCode;
    let mut slug = body["slug"]
        .as_str()
        .map(str::to_string)
        .or_else(|| body["name"].as_str().map(channels::slugify))
        .unwrap_or_default();
    if slug.is_empty() {
        slug = "channel".into();
    }
    if channels::slug_exists(pool, &slug).await.unwrap() {
        return (
            StatusCode::CONFLICT,
            json!({"error": {"type": "invalid_request_error", "code": "channel_slug_conflict",
                             "message": "slug already exists"}}),
        );
    }
    // 协议集:优先新形态顶层 `protocols`(信任用例),回退旧 `vendor_config.protocols`。
    let protocols_src = body["protocols"]
        .as_array()
        .or_else(|| body["vendor_config"]["protocols"].as_array());
    let protocols: Vec<String> = protocols_src
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_else(|| vec!["openai-completions".to_string()]);
    // owner:显式 id > 用户名点查 > 库内首用户(FK → users 要求存在)。
    let owner = match body["owner_user_id"].as_str() {
        Some(id) => id.to_string(),
        None => {
            let by_name = body["owner_username"].as_str().unwrap_or("root");
            let found = sqlx::query_scalar::<_, String>("SELECT id FROM users WHERE username = ?")
                .bind(by_name)
                .fetch_optional(pool)
                .await
                .unwrap();
            match found {
                Some(id) => id,
                None => sqlx::query_scalar::<_, String>(
                    "SELECT id FROM users ORDER BY created_at, id LIMIT 1",
                )
                .fetch_optional(pool)
                .await
                .unwrap()
                .unwrap_or_else(|| "root".into()),
            }
        }
    };
    let ua = body["user_agent"].as_str().unwrap_or("");
    let protocols_text = serde_json::to_string(&protocols).unwrap();
    let ch = channels::create(pool, &slug, &owner, ua, true, &protocols_text)
        .await
        .unwrap();
    let driver_name = body["driver_name"]
        .as_str()
        .or_else(|| body["vendor"].as_str())
        .unwrap_or("custom");
    ensure_instance_with_driver(pool, ch.id, driver_name).await;
    let mut ep_count = 0i64;
    if let Some(base) = body["base_url"].as_str() {
        channel_endpoints::create(pool, ch.id, base, 100, true)
            .await
            .unwrap();
        ep_count += 1;
    }
    // MERIDIAN_V1 D2 的创建态多接入点数组(FERRUM_V1 D3 后仅测试夹具映射)。
    if let Some(list) = body["endpoints"].as_array() {
        for e in list {
            let Some(base) = e["base_url"].as_str() else {
                continue;
            };
            channel_endpoints::create(
                pool,
                ch.id,
                base,
                e["priority"].as_i64().unwrap_or(100),
                e["is_active"].as_bool().unwrap_or(true),
            )
            .await
            .unwrap();
            ep_count += 1;
        }
    }
    let mut cred_count = 0i64;
    if let Some(list) = body["credentials"].as_array() {
        for c in list {
            let Some(key) = c["api_key"].as_str() else {
                continue;
            };
            // DUBNIUM D8:夹具凭据新域重封(AAD = hermes-router:credential:{id};
            // 与运行时唯一解密入口同轨,与 cadmium/mendelevium/rotate 夹具同形)。
            let row = hermes_router_gateway::db::channel_credentials::create(
                pool,
                ch.id,
                "default",
                b"placeholder",
                "••••",
            )
            .await
            .unwrap();
            let cipher = hermes_router_platform::crypto::credential_secret::encrypt(
                TEST_CHANNEL_SECRET,
                row.id,
                key,
            )
            .unwrap();
            let hint = hermes_router_platform::crypto::channel_secret::key_hint(key);
            sqlx::query("UPDATE channel_credentials SET key_cipher = ?, key_hint = ? WHERE id = ?")
                .bind(&cipher)
                .bind(&hint)
                .bind(row.id)
                .execute(pool)
                .await
                .unwrap();
            // 业主令 2026-12-11 第二批：夹具内嵌凭据同样落实例归属行。
            let instance_id: i64 =
                sqlx::query_scalar("SELECT id FROM provider_instances WHERE channel_id = ?")
                    .bind(ch.id)
                    .fetch_one(pool)
                    .await
                    .unwrap();
            let now = hermes_router_gateway::db::now_epoch();
            sqlx::query(
                "INSERT INTO provider_credentials                  (instance_id, channel_credential_id, submitter_user_id, auth_method, visibility,                   validated_at, created_at, updated_at)                  VALUES (?, ?, ?, 'api_key', 'public', ?, ?, ?)",
            )
            .bind(instance_id)
            .bind(row.id)
            .bind(&owner)
            .bind(now)
            .bind(now)
            .bind(now)
            .execute(pool)
            .await
            .unwrap();
            cred_count += 1;
        }
    }
    (
        StatusCode::CREATED,
        json!({"channel": {
            "id": ch.id,
            "slug": ch.slug,
            "user_agent": ch.user_agent,
            "is_active": true,
            "protocols": protocols,
            "credential_count": cred_count,
            "has_credential": cred_count > 0,
            "endpoint_count": ep_count,
        }}),
    )
}

/// 再挂一条候选腿:新渠道(同 custom 厂商)+ 该渠道内的上游模型 + 路由。
/// `priority` 决定它在策略序里的位置(小者先行)。
/// (GALLIUM_V1:自 cadmium_failure 上收 common —— 两验收文件共用。)
pub async fn add_leg(pool: &SqlitePool, vm_id: i64, base_url: &str, priority: i64) -> i64 {
    // AURUM_V2 D1 + FERRUM_V1 D3/D4：连接写路径 owner 必填且 FK 指向 `users(id)`
    //（「root」是用户名不是 id，直接绑会撞 787）⇒ 建腿前先取库内首个用户作 owner。
    let owner =
        sqlx::query_scalar::<_, String>("SELECT id FROM users ORDER BY created_at, id LIMIT 1")
            .fetch_optional(pool)
            .await
            .unwrap()
            .expect("cadmium 夹具需要至少一枚用户（setup 已注册）");
    let ch = channels::create(
        pool,
        &format!("cadmium-leg-{priority}"),
        &owner,
        "",
        true,
        "[]",
    )
    .await
    .unwrap();
    channel_endpoints::create(pool, ch.id, base_url, 100, true)
        .await
        .unwrap();
    ensure_instance(pool, ch.id).await;
    let pm = physical_models::create(
        pool,
        ch.id,
        &format!("gpt-4o-leg-{priority}"),
        &json!({}),
        true,
    )
    .await
    .unwrap();
    virtual_models::create_route(pool, vm_id, pm.id, 100, priority, true)
        .await
        .unwrap();
    pm.id
}
