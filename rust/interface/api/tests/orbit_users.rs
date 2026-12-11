//! ORBIT_V1 集成测试:用户硬删除与防护矩阵(P4/P5)。
//!
//! 覆盖:DELETE /admin/users/{id} 物理删除 + 级联(密钥/订阅/验证码消失,
//! call_logs 保留归因置空)/ 自我与初始管理员守卫 / 全写端点免疫 /
//! 批量 delete 升级物理删除(部分成功契约)。

use axum::body::Body;
use axum::http::{Request, StatusCode};
use hermes_router_gateway::db::{api_keys, users};
use hermes_router_gateway::{build_app, AppState};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use sqlx::SqlitePool;
use tower::ServiceExt;

mod common;
use common::{pool_path, setup_db, test_config};

const MASTER_SECRET: &str = "abababababababababababababababababababababababababababababababab";

async fn app() -> (AppState, SqlitePool, tempfile::TempDir) {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = AppState::new(pool.clone(), cfg, vec![]);
    let _ = build_app(state.clone());
    (state, pool, dir)
}

async fn req(
    state: &AppState,
    method: &str,
    uri: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(t) = token {
        builder = builder.header("authorization", format!("Bearer {t}"));
    }
    let resp = build_app(state.clone())
        .oneshot(
            builder
                .header("content-type", "application/json")
                .body(Body::from(body.map(|v| v.to_string()).unwrap_or_default()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let v = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, v)
}

/// 种子:首注册用户 = 初始管理员(register_auto 首行携带旗标);
/// 再建一名可操作管理员与一名普通用户(register_auto 第二行起旗标恒 0)。
async fn seed(state: &AppState, pool: &SqlitePool) -> (String, String, String) {
    let initial = users::register_auto(pool, "root", Some("root@x.com"), "h")
        .await
        .unwrap();
    assert_eq!(initial.is_initial_admin, 1);
    let admin2 = users::register_auto(pool, "admin2", Some("admin2@x.com"), "h")
        .await
        .unwrap();
    assert_eq!(admin2.is_initial_admin, 0);
    sqlx::query("UPDATE users SET is_admin = 1, admin_role = 'super_admin' WHERE id = ?")
        .bind(&admin2.id)
        .execute(pool)
        .await
        .unwrap();
    let plain = users::register_auto(pool, "alice", Some("alice@x.com"), "h")
        .await
        .unwrap();
    assert_eq!(plain.is_initial_admin, 0);
    let initial_token = state
        .platform
        .jwt
        .issue_access(&initial.id, 0, 900)
        .unwrap();
    let admin2_token = state.platform.jwt.issue_access(&admin2.id, 0, 900).unwrap();
    (initial_token, admin2_token, plain.id)
}

async fn count_users(pool: &SqlitePool, id: &str) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE id = ?")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// UNHEXTRIUM W6（令⑤）：有余额用户禁止物理删除 —— wallets/流水 CASCADE 会让
/// I-CONS 永久负漂移；必须 422 且引导先清算。
#[tokio::test]
async fn delete_user_rejects_nonzero_wallet_balance() {
    let (state, pool, _dir) = app().await;
    let (initial_token, _admin2, user_id) = seed(&state, &pool).await;
    sqlx::query("INSERT INTO wallets (user_id, balance_micros, updated_at) VALUES (?, 1000000, 0)")
        .bind(&user_id)
        .execute(&pool)
        .await
        .unwrap();
    let (st, body) = req(
        &state,
        "DELETE",
        &format!("/api/v1/admin/users/{user_id}"),
        Some(&initial_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"]["code"], json!("user_wallet_not_empty"));
    assert_eq!(count_users(&pool, &user_id).await, 1, "拒绝时不得删户");
}

/// RHENIUM_V1:账本 append-only 守卫在**删户级联**下放行 —— 父行先删,账本随
/// 账号生命周期回收;裸删 `wallet_transactions` 仍被守卫拒绝(见 commerce 单测)。
#[tokio::test]
async fn delete_user_cascades_through_wallet_ledger_guard() {
    let (state, pool, _dir) = app().await;
    let (initial_token, _admin2, user_id) = seed(&state, &pool).await;
    sqlx::query("INSERT INTO wallets (user_id, balance_micros, updated_at) VALUES (?, 0, 0)")
        .bind(&user_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO wallet_transactions (user_id, kind, amount_micros, balance_after, created_at, memo) \
         VALUES (?, 'topup', 3000000, 3000000, 0, 'seed'), \
                (?, 'usage', -3000000, 0, 0, 'seed')",
    )
    .bind(&user_id)
    .bind(&user_id)
    .execute(&pool)
    .await
    .unwrap();

    let (st, body) = req(
        &state,
        "DELETE",
        &format!("/api/v1/admin/users/{user_id}"),
        Some(&initial_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let left: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM wallet_transactions WHERE user_id = ?")
            .bind(&user_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(left, 0, "父行删除后账本随级联回收");
}

/// 物理删除:users/api_keys/subscriptions/email_verifications 消失,
/// call_logs 行保留且归因置空(用量零丢失);旧令牌 401。
#[tokio::test]
async fn delete_user_physical_cascade_and_logs_retained() {
    let (state, pool, _dir) = app().await;
    let (initial_token, _admin2, user_id) = seed(&state, &pool).await;

    // 关联资产:密钥 + 订阅 + 验证码 + 调用日志
    api_keys::create(
        &pool,
        api_keys::NewApiKey {
            user_id: &user_id,
            name: "k1",
            key_prefix: "sk",
            key_suffix: "abcd",
            key_hash: "hash-1",
            full_key: "sk-hermes-router-abcd",
            master_secret: MASTER_SECRET,
            now: hermes_router_gateway::db::now_epoch(),
        },
    )
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO email_verifications (user_id, token_hash, purpose, target, expires_at, created_at) \
         VALUES (?, 'th', 'register', 'a@x.com', 4070908800, 1767225600)",
    )
    .bind(&user_id)
    .execute(&pool)
    .await
    .unwrap();
    // 调用日志行(直接 INSERT;user_id 归因可空列;GRANITE_V1:张数列退役)
    sqlx::query(
        "WITH wo121_fixture(f0,f1,f2,f3,f4,f5,f6,f7,f8,f9) AS (VALUES ('req-1', ?, 1, 1, 2, 0, 0, 1, 1, ?)) INSERT INTO call_logs (request_id,user_id,prompt_tokens,completion_tokens,total_tokens,cached_tokens,quote_micros,latency_ms,status,created_at,record_type,attempt_no,started_at,started_at_source,finished_at) SELECT f0,f1,f2,f3,f4,f5,f6,f7,f8,f9,'consumption',0,f9,'unknown',f9 FROM wo121_fixture",
    )
    .bind(&user_id)
    .bind(hermes_router_gateway::db::now_epoch())
    .execute(&pool)
    .await
    .unwrap();

    // 初始管理员执行删除(操作者可以是初始管理员自己,目标不能是)
    let (st, body) = req(
        &state,
        "DELETE",
        &format!("/api/v1/admin/users/{user_id}"),
        Some(&initial_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(body["ok"], true);

    assert_eq!(count_users(&pool, &user_id).await, 0);
    let keys: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM api_keys WHERE user_id = ?")
        .bind(&user_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(keys, 0, "api_keys CASCADE");
    let codes: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM email_verifications WHERE user_id = ?")
            .bind(&user_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(codes, 0, "email_verifications CASCADE");
    // call_logs 保留 + 归因置空
    let (logs, attributed): (i64, i64) =
        sqlx::query_as("SELECT COUNT(*), SUM(user_id IS NOT NULL) FROM call_logs")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(logs, 1, "调用日志行零丢失");
    assert_eq!(attributed, 0, "归因置空");

    // 已删用户旧令牌 → 401(auth 回查用户缺失)
    let (st, _) = req(
        &state,
        "GET",
        "/api/v1/usage/summary",
        Some(&state.platform.jwt.issue_access(&user_id, 0, 900).unwrap()),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
}

/// 防护矩阵:自我删除 400 cannot_delete_self;初始管理员对任何操作者免疫;
/// 其他管理员可被删除。
#[tokio::test]
async fn delete_user_guards_self_and_initial_admin() {
    let (state, pool, _dir) = app().await;
    let (initial_token, admin2_token, plain_id) = seed(&state, &pool).await;
    let (initial_id, admin2_id) = {
        let (id1, id2): (String, String) =
            sqlx::query_as("SELECT id, (SELECT id FROM users WHERE username='admin2') FROM users WHERE username='root'")
                .fetch_one(&pool)
                .await
                .unwrap();
        (id1, id2)
    };

    // 自我删除(初始管理员操作者)→ cannot_delete_self
    let (st, body) = req(
        &state,
        "DELETE",
        &format!("/api/v1/admin/users/{admin2_id}"),
        Some(&admin2_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], json!("cannot_delete_self"));

    // 初始管理员被其他管理员删除 → cannot_modify_initial_admin
    let (st, body) = req(
        &state,
        "DELETE",
        &format!("/api/v1/admin/users/{initial_id}"),
        Some(&admin2_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], json!("cannot_modify_initial_admin"));
    // 初始管理员删除自己 → 同码(守卫并存,初始管理员优先)
    let (st, body) = req(
        &state,
        "DELETE",
        &format!("/api/v1/admin/users/{initial_id}"),
        Some(&initial_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"]["code"], json!("cannot_modify_initial_admin"));

    // 其他管理员可被(初始管理员)物理删除
    let (st, _) = req(
        &state,
        "DELETE",
        &format!("/api/v1/admin/users/{admin2_id}"),
        Some(&initial_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(count_users(&pool, &admin2_id).await, 0);

    // 普通用户可被删除(用 admin2 令牌已失效?admin2 已删 → 401;改用初始管理员)
    let (st, _) = req(
        &state,
        "DELETE",
        &format!("/api/v1/admin/users/{plain_id}"),
        Some(&initial_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(count_users(&pool, &plain_id).await, 0);
}

/// 初始管理员对管理端全部单实体写免疫:status/资料/重密/吊销会话。
#[tokio::test]
async fn initial_admin_admin_surface_fully_locked() {
    let (state, pool, _dir) = app().await;
    let (initial_token, admin2_token, _plain_id) = seed(&state, &pool).await;
    let (initial_id,): (String,) = sqlx::query_as("SELECT id FROM users WHERE username='root'")
        .fetch_one(&pool)
        .await
        .unwrap();

    let cases: [(&str, String, Option<Value>, &str); 4] = [
        (
            "PATCH",
            format!("/api/v1/admin/users/{initial_id}/status"),
            Some(json!({"is_active": false})),
            "cannot_modify_initial_admin",
        ),
        (
            "PATCH",
            format!("/api/v1/admin/users/{initial_id}"),
            Some(json!({"username": "renamed"})),
            "cannot_modify_initial_admin",
        ),
        (
            "PATCH",
            format!("/api/v1/admin/users/{initial_id}/password"),
            Some(json!({"password": "NewPassw0rd8"})),
            "cannot_modify_initial_admin",
        ),
        (
            "POST",
            format!("/api/v1/admin/users/{initial_id}/revoke-sessions"),
            None,
            "cannot_modify_initial_admin",
        ),
    ];
    for (method, uri, payload, code) in cases {
        // 操作者 = 其他管理员
        let (st, resp) = req(&state, method, &uri, Some(&admin2_token), payload.clone()).await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{method} {uri}: {resp}");
        assert_eq!(resp["error"]["code"], json!(code));
        // 操作者 = 初始管理员自身(不被自己操作)
        let (st, resp) = req(&state, method, &uri, Some(&initial_token), payload).await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{method} {uri}: {resp}");
        assert_eq!(resp["error"]["code"], json!(code));
    }
    // 数据未动
    let (active,): (i64,) = sqlx::query_as("SELECT is_active FROM users WHERE id = ?")
        .bind(&initial_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(active, 1);
}

/// 状态端点:其他管理员可被停用(矩阵放开);停用即时 401。
#[tokio::test]
async fn user_status_guard_matrix() {
    let (state, pool, _dir) = app().await;
    let (initial_token, _admin2_token, _plain_id) = seed(&state, &pool).await;
    let (admin2_id,): (String,) = sqlx::query_as("SELECT id FROM users WHERE username='admin2'")
        .fetch_one(&pool)
        .await
        .unwrap();

    // 初始管理员停用 admin2 → 200 快照
    let (st, body) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/users/{admin2_id}/status"),
        Some(&initial_token),
        Some(json!({"is_active": false})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(body["user"]["is_active"], false);
    assert_eq!(body["user"]["is_initial_admin"], false);

    // 停用后旧令牌全 API 401
    let admin2_token = state.platform.jwt.issue_access(&admin2_id, 0, 900).unwrap();
    let (st, _) = req(
        &state,
        "GET",
        "/api/v1/admin/users",
        Some(&admin2_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);

    // 非初始管理员的自我操作 → 自我守卫(cannot_modify_self_status;
    // 与初始管理员守卫区分,验证两条规则独立成立)
    let admin3 = users::register_auto(&pool, "admin3", Some("admin3@x.com"), "h")
        .await
        .unwrap();
    sqlx::query("UPDATE users SET is_admin = 1, admin_role = 'super_admin' WHERE id = ?")
        .bind(&admin3.id)
        .execute(&pool)
        .await
        .unwrap();
    let admin3_token = state.platform.jwt.issue_access(&admin3.id, 0, 900).unwrap();
    let (st, body) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/users/{}/status", admin3.id),
        Some(&admin3_token),
        Some(json!({"is_active": false})),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], json!("cannot_modify_self_status"));
}

/// 批量 delete 升级物理删除;守卫逐项生效(部分成功契约)。
#[tokio::test]
async fn batch_users_delete_upgraded_physical() {
    let (state, pool, _dir) = app().await;
    let (initial_token, _admin2_token, plain_id) = seed(&state, &pool).await;
    let (initial_id, admin2_id): (String, String) = sqlx::query_as(
        "SELECT (SELECT id FROM users WHERE username='root'), \
         (SELECT id FROM users WHERE username='admin2')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    let (st, body) = req(
        &state,
        "POST",
        "/api/v1/admin/users/batch",
        Some(&initial_token),
        Some(json!({
            "ids": [plain_id, initial_id, admin2_id],
            "op": "delete"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let results = body["results"].as_array().unwrap();
    assert_eq!(results.len(), 3);
    // 契约:ids 经排序去重,响应按排序序 —— 按 id 字段索引断言
    let by_id = |id: &str| {
        results
            .iter()
            .find(|r| r["id"] == json!(id))
            .unwrap_or_else(|| panic!("result missing for id {id}"))
            .clone()
    };
    let r_plain = by_id(&plain_id);
    assert_eq!(
        r_plain["ok"], true,
        "普通用户物理删除成功: {:?}",
        r_plain["error"]
    );
    let r_initial = by_id(&initial_id);
    assert_eq!(r_initial["ok"], false);
    assert_eq!(
        r_initial["error"],
        json!("cannot_modify_initial_admin"),
        "初始管理员逐项守卫"
    );
    let r_admin2 = by_id(&admin2_id);
    assert_eq!(
        r_admin2["ok"], true,
        "其他管理员可被初始管理员物理删除(矩阵)"
    );
    assert_eq!(count_users(&pool, &plain_id).await, 0);
    assert_eq!(count_users(&pool, &initial_id).await, 1);
    assert_eq!(count_users(&pool, &admin2_id).await, 0);
}

/// WO-111 G9-T1(令⑬):GET /admin/users/by-username/{username} —— username→user
/// 只读解析(用户信息页 `/id/{username}` 双轨的管理端数据源)。
/// 命中 = 出参与 `/admin/users/{id}` 逐键同形(同一拼装件 `user_detail_json`,
/// 零第二实现);查无此人 = 404 `admin_not_found`(与 E087 同码同体);
/// 非管理员 = 403(AdminContext 闸)。
#[tokio::test]
async fn get_user_by_username_resolves_detail_shape_and_guards() {
    let (state, pool, _dir) = app().await;
    let (initial_token, _admin2, plain_id) = seed(&state, &pool).await;

    // 命中:五组键同形(user / token_version / password_set / register_ip /
    // wallet+oauth_identities+key_count)。
    let (st, body) = req(
        &state,
        "GET",
        "/api/v1/admin/users/by-username/alice",
        Some(&initial_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(body["user"]["username"], json!("alice"));
    assert_eq!(body["user"]["id"], json!(plain_id));
    assert!(body["token_version"].is_i64(), "{body}");
    assert!(body["password_set"].is_boolean(), "{body}");
    assert!(
        body["register_ip"].is_null() || body["register_ip"].is_string(),
        "{body}"
    );
    assert!(
        body["wallet"]["balance"].is_i64() || body["wallet"]["balance"].is_f64(),
        "{body}"
    );
    assert!(body["oauth_identities"].is_array(), "{body}");
    assert!(body["key_count"].is_i64(), "{body}");

    // 查无此人:404,与 /admin/users/{id} 同码同体。
    let (st, body) = req(
        &state,
        "GET",
        "/api/v1/admin/users/by-username/ghost",
        Some(&initial_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(
        body["error"]["message"],
        json!("resource not found"),
        "{body}"
    );

    // 非管理员:403(AdminContext;/id/{username} 页面普通用户本人走会话快照,
    // 不需要该端点 —— 解析面仅管理域)。
    let plain_token = state.platform.jwt.issue_access(&plain_id, 0, 900).unwrap();
    let (st, body) = req(
        &state,
        "GET",
        "/api/v1/admin/users/by-username/alice",
        Some(&plain_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN, "{body}");
}

/// UNTRISEPTIUM_V1 令③:`GET /admin/users?oauth_provider=` 按第三方绑定筛选
/// (绑定账号独立列表页退役,筛选收敛到用户列表单源;仓储层 = EXISTS 半连接)。
#[tokio::test]
async fn users_list_filters_by_oauth_provider() {
    let (state, pool, _dir) = app().await;
    let (initial_token, _admin2_token, plain_id) = seed(&state, &pool).await;

    // alice 绑定 github;root/admin2 无绑定
    sqlx::query(
        "INSERT INTO user_oauth_identities \
         (user_id, provider, provider_account_id, provider_username) \
         VALUES (?, 'github', 'gh-1', 'octocat')",
    )
    .bind(&plain_id)
    .execute(&pool)
    .await
    .unwrap();

    // 命中:仅 alice
    let (st, body) = req(
        &state,
        "GET",
        "/api/v1/admin/users?oauth_provider=github",
        Some(&initial_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let names: Vec<&str> = body["users"]
        .as_array()
        .unwrap()
        .iter()
        .map(|u| u["user"]["username"].as_str().unwrap())
        .collect();
    assert_eq!(names, vec!["alice"], "{body}");
    assert_eq!(body["total"], 1, "{body}");

    // 未命中:空集(不是全量回落)
    let (st, body) = req(
        &state,
        "GET",
        "/api/v1/admin/users?oauth_provider=gitlab",
        Some(&initial_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(body["total"], 0, "{body}");
    assert_eq!(body["users"].as_array().unwrap().len(), 0, "{body}");

    // 无参数 = 全量(兼容回归)
    let (st, body) = req(
        &state,
        "GET",
        "/api/v1/admin/users",
        Some(&initial_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(body["total"], 3, "{body}");
}

/// 业主令⑮:用户列表按用户名 / 余额排序(asc/desc),过滤与分页总数不受排序影响;
/// 余额排序 tie-break = username COLLATE NOCASE, id(钱包缺行 = 0)。
#[tokio::test]
async fn users_list_sorts_by_username_and_balance() {
    let (state, pool, _dir) = app().await;
    let (initial_token, _admin2_token, _plain_id) = seed(&state, &pool).await;

    // 三个测试用户(大小写混合,余额各异);q=sort 过滤掉种子行
    let alpha = users::register_auto(&pool, "sortalpha", Some("sa@x.com"), "h")
        .await
        .unwrap();
    let beta = users::register_auto(&pool, "sortBeta", Some("sb@x.com"), "h")
        .await
        .unwrap();
    let gamma = users::register_auto(&pool, "sortGamma", Some("sg@x.com"), "h")
        .await
        .unwrap();
    for (id, micros) in [(&alpha.id, 5_000_000_i64), (&gamma.id, 10_000_000)] {
        sqlx::query("INSERT INTO wallets (user_id, balance_micros, updated_at) VALUES (?, ?, 0)")
            .bind(id)
            .bind(micros)
            .execute(&pool)
            .await
            .unwrap();
    }
    // Beta 无钱包行(惰性创建语义 ⇒ COALESCE 0)

    let names = |body: &Value| -> Vec<String> {
        body["users"]
            .as_array()
            .unwrap()
            .iter()
            .map(|u| u["user"]["username"].as_str().unwrap().to_string())
            .collect()
    };

    // username 排序:大小写不敏感(alpha < Beta < Gamma)
    for (order, expected) in [
        ("asc", vec!["sortalpha", "sortBeta", "sortGamma"]),
        ("desc", vec!["sortGamma", "sortBeta", "sortalpha"]),
    ] {
        let (st, body) = req(
            &state,
            "GET",
            &format!("/api/v1/admin/users?q=sort&sort=username&order={order}"),
            Some(&initial_token),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK, "{body}");
        assert_eq!(names(&body), expected, "{order}: {body}");
        assert_eq!(body["total"], 3, "{body}");
    }

    // balance 排序:0(Beta) < 5(Alpha) < 10(Gamma);缺行 = 0 的路径由 Beta 覆盖
    for (order, expected) in [
        ("asc", vec!["sortBeta", "sortalpha", "sortGamma"]),
        ("desc", vec!["sortGamma", "sortalpha", "sortBeta"]),
    ] {
        let (st, body) = req(
            &state,
            "GET",
            &format!("/api/v1/admin/users?q=sort&sort=balance&order={order}"),
            Some(&initial_token),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK, "{body}");
        assert_eq!(names(&body), expected, "{order}: {body}");
        assert_eq!(body["total"], 3, "{body}");
    }

    // 分页:排序下的 total 不变、页窗正确(balance asc 第 2 页 = Gamma)
    let (st, body) = req(
        &state,
        "GET",
        "/api/v1/admin/users?q=sort&sort=balance&order=asc&page=2&page_size=2",
        Some(&initial_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(names(&body), vec!["sortGamma"], "{body}");
    assert_eq!(body["total"], json!(3), "{body}");
    assert_eq!(body["page"], json!(2), "{body}");

    // 过滤与排序并存:status 生效
    users::set_active(&pool, &beta.id, false).await.unwrap();
    let (st, body) = req(
        &state,
        "GET",
        "/api/v1/admin/users?q=sort&status=active&sort=balance&order=asc",
        Some(&initial_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(names(&body), vec!["sortalpha", "sortGamma"], "{body}");
    assert_eq!(body["total"], 2, "{body}");

    // 过滤与排序并存:oauth_provider 生效(Alpha 绑定 github)
    sqlx::query(
        "INSERT INTO user_oauth_identities \
         (user_id, provider, provider_account_id, provider_username) \
         VALUES (?, 'github', 'gh-sort', 'octocat')",
    )
    .bind(&alpha.id)
    .execute(&pool)
    .await
    .unwrap();
    let (st, body) = req(
        &state,
        "GET",
        "/api/v1/admin/users?q=sort&oauth_provider=github&sort=balance&order=desc",
        Some(&initial_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(names(&body), vec!["sortalpha"], "{body}");
    assert_eq!(body["total"], 1, "{body}");

    // 非法 sort/order:400 稳定码(排序参数进闭集校验,不落到 SQL)
    for uri in [
        "/api/v1/admin/users?sort=id",
        "/api/v1/admin/users?order=sideways",
    ] {
        let (st, body) = req(&state, "GET", uri, Some(&initial_token), None).await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{uri}: {body}");
        assert_eq!(body["error"]["code"], json!("invalid_request"), "{body}");
    }
}

/// 业主令 2026-12-11 第二批：凭证仅对提供商实例负责 —— 用户删除不再被
/// submitter FK 阻塞；其 private 凭证退役，public 凭证保留（submitter 置空）。
#[tokio::test]
async fn delete_user_retires_private_credentials_without_fk_block() {
    let (state, pool, _dir) = app().await;
    let (initial_token, _admin2, user_id) = seed(&state, &pool).await;
    let now = hermes_router_gateway::db::now_epoch();

    let ch: i64 = sqlx::query_scalar(
        "INSERT INTO channels (slug, user_agent, is_active) VALUES ('del-ch', '', 1) RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let inst: i64 = sqlx::query_scalar(
        "INSERT INTO provider_instances \
         (slug, display_name, driver_name, channel_id, config, is_public, created_at, updated_at, instance_uid, tls_verify) \
         VALUES ('del-inst', 'Del', 'custom', ?, '{}', 1, ?, ?, 'pi_del', 1) RETURNING id",
    )
    .bind(ch)
    .bind(now)
    .bind(now)
    .fetch_one(&pool)
    .await
    .unwrap();
    let cc: i64 = sqlx::query_scalar(
        "INSERT INTO channel_credentials (channel_id, label, key_cipher, key_hint) \
         VALUES (?, 'private', X'00', '••••') RETURNING id",
    )
    .bind(ch)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO provider_credentials \
         (instance_id, channel_credential_id, submitter_user_id, auth_method, visibility, \
          created_at, updated_at, credential_uid) \
         VALUES (?, ?, ?, 'api_key', 'private', ?, ?, 'crd_del')",
    )
    .bind(inst)
    .bind(cc)
    .bind(&user_id)
    .bind(now)
    .bind(now)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO provider_credential_health (credential_id, state, reason, updated_at) \
         VALUES (?, 'active', '', ?)",
    )
    .bind(cc)
    .bind(now)
    .execute(&pool)
    .await
    .unwrap();

    let (st, body) = req(
        &state,
        "DELETE",
        &format!("/api/v1/admin/users/{user_id}"),
        Some(&initial_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");

    let (submitter, active): (Option<String>, i64) = sqlx::query_as(
        "SELECT pc.submitter_user_id, cc.is_active FROM provider_credentials pc \
         JOIN channel_credentials cc ON cc.id = pc.channel_credential_id \
         WHERE pc.credential_uid = 'crd_del'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(submitter.is_none(), "submitter 必须 SET NULL");
    assert_eq!(active, 0, "private 凭证必须退役");
    let health: String =
        sqlx::query_scalar("SELECT state FROM provider_credential_health WHERE credential_id = ?")
            .bind(cc)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(health, "retired");
}
