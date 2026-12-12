//! 逐端点契约测试(BP §9.1 全表 + 派生端点 + 错误信封)。
//!
//! 与 tests/{auth,gateway,admin,usage}.rs 的业务流覆盖互补:
//! 本文件对**每一个**端点断言 HTTP 状态码、响应信封形态与防护行为
//! (唯一冲突 409、引用保护 409、SSRF 400、OpenAI 官方错误文案等)。

#![allow(unused_variables, dead_code, unused_imports)]

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::{
    build_app,
    db::{channel_endpoints, channels, physical_models, users, virtual_models},
    AppState,
};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use sqlx::SqlitePool;
use std::time::Duration;
use tower::ServiceExt;

// ─── 通用请求助手 ────────────────────────────────────────────────────────────

async fn raw_req(
    state: &AppState,
    method: &str,
    uri: &str,
    token: Option<&str>,
    content_type: Option<&str>,
    body: &str,
) -> (StatusCode, Value) {
    let mut b = Request::builder().method(method).uri(uri);
    if let Some(t) = token {
        for (k, v) in bearer(t) {
            b = b.header(k.unwrap(), v);
        }
    }
    if let Some(ct) = content_type {
        b = b.header("content-type", ct);
    }
    let resp = build_app(state.clone())
        .oneshot(b.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn req(
    state: &AppState,
    method: &str,
    uri: &str,
    token: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    raw_req(
        state,
        method,
        uri,
        Some(token),
        Some("application/json"),
        &body.map(|v| v.to_string()).unwrap_or_default(),
    )
    .await
}

async fn json_body_of(resp: axum::response::Response) -> Value {
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

/// 管理员 AppState(首注册即管理员;openai 驱动行已同步)。
async fn admin_state() -> (AppState, SqlitePool, tempfile::TempDir, String) {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into());
    // FERRUM_V1 D3(ADR-FR-03):vendor 名表退役 —— 用户注册先于连接创建(owner FK)。
    let user = users::register_auto(&pool, "root", Some("root@x.com"), "hash")
        .await
        .unwrap();
    // 预置一个默认渠道(无凭据;多数管理端用例的归属锚点)
    let channel = channels::create(&pool, "openai-test", &user.id, "", true, "[]")
        .await
        .unwrap();
    ensure_instance(&pool, channel.id).await;
    let token = state.platform.jwt.issue_access(&user.id, 0, 900).unwrap();
    (state, pool, dir, token)
}

async fn new_physical(pool: &SqlitePool, name: &str, _base: &str) -> i64 {
    let channel = match channels::list(pool).await.unwrap().into_iter().next() {
        Some(c) => c,
        None => {
            // FERRUM_V1 D3:owner 必填(FK → users)——取库内首用户兜底。
            let owner: String =
                sqlx::query_scalar("SELECT id FROM users ORDER BY created_at, id LIMIT 1")
                    .fetch_one(pool)
                    .await
                    .unwrap();
            let ch = channels::create(pool, "openai-test", &owner, "", true, "[]")
                .await
                .unwrap();
            ensure_instance(pool, ch.id).await;
            ch
        }
    };
    ensure_instance(pool, channel.id).await;
    physical_models::create(pool, channel.id, name, &json!({}), true)
        .await
        .unwrap()
        .id
}

/// DUBNIUM_V1 D4:上游模型行 id → 专业 ID(路由写面载荷 `physical_model_uid`)。
async fn pm_uid(pool: &SqlitePool, row_id: i64) -> String {
    sqlx::query_scalar("SELECT model_uid FROM physical_models WHERE id = ?")
        .bind(row_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

// ─── 网关层:health / 404 信封 / 安全头 / request-id ─────────────────────────

#[tokio::test]
async fn health_reports_status_with_security_headers() {
    let (pool, _dir) = setup_db().await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool, cfg, "http://127.0.0.1:1".into());
    let resp = build_app(state)
        .oneshot(Request::get("/health").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    let h = resp.headers();
    assert_eq!(h["x-content-type-options"], "nosniff");
    assert_eq!(h["x-frame-options"], "DENY");
    assert!(h["cache-control"].to_str().unwrap().contains("no-store"));
    assert!(h.contains_key("x-request-id"));
    let body = json_body_of(resp).await;
    assert_eq!(body["status"], "ok");
    assert!(body["version"].is_string());
    // TENNESSINE_V1 D7:构建指纹在场(本地构建缺省 "dev",部署时注入 git short sha)
    assert!(body["build"].is_string());
    let webui = &body["webui"];
    assert!(
        webui.is_null()
            || webui
                .as_str()
                .is_some_and(|s| ["static-dir", "missing", "embedded"].contains(&s))
    );
}

#[tokio::test]
async fn unimplemented_v1_endpoint_returns_official_404_envelope() {
    let (pool, _dir) = setup_db().await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool, cfg, "http://127.0.0.1:1".into());
    // MENDELEVIUM_V1 D8:`/v1/embeddings` 已落地(MD-G4)⇒ 本判据的「未实现样本」
    // 改用确无路由的路径(哨兵语义不变:未知 /v1 路径 = 官方 404 信封)。
    let (status, body) = raw_req(&state, "GET", "/v1/not-a-feature", None, None, "").await;
    assert_eq!(status, 404);
    assert_eq!(body["error"]["type"], "invalid_request_error");
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("Unrecognized request URL (GET: /v1/not-a-feature)"),
        "{body}"
    );
}

#[tokio::test]
async fn api_paths_never_serve_spa_html() {
    let (pool, _dir) = setup_db().await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool, cfg, "http://127.0.0.1:1".into());
    // 未知 /admin 与 /auth 路径 → JSON 404,绝不回退 index.html
    for uri in ["/api/v1/admin/nope", "/api/v1/auth/nope", "/api/nope"] {
        let (status, body) = raw_req(&state, "GET", uri, None, None, "").await;
        assert_eq!(status, 404, "{uri}");
        assert_eq!(body["error"]["message"], "endpoint not found", "{uri}");
    }
}

#[tokio::test]
async fn exact_auth_path_serves_spa_html() {
    // AURORA_V1:精确 GET /auth = 前端 OAuth 回调页(GitHub 免配置
    // redirect_uri 时的兜底回调),必须落到 SPA index.html 而非 JSON 404;
    // /auth/* 子路径 API 域语义不受影响(见 api_paths_never_serve_spa_html)。
    let (pool, _dir) = setup_db().await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool, cfg, "http://127.0.0.1:1".into());
    for uri in ["/auth", "/auth?code=caabc&state=xyz"] {
        let resp = build_app(state.clone())
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri(uri)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), 200, "{uri}");
        let content_type = resp
            .headers()
            .get(axum::http::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_string();
        assert!(
            content_type.starts_with("text/html"),
            "{uri} → {content_type}"
        );
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        let html = String::from_utf8_lossy(&bytes);
        assert!(html.contains("<div id=\"app\""), "{uri} 非 SPA index.html");
    }
}

/// VANADIUM_V1 D2(第二十一次后令①,V112):文档腿交付「标准规范的站点图标 + SEO 头」。
/// 判据 = 不执行 JS 的爬虫所读到的那一份 HTML,而非运行期 DOM。
#[tokio::test]
async fn document_leg_serves_brand_meta_manifest_and_robots() {
    use hermes_router_gateway::db::settings;
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into());
    settings::set(&pool, settings::KEY_BRAND_NAME, "Acme QA")
        .await
        .unwrap();

    async fn get(state: &AppState, uri: &str) -> (axum::http::StatusCode, String, String) {
        let resp = build_app(state.clone())
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri(uri)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = resp.status();
        let ct = resp
            .headers()
            .get(axum::http::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let robots = resp
            .headers()
            .get(axum::http::HeaderName::from_static("x-robots-tag"))
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let body = String::from_utf8_lossy(&resp.into_body().collect().await.unwrap().to_bytes())
            .into_owned();
        (status, robots + &ct, body)
    }

    // ① 文档头:title/description/canonical/OG/JSON-LD 全在**服务端产出的 HTML** 里
    let (status, _, html) = get(&state, "/").await;
    assert_eq!(status, 200);
    assert!(
        html.contains("Acme QA</title>"),
        "标题必须是「页面名 · 品牌」或品牌真名: {html}"
    );
    assert!(
        !html.contains("<title>Loading"),
        "静态缺省标题必须被替换: {html}"
    );
    for want in [
        "name=\"theme-color\"",
        "rel=\"manifest\"",
        "name=\"description\"",
        "rel=\"canonical\"",
        "property=\"og:site_name\"",
        "property=\"og:title\"",
        "property=\"og:url\"",
        "application/ld+json",
    ] {
        assert!(html.contains(want), "文档头缺 {want}");
    }
    // CSP nonce 腿不能被文档头注入吞掉(两条手术同一条链,RK-06)
    assert!(
        html.contains("nonce="),
        "首帧腿的 nonce 注入必须仍在位: {html}"
    );

    // ② 治理面不进索引;登录/注册族同样不进(UNQUADUNIUM 令①:只有内容页可收录)
    let (status, flags, _) = get(&state, "/console/users").await;
    assert_eq!(status, 200, "SPA 路径恒回文档");
    assert!(
        flags.contains("noindex"),
        "/console 必须带 X-Robots-Tag: noindex → {flags}"
    );
    let (_, flags_user, _) = get(&state, "/id/alice").await;
    assert!(
        flags_user.contains("noindex"),
        "/id/* 是治理面,必须 noindex: {flags_user}"
    );
    let (_, flags_login, _) = get(&state, "/login").await;
    assert!(
        flags_login.contains("noindex"),
        "登录页不进索引: {flags_login}"
    );
    let (_, flags_open, _) = get(&state, "/about").await;
    assert!(
        !flags_open.contains("noindex"),
        "内容公开页不得 noindex: {flags_open}"
    );

    // ③ manifest = 运行期端点(零 dist 静态文件),且随品牌名动
    let (status, ct, manifest) = get(&state, "/manifest.webmanifest").await;
    assert_eq!(status, 200);
    assert!(
        ct.starts_with("application/manifest+json"),
        "content-type = {ct}"
    );
    let v: serde_json::Value = serde_json::from_str(&manifest).expect("manifest 必须是合法 JSON");
    assert_eq!(v["name"], "Acme QA", "{manifest}");
    settings::set(&pool, settings::KEY_BRAND_NAME, "Renamed")
        .await
        .unwrap();
    let (_, _, after) = get(&state, "/manifest.webmanifest").await;
    assert!(
        after.contains("\"name\":\"Renamed\""),
        "改品牌后清单必须随动: {after}"
    );

    // ④ robots:公开面可索引,治理面排除,并指路 sitemap
    let (status, ct, robots) = get(&state, "/robots.txt").await;
    assert_eq!(status, 200);
    assert!(ct.starts_with("text/plain"), "{ct}");
    assert!(robots.contains("Disallow: /console"), "{robots}");
    assert!(robots.contains("Disallow: /id"), "{robots}");
    assert!(robots.contains("User-agent: *"));
    assert!(robots.contains("Sitemap: "), "{robots}");

    // ⑤ sitemap:只列可索引公开面,私有面绝不出现
    let (status, ct, xml) = get(&state, "/sitemap.xml").await;
    assert_eq!(status, 200);
    assert!(ct.starts_with("application/xml"), "{ct}");
    assert!(xml.contains("<urlset"), "{xml}");
    assert!(xml.contains("/about"), "{xml}");
    assert!(!xml.contains("/console"), "sitemap 不得含私有面: {xml}");
    assert!(!xml.contains("/login"), "sitemap 不得含登录页: {xml}");

    // ⑥ 未知路径 = 真 404(壳仍可被 SPA 渲染 NotFoundPage),缺失资产不回 HTML
    let (status, flags, unknown) = get(&state, "/definitely-not-a-route").await;
    assert_eq!(status, 404, "未知路径必须是 HTTP 404");
    assert!(flags.contains("noindex"), "{flags}");
    assert!(unknown.contains("<div id=\"app\""), "{unknown}");
    let (status, _, asset) = get(&state, "/assets/definitely-missing.js").await;
    assert_eq!(status, 404);
    assert!(!asset.contains("<div id=\"app\""), "资产 404 不得回 HTML");
}

// ─── 认证端点 ────────────────────────────────────────────────────────────────

#[tokio::test]
async fn login_by_email_identifier_works() {
    let (state, _pool, _dir, _t) = admin_state().await;
    raw_req(
        &state,
        "POST",
        "/api/v1/auth/register",
        None,
        Some("application/json"),
        &json!({"username":"mailman","email":"MailMan@X.com","password":"Passw0rd123"}).to_string(),
    )
    .await;
    let (status, pair) = raw_req(
        &state,
        "POST",
        "/api/v1/auth/login",
        None,
        Some("application/json"),
        // 大小写混用邮箱标识符(COLLATE NOCASE + 显式小写化)
        &json!({"username":"MAILMAN@x.com","password":"Passw0rd123"}).to_string(),
    )
    .await;
    assert_eq!(status, 200, "{pair}");
    assert!(pair["access_token"].is_string());
}

// ─── /v1/chat/completions 请求校验信封 ───────────────────────────────────────

#[tokio::test]
async fn chat_malformed_json_returns_openai_envelope() {
    let (state, pool, _dir, token) = admin_state().await;
    let seed = seed_full(&pool, "http://127.0.0.1:1", "priority_weight", 1).await;
    let user_token = state
        .platform
        .jwt
        .issue_access(&seed.user_id, 0, 900)
        .unwrap();
    let _ = token;
    let (status, body) = raw_req(
        &state,
        "POST",
        "/v1/chat/completions",
        Some(&user_token),
        Some("application/json"),
        "{oops not json",
    )
    .await;
    assert_eq!(status, 400);
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("could not parse the JSON"),
        "{body}"
    );
    assert_eq!(body["error"]["type"], "invalid_request_error");
}

#[tokio::test]
async fn chat_missing_content_type_returns_openai_envelope() {
    let (state, pool, _dir, _t) = admin_state().await;
    let seed = seed_full(&pool, "http://127.0.0.1:1", "priority_weight", 1).await;
    let user_token = state
        .platform
        .jwt
        .issue_access(&seed.user_id, 0, 900)
        .unwrap();
    let (status, body) = raw_req(
        &state,
        "POST",
        "/v1/chat/completions",
        Some(&user_token),
        None,
        &json!({"model":"my-gpt","messages":[{"role":"user","content":"hi"}]}).to_string(),
    )
    .await;
    assert_eq!(status, 400);
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("Content-Type"),
        "{body}"
    );
}

#[tokio::test]
async fn chat_unknown_param_passes_through_and_bad_role_still_rejected() {
    let (state, pool, _dir, _t) = admin_state().await;
    // 上游指向不可达端口:未知参数经 TRANSPARENT_V1 A1 透传后到达驱动,
    // 表现为 502(上游不可达),而非网关 400 —— 证明网关不再拦截未知参数。
    let seed = seed_full(&pool, "http://127.0.0.1:1", "priority_weight", 1).await;
    let user_token = state
        .platform
        .jwt
        .issue_access(&seed.user_id, 0, 900)
        .unwrap();

    let (status, body) = req(
        &state,
        "POST",
        "/v1/chat/completions",
        &user_token,
        Some(
            json!({"model":"my-gpt","messages":[{"role":"user","content":"hi"}],"temparature":0.7}),
        ),
    )
    .await;
    // 未知参数不再被网关拒绝(不再返回 400 + param=temparature);请求透传至上游
    assert_ne!(
        status, 400,
        "unknown param must pass through, not be rejected: {body}"
    );
    assert_ne!(body["error"]["param"].as_str(), Some("temparature"));

    // 结构校验(非法 role)仍返回官方 400 信封
    let (status, body) = req(
        &state,
        "POST",
        "/v1/chat/completions",
        &user_token,
        Some(json!({"model":"my-gpt","messages":[{"role":"narrator","content":"hi"}]})),
    )
    .await;
    assert_eq!(status, 400);
    assert_eq!(body["error"]["param"], "messages");
    assert!(body["error"]["message"]
        .as_str()
        .unwrap()
        .contains("Invalid role"));
}

/// TRANSPARENT_V1 A1/A2:同协议(openai 驱动)字节级透传 —— 未知参数、别名参数
/// (`max_completion_tokens` 不被改名)、provider 私有思考参数一律原样抵达上游;
/// 仅 `model` 改写为物理模型名。
#[tokio::test]
async fn chat_openai_passthrough_preserves_unknown_and_alias_params() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    // UNHEXHEXIUM_V1 W8:custom 默认 Drop 思考方言;其余未知参数仍透传。
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone());
    let token = state
        .platform
        .jwt
        .issue_access(&seed.user_id, 0, 900)
        .unwrap();

    let (status, body) = req(
        &state,
        "POST",
        "/v1/chat/completions",
        &token,
        Some(json!({
            "model": "my-gpt",
            "messages": [{"role":"user","content":"hi"}],
            "max_completion_tokens": 128,
            "top_k": 5,
            "enable_thinking": true,
            "chat_template_kwargs": {"thinking": true},
        })),
    )
    .await;
    assert_eq!(status, 200, "{body}");

    let upstream_body = mock.last_body.lock().unwrap().clone();
    // model 改写为物理模型名(非虚拟名)
    assert_ne!(
        upstream_body["model"], "my-gpt",
        "model 必须改写为物理模型名"
    );
    assert!(!upstream_body["model"].as_str().unwrap().is_empty());
    // 别名参数不被改名:上游收到 max_completion_tokens,而非被替换成 max_tokens
    assert_eq!(upstream_body["max_completion_tokens"], 128);
    assert!(upstream_body.get("max_tokens").is_none(), "别名不得被改名");
    // 未知/provider 私有参数原样透传
    assert_eq!(upstream_body["top_k"], 5);
    assert!(
        upstream_body.get("enable_thinking").is_none(),
        "custom 默认 Drop 思考方言(W8)"
    );
    assert_eq!(
        upstream_body["chat_template_kwargs"]["thinking"], true,
        "嵌套私有参数仍透传"
    );

    state.business.reporter.flush().await.unwrap();
}

#[tokio::test]
async fn chat_missing_model_field_returns_parse_envelope() {
    let (state, pool, _dir, _t) = admin_state().await;
    let seed = seed_full(&pool, "http://127.0.0.1:1", "priority_weight", 1).await;
    let user_token = state
        .platform
        .jwt
        .issue_access(&seed.user_id, 0, 900)
        .unwrap();
    let (status, body) = req(
        &state,
        "POST",
        "/v1/chat/completions",
        &user_token,
        Some(json!({"messages":[{"role":"user","content":"hi"}]})),
    )
    .await;
    assert_eq!(status, 400);
    assert_eq!(body["error"]["type"], "invalid_request_error");
}

// ─── 管理端:channels 全生命周期(CHANNEL_V1,取代旧 drivers CRUD 用例)───────

#[tokio::test]
async fn channels_crud_conflicts_and_reference_guard() {
    let (state, pool, _dir, token) = admin_state().await;

    // slug 唯一(MERIDIAN_V1 D2:name 退役,唯一冲突面只剩 slug)→ 409
    let (status, _) =retired_channel_create(&pool, json!({"slug":"agnes","vendor":"custom","user_agent":"test-runner/1.0","vendor_config":{"protocols":["openai-completions"]}})).await;
    assert_eq!(status, 201);
    let (status, _) =retired_channel_create(&pool, json!({"slug":"agnes","vendor":"custom","user_agent":"test-runner/1.0","vendor_config":{"protocols":["openai-completions"]}})).await;
    assert_eq!(status, 409);

    // RADON_V1 D10:旧用户供给面退役 —— 协议白名单负控改打实例创建面。
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/provider-instances",
        &token,
        Some(json!({"display_name":"bad","driver_name":"custom",
                    "base_url":"https://x.example.com","protocols":["bogus-protocol"]})),
    )
    .await;
    assert_eq!(status, 400, "{body}");
    assert_eq!(body["error"]["code"], "invalid_protocol", "{body}");

    // CREST_V1 D2(业主要求②):有物理模型亦可直接删渠道 —— 旧 409 保护退役,
    // 级联 = 渠道名下上游模型随删(报告随响应下发)
    let pm_id = new_physical(&pool, "gpt-ref", "http://127.0.0.1:1").await;
    let channel_id = channels::list(&pool).await.unwrap()[0].id;
    let (status, body) = req(
        &state,
        "DELETE",
        &format!("/api/v1/admin/channels/{channel_id}"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert!(
        body["cascade"]["deleted_physical_models"].as_i64().unwrap() >= 1,
        "渠道级联删除须报告连带上游模型: {body}"
    );
    assert!(
        physical_models::find_by_id(&pool, pm_id)
            .await
            .unwrap()
            .is_none(),
        "渠道名下上游模型必须随渠道级联删除"
    );
    // 连接列表在级联删除后仍可读(管理端只读面不受案发连接增删影响)
    let (_, list) = req(&state, "GET", "/api/v1/admin/channels", &token, None).await;
    assert!(list["channels"].as_array().is_some_and(|a| !a.is_empty()));
}

#[tokio::test]
async fn channel_credentials_write_only_and_fail_closed() {
    // RECTIFY_V1 §5.2:凭据池契约(008)——创建/追加/列表掩码/回看/末把守卫
    let (state, pool, _dir, token) = admin_state().await;
    // TELLURIUM_V1:平台凭据创建/启用现在真实校验 → 需要可用上游接入点。
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    // 无凭据渠道可直接建(credential_count = 0)
    let (status, ch) =retired_channel_create(&pool, json!({"name":"plain","vendor":"custom","user_agent":"test-runner/1.0","vendor_config":{"protocols":["openai-completions"]},"vendor_config":{"protocols":["openai-completions"]}})).await;
    assert_eq!(status, 201, "{ch}");
    let ch = unw(&ch, "channel");
    assert_eq!(ch["credential_count"], 0);
    // 带凭据创建(测试配置已含 HERMES_ROUTER_CHANNEL_SECRET)→ 首条凭据
    let (status, ch2) =retired_channel_create(&pool, json!({"name":"cred","vendor":"custom","user_agent":"test-runner/1.0","vendor_config":{"protocols":["openai-completions"]},"base_url":mock.base_url,"credentials":[{"api_key":"sk-secret-9999"}]})).await;
    assert_eq!(status, 201, "{ch2}");
    let ch2 = unw(&ch2, "channel");
    assert_eq!(ch2["credential_count"], 1);
    assert!(ch2.get("api_key").is_none());
    assert!(ch2.get("api_key_cipher").is_none());
    // 凭据子资源列表:仅掩码,绝无明文/密文
    let id = ch2["id"].as_i64().unwrap();
    let (_, creds) = req(
        &state,
        "GET",
        &format!("/api/v1/admin/channels/{id}/credentials"),
        &token,
        None,
    )
    .await;
    let arr = creds["credentials"].as_array().unwrap();
    assert_eq!(arr.len(), 1);
    assert_eq!(arr[0]["key_hint"], "••••9999");
    assert!(arr[0].get("key_cipher").is_none());
    let cid = arr[0]["id"].as_i64().unwrap();
    // 追加第二把 Key → count = 2
    let (status, _) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/channels/{id}/credentials"),
        &token,
        Some(json!({"api_key":"sk-secret-8888","label":"backup"})),
    )
    .await;
    assert_eq!(status, 201);
    // 业主令 2026-12-11 第二批：渠道旁路凭证同样必须落实例归属行。
    let owned: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM provider_credentials pc \
         JOIN channel_credentials cc ON cc.id = pc.channel_credential_id \
         WHERE cc.channel_id = ?",
    )
    .bind(id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(owned, 2, "每条渠道凭证恰有一条归属行");
    // 回看:第一把 Key 明文(AAD 绑定渠道 id)
    let (_, reveal) = req(
        &state,
        "GET",
        &format!("/api/v1/admin/channels/{id}/credentials/{cid}/reveal"),
        &token,
        None,
    )
    .await;
    assert_eq!(reveal["key"], "sk-secret-9999", "{reveal}");
    // 主密钥缺失 fail-closed 由 portal.rs 的 503 用例覆盖(secret 空配置)
    // DB 落库为密文而非明文(channel_credentials.key_cipher)
    let cipher: Vec<u8> =
        sqlx::query_scalar("SELECT key_cipher FROM channel_credentials WHERE id = ?")
            .bind(cid)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_ne!(cipher, b"sk-secret-9999");
    // PINNACLE_V1 D8(业主要求⑧):凭据无限制随意删除 —— 旧「末把 409
    // channel_last_credential」守卫退役,删尽整池亦 200(渠道可零 Key =
    // 匿名/免凭据通道;custom 调用期 credential_not_set 既有语义兜底)。
    let (_, creds2) = req(
        &state,
        "GET",
        &format!("/api/v1/admin/channels/{id}/credentials"),
        &token,
        None,
    )
    .await;
    let arr2 = creds2["credentials"].as_array().unwrap();
    let other_cid = arr2.iter().find(|c| c["id"].as_i64() != Some(cid)).unwrap()["id"]
        .as_i64()
        .unwrap();
    let (status, body) = req(
        &state,
        "DELETE",
        &format!("/api/v1/admin/channels/{id}/credentials/{other_cid}"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let (status, body) = req(
        &state,
        "DELETE",
        &format!("/api/v1/admin/channels/{id}/credentials/{cid}"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200, "末把凭据删除必须无限制成功: {body}");
    let remaining: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM channel_credentials WHERE channel_id = ?")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(remaining, 0, "凭据池必须可删尽");
}

#[tokio::test]
async fn channel_endpoints_crud_and_priority_ordering() {
    // RECTIFY_V1 §5.2:接入点池 CRUD + priority 升序转移序
    let (state, pool, _dir, token) = admin_state().await;
    let (status, ch) =retired_channel_create(&pool, json!({"name":"ep-ch","vendor":"custom","user_agent":"test-runner/1.0","vendor_config":{"protocols":["openai-completions"]},"vendor_config":{"protocols":["openai-completions"]},"base_url":"https://a.example.com/v1"})).await;
    assert_eq!(status, 201, "{ch}");
    let ch = unw(&ch, "channel");
    let id = ch["id"].as_i64().unwrap();
    // 创建时 base_url = 首接入点(priority 100)
    let (_, detail) = req(
        &state,
        "GET",
        &format!("/api/v1/admin/channels/{id}"),
        &token,
        None,
    )
    .await;
    let eps = detail["channel"]["endpoints"].as_array().unwrap();
    assert_eq!(eps.len(), 1);
    assert_eq!(eps[0]["base_url"], "https://a.example.com/v1");
    assert_eq!(eps[0]["priority"], 100);
    let ep_a = eps[0]["id"].as_i64().unwrap();
    // 追加两个接入点:priority 50(更先行)与 200
    let (status, ep50) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/channels/{id}/endpoints"),
        &token,
        Some(json!({"base_url":"https://b.example.com/v1","priority":50})),
    )
    .await;
    assert_eq!(status, 201, "{ep50}");
    assert_envelope(&ep50, "endpoint");
    let (status, _) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/channels/{id}/endpoints"),
        &token,
        Some(json!({"base_url":"https://c.example.com/v1","priority":200})),
    )
    .await;
    assert_eq!(status, 201);
    // 列表按 priority 升序(转移序)
    let (_, list) = req(
        &state,
        "GET",
        &format!("/api/v1/admin/channels/{id}/endpoints"),
        &token,
        None,
    )
    .await;
    let urls: Vec<&str> = list["endpoints"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["base_url"].as_str().unwrap())
        .collect();
    assert_eq!(
        urls,
        [
            "https://b.example.com/v1",
            "https://a.example.com/v1",
            "https://c.example.com/v1"
        ]
    );
    // MERIDIAN_V1 D1:Base URL 零限制(接入点子资源同样无 scheme/私网校验)
    let (status, _) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/channels/{id}/endpoints"),
        &token,
        Some(json!({"base_url":"http://127.0.0.1:9/v1"})),
    )
    .await;
    assert_eq!(status, 201);
    // PATCH 接入点 priority + 删除
    let (status, _) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/channels/{id}/endpoints/{ep_a}"),
        &token,
        Some(json!({"base_url":"https://a.example.com/v1","priority":1})),
    )
    .await;
    assert_eq!(status, 200);
    let (_, list) = req(
        &state,
        "GET",
        &format!("/api/v1/admin/channels/{id}/endpoints"),
        &token,
        None,
    )
    .await;
    assert_eq!(
        list["endpoints"][0]["id"].as_i64(),
        Some(ep_a),
        "priority=1 最先行"
    );
}

