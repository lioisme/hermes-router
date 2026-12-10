//! PORTAL_V3 集成测试(P5/P6/P7):自助订阅 / 密钥前缀与 JWT 结构判定 /
//! 发件邮箱池管理 / 保留用户名管理 / 计划三档价。

use axum::body::Body;
use axum::http::{Request, StatusCode};
use hermes_router_gateway::db::{mail_senders, users};
use hermes_router_gateway::{build_app, AppState};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use sqlx::SqlitePool;
use tower::ServiceExt;

mod common;
use common::{pool_path, setup_db, test_config, unw};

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

/// 管理员种子(空库首注册即 admin)+ 普通 JWT。
async fn seed_admin_and_user(state: &AppState, pool: &SqlitePool) -> (String, String) {
    let hash = "h".to_string();
    let admin = users::register_auto(pool, "root", Some("root@x.com"), &hash)
        .await
        .unwrap();
    sqlx::query("UPDATE users SET is_admin = 1, admin_role = 'super_admin' WHERE id = ?")
        .bind(&admin.id)
        .execute(pool)
        .await
        .unwrap();
    let user = users::register_auto(pool, "alice", Some("alice@x.com"), &hash)
        .await
        .unwrap();
    let admin_token = state.platform.jwt.issue_access(&admin.id, 0, 900).unwrap();
    let user_token = state.platform.jwt.issue_access(&user.id, 0, 900).unwrap();
    (admin_token, user_token)
}

// ─── P5:用户侧计划目录与自助订阅 ────────────────────────────────────────────

#[tokio::test]
async fn api_key_uses_runtime_prefix_and_legacy_key_still_authenticates() {
    let (state, pool, _dir) = app().await;
    let (admin_token, user_token) = seed_admin_and_user(&state, &pool).await;
    // 默认前缀创建 → sk-…
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/keys",
        Some(&user_token),
        Some(json!({"name": "k1"})),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    let body = unw(&body, "key");
    let legacy_key = body["key"].as_str().unwrap().to_string();
    assert!(legacy_key.starts_with("sk-"), "{legacy_key}");
    let legacy_hash = hermes_router_platform::crypto::sha256_hex(legacy_key.as_bytes());

    // 管理端改前缀 rs → 新密钥 rs-…
    let (status, body) = req(
        &state,
        "PATCH",
        "/api/v1/admin/settings",
        Some(&admin_token),
        Some(json!({"api_key_prefix": "rs"})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["settings"]["api_key_prefix"], json!("rs"));
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/keys",
        Some(&user_token),
        Some(json!({"name": "k2"})),
    )
    .await;
    assert_eq!(status, 201);
    let body = unw(&body, "key");
    let new_key = body["key"].as_str().unwrap().to_string();
    assert!(new_key.starts_with("rs-"), "{new_key}");

    // 旧前缀密钥(哈希查表)仍可调用网关(零兼容)
    let (status, _) = req(&state, "GET", "/v1/models", Some(&legacy_key), None).await;
    assert_eq!(status, 200);
    // 新前缀密钥同样可调用
    let (status, _) = req(&state, "GET", "/v1/models", Some(&new_key), None).await;
    assert_eq!(status, 200);
    // /v1/keys 创建仍仅 JWT(sk 密钥拒收)
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/keys",
        Some(&legacy_key),
        Some(json!({"name": "x"})),
    )
    .await;
    assert_eq!(status, 401);
    assert_eq!(body["error"]["code"], json!("invalid_api_key"));
    let _ = legacy_hash;
}

