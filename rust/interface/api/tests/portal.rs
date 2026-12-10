//! PORTAL_V1 集成测试:密钥可查看(reveal)/ 系统设置(上限)/ 图片生成端到端 /
//! 报表域(daily/timeseries/summary 扩展)。契约以 历史任务书 §6/§7/§8 为准。

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::{build_app, AppState};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

async fn req(
    state: &AppState,
    method: &str,
    uri: &str,
    token: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    for (k, v) in bearer(token) {
        builder = builder.header(k.unwrap(), v);
    }
    let body = match body {
        Some(v) => {
            builder = builder.header("content-type", "application/json");
            Body::from(v.to_string())
        }
        None => Body::empty(),
    };
    let resp = build_app(state.clone())
        .oneshot(builder.body(body).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

/// 管理员状态:root 用户(首注册即 is_admin)+ openai 驱动目录。
async fn admin_state() -> (AppState, sqlx::SqlitePool, tempfile::TempDir, String) {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into());
    // FERRUM_V1 D3(ADR-FR-03):vendor 名表退役 —— 夹具不再需要驱动目录同步。
    let user =
        hermes_router_gateway::db::users::register_auto(&pool, "root", Some("root@x.com"), "hash")
            .await
            .unwrap();
    let token = state.platform.jwt.issue_access(&user.id, 0, 900).unwrap();
    (state, pool, dir, token)
}

// ─── §6.2 密钥可查看(reveal)────────────────────────────────────────────────

#[tokio::test]
async fn reveal_returns_plaintext_and_enforces_ownership() {
    let (pool, _dir) = setup_db().await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, String::new());
    let u = hermes_router_gateway::db::users::register_auto(&pool, "keyer", Some("k@x.com"), "h")
        .await
        .unwrap();
    let jwt = state.platform.jwt.issue_access(&u.id, 0, 900).unwrap();

    let (status, created) = req(
        &state,
        "POST",
        "/api/v1/keys",
        &jwt,
        Some(json!({"name": "ci"})),
    )
    .await;
    assert_eq!(status, 201, "{created}");
    let created = unw(&created, "key");
    let sk = created["key"].as_str().unwrap().to_string();
    let id = created["id"].as_i64().unwrap();

    // 本人回看 = 创建时明文(G1①)
    let (status, revealed) = req(
        &state,
        "GET",
        &format!("/api/v1/keys/{id}/reveal"),
        &jwt,
        None,
    )
    .await;
    assert_eq!(status, 200, "{revealed}");
    assert_eq!(revealed["key"].as_str().unwrap(), sk);
    assert_eq!(revealed["name"], "ci");

    // 他人回看 404(防枚举;管理员亦同,D1)
    let other =
        hermes_router_gateway::db::users::register_auto(&pool, "mallory", Some("m@x.com"), "h")
            .await
            .unwrap();
    let other_jwt = state.platform.jwt.issue_access(&other.id, 0, 900).unwrap();
    let (status, body) = req(
        &state,
        "GET",
        &format!("/api/v1/keys/{id}/reveal"),
        &other_jwt,
        None,
    )
    .await;
    assert_eq!(status, 404, "{body}");

    // sk- 密钥不得自举回看(GatewayAuth 分流拒绝)
    let (status, _) = req(
        &state,
        "GET",
        &format!("/api/v1/keys/{id}/reveal"),
        &sk,
        None,
    )
    .await;
    assert_eq!(status, 401);
}