// ─── 管理端:physical-models 全生命周期 ───────────────────────────────────────

#[tokio::test]
async fn physical_models_crud_and_validation() {
    let upstream = spawn_mock_upstream(MockMode::Ok).await;
    let (state, pool, _dir, token) = admin_state().await;
    // 预置渠道指向 mock 上游:创建/更新须经提供商目录强校验(POLISH_V1 D1)
    let channel = channels::list(&pool).await.unwrap()[0].clone();
    // RECTIFY_V1:接入点驻子表(008),对齐 mock 上游
    let eps = channel_endpoints::list_for_channel(&pool, channel.id)
        .await
        .unwrap();
    match eps.first() {
        Some(ep) => {
            channel_endpoints::update(
                &pool,
                channel.id,
                ep.id,
                Some(&upstream.base_url),
                None,
                None,
            )
            .await
            .unwrap();
        }
        None => {
            channel_endpoints::create(&pool, channel.id, &upstream.base_url, 100, true)
                .await
                .unwrap();
        }
    }

    // 创建(wire 锚 vendor_model_id 必须命中上游目录 mock-a/b/c;RECTIFY_V1 D4)
    let (status, pm) = req(
        &state,
        "POST",
        "/api/v1/admin/physical-models",
        &token,
        Some(json!({"channel_id":channel.id,"vendor_model_id":"mock-a","config":{"base_url":"https://example.com/v1"}})),
    )
    .await;
    assert_eq!(status, 201, "{pm}");
    let pm = unw(&pm, "physical_model");
    let id = pm["id"].as_str().unwrap().to_string(); // DUBNIUM D4:id = 专业 ID
    assert_eq!(pm["vendor_model_id"], "mock-a");
    // PINNACLE_V1 D4(业主要求④):显示名出参键退役,身份 = wire 锚
    assert!(pm.get("name").is_none(), "出参零 name 键: {pm}");
    assert_eq!(pm["config"]["base_url"], "https://example.com/v1");
    assert!(pm.get("source").is_none(), "APEX_V1 D9:出参无 source 键");
    // RUTHENIUM_V1 D3/V91:单实体写响应随行带归属列(行级快照原位替换不洗掉增量列)
    assert_eq!(
        pm["channel_slug"], channel.slug,
        "创建快照必带渠道 slug: {pm}"
    );
    assert_eq!(pm["channel_is_active"], json!(true));

    // 列表
    let (_, list) = req(&state, "GET", "/api/v1/admin/physical-models", &token, None).await;
    assert_eq!(list["physical_models"].as_array().unwrap().len(), 1);
    // RUTHENIUM_V1 D3/V91:列表行归属富化(渠道 slug + 启停位随行自带)——
    // 前端展示位禁「截断分页字典」反查;价格出参 = USD 十进制(APOGEE D3.2,
    // 旧列表轨遗留 micros 原样直出 = 零消费在册,随本令与快照轨对齐)。
    let row = &list["physical_models"][0];
    assert_eq!(
        row["channel_slug"], channel.slug,
        "列表行必带渠道 slug: {row}"
    );
    assert_eq!(row["channel_is_active"], json!(true));
    // NOBELIUM_V1 D3:上游零参数 —— 价格键不出参,模型图标归因随行
    assert!(
        row.get("input_price").is_none(),
        "上游模型出参不得含价格键: {row}"
    );
    assert!(row["model_vendor"].is_string(), "模型归因键必带: {row}");

    // 价格字段退役(RECTIFY_V1 D2):写 → 400 physical_model_pricing_readonly
    let (status, body) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/physical-models/{id}"),
        &token,
        Some(json!({"channel_id":channel.id,"input_price":0.02,"output_price":0.04})),
    )
    .await;
    assert_eq!(status, 400, "{body}");
    assert_eq!(body["error"]["code"], "physical_model_pricing_readonly");

    // 显示名拒写(PINNACLE_V1 D4):携带 → 400 physical_model_name_readonly
    let (status, body) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/physical-models/{id}"),
        &token,
        Some(json!({"channel_id":channel.id,"name":"显示名 A"})),
    )
    .await;
    assert_eq!(status, 400, "{body}");
    assert_eq!(body["error"]["code"], "physical_model_name_readonly");
    // 缺省 PATCH(仅 channel 挂靠)→ 200,wire 锚不变
    let (status, upd) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/physical-models/{id}"),
        &token,
        Some(json!({"channel_id":channel.id})),
    )
    .await;
    assert_eq!(status, 200, "{upd}");
    let upd = unw(&upd, "physical_model");
    assert_eq!(upd["vendor_model_id"], "mock-a", "wire 锚不变");

    // vendor_model_id 不可变(RECTIFY_V1 D4)→ 400
    let (status, body) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/physical-models/{id}"),
        &token,
        Some(json!({"channel_id":channel.id,"vendor_model_id":"mock-b"})),
    )
    .await;
    assert_eq!(status, 400, "{body}");
    assert_eq!(body["error"]["code"], "physical_model_vendor_id_immutable");

    // 校验:未知渠道 400;创建携带 name → 400 拒写;wire 锚空白 → 400
    let (status, _) = req(
        &state,
        "POST",
        "/api/v1/admin/physical-models",
        &token,
        Some(json!({"channel_id":99999,"vendor_model_id":"x"})),
    )
    .await;
    assert_eq!(status, 400);
    // 显示名退役(PINNACLE_V1 D4):创建携带 name(含空格形态)→ 400
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/physical-models",
        &token,
        Some(json!({"channel_id":channel.id,"name":"has space","vendor_model_id":"mock-c"})),
    )
    .await;
    assert_eq!(status, 400, "{body}");
    assert_eq!(body["error"]["code"], "physical_model_name_readonly");
    // wire 锚含空白 → 400(vendor_model_id 格式约束)
    let (status, _) = req(
        &state,
        "POST",
        "/api/v1/admin/physical-models",
        &token,
        Some(json!({"channel_id":channel.id,"vendor_model_id":"bad id"})),
    )
    .await;
    assert_eq!(status, 400);
    // MERIDIAN_V1 D1:config.base_url 零限制(非 http scheme 亦放行)→ 201
    let (status, _) = req(
        &state,
        "POST",
        "/api/v1/admin/physical-models",
        &token,
        Some(json!({"channel_id":channel.id,"vendor_model_id":"x","config":{"base_url":"ftp://bad"}})),
    )
    .await;
    assert_eq!(status, 201);

    // 目录校验退役(VENDOR_V1 D6:一键发现仅为便捷,手填与发现无区分)→ 201
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/physical-models",
        &token,
        Some(json!({"channel_id":channel.id,"vendor_model_id":"not-in-catalog"})),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    let body = unw(&body, "physical_model");
    assert_eq!(body["vendor_model_id"], "not-in-catalog");

    // 有路由引用 → 409;删路由后 → 200
    let vm = virtual_models::create(&pool, "vm-pm", "", 0, 0, 0, "normal", true)
        .await
        .unwrap();
    let row_id: i64 = sqlx::query_scalar("SELECT id FROM physical_models WHERE model_uid = ?")
        .bind(&id)
        .fetch_one(&pool)
        .await
        .unwrap();
    virtual_models::create_route(&pool, vm.id, row_id, 100, 0, true)
        .await
        .unwrap();
    // PINNACLE_V1 D8(业主要求⑧):有路由引用不再是删除障碍 —— 级联预检
    // 呈现「将连带删除的平台模型」,删除本身无限制 200 + 级联报告。
    let (status, preview) = req(
        &state,
        "GET",
        &format!("/api/v1/admin/physical-models/{id}/cascade"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200, "{preview}");
    assert_eq!(
        preview["virtual_models"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|v| v["name"] == "vm-pm")
            .count(),
        1,
        "级联预检必须列出受影响平台模型: {preview}"
    );
    let (status, del) = req(
        &state,
        "DELETE",
        &format!("/api/v1/admin/physical-models/{id}"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200, "{del}");
    // CREST_V1 D2:级联 = 删路由腿、平台模型保留(业主裁定)
    assert_eq!(
        del["cascade"]["affected_virtual_models"][0]["name"],
        "vm-pm"
    );
    assert!(
        del["cascade"]["deleted_routes"].as_i64().unwrap() >= 1,
        "路由腿必须级联删除: {del}"
    );
    assert!(
        virtual_models::find_by_id(&pool, vm.id)
            .await
            .unwrap()
            .is_some(),
        "级联后平台模型必须保留(删路由不连坐删平台模型)"
    );
    // 物理模型已删,其路由腿清空
    let routes_left: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM virtual_model_routes WHERE physical_model_id = ?")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(routes_left, 0, "路由腿必须随物理模型删除清空");

    // 不存在 → 404
    let (status, _) = req(
        &state,
        "PATCH",
        "/api/v1/admin/physical-models/99999",
        &token,
        Some(json!({"channel_id":channel.id})),
    )
    .await;
    assert_eq!(status, 404);
}

#[tokio::test]
async fn base_url_is_unrestricted_including_private_addresses() {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into());
    // FERRUM_V1 D3:用户注册先于连接创建(owner FK)。
    let user = users::register_auto(&pool, "root", Some("root@x.com"), "hash")
        .await
        .unwrap();
    let token = state.platform.jwt.issue_access(&user.id, 0, 900).unwrap();
    let channel = channels::create(&pool, "openai-test", &user.id, "", true, "[]")
        .await
        .unwrap();
    ensure_instance(&pool, channel.id).await;

    // MERIDIAN_V1 D1:Base URL 零限制 —— 私网/环回地址可保存(自部署内网
    // 推理服务为一等场景;SSRF 守卫 fail-open 已退役);落库值经 GET 单查核验
    for (i, url) in [
        "http://127.0.0.1:11434/v1",
        "http://192.168.1.10:8000",
        "https://10.0.0.5:9443/v1",
    ]
    .into_iter()
    .enumerate()
    {
        let (status, body) =retired_channel_create(&pool, json!({"slug":format!("evil-{i}"),"vendor":"custom","user_agent":"test-runner/1.0","vendor_config":{"protocols":["openai-completions"]},"base_url":url})).await;
        assert_eq!(status, 201, "base_url={url}: {body}");
        let body = unw(&body, "channel");
        let id = body["id"].as_i64().unwrap();
        let (status, detail) = req(
            &state,
            "GET",
            &format!("/api/v1/admin/channels/{id}"),
            &token,
            None,
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            detail["channel"]["endpoints"][0]["base_url"]
                .as_str()
                .unwrap(),
            url,
            "私网地址必须原样落库"
        );
    }
    // 模型级 config.base_url 覆盖:custom 厂商同样零限制
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/physical-models",
        &token,
        Some(json!({"channel_id":channel.id,"vendor_model_id":"evil","config":{"base_url":"http://127.0.0.1:9/v1"}})),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    assert_envelope(&body, "physical_model");
}

// ─── 管理端:virtual-models + routes 全生命周期 ───────────────────────────────

#[tokio::test]
async fn virtual_models_crud_conflicts_and_guards() {
    let (state, pool, _dir, token) = admin_state().await;

    let (status, vm) = req(
        &state,
        "POST",
        "/api/v1/admin/virtual-models",
        &token,
        Some(json!({"name":"my-gpt","input_price":1.0})),
    )
    .await;
    assert_eq!(status, 201, "{vm}");
    let vm = unw(&vm, "virtual_model");
    let id = vm["id"].as_i64().unwrap();

    // 重名 → 409
    let (status, _) = req(
        &state,
        "POST",
        "/api/v1/admin/virtual-models",
        &token,
        Some(json!({"name":"my-gpt","input_price":1.0})),
    )
    .await;
    assert_eq!(status, 409);

    // 更新策略/描述
    let (status, upd) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/virtual-models/{id}"),
        &token,
        Some(json!({"description":"d","is_active":false})),
    )
    .await;
    assert_eq!(status, 200);
    let upd = unw(&upd, "virtual_model");
    assert_eq!(upd["is_active"], false);

    // UNQUADPENTIUM_V1 令⑪:策略字段退役,请求体未知字段忽略 → 200;不存在 → 404
    let (status, _) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/virtual-models/{id}"),
        &token,
        Some(json!({"routing_strategy":"telepathy"})),
    )
    .await;
    assert_eq!(status, 200);
    let (status, _) = req(
        &state,
        "PATCH",
        "/api/v1/admin/virtual-models/99999",
        &token,
        Some(json!({"description":"x"})),
    )
    .await;
    assert_eq!(status, 404);

    // IRIDIUM_V1 令⑬：计划已删除 —— 直接验证删除。
    let (status, _) = req(
        &state,
        "DELETE",
        &format!("/api/v1/admin/virtual-models/{id}"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200);
    // 已删除 → 404(硬删生效)
    let (status, _) = req(
        &state,
        "DELETE",
        &format!("/api/v1/admin/virtual-models/{id}"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, 404);
}

#[tokio::test]
async fn routes_crud_conflicts_and_scope_guard() {
    let (state, pool, _dir, token) = admin_state().await;
    let pm_id = new_physical(&pool, "gpt-r", "http://127.0.0.1:1").await;
    let vm = virtual_models::create(&pool, "vm-r", "", 1_000_000, 0, 0, "normal", true)
        .await
        .unwrap();

    // 空路由
    let (_, r) = req(
        &state,
        "GET",
        &format!("/api/v1/admin/virtual-models/{}/routes", vm.id),
        &token,
        None,
    )
    .await;
    assert_eq!(r["routes"].as_array().unwrap().len(), 0);

    // 创建
    let (status, route) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/virtual-models/{}/routes", vm.id),
        &token,
        Some(json!({"physical_model_uid":pm_uid(&pool, pm_id).await,"weight":50,"priority":1})),
    )
    .await;
    assert_eq!(status, 201, "{route}");
    let route = unw(&route, "route");
    let route_id = route["id"].as_i64().unwrap();

    // 重复(vm,pm) → 409
    let (status, _) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/virtual-models/{}/routes", vm.id),
        &token,
        Some(json!({"physical_model_uid":pm_uid(&pool, pm_id).await})),
    )
    .await;
    assert_eq!(status, 409);

    // 未知物理模型 → 400;停用物理模型 → 400
    let (status, _) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/virtual-models/{}/routes", vm.id),
        &token,
        Some(json!({"physical_model_uid":"mdl_00000000-0000-7400-8000-000000000000"})),
    )
    .await;
    assert_eq!(status, 400);
    let off_id = {
        let channel = channels::list(&pool).await.unwrap()[0].clone();
        physical_models::create(&pool, channel.id, "gpt-off", &json!({}), false)
            .await
            .unwrap()
            .id
    };
    let (status, _) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/virtual-models/{}/routes", vm.id),
        &token,
        Some(json!({"physical_model_uid":pm_uid(&pool, off_id).await})),
    )
    .await;
    // 业主令 2026-12-11 第二批：停用的上游模型仍可建立关联（启停只在选路期生效）。
    assert_eq!(status, 201);

    // 跨虚拟模型删除(route 不属于路径 vm) → 404
    let vm2 = virtual_models::create(&pool, "vm-r2", "", 1_000_000, 0, 0, "normal", true)
        .await
        .unwrap();
    let (status, _) = req(
        &state,
        "DELETE",
        &format!("/api/v1/admin/virtual-models/{}/routes/{route_id}", vm2.id),
        &token,
        None,
    )
    .await;
    assert_eq!(status, 404);

    // 正常删除 → 200;未知 vm 路由列表 → 404
    // (CADMIUM_V1 R9:这是该 Offer 的唯一腿 ⇒ 需 force 知情;守卫判据另在
    //  tests/cadium_failure.rs::cadium_last_routable_leg_guard_blocks_then_forces 钉)
    let (status, _) = req(
        &state,
        "DELETE",
        &format!(
            "/api/v1/admin/virtual-models/{}/routes/{route_id}?force=true",
            vm.id
        ),
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200);
    let (status, _) = req(
        &state,
        "GET",
        "/api/v1/admin/virtual-models/99999/routes",
        &token,
        None,
    )
    .await;
    assert_eq!(status, 404);
}

/// APEX_V1 D11:路由写路径(create/update)响应 ⊇ 列表行形 ——
/// 行级快照就地更新(ATLAS D3)自此零丢列(路由启停洗掉归属列致前端
/// `#undefined` 的根因;写响应与 `public_route_target` 同源富化)。
#[tokio::test]
async fn route_write_snapshot_supersedes_row_shape() {
    let (state, pool, _dir, token) = admin_state().await;
    let pm_id = new_physical(&pool, "gpt-snap", "http://127.0.0.1:1").await;
    let vm = virtual_models::create(&pool, "vm-snap", "", 1_000_000, 0, 0, "normal", true)
        .await
        .unwrap();

    let (status, created) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/virtual-models/{}/routes", vm.id),
        &token,
        Some(json!({"physical_model_uid":pm_uid(&pool, pm_id).await})),
    )
    .await;
    assert_eq!(status, 201, "{created}");
    let created = unw(&created, "route");
    let route_id = created["id"].as_i64().unwrap();
    for key in ["channel_id", "channel_slug", "vendor_model_id"] {
        assert!(
            created.get(key).is_some(),
            "create payload missing {key}: {created}"
        );
    }
    // PINNACLE_V1 D4:显示名桥接列随 physical_models.name 退役,写响应零该键
    assert!(
        created.get("physical_model_name").is_none(),
        "physical_model_name must be retired: {created}"
    );

    // 行级启停 PATCH 快照 = 全列富化(前端 patchItem 合并后的直接回归)
    let (status, updated) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/virtual-models/{}/routes/{route_id}", vm.id),
        &token,
        Some(json!({"is_active": false, "force": true})),
    )
    .await;
    assert_eq!(status, 200, "{updated}");
    let updated = updated["route"].clone();
    let (_, listed) = req(
        &state,
        "GET",
        &format!("/api/v1/admin/virtual-models/{}/routes", vm.id),
        &token,
        None,
    )
    .await;
    let row = &listed["routes"][0];
    assert_eq!(updated["is_active"], false);
    assert_eq!(updated["channel_slug"], row["channel_slug"]);
    assert_eq!(updated["vendor_model_id"], row["vendor_model_id"]);
    assert_eq!(updated["physical_model_name"], row["physical_model_name"]);
}

/// CAESIUM_V1 D9(业主要求⑨ · 不变量 V52):路由行的**身份与可用性状态随行自带**。
///
/// 缺陷形态(业主原话「添加的上游模型不显示模型名称而是像 #769 这样的编号,
/// 且这个平台模型不可用」)由两半组成:
/// ① 显示腿此前经「首 100 条候选页」反查物理模型再解析 slug ⇒ 上游模型 >100
///    的部署上,行名回落成 `#<自增编号>`(机制外泄);行 VO 其实一直携带
///    `channel_slug/vendor_model_id`(INNER JOIN 非空),本用例把它钉成契约;
/// ② 可用性腿:调用期候选按「上游模型启停 / 渠道启停 / 有效协议集」静默筛除,
///    而路由行自身的 `is_active` 仍为真 ⇒ 管理台此前**无从呈现**「开着却不会
///    被调用」。现两枚启停位随 VO 自带,本用例逐条翻转到 false 并断言可辨。
#[tokio::test]
async fn caesium_route_rows_carry_identity_and_availability() {
    let (state, pool, _dir, token) = admin_state().await;
    let pm_id = new_physical(&pool, "wire-anchor-x", "http://127.0.0.1:1").await;
    let vm = virtual_models::create(&pool, "vm-identity", "", 1_000_000, 0, 0, "normal", true)
        .await
        .unwrap();
    let (status, created) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/virtual-models/{}/routes", vm.id),
        &token,
        Some(json!({"physical_model_uid": pm_uid(&pool, pm_id).await})),
    )
    .await;
    assert_eq!(status, 201, "{created}");
    let created = unw(&created, "route");

    // ── ① 身份自带:写响应即携带非空 slug/锚(列表腿在下方逐条断言) ──────────
    for key in ["channel_slug", "vendor_model_id"] {
        let v = &created[key];
        assert!(
            v.as_str().is_some_and(|s| !s.is_empty()),
            "create 缺非空 {key}: {created}"
        );
    }
    assert_eq!(created["vendor_model_id"], "wire-anchor-x");
    assert_eq!(created["physical_model_is_active"], true, "{created}");
    assert_eq!(created["channel_is_active"], true, "{created}");

    // ── ② 可用性旗标:双真起步 ─────────────────────────────────────────────
    let (_, listed) = req(
        &state,
        "GET",
        &format!("/api/v1/admin/virtual-models/{}/routes", vm.id),
        &token,
        None,
    )
    .await;
    let row = &listed["routes"][0];
    assert_eq!(row["vendor_model_id"], "wire-anchor-x");
    assert_eq!(row["physical_model_is_active"], true, "{row}");
    assert_eq!(row["channel_is_active"], true, "{row}");

    // 上游模型停用 → 路由自身仍开着,但「不会被调用」必须可见
    let (status, _) = req(
        &state,
        "PATCH",
        &format!(
            "/api/v1/admin/physical-models/{}",
            pm_uid(&pool, pm_id).await
        ), // DUBNIUM D4:Path 收专业 ID
        &token,
        Some(json!({"is_active": false, "force": true})),
    )
    .await;
    assert_eq!(status, 200, "上游模型停用补丁失败");
    let (_, listed) = req(
        &state,
        "GET",
        &format!("/api/v1/admin/virtual-models/{}/routes", vm.id),
        &token,
        None,
    )
    .await;
    let row = &listed["routes"][0];
    assert_eq!(row["is_active"], true, "路由自身启停不受目标启停牵连");
    assert_eq!(row["physical_model_is_active"], false, "{row}");
    assert_eq!(row["channel_is_active"], true, "{row}");

    // 先登记再停用渠道：153 实例启停从渠道同源，停用实例不能新增路由。
    // FERRUM_V1 D3:owner 必填(FK → users)——取库内首用户。
    let owner: String = sqlx::query_scalar("SELECT id FROM users ORDER BY created_at, id LIMIT 1")
        .fetch_one(&pool)
        .await
        .unwrap();
    let dead_channel = channels::create(
        &pool,
        "dead-channel",
        &owner,
        "",
        true,
        "[\"openai-completions\"]",
    )
    .await
    .unwrap();
    channel_endpoints::create(&pool, dead_channel.id, "http://127.0.0.1:1", 100, true)
        .await
        .unwrap();
    ensure_instance(&pool, dead_channel.id).await;
    let dead_pm =
        physical_models::create(&pool, dead_channel.id, "wire-anchor-dead", &json!({}), true)
            .await
            .unwrap();
    let (status, _) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/virtual-models/{}/routes", vm.id),
        &token,
        Some(json!({"physical_model_uid": pm_uid(&pool, dead_pm.id).await})),
    )
    .await;
    assert_eq!(status, 201, "先在启用实例登记路由");
    sqlx::query("UPDATE channels SET is_active = 0 WHERE id = ?")
        .bind(dead_channel.id)
        .execute(&pool)
        .await
        .unwrap();
    let (_, listed) = req(
        &state,
        "GET",
        &format!("/api/v1/admin/virtual-models/{}/routes", vm.id),
        &token,
        None,
    )
    .await;
    let dead_uid = pm_uid(&pool, dead_pm.id).await;
    let row = listed["routes"]
        .as_array()
        .expect("routes 数组")
        .iter()
        .find(|r| r["physical_model_id"] == json!(dead_uid))
        .expect("停用渠道路由行");
    assert_eq!(row["channel_slug"], "dead-channel");
    assert_eq!(row["vendor_model_id"], "wire-anchor-dead");
    assert_eq!(row["is_active"], true, "路由自身启停独立");
    assert_eq!(row["channel_is_active"], false, "{row}");
    assert_eq!(row["physical_model_is_active"], true, "{row}");
}

// ─── 管理端:plans + 模型关联 全生命周期 ──────────────────────────────────────

#[tokio::test]
async fn revoke_sessions_endpoint_invalidates_refresh_token() {
    let (state, _pool, _dir, admin_token) = admin_state().await;
    raw_req(
        &state,
        "POST",
        "/api/v1/auth/register",
        None,
        Some("application/json"),
        &json!({"username":"revoked","email":"revoked@x.com","password":"Passw0rd123"}).to_string(),
    )
    .await;
    let (_, pair) = raw_req(
        &state,
        "POST",
        "/api/v1/auth/login",
        None,
        Some("application/json"),
        &json!({"username":"revoked","password":"Passw0rd123"}).to_string(),
    )
    .await;
    let refresh = pair["refresh_token"].as_str().unwrap().to_string();
    let me = state
        .platform
        .jwt
        .verify_access(pair["access_token"].as_str().unwrap())
        .unwrap();
    let uid: String = me.sub;

    let (status, _) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/users/{uid}/revoke-sessions"),
        &admin_token,
        None,
    )
    .await;
    assert_eq!(status, 200);
    let (status, _) = req(
        &state,
        "POST",
        "/api/v1/auth/refresh",
        "",
        Some(json!({"refresh_token": refresh})),
    )
    .await;
    assert_eq!(status, 401);
}