/// CHROMA_V1 D4(业主要求④「Base URL 支持管理员添加、启用、停用」):线路是**实体**,
/// 不再是 `system_settings` 里的一个多行串。判据盯四端对等(V8/AP12 口径):
/// 形状校验(origin 形态,禁路径)→ 逐线启停 → 匿名面只含启用行 → 删除即消失。
#[tokio::test]
async fn ingress_lines_crud_and_anon_face_shows_enabled_only() {
    let (state, pool, _dir) = app().await;
    let (admin_token, _) = seed_admin_and_user(&state, &pool).await;

    // ① 形状:带路径 / 缺 scheme / 非 http(s) 一律 400 稳定码(与旧键同码,零新术语)
    for bad in ["a.example", "https://a.example/v1", "ftp://a.example"] {
        let (status, body) = req(
            &state,
            "POST",
            "/api/v1/admin/ingress-lines",
            Some(&admin_token),
            Some(json!({"origin": bad})),
        )
        .await;
        assert_eq!(status, 400, "bad={bad} → {body}");
        assert_eq!(
            body["error"]["code"],
            json!("invalid_ingress_line"),
            "bad={bad}"
        );
    }
    // 未登记 = 空清单(服务端**不**猜 origin:当前访问地址由前端自算置首)
    let (status, pubbody) = req(&state, "GET", "/api/v1/public/config", None, None).await;
    assert_eq!(status, 200, "{pubbody}");
    assert_eq!(pubbody["ingress_lines"], json!([]));

    // ② 登记:尾斜杠归一(与旧 `parse_ingress_lines` 同纪律),快照契约 `{line}`
    let (status, created) = req(
        &state,
        "POST",
        "/api/v1/admin/ingress-lines",
        Some(&admin_token),
        Some(json!({"origin": "https://a.example/", "note": "主入口"})),
    )
    .await;
    assert_eq!(status, 201, "{created}");
    let id = created["line"]["id"].as_i64().expect("行 id");
    assert_eq!(created["line"]["origin"], json!("https://a.example"));
    assert_eq!(created["line"]["is_enabled"], json!(true));
    let (_, pubbody) = req(&state, "GET", "/api/v1/public/config", None, None).await;
    // ZIRCONIUM_V1 D9:行对象化(origin + 展示名;未起名 = null)⇒ 用户面「多线可辨」
    assert_eq!(
        pubbody["ingress_lines"],
        json!([{ "origin": "https://a.example", "name": null }])
    );

    // ③ 重复 origin = 409(唯一性由 DB 约束保证,不是应用层「查了再插」)
    let (status, dup) = req(
        &state,
        "POST",
        "/api/v1/admin/ingress-lines",
        Some(&admin_token),
        Some(json!({"origin": "https://a.example"})),
    )
    .await;
    assert_eq!(status, 409, "{dup}");
    assert_eq!(dup["error"]["code"], json!("ingress_line_conflict"));

    // ④ 停用 = 行保留、匿名面消失(业主点名的「停用」语义;删除才是移除)
    let (status, off) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/ingress-lines/{id}"),
        Some(&admin_token),
        Some(json!({"is_enabled": false})),
    )
    .await;
    assert_eq!(status, 200, "{off}");
    assert_eq!(off["line"]["is_enabled"], json!(false));
    let (_, pubbody) = req(&state, "GET", "/api/v1/public/config", None, None).await;
    assert_eq!(
        pubbody["ingress_lines"],
        json!([]),
        "停用线路不得出现在匿名面"
    );
    let (status, listed) = req(
        &state,
        "GET",
        "/api/v1/admin/ingress-lines",
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(status, 200, "{listed}");
    assert_eq!(
        listed["lines"].as_array().map(Vec::len),
        Some(1),
        "管理面仍见停用行"
    );

    // ⑤ 重新启用即回归匿名面;删除后两面皆空
    let (_, on) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/ingress-lines/{id}"),
        Some(&admin_token),
        Some(json!({"is_enabled": true})),
    )
    .await;
    assert_eq!(on["line"]["is_enabled"], json!(true));
    let (_, pubbody) = req(&state, "GET", "/api/v1/public/config", None, None).await;
    // ZIRCONIUM_V1 D9:行对象化(origin + 展示名;未起名 = null)⇒ 用户面「多线可辨」
    assert_eq!(
        pubbody["ingress_lines"],
        json!([{ "origin": "https://a.example", "name": null }])
    );

    let (status, _) = req(
        &state,
        "DELETE",
        &format!("/api/v1/admin/ingress-lines/{id}"),
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(status, 200);
    let (_, pubbody) = req(&state, "GET", "/api/v1/public/config", None, None).await;
    assert_eq!(pubbody["ingress_lines"], json!([]));
    // 再删 = 404(不存在与无权同码,与管理端其它面一致)
    let (status, _) = req(
        &state,
        "DELETE",
        &format!("/api/v1/admin/ingress-lines/{id}"),
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(status, 404);
}

/// PALLADIUM_V1 D2(业主要求②「线路是所有用户都可以看到的」)。
///
/// 业主报「目前只有管理员才能看到」。审计逐处 grep 的结论是:**读路径本就无角色闸**
/// (`/public/config` 无条件派生 `enabled_origins()`,`ApiKeysPage` 零 `isAdmin` 引用),
/// 因此本用例不去「修一个不存在的 if」,而是把这条**跨角色等值**关系钉成行为判据 ——
/// 断裂的形态有两种,都会在此现形:① 后端真的按角色裁剪线路面;② 呈现层的在位判据
/// 挂到了别的面(旧形态挂在协议腿清单上,腿缺失即整卡消失,见 `api-keys-ingress.spec.ts`
/// 的 `lines-survive-silent-legs`)。判据按**同一次装配**取两身份,零时序侥幸。
///
/// 同时钉住「权限面未被扩权」:非管理员读**匿名面**得全量启用线路,但管理面
/// (`/admin/ingress-lines`,含停用行与备注)对非管理员仍 403。
/// CHROMIUM_V1 D5(第三十一次业主后令 R4「对外接入地址支持排序,并支持名称、
/// Base URL 和备注」):057 两列的四端对等 —— 名称随快照落库、新行追加到尾
/// (缺省 Base URL 不被挤掉)、全量重排改写匿名面序、越集/重复一律 400。
#[tokio::test]
async fn ingress_lines_carry_name_and_full_permutation_ordering() {
    let (state, pool, _dir) = app().await;
    let (admin_token, _) = seed_admin_and_user(&state, &pool).await;

    // ① 名称长度闸:65 字符(上限 64)→ 400 稳定码,与 origin 形状码分开
    let long_name = "n".repeat(65);
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/ingress-lines",
        Some(&admin_token),
        Some(json!({"origin": "https://too-long.example", "name": long_name})),
    )
    .await;
    assert_eq!(status, 400, "{body}");
    assert_eq!(body["error"]["code"], json!("invalid_ingress_line_name"));

    // ② 登记三条:带名 / 不带名(空名是合法终态,呈现层回落 origin)
    let mut ids: Vec<i64> = Vec::new();
    for (origin, name) in [
        ("https://one.example", json!("主入口")),
        ("https://two.example", json!("")),
        ("https://three.example", json!("镜像")),
    ] {
        let (status, created) = req(
            &state,
            "POST",
            "/api/v1/admin/ingress-lines",
            Some(&admin_token),
            Some(json!({ "origin": origin, "name": name })),
        )
        .await;
        assert_eq!(status, 201, "{created}");
        ids.push(created["line"]["id"].as_i64().expect("行 id"));
        // 新行追加到尾:position 随登记序递增 ⇒ 首条仍是缺省 Base URL
        assert_eq!(
            created["line"]["position"].as_i64().expect("position"),
            ids.len() as i64,
            "新行必须追加到尾,不得挤掉缺省 Base URL"
        );
    }
    assert_eq!(
        name_of_line(&state, &admin_token, ids[0]).await,
        json!("主入口")
    );
    assert_eq!(name_of_line(&state, &admin_token, ids[1]).await, json!(""));

    // ③ 全量重排(倒序):序写入事务化,匿名面随之改变
    let reversed: Vec<i64> = ids.iter().rev().copied().collect();
    let (status, body) = req(
        &state,
        "PATCH",
        "/api/v1/admin/ingress-lines/order",
        Some(&admin_token),
        Some(json!({ "ids": reversed })),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let listed: Vec<i64> = body["lines"]
        .as_array()
        .expect("lines")
        .iter()
        .map(|l| l["id"].as_i64().expect("id"))
        .collect();
    assert_eq!(listed, reversed, "返回序 = 新序");
    let (_, pubbody) = req(&state, "GET", "/api/v1/public/config", None, None).await;
    // ZIRCONIUM_V1 D9:行对象化(origin + 展示名;空名归一 null)
    assert_eq!(
        pubbody["ingress_lines"],
        json!([
            { "origin": "https://three.example", "name": "镜像" },
            { "origin": "https://two.example", "name": null },
            { "origin": "https://one.example", "name": "主入口" }
        ]),
        "匿名面序必须跟随后台排序(用户面次序即此)"
    );

    // ④ 非全集 / 含重复 → 400,且**一条不改**(顺序保持)
    for bad in [json!(reversed[..2]), json!([ids[0], ids[0]])] {
        let (status, body) = req(
            &state,
            "PATCH",
            "/api/v1/admin/ingress-lines/order",
            Some(&admin_token),
            Some(json!({ "ids": bad })),
        )
        .await;
        assert_eq!(status, 400, "{bad} → {body}");
        assert_eq!(body["error"]["code"], json!("invalid_ingress_line_order"));
    }
    let (status, listed) = req(
        &state,
        "GET",
        "/api/v1/admin/ingress-lines",
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(status, 200, "{listed}");
    let after: Vec<i64> = listed["lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["id"].as_i64().unwrap())
        .collect();
    assert_eq!(after, reversed, "被拒绝的重排不得留下半排状态");
}

/// 读单行 `name`(快照契约内字段;避免在测试里手搓 SQL)。
async fn name_of_line(state: &AppState, token: &str, id: i64) -> serde_json::Value {
    let (status, body) = req(
        state,
        "GET",
        "/api/v1/admin/ingress-lines",
        Some(token),
        None,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    body["lines"]
        .as_array()
        .expect("lines")
        .iter()
        .find(|l| l["id"].as_i64() == Some(id))
        .map(|l| l["name"].clone())
        .expect("行必须在清单里")
}

#[tokio::test]
async fn ingress_lines_are_identical_for_anonymous_and_non_admin_users() {
    let (state, pool, _dir) = app().await;
    let (admin_token, user_token) = seed_admin_and_user(&state, &pool).await;

    // 登记两条启用线路 + 一条停用线路(停用行必须对两身份都消失)
    let mut expected = Vec::<serde_json::Value>::new();
    for origin in ["https://one.example", "https://two.example"] {
        let (status, body) = req(
            &state,
            "POST",
            "/api/v1/admin/ingress-lines",
            Some(&admin_token),
            Some(json!({ "origin": origin })),
        )
        .await;
        assert_eq!(status, 201, "{origin} → {body}");
        expected.push(json!({ "origin": origin, "name": null }));
    }
    let (status, off) = req(
        &state,
        "POST",
        "/api/v1/admin/ingress-lines",
        Some(&admin_token),
        Some(json!({ "origin": "https://off.example" })),
    )
    .await;
    assert_eq!(status, 201, "{off}");
    let off_id = off["line"]["id"].as_i64().expect("行 id");
    let (status, disabled) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/ingress-lines/{off_id}"),
        Some(&admin_token),
        Some(json!({ "is_enabled": false })),
    )
    .await;
    assert_eq!(status, 200, "{disabled}");

    // ① 匿名与**非管理员**用户读同一面 ⇒ 数组必须逐元素等值(登记序 = 展示序)
    let (status, anon) = req(&state, "GET", "/api/v1/public/config", None, None).await;
    assert_eq!(status, 200, "{anon}");
    let (status, as_user) = req(
        &state,
        "GET",
        "/api/v1/public/config",
        Some(&user_token),
        None,
    )
    .await;
    assert_eq!(status, 200, "{as_user}");
    assert_eq!(
        anon["ingress_lines"],
        json!(expected),
        "匿名面线路不全(业主所报症状的后端侧形态)"
    );
    assert_eq!(
        as_user["ingress_lines"],
        json!(expected),
        "非管理员用户看到的线路必须与匿名/管理员完全一致"
    );
    assert_eq!(
        anon["ingress_lines"], as_user["ingress_lines"],
        "同一请求两身份不得给出不同线路集"
    );

    // ② 停用即从两身份同时消失(不是「管理员还能看见」)
    let (_, anon2) = req(&state, "GET", "/api/v1/public/config", None, None).await;
    let (_, user2) = req(
        &state,
        "GET",
        "/api/v1/public/config",
        Some(&user_token),
        None,
    )
    .await;
    assert_eq!(
        anon2["ingress_lines"], user2["ingress_lines"],
        "启停翻转期两身份不得分叉"
    );
    assert!(
        !user2["ingress_lines"]
            .as_array()
            .map(|a| a.iter().any(|v| v.as_str() == Some("https://off.example")))
            .unwrap_or(false),
        "停用线路泄漏到用户面"
    );

    // ③ 扩权护栏:管理面(停用行 + 备注)仍仅管理员可达
    let (status, _) = req(
        &state,
        "GET",
        "/api/v1/admin/ingress-lines",
        Some(&user_token),
        None,
    )
    .await;
    assert_eq!(status, 403, "非管理员不得读管理面线路清单");
    let (status, _) = req(
        &state,
        "POST",
        "/api/v1/admin/ingress-lines",
        Some(&user_token),
        Some(json!({ "origin": "https://evil.example" })),
    )
    .await;
    assert_eq!(status, 403, "非管理员不得登记线路");
}

#[tokio::test]
async fn settings_api_key_prefix_validation() {
    let (state, pool, _dir) = app().await;
    let (admin_token, _) = seed_admin_and_user(&state, &pool).await;
    for bad in ["SK", "1abc", "toolongprefix", "", "sk_1"] {
        let (status, body) = req(
            &state,
            "PATCH",
            "/api/v1/admin/settings",
            Some(&admin_token),
            Some(json!({"api_key_prefix": bad})),
        )
        .await;
        assert_eq!(status, 400, "bad={bad}");
        assert_eq!(
            body["error"]["code"],
            json!("invalid_api_key_prefix"),
            "bad={bad}"
        );
    }
    // 合法值生效 + GET 回显
    let (status, _) = req(
        &state,
        "PATCH",
        "/api/v1/admin/settings",
        Some(&admin_token),
        Some(json!({"api_key_prefix": "rs"})),
    )
    .await;
    assert_eq!(status, 200);
    let (status, body) = req(
        &state,
        "GET",
        "/api/v1/admin/settings",
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["settings"]["api_key_prefix"], json!("rs"));
    let _ = pool;
}

// ─── P7:发件邮箱池与保留用户名管理 ─────────────────────────────────────────

#[tokio::test]
async fn mail_senders_crud_masking_and_hot_reload() {
    let (state, pool, _dir) = app().await;
    let (admin_token, _) = seed_admin_and_user(&state, &pool).await;
    // 创建:password 必填
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/mail-senders",
        Some(&admin_token),
        Some(json!({
            "label": "primary", "host": "smtp.mail.me.com", "port": 587,
            "username": "u@icloud.com", "password": "app-pass-123456",
            "from_address": "u@icloud.com", "tls": "starttls"
        })),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    let body = unw(&body, "sender");
    let sender_id = body["id"].as_i64().unwrap();
    // 回显无 password 字段
    assert!(body.get("password").is_none());
    assert!(body.get("password_cipher").is_none());
    // 密码已加密入库(非明文 BLOB)
    let (cipher,): (Vec<u8>,) =
        sqlx::query_as("SELECT password_cipher FROM mail_senders WHERE id=?")
            .bind(sender_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_ne!(cipher, b"app-pass-123456");
    // 缺 password → 400
    let (status, _) = req(
        &state,
        "POST",
        "/api/v1/admin/mail-senders",
        Some(&admin_token),
        Some(json!({
            "label": "x", "host": "h", "username": "u", "from_address": "f@x"
        })),
    )
    .await;
    assert_eq!(status, 400);
    // 编辑留空密码 → 保留原密文(可解密验证)
    let (status, _) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/mail-senders/{sender_id}"),
        Some(&admin_token),
        Some(
            json!({"label": "primary-2", "host": "smtp.mail.me.com", "port": 465,
                     "username": "u@icloud.com", "from_address": "u@icloud.com", "tls": "tls"}),
        ),
    )
    .await;
    assert_eq!(status, 200);
    let acc = {
        let row = mail_senders::get(&pool, sender_id).await.unwrap().unwrap();
        mail_senders::row_to_account(&row, &state.platform.config.channel_secret).unwrap()
    };
    assert_eq!(acc.password, "app-pass-123456");
    assert_eq!(acc.tls, hermes_router_mailer::SenderTls::Tls);
    assert_eq!(acc.label, "primary-2");
    // 热重建:reload_sender_pool 装载 1 个启用账号
    let report = state.reload_sender_pool().await.unwrap();
    assert_eq!(report.loaded, 1);
    assert_eq!(report.decrypt_skipped, 0);
    // 停用后重载 → 0
    let (status, _) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/mail-senders/{sender_id}"),
        Some(&admin_token),
        Some(
            json!({"label": "primary-2", "host": "smtp.mail.me.com", "username": "u@icloud.com",
                     "from_address": "u@icloud.com", "is_enabled": false}),
        ),
    )
    .await;
    assert_eq!(status, 200);
    let report = state.reload_sender_pool().await.unwrap();
    assert_eq!(report.loaded, 0);
    // 删除
    let (status, _) = req(
        &state,
        "DELETE",
        &format!("/api/v1/admin/mail-senders/{sender_id}"),
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(status, 200);
    let (n,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM mail_senders")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(n, 0);
}

#[tokio::test]
async fn mail_sender_test_fail_closed_on_bad_config() {
    let (state, pool, _dir) = app().await;
    let (admin_token, _) = seed_admin_and_user(&state, &pool).await;
    // 错配(SMTP 指向不可达环回端口)→ 测试信 502 email_send_failed
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/mail-senders",
        Some(&admin_token),
        Some(json!({
            "label": "bad", "host": "127.0.0.1", "port": 1,
            "username": "u@x.com", "password": "app-pass-123456",
            "from_address": "u@x.com", "tls": "none"
        })),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    let body = unw(&body, "sender");
    let sender_id = body["id"].as_i64().unwrap();
    let (status, body) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/mail-senders/{sender_id}/test"),
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(status, 502);
    assert_eq!(body["error"]["code"], json!("email_send_failed"));
    let _ = pool;
}

#[tokio::test]
async fn reserved_groups_crud_and_register_blocked() {
    let (state, pool, _dir) = app().await;
    let (admin_token, _) = seed_admin_and_user(&state, &pool).await;
    // 内置五组已由迁移后种子播入(db_init → reserved::restore_builtin)
    let (status, body) = req(
        &state,
        "GET",
        "/api/v1/admin/reserved-groups",
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(status, 200);
    let groups = body["groups"].as_array().unwrap();
    assert!(groups.len() >= 5, "内置五组应存在");
    let total_names: usize = groups
        .iter()
        .map(|g| g["names"].as_array().unwrap().len())
        .sum();
    assert!(total_names >= 100, "内置目录 ≥100 名,实际 {total_names}");
    // 新建组 + 组内加名 + NOCASE 重复 409
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/reserved-groups",
        Some(&admin_token),
        Some(json!({"name": "合作伙伴"})),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    let gid = body["group"]["id"].as_i64().unwrap();
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/reserved-names",
        Some(&admin_token),
        Some(json!({"name": "operator", "group_id": gid, "reason": "测试"})),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/reserved-names",
        Some(&admin_token),
        Some(json!({"name": "OPERATOR", "group_id": gid})),
    )
    .await;
    assert_eq!(status, 409);
    assert_eq!(body["error"]["code"], json!("reserved_name_conflict"));
    // 删内置名 → 逐组 seed 幂等补回 1 个;restore 全局恢复零新增
    let (status, _) = req(
        &state,
        "DELETE",
        "/api/v1/admin/reserved-names/demo",
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(status, 200);
    let placeholder_gid: i64 =
        sqlx::query_scalar("SELECT id FROM reserved_groups WHERE name = '公共占位与测试'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let (status, body) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/reserved-groups/{placeholder_gid}/seed"),
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["added"], json!(1));
    // iam 注册被内置保留名拦截(端到端:经 build_app 走 /auth/register)
    let resp = build_app(state.clone())
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/register")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({"username": "Support", "email": "s2@x.com", "password": "Passw0rd8"})
                        .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::CONFLICT);
    // 删名 + 改组名 + 删组
    let (status, _) = req(
        &state,
        "DELETE",
        "/api/v1/admin/reserved-names/operator",
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(status, 200);
    let (status, _) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/reserved-groups/{gid}"),
        Some(&admin_token),
        Some(json!({"name": "生态伙伴"})),
    )
    .await;
    assert_eq!(status, 200);
    let (status, _) = req(
        &state,
        "DELETE",
        &format!("/api/v1/admin/reserved-groups/{gid}"),
        Some(&admin_token),
        None,
    )
    .await;
    assert_eq!(status, 200);
}

// ─── P7:计划周期价(管理端;AURUM_V1 D5 动态周期)──────────────────────────