#[tokio::test]
async fn key_creation_and_reveal_without_master_secret_are_fail_closed() {
    // PORTAL_V2 D2 零兼容:主密钥缺失 → 创建 503(绝不产出不可回看密钥)
    let (pool, _dir) = setup_db().await;
    let mut cfg = test_config(&pool_path(&_dir));
    cfg.channel_secret = String::new(); // 主密钥未配置
    let state = build_state(pool.clone(), cfg, String::new());
    let u = hermes_router_gateway::db::users::register_auto(&pool, "keyer", Some("k@x.com"), "h")
        .await
        .unwrap();
    let jwt = state.platform.jwt.issue_access(&u.id, 0, 900).unwrap();
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/keys",
        &jwt,
        Some(json!({"name": "n"})),
    )
    .await;
    assert_eq!(status, 503, "{body}");
    assert_eq!(body["error"]["code"], "secret_unavailable");
    // 库中不得残留半成品密钥行
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM api_keys")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 0, "创建失败不得留行");

    // 回看 fail-closed:已有密文行 + 空主密钥 → 503(解密不可达)
    let real_cfg = test_config(&pool_path(&_dir));
    let state2 = build_state(pool.clone(), real_cfg, String::new());
    let (status, created) = req(
        &state2,
        "POST",
        "/api/v1/keys",
        &jwt,
        Some(json!({"name": "sealed"})),
    )
    .await;
    assert_eq!(status, 201, "{created}");
    let created = unw(&created, "key");
    let id = created["id"].as_i64().unwrap();
    let empty_cfg = test_config(&pool_path(&_dir));
    let state3 = {
        let mut cfg3 = empty_cfg;
        cfg3.channel_secret = String::new();
        build_state(pool, cfg3, String::new())
    };
    let (status, body) = req(
        &state3,
        "GET",
        &format!("/api/v1/keys/{id}/reveal"),
        &jwt,
        None,
    )
    .await;
    assert_eq!(status, 503, "{body}");
    assert_eq!(body["error"]["code"], "secret_unavailable");
}