#[tokio::test]
async fn reset_password_rejects_weak_and_revokes_sessions() {
    let (state, pool, _dir, token) = admin_state().await;
    let user = users::register_auto(&pool, "wpw", Some("wpw@x.com"), "hash")
        .await
        .unwrap();
    // 弱密码 → 400
    let (status, _) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/users/{}/password", user.id),
        &token,
        Some(json!({"password":"short"})),
    )
    .await;
    assert_eq!(status, 400);
    // 合法 → 200 且 token_version 递增
    let (status, _) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/users/{}/password", user.id),
        &token,
        Some(json!({"password":"NewPass123"})),
    )
    .await;
    assert_eq!(status, 200);
    let tv: i64 = sqlx::query_scalar("SELECT token_version FROM users WHERE id = ?")
        .bind(&user.id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(tv, 1);
}

// ─── 用量端点(管理端 + 分页 clamp)──────────────────────────────────────────

#[tokio::test]
async fn admin_usage_logs_and_summary_support_user_filter() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone());
    let alice = state
        .platform
        .jwt
        .issue_access(&seed.user_id, 0, 900)
        .unwrap();
    for _ in 0..2 {
        req(
            &state,
            "POST",
            "/v1/chat/completions",
            &alice,
            Some(json!({"model":"my-gpt","messages":[{"role":"user","content":"hi"}]})),
        )
        .await;
    }
    state.business.reporter.flush().await.unwrap();

    // seed_full 的首个用户 alice 即管理员(空库首注册自举),兼作管理端调用方
    let boss = alice.clone();

    let (_, logs) = req(
        &state,
        "GET",
        "/api/v1/admin/usage/logs?direction=consumed",
        &boss,
        None,
    )
    .await;
    assert_eq!(logs["total"], 2);
    let (_, logs) = req(
        &state,
        "GET",
        &format!("/api/v1/admin/usage/logs?user_id={}", seed.user_id),
        &boss,
        None,
    )
    .await;
    assert_eq!(logs["total"], 2);
    let (_, logs) = req(
        &state,
        "GET",
        "/api/v1/admin/usage/logs?user_id=99999",
        &boss,
        None,
    )
    .await;
    assert_eq!(logs["total"], 0);

    // WO-151(业主令②):缺省方向 = all(三向信封);消费单形锚显式 consumed。
    let (_, summary) = req(
        &state,
        "GET",
        "/api/v1/admin/usage/summary?direction=consumed",
        &boss,
        None,
    )
    .await;
    assert_eq!(summary["calls"], 2);
    assert_eq!(summary["total_tokens"], 36);
    let (_, summary) = req(
        &state,
        "GET",
        &format!(
            "/api/v1/admin/usage/summary?user_id={}&direction=consumed",
            seed.user_id
        ),
        &boss,
        None,
    )
    .await;
    assert_eq!(summary["calls"], 2);

    // 用户端日志分页 clamp + 派生模型名列
    let (_, logs) = req(
        &state,
        "GET",
        "/api/v1/usage/logs?page=0&page_size=999",
        &alice,
        None,
    )
    .await;
    assert_eq!(logs["page"], 1);
    assert_eq!(logs["page_size"], 100);
    assert_eq!(logs["data"][0]["virtual_model_name"], "my-gpt");
}

// ─── invoker 失败路径与流式断连计费 ──────────────────────────────────────────

#[tokio::test]
async fn all_candidates_fail_returns_5xx_and_logs_error() {
    let (pool, _dir) = setup_db().await;
    let fail = spawn_mock_upstream(MockMode::Fail).await;
    let seed = seed_full(&pool, &fail.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, fail.base_url.clone());
    let token = state
        .platform
        .jwt
        .issue_access(&seed.user_id, 0, 900)
        .unwrap();

    let (status, body) = req(
        &state,
        "POST",
        "/v1/chat/completions",
        &token,
        Some(json!({"model":"my-gpt","messages":[{"role":"user","content":"hi"}]})),
    )
    .await;
    // UNBITRIUM_V1 D4(业主令⑥):上游 5xx → 网关自有 503(上游码仅台账)。
    assert_eq!(status, 503, "{body}");
    state.business.reporter.flush().await.unwrap();
    // 令⑨:客户端语义位(`error_message`)= 网关自有文案;上游原文只入取证位。
    let (n, msg, detail): (i64, Option<String>, Option<String>) = sqlx::query_as(
        "SELECT COUNT(*), MAX(error_message), MAX(upstream_detail) FROM call_logs WHERE status = 0 AND user_id = ?",
    )
    .bind(&seed.user_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(n, 1);
    assert!(!msg.unwrap().contains("boom"), "客户端语义位不得装上游原文");
    assert!(detail.unwrap().contains("boom"), "上游原文必须留在取证位");
    // 上游错误指标已接线
    let rendered = state.business.metrics.render(0, 0, &[], (0, 0, 0));
    assert!(
        rendered.contains("hermes_router_upstream_errors_total 1"),
        "{rendered}"
    );
}

#[tokio::test]
async fn no_routed_physical_model_returns_503() {
    let (pool, _dir) = setup_db().await;
    let user = users::register_auto(&pool, "lonely", Some("l@x.com"), "hash")
        .await
        .unwrap();
    let vm = virtual_models::create(&pool, "no-route", "", 0, 0, 0, "normal", true)
        .await
        .unwrap();
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into());
    let token = state.platform.jwt.issue_access(&user.id, 0, 900).unwrap();

    let (status, body) = req(
        &state,
        "POST",
        "/v1/chat/completions",
        &token,
        Some(json!({"model":"no-route","messages":[{"role":"user","content":"hi"}]})),
    )
    .await;
    assert_eq!(status, 503, "{body}");
    // RECTIFY_V2 D1:免费计价落地 —— 零价平台模型可被路由;
    // 无路由候选 → 503 no_physical_models_routed(价格语义已从路由判定中移除)
    assert_eq!(body["error"]["code"], "no_physical_models_routed");
}

/// RECTIFY_V2 T-P1:0 = 免费 —— 双零平台模型 chat 放行,cost 记 0,
/// call_logs 照写(免费不丢账);CALIBER_V1:模态声明 image 输出,生图同放行。
#[tokio::test]
async fn zero_priced_virtual_model_serves_chat_and_images_free() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    // CALIBER_V1:seed 基准价 10/30/2(USD/1M);改写为全零(免费);
    // 模态沿用 seed 快照(output 含 image → images 端点可用)
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let row = virtual_models::find_by_id(&pool, seed.virtual_model_id)
        .await
        .unwrap()
        .unwrap();
    virtual_models::update(
        &pool,
        seed.virtual_model_id,
        &row.name,
        &row.description,
        0,
        0,
        0,
        "normal",
        true,
    )
    .await
    .unwrap();
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone());
    let jwt = state
        .platform
        .jwt
        .issue_access(&seed.user_id, 0, 900)
        .unwrap();

    let (status, body) = req(
        &state,
        "POST",
        "/v1/chat/completions",
        &jwt,
        Some(json!({"model":"my-gpt","messages":[{"role":"user","content":"hi"}]})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let (status, images) = req(
        &state,
        "POST",
        "/v1/images/generations",
        &jwt,
        Some(json!({"model": "my-gpt", "prompt": "a cat"})),
    )
    .await;
    assert_eq!(status, 200, "{images}");

    // 免费不丢账:两条成功日志,cost 均为 0(GRANITE_V1 D1:张数计量退役)
    state.business.reporter.flush().await.unwrap();
    let (status, logs) = req(&state, "GET", "/api/v1/usage/logs", &jwt, None).await;
    assert_eq!(status, 200);
    let rows = logs["data"].as_array().unwrap();
    assert_eq!(rows.len(), 2, "{logs}");
    for log in rows {
        assert_eq!(log["status"], "success");
        // FLEROVIUM:免费 = 折后应结额 0(定价事实);钱包实付投影同 0
        assert_eq!(log["quote"], 0.0);
        assert_eq!(log["paid"], 0.0);
        assert!(log.get("images").is_none(), "张数计量应已退役: {log}");
    }
}

/// 发起流式 chat 请求并收集完整 SSE 文本(FULL_V1 T1.3 断言用)。
async fn post_stream(state: &AppState, token: &str, body: Value) -> String {
    let mut b = Request::builder()
        .method("POST")
        .uri("/v1/chat/completions")
        .header("content-type", "application/json");
    for (k, v) in bearer(token) {
        b = b.header(k.unwrap(), v);
    }
    let resp = build_app(state.clone())
        .oneshot(b.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    String::from_utf8_lossy(&bytes).to_string()
}

/// FULL_V1 T1.2:上游富信封(n>1 / logprobs / usage 细节)无损直返,仅 model 改写。
#[tokio::test]
async fn chat_full_envelope_passthrough_n_and_logprobs() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Rich).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone());
    let token = state
        .platform
        .jwt
        .issue_access(&seed.user_id, 0, 900)
        .unwrap();

    let (status, body) = req(
        &state,
        "POST",
        "/v1/chat/completions",
        &token,
        Some(json!({"model":"my-gpt","messages":[{"role":"user","content":"hi"}]})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["id"], "chatcmpl-rich");
    assert_eq!(body["object"], "chat.completion");
    assert_eq!(body["model"], "my-gpt", "model 必须改写为虚拟模型名");
    assert_eq!(
        body["choices"].as_array().unwrap().len(),
        2,
        "n>1 多候选必须保真"
    );
    assert!(
        body["choices"][0]["logprobs"]["content"].is_array(),
        "logprobs 必须保真"
    );
    assert_eq!(body["choices"][1]["finish_reason"], "length");
    assert_eq!(
        body["usage"]["completion_tokens_details"]["reasoning_tokens"], 3,
        "usage 细节必须保真"
    );
    assert_eq!(body["system_fingerprint"], "fp_1");
}

/// FULL_V1 T1.3:客户端未请求 include_usage 时 usage 终帧被抑制(计费照常)。
#[tokio::test]
async fn stream_usage_chunk_filtered_unless_requested() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone());
    let token = state
        .platform
        .jwt
        .issue_access(&seed.user_id, 0, 900)
        .unwrap();

    let text = post_stream(
        &state,
        &token,
        json!({"model":"my-gpt","messages":[{"role":"user","content":"hi"}],"stream":true}),
    )
    .await;
    assert!(
        !text.contains("\"choices\":[]"),
        "未请求 include_usage 时不得出现 usage 终帧: {text}"
    );
    assert!(text.contains("data: [DONE]"));

    state.business.reporter.flush().await.unwrap();
    let (n, prompt, completion): (i64, i64, i64) = sqlx::query_as(
        "SELECT COUNT(*), MAX(prompt_tokens), MAX(completion_tokens) \
         FROM call_logs WHERE user_id = ? AND status = 1",
    )
    .bind(&seed.user_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(n, 1, "抑制 usage 帧不影响强制计费");
    assert_eq!((prompt, completion), (10, 8));
}

/// VANADIUM_V1 D7(第二十一次后令⑥,V117):流式回程 `model` 必须回显客户端请求的
/// 平台模型名 —— 上游按自己的身份回报物理名,而该腿此前字节裸透传,导致同一个请求
/// `stream=true` 出物理名、`stream=false` 出平台名(`build_chat_response` 改写)。
/// 本用例钉的是**两轨相等**,不是单轨形状。
#[tokio::test]
async fn stream_and_json_legs_echo_the_requested_model_name() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone());
    let token = state
        .platform
        .jwt
        .issue_access(&seed.user_id, 0, 900)
        .unwrap();

    // 流式腿:每帧的 model == 请求值(含 usage 终帧,故显式请求 include_usage)
    let text = post_stream(
        &state,
        &token,
        json!({
            "model": "my-gpt",
            "messages": [{"role":"user","content":"hi"}],
            "stream": true,
            "stream_options": {"include_usage": true},
        }),
    )
    .await;
    let mut frames = 0usize;
    for line in text.lines() {
        let Some(payload) = line.strip_prefix("data:").map(str::trim) else {
            continue;
        };
        if payload == "[DONE]" {
            continue;
        }
        let v: Value = serde_json::from_str(payload).unwrap_or_else(|e| panic!("{payload}: {e}"));
        assert_eq!(
            v["model"], "my-gpt",
            "流式帧必须回显请求的平台模型名: {payload}"
        );
        frames += 1;
    }
    assert!(frames >= 2, "至少 content 帧 + usage 终帧,实测 {frames}");

    // 上游收到的是物理名(改写只发生在回程,锚没被动)
    let sent = mock.last_body.lock().unwrap().clone();
    assert_ne!(sent["model"], "my-gpt", "上行仍必须是物理锚");

    // 非流式腿:同一请求值 ⇒ 两轨逐字相同
    let (status, body) = req(
        &state,
        "POST",
        "/v1/chat/completions",
        &token,
        Some(json!({"model":"my-gpt","messages":[{"role":"user","content":"hi"}]})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        body["model"], "my-gpt",
        "流式与非流式回程模型名必须相等(V117)"
    );

    state.business.reporter.flush().await.unwrap();
}

/// INDIUM_V1 D3/D1-b(AC-08/AC-09)。
///
/// 上游整份不回 usage 的流:① ttft 只认**内容**帧 —— mock 的首帧是 role-only
/// 空 delta、与内容帧之间真等 150ms ⇒ `ttft_ms >= 100` 才是真值,旧帧启发实测
/// ≈0(把首帧当首字);② 正常收尾无 usage 保持成功，未知用量不估字符、不收费。
/// 顺带钉 D5(V214):推理面响应头 = `no-store, must-revalidate` +
/// `x-accel-buffering: no`,且逐跳头 `connection` 不得出现(RFC 9110 §8.2.3)。
#[tokio::test]
async fn indium_stream_no_usage_is_free_and_ttft_is_content_gated() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::NoUsageStream).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone());
    let token = state
        .platform
        .jwt
        .issue_access(&seed.user_id, 0, 900)
        .unwrap();

    let mut b = Request::builder()
        .method("POST")
        .uri("/v1/chat/completions")
        .header("content-type", "application/json");
    for (k, v) in bearer(&token) {
        b = b.header(k.unwrap(), v);
    }
    let resp = build_app(state.clone())
        .oneshot(
            b.body(Body::from(
                json!({"model":"my-gpt","messages":[{"role":"user","content":"hi"}],"stream":true})
                    .to_string(),
            ))
            .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    // D5 头断言(单点声明于 security_headers 中间件)
    let headers = resp.headers().clone();
    assert_eq!(
        headers.get("cache-control").unwrap(),
        "no-store, must-revalidate",
        "推理面缓存禁绝必须生效(V214)"
    );
    assert_eq!(
        headers.get("x-accel-buffering").unwrap(),
        "no",
        "R3:必须自宣「不得被代理缓冲」"
    );
    assert!(
        headers.get("connection").is_none(),
        "逐跳头 connection 不得出现在响应(RFC 9110 §8.2.3)"
    );
    let text =
        String::from_utf8_lossy(&resp.into_body().collect().await.unwrap().to_bytes()).to_string();
    assert!(text.contains("hello world"), "内容帧必须透传: {text}");

    state.business.reporter.flush().await.unwrap();
    let (status, completion, estimated, ttft): (i64, i64, i64, Option<i64>) = sqlx::query_as(
        "SELECT status, completion_tokens, usage_estimated, ttft_ms \
         FROM call_logs ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(status, 1, "上游无 usage 的正常收尾 = SUCCESS");
    assert_eq!(completion, 0, "无 usage 不得估字符");
    assert_eq!(estimated, 1, "缺 usage 的不可靠计量标志保真");
    let cost: i64 = sqlx::query_scalar("SELECT SUM(quote_micros) FROM call_logs")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(cost, 0, "无可靠 usage 不收 token 费用");
    let ttft = ttft.expect("AC-08:内容帧必然置位 ttft");
    assert!(
        ttft >= 100,
        "ttft 必须取内容帧时刻(>=100ms),不得取 role-only 首帧: {ttft}"
    );
}

/// FULL_V1 T1.3:显式请求 include_usage 时 usage 终帧透传。
#[tokio::test]
async fn stream_usage_chunk_passed_when_requested() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone());
    let token = state
        .platform
        .jwt
        .issue_access(&seed.user_id, 0, 900)
        .unwrap();

    let text = post_stream(
        &state,
        &token,
        json!({
            "model":"my-gpt",
            "messages":[{"role":"user","content":"hi"}],
            "stream":true,
            "stream_options":{"include_usage":true}
        }),
    )
    .await;
    assert!(
        text.contains("\"choices\":[]") && text.contains("\"usage\""),
        "显式请求 include_usage 时 usage 终帧必须透传: {text}"
    );
}

#[tokio::test]
async fn stream_client_disconnect_bills_delivered_usage() {
    let (pool, _dir) = setup_db().await;
    // WO-149 T2:断连判据 = 接收端关闭时终止符未见的**真中断**。Ok 档整流
    // 单块速达(首帧即含 [DONE]),读一帧再弃 = 客户端已收全量 ⇒ 按协议事实记
    // 成功(T2 根修语义);真中断形态 = StreamHang(首帧后上游挂起)。
    let mock = spawn_mock_upstream(MockMode::StreamHang).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone());
    let token = state
        .platform
        .jwt
        .issue_access(&seed.user_id, 0, 900)
        .unwrap();

    let mut req_builder = Request::builder()
        .method("POST")
        .uri("/v1/chat/completions")
        .header("content-type", "application/json");
    for (k, v) in bearer(&token) {
        req_builder = req_builder.header(k.unwrap(), v);
    }
    let resp = build_app(state.clone())
        .oneshot(
            req_builder
                .body(Body::from(
                    json!({"model":"my-gpt","messages":[{"role":"user","content":"hi"}],"stream":true})
                        .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    let mut body = resp.into_body();
    // 只取第一帧即放弃(模拟客户端断连)
    let _ = body.frame().await;
    drop(body);

    // 异步取消终结须等消费行 status 从 NULL 转为失败，不把 active 行当完成。
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    let mut found = false;
    loop {
        state.business.reporter.flush().await.unwrap();
        let (cnt, s, m): (i64, Option<i64>, Option<String>) = sqlx::query_as(
            "SELECT COUNT(*), MAX(status), MAX(error_message) FROM call_logs \
             WHERE user_id = ? AND record_type = 'consumption' AND status IS NOT NULL",
        )
        .bind(&seed.user_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        if cnt >= 1 {
            found = true;
            let (n, status, msg) = (cnt, s, m);
            assert_eq!(n, 1, "断连必须恰好落一条账(零丢失 + 幂等)");
            assert_eq!(status, Some(0), "APOGEE V2:status 整数轨(0 = error)");
            assert_eq!(msg.as_deref(), Some("client disconnected mid-stream"));
            break;
        }
        if tokio::time::Instant::now() >= deadline {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(found, "断连兜底行未在等待窗口内落账(零丢失不变量被破坏)");
    let rows: Vec<(i64, i64)> = sqlx::query_as(
        "SELECT status, quote_micros FROM call_logs WHERE request_id = \
         (SELECT request_id FROM call_logs WHERE user_id = ? AND record_type = 'consumption')",
    )
    .bind(&seed.user_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 2, "消费和实际出站生产各一行");
    assert!(
        rows.iter()
            .all(|(status, quote)| *status == 0 && *quote > 0),
        "2026-12-12 令②:断连已交付用量双方金额非零: {rows:?}"
    );
    let charged: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM wallet_transactions WHERE kind IN ('usage', 'producer_income')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(charged >= 1, "断连已交付用量必须产生扣款");
}

// ─── openai-responses 驱动网关级集成(FULL_V1 T3.5)───────────────────────────

async fn responses_state(
    pool: sqlx::SqlitePool,
    cfg: hermes_router_gateway::config::Config,
    _base_url: &str,
) -> AppState {
    let vendor =
        hermes_core_protocol_openai_responses::ResponsesDriver::new(reqwest::Client::new());
    let state = build_state_with_drivers(pool, cfg, vec![std::sync::Arc::new(vendor)]);
    // CURIUM D6(CU-13):快照装载(fixture 直改库后构造,须吃真实库值而非 fallback)
    state.platform.reload_gateway_settings().await;
    state
}

/// 非流式:统一请求被翻译为 Responses 方言(input/instructions/store),
/// 客户端收到 OpenAI 形态信封(model 改写为虚拟名)且计费落账。
#[tokio::test]
async fn responses_driver_gateway_roundtrip() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_responses_upstream().await;
    let seed = seed_full_with_vendor(
        &pool,
        "openai-responses-scaffold",
        &mock.base_url,
        "priority_weight",
        1,
    )
    .await;
    // NOVA_V1 D4:chat 入口 × responses 腿 = 转换链路(egress = 有效集首项);
    // 原生直连口径由 protocol_matrix::native_multi_protocol_vendor_serves_all_ingresses 固化
    hermes_router_gateway::db::settings::set(&pool, "protocol_conversion_enabled", "true")
        .await
        .unwrap();
    let cfg = test_config(&pool_path(&_dir));
    let state = responses_state(pool.clone(), cfg, &mock.base_url).await;
    let token = state
        .platform
        .jwt
        .issue_access(&seed.user_id, 0, 900)
        .unwrap();

    let (status, body) = req(
        &state,
        "POST",
        "/v1/chat/completions",
        &token,
        Some(json!({"model":"my-gpt","messages":[
            {"role":"system","content":"be brief"},
            {"role":"user","content":"hi"}
        ]})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["object"], "chat.completion");
    assert_eq!(body["model"], "my-gpt", "model 必须为虚拟模型名");
    assert_eq!(
        body["choices"][0]["message"]["content"],
        "hi from responses"
    );
    assert_eq!(body["usage"]["prompt_tokens"], 9);
    assert_eq!(
        body["usage"]["completion_tokens_details"]["reasoning_tokens"],
        2
    );

    // 上游收到的必须是 Responses 方言请求
    let upstream_body = mock.last_body.lock().unwrap().clone();
    assert_eq!(upstream_body["model"], "gpt-4o-0", "上游模型名为物理模型名");
    assert_eq!(upstream_body["instructions"], "be brief");
    assert_eq!(
        upstream_body["input"][0]["content"],
        json!([{"type": "input_text", "text": "hi"}])
    );
    assert_eq!(upstream_body["store"], false, "store 默认显式关闭");
    assert!(upstream_body.get("stream").is_none());

    state.business.reporter.flush().await.unwrap();
    let (n, prompt, completion): (i64, i64, i64) = sqlx::query_as(
        "SELECT COUNT(*), MAX(prompt_tokens), MAX(completion_tokens) \
         FROM call_logs WHERE user_id = ? AND status = 1",
    )
    .bind(&seed.user_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(n, 1);
    assert_eq!((prompt, completion), (9, 7));
}

/// 流式:Responses SSE 事件被翻译为 OpenAI chunk 流,计费照常落账,
/// 客户端未请求 include_usage 时无 usage 终帧。
#[tokio::test]
async fn responses_driver_gateway_stream_roundtrip() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_responses_upstream().await;
    let seed = seed_full_with_vendor(
        &pool,
        "openai-responses-scaffold",
        &mock.base_url,
        "priority_weight",
        1,
    )
    .await;
    // NOVA_V1 D4:chat 入口 × responses 腿 = 转换链路(egress = 有效集首项);
    // 原生直连口径由 protocol_matrix::native_multi_protocol_vendor_serves_all_ingresses 固化
    hermes_router_gateway::db::settings::set(&pool, "protocol_conversion_enabled", "true")
        .await
        .unwrap();
    let cfg = test_config(&pool_path(&_dir));
    let state = responses_state(pool.clone(), cfg, &mock.base_url).await;
    let token = state
        .platform
        .jwt
        .issue_access(&seed.user_id, 0, 900)
        .unwrap();

    let mut b = Request::builder()
        .method("POST")
        .uri("/v1/chat/completions")
        .header("content-type", "application/json");
    for (k, v) in bearer(&token) {
        b = b.header(k.unwrap(), v);
    }
    let resp = build_app(state.clone())
        .oneshot(
            b.body(Body::from(
                json!({"model":"my-gpt","messages":[{"role":"user","content":"hi"}],"stream":true})
                    .to_string(),
            ))
            .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let text = String::from_utf8_lossy(&bytes);
    assert!(
        text.contains("\"role\":\"assistant\""),
        "首帧带 role: {text}"
    );
    assert!(text.contains("hello"), "增量内容必须出现: {text}");
    assert!(text.contains("\"finish_reason\":\"stop\""));
    assert!(text.contains("data: [DONE]"));
    assert!(
        !text.contains("\"usage\""),
        "未请求 include_usage 不得有 usage 帧: {text}"
    );

    state.business.reporter.flush().await.unwrap();
    let (n, prompt, completion): (i64, i64, i64) = sqlx::query_as(
        "SELECT COUNT(*), MAX(prompt_tokens), MAX(completion_tokens) \
         FROM call_logs WHERE user_id = ? AND status = 1",
    )
    .bind(&seed.user_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(n, 1);
    assert_eq!((prompt, completion), (10, 8));
}

// ─── anthropic 驱动网关级集成(FULL_V1 T4.4)─────────────────────────────────

async fn anthropic_state(
    pool: sqlx::SqlitePool,
    cfg: hermes_router_gateway::config::Config,
    _base_url: &str,
) -> AppState {
    let vendor =
        hermes_core_protocol_anthropic_messages::AnthropicDriver::new(reqwest::Client::new());
    let state = build_state_with_drivers(pool, cfg, vec![std::sync::Arc::new(vendor)]);
    // CURIUM D6(CU-13):快照装载(fixture 直改库后构造,须吃真实库值而非 fallback)
    state.platform.reload_gateway_settings().await;
    state
}

/// 非流式:统一请求被翻译为 Anthropic 方言(system 顶层合并),
/// 客户端收到 OpenAI 形态信封(model 改写为虚拟名)且计费落账。
#[tokio::test]
async fn anthropic_driver_gateway_roundtrip() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_anthropic_upstream().await;
    let seed = seed_full_with_vendor(
        &pool,
        "anthropic-messages-scaffold",
        &mock.base_url,
        "priority_weight",
        1,
    )
    .await;
    // NOVA_V1 D4:chat 入口 × anthropic 腿 = 转换链路(egress = 有效集首项);
    // 原生直连口径由 protocol_matrix::native_multi_protocol_vendor_serves_all_ingresses 固化
    hermes_router_gateway::db::settings::set(&pool, "protocol_conversion_enabled", "true")
        .await
        .unwrap();
    let cfg = test_config(&pool_path(&_dir));
    let state = anthropic_state(pool.clone(), cfg, &mock.base_url).await;
    let token = state
        .platform
        .jwt
        .issue_access(&seed.user_id, 0, 900)
        .unwrap();

    let (status, body) = req(
        &state,
        "POST",
        "/v1/chat/completions",
        &token,
        Some(json!({"model":"my-gpt","messages":[
            {"role":"system","content":"be brief"},
            {"role":"user","content":"hi"}
        ]})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["object"], "chat.completion");
    assert_eq!(body["model"], "my-gpt", "model 必须为虚拟模型名");
    assert_eq!(
        body["choices"][0]["message"]["content"],
        "hi from anthropic"
    );
    assert_eq!(body["choices"][0]["finish_reason"], "stop");
    assert_eq!(body["usage"]["prompt_tokens"], 9);

    // 上游收到的必须是 Anthropic 方言请求
    let upstream_body = mock.last_body.lock().unwrap().clone();
    assert_eq!(upstream_body["model"], "gpt-4o-0", "上游模型名为物理模型名");
    assert_eq!(upstream_body["system"], "be brief");
    assert_eq!(upstream_body["max_tokens"], 4096, "缺省 max_tokens");
    assert!(upstream_body.get("stream").is_none());

    state.business.reporter.flush().await.unwrap();
    let (n, prompt, completion): (i64, i64, i64) = sqlx::query_as(
        "SELECT COUNT(*), MAX(prompt_tokens), MAX(completion_tokens) \
         FROM call_logs WHERE user_id = ? AND status = 1",
    )
    .bind(&seed.user_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(n, 1);
    assert_eq!((prompt, completion), (9, 7));
}

/// 流式:Anthropic SSE 事件被翻译为 OpenAI chunk 流,计费照常落账,
/// 客户端未请求 include_usage 时无 usage 终帧。
#[tokio::test]
async fn anthropic_driver_gateway_stream_roundtrip() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_anthropic_upstream().await;
    let seed = seed_full_with_vendor(
        &pool,
        "anthropic-messages-scaffold",
        &mock.base_url,
        "priority_weight",
        1,
    )
    .await;
    // NOVA_V1 D4:chat 入口 × anthropic 腿 = 转换链路(egress = 有效集首项);
    // 原生直连口径由 protocol_matrix::native_multi_protocol_vendor_serves_all_ingresses 固化
    hermes_router_gateway::db::settings::set(&pool, "protocol_conversion_enabled", "true")
        .await
        .unwrap();
    let cfg = test_config(&pool_path(&_dir));
    let state = anthropic_state(pool.clone(), cfg, &mock.base_url).await;
    let token = state
        .platform
        .jwt
        .issue_access(&seed.user_id, 0, 900)
        .unwrap();

    let mut b = Request::builder()
        .method("POST")
        .uri("/v1/chat/completions")
        .header("content-type", "application/json");
    for (k, v) in bearer(&token) {
        b = b.header(k.unwrap(), v);
    }
    let resp = build_app(state.clone())
        .oneshot(
            b.body(Body::from(
                json!({"model":"my-gpt","messages":[{"role":"user","content":"hi"}],"stream":true})
                    .to_string(),
            ))
            .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let text = String::from_utf8_lossy(&bytes);
    assert!(
        text.contains("\"role\":\"assistant\""),
        "首帧带 role: {text}"
    );
    assert!(text.contains("hello"), "增量内容必须出现: {text}");
    assert!(text.contains("\"finish_reason\":\"stop\""));
    assert!(text.contains("data: [DONE]"));
    assert!(
        !text.contains("\"usage\""),
        "未请求 include_usage 不得有 usage 帧: {text}"
    );

    state.business.reporter.flush().await.unwrap();
    let (n, prompt, completion): (i64, i64, i64) = sqlx::query_as(
        "SELECT COUNT(*), MAX(prompt_tokens), MAX(completion_tokens) \
         FROM call_logs WHERE user_id = ? AND status = 1",
    )
    .bind(&seed.user_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(n, 1);
    assert_eq!((prompt, completion), (10, 8));
}

// ─── G-AP1 API 密钥体系(FULL_V1 T5.3/T5.4)───────────────────────────────────

/// 帮助:为 user 创建一把 sk- 密钥,返回 (完整 key, key_id)。
async fn create_key_for(state: &AppState, user_id: &str) -> (String, i64) {
    let jwt = state.platform.jwt.issue_access(user_id, 0, 900).unwrap();
    let (status, body) = req(
        state,
        "POST",
        "/api/v1/keys",
        &jwt,
        Some(json!({"name": "e2e"})),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    let body = unw(&body, "key");
    let sk = body["key"].as_str().unwrap().to_string();
    let id = body["id"].as_i64().unwrap();
    (sk, id)
}

/// T5.3:密钥 CRUD 生命周期 —— 列表**只出掩码**(OSMIUM_V1 D2,业主要求② · 不变量 V65)、
/// 明文经单实体 `reveal`、硬删幂等 404、上限 409。
///
/// 本令**否决** RHODIUM_V1 D6「列表行直显完整明文」:整行 JSON 里不得出现明文子串,
/// 于是肩窥 / 截图 / 无障碍树三重外泄面与「100 行 = 100 次 AES-GCM 解密」一起消失。
#[tokio::test]
async fn api_keys_crud_lifecycle_and_inline_plaintext() {
    let (pool, _dir) = setup_db().await;
    let user = users::register_auto(&pool, "keyer", Some("keyer@x.com"), "hash")
        .await
        .unwrap();
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into());
    let jwt = state.platform.jwt.issue_access(&user.id, 0, 900).unwrap();

    // 创建:201,完整 sk- 仅此一次
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/keys",
        &jwt,
        Some(json!({"name": "cli"})),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    let body = unw(&body, "key");
    let sk = body["key"].as_str().unwrap().to_string();
    let id = body["id"].as_i64().unwrap();
    // PORTAL_V3 D10:前缀默认 sk(运行时设置),"sk-" + 43 字符 base64url
    assert!(sk.starts_with("sk-"), "sk 前缀: {sk}");
    assert_eq!(sk.len(), 3 + 43, "sk- + 43 字符 base64url");
    assert!(body["key_prefix"].as_str().unwrap().starts_with("sk-"));
    // V52 快照契约:创建响应 ⊇ 列表行形 ⇒ 掩码轨也必须在创建响应里
    assert_eq!(
        body["key_masked"].as_str(),
        Some(
            format!(
                "{}…{}",
                body["key_prefix"].as_str().unwrap(),
                body["key_suffix"].as_str().unwrap()
            )
            .as_str()
        ),
        "创建响应必须带列表同源掩码: {body}"
    );

    // 列表:只有掩码,**绝不含明文**(逐字段扫,不接受「少一个键名」级别的弱断言)
    let (status, list) = req(&state, "GET", "/api/v1/keys", &jwt, None).await;
    assert_eq!(status, 200);
    let keys = list["keys"].as_array().unwrap();
    assert_eq!(keys.len(), 1);
    assert_eq!(keys[0]["key_prefix"].as_str().unwrap().len(), 3 + 6);
    assert!(
        keys[0]["key"].is_null(),
        "V65:列表行不得再携带明文轨(RHODIUM D6 已改判): {}",
        keys[0]
    );
    let masked = keys[0]["key_masked"].as_str().unwrap();
    assert!(masked.contains('…'), "掩码必须含省略符: {masked}");
    assert!(
        !list.to_string().contains(&sk),
        "整份列表响应里不得出现明文: {sk}"
    );
    assert_eq!(
        masked,
        format!(
            "{}…{}",
            keys[0]["key_prefix"].as_str().unwrap(),
            keys[0]["key_suffix"].as_str().unwrap()
        )
    );

    // reveal:单实体按需取明文(这才是明文的唯一出口)
    let (status, revealed) = req(
        &state,
        "GET",
        &format!("/api/v1/keys/{id}/reveal"),
        &jwt,
        None,
    )
    .await;
    assert_eq!(status, 200, "{revealed}");
    assert_eq!(revealed["key"].as_str().unwrap(), sk.as_str());

    // V52 快照契约:创建响应 ⊇ 列表行形(前端 prepend 不洗列)
    assert_eq!(body["is_active"], json!(true));
    assert!(body["last_used_at"].is_null());
    assert!(keys[0]["last_used_at"].is_null());

    // 名称校验
    let (status, _) = req(
        &state,
        "POST",
        "/api/v1/keys",
        &jwt,
        Some(json!({"name": ""})),
    )
    .await;
    assert_eq!(status, 400);

    // 删除:200 {ok:true};重复删除/不存在/非本人 → 404
    let (status, del) = req(&state, "DELETE", &format!("/api/v1/keys/{id}"), &jwt, None).await;
    assert_eq!(status, 200, "{del}");
    assert_eq!(del["ok"], true);
    let (status, _) = req(&state, "DELETE", &format!("/api/v1/keys/{id}"), &jwt, None).await;
    assert_eq!(status, 404);
    let (status, list) = req(&state, "GET", "/api/v1/keys", &jwt, None).await;
    assert_eq!(status, 200);
    // RECTIFY_V1 D5:DELETE = 硬删,行消失
    assert_eq!(
        list["keys"].as_array().unwrap().len(),
        0,
        "硬删后行移除(RECTIFY_V1 D5)"
    );

    // 每用户上限默认 10(PORTAL_V1 D4:settings 播种;已删除的不计)
    for i in 0..10 {
        let (status, body) = req(
            &state,
            "POST",
            "/api/v1/keys",
            &jwt,
            Some(json!({"name": format!("k{i}")})),
        )
        .await;
        assert_eq!(status, 201, "{body}");
        assert_envelope(&body, "key");
    }
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/keys",
        &jwt,
        Some(json!({"name": "over"})),
    )
    .await;
    assert_eq!(status, 409, "{body}");
}

/// T5.4:sk- 密钥调用网关(限流/订阅校验路径一致),计费归属同一用户。
#[tokio::test]
async fn api_key_auth_calls_gateway_and_bills_user() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone());
    let (sk, _id) = create_key_for(&state, &seed.user_id).await;

    // /v1/chat/completions 以 sk- 调用
    let (status, body) = req(
        &state,
        "POST",
        "/v1/chat/completions",
        &sk,
        Some(json!({"model":"my-gpt","messages":[{"role":"user","content":"hi"}]})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["choices"][0]["message"]["content"], "hello");
    state.business.reporter.flush().await.unwrap();
    let (n, user_id, prompt): (i64, String, i64) = sqlx::query_as(
        "SELECT COUNT(*), user_id, MAX(prompt_tokens) FROM call_logs \
         WHERE status = 1 AND record_type = 'consumption'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(n, 1);
    assert_eq!(user_id, seed.user_id, "计费归属 sk- 密钥所属用户");
    assert_eq!(prompt, 10);

    // /v1/models 与 /v1/usage/logs 同样接受 sk-
    let (status, models) = req(&state, "GET", "/v1/models", &sk, None).await;
    assert_eq!(status, 200, "{models}");
    let (status, _) = req(&state, "GET", "/api/v1/usage/logs", &sk, None).await;
    assert_eq!(status, 200);
}

/// T5.4:删除即失效;sk- 不可访问 /v1/keys 管理与 /admin/*、/auth/me(D10)。
#[tokio::test]
async fn api_key_deleted_and_scope_guard() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone());
    let (jwt, sk, id) = {
        let (sk, id) = create_key_for(&state, &seed.user_id).await;
        (
            state
                .platform
                .jwt
                .issue_access(&seed.user_id, 0, 900)
                .unwrap(),
            sk,
            id,
        )
    };

    // 删除后网关调用 401 invalid_api_key
    let (status, _) = req(&state, "DELETE", &format!("/api/v1/keys/{id}"), &jwt, None).await;
    assert_eq!(status, 200);
    let (status, body) = req(
        &state,
        "POST",
        "/v1/chat/completions",
        &sk,
        Some(json!({"model":"my-gpt","messages":[{"role":"user","content":"hi"}]})),
    )
    .await;
    assert_eq!(status, 401, "{body}");
    assert_eq!(body["error"]["code"], "invalid_api_key");

    // 未删除的 sk- 同样被管理面与密钥管理拒绝(401;密钥不得自举)
    let (sk2, _id2) = create_key_for(&state, &seed.user_id).await;
    let (status, body) = req(&state, "GET", "/api/v1/keys", &sk2, None).await;
    assert_eq!(status, 401, "{body}");
    assert_eq!(body["error"]["code"], "invalid_api_key");
    let (status, _) = req(&state, "GET", "/api/v1/admin/channels", &sk2, None).await;
    assert_eq!(status, 401);
    let (status, _) = req(&state, "GET", "/api/v1/auth/me", &sk2, None).await;
    assert_eq!(status, 401);

    // JWT 路径不受影响
    let (status, _) = req(&state, "GET", "/v1/models", &jwt, None).await;
    assert_eq!(status, 200);
}

// ─── 缺口收口 G-1~G-5(FULL_V1 P6)────────────────────────────────────────────

/// G-1:GET /admin/users?q= 服务端模糊搜索(username/email)。
#[tokio::test]
async fn admin_users_search_q() {
    let (pool, _dir) = setup_db().await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into());
    // 首注册用户自动成为管理员(root 须最先注册)
    let admin = users::register_auto(&pool, "root", Some("root@x.com"), "hash")
        .await
        .unwrap();
    users::register_auto(&pool, "alice", Some("alice@example.com"), "hash")
        .await
        .unwrap();
    users::register_auto(&pool, "bob", Some("bob@corp.io"), "hash")
        .await
        .unwrap();
    let token = state.platform.jwt.issue_access(&admin.id, 0, 900).unwrap();

    // 按 username 片段
    let (status, body) = req(&state, "GET", "/api/v1/admin/users?q=ali", &token, None).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["total"], 1);
    assert_eq!(body["users"][0]["user"]["username"], "alice");
    // 按 email 片段(命中 corp.io)
    let (status, body) = req(&state, "GET", "/api/v1/admin/users?q=corp.io", &token, None).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["total"], 1);
    assert_eq!(body["users"][0]["user"]["username"], "bob");
    // LIKE 通配符被转义:`%` 不再是通配
    let (status, body) = req(&state, "GET", "/api/v1/admin/users?q=%", &token, None).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["total"], 0, "字面 % 无匹配(LIKE 转义生效)");
    // 无 q:全量
    let (status, body) = req(&state, "GET", "/api/v1/admin/users", &token, None).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["total"], 3);
}

/// G-2:GET /admin/virtual-models/{id} 单查,404 语义。
#[tokio::test]
async fn admin_virtual_model_get_single() {
    let (pool, _dir) = setup_db().await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into());
    let admin = users::register_auto(&pool, "root", Some("root@x.com"), "hash")
        .await
        .unwrap();
    let token = state.platform.jwt.issue_access(&admin.id, 0, 900).unwrap();
    let vm = virtual_models::create(&pool, "solo", "", 0, 0, 0, "normal", true)
        .await
        .unwrap();

    let (status, body) = req(
        &state,
        "GET",
        &format!("/api/v1/admin/virtual-models/{}", vm.id),
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["virtual_model"]["name"], "solo");
    assert_eq!(body["virtual_model"]["is_active"], true, "G-5:布尔序列化");

    let (status, body) = req(
        &state,
        "GET",
        "/api/v1/admin/virtual-models/999999",
        &token,
        None,
    )
    .await;
    assert_eq!(status, 404, "{body}");
}

/// G-3:GET /v1/usage/timeseries 与 /admin 版 —— 形状、日桶聚合、空日补零。
#[tokio::test]
async fn usage_timeseries_shape_and_zero_fill() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone());
    let token = access_token(&state, &seed.user_id);

    // 造一条计费日志
    let (status, _) = req(
        &state,
        "POST",
        "/v1/chat/completions",
        &token,
        Some(json!({"model":"my-gpt","messages":[{"role":"user","content":"hi"}]})),
    )
    .await;
    assert_eq!(status, 200);
    state.business.reporter.flush().await.unwrap();

    // 用户版(APOGEE D2.4:统一区间 + 粒度形态;days 兼容形态物理退役)
    // SELENIUM_V1 D6(V178):区间 = UTC epoch 整数秒,`to` 排他;近 7 天 = 今日零点(UTC)起 6 天
    let today_start = chrono::Utc::now()
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp();
    let from = today_start - 6 * 86_400;
    let to = today_start + 86_400;
    let (status, body) = req(
        &state,
        "GET",
        &format!("/api/v1/usage/timeseries?from={from}&to={to}&granularity=day"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["granularity"], "day");
    assert!(body.get("days").is_none(), "days 兼容键零残留");
    let points = body["points"].as_array().unwrap();
    assert_eq!(points.len(), 7, "空日必须补零");
    let total_calls: i64 = points.iter().map(|p| p["calls"].as_i64().unwrap()).sum();
    assert_eq!(total_calls, 1);
    let active = points
        .iter()
        .find(|p| p["calls"].as_i64().unwrap() > 0)
        .unwrap();
    assert_eq!(active["prompt_tokens"], 10);
    assert_eq!(active["total_tokens"], 18);
    assert!(active["cost"].as_f64().unwrap() > 0.0);
    // 日期连续性(首尾相差 6 天)
    let first = points.first().unwrap()["date"].as_str().unwrap();
    let last = points.last().unwrap()["date"].as_str().unwrap();
    let d1 = chrono::NaiveDate::parse_from_str(first, "%Y-%m-%d").unwrap();
    let d2 = chrono::NaiveDate::parse_from_str(last, "%Y-%m-%d").unwrap();
    assert_eq!((d2 - d1).num_days(), 6);

    // admin 版(带 user_id 过滤;seed 首注册用户 alice 即管理员)
    let admin_token = access_token(&state, &seed.user_id);
    let (status, body) = req(
        &state,
        "GET",
        &format!(
            "/api/v1/admin/usage/timeseries?from={from}&to={to}&granularity=day&user_id={}",
            seed.user_id
        ),
        &admin_token,
        None,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let total_calls: i64 = body["points"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["calls"].as_i64().unwrap())
        .sum();
    assert_eq!(total_calls, 1);
}

/// G-4:GET /admin/usage/logs 支持 from/to/virtual_model 筛选。
#[tokio::test]
async fn admin_usage_logs_filters() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone());
    // seed 首注册用户 alice 即管理员,兼作用户调用
    let token = access_token(&state, &seed.user_id);
    let user_token = token.clone();

    let (status, _) = req(
        &state,
        "POST",
        "/v1/chat/completions",
        &user_token,
        Some(json!({"model":"my-gpt","messages":[{"role":"user","content":"hi"}]})),
    )
    .await;
    assert_eq!(status, 200);
    state.business.reporter.flush().await.unwrap();

    // virtual_model 名称筛选命中
    let (status, body) = req(
        &state,
        "GET",
        "/api/v1/admin/usage/logs?virtual_model=my-gpt&direction=consumed",
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["total"], 1);
    // 未知模型名 → 404 model_not_found
    let (status, body) = req(
        &state,
        "GET",
        "/api/v1/admin/usage/logs?virtual_model=nope",
        &token,
        None,
    )
    .await;
    assert_eq!(status, 404, "{body}");
    assert_eq!(body["error"]["code"], "model_not_found");
    // 日期区间:未来区间无数据;宽区间命中
    let (status, body) = req(
        &state,
        "GET",
        "/api/v1/admin/usage/logs?from=4070908800&to=4102444800",
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["total"], 0);
    let (status, body) = req(
        &state,
        "GET",
        "/api/v1/admin/usage/logs?from=946684800&direction=consumed",
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["total"], 1);
}

// ─── ZENITH_V1:数值零 null · 筛选贯通 KPI · 密钥回看 · 验证码 settings ──────
// UNTRITRIUM 批4(业主令⑪):ZENITH D3「数值禁 null」**改判退役** —— 分母 0 =
// 无网关责任样本,返 0.0 是把「没量」伪装成「全失败」;出参改 null(趋势图断线)。

/// ZENITH_V1 D9/D3(UNTRITRIUM 批4 改判):同一筛选集下 summary KPI 与 logs 同界;
/// 有量 = 数值率;零命中/空桶 = null。
#[tokio::test]
async fn zenith_usage_filter_pervades_kpis_and_numeric() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone());
    let token = access_token(&state, &seed.user_id);
    let user_token = token.clone();

    let (status, _) = req(
        &state,
        "POST",
        "/v1/chat/completions",
        &user_token,
        Some(json!({"model":"my-gpt","messages":[{"role":"user","content":"hi"}]})),
    )
    .await;
    assert_eq!(status, 200);
    state.business.reporter.flush().await.unwrap();

    // 同一筛选集(virtual_model + status=success)下 KPI 与明细同界
    let (status, logs) = req(
        &state,
        "GET",
        "/api/v1/admin/usage/logs?virtual_model=my-gpt&status=success&direction=consumed",
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200, "{logs}");
    let (status, summary) = req(
        &state,
        "GET",
        "/api/v1/admin/usage/summary?virtual_model=my-gpt&status=success&direction=consumed",
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200, "{summary}");
    assert_eq!(
        summary["calls"], logs["total"],
        "筛选集即聚合界: summary.calls == logs.total"
    );
    assert!(
        summary["success_rate"].is_number(),
        "有量 = 数值率: {summary}"
    );

    // status=error:零命中,calls 0、success_rate null(UNTRITRIUM 批4 分母 0 ⇒ null)
    let (status, summary) = req(
        &state,
        "GET",
        "/api/v1/admin/usage/summary?status=error&direction=consumed",
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200, "{summary}");
    assert_eq!(summary["calls"], 0);
    assert!(summary["success_rate"].is_null(), "{summary}");

    // 非法 status → 400 invalid_usage_status
    let (status, body) = req(
        &state,
        "GET",
        "/api/v1/admin/usage/logs?status=bogus",
        &token,
        None,
    )
    .await;
    assert_eq!(status, 400, "{body}");
    assert_eq!(body["error"]["code"], "invalid_usage_status");

    // /v1 用户域:同样吃 virtual_model/status 且 KPI==明细
    let (status, v1s) = req(
        &state,
        "GET",
        "/api/v1/usage/summary?virtual_model=my-gpt&status=success&direction=consumed",
        &user_token,
        None,
    )
    .await;
    assert_eq!(status, 200, "{v1s}");
    assert_eq!(v1s["calls"], 1);
    let (status, v1l) = req(
        &state,
        "GET",
        "/api/v1/usage/logs?virtual_model=my-gpt&status=success",
        &user_token,
        None,
    )
    .await;
    assert_eq!(status, 200, "{v1l}");
    assert_eq!(v1s["calls"], v1l["total"]);

    // daily(APOGEE_V1 D2.3):points 族统一信封;空区间补点位 success_rate null
    // (UNTRITRIUM 批4:零请求 = 没量,null 非数值)
    let (status, daily) = req(
        &state,
        "GET",
        "/api/v1/usage/daily?from=4070908800&to=4070995200",
        &user_token,
        None,
    )
    .await;
    assert_eq!(status, 200, "{daily}");
    assert_eq!(daily["object"], "list");
    assert_eq!(daily["granularity"], "day");
    let pts = daily["points"].as_array().expect("points 数组");
    assert!(!pts.is_empty(), "空区间须补点位: {daily}");
    assert!(pts[0]["success_rate"].is_null(), "{daily}");
}

/// ZENITH_V1 D3(UNTRITRIUM 批4 改判):零请求出参 success_rate = null(分母 0)。
#[tokio::test]
async fn zenith_empty_summary_success_rate_is_zero() {
    let (state, pool, _dir, token) = admin_state().await;
    // WO-151(业主令②):缺省 = all 三向信封;空库单形锚显式 consumed。
    let (status, s) = req(
        &state,
        "GET",
        "/api/v1/admin/usage/summary?direction=consumed",
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200, "{s}");
    assert_eq!(s["calls"], 0);
    assert!(s["success_rate"].is_null(), "{s}");
    // timeseries 空序列(缺省 30 天窗):空桶 success_rate 恒 null
    let (status, ts) = req(&state, "GET", "/api/v1/usage/timeseries", &token, None).await;
    assert_eq!(status, 200, "{ts}");
    assert_eq!(ts["granularity"], "day");
    assert!(ts["points"]
        .as_array()
        .unwrap()
        .iter()
        .all(|p| p["success_rate"].is_null()));
}