/// STACK_V1 TY-03:单实体写信封契约在**密钥改名/启停**两腿上成立。
/// 这两腿是 ApiKeysPage 行内 Switch 与改名的数据源(ATLAS D3 行级就地更新),
/// 负控期照出「PUT /v1/keys/{id} 的响应体零测试消费」⇒ 本用例补上。
#[tokio::test]
async fn key_update_legs_return_enveloped_snapshot() {
    let (state, pool, _dir, _admin) = admin_state().await;
    let u = hermes_router_gateway::db::users::register_auto(&pool, "updater", Some("u@x.com"), "h")
        .await
        .unwrap();
    let jwt = state.platform.jwt.issue_access(&u.id, 0, 900).unwrap();
    let (status, created) = req(
        &state,
        "POST",
        "/api/v1/keys",
        &jwt,
        Some(json!({"name": "orig"})),
    )
    .await;
    assert_eq!(status, 201, "{created}");
    let created = unw(&created, "key");
    let id = created["id"].as_i64().unwrap();

    // ① 改名腿:响应 = `{ key: 快照 }`,快照即新值(前端据此原位替换行)
    let (status, body) = req(
        &state,
        "PATCH",
        &format!("/api/v1/keys/{id}"),
        &jwt,
        Some(json!({"name": "renamed"})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let renamed = unw(&body, "key");
    assert_eq!(renamed["name"], "renamed");
    assert_eq!(renamed["id"], id);

    // ② 启停腿:同信封,is_active 为真布尔(reka-ui Switch 严格全等)
    let (status, body) = req(
        &state,
        "PATCH",
        &format!("/api/v1/keys/{id}"),
        &jwt,
        Some(json!({"is_active": false})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let off = unw(&body, "key");
    assert_eq!(off["is_active"], json!(false), "整数位不得出网");
    assert_eq!(off["name"], "renamed", "未提及字段须保留原值");
}

// ─── §6.4 密钥上限(系统设置)───────────────────────────────────────────────

#[tokio::test]
async fn key_limit_defaults_to_ten_and_is_runtime_changeable() {
    let (state, _pool, _dir, admin_jwt) = admin_state().await;

    // 默认 10(G2①)
    let (status, s) = req(&state, "GET", "/api/v1/admin/settings", &admin_jwt, None).await;
    assert_eq!(status, 200, "{s}");
    assert_eq!(s["settings"]["max_api_keys_per_user"], 10);
    assert!(s["settings"]["updated_at"].is_string());

    // 创建到第 10 枚成功、第 11 枚 409(G2②)
    let user_jwt = {
        // 管理员本人即用户
        admin_jwt.clone()
    };
    for i in 0..10 {
        let (status, body) = req(
            &state,
            "POST",
            "/api/v1/keys",
            &user_jwt,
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
        &user_jwt,
        Some(json!({"name": "over"})),
    )
    .await;
    assert_eq!(status, 409, "{body}");

    // 列表带 limit/used(G2⑤ 配套)
    let (status, list) = req(&state, "GET", "/api/v1/keys", &user_jwt, None).await;
    assert_eq!(status, 200);
    assert_eq!(list["limit"], 10);
    assert_eq!(list["used"], 10);

    // PUT 改为 11 → 第 11 枚成功(G2③;改后立即生效)
    let (status, body) = req(
        &state,
        "PATCH",
        "/api/v1/admin/settings",
        &admin_jwt,
        Some(json!({"max_api_keys_per_user": 11})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["settings"]["max_api_keys_per_user"], 11);
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/keys",
        &user_jwt,
        Some(json!({"name": "now-ok"})),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    assert_envelope(&body, "key");

    // 改回 10:存量 11 枚继续可用(仅创建被拒,G2④)
    let (status, _) = req(
        &state,
        "PATCH",
        "/api/v1/admin/settings",
        &admin_jwt,
        Some(json!({"max_api_keys_per_user": 10})),
    )
    .await;
    assert_eq!(status, 200);
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/keys",
        &user_jwt,
        Some(json!({"name": "blocked"})),
    )
    .await;
    assert_eq!(status, 409, "{body}");
    // 撤销一枚后计数回落、可再创建(G2⑤)。
    // 注意:上限改回 10 后撤销一枚 → used=10,再创建需先把上限调回 11 才成立;
    // 这里按"管理员上调后用户补建"的真实流程走。
    let (status, _) = req(
        &state,
        "PATCH",
        "/api/v1/admin/settings",
        &admin_jwt,
        Some(json!({"max_api_keys_per_user": 11})),
    )
    .await;
    assert_eq!(status, 200);
    let list = req(&state, "GET", "/api/v1/keys", &user_jwt, None).await.1;
    let first_id = list["keys"].as_array().unwrap()[0]["id"].as_i64().unwrap();
    let (status, _) = req(
        &state,
        "DELETE",
        &format!("/api/v1/keys/{first_id}"),
        &user_jwt,
        None,
    )
    .await;
    assert_eq!(status, 200);
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/keys",
        &user_jwt,
        Some(json!({"name": "re-born"})),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    assert_envelope(&body, "key");
}

#[tokio::test]
async fn settings_validation_and_admin_only() {
    let (state, pool, _dir, admin_jwt) = admin_state().await;
    // 边界校验(G2⑥):0/101/非整数 → 400
    for v in [0i64, 101] {
        let (status, _) = req(
            &state,
            "PATCH",
            "/api/v1/admin/settings",
            &admin_jwt,
            Some(json!({"max_api_keys_per_user": v})),
        )
        .await;
        assert_eq!(status, 400, "v={v}");
    }
    let (status, _) = req(
        &state,
        "PATCH",
        "/api/v1/admin/settings",
        &admin_jwt,
        Some(json!({"max_api_keys_per_user": "abc"})),
    )
    .await;
    assert_eq!(status, 422); // serde 反序列化拒绝
                             // 1..=100 合法
    let (status, _) = req(
        &state,
        "PATCH",
        "/api/v1/admin/settings",
        &admin_jwt,
        Some(json!({"max_api_keys_per_user": 100})),
    )
    .await;
    assert_eq!(status, 200);
    let (status, _) = req(
        &state,
        "PATCH",
        "/api/v1/admin/settings",
        &admin_jwt,
        Some(json!({"max_api_keys_per_user": 1})),
    )
    .await;
    assert_eq!(status, 200);
    // 非 admin 403
    let plain =
        hermes_router_gateway::db::users::register_auto(&pool, "mallory", Some("m@x.com"), "h")
            .await
            .unwrap();
    let plain_jwt = state.platform.jwt.issue_access(&plain.id, 0, 900).unwrap();
    let (status, _) = req(&state, "GET", "/api/v1/admin/settings", &plain_jwt, None).await;
    assert_eq!(status, 403);
}

// ─── §7 图片生成端到端(G3①②④;CALIBER_V1:按 token 计费)──────────────────

#[tokio::test]
async fn images_generations_end_to_end_bills_by_tokens() {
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
    // CALIBER_V1 D6:按张计价退役,计费 = 统一 token 公式(基准价 10/30/2 USD/1M)
    let _ = &seed;

    // TRANSPARENT_V1 A1:白名单外参数不再被网关拒绝,原样透传上游(不再 400)
    let (status, body) = req(
        &state,
        "POST",
        "/v1/images/generations",
        &jwt,
        Some(json!({"model": "my-gpt", "prompt": "a cat", "bogus": 1})),
    )
    .await;
    assert_ne!(status, 400, "unknown image param must pass through: {body}");
    assert_ne!(body["error"]["param"].as_str(), Some("bogus"));

    // prompt 缺失 → 400
    let (status, _) = req(
        &state,
        "POST",
        "/v1/images/generations",
        &jwt,
        Some(json!({"model": "my-gpt"})),
    )
    .await;
    assert_eq!(status, 400);

    // 成功:信封透传 + 计费行纯 token(GRANITE_V1 D1:无 images 字段;client_ip 落库)
    let (status, body) = req(
        &state,
        "POST",
        "/v1/images/generations",
        &jwt,
        Some(json!({"model": "my-gpt", "prompt": "a cat", "n": 3, "size": "1024x1024"})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["data"].as_array().unwrap().len(), 3);
    assert!(body["created"].is_u64());

    state.business.reporter.flush().await.unwrap();
    let (status, logs) = req(&state, "GET", "/api/v1/usage/logs", &jwt, None).await;
    assert_eq!(status, 200);
    let log = &logs["data"].as_array().unwrap()[0];
    // STRATUM_V1 D3(UZ-08):用户轨 = 白名单投影 ⇒ 上游归因列结构上到不了用户面。
    // R15 此条改由**行为判据**守(逐键断言缺席),不再只 grep 共享信封。
    for row in logs["data"].as_array().expect("明细数组").iter() {
        for leak in [
            "channel_id",
            "physical_model_id",
            "credential_id",
            "physical_model_name",
            "channel_slug",
            "credential_label",
        ] {
            assert!(row.get(leak).is_none(), "用户轨泄漏上游归因 {leak}: {row}");
        }
    }
    assert!(
        log.get("images").is_none(),
        "张数计量应已退役(GRANITE_V1 D1): {log}"
    );
    assert!(
        log["client_ip"].as_str().is_some_and(|s| !s.is_empty()),
        "推理请求应记录真实 IP(GRANITE_V1 D10): {log}"
    );
    assert_eq!(log["status"], "success");
    // mock images usage(4 prompt / 0 completion): (4/1M)*10 = 0.00004
    let cost = log["quote"].as_f64().unwrap();
    assert!((cost - 0.00004).abs() < 1e-9, "cost {cost}");
}

#[tokio::test]
async fn zero_priced_model_allows_images_and_bills_zero() {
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
    // RECTIFY_V2 D1:三价全零(免费)→ images 放行,cost 记 0
    let vm_row =
        hermes_router_gateway::db::virtual_models::find_by_id(&pool, seed.virtual_model_id)
            .await
            .unwrap()
            .unwrap();
    hermes_router_gateway::db::virtual_models::update(
        &pool,
        seed.virtual_model_id,
        &vm_row.name,
        &vm_row.description,
        0,
        0,
        0,
        "normal",
        true,
    )
    .await
    .unwrap();
    let (status, body) = req(
        &state,
        "POST",
        "/v1/images/generations",
        &jwt,
        Some(json!({"model": "my-gpt", "prompt": "a cat"})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    // 免费不丢账:成功行落库,cost = 0,tokens 照记
    state.business.reporter.flush().await.unwrap();
    let (status, logs) = req(&state, "GET", "/api/v1/usage/logs", &jwt, None).await;
    assert_eq!(status, 200);
    let log = &logs["data"].as_array().unwrap()[0];
    assert_eq!(log["status"], "success");
    assert_eq!(log["quote"], 0.0);
}

// ─── §8 报表域(G4)──────────────────────────────────────────────────────────

/// UNTRITRIUM 批3R(Q7/追加令②;承批3 C4 令④ Q3 双面显示):出站端点 = **路径
/// 真值**(写侧 `upstream_path` 尝试开站落库),非 API Base URL(商业机密)。
/// 管理面全列投影 + 用户面白名单显式加列,两面同值(detail_list_sql 单源直取)。
#[tokio::test]
async fn usage_logs_upstream_endpoint_visible_on_both_surfaces() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    // 首注册即管理员(admin_state 同款)——root 必须先于 seed 用户注册
    let root =
        hermes_router_gateway::db::users::register_auto(&pool, "root", Some("root@x.com"), "hash")
            .await
            .unwrap();
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone());
    let admin_jwt = state.platform.jwt.issue_access(&root.id, 0, 900).unwrap();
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
    state.business.reporter.flush().await.unwrap();
    // 期望路径 = mock base(无 path 段、测试渠道无腿前缀)path + RC 脚手架单源。
    let expected = format!(
        "{}/chat/completions",
        reqwest::Url::parse(&mock.base_url)
            .unwrap()
            .path()
            .trim_end_matches('/')
    );
    for (surface, token, uri) in [
        ("user", jwt.as_str(), "/api/v1/usage/logs"),
        ("admin", admin_jwt.as_str(), "/api/v1/admin/usage/logs"),
    ] {
        let (status, logs) = req(&state, "GET", uri, token, None).await;
        assert_eq!(status, 200, "{surface}: {logs}");
        let row = &logs["data"].as_array().unwrap()[0];
        assert_eq!(
            row["upstream_endpoint"].as_str(),
            Some(expected.as_str()),
            "{surface} 出站端点路径(批3R/Q7): {row}"
        );
    }
}

#[tokio::test]
async fn usage_reports_daily_summary_timeseries() {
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
    // 2 次 chat + 1 次 images(GRANITE_V1 D1:均按 token 计费计量)
    for _ in 0..2 {
        let (status, body) = req(
            &state,
            "POST",
            "/v1/chat/completions",
            &jwt,
            Some(json!({"model":"my-gpt","messages":[{"role":"user","content":"hi"}]})),
        )
        .await;
        assert_eq!(status, 200, "{body}");
    }
    // RECTIFY_V1 D2 → CALIBER_V1 D6:按张计价退役;images 按 token 计费
    // (seed 基准价 10/30/2 USD/1M,无需再改价)
    let (status, body) = req(
        &state,
        "POST",
        "/v1/images/generations",
        &jwt,
        Some(json!({"model": "my-gpt", "prompt": "a cat", "n": 3})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    state.business.reporter.flush().await.unwrap();

    // daily(APOGEE_V1 D2.3):points 族统一信封 `{object,granularity,points,total}`
    let (status, daily) = req(&state, "GET", "/api/v1/usage/daily", &jwt, None).await;
    assert_eq!(status, 200, "{daily}");
    assert_eq!(daily["object"], "list");
    assert_eq!(daily["granularity"], "day");
    let rows = daily["points"].as_array().unwrap();
    assert!(!rows.is_empty(), "空日补零的近 30 天序列: {daily}");
    let today = rows.last().unwrap();
    assert_eq!(today["calls"], 3);
    assert_eq!(today["success_count"], 3);
    assert_eq!(today["error_count"], 0);
    assert!(today["success_rate"].as_f64().unwrap() > 0.99);
    // 区间合计职责归 summary;旧 `data` + 聚合对象信封已物理退役
    let calls_sum: i64 = rows.iter().map(|r| r["calls"].as_i64().unwrap_or(0)).sum();
    assert_eq!(calls_sum, 3);
    assert!(daily.get("data").is_none(), "旧 data 信封不得复现: {daily}");
    assert!(daily["total"].is_number(), "total 为点位计数: {daily}");
    // 日期区间非法 → 400;超 366 天 → 400
    // (SELENIUM_V1 D6/V178:界 = epoch 整数秒;非整数串与越界同码 invalid_usage_range)
    let (status, bad) = req(&state, "GET", "/api/v1/usage/daily?from=bad", &jwt, None).await;
    assert_eq!(status, 400, "{bad}");
    assert_eq!(bad["error"]["code"], "invalid_usage_range");
    let (status, wide) = req(
        &state,
        "GET",
        "/api/v1/usage/daily?from=1577836800&to=1893456000",
        &jwt,
        None,
    )
    .await;
    assert_eq!(status, 400, "{wide}");
    assert_eq!(wide["error"]["code"], "invalid_usage_range");

    // summary 扩展(G4②):active_days/cached_tokens + GRANITE_V1 D3 成功率
    // WO-151(业主令②):缺省方向 = all(三向 + total 信封);消费单形锚显式 consumed。
    let (status, summary) = req(
        &state,
        "GET",
        "/api/v1/usage/summary?direction=consumed",
        &jwt,
        None,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(summary["calls"], 3);
    assert_eq!(summary["success_count"], 3);
    assert_eq!(summary["error_count"], 0);
    assert!(summary["success_rate"].as_f64().unwrap() > 0.99);
    // 2×chat(各 cached 6)+ 1×images(0)= 12
    assert_eq!(summary["cached_tokens"], 12);
    assert_eq!(summary["active_days"], 1);
    assert_eq!(summary["by_model"][0]["success_count"], 3);

    // summary 带日期区间(D9;回归:JOIN 侧歧义列曾致 500)
    let (status, summary_r) = req(
        &state,
        "GET",
        "/api/v1/usage/summary?from=1767225600&to=1798761600&tz_offset_minutes=0&direction=consumed",
        &jwt,
        None,
    )
    .await;
    assert_eq!(status, 200, "{summary_r}");
    assert_eq!(summary_r["calls"], 3);
    assert_eq!(summary_r["active_days"], 1);

    // timeseries 新形态:hour 粒度(G4③)
    let (status, series) = req(
        &state,
        "GET",
        "/api/v1/usage/timeseries?granularity=hour&tz_offset_minutes=0",
        &jwt,
        None,
    )
    .await;
    assert_eq!(status, 200, "{series}");
    assert_eq!(series["granularity"], "hour");
    let points = series["points"].as_array().unwrap();
    let nonzero = points.iter().find(|p| p["calls"].as_i64().unwrap_or(0) > 0);
    assert!(nonzero.is_some(), "当天小时桶应有数据");
    // datetime 形态
    assert!(nonzero.unwrap()["datetime"].is_string());
    // APOGEE D2.4:days=N 兼容形态物理退役(缺省 = 30 天窗 day 粒度零填充)
    let (status, legacy) = req(
        &state,
        "GET",
        "/api/v1/usage/timeseries?granularity=day&tz_offset_minutes=0",
        &jwt,
        None,
    )
    .await;
    assert_eq!(status, 200, "{legacy}");
    assert!(legacy.get("days").is_none(), "days 键零残留");
    let lp = legacy["points"].as_array().unwrap();
    assert_eq!(lp.len(), 30, "缺省 30 天空日补零");
    assert!(
        lp.last().unwrap()["success_count"].is_i64(),
        "点位含 success_count 列"
    );

    // tz 跨日归属(G4④):东八区"今天"与 UTC 不同时刻不崩、结构一致
    let (status, _) = req(
        &state,
        "GET",
        "/api/v1/usage/timeseries?granularity=hour&tz_offset_minutes=480",
        &jwt,
        None,
    )
    .await;
    assert_eq!(status, 200);

    // 用户隔离(G4⑤):bob 无数据
    let bob = hermes_router_gateway::db::users::register_auto(&pool, "bob", Some("bob@x.com"), "h")
        .await
        .unwrap();
    let bob_jwt = state.platform.jwt.issue_access(&bob.id, 0, 900).unwrap();
    let (status, daily) = req(&state, "GET", "/api/v1/usage/daily", &bob_jwt, None).await;
    assert_eq!(status, 200);
    assert_eq!(
        daily["points"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["calls"].as_i64().unwrap_or(0))
            .sum::<i64>(),
        0
    );

    // 管理端镜像:user_id 过滤 + 全局
    // (alice 是本库首注册用户 → is_admin=1;jwt 即管理员凭证)
    let (status, daily) = req(
        &state,
        "GET",
        &format!("/api/v1/admin/usage/daily?user_id={}", seed.user_id),
        &jwt,
        None,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(
        daily["points"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["calls"].as_i64().unwrap_or(0))
            .sum::<i64>(),
        3
    );
    let (status, summary) = req(
        &state,
        "GET",
        &format!(
            "/api/v1/admin/usage/summary?user_id={}&direction=consumed",
            seed.user_id
        ),
        &jwt,
        None,
    )
    .await;
    assert_eq!(status, 200);
    // GRANITE_V1 D1:张数出参退役,统计口径纯 token(调用数即可核归因)
    assert_eq!(summary["calls"], 3);
    assert!(
        summary.get("images").is_none(),
        "张数计量应已退役: {summary}"
    );
    // STRATUM_V1 D2(业主要求② + Q6):「不设日期」= 四路同界。
    // 旧形态 `daily`/`timeseries` 服务端偷偷补 30 天 ⇒ 清筛后台账全期而趋势仍是窗,
    // ZENITH D9「四路请求同界」在此断裂;本断言即该病灶的红测。
    let (status, ts) = req(
        &state,
        "GET",
        &format!("/api/v1/admin/usage/timeseries?user_id={}", seed.user_id),
        &jwt,
        None,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(
        ts["points"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["calls"].as_i64().unwrap_or(0))
            .sum::<i64>(),
        3,
        "趋势轨必须与日桶/汇总同界(无日期 ≠ 默认 30 天窗): {ts}"
    );
    let (status, logs) = req(
        &state,
        "GET",
        &format!("/api/v1/admin/usage/logs?user_id={}", seed.user_id),
        &jwt,
        None,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(logs["total"], 3, "明细轨同样全期: {logs}");
    // 非 admin(bob)→ 403
    let bob_jwt = state.platform.jwt.issue_access(&bob.id, 0, 900).unwrap();
    let (status, _) = req(&state, "GET", "/api/v1/admin/usage/daily", &bob_jwt, None).await;
    assert_eq!(status, 403);
}

// ─── §6.2 渠道凭据回看(管理员)────────────────────────────────────────────

#[tokio::test]
async fn channel_key_reveal_admin_only() {
    let (pool, _dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone());
    // alice 首注册即 admin
    let admin_jwt = state
        .platform
        .jwt
        .issue_access(&seed.user_id, 0, 900)
        .unwrap();

    // 渠道创建时带凭据
    let (status, ch) =retired_channel_create(&pool, json!({"name": "prov-1", "vendor":"custom","user_agent":"test-runner/1.0","vendor_config":{"protocols":["openai-completions"]}, "base_url": mock.base_url, "credentials": [{"api_key": "sk-upstream-secret-9f2"}]})).await;
    assert_eq!(status, 201, "{ch}");
    let ch = unw(&ch, "channel");
    let cid = ch["id"].as_i64().unwrap();
    assert_eq!(ch["credential_count"], 1);
    // 凭据列表取首条 id(RECTIFY_V1 §5.2:reveal 迁至凭据子资源)
    let (_, creds) = req(
        &state,
        "GET",
        &format!("/api/v1/admin/channels/{cid}/credentials"),
        &admin_jwt,
        None,
    )
    .await;
    let cred_id = creds["credentials"][0]["id"].as_i64().unwrap();
    assert_eq!(creds["credentials"][0]["key_hint"], "••••-9f2");

    // 管理员回看 = 创建值(G1②)
    let (status, body) = req(
        &state,
        "GET",
        &format!("/api/v1/admin/channels/{cid}/credentials/{cred_id}/reveal"),
        &admin_jwt,
        None,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["key"], "sk-upstream-secret-9f2");

    // 未配置凭据的渠道 → 409 credential_not_set
    let (status, ch2) =retired_channel_create(&pool, json!({"name": "prov-2", "vendor":"custom","user_agent":"test-runner/1.0","vendor_config":{"protocols":["openai-completions"]}})).await;
    assert_eq!(status, 201);
    let ch2 = unw(&ch2, "channel");
    let cid2 = ch2["id"].as_i64().unwrap();
    // 无凭据渠道:调用期 resolve 才产生 credential_not_set;列表为空集
    let (status, body) = req(
        &state,
        "GET",
        &format!("/api/v1/admin/channels/{cid2}/credentials"),
        &admin_jwt,
        None,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["credentials"].as_array().unwrap().len(), 0);

    // 非 admin → 403;不存在 → 404
    let plain =
        hermes_router_gateway::db::users::register_auto(&pool, "mallory", Some("m@x.com"), "h")
            .await
            .unwrap();
    let plain_jwt = state.platform.jwt.issue_access(&plain.id, 0, 900).unwrap();
    let (status, _) = req(
        &state,
        "GET",
        &format!("/api/v1/admin/channels/{cid}/credentials/{cred_id}/reveal"),
        &plain_jwt,
        None,
    )
    .await;
    assert_eq!(status, 403);
    let (status, _) = req(
        &state,
        "GET",
        &format!("/api/v1/admin/channels/9999/credentials/{cred_id}/reveal"),
        &admin_jwt,
        None,
    )
    .await;
    assert_eq!(status, 404);
}

/// VERTEX_V1 D1(不变量 V9)→ RADON_V1 D3:厂商能力面整体退役 ——
/// 驱动目录单源 = `GET /admin/provider-drivers`(manifest + capabilities +
/// catalog/oauth 声明;能力幽灵位无处可落)。
#[tokio::test]
async fn provider_drivers_catalog_only() {
    let (pool, _dir) = setup_db().await;
    let cfg = test_config(&pool_path(&_dir));
    let state = build_state(pool.clone(), cfg, String::new());
    let u = hermes_router_gateway::db::users::register_auto(&pool, "root", Some("root@x.com"), "h")
        .await
        .unwrap();
    let jwt = state.platform.jwt.issue_access(&u.id, 0, 900).unwrap();
    // RADON_V1 D3:驱动目录单源 = `/admin/provider-drivers`(manifest 全量)。
    let (status, body) = req(&state, "GET", "/api/v1/admin/provider-drivers", &jwt, None).await;
    assert_eq!(status, 200);
    let rows = body["drivers"].as_array().unwrap();
    assert!(!rows.is_empty());
    for d in rows {
        assert!(d["name"].is_string(), "{d}");
        assert!(
            d["protocols"].as_array().is_some_and(|p| !p.is_empty()),
            "{d}"
        );
        assert!(d["capabilities"].is_object(), "{d}");
    }
}