/// ZENITH_V1 D6:发件池密码与 OAuth client_secret 明文回看(管理员 reveal;
/// 列表态仍零明文;未配置 404)。
#[tokio::test]
async fn zenith_secret_reveal_endpoints() {
    let (state, pool, _dir, token) = admin_state().await;
    // 发件池:创建(密码必填)→ reveal 明文一致
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/mail-senders",
        &token,
        Some(json!({"label":"r1","host":"smtp.x.com","username":"u","password":"p@ss","from_address":"u@x.com"})),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    let body = unw(&body, "sender");
    let id = body["id"].as_i64().unwrap();
    let (status, body) = req(
        &state,
        "GET",
        &format!("/api/v1/admin/mail-senders/{id}/reveal"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["password"], "p@ss");
    // 列表态零明文
    let (status, body) = req(&state, "GET", "/api/v1/admin/mail-senders", &token, None).await;
    assert_eq!(status, 200);
    assert!(body["senders"][0].get("password").is_none());

    // OAuth:PUT 写凭据 → reveal 明文一致;合成 is_enabled 立即生效(D16)
    let (status, body) = req(
        &state,
        "PATCH",
        "/api/v1/admin/oauth-providers/github",
        &token,
        Some(json!({"client_id":"cid-1","client_secret":"gh-secret"})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["provider"]["is_enabled"], true);
    let (status, body) = req(
        &state,
        "GET",
        "/api/v1/admin/oauth-providers/github/reveal",
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["client_secret"], "gh-secret");
    // 未声明提供方 reveal → 404
    let (status, body) = req(
        &state,
        "GET",
        "/api/v1/admin/oauth-providers/nope/reveal",
        &token,
        None,
    )
    .await;
    assert_eq!(status, 404, "{body}");

    // CHROMA_V1 D5(业主要求⑤「密钥要求支持查看」):**停用态也必须可 reveal**。
    // 旧形态先查注册表装载态,而 reload 对 is_enabled=0 直接 continue ⇒ 停用即 404;
    // 而「先启用再查」的出路又被启用前置校验 oauth_provider_incomplete 拦死
    // (停用常因凭据不全,补全前启不动)⇒ 两态互锁,密钥在停用态根本不可达。
    // 权限面未变(仍 AdminContext),故此处只放开可达性、不放开授权。
    let (status, body) = req(
        &state,
        "PATCH",
        "/api/v1/admin/oauth-providers/github",
        &token,
        Some(json!({"is_enabled": false})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        body["provider"]["is_enabled"], false,
        "合成位:停用必须真的停"
    );
    let (status, body) = req(
        &state,
        "GET",
        "/api/v1/admin/oauth-providers/github/reveal",
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200, "停用态 reveal 被拒(旧缺陷回潮): {body}");
    assert_eq!(body["client_secret"], "gh-secret");
}

/// ZENITH_V1 D5:验证码策略 settings 化(PUT 域校验 + public/config 下发)。
#[tokio::test]
async fn zenith_verification_policy_settings() {
    let (state, pool, _dir, token) = admin_state().await;
    // 合法修改 → 回读
    let (status, body) = req(
        &state,
        "PATCH",
        "/api/v1/admin/settings",
        &token,
        Some(json!({"verification_code_length": 8, "verification_code_ttl_secs": 300})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["settings"]["verification_code_length"], 8);
    assert_eq!(body["settings"]["verification_code_ttl_secs"], 300);
    // DB 落库
    let (len,): (String,) =
        sqlx::query_as("SELECT value FROM system_settings WHERE key = 'verification_code_length'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(len, "8");
    // 越界 → 400 invalid_verification_setting
    let (status, body) = req(
        &state,
        "PATCH",
        "/api/v1/admin/settings",
        &token,
        Some(json!({"verification_code_length": 3})),
    )
    .await;
    assert_eq!(status, 400, "{body}");
    assert_eq!(body["error"]["code"], "invalid_verification_setting");
    // public/config 匿名下发
    let (status, cfg) = req(&state, "GET", "/api/v1/public/config", &token, None).await;
    assert_eq!(status, 200, "{cfg}");
    assert_eq!(cfg["verification"]["code_length"], 8);
}

/// OPAL_V1 D7(AC-07 的 contract 键面腿):公网开放两总闸 settings 键面对等。
/// BERKELIUM_V1 D5(令④)改判:排行榜匿名 per-IP 节流**已退役** —— 本用例保留
/// 两总闸的回显/翻转链,并新增负控:节流键不得出现在 GET 回显与 bounds 快照里
/// (退役键零残留;行为侧 anonymous 200 由 `zirconium_analytics.rs` 覆盖)。
#[tokio::test]
async fn opal_d7_public_gates_settings_key_plane() {
    let (state, pool, _dir, token) = admin_state().await;

    // ① 出厂回显:两总闸 **true**(EINSTEINIUM_V1 D4 令④回正);
    //    匿名节流键已退役(回显/边界双缺席)。
    let (status, body) = req(&state, "GET", "/api/v1/admin/settings", &token, None).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["settings"]["rankings_public"], true);
    assert_eq!(body["settings"]["ecosystem_public"], true);
    assert!(
        body["settings"]
            .get("rankings_anon_rate_limit_rpm")
            .is_none(),
        "限流键已退役,回显不得残留: {body}"
    );
    assert!(
        body["settings"]["bounds"]
            .get("rankings_anon_rate_limit_rpm")
            .is_none(),
        "限流键已退役,bounds 不得残留: {body}"
    );

    // ② /public/config 匿名面同步两总闸(守卫四端一致的唯一前端入口)。
    let (status, cfg) = req(&state, "GET", "/api/v1/public/config", &token, None).await;
    assert_eq!(status, 200, "{cfg}");
    assert_eq!(cfg["rankings_public"], true);
    assert_eq!(cfg["ecosystem_public"], true);

    // ③ PUT 关闸即时生效 + 回读(运营急停语义;四端配平威胁 =
    //    「存了但回读不认」);退役节流键即使随载荷发送也被忽略。
    let (status, body) = req(
        &state,
        "PATCH",
        "/api/v1/admin/settings",
        &token,
        Some(json!({
            "rankings_public": false,
            "ecosystem_public": false,
            "rankings_anon_rate_limit_rpm": 5,
        })),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["settings"]["rankings_public"], false);
    assert_eq!(body["settings"]["ecosystem_public"], false);
    assert!(
        body["settings"]
            .get("rankings_anon_rate_limit_rpm")
            .is_none(),
        "退役键不得因 PUT 载荷复活: {body}"
    );

    // ④ 再开回 true(恢复出厂/迁移态;负数控制已完成)。
    let (status, body) = req(
        &state,
        "PATCH",
        "/api/v1/admin/settings",
        &token,
        Some(json!({ "rankings_public": true, "ecosystem_public": true })),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["settings"]["rankings_public"], true);
    assert_eq!(body["settings"]["ecosystem_public"], true);
}

/// LUMEN_V1 D4(业主要求③「补全所有已支持的协议」):推理入口面自证。
///
/// `GET /public/config` 的 `ingress[]` 与网关**实际可路由**的腿必须一一对应 ——
/// 两者同吃 `INGRESS_LEGS`(装配期循环),故本用例断言的是端到端事实:
/// ①清单非空且协议腿恰四(= `Protocol` 枚举全部位,SELENIUM_V1 D8 补 Gemini);
/// ②每条腿自带请求体样例;③每条腿未带凭证时 401(= 路由真的挂在鉴权闸内,不是清单装饰)。
///
/// SELENIUM_V1 D8 修的是本用例的**三条假设**(判据要保护的事实不变):
/// 腿前缀 = 各方言官方挂载位(`/v1/` ∪ `/v1beta/`,而非只有前者);
/// 方言腿数 = 枚举位数(4);样例「自带模型标识」= body 里的 `model` **或**
/// 路径里的 `{model}` 槽位(Gemini 把模型名放在 URL,官方契约如此)。
#[tokio::test]
async fn lumen_ingress_self_documented_surface() {
    let (state, pool, _dir, token) = admin_state().await;
    let (status, cfg) = req(&state, "GET", "/api/v1/public/config", &token, None).await;
    assert_eq!(status, 200, "{cfg}");
    let legs = cfg["ingress"].as_array().expect("`ingress` 数组必须在册");
    assert!(legs.len() >= 4, "腿数不得少于协议数: {cfg}");
    for leg in legs {
        let path = leg["path"].as_str().expect("每条腿必须有 path");
        assert!(
            path.starts_with("/v1/") || path.starts_with("/v1beta/"),
            "腿路径须在网关推理命名空间(各方言官方挂载位): {path}"
        );
        if leg["protocol"].is_null() {
            assert_eq!(path, "/v1/images/generations", "非方言腿仅图片: {cfg}");
        } else {
            let sample = leg["sample"].as_str().expect("每条腿必须自带请求体样例");
            assert!(
                sample.contains("\"model\"") || path.contains("{model}"),
                "样例必须自带模型标识(body 的 model 或路径的 {{model}} 槽): {sample}"
            );
            assert!(
                !sample.contains('\''),
                "样例禁含单引号(前端按 shell 单引号体嵌入): {sample}"
            );
        }
        let (s, body) = req(&state, "POST", path, "", None).await;
        assert_eq!(
            s, 401,
            "{path} 应可达且受鉴权闸保护(404 = 表里有路由里没有): {body}"
        );
    }
    // 一协议可有多形态(Gemini 的 generate / streamGenerate 两条),故判据取
    // **协议集合相等**而非行数相等:既挡「少一条方言腿」也挡「表里多一枚幽灵协议」。
    let mut dialects: Vec<&str> = legs
        .iter()
        .filter(|l| !l["protocol"].is_null())
        .map(|l| l["protocol"].as_str().expect("方言腿必带 protocol 标识"))
        .collect();
    dialects.sort_unstable();
    dialects.dedup();
    assert_eq!(
        dialects,
        vec![
            "anthropic-messages",
            "gemini",
            "openai-completions",
            "openai-responses",
        ],
        "方言腿集合必须恰等于 Protocol 枚举全部位(含 Gemini): {cfg}"
    );
}

/// STRATUM_V1 D8(业主要求⑦「接入方式支持管理员添加线路」):线路登记四端对等
/// (V8/AP12)。落点 = `system_settings.ingress_lines` 多值键(零新表零新路由),
/// 腿面(`ingress[]`)语义不受影响 ⇒ 两键同吃 `/public/config` 但各表其物。
/// CHROMA_V1 D4(业主要求④)· 线路实体化的**边界**判据(CRUD 主面在 portal_v3):
/// ① 服务端恒不下发自己的 origin(反代下猜必错)——匿名面只含登记值,零 base_url 键;
/// ② 上限先查后插:超限 400 且**零残留**(不落半条);
/// ③ PATCH 缺省 = 保留(改备注不得把启用位改没);
/// ④ 旧 PUT /admin/settings 的 ingress_lines 臂已物理退役(零双源)。
#[tokio::test]
async fn chroma_ingress_lines_bounds_and_legacy_settings_arm_retired() {
    let (state, pool, _dir, token) = admin_state().await;

    // ① 匿名面:登记值 + 零 base_url(origin 属客户端知识)
    let (status, a1) = req(
        &state,
        "POST",
        "/api/v1/admin/ingress-lines",
        &token,
        Some(json!({"origin": "https://one.example"})),
    )
    .await;
    assert_eq!(status, 201, "{a1}");
    let (status, cfg) = req(&state, "GET", "/api/v1/public/config", &token, None).await;
    assert_eq!(status, 200, "{cfg}");
    // ZIRCONIUM_V1 D9:行对象化(origin + 展示名;未起名 = null)
    assert_eq!(
        cfg["ingress_lines"],
        json!([{ "origin": "https://one.example", "name": null }])
    );
    assert!(
        cfg.get("base_url").is_none() && cfg.get("base_uri").is_none(),
        "服务端不得下发 origin: {cfg}"
    );

    // ② 补到上限后再多一条 = 400,且清单长度不变(无半条残留)
    for i in 1..10 {
        let (s, b) = req(
            &state,
            "POST",
            "/api/v1/admin/ingress-lines",
            &token,
            Some(json!({"origin": format!("https://h{i}.example")})),
        )
        .await;
        assert_eq!(s, 201, "{b}");
    }
    let (_, listed) = req(&state, "GET", "/api/v1/admin/ingress-lines", &token, None).await;
    assert_eq!(listed["total"], json!(10), "上限应恰好用满");
    let (status, over) = req(
        &state,
        "POST",
        "/api/v1/admin/ingress-lines",
        &token,
        Some(json!({"origin": "https://over.example"})),
    )
    .await;
    assert_eq!(status, 400, "{over}");
    assert_eq!(over["error"]["code"], "too_many_ingress_lines");
    let (_, listed) = req(&state, "GET", "/api/v1/admin/ingress-lines", &token, None).await;
    assert_eq!(listed["total"], json!(10), "被拒的 POST 必须零残留");
    let (_, cfg) = req(&state, "GET", "/api/v1/public/config", &token, None).await;
    assert_eq!(
        cfg["ingress_lines"].as_array().map(Vec::len),
        Some(10),
        "匿名面同步"
    );

    // ③ PATCH 三态:只改备注 → 启用位与 origin 均保留
    let id = listed["lines"][0]["id"].as_i64().expect("行 id");
    let (status, patched) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/ingress-lines/{id}"),
        &token,
        Some(json!({"note": "改了备注"})),
    )
    .await;
    assert_eq!(status, 200, "{patched}");
    assert_eq!(patched["line"]["note"], json!("改了备注"));
    assert_eq!(
        patched["line"]["is_enabled"],
        json!(true),
        "缺省字段必须保留原值"
    );
    assert_eq!(
        patched["line"]["origin"], listed["lines"][0]["origin"],
        "缺省字段必须保留原值"
    );

    // ④ 旧 settings 臂退役:GET /admin/settings 不再回显该键(线路只有一个事实源 = 表)
    let (status, body) = req(&state, "GET", "/api/v1/admin/settings", &token, None).await;
    assert_eq!(status, 200, "{body}");
    assert!(
        body["settings"].get("ingress_lines").is_none(),
        "旧键回显禁回潮(零双源面)"
    );
}

/// HORIZON_V1 D5(REQ-03/NM-35/36):身份策略边界与数值域单源。
///
/// 断言三件事:① `GET /public/config` 的 `validation` 组随 settings 实时变化
/// (前端 zod 边界的唯一来源);② `GET /admin/settings` 的 `bounds` 快照与
/// Rust 登记表同值(管理台文案不再复述数字);③ PUT 域校验改走登记表 ⇒
/// 「前端收下、读取时静默钳制」的旧分叉改判为 400。
#[tokio::test]
async fn horizon_validation_bounds_single_source() {
    let (state, pool, _dir, token) = admin_state().await;
    // ① 缺省下发(与 Rust `*_POLICY_DEFAULT` 同值)
    let (status, cfg) = req(&state, "GET", "/api/v1/public/config", &token, None).await;
    assert_eq!(status, 200, "{cfg}");
    assert_eq!(cfg["validation"]["username_min"], 4);
    assert_eq!(cfg["validation"]["username_max"], 7);
    assert_eq!(cfg["validation"]["username_charset"], "alnum");
    assert_eq!(cfg["validation"]["password_min"], 8);
    assert_eq!(cfg["validation"]["password_require_symbol"], false);
    // 改策略 → 匿名面即时跟随(零重启、零缓存)
    let (status, body) = req(
        &state,
        "PATCH",
        "/api/v1/admin/settings",
        &token,
        Some(json!({
            "username_min_length": 5,
            "username_max_length": 9,
            "username_charset": "alnum_underscore",
            "password_require_symbol": true,
        })),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let (_, cfg) = req(&state, "GET", "/api/v1/public/config", &token, None).await;
    assert_eq!(cfg["validation"]["username_min"], 5);
    assert_eq!(cfg["validation"]["username_max"], 9);
    assert_eq!(cfg["validation"]["username_charset"], "alnum_underscore");
    assert_eq!(cfg["validation"]["password_require_symbol"], true);
    // 越界 → 400(策略成对判据 = validation::check_bounds,其域取自登记表)
    let (status, body) = req(
        &state,
        "PATCH",
        "/api/v1/admin/settings",
        &token,
        Some(json!({"username_min_length": 99})),
    )
    .await;
    assert_eq!(status, 400, "{body}");
    assert_eq!(body["error"]["code"], "invalid_username_policy");
    // ② bounds 快照(键 → 登记域;值 = Rust 常量,前端仅插值不复述)
    let (status, body) = req(&state, "GET", "/api/v1/admin/settings", &token, None).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        body["settings"]["bounds"]["batch_limit"],
        json!({"min": 10, "max": 2000, "default": 500})
    );
    assert_eq!(
        body["settings"]["bounds"]["jwt_access_ttl_secs"],
        json!({"min": 60, "max": 86400, "default": 900})
    );
    assert_eq!(
        body["settings"]["bounds"]["verification_code_length"],
        json!({"min": 4, "max": 10, "default": 6})
    );
    // ③ 登记表 = PUT 合法域(旧保险丝允许越界落库、读取又静默钳制的分叉,现直接 400);
    //    BERKELIUM D5(令④):原例键 `redeem_rate_limit_per_min` 已退役 ⇒ 换在役
    //    容量键 `page_size_max` 证明同一判据,并加「退役键发送被忽略」负控。
    let (status, body) = req(
        &state,
        "PATCH",
        "/api/v1/admin/settings",
        &token,
        Some(json!({"page_size_max": 99999})),
    )
    .await;
    assert_eq!(status, 400, "{body}");
    assert_eq!(body["error"]["code"], "invalid_setting_range");
    let (_, body) = req(&state, "GET", "/api/v1/admin/settings", &token, None).await;
    assert_eq!(
        body["settings"]["page_size_max"], 100,
        "越界请求必须整请求零副作用(不得部分落库)"
    );
    // 退役键:携带发送 = 忽略(200 且回显无键)。
    let (status, body) = req(
        &state,
        "PATCH",
        "/api/v1/admin/settings",
        &token,
        Some(json!({"redeem_rate_limit_per_min": 5000})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert!(
        body["settings"].get("redeem_rate_limit_per_min").is_none(),
        "{body}"
    );
}

/// STACK_V1 TY-04：`/admin/settings` 的布尔键**在线上就是 JSON 布尔**。
///
/// 旧形态前端自持一枚 12 键清单，在响应出口逐键 `toBool` 清洗 —— 那是
/// 「后端键登记表」的第二份副本（撞 V8 无孤儿变量纪律），且防的是一个结构上
/// 不可能出现的形状：每个布尔键都经 `account::settings::bool_setting` 读，
/// 该 reader 只接受 `"true"/"false"` 字面量（缺行/非法值 = `Err` → 500），
/// 出参类型是 Rust `bool` ⇒ serde 只会写 `true/false`，永不会是 `0/1`。
///
/// 故本用例把「布尔面必为布尔」升为**可执行契约**（前端清洗臂随之物理删除），
/// 而不是照台账处方再发一份 `bool_keys` 让客户端继续洗。
#[tokio::test]
async fn ty04_settings_bool_keys_are_wire_booleans() {
    let (state, pool, _dir, token) = admin_state().await;
    let (status, body) = req(&state, "GET", "/api/v1/admin/settings", &token, None).await;
    assert_eq!(status, 200, "{body}");
    let settings = &body["settings"];
    // 全集 = 身份域登记的布尔键组 ∪ 网关侧唯一布尔键(协议转换总闸)
    let keys = hermes_router_account::settings::IDENTITY_BOOL_KEYS
        .into_iter()
        .chain(std::iter::once(
            hermes_router_gateway::db::settings::KEY_PROTOCOL_CONVERSION_ENABLED,
        ));
    let mut checked = 0_usize;
    for key in keys {
        assert!(
            settings[key].is_boolean(),
            "settings[{key}] 非 JSON 布尔:{}",
            settings[key]
        );
        checked += 1;
    }
    // 下限自证:登记表缩到 12 以下(或本用例采空)即红,禁「零命中判绿」
    assert!(checked >= 13, "布尔键覆盖面异常(实测 {checked})");

    // 写路径同源:PUT 回显亦须布尔(前端受控 Switch 走 reka 严格全等,0/1 静默渲染停用)
    let (status, body) = req(
        &state,
        "PATCH",
        "/api/v1/admin/settings",
        &token,
        Some(json!({ "email_reject_aliases": true })),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["settings"]["email_reject_aliases"], json!(true));
}

/// G-5:plan/route 行 is_active 序列化为布尔。
#[tokio::test]
async fn is_active_serialized_as_bool() {
    let (pool, _dir) = setup_db().await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into());
    let admin = users::register_auto(&pool, "root4", Some("root4@x.com"), "hash")
        .await
        .unwrap();
    let token = state.platform.jwt.issue_access(&admin.id, 0, 900).unwrap();
    // FERRUM_V1 D3(ADR-FR-03):vendor 名表退役 —— 夹具不再需要驱动目录同步。

    // IRIDIUM_V1 令⑬：计划端点已删除；本用例只验证平台模型的 is_active 契约。
    let pm = new_physical(&pool, "gpt-x", "http://127.0.0.1:1").await;
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/virtual-models",
        &token,
        Some(json!({"name": "v1", "input_price": 1.0})),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    let body = unw(&body, "virtual_model");
    let vm_id = body["id"].as_i64().unwrap();
    let (status, body) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/virtual-models/{vm_id}/routes"),
        &token,
        Some(json!({"physical_model_uid": pm_uid(&pool, pm).await, "weight": 100})),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    let body = unw(&body, "route");
    assert_eq!(body["is_active"], true, "route is_active 必须为布尔");

    let (status, body) = req(
        &state,
        "GET",
        &format!("/api/v1/admin/virtual-models/{vm_id}/routes"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["routes"][0]["is_active"], true);
}

// ─── CHANNEL_V1 T4.1:虚拟渠道(套餐)/虚拟模型 回归锁定 ──────────────────────

/// FERRUM_V1 D3(ADR-FR-03/11;AC-10):管理端「平台创商」写面物理退役。
/// 供给语义(建渠道 / 改 slug / 换厂商 / 转 owner)零路由载体;单条写面只留
/// 审裁(`is_active` + `force`,行为覆盖在 `ferrum_channel_moderation.rs`)。
/// RADON_V1 D3:slug 派生/唯一性由平台实例面 `/admin/provider-instances` 承担。
#[tokio::test]
async fn channel_supply_surface_retired_negative_control() {
    let (state, pool, _dir, token) = admin_state().await;

    // 创建 = 405(路径仅 GET list;供给写面物理拆除,不是 403 关闸)
    let (status, _) = req(
        &state,
        "POST",
        "/api/v1/admin/channels",
        &token,
        Some(json!({"slug":"retired"})),
    )
    .await;
    assert_eq!(status, 405, "创建路由必须物理退役");

    // 单条 PUT 只认审裁载荷:供给字段(此处 slug)无载荷位 ⇒ 422
    let (status, ch) = retired_channel_create(&pool, json!({"slug":"mod-ch"})).await;
    assert_eq!(status, 201, "{ch}");
    let ch_id = unw(&ch, "channel")["id"].as_i64().unwrap();
    let (status, body) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/channels/{ch_id}"),
        &token,
        Some(json!({"slug":"renamed"})),
    )
    .await;
    assert_eq!(status, 422, "供给字段无载荷位: {body}");
    let still = sqlx::query_scalar::<_, String>("SELECT slug FROM channels WHERE id = ?")
        .bind(ch_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(still, "mod-ch", "slug 不得被改");
}

/// PORTAL_V2 T3.2:路由编辑(改权重/启停/越权 404)。
#[tokio::test]
async fn route_put_updates_weight_priority_active() {
    let upstream = spawn_mock_upstream(MockMode::Ok).await;
    let (state, pool, _dir, token) = admin_state().await;
    let (status, ch) =retired_channel_create(&pool, json!({"name":"rt-ch","vendor":"custom","user_agent":"test-runner/1.0","vendor_config":{"protocols":["openai-completions"]},"vendor_config":{"protocols":["openai-completions"]},"base_url":upstream.base_url})).await;
    assert_eq!(status, 201, "{ch}");
    let ch = unw(&ch, "channel");
    let ch_id = ch["id"].as_i64().unwrap();
    let (status, pm) = req(
        &state,
        "POST",
        "/api/v1/admin/physical-models",
        &token,
        Some(json!({"channel_id":ch_id,"vendor_model_id":"mock-a"})),
    )
    .await;
    assert_eq!(status, 201, "{pm}");
    let pm = unw(&pm, "physical_model");
    let pm_uid_str = pm["id"].as_str().unwrap().to_string(); // DUBNIUM D4:id = 专业 ID
    let (status, vm) = req(
        &state,
        "POST",
        "/api/v1/admin/virtual-models",
        &token,
        Some(json!({"name":"rt-vm","input_price":1.0})),
    )
    .await;
    assert_eq!(status, 201, "{vm}");
    let vm = unw(&vm, "virtual_model");
    let vm_id = vm["id"].as_i64().unwrap();
    let (status, r) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/virtual-models/{vm_id}/routes"),
        &token,
        Some(json!({"physical_model_uid":pm_uid_str.clone(),"weight":100})),
    )
    .await;
    assert_eq!(status, 201, "{r}");
    let r = unw(&r, "route");
    let route_id = r["id"].as_i64().unwrap();

    // 编辑权重 + 停用
    let (status, body) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/virtual-models/{vm_id}/routes/{route_id}"),
        &token,
        Some(json!({"weight": 500, "is_active": false, "force": true})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["route"]["weight"], 500);
    assert_eq!(body["route"]["is_active"], false);
    assert_eq!(body["route"]["physical_model_id"], pm_uid_str);

    // 非法权重 400
    let (status, _) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/virtual-models/{vm_id}/routes/{route_id}"),
        &token,
        Some(json!({"weight":10001})),
    )
    .await;
    assert_eq!(status, 400);

    // 越权:route 不属于该 vm → 404
    let (status, _) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/virtual-models/{vm_id}/routes/999"),
        &token,
        Some(json!({"weight":1})),
    )
    .await;
    assert_eq!(status, 404);
}

/// PORTAL_V2 T4.1:批量端点部分成功语义 + 引用保护 + 上限 400。
#[tokio::test]
async fn batch_endpoints_partial_success_and_reference_guards() {
    let upstream = spawn_mock_upstream(MockMode::Ok).await;
    let (state, pool, _dir, token) = admin_state().await;
    // 种子:2 渠道,渠道 A 挂 1 个上游模型(删除受保护),渠道 B 干净
    let (status, ch_a) =retired_channel_create(&pool, json!({"name":"batch-a","vendor":"custom","user_agent":"test-runner/1.0","vendor_config":{"protocols":["openai-completions"]},"vendor_config":{"protocols":["openai-completions"]},"base_url":upstream.base_url})).await;
    assert_eq!(status, 201, "{ch_a}");
    let (status, ch_b) =retired_channel_create(&pool, json!({"name":"batch-b","vendor":"custom","user_agent":"test-runner/1.0","vendor_config":{"protocols":["openai-completions"]},"vendor_config":{"protocols":["openai-completions"]},"base_url":upstream.base_url})).await;
    assert_eq!(status, 201, "{ch_b}");
    let a_id = unw(&ch_a, "channel")["id"].as_i64().unwrap();
    let b_id = unw(&ch_b, "channel")["id"].as_i64().unwrap();
    let (status, pm) = req(
        &state,
        "POST",
        "/api/v1/admin/physical-models",
        &token,
        Some(json!({"channel_id":a_id,"vendor_model_id":"mock-a"})),
    )
    .await;
    assert_eq!(status, 201, "{pm}");
    let pm = unw(&pm, "physical_model");
    let pm_id = pm["id"].as_str().unwrap().to_string(); // DUBNIUM D4:id = 专业 ID

    // 渠道批量停用:含不存在 id → 部分成功
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/channels/batch",
        &token,
        Some(json!({"ids":[a_id, b_id, 9999],"op":"disable"})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["succeeded"], 2);
    assert_eq!(body["failed"], 1);

    // 上游模型批量启停(置于渠道批删前:PM 属渠道 A,批删已改级联随删)
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/physical-models/batch",
        &token,
        Some(json!({"ids":[pm_id],"op":"disable"})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["succeeded"], 1);

    // 渠道批量删除(CREST_V1 D2):挂靠模型的 A 亦成功 —— 引用保护退役,级联删除
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/channels/batch",
        &token,
        Some(json!({"ids":[a_id, b_id],"op":"delete"})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["succeeded"], 2);
    assert_eq!(body["failed"], 0);
    // 级联核实:渠道 A 的上游模型已随删(再启停 = 逐项「不存在」失败)
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/physical-models/batch",
        &token,
        Some(json!({"ids":[pm_id],"op":"disable"})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["failed"], 1);

    // 非法 op 400;空 ids 400;超限 400 batch_limit_exceeded
    let (status, _) = req(
        &state,
        "POST",
        "/api/v1/admin/channels/batch",
        &token,
        Some(json!({"ids":[1],"op":"explode"})),
    )
    .await;
    assert_eq!(status, 400);
    let (status, _) = req(
        &state,
        "POST",
        "/api/v1/admin/channels/batch",
        &token,
        Some(json!({"ids":[],"op":"enable"})),
    )
    .await;
    assert_eq!(status, 400);
    let big: Vec<i64> = (1..=501).collect();
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/channels/batch",
        &token,
        Some(json!({"ids":big,"op":"enable"})),
    )
    .await;
    assert_eq!(status, 400, "{body}");
    assert_eq!(body["error"]["code"], "batch_limit_exceeded");

    // 平台模型批量(创建 + 停用 + 删除受套餐保护省略:同构逻辑已有单元保障)
    let (status, vm) = req(
        &state,
        "POST",
        "/api/v1/admin/virtual-models",
        &token,
        Some(json!({"name":"batch-vm","input_price":1.0})),
    )
    .await;
    assert_eq!(status, 201, "{vm}");
    let vm_id = unw(&vm, "virtual_model")["id"].as_i64().unwrap();
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/virtual-models/batch",
        &token,
        Some(json!({"ids":[vm_id],"op":"disable"})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["succeeded"], 1);
}

/// PORTAL_V2 T4.2/T4.3:用户启停(单端点 + 批量)与强制登出。
#[tokio::test]
async fn user_status_endpoint_disables_and_forces_logout() {
    let (state, pool, _dir, admin_jwt) = admin_state().await;
    // 普通用户(非首注册,非管理员)
    let (status, reg) = raw_req(
        &state,
        "POST",
        "/api/v1/auth/register",
        None,
        Some("application/json"),
        &json!({"username":"victim","email":"v@x.com","password":"Passw0rd1"}).to_string(),
    )
    .await;
    assert_eq!(status, 201, "{reg}");
    let uid = reg["user"]["id"].as_str().unwrap().to_string();

    // 登录拿 token 对
    let (status, login) = raw_req(
        &state,
        "POST",
        "/api/v1/auth/login",
        None,
        Some("application/json"),
        &json!({"username":"victim","password":"Passw0rd1"}).to_string(),
    )
    .await;
    assert_eq!(status, 200, "{login}");
    let refresh_token = login["refresh_token"].as_str().unwrap().to_string();

    // 管理员停用该用户
    let (status, body) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/users/{uid}/status"),
        &admin_jwt,
        Some(json!({"is_active": false, "force": true})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["user"]["is_active"], false);

    // 停用后:login 403 account_disabled / refresh 401 / 旧 JWT 全 API 401
    let (status, body) = raw_req(
        &state,
        "POST",
        "/api/v1/auth/login",
        None,
        Some("application/json"),
        &json!({"username":"victim","password":"Passw0rd1"}).to_string(),
    )
    .await;
    assert_eq!(status, 403, "{body}");
    assert_eq!(body["error"]["code"], "account_disabled");
    let (status, body) = raw_req(
        &state,
        "POST",
        "/api/v1/auth/refresh",
        None,
        Some("application/json"),
        &json!({"refresh_token":refresh_token}).to_string(),
    )
    .await;
    assert_eq!(status, 401, "{body}");
    let old_access = login["access_token"].as_str().unwrap().to_string();
    let (status, _) = req(&state, "GET", "/api/v1/auth/me", &old_access, None).await;
    assert_eq!(status, 401, "停用后旧 access token 必须全局拒绝");

    // 重新启用 → 登录恢复
    let (status, _) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/users/{uid}/status"),
        &admin_jwt,
        Some(json!({"is_active":true})),
    )
    .await;
    assert_eq!(status, 200);
    let (status, _) = raw_req(
        &state,
        "POST",
        "/api/v1/auth/login",
        None,
        Some("application/json"),
        &json!({"username":"victim","password":"Passw0rd1"}).to_string(),
    )
    .await;
    assert_eq!(status, 200);

    // 自我保护 + ORBIT_V1 D6:root = 初始管理员,初始管理员守卫优先于自我守卫
    // (对任何操作者含其自身免疫,400 cannot_modify_initial_admin)
    let me: String = sqlx::query_scalar("SELECT id FROM users WHERE username = 'root'")
        .fetch_one(&pool)
        .await
        .unwrap();
    let (status, body) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/users/{me}/status"),
        &admin_jwt,
        Some(json!({"is_active": false, "force": true})),
    )
    .await;
    assert_eq!(status, 400, "{body}");
    assert_eq!(body["error"]["code"], "cannot_modify_initial_admin");

    // 批量停用:含初始管理员项失败(逐项错误,部分成功契约)
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/users/batch",
        &admin_jwt,
        Some(json!({"ids":[uid, me],"op":"disable"})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["succeeded"], 1);
    assert_eq!(body["failed"], 1);
}

/// PORTAL_V2 T3.4:sk- 调用归因密钥 + cached_tokens 口径(mock 注入 6)。
#[tokio::test]
async fn usage_logs_attributed_to_api_key() {
    let upstream = spawn_mock_upstream(MockMode::Ok).await;
    let (state, pool, _dir, token) = admin_state().await;
    let seed = seed_full(&pool, &upstream.base_url, "priority_weight", 1).await;

    // root 创建密钥(sk-)
    let (status, created) = req(
        &state,
        "POST",
        "/api/v1/keys",
        &token,
        Some(json!({"name":"attr"})),
    )
    .await;
    assert_eq!(status, 201, "{created}");
    let created = unw(&created, "key");
    let sk = created["key"].as_str().unwrap().to_string();

    // LUTETIUM_V2 D3(令①⑨):推理前有预授权冻结 ⇒ sk- 属主(root)须有余额。
    // 管理员指派订阅 charged = 0,故余额不会因订阅产生 —— 显式注资。
    let root_id = state_jwt_user(&state, &token).await;
    fund_wallet(&pool, &root_id, FIXTURE_FUNDING_MICROS).await;

    // IRIDIUM_V1 令⑬：订阅已删除 —— 调用无需挂计划（目录开放）。
    // sk- 调用 my-gpt(种子虚拟模型)
    let (status, body) = raw_req(
        &state,
        "POST",
        "/v1/chat/completions",
        Some(&sk),
        Some("application/json"),
        &json!({"model":"my-gpt","messages":[{"role":"user","content":"hi"}]}).to_string(),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    state.business.reporter.flush().await.unwrap();

    // 账单行:api_key_name 归因 + cached_tokens
    let (status, logs) = req(
        &state,
        "GET",
        "/api/v1/usage/logs?page_size=10",
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200, "{logs}");
    let row = &logs["data"][0];
    assert!(row["api_key_id"].is_number(), "sk- 行必须归因密钥: {row}");
    assert_eq!(row["api_key_name"], "attr");
    assert_eq!(row["cached_tokens"], 6, "mock 注入的缓存命中必须透传");
    let _ = pool;
}

/// 解析 JWT 的 user_id(测试辅助;root 总是首注册管理员)。
async fn state_jwt_user(_state: &AppState, _token: &str) -> String {
    // root 用户 id = users 表首行(admin_state 首注册)
    sqlx::query_scalar("SELECT id FROM users WHERE username = 'root'")
        .fetch_one(&_state.platform.pool)
        .await
        .unwrap()
}

/// STRATUM_V1 D3(业主要求③的边界):用户轨用量行 = 白名单投影 —— 上游归因与
/// 内部编号(channel/credential/平台与上游模型 FK/user_id/username)零外泄;
/// 管理端轨保留全列(含新 `physical_model_name` join)。
#[tokio::test]
async fn stratum_user_usage_rows_are_whitelisted_and_admin_keeps_upstream() {
    let (state, pool, _dir, token) = admin_state().await;
    let user_id: String = sqlx::query_scalar("SELECT id FROM users WHERE username = 'root'")
        .fetch_one(&pool)
        .await
        .unwrap();
    sqlx::query(
        "WITH wo121_fixture(f0,f1,f2,f3,f4,f5,f6) AS (VALUES ('wl-1', ?, 1, 4200, 910, '203.0.113.7', CAST(strftime('%s','now') AS INTEGER))) INSERT INTO call_logs (request_id,user_id,status,quote_micros,latency_ms,client_ip,created_at,record_type,attempt_no,started_at,started_at_source,finished_at,settlement_ref) SELECT f0,f1,f2,f3,f4,f5,f6,'consumption',0,f6,'unknown',f6,NULL FROM wo121_fixture",
    )
    .bind(&user_id)
    .execute(&pool)
    .await
    .unwrap();

    let (status, logs) = req(
        &state,
        "GET",
        "/api/v1/usage/logs?page_size=10",
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200, "{logs}");
    let row = &logs["data"][0];
    // 保留:用户有意义的全集(本人密钥行号属 /v1/keys 既有面)
    for keep in [
        "id",
        "request_id",
        "api_key_id",
        "api_key_name",
        "prompt_tokens",
        "completion_tokens",
        "total_tokens",
        "cached_tokens",
        "client_ip",
        "record_type",
        "list",
        "quote",
        "paid",
        "unbilled",
        "counterparty",
        "latency_ms",
        "ttft_ms",
        "duration_ms",
        "status",
        "error_message",
        // 令③⑧:调用方身份(本人)与统一时间轴
        "username",
        "started_at",
        "created_at",
    ] {
        assert!(row.get(keep).is_some(), "用户轨缺列 {keep}: {row}");
    }
    // 禁:上游路由与内部标识(R15 口径;弹窗也不呈现这些)。
    // 令③⑧(WO-119)改判:`username` = **调用方本人**的用户名(非上游归因列)——
    // 账单表「用户」列与全局用量同构是本令的明文要求,故从禁列移出。
    for drop in [
        "user_id",
        "virtual_model_id",
        "physical_model_id",
        "channel_id",
        "credential_id",
        "channel_slug",
        "credential_label",
        "physical_model_name",
        "cost_micros",
    ] {
        assert!(
            row.get(drop).is_none(),
            "用户轨泄漏上游/内部列 {drop}: {row}"
        );
    }

    // 管理端轨:上游归因仍在(要求③「全列出名」的数据前提)
    let (status, admin) = req(
        &state,
        "GET",
        "/api/v1/admin/usage/logs?page_size=10",
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200, "{admin}");
    let arow = &admin["data"][0];
    assert_eq!(arow["request_id"], "wl-1", "{arow}");
    for keep in ["user_id", "username", "channel_slug", "physical_model_name"] {
        assert!(arow.get(keep).is_some(), "管理端轨缺列 {keep}: {arow}");
    }
}

/// SELENIUM_V1 D6(V178):区间 = epoch 且 **`to` 排他** —— 当天数据靠「界到次日零点」
/// 命中(旧 date-only 闭区间语义由此式覆盖;把 to 设成界起点必须为空,
/// 否则「一名两值」重新出现)。
#[tokio::test]
async fn usage_date_filter_includes_end_date() {
    let (state, pool, _dir, token) = admin_state().await;
    let user_id: String = sqlx::query_scalar("SELECT id FROM users WHERE username = 'root'")
        .fetch_one(&pool)
        .await
        .unwrap();
    sqlx::query(
        "WITH wo121_fixture(f0,f1,f2,f3,f4) AS (VALUES ('date-b', ?, 1, 500000, CAST(strftime('%s','now') AS INTEGER))) INSERT INTO call_logs (request_id,user_id,status,quote_micros,created_at,record_type,attempt_no,started_at,started_at_source,finished_at,settlement_ref) SELECT f0,f1,f2,f3,f4,'consumption',0,f4,'unknown',f4,NULL FROM wo121_fixture",
    )
    .bind(user_id)
    .execute(&pool)
    .await
    .unwrap();

    let today_start = chrono::Utc::now()
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp();
    let (status, logs) = req(
        &state,
        "GET",
        &format!(
            "/api/v1/usage/logs?from={today_start}&to={}",
            today_start + 86_400
        ),
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200, "{logs}");
    assert_eq!(logs["total"], 1, "界含当天数据: {logs}");
    // 排他右界:to = 界起点本身 ⇒ 必空
    let (status, empty) = req(
        &state,
        "GET",
        &format!("/api/v1/usage/logs?from={today_start}&to={today_start}"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200, "{empty}");
    assert_eq!(empty["total"], 0, "`to` 排他(等值界 = 空窗口): {empty}");
}

/// IRIDIUM_V1 D1(业主要求①:账单选「今天」列表为空)。
///
/// 钉住「同一 epoch 区间,`tz_offset_minutes` 改变**日桶归属**」的后端语义 ——
/// SELENIUM_V1 D6 之后界由客户端直供,tz 的承重腿 = 产出桶的 daily 轨
/// (logs 轨不再需要它 ⇒ 本用例改钉 daily 而非 logs,判据不弱化)。
/// 取一记确定性时刻:2026-09-23 18:00Z 在 UTC+8 是 **9/24 02:00**,在 UTC 是 9/23。
#[tokio::test]
async fn usage_logs_date_range_respects_tz_offset() {
    let (state, pool, _dir, token) = admin_state().await;
    let user_id: String = sqlx::query_scalar("SELECT id FROM users WHERE username = 'root'")
        .fetch_one(&pool)
        .await
        .unwrap();
    let instant = chrono::NaiveDate::from_ymd_opt(2026, 9, 23)
        .unwrap()
        .and_hms_opt(18, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp();
    sqlx::query(
        "WITH wo121_fixture(f0,f1,f2,f3,f4) AS (VALUES ('tz-today', ?, 1, 500000, ?)) INSERT INTO call_logs (request_id,user_id,status,quote_micros,created_at,record_type,attempt_no,started_at,started_at_source,finished_at,settlement_ref) SELECT f0,f1,f2,f3,f4,'consumption',0,f4,'unknown',f4,NULL FROM wo121_fixture",
    )
    .bind(user_id)
    .bind(instant)
    .execute(&pool)
    .await
    .unwrap();

    // 同一 epoch 区间(盖住 9/23–9/24 两日),只换 tz ⇒ 该行的**日桶标签**必须随偏移移动
    let range = format!("from={}&to={}", instant - 2 * 86_400, instant + 2 * 86_400);
    let day_calls = |body: &serde_json::Value, day: &str| -> i64 {
        body["points"]
            .as_array()
            .expect("points 数组")
            .iter()
            .find(|p| p["date"].as_str() == Some(day))
            .unwrap_or_else(|| panic!("{day} 点位缺失: {body}"))["calls"]
            .as_i64()
            .unwrap_or(-1)
    };

    let (status, east8) = req(
        &state,
        "GET",
        &format!("/api/v1/usage/daily?{range}&tz_offset_minutes=480"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200, "{east8}");
    assert_eq!(
        day_calls(&east8, "2026-09-24"),
        1,
        "tz=480 该时刻归本地 9/24: {east8}"
    );

    let (status, utc) = req(
        &state,
        "GET",
        &format!("/api/v1/usage/daily?{range}&tz_offset_minutes=0"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200, "{utc}");
    assert_eq!(
        day_calls(&utc, "2026-09-24"),
        0,
        "tz=0 时该行不落在 9/24 桶: {utc}"
    );
    assert_eq!(
        day_calls(&utc, "2026-09-23"),
        1,
        "tz=0 时该行归 9/23 桶(偏移改了归属而非改了数据): {utc}"
    );
}

/// STACK_V1 DA-04(业主要求⑮ 的副作用面:pt 用户每年两次命中跨夏令时区间)。
///
/// 旧契约只有一个**瞬时**偏移:`tz_offset_minutes=120`(夏令时内开台)套整段区间 ⇒
/// 切换点之前的行被整体后推一小时,足以跨过一次日界。本用例用两记确定性时刻把这件事
/// 钉成可判别的差:
/// * A = 2026-03-28T22:30Z ⇒ 当地 **+01:00 时代**是 3-28 23:30(属于 3-28 这一天)
/// * B = 2026-03-29T02:30Z ⇒ 切换之后 **+02:00 时代**是 3-29 04:30
/// 于是「带日程」把 A/B 各归一日,而恒定 120 把 A 错记到 3-29 —— 同一份数据、同一个
/// 日期串,两条轨道给出不同台账 = 这就是业主要求「日界要跟着当天真实偏移」的判据。
#[tokio::test]
async fn usage_daily_follows_dst_transition_schedule() {
    let (state, pool, _dir, token) = admin_state().await;
    let user_id: String = sqlx::query_scalar("SELECT id FROM users WHERE username = 'root'")
        .fetch_one(&pool)
        .await
        .unwrap();
    let epoch = |y: i32, mo: u32, d: u32, h: u32| {
        chrono::NaiveDate::from_ymd_opt(y, mo, d)
            .unwrap()
            .and_hms_opt(h, 30, 0)
            .unwrap()
            .and_utc()
            .timestamp()
    };
    for (rid, ts) in [
        ("da04-a", epoch(2026, 3, 28, 22)),
        ("da04-b", epoch(2026, 3, 29, 2)),
    ] {
        sqlx::query(
            "WITH wo121_fixture(f0,f1,f2,f3,f4) AS (VALUES (?, ?, 1, 500000, ?)) INSERT INTO call_logs (request_id,user_id,status,quote_micros,created_at,record_type,attempt_no,started_at,started_at_source,finished_at,settlement_ref) SELECT f0,f1,f2,f3,f4,'consumption',0,f4,'unknown',f4,NULL FROM wo121_fixture",
        )
        .bind(rid)
        .bind(&user_id)
        .bind(ts)
        .execute(&pool)
        .await
        .unwrap();
    }
    // 里斯本 2026-03-29T01:00Z 起 +01:00 → +02:00。基准故意给**夏令时内**的 120
    // (= 业主 9 月开台查 3 月的真实形态):日程若失效,日界立刻整体后推一小时,
    // A 就会被记到 3-29 —— 这才是这条用例的判别力所在(早先版本用 base=60 上送,
    // 两行都离日界够远,把日程整条摘掉测试照样绿 = 空转,已改)。
    let schedule = "tz_transitions=1774652400:60,1774746000:120";
    // SELENIUM_V1 D6(V178):界 = epoch;[本地 3-28 00:00, +2 天) 覆盖两日
    let range = "/api/v1/usage/daily?from=1774652400&to=1774825200";
    let calls_on = |body: &serde_json::Value, day: &str| -> i64 {
        body["points"]
            .as_array()
            .expect("points 数组")
            .iter()
            .find(|p| p["date"].as_str() == Some(day))
            .unwrap_or_else(|| panic!("{day} 点位缺失: {body}"))["calls"]
            .as_i64()
            .unwrap_or(-1)
    };

    let (status, with) = req(
        &state,
        "GET",
        &format!("{range}&tz_offset_minutes=120&{schedule}"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200, "{with}");
    assert_eq!(
        calls_on(&with, "2026-03-28"),
        1,
        "日程生效时 A 归 3-28: {with}"
    );
    assert_eq!(calls_on(&with, "2026-03-29"), 1, "B 归 3-29: {with}");

    // 同一日期串、单一 120(旧契约能做到的全部)⇒ A 被跨过日界错记
    let (status, stale) = req(
        &state,
        "GET",
        &format!("{range}&tz_offset_minutes=120"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200, "{stale}");
    assert_eq!(
        calls_on(&stale, "2026-03-28"),
        0,
        "旧形态把 3-28 清空: {stale}"
    );
    assert_eq!(
        calls_on(&stale, "2026-03-29"),
        2,
        "两行都堆到 3-29 = DA-04 的病: {stale}"
    );

    // 不合形一律 400(静默降级 = 用户看到的日界仍然是错的却以为修过了)
    for bad in [
        "bogus",
        "1774746000",
        "1774746000:841",
        "1774746000:120,1774746000:60",
        "1790000000:0,1774746000:120",
        "abc:60",
    ] {
        let (status, body) = req(
            &state,
            "GET",
            &format!("{range}&tz_offset_minutes=60&tz_transitions={bad}"),
            &token,
            None,
        )
        .await;
        assert_eq!(status, 400, "非法日程必须 400(值 {bad}): {body}");
    }
}

/// IRIDIUM_V1 D5(业主要求⑤「管理员可以自定义品牌色」)四端对等的后端两臂:
/// ①入参校验在信任边界(形状恒定 `#RRGGBB`,前端亮度派生才有稳定输入);
/// ②空串 = **清除覆写**(回 CSS 出厂色)而非「设为空」;③匿名面 `/public/config` 同源回读。
#[tokio::test]
async fn iridium_brand_color_validation_and_anon_face() {
    let (state, pool, _dir, token) = admin_state().await;

    // 出厂预置 = 空串(未设置);此断言同时证 1011 迁移行真的落了库。
    let (status, cfg) = req(&state, "GET", "/api/v1/public/config", &token, None).await;
    assert_eq!(status, 200, "{cfg}");
    assert_eq!(
        cfg["brand_color"], "",
        "预置行应为「未设置」,否则无缺省态可回退: {cfg}"
    );

    // 非法形状 → 400 稳定码(不收 3 位缩写、不收色名、不收 rgb())
    for bad in ["#abc", "red", "rgb(1,2,3)", "#12345", "#gggggg", "d34516"] {
        let (status, body) = req(
            &state,
            "PATCH",
            "/api/v1/admin/settings",
            &token,
            Some(json!({ "brand_color": bad })),
        )
        .await;
        assert_eq!(status, 400, "{bad} 本应被拒: {body}");
        assert_eq!(
            body["error"]["code"], "invalid_brand_color",
            "稳定码缺失: {body}"
        );
    }

    // 合法 → 落库并归一小写;匿名面即时可读(零重启、零代码兜底)
    let (status, body) = req(
        &state,
        "PATCH",
        "/api/v1/admin/settings",
        &token,
        Some(json!({ "brand_color": "#D34516" })),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["settings"]["brand_color"], "#d34516", "{body}");
    let (status, cfg) = req(&state, "GET", "/api/v1/public/config", &token, None).await;
    assert_eq!(status, 200, "{cfg}");
    assert_eq!(cfg["brand_color"], "#d34516", "覆写值未达匿名面: {cfg}");

    // 空串 = 恢复默认(可回退态真实存在)
    let (status, body) = req(
        &state,
        "PATCH",
        "/api/v1/admin/settings",
        &token,
        Some(json!({ "brand_color": "" })),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["settings"]["brand_color"], "", "{body}");
}

/// PORTAL_V2 T3.6 + D3:渠道 test HTTP 级契约 + ZENITH_V1 D7 sync 退役契约。
#[tokio::test]
async fn channel_test_and_sync_http_contract() {
    let upstream = spawn_mock_upstream(MockMode::Ok).await;
    let (state, pool, _dir, token) = admin_state().await;

    // 建渠道(带凭据,列表断言 slug;MERIDIAN_V1 D2:slug 为唯一标识)
    let (status, ch) =retired_channel_create(&pool, json!({"slug":"ts-ch","vendor":"custom","user_agent":"test-runner/1.0","vendor_config":{"protocols":["openai-completions"]},"base_url":upstream.base_url,"credentials":[{"api_key":"sk-up-1"}]})).await;
    assert_eq!(status, 201, "{ch}");
    let ch = unw(&ch, "channel");
    let ch_id = ch["id"].as_i64().unwrap();
    assert_eq!(ch["slug"], "ts-ch");
    assert_eq!(ch["has_credential"], true);

    // test:连通性 → ok + model_count(mock /models 回 3 模型)
    let (status, body) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/channels/{ch_id}/test"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["ok"], true);
    assert!(body["model_count"].as_i64().unwrap() >= 1, "{body}");

    // ZENITH_V1 D7:sync 端点退役 —— 上游模型以管理员手动添加为主,目录获取
    // 仅为「拉取 → 勾选 → 导入」预填(UpstreamModelsPage);一键自动入库移除。
    let (status, body) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/channels/{ch_id}/sync"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, 404, "{body}");
}

/// POLISH_V1 T1.5/R1:上游模型只读目录端点 + 创建强校验。
/// 契约:目录 200(排序去重)→ 命中创建 201;目录外手填 400
/// `model_not_in_upstream_catalog`;改名 400 `physical_model_name_immutable`;
/// 目录不可达 502 `upstream_transport`(FERMIUM_V1 D2:折叠器退役,如实归域);
/// 停用渠道目录 409。
#[tokio::test]
async fn channel_catalog_endpoint_and_fail_closed() {
    let upstream = spawn_mock_upstream(MockMode::Ok).await;
    let (state, pool, _dir, token) = admin_state().await;
    let (status, ch) =retired_channel_create(&pool, json!({"name":"cat-ch","vendor":"custom","user_agent":"test-runner/1.0","vendor_config":{"protocols":["openai-completions"]},"base_url":upstream.base_url,"credentials":[{"api_key":"sk-up-1"}]})).await;
    assert_eq!(status, 201, "{ch}");
    let ch = unw(&ch, "channel");
    let ch_id = ch["id"].as_i64().unwrap();

    // 目录:200,排序后 3 模型 + 驱动名
    let (status, body) = req(
        &state,
        "GET",
        &format!("/api/v1/admin/channels/{ch_id}/models"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    // FERRUM_V1 D3:厂商维退役 —— 目录响应不再带 vendor 名。
    assert!(body.get("vendor").is_none(), "{body}");
    assert_eq!(body["total"], 3);
    // VERTEX_V1 D1(修 C3 语义收缩):目录出口结构化 = 名称 + **成本参考价**
    // (USD/token ×1e6 归一 USD/1M);模态/长度类元数据随能力感知退役不再采信
    assert_eq!(body["models"][0], json!({"name": "mock-a"}));
    assert_eq!(
        body["models"][1],
        json!({
            "name": "mock-b",
            "price_input_per_1m_usd": 1.0,
            "price_output_per_1m_usd": 2.0,
        })
    );
    assert_eq!(body["models"][2], json!({"name": "mock-c"}));

    // 命中目录 → 201
    let (status, pm) = req(
        &state,
        "POST",
        "/api/v1/admin/physical-models",
        &token,
        Some(json!({"channel_id":ch_id,"vendor_model_id":"mock-a"})),
    )
    .await;
    assert_eq!(status, 201, "{pm}");
    let pm = unw(&pm, "physical_model");
    let pm_id = pm["id"].as_str().unwrap().to_string(); // DUBNIUM D4:id = 专业 ID

    // 目录校验退役(VENDOR_V1 D6):手误 ID 也 201 入库(调用期由上游错误透传兜底)
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/physical-models",
        &token,
        Some(json!({"channel_id":ch_id,"vendor_model_id":"not-in-catalog"})),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    assert_envelope(&body, "physical_model");

    // PINNACLE_V1 D4:显示名退役 —— PATCH 可达且出参零 name 键(wire 锚即身份)
    let (status, body) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/physical-models/{pm_id}"),
        &token,
        Some(json!({"channel_id": ch_id, "is_active": false, "force": true})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let body = unw(&body, "physical_model");
    assert!(body.get("name").is_none(), "出参零 name 键: {body}");
    assert_eq!(body["is_active"], serde_json::Value::Bool(false));
    assert_eq!(body["vendor_model_id"], "mock-a", "wire 锚不变");

    // 目录不可达(FERMIUM_V1 D2 改判:admin 折叠器退役 —— 传输失败如实归域
    // 502 `upstream_transport`,与推理腿同口径;旧形态折叠成 503
    // `upstream_catalog_unavailable` 的「暂不可用」误词随批退役)
    // FERRUM_V1 D3:渠道 base_url 供给写面退役 —— 改走接入点池(RECTIFY §5.2)。
    let (status, detail) = req(
        &state,
        "GET",
        &format!("/api/v1/admin/channels/{ch_id}"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200, "{detail}");
    let ep_id = detail["channel"]["endpoints"][0]["id"].as_i64().unwrap();
    let (status, body) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/channels/{ch_id}/endpoints/{ep_id}"),
        &token,
        Some(json!({"base_url":"http://127.0.0.1:1"})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let (status, body) = req(
        &state,
        "GET",
        &format!("/api/v1/admin/channels/{ch_id}/models"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, 502, "{body}");
    assert_eq!(body["error"]["code"], "upstream_transport");
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/physical-models",
        &token,
        Some(json!({"channel_id":ch_id,"vendor_model_id":"mock-c"})),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    assert_envelope(&body, "physical_model");

    // 停用渠道 → 目录 409(与 sync 语义一致)
    let (status, _) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/channels/{ch_id}"),
        &token,
        Some(json!({"name":"cat-ch","is_active":false})),
    )
    .await;
    assert_eq!(status, 200);
    let (status, _) = req(
        &state,
        "GET",
        &format!("/api/v1/admin/channels/{ch_id}/models"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, 409);
}

/// RECTIFY_V3 T(G-V2a):换绑守卫 —— UNIQUE 冲突 409、未知目标 400、
/// 停用目标 400、缺省字段保留原绑定。
#[tokio::test]
async fn route_put_rebind_conflict_and_guards() {
    let upstream = spawn_mock_upstream(MockMode::Ok).await;
    let (state, pool, _dir, token) = admin_state().await;
    let (status, ch) =retired_channel_create(&pool, json!({"name":"rebind-ch","vendor":"custom","user_agent":"test-runner/1.0","vendor_config":{"protocols":["openai-completions"]},"vendor_config":{"protocols":["openai-completions"]},"base_url":upstream.base_url})).await;
    assert_eq!(status, 201, "{ch}");
    let ch = unw(&ch, "channel");
    let ch_id = ch["id"].as_i64().unwrap();
    let mut pm_ids = Vec::new();
    for name in ["mock-b", "mock-c"] {
        let (status, pm) = req(
            &state,
            "POST",
            "/api/v1/admin/physical-models",
            &token,
            Some(json!({"channel_id":ch_id,"vendor_model_id":name})),
        )
        .await;
        assert_eq!(status, 201, "{pm}");
        let pm = unw(&pm, "physical_model");
        pm_ids.push(pm["id"].as_str().unwrap().to_string()); // DUBNIUM D4:id = 专业 ID
    }
    let (pm_a, pm_b) = (pm_ids[0].clone(), pm_ids[1].clone());
    let (status, vm) = req(
        &state,
        "POST",
        "/api/v1/admin/virtual-models",
        &token,
        Some(json!({"name":"rb-vm","input_price":1.0})),
    )
    .await;
    assert_eq!(status, 201, "{vm}");
    let vm = unw(&vm, "virtual_model");
    let vm_id = vm["id"].as_i64().unwrap();
    let mut route_ids = Vec::new();
    for pm in [pm_a.as_str(), pm_b.as_str()] {
        let (status, r) = req(
            &state,
            "POST",
            &format!("/api/v1/admin/virtual-models/{vm_id}/routes"),
            &token,
            Some(json!({"physical_model_uid":pm,"weight":100})),
        )
        .await;
        assert_eq!(status, 201, "{r}");
        let r = unw(&r, "route");
        route_ids.push(r["id"].as_i64().unwrap());
    }
    let (route1, route2) = (route_ids[0], route_ids[1]);
    let (status, body) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/virtual-models/{vm_id}/routes/{route1}"),
        &token,
        Some(json!({"physical_model_uid":pm_b.clone()})),
    )
    .await;
    assert_eq!(status, 409, "同一平台模型重复绑定同一上游模型: {body}");
    let (status, _) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/virtual-models/{vm_id}/routes/{route1}"),
        &token,
        Some(json!({"physical_model_uid":"mdl_00000000-0000-7400-8000-000000000001"})),
    )
    .await;
    assert_eq!(status, 400);
    let (status, _) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/physical-models/{pm_b}"),
        &token,
        Some(json!({"channel_id": ch_id, "is_active": false, "force": true})),
    )
    .await;
    assert_eq!(status, 200);
    // 业主令 2026-12-11 第二批：换绑到已停用上游模型自由（启停只在选路期生效）。
    let (status, pm_c) = req(
        &state,
        "POST",
        "/api/v1/admin/physical-models",
        &token,
        Some(json!({"channel_id":ch_id,"vendor_model_id":"mock-d"})),
    )
    .await;
    assert_eq!(status, 201, "{pm_c}");
    let pm_c = unw(&pm_c, "physical_model")["id"]
        .as_str()
        .unwrap()
        .to_string();
    let (status, _) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/physical-models/{pm_c}"),
        &token,
        Some(json!({"channel_id": ch_id, "is_active": false, "force": true})),
    )
    .await;
    assert_eq!(status, 200);
    let (status, body) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/virtual-models/{vm_id}/routes/{route2}"),
        &token,
        Some(json!({"physical_model_uid":pm_c.clone()})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let (status, body) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/virtual-models/{vm_id}/routes/{route1}"),
        &token,
        Some(json!({"weight":42})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["route"]["physical_model_id"], pm_a);
    assert_eq!(body["route"]["weight"], 42);
}

// ─── MERIDIAN_V1:提供商单 ID / 创建态多接入点 / 模型级门禁 / 计划限额 ───────

#[tokio::test]
async fn channel_create_accepts_endpoint_array_with_conflict_codes() {
    let (state, pool, _dir, token) = admin_state().await;

    // endpoints 数组一次给全(private 地址合法 = D1 零限制)
    let (status, body) =retired_channel_create(&pool, json!({"slug":"ep-ch","vendor":"custom","user_agent":"test-runner/1.0","vendor_config":{"protocols":["openai-completions"]},
            "endpoints":[{"base_url":"http://192.168.1.10:8000","priority":5},{"base_url":"https://backup.example.com/"}]})).await;
    assert_eq!(status, 201, "{body}");
    let body = unw(&body, "channel");
    assert_eq!(body["endpoint_count"], json!(2), "{body}");
    let id = body["id"].as_i64().unwrap();
    let (status, detail) = req(
        &state,
        "GET",
        &format!("/api/v1/admin/channels/{id}"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200);
    let eps = detail["channel"]["endpoints"].as_array().unwrap();
    assert_eq!(eps.len(), 2);
    assert_eq!(eps[0]["priority"], json!(5), "priority 5 先行: {detail}");
    assert_eq!(eps[0]["base_url"], json!("http://192.168.1.10:8000"));
    assert_eq!(eps[1]["priority"], json!(100), "缺省 100");

    // FERRUM_V1 D3:创建态组合校验码(endpoints_conflict_base_url /
    // endpoints_update_unsupported)随「平台创商」写面同亡 —— 池编辑只走子资源
    // (RECTIFY §5.2)。此处只留负控:供给字段在单条 PUT 上无载荷位。
    let (status, body) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/channels/{id}"),
        &token,
        Some(json!({"endpoints":[{"base_url":"https://c.example.com/"}]})),
    )
    .await;
    assert_eq!(status, 422, "{body}");
    let (status, detail) = req(
        &state,
        "GET",
        &format!("/api/v1/admin/channels/{id}"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(
        detail["channel"]["endpoints"].as_array().unwrap().len(),
        2,
        "供给字段被拒后接入点池零副作用"
    );
}

// builtin_vendor_blocks_model_level_base_url_override 移至 tests/builtin_endpoints.rs
// (该文件具备内置驱动注册的 harness;MERIDIAN_V1 D5)

#[tokio::test]
async fn batch_import_rejects_price_reference() {
    let (state, pool, _dir, token) = admin_state().await;
    let ch = channels::list(&pool).await.unwrap().remove(0);
    // NOBELIUM_V1 D3:批量通道价格一律拒写(上游模型零参数)
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/physical-models/batch",
        &token,
        Some(json!({"op":"create","items":[
            {"channel_id": ch.id, "vendor_model_id": "meta-a",
             "input_price": 1.5, "output_price": 2.5, "cache_price": 0.5},
            {"channel_id": ch.id, "vendor_model_id": "plain-b"}
        ]})),
    )
    .await;
    assert_eq!(status, 400, "{body}");
    assert_eq!(body["error"]["code"], "physical_model_pricing_readonly");

    // 纯技术身份批量导入仍可用;出参零价格/零能力键
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/physical-models/batch",
        &token,
        Some(json!({"op":"create","items":[
            {"channel_id": ch.id, "vendor_model_id": "meta-a"},
            {"channel_id": ch.id, "vendor_model_id": "plain-b"}
        ]})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let models = body["models"].as_array().unwrap();
    assert_eq!(models.len(), 2);
    let a = &models[0];
    assert_eq!(a["vendor_model_id"], "meta-a");
    assert!(a.get("input_price").is_none(), "上游零参数: {body}");
    assert!(a.get("output_price").is_none(), "上游零参数: {body}");
    assert!(a.get("cache_price").is_none(), "上游零参数: {body}");
    // 能力字段零出参(VX1 禁词面)
    for key in [
        "input_modalities",
        "output_modalities",
        "context_length",
        "max_output_tokens",
    ] {
        assert!(a.get(key).is_none(), "{key} 出参禁回潮: {body}");
    }
    assert!(
        a.get("source").is_none(),
        "APEX_V1 D9:source 概念退役(导入不贴标签)"
    );

    // 退役入参被忽略(不再 400):未知/已退役键零感知
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/physical-models/batch",
        &token,
        Some(json!({"op":"create","items":[
            {"channel_id": ch.id, "vendor_model_id": "retired-a",
             "context_length": 0, "input_modalities": ["bogus"]}
        ]})),
    )
    .await;
    assert_eq!(status, 200, "退役字段不得再触发校验: {body}");

    // NOBELIUM_V1 D3:批量通道价格亦拒写(统一 stable code)
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/physical-models/batch",
        &token,
        Some(json!({"op":"create","items":[
            {"channel_id": ch.id, "vendor_model_id": "bad-a", "input_price": -1}
        ]})),
    )
    .await;
    assert_eq!(status, 400, "{body}");
    assert_eq!(body["error"]["code"], "physical_model_pricing_readonly");

    // 手填单实体通道价格仍封堵(P11);长度类手填位不再出现在出参
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/physical-models",
        &token,
        Some(json!({"channel_id": ch.id, "vendor_model_id": "manual-p", "input_price": 1.0})),
    )
    .await;
    assert_eq!(status, 400, "{body}");
    assert_eq!(body["error"]["code"], "physical_model_pricing_readonly");
    // 展示名/上下文/最大输出/能力声明一律 400(上游零参数)
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/physical-models",
        &token,
        Some(
            json!({"channel_id": ch.id, "vendor_model_id": "manual-meta",
                    "context_window": 32768, "max_output_tokens": 8192}),
        ),
    )
    .await;
    assert_eq!(status, 400, "{body}");
    assert_eq!(body["error"]["code"], "physical_model_metadata_readonly");
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/physical-models",
        &token,
        Some(json!({"channel_id": ch.id, "vendor_model_id": "manual-ok"})),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    let body = unw(&body, "physical_model");
    for key in [
        "context_length",
        "context_window",
        "max_output_tokens",
        "display_name",
    ] {
        assert!(
            body.get(key).is_none(),
            "NOBELIUM D3:上游模型出参禁含参数键:{key} {body}"
        );
    }
}

// ─── TOPAZ_V1 D2/V303:/v1/models 目录开放(退役 V16「订阅即目录」)──────────

/// 唯一规则:**全量可服务模型**(`is_active ∧ routable`,零订阅门槛)。
/// 三条锁死:①目录可见集 == 可服务集(「列表里有却调不通」结构性矛盾根除);
/// ②目录访问位与匿名臂零残留(匿名恒 401,退役入参被忽略且不出参);
/// ③`owned_by` 随运行时 `brand_name`(不再硬编码技术标识)。
#[tokio::test]
async fn models_catalog_is_open_and_service_scoped() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone());
    let jwt = state
        .platform
        .jwt
        .issue_access(&seed.user_id, 0, 900)
        .unwrap();
    let anon = || async { raw_req(&state, "GET", "/v1/models", None, None, "").await };
    let ids_of = |body: &serde_json::Value| -> Vec<String> {
        body["data"]
            .as_array()
            .unwrap()
            .iter()
            .map(|d| d["id"].as_str().unwrap().to_string())
            .collect()
    };
    // 第二个活跃平台模型:**挂靠本人计划**(订阅集应含它)
    let vm_second = virtual_models::create(&pool, "vm-second", "", 0, 0, 0, "normal", true)
        .await
        .unwrap();
    // 第三个活跃平台模型:**不挂靠任何计划**(旧开态会把它泄进目录)
    let vm_unplanned = virtual_models::create(&pool, "vm-unplanned", "", 0, 0, 0, "normal", true)
        .await
        .unwrap();
    virtual_models::create_route(
        &pool,
        vm_second.id,
        seed.physical_model_ids[0],
        100,
        0,
        true,
    )
    .await
    .unwrap();
    virtual_models::create_route(
        &pool,
        vm_unplanned.id,
        seed.physical_model_ids[0],
        100,
        0,
        true,
    )
    .await
    .unwrap();
    // IRIDIUM_V1 令⑬：目录零订阅门槛 —— 无需挂靠动作。

    // ① EINSTEINIUM_V1 D4(令④):出厂开 ⇒ 匿名 200(与凭证态同集);
    //    显式关闸(运营急停)⇒ 401 缺凭证稳定码(原 IRIDIUM 负控保留)。
    let (status, body) = anon().await;
    assert_eq!(status, 200, "出厂开:匿名目录必须 200: {body}");
    assert_eq!(
        ids_of(&body),
        {
            let (_, authed) = req(&state, "GET", "/v1/models", &jwt, None).await;
            ids_of(&authed)
        },
        "匿名与凭证态目录集必须同谓词"
    );
    sqlx::query("UPDATE users SET is_admin = 1, admin_role = 'super_admin' WHERE id = ?")
        .bind(&seed.user_id)
        .execute(&pool)
        .await
        .unwrap();
    let admin_jwt = state
        .platform
        .jwt
        .issue_access(&seed.user_id, 0, 900)
        .unwrap();
    let (status, body) = req(
        &state,
        "PATCH",
        "/api/v1/admin/settings",
        &admin_jwt,
        Some(json!({ "models_public": false })),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let (status, body) = anon().await;
    assert_eq!(status, 401, "运营急停:无凭证必须 401: {body}");
    assert_eq!(body["error"]["code"], "invalid_api_key", "{body}");
    let (status, _) = req(
        &state,
        "PATCH",
        "/api/v1/admin/settings",
        &admin_jwt,
        Some(json!({ "models_public": true })),
    )
    .await;
    assert_eq!(status, 200);

    // ② 有凭证 = 全量可服务集:含全部三个活跃且有腿的模型(TOPAZ_V1 D2:
    // 旧「计划外模型禁入目录」一态随 V16 退役 —— 全用户可见全平台模型)
    let (status, body) = req(&state, "GET", "/v1/models", &jwt, None).await;
    assert_eq!(status, 200, "{body}");
    let ids = ids_of(&body);
    for want in ["my-gpt", "vm-second", "vm-unplanned"] {
        assert!(
            ids.contains(&want.to_string()),
            "目录开放应含全部可服务模型 {want}: {ids:?}"
        );
    }
    // 出参维持官方 Model 四字段(V2/V9/V11 口径不回退)
    for d in body["data"].as_array().unwrap() {
        assert_eq!(d["object"], "model");
        assert!(d["created"].is_i64() && d["owned_by"].is_string(), "{d}");
    }

    // ③ 列表可见 == 可服务:目录内每个模型真调通(含原「计划外」模型)
    for id in &ids {
        let (status, body) = req(
            &state,
            "POST",
            "/v1/chat/completions",
            &jwt,
            Some(json!({"model": id, "messages": [{"role":"user","content":"hi"}]})),
        )
        .await;
        assert_eq!(status, 200, "目录内模型 {id} 必须可调: {body}");
    }

    // ④ 目录访问位零残留:GET 出参无两键,PUT 携带 = 未知字段被忽略且零效果
    let (status, body) = req(&state, "GET", "/api/v1/admin/settings", &jwt, None).await;
    assert_eq!(status, 200, "{body}");
    for gone in ["catalog_open", "models_anon_rate_limit_rpm"] {
        assert!(
            body["settings"].get(gone).is_none(),
            "退役设置键出参禁回潮 {gone}: {body}"
        );
    }
    let (status, body) = req(
        &state,
        "PATCH",
        "/api/v1/admin/settings",
        &jwt,
        Some(json!({"catalog_open": true, "models_anon_rate_limit_rpm": 1})),
    )
    .await;
    assert_eq!(status, 200, "退役入参不得致错: {body}");
    assert!(body["settings"].get("catalog_open").is_none(), "{body}");
    // 写入无效:匿名态保持出厂开 200(退役入参不得改动 models_public;
    // 若它被误当作闸门,这里会翻成 401)
    assert_eq!(anon().await.0, 200, "退役入参必须零效果(出厂开态不变)");
    let rows: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM system_settings WHERE key IN ('catalog_open','models_anon_rate_limit_rpm')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(rows, 0, "不得再播种退役键(孤儿变量纪律 V8)");
    // 429 文案键同批退役:`error_messages` 出参零 models_rate_limit
    assert!(
        body["settings"]["error_messages"]
            .get("models_rate_limit")
            .is_none(),
        "目录匿名节流文案键禁回潮: {body}"
    );

    // ⑤ 行级公开位 PATCH 维持退役:携带被忽略,出参零该键(032 语义不回退)
    let (status, body) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/virtual-models/{}", seed.virtual_model_id),
        &jwt,
        Some(json!({"is_public": true})),
    )
    .await;
    assert_eq!(status, 200, "退役入参不得致错: {body}");
    let body = unw(&body, "virtual_model");
    assert!(
        body.get("is_public").is_none(),
        "行级公开位出参禁回潮: {body}"
    );

    // ⑥ **TOPAZ_V1 D2/V303 改判**:目录 = 全量可服务集(V16 退役),零订阅门槛。
    // FERRUM_V1 D5:订阅域物理退役 —— 原「清空 subscriptions 表」前置动作随表删除;
    // 判据不变(无订阅概念 ⇒ 全用户可调全模型)。

    let (status, body) = req(&state, "GET", "/v1/models", &jwt, None).await;
    assert_eq!(status, 200, "无订阅不得 401/403: {body}");
    assert!(
        !ids_of(&body).is_empty(),
        "TOPAZ_V1 D2:无订阅仍可见全量可服务模型: {body}"
    );
    // 同刻推理放行(目录与授权同集合的两侧证据)
    let (status, body) = req(
        &state,
        "POST",
        "/v1/chat/completions",
        &jwt,
        Some(json!({"model":"my-gpt","messages":[{"role":"user","content":"hi"}]})),
    )
    .await;
    assert_eq!(status, 200, "TOPAZ_V1 D2:无订阅可直接调用: {body}");

    // ⑦ owned_by 随 brand_name(VL-06 / FIND-02:禁硬编码技术标识)
    let (status, body) = req(
        &state,
        "PATCH",
        "/api/v1/admin/settings",
        &jwt,
        Some(json!({"brand_name": "Acme AI-GW"})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let (_, body) = req(&state, "GET", "/v1/models", &jwt, None).await;
    assert_eq!(
        body["data"][0]["owned_by"], "acmeai-gw",
        "owned_by = 品牌 slug: {body}"
    );
    // 纯中文品牌:slug 为空 → 原样回传(该字段本就是自由串)
    req(
        &state,
        "PATCH",
        "/api/v1/admin/settings",
        &jwt,
        Some(json!({"brand_name": "云枢"})),
    )
    .await;
    let (_, body) = req(&state, "GET", "/v1/models", &jwt, None).await;
    assert_eq!(body["data"][0]["owned_by"], "云枢", "{body}");
}

// ─── FORGE_V1 D5:凭据池/接入点池批量管理(FG-4 原子整批;FG-6 接入点同族)────

#[tokio::test]
async fn channel_credential_create_requires_validation() {
    let (state, pool, _dir, token) = admin_state().await;
    let (status, ch) = retired_channel_create(
        &pool,
        json!({"name":"no-endpoint-cred","vendor":"custom","user_agent":"test-runner/1.0","vendor_config":{"protocols":["openai-completions"]}}),
    )
    .await;
    assert_eq!(status, 201, "{ch}");
    let id = unw(&ch, "channel")["id"].as_i64().unwrap();
    let (status, body) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/channels/{id}/credentials"),
        &token,
        Some(json!({"api_key":"sk-unvalidated-1"})),
    )
    .await;
    assert_eq!(status, 422, "{body}");
    assert_eq!(body["error"]["code"], "credential_validation_failed");
    let rows: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM channel_credentials WHERE channel_id = ?")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(rows, 0, "校验失败不得留下凭据行");
}

async fn credential_batch_create_atomic_and_snapshot_contract() {
    let (state, pool, _dir, token) = admin_state().await;
    // TELLURIUM_V1:批量创建逐条真实校验 → 需要可用上游接入点。
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let (status, ch) =retired_channel_create(&pool, json!({"slug":"batch-cred","vendor":"custom","user_agent":"test-runner/1.0","vendor_config":{"protocols":["openai-completions"]},"base_url":mock.base_url})).await;
    assert_eq!(status, 201, "{ch}");
    let id = unw(&ch, "channel")["id"].as_i64().unwrap();

    // ① 批量添加 3 把 → 201 快照数组;掩码契约保持(零明文/零密文)
    let (status, body) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/channels/{id}/credentials/batch"),
        &token,
        Some(json!({"credentials":[{"label":"a","api_key":"sk-a-0001"},{"api_key":"sk-b-0002"},{"label":"c","api_key":"sk-c-0003"}]})),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    let rows = body["credentials"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[2]["label"], "c");
    assert!(rows.iter().all(|r| r.get("key_cipher").is_none()));
    assert!(rows.iter().all(|r| r.get("api_key").is_none()));
    assert_eq!(rows[0]["key_hint"], "••••0001");

    // ② 任一行非法(空 Key)→ 整批 400 稳定码 + param 失败行号;零残留
    let (status, body) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/channels/{id}/credentials/batch"),
        &token,
        Some(json!({"credentials":[{"api_key":"sk-ok-1"},{"label":"","api_key":"   "}]})),
    )
    .await;
    assert_eq!(status, 400, "{body}");
    assert_eq!(body["error"]["code"], "credential_batch_rejected");
    assert_eq!(body["error"]["param"], "1");
    let n: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM channel_credentials WHERE channel_id = ?")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(n, 3, "原子回滚:失败批次零残留");

    // ③ batch-op:disable → 快照 is_active=0;delete → {ok,deleted}
    let ids: Vec<i64> = {
        let (_, body) = req(
            &state,
            "GET",
            &format!("/api/v1/admin/channels/{id}/credentials"),
            &token,
            None,
        )
        .await;
        body["credentials"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["id"].as_i64().unwrap())
            .collect()
    };
    let (status, body) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/channels/{id}/credentials/batch-op"),
        &token,
        Some(json!({"ids":[ids[0], ids[1]],"op":"disable"})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert!(body["credentials"]
        .as_array()
        .unwrap()
        .iter()
        .all(|r| r["is_active"] == false));
    let (status, body) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/channels/{id}/credentials/batch-op"),
        &token,
        Some(json!({"ids":[ids[2]],"op":"delete"})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["deleted"], 1);
    let n: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM channel_credentials WHERE channel_id = ?")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(n, 2);
}

#[tokio::test]
async fn endpoint_batch_create_and_op() {
    let (state, pool, _dir, token) = admin_state().await;
    let (status, ch) =retired_channel_create(&pool, json!({"slug":"batch-ep","vendor":"custom","user_agent":"test-runner/1.0","vendor_config":{"protocols":["openai-completions"]}})).await;
    assert_eq!(status, 201, "{ch}");
    let id = unw(&ch, "channel")["id"].as_i64().unwrap();

    // ① 批量创建 2 条 → 201 快照;优先级缺省 100
    let (status, body) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/channels/{id}/endpoints/batch"),
        &token,
        Some(json!({"endpoints":[{"base_url":"https://a.example.com/v1"},{"base_url":"https://b.example.com/v1/","priority":50}]})),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    let rows = body["endpoints"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1]["priority"], 50);
    assert_eq!(rows[0]["base_url"], "https://a.example.com/v1");
    assert_eq!(
        rows[1]["base_url"], "https://b.example.com/v1",
        "尾斜杠归一"
    );

    // ② 批内重复(归一后)→ 400 endpoint_batch_rejected + param 行号
    let (status, body) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/channels/{id}/endpoints/batch"),
        &token,
        Some(json!({"endpoints":[{"base_url":"https://c.example.com"},{"base_url":"https://c.example.com/"}]})),
    )
    .await;
    assert_eq!(status, 400, "{body}");
    assert_eq!(body["error"]["code"], "endpoint_batch_rejected");
    assert_eq!(body["error"]["param"], "1");

    // ③ 与既有行 UNIQUE 冲突 → 整批回滚
    let (status, body) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/channels/{id}/endpoints/batch"),
        &token,
        Some(json!({"endpoints":[{"base_url":"https://d.example.com"},{"base_url":"https://a.example.com/v1"}]})),
    )
    .await;
    assert_eq!(status, 400, "{body}");
    assert_eq!(body["error"]["code"], "endpoint_batch_rejected");
    assert_eq!(body["error"]["param"], "1");
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM channel_endpoints WHERE channel_id = ?")
        .bind(id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(n, 2, "UNIQUE 冲突整批回滚:零残留");

    // ④ batch-op:disable 两条(PROTACTINIUM D2 令②:渠道级「≥1 启用」守卫对
    //    全部驱动生效 ⇒ 全停 409)→ enable 一条;delete 收尾
    let ids: Vec<i64> = rows.iter().map(|r| r["id"].as_i64().unwrap()).collect();
    let (status, body) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/channels/{id}/endpoints/batch-op"),
        &token,
        Some(json!({"ids":ids,"op":"disable"})),
    )
    .await;
    assert_eq!(status, 409, "{body}");
    assert_eq!(body["error"]["code"], "builtin_endpoint_last_active");
    // 停一条(留一条启用)成功;再全停被守卫拦下
    let (status, body) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/channels/{id}/endpoints/batch-op"),
        &token,
        Some(json!({"ids":[ids[1]],"op":"disable"})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["endpoints"][0]["is_active"], false);
    let (status, body) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/channels/{id}/endpoints/batch-op"),
        &token,
        Some(json!({"ids":[ids[0]],"op":"disable"})),
    )
    .await;
    assert_eq!(status, 409, "{body}");
    let (status, body) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/channels/{id}/endpoints/batch-op"),
        &token,
        Some(json!({"ids":[ids[0]],"op":"enable"})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["endpoints"][0]["is_active"], true);
    let (status, body) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/channels/{id}/endpoints/batch-op"),
        &token,
        Some(json!({"ids":ids,"op":"delete"})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["deleted"], 2);
}

// ─── GERMANIUM_V1 D5(业主令③;/v1/catalog/models 自有目录面)────────────────
// **ZINC_V1 D4 改判**(第八十一次业主令⑤;ADR-ZN-03):
//
// 「集合同一」是拆面前的口径,已作废 —— 两面的**需求互斥**:方言面 `/v1/models`
// 是 SDK 的「能调清单」,列出不可调模型 = 广告谎言(生产实测 17 次
// `no_physical_models_routed`);目录面 `/v1/catalog/models` 是**人看的目录**,
// 必须列出「平台上存在、但此刻不可用」的模型并给状态(否则业主看到的目录
// 会整片消失,只能猜「是不是没有上游对接」)。
//
// 现行判据:① **目录面 ⊇ 方言面**(方言面的每一行必须也在目录面,反向不成立);
// ② **方言零污染** —— `/v1/models` 出参键集恒为官方 Model 四字段,价格/倍率/
// 可用性只能出自自有面。
#[tokio::test]
async fn germanium_catalog_face_matches_dialect_face() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone());
    let jwt = state
        .platform
        .jwt
        .issue_access(&seed.user_id, 0, 900)
        .unwrap();

    let (_, dialect) = req(&state, "GET", "/v1/models", &jwt, None).await;
    let (_, catalog) = req(&state, "GET", "/api/v1/catalog/models", &jwt, None).await;

    // ① 方言面键集 = 官方四字段(V165 反向不变:自有面的富化键一律不得渗透)
    let rows = dialect["data"].as_array().unwrap();
    assert!(!rows.is_empty(), "订阅集非空: {dialect}");
    for d in rows {
        let mut keys: Vec<&String> = d.as_object().unwrap().keys().collect();
        keys.sort();
        assert_eq!(
            keys,
            vec!["created", "id", "object", "owned_by"],
            "方言面出参必须逐字节维持官方 Model 形状: {d}"
        );
    }

    // ② 目录面 ⊇ 方言面(方言行必须都在目录面;目录面可有方言面没有的零腿行)
    let mut d_ids: Vec<String> = rows
        .iter()
        .map(|d| d["id"].as_str().unwrap().to_string())
        .collect();
    let mut c_ids: Vec<String> = catalog["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["name"].as_str().unwrap().to_string())
        .collect();
    d_ids.sort();
    c_ids.sort();
    for id in &d_ids {
        assert!(
            c_ids.contains(id),
            "方言面可调用的模型必须在目录面出现(目录面 ⊇ 方言面):{id} 缺于 {c_ids:?}"
        );
    }

    // ③ 业务四项在自有面出,且零流量行不伪装成测量结果
    let row = catalog["data"].as_array().unwrap().first().unwrap();
    assert_eq!(row["requests"], 0, "新库无流量:请求数必须为 0");
    // UNTRITRIUM 批4:零流量率位 = null(分母 0;ADR-G4 数值 0.0 改判退役)
    assert!(row["success_rate"].is_null(), "零流量 ⇒ null: {row}");
    assert!(row["availability"]["legs_routable"].is_i64(), "{row}");
    assert!(
        row["availability"]["legs_total"].as_i64().unwrap()
            >= row["availability"]["legs_routable"].as_i64().unwrap(),
        "分母(登记腿)≥ 分子(可服务腿): {row}"
    );
    assert!(
        catalog["window_hours"].is_i64(),
        "窗口小时数随出参下发,前端禁写死(UNTRITRIUM 批4 小时化)"
    );
}

/// ④ **死条目的两面分工**(ZINC_V1 D4 改判):路由在位但承载渠道被停用 ⇒
/// 方言面**剔除**(不可调用即不得广告),目录面**保留并标 `down`**(存在但不可用
/// 是目录必须如实说出的事实)。旧形态「两面同时剔除」正是业主所报「模型目录
/// 不显示模型」的根因之一。
#[tokio::test]
async fn germanium_catalog_lists_dead_offer_as_down_while_dialect_hides_it() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone());
    let jwt = state
        .platform
        .jwt
        .issue_access(&seed.user_id, 0, 900)
        .unwrap();
    sqlx::query("UPDATE channels SET is_active = 0")
        .execute(&pool)
        .await
        .unwrap();

    let (_, dialect) = req(&state, "GET", "/v1/models", &jwt, None).await;
    let (_, catalog) = req(&state, "GET", "/api/v1/catalog/models", &jwt, None).await;
    assert_eq!(
        dialect["data"].as_array().unwrap().len(),
        0,
        "方言面是「能调清单」⇒ 渠道停用后一个都不得广告: {dialect}"
    );

    let rows = catalog["data"].as_array().unwrap();
    assert_eq!(
        rows.len(),
        1,
        "目录面是「存在清单」⇒ 渠道停用后模型必须仍被列出(业主所报「模型目录不显示模型」的反面): {catalog}"
    );
    let row = &rows[0];
    assert_eq!(
        row["status"]["state"], "down",
        "存在但零可服务腿 ⇒ 状态器必须是 down(结构事实优先于统计事实): {row}"
    );
    assert_eq!(row["availability"]["legs_routable"], 0, "{row}");
    assert_eq!(
        row["availability"]["legs_total"], 1,
        "登记腿仍为 1(腿还在,只是不可服务 —— 这是「不可用」而不是「不存在」): {row}"
    );
    assert_eq!(row["status"]["calls"], 0, "零流量不得伪造成测量结果: {row}");
}

// ─── SELENIUM_V1 D8(业主令⑦⑧):Google Gemini 入口方言腿 ─────────────────────
//
// 四件事一起钉,缺一即半:
//  ① 官方凭证载体(`x-goog-api-key` 头 / `?key=` 串)在**关节内**可鉴 ——
//     无凭证仍 401(V6 强度不因新腿降级);
//  ② 路径不合法 = 400 `invalid_gemini_path`,不伪装成 `model_not_found`
//     (V11:错误必可机判归属域);
//  ③ 回程是 Gemini 信封且 `modelVersion` **回显客户端请求名**(V117/V180:
//     上游物理锚永不出网关),而上游收到的是 openai-completions 方言体
//     (R8 转换链:Gemini 进 → canonical → 既有上游出);
//  ④ 落账三伴随随行(V177),流式腿记 `stream=1`。

async fn gemini_post(
    state: &AppState,
    uri: &str,
    key_header: Option<&str>,
    body: Value,
) -> (StatusCode, String) {
    let mut b = Request::builder().method("POST").uri(uri);
    if let Some(k) = key_header {
        b = b.header("x-goog-api-key", k);
    }
    let resp = build_app(state.clone())
        .oneshot(
            b.header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8_lossy(&bytes).to_string())
}

async fn gemini_state() -> (
    AppState,
    sqlx::SqlitePool,
    tempfile::TempDir,
    MockUpstream,
    String,
    String,
) {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    // UNBITRIUM_V1 D2(原生优先):custom 四协议集含 gemini ⇒ 该腿会直接选 Gemini
    // 原生出站,而 mock 只讲 OpenAI chat 形。本组用例的意图 = Gemini **入口经
    // canonical 转换**链路 ⇒ 收窄连接协议集到唯一出口(协议闸单源)。
    sqlx::query("UPDATE channels SET protocols = ? WHERE id = ?")
        .bind(r#"["openai-completions"]"#)
        .bind(seed.channel_id)
        .execute(&pool)
        .await
        .unwrap();
    // 入口方言(Gemini)∉ 上游有效集首项时靠总闸走 canonical 转换(与另两腿同规)
    hermes_router_gateway::db::settings::set(&pool, "protocol_conversion_enabled", "true")
        .await
        .unwrap();
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone());
    // CURIUM D6(CU-13):快照装载(fixture 直改库后构造,须吃真实库值而非 fallback)
    state.platform.reload_gateway_settings().await;
    let token = state
        .platform
        .jwt
        .issue_access(&seed.user_id, 0, 900)
        .unwrap();
    (state, pool, dir, mock, token, seed.user_id)
}

#[tokio::test]
async fn selenium_gemini_ingress_nonstream_envelopes_and_records() {
    let (state, pool, _dir, mock, token, user_id) = gemini_state().await;
    let body = json!({
        "systemInstruction": {"parts": [{"text": "be brief"}]},
        "contents": [{"role": "user", "parts": [{"text": "hi"}]}],
        "generationConfig": {"maxOutputTokens": 32, "thinkingConfig": {"thinkingBudget": 512}},
    });

    // ① 无凭证 = 401(新腿不降鉴权强度)
    let (status, _) = gemini_post(
        &state,
        "/v1beta/models/my-gpt:generateContent",
        None,
        body.clone(),
    )
    .await;
    assert_eq!(status, 401, "无凭证必须 401");

    // ② 非法路径 = 400 且稳定码归域
    let (status, raw) = gemini_post(
        &state,
        "/v1beta/models/my-gpt:doSomethingElse",
        Some(&token),
        body.clone(),
    )
    .await;
    assert_eq!(status, 400, "{raw}");
    assert!(
        raw.contains("invalid_gemini_path"),
        "路径错必须报自己的码而非模型不存在: {raw}"
    );
    // PHOSPHORUS_V1:Gemini 入口错误必须是 Google RPC 方言信封,不是 OpenAI 形。
    let e: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(e["error"]["code"], 400, "{e}");
    assert_eq!(e["error"]["status"], "INVALID_ARGUMENT", "{e}");
    assert_eq!(
        e["error"]["details"][0]["reason"], "invalid_gemini_path",
        "{e}"
    );
    assert!(e.get("type").is_none(), "Anthropic 形不得混入: {e}");

    // ②b 未知模型 = 404 且同方言信封(错误体不是 OpenAI 形)
    let (status, raw) = gemini_post(
        &state,
        "/v1beta/models/no-such-model:generateContent",
        Some(&token),
        body.clone(),
    )
    .await;
    assert_eq!(status, 404, "{raw}");
    let e: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(e["error"]["status"], "NOT_FOUND", "{e}");
    assert_eq!(e["error"]["details"][0]["reason"], "model_not_found", "{e}");

    // ③ Gemini 官方载体 = x-goog-api-key(JWT 亦经同一验签链)
    let (status, raw) = gemini_post(
        &state,
        "/v1beta/models/my-gpt:generateContent",
        Some(&token),
        body.clone(),
    )
    .await;
    assert_eq!(status, 200, "{raw}");
    let v: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(
        v["modelVersion"], "my-gpt",
        "V117/V180:回程模型标识 = 客户端请求名"
    );
    assert!(
        v["candidates"][0]["content"]["parts"][0]["text"]
            .as_str()
            .is_some_and(|t| !t.is_empty()),
        "文本必须落在 parts[].text: {v}"
    );
    assert_eq!(v["candidates"][0]["finishReason"], "STOP");
    assert!(
        v["usageMetadata"]["promptTokenCount"].as_u64().unwrap() > 0,
        "usageMetadata 必落: {v}"
    );
    // 上游收到的是 openai-completions 方言体(R8 转换),模型名 = 物理锚
    let up = mock.last_body.lock().unwrap().clone();
    assert_eq!(up["model"], "gpt-4o-0", "上行必须是物理模型锚");
    assert!(
        up.get("messages").is_some(),
        "canonical→OpenAI 方言体: {up}"
    );
    assert!(
        !raw.contains("gpt-4o-0"),
        "物理锚不得出现在客户端回程: {raw}"
    );

    // ④ 三伴随随行(V177)
    state.business.reporter.flush().await.unwrap();
    let (path, stream, effort): (String, Option<i64>, Option<String>) = sqlx::query_as(
        "SELECT request_path, stream, reasoning_effort FROM call_logs \
         WHERE user_id = ? ORDER BY id DESC LIMIT 1",
    )
    .bind(user_id.clone())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(path, "/v1beta/models/{model}:generateContent");
    assert_eq!(stream, Some(0), "非流式腿记 0");
    assert_eq!(
        effort.as_deref(),
        Some("512"),
        "thinkingBudget 如实归一入档"
    );
}

#[tokio::test]
async fn selenium_gemini_ingress_stream_frames_and_query_key_carrier() {
    let (state, pool, _dir, _mock, token, user_id) = gemini_state().await;
    // `?key=` 官方载体(与头同权,扩在鉴权关节内 ⇒ AP1 单实现不破):
    // 无 Authorization、无 x-goog-api-key,仅查询串也必须走通同一验签链。
    let body = json!({"contents": [{"role": "user", "parts": [{"text": "hi"}]}]});
    let (bad_status, bad_body) = gemini_post(
        &state,
        "/v1beta/models/my-gpt:generateContent?key=NOT-A-REAL-KEY",
        None,
        body.clone(),
    )
    .await;
    assert_eq!(
        bad_status, 401,
        "假 key 仍须 401(载体通了不等于凭证真): {bad_body}"
    );
    let (ok_status, ok_body) = gemini_post(
        &state,
        &format!("/v1beta/models/my-gpt:generateContent?key={token}"),
        None,
        body.clone(),
    )
    .await;
    assert_eq!(ok_status, 200, "?key= 载体必须与头同权: {ok_body}");
    // 头载体与串载体之后,流式腿:
    let mut b = Request::builder()
        .method("POST")
        .uri("/v1beta/models/my-gpt:streamGenerateContent?alt=sse");
    for (k, v) in bearer(&token) {
        b = b.header(k.unwrap(), v);
    }
    let resp = build_app(state.clone())
        .oneshot(
            b.header("content-type", "application/json")
                .body(Body::from(
                    json!({"contents": [{"role": "user", "parts": [{"text": "hi"}]}]}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    let text =
        String::from_utf8_lossy(&resp.into_body().collect().await.unwrap().to_bytes()).to_string();
    assert!(
        text.contains("candidates"),
        "Gemini 帧必带 candidates: {text}"
    );
    assert!(
        text.contains("\"role\":\"model\""),
        "role 位 = model: {text}"
    );
    assert!(
        text.contains("STOP"),
        "Gemini 无 [DONE] 哨兵,以终态帧收敛: {text}"
    );
    assert!(
        !text.contains("data: [DONE]"),
        "canonical 的 DONE 哨兵不得漏进方言面: {text}"
    );

    state.business.reporter.flush().await.unwrap();
    let (path, stream): (String, Option<i64>) = sqlx::query_as(
        "SELECT request_path, stream FROM call_logs WHERE user_id = ? ORDER BY id DESC LIMIT 1",
    )
    .bind(user_id.clone())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(path, "/v1beta/models/{model}:streamGenerateContent");
    assert_eq!(stream, Some(1), "流式腿恒记 1(wrap_stream 单点置位)");
}

/// 凭证载体与渠道凭据**不对称**(D8/V179 第二半区)。
///
/// 客户端用哪一腿递凭证(`Authorization` / `x-goog-api-key` / `?key=`)只决定
/// **本站怎么认出它**;出向载体恒由「渠道自己的凭据 ⊕ 出口方言」决定 ⇒
/// 客户端那枚串结构性不可能流向第三方。既有判据只验「新载体登得进来」,
/// 漏的正是这条泄漏面(以及反向:换载体不得换出向凭据)。
#[tokio::test]
async fn selenium_gemini_carrier_never_leaks_to_upstream() {
    let (state, _pool, _dir, mock, token, _user_id) = gemini_state().await;
    let uri = "/v1beta/models/my-gpt:generateContent";
    let body = json!({"contents": [{"role": "user", "parts": [{"text": "hi"}]}]});
    let decoy = "DECOY-CLIENT-CREDENTIAL";

    // 腿内构造:两枚头各自可选(`?key=` 载体另有既有用例覆盖)
    // 局部 async fn 而非 async 闭包 —— 工作区 edition 2021 无该语法。
    async fn send(
        state: &AppState,
        mock: &MockUpstream,
        uri: &str,
        body: &Value,
        auth: Option<&str>,
        goog: Option<&str>,
    ) -> (StatusCode, String, Vec<(String, String)>) {
        let mut b = Request::builder().method("POST").uri(uri);
        if let Some(t) = auth {
            for (k, v) in bearer(t) {
                b = b.header(k.unwrap(), v);
            }
        }
        if let Some(g) = goog {
            b = b.header("x-goog-api-key", g);
        }
        let resp = build_app(state.clone())
            .oneshot(
                b.header("content-type", "application/json")
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = resp.status();
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        // 请求完成后取上游**实收**头快照(mock 记录最后一次命中)
        let headers = mock.last_headers.lock().unwrap().clone();
        (status, String::from_utf8_lossy(&bytes).to_string(), headers)
    }

    let auth_of = |hs: &[(String, String)], name: &str| {
        hs.iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    };

    // ① Authorization 生效 + 诱饵头同场:200,上游零处见诱饵串,且拿到本站凭据
    let (status, raw, hs) = send(&state, &mock, uri, &body, Some(&token), Some(decoy)).await;
    assert_eq!(status, 200, "诱饵头不得干扰关节: {raw}");
    assert!(
        !auth_of(&hs, "authorization").is_empty(),
        "上游必须收到本站铸造的授权头: {hs:?}"
    );
    for (k, v) in &hs {
        assert!(!v.contains(decoy), "客户端凭证串不得出现在上游头 {k}: {v}");
    }
    assert!(
        auth_of(&hs, "x-goog-api-key").is_empty(),
        "入口方言载体不得外溢给出站方言(出口 = openai 系): {hs:?}"
    );

    // ② 只换载体不改凭证:同一渠道凭据必须逐字相同(载体 ⊥ 出向凭据)
    let (status2, raw2, hs2) = send(&state, &mock, uri, &body, None, Some(&token)).await;
    assert_eq!(status2, 200, "x-goog-api-key 腿亦须走通: {raw2}");
    assert_eq!(
        auth_of(&hs, "authorization"),
        auth_of(&hs2, "authorization"),
        "换入口载体不得换出向凭据"
    );
    assert!(
        !auth_of(&hs2, "authorization").contains(&token),
        "客户端 JWT 不得成为上游凭据"
    );
}

// ─── SAMARIUM_V1 D6(第六十次业主要求⑤;AC-06):逐协议启停 ───────────────────
// 停用协议:该方言推理入口结构性 404 `protocol_disabled`(404 而非 403 = 入口面
// 不存在语义);启用恢复(缺行 = 启用 = 缺省全启用);未注册 wire 名写路径忽略。
#[tokio::test]
async fn protocol_disabled_ingress_returns_404_and_reenable_restores() {
    let (state, pool, _dir, _mock, token, _uid) = gemini_state().await;

    // 出厂(缺行)= 启用:Gemini 入口走正常链路(401 之外不出现 protocol_disabled)
    let (status, body) = gemini_post(
        &state,
        "/v1beta/models/gemini-test:generateContent",
        Some(&token),
        serde_json::json!({"contents":[{"parts":[{"text":"hi"}]}]}),
    )
    .await;
    assert!(
        !body.contains("protocol_disabled"),
        "出厂缺行 = 启用语义;实际 {status} {body}"
    );

    // 停用 gemini ⇒ 入口 404 protocol_disabled(先于鉴权?否:门禁在限流后 ——
    // 仍属「入口结构性不存在」,404 语义不随鉴权态漂移)
    hermes_router_gateway::db::settings::set(&pool, "protocol_enabled_gemini", "false")
        .await
        .unwrap();
    // CURIUM D6(CU-13):请求路径吃快照(零回源)—— 直改库须触发热交换
    // (生产写面 = admin PUT 即时;直改库 = 60s 维护兜底收敛)。
    state.platform.reload_gateway_settings().await;
    let (status, body) = gemini_post(
        &state,
        "/v1beta/models/gemini-test:generateContent",
        Some(&token),
        serde_json::json!({"contents":[{"parts":[{"text":"hi"}]}]}),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert!(body.contains("protocol_disabled"), "{body}");

    // 恢复启用 ⇒ 门禁放行(回到正常链路)
    hermes_router_gateway::db::settings::set(&pool, "protocol_enabled_gemini", "true")
        .await
        .unwrap();
    state.platform.reload_gateway_settings().await;
    let (status, body) = gemini_post(
        &state,
        "/v1beta/models/gemini-test:generateContent",
        Some(&token),
        serde_json::json!({"contents":[{"parts":[{"text":"hi"}]}]}),
    )
    .await;
    assert!(!body.contains("protocol_disabled"), "{status} {body}");
}

/// SM-03(V-SM-03):注册表闭集契约 —— 管理端 settings 出参 `protocols` 与
/// PROTOCOL_REGISTRY 等集;PUT 未注册 wire 名忽略(注册表收口,零直穿)。
#[tokio::test]
async fn protocol_registry_snapshot_and_put_closed_set() {
    let (pool, _dir) = setup_db().await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into());
    let admin_row =
        hermes_router_gateway::db::users::register_auto(&pool, "root", Some("root@x.com"), "hash")
            .await
            .unwrap();
    let token = state
        .platform
        .jwt
        .issue_access(&admin_row.id, 0, 900)
        .unwrap();

    // GET /admin/settings:protocols 键与注册表等集
    let (status, body) = req(&state, "GET", "/api/v1/admin/settings", &token, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let protocols = &body["settings"]["protocols"];
    assert_eq!(
        protocols.as_object().map(|o| o.len()).unwrap_or(0),
        crate_protocol_count(),
        "{protocols}"
    );
    assert_eq!(protocols["gemini"]["enabled"], serde_json::json!(true));

    // PUT:停 gemini + 塞未注册名 ⇒ 只生效注册面
    let (status, body) = req(
        &state,
        "PATCH",
        "/api/v1/admin/settings",
        &token,
        Some(serde_json::json!({"protocols": {"gemini": false, "bogus-proto": false}})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let enabled: String = sqlx::query_scalar(
        "SELECT value FROM system_settings WHERE key = 'protocol_enabled_gemini'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(enabled, "false");
    let bogus: Option<String> = sqlx::query_scalar(
        "SELECT value FROM system_settings WHERE key = 'protocol_enabled_bogus-proto'",
    )
    .fetch_optional(&pool)
    .await
    .unwrap()
    .flatten();
    assert!(bogus.is_none(), "未注册 wire 名必须被忽略");
}

/// 注册表条目数(与 `api::protocols::PROTOCOL_REGISTRY` 对账;契约测试侧镜像)。
/// 仅入口面协议(`INGRESS_ONLY_PROTOCOLS`:图像/语音/视频)同表登记
/// ⇒ 快照条目 = 四协议 + 三入口。
fn crate_protocol_count() -> usize {
    // openai-completions / openai-responses / anthropic-messages / gemini
    // + openai-images / openai-speech / openai-videos(仅入口面,无独立上游方言)
    7
}

/// RHENIUM_V1 T4.2:原样中继四腿(转写/翻译/重排/图像编辑)。
/// 断言:客户端看到平台模型名;JSON 腿的上行体里 model 已换成该腿物理锚。
#[tokio::test]
async fn rhenium_raw_media_endpoints_relay_and_rewrite_model() {
    let (state, _pool, _dir, mock, token, _user_id) = gemini_state().await;

    let multipart = |boundary: &str| {
        let mut b = Vec::new();
        b.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\nmy-gpt\r\n"
            )
            .as_bytes(),
        );
        b.extend_from_slice(
            format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a.wav\"\r\nContent-Type: audio/wav\r\n\r\n").as_bytes(),
        );
        b.extend_from_slice(b"RIFFmock");
        b.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        b
    };

    for (path, boundary) in [
        ("/v1/audio/transcriptions", "B1"),
        ("/v1/audio/translations", "B2"),
        ("/v1/images/edits", "B3"),
    ] {
        let before = mock.hits.load(std::sync::atomic::Ordering::SeqCst);
        let resp = build_app(state.clone())
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(path)
                    .header(
                        "content-type",
                        format!("multipart/form-data; boundary={boundary}"),
                    )
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::from(multipart(boundary)))
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = resp.status();
        let v = json_body_of(resp).await;
        assert_eq!(status, 200, "{path}: {v}");
        assert_eq!(v["model"], "my-gpt", "{path}: 客户端见到平台模型名");
        assert!(
            mock.hits.load(std::sync::atomic::Ordering::SeqCst) > before,
            "{path}: 必须到达上游"
        );
    }

    // JSON 腿:上行体里的 model 必须是该腿物理锚(gpt-4o-0),回程回写平台名。
    let resp = build_app(state.clone())
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/rerank")
                .header("content-type", "application/json")
                .header("authorization", format!("Bearer {token}"))
                .body(Body::from(
                    json!({"model": "my-gpt", "query": "q", "documents": ["a", "b"]}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = resp.status();
    let v = json_body_of(resp).await;
    assert_eq!(status, 200, "rerank: {v}");
    assert_eq!(v["model"], "my-gpt");
    let upstream = mock.last_body.lock().unwrap().clone();
    assert_eq!(upstream["model"], "gpt-4o-0", "上行 model = 该腿物理锚");
}
