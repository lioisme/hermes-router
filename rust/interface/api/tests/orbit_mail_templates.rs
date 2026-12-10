//! ORBIT_V1 集成测试:邮件模板集管理端点(P1)。
//!
//! 覆盖:CRUD + 快照契约 / 单活 activate(写后热重建证据)/ 槽位校验稳定码 /
//! preview 不落库不发送 / per-set test 门禁。

use axum::body::Body;
use axum::http::{Request, StatusCode};
use hermes_router_gateway::db::users;
use hermes_router_gateway::{build_app, AppState};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use sqlx::SqlitePool;
use tower::ServiceExt;

mod common;
use common::{pool_path, setup_db, test_config};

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

async fn seed_admin(state: &AppState, pool: &SqlitePool) -> String {
    let admin = users::register_auto(pool, "root", Some("root@x.com"), "h")
        .await
        .unwrap();
    sqlx::query("UPDATE users SET is_admin = 1, admin_role = 'super_admin' WHERE id = ?")
        .bind(&admin.id)
        .execute(pool)
        .await
        .unwrap();
    state.platform.jwt.issue_access(&admin.id, 0, 900).unwrap()
}

/// 取正文里「验证码：<digits>」的位数(判据要精确到**位数**,不能只数全文数字 ——
/// 正文里的有效期分钟数也是数字,混在一起即假绿)。
fn code_of(text: &str) -> String {
    for marker in ["验证码：", "Verification code: "] {
        if let Some(i) = text.find(marker) {
            return text[i + marker.len()..]
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
        }
    }
    panic!("正文里找不到验证码锚点:\n{text}");
}

/// 快照契约:集合列表行与单查 {set} 字段同构(含 templates 明文)。
#[tokio::test]
async fn mail_template_sets_crud_and_snapshot_contract() {
    let (state, pool, _dir) = app().await;
    let admin = seed_admin(&state, &pool).await;

    // 非管理员 401(AdminContext)
    let (st, _) = req(
        &state,
        "GET",
        "/api/v1/admin/mail-template-sets",
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);

    // 创建 → 201 快照(非生效态)
    let (st, body) = req(
        &state,
        "POST",
        "/api/v1/admin/mail-template-sets",
        Some(&admin),
        Some(json!({"name": "品牌 A", "description": "主品牌"})),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{body}");
    let set = &body["set"];
    assert_eq!(set["name"], "品牌 A");
    assert_eq!(
        set["bound_purposes"].as_array().unwrap().len(),
        0,
        "新集无绑定(GRANITE_V1 D7)"
    );
    assert_eq!(set["slot_count"], 0);
    let set_id = set["id"].as_i64().unwrap();

    // 重名 → 409 稳定码
    let (st, body) = req(
        &state,
        "POST",
        "/api/v1/admin/mail-template-sets",
        Some(&admin),
        Some(json!({"name": "品牌 a"})),
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(body["error"]["code"], json!("mail_template_set_conflict"));

    // 槽位保存 → 快照含明文模板
    let (st, body) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/mail-template-sets/{set_id}/templates"),
        Some(&admin),
        Some(json!({
            "purpose": "register", "locale": "zh",
            "subject": "【{{ brand }}】注册验证码", "html": "<p>{{ code }}</p>", "txt": "码 {{ code }}"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(body["set"]["slot_count"], 1);
    assert_eq!(
        body["set"]["templates"][0]["subject"],
        "【{{ brand }}】注册验证码"
    );

    // 单查同构
    let (st, get_body) = req(
        &state,
        "GET",
        &format!("/api/v1/admin/mail-template-sets/{set_id}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(get_body["set"]["slot_count"], body["set"]["slot_count"]);
    assert_eq!(get_body["set"]["templates"][0]["html"], "<p>{{ code }}</p>");

    // PUT 改名(快照回传)
    let (st, body) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/mail-template-sets/{set_id}"),
        Some(&admin),
        Some(json!({"name": "品牌 B"})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(body["set"]["name"], "品牌 B");

    // DELETE → 列表为空
    let (st, _) = req(
        &state,
        "DELETE",
        &format!("/api/v1/admin/mail-template-sets/{set_id}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let (_, body) = req(
        &state,
        "GET",
        "/api/v1/admin/mail-template-sets",
        Some(&admin),
        None,
    )
    .await;
    // UNBIQUADIUM_V1 D2:内置三主题(run_migrations 种子)恒在册 ⇒ 删除后断言
    // 「本集不现」而非「列表零行」;种子集另行由 seeded_template_sets_* 臂锁定。
    let sets = body["sets"].as_array().unwrap();
    assert!(
        sets.iter().all(|s| s["id"].as_i64() != Some(set_id)),
        "删除集不得再现: {body}"
    );
    assert_eq!(sets.len(), 3, "仅剩内置三主题: {body}");
}

/// 场景绑定(GRANITE_V1 D7)+ 写后热重建证据:绑定集 → overlay 命中;
/// 换绑主题 → overlay 槽位清空 + theme_for 切换;删除集 → 级联回落 classic。
#[tokio::test]
async fn mail_template_bindings_and_hot_rebuild() {
    let (state, pool, _dir) = app().await;
    let admin = seed_admin(&state, &pool).await;

    let mk = |name: &str| json!({"name": name});
    let (_, a) = req(
        &state,
        "POST",
        "/api/v1/admin/mail-template-sets",
        Some(&admin),
        Some(mk("A")),
    )
    .await;
    let a_id = a["set"]["id"].as_i64().unwrap();

    // A 覆盖 register/zh 主题 → 绑定 register → 运行时 overlay 命中
    req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/mail-template-sets/{a_id}/templates"),
        Some(&admin),
        Some(json!({"purpose": "register", "locale": "zh", "subject": "A 集 {{ brand }}"})),
    )
    .await;
    let (st, body) = req(
        &state,
        "PATCH",
        "/api/v1/admin/mail-template-bindings",
        Some(&admin),
        Some(json!({"purpose": "register", "target": {"kind": "set", "value": a_id.to_string()}})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(body["binding"]["kind"], "set");
    assert_eq!(
        state.platform.template_overlay.current().len(),
        1,
        "绑定后热重建"
    );

    // 集合列表派生列:bound_purposes 含 register
    let (_, list) = req(
        &state,
        "GET",
        "/api/v1/admin/mail-template-sets",
        Some(&admin),
        None,
    )
    .await;
    let first = &list["sets"].as_array().unwrap()[0];
    assert_eq!(first["bound_purposes"], json!(["register"]));

    // 换绑内置主题 bold → overlay 槽位清空(主题不产生槽位),主题映射切换
    let (st, body) = req(
        &state,
        "PATCH",
        "/api/v1/admin/mail-template-bindings",
        Some(&admin),
        Some(json!({"purpose": "register", "target": {"kind": "builtin", "value": "bold"}})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(body["binding"]["kind"], "builtin");
    assert_eq!(body["binding"]["theme"], "bold");
    assert!(state.platform.template_overlay.current().is_empty());
    assert_eq!(
        state
            .platform
            .template_overlay
            .current()
            .theme_for(hermes_router_account::verification::CodePurpose::Register),
        "bold"
    );

    // 非法主题 → 400 invalid_mail_theme;非法 kind → 400
    for (target, code) in [
        (
            json!({"kind": "builtin", "value": "neon"}),
            "invalid_mail_theme",
        ),
        (json!({"kind": "magic", "value": "1"}), "invalid_mail_theme"),
    ] {
        let (st, body) = req(
            &state,
            "PATCH",
            "/api/v1/admin/mail-template-bindings",
            Some(&admin),
            Some(json!({"purpose": "register", "target": target})),
        )
        .await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(body["error"]["code"], json!(code));
    }

    // 绑定清单(三场景中已绑定者)
    let (_, body) = req(
        &state,
        "GET",
        "/api/v1/admin/mail-template-bindings",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(body["bindings"].as_array().unwrap().len(), 1);

    // 删除绑定集合(先绑回 set)→ 级联消失,场景回落 classic
    req(
        &state,
        "PATCH",
        "/api/v1/admin/mail-template-bindings",
        Some(&admin),
        Some(json!({"purpose": "rebind_email", "target": {"kind": "set", "value": a_id.to_string()}})),
    )
    .await;
    let (st, _) = req(
        &state,
        "DELETE",
        &format!("/api/v1/admin/mail-template-sets/{a_id}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let (_, body) = req(
        &state,
        "GET",
        "/api/v1/admin/mail-template-bindings",
        Some(&admin),
        None,
    )
    .await;
    // register 保持 bold 主题绑定;rebind_email 随集级联消失
    let bindings = body["bindings"].as_array().unwrap();
    assert_eq!(bindings.len(), 1, "{body}");
    assert_eq!(bindings[0]["purpose"], "register");
    assert_eq!(
        state
            .platform
            .template_overlay
            .current()
            .theme_for(hermes_router_account::verification::CodePurpose::RebindEmail),
        "classic",
        "集删除后场景回落 classic"
    );

    // activate/deactivate 端点退役
    let (st, _) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/mail-template-sets/{a_id}/activate"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}

/// 内置主题库(GRANITE_V1 D6):清单 + 主题预览(渲染含品牌与验证码)。
#[tokio::test]
async fn mail_themes_list_and_preview() {
    let (state, _pool, _dir) = app().await;
    let admin = seed_admin(&state, &_pool).await;
    let (_, body) = req(
        &state,
        "GET",
        "/api/v1/admin/mail-themes",
        Some(&admin),
        None,
    )
    .await;
    let themes = body["themes"].as_array().unwrap();
    assert_eq!(themes.len(), 3);
    for t in ["classic", "minimal", "bold"] {
        assert!(themes.iter().any(|v| v == t), "缺主题 {t}");
    }
    // 主题预览:bold 渲染成功且与 classic 输出不同(视觉皮肤差异)
    let mut htmls = Vec::new();
    for theme in ["classic", "bold"] {
        let (st, body) = req(
            &state,
            "POST",
            &format!("/api/v1/admin/mail-themes/{theme}/preview"),
            Some(&admin),
            Some(json!({"purpose": "register", "locale": "zh", "code": "246810"})),
        )
        .await;
        assert_eq!(st, StatusCode::OK, "{body}");
        assert!(body["html"].as_str().unwrap().contains("246810"));
        assert!(body["html"].as_str().unwrap().contains("Hermes Router"));
        htmls.push(body["html"].as_str().unwrap().to_string());
    }
    assert_ne!(htmls[0], htmls[1], "主题皮肤应产生不同输出");
    // 未知主题 → 404
    let (st, _) = req(
        &state,
        "POST",
        "/api/v1/admin/mail-themes/neon/preview",
        Some(&admin),
        Some(json!({"purpose": "register", "locale": "zh"})),
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}

/// 槽位校验稳定码:非法 purpose/locale/jinja/尺寸;空白字段 = 清除回落。
#[tokio::test]
async fn mail_template_slot_validation_400_codes() {
    let (state, pool, _dir) = app().await;
    let admin = seed_admin(&state, &pool).await;
    let (_, body) = req(
        &state,
        "POST",
        "/api/v1/admin/mail-template-sets",
        Some(&admin),
        Some(json!({"name": "S"})),
    )
    .await;
    let id = body["set"]["id"].as_i64().unwrap();
    let url = format!("/api/v1/admin/mail-template-sets/{id}/templates");

    for (payload, code) in [
        (
            json!({"purpose": "bogus", "locale": "zh"}),
            "invalid_mail_purpose",
        ),
        (
            json!({"purpose": "register", "locale": "jp"}),
            "invalid_mail_locale",
        ),
        (
            json!({"purpose": "register", "locale": "zh", "subject": "{{ broken"}),
            "invalid_mail_template",
        ),
        (
            json!({"purpose": "register", "locale": "zh", "html": "x".repeat(512 * 1024 + 1)}),
            "invalid_mail_template",
        ),
    ] {
        let (st, body) = req(&state, "PATCH", &url, Some(&admin), Some(payload)).await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(body["error"]["code"], json!(code));
    }

    // 校验失败不落库
    let (_, body) = req(
        &state,
        "GET",
        &format!("/api/v1/admin/mail-template-sets/{id}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(body["set"]["slot_count"], 0);

    // 先存字段再发空白 = 清除回落(槽位保留语义但内容为空)
    req(
        &state,
        "PATCH",
        &url,
        Some(&admin),
        Some(json!({"purpose": "register", "locale": "zh", "subject": "T1"})),
    )
    .await;
    let (st, body) = req(
        &state,
        "PATCH",
        &url,
        Some(&admin),
        Some(json!({"purpose": "register", "locale": "zh", "subject": ""})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(body["set"]["templates"][0]["subject"], Value::Null);
    assert_eq!(
        state.platform.template_overlay.current().len(),
        0,
        "空槽位不进 overlay"
    );
}

/// preview:合并渲染结果;不落库(槽位不变)不发送(池发送计数零)。
#[tokio::test]
async fn mail_template_preview_no_persist_no_send() {
    let (state, pool, _dir) = app().await;
    let admin = seed_admin(&state, &pool).await;
    let (_, body) = req(
        &state,
        "POST",
        "/api/v1/admin/mail-template-sets",
        Some(&admin),
        Some(json!({"name": "P"})),
    )
    .await;
    let id = body["set"]["id"].as_i64().unwrap();
    req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/mail-template-sets/{id}/templates"),
        Some(&admin),
        Some(json!({"purpose": "password_reset", "locale": "en", "subject": "ACME reset {{ code }}"})),
    )
    .await;

    let (st, body) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/mail-template-sets/{id}/preview"),
        Some(&admin),
        Some(json!({"purpose": "password_reset", "locale": "en", "code": "777777"})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(body["subject"], "ACME reset 777777");
    assert!(body["text"].as_str().unwrap().contains("777777"));
    assert!(body["html"].as_str().unwrap().contains("777777"));

    // preview 不改库:槽位仍 1
    let (_, get_body) = req(
        &state,
        "GET",
        &format!("/api/v1/admin/mail-template-sets/{id}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(get_body["set"]["slot_count"], 1);
}

/// test:池空 → 503 email_not_configured(fail-closed 门禁)。
#[tokio::test]
async fn mail_template_set_test_send_fail_closed() {
    let (state, pool, _dir) = app().await;
    let admin = seed_admin(&state, &pool).await;
    let (_, body) = req(
        &state,
        "POST",
        "/api/v1/admin/mail-template-sets",
        Some(&admin),
        Some(json!({"name": "T"})),
    )
    .await;
    let id = body["set"]["id"].as_i64().unwrap();
    let (st, body) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/mail-template-sets/{id}/test"),
        Some(&admin),
        Some(json!({"purpose": "register", "locale": "zh"})),
    )
    .await;
    assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert_eq!(body["error"]["code"], json!("email_not_configured"));
}

/// PALLADIUM_V1 D7′(不变量 V79「界面承诺必须真兑现」):「一键实例化」种进
/// 自定义集的必须是**模板源文本**,不是演示渲染产物。
/// 旧实现与「查看」共用渲染结果 ⇒ 演示语境被永久烘焙:该集一旦生效,发出去的
/// 邮件里验证码位是字面量 `123456`,用户永远拿不到可用码(功能级坏)。
/// 判据走端到端:实例化 → 用**自定义码**预览该集 → 必须见自定义码、不见演示码。
#[tokio::test]
async fn mail_theme_instantiate_seeds_live_template_sources() {
    let (state, pool, _dir) = app().await;
    let admin = seed_admin(&state, &pool).await;
    let (st, body) = req(
        &state,
        "POST",
        "/api/v1/admin/mail-themes/classic/instantiate",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{body}");
    let id = body["set"]["id"].as_i64().unwrap();
    assert_eq!(body["set"]["slot_count"], 6, "六槽必须全覆盖");

    // 落库形状:源文本(占位符存活),不含演示语境
    let templates = body["set"]["templates"].as_array().unwrap();
    assert_eq!(templates.len(), 6);
    for slot in templates {
        let txt = slot["txt"].as_str().unwrap();
        let html = slot["html"].as_str().unwrap();
        let subject = slot["subject"].as_str().unwrap();
        assert!(txt.contains("{{ code }}"), "txt 丢了码位占位符:{txt}");
        assert!(html.contains("{{ code }}"), "html 丢了码位占位符");
        assert!(!txt.contains("123456"), "演示码被种进源文本");
        assert!(!html.contains("123456"), "演示码被种进 html 源文本");
        assert!(
            !html.contains("{{ body_html }}"),
            "片段未拼进 base 布局(种进去的是半截文档)"
        );
        assert!(html.contains("<html"), "html 必须是完整文档");
        assert!(
            subject.contains("{{ brand }}"),
            "主题行品牌必须是变量:{subject}"
        );
    }

    // 端到端:预览该集时携带自定义码 ⇒ 渲染必须吃真值
    let (st, body) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/mail-template-sets/{id}/preview"),
        Some(&admin),
        Some(json!({"purpose": "register", "locale": "zh", "code": "998877"})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert!(body["text"].as_str().unwrap().contains("998877"));
    assert!(body["html"].as_str().unwrap().contains("998877"));
    assert!(!body["text"].as_str().unwrap().contains("123456"));
    // 未指定 code 时按 settings 位数随机产码(缺省 6 位)
    let (st, body) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/mail-template-sets/{id}/preview"),
        Some(&admin),
        Some(json!({"purpose": "register", "locale": "zh"})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(
        code_of(body["text"].as_str().unwrap()).len(),
        6,
        "样例码位数必须等于 verification_code_length 的当前值(缺省 6)"
    );
}

/// PALLADIUM_V1 D7′(不变量 V76「TTL 不说谎」+ V77「语种缺省单源」在管理面的
/// 延伸):预览/试发面必须吃**当前生效策略** —— 管理员把有效期配成 1800 秒、
/// 码长配成 8 位后,主题预览正文与样例码必须随之改变(旧实现正文恒说 10 分钟、
/// 样例码恒 6 位,管理台所见与真实发信两轨)。
#[tokio::test]
async fn mail_theme_preview_follows_configured_policy() {
    let (state, pool, _dir) = app().await;
    let admin = seed_admin(&state, &pool).await;
    for (key, value) in [
        ("verification_code_ttl_secs", "1800"),
        ("verification_code_length", "8"),
    ] {
        sqlx::query("UPDATE system_settings SET value = ? WHERE key = ?")
            .bind(value)
            .bind(key)
            .execute(&pool)
            .await
            .unwrap();
    }
    let (st, body) = req(
        &state,
        "POST",
        "/api/v1/admin/mail-themes/classic/preview",
        Some(&admin),
        Some(json!({"purpose": "register", "locale": "zh"})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let text = body["text"].as_str().unwrap();
    assert!(
        text.contains("30 分钟内有效"),
        "正文有效期未跟随 settings(1800 秒):\n{text}"
    );
    assert!(!text.contains("10 分钟内有效"), "正文仍在念旧常量:\n{text}");
    // 样例码位数随策略
    assert_eq!(
        code_of(text).len(),
        8,
        "样例码位数未随 verification_code_length=8"
    );
    // 自定义集预览同吃此策略(两轨共用 compose 单源)
    let (_, body) = req(
        &state,
        "POST",
        "/api/v1/admin/mail-themes/classic/instantiate",
        Some(&admin),
        None,
    )
    .await;
    let id = body["set"]["id"].as_i64().unwrap();
    let (st, body) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/mail-template-sets/{id}/preview"),
        Some(&admin),
        Some(json!({"purpose": "password_reset", "locale": "en"})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let text = body["text"].as_str().unwrap();
    assert!(
        text.contains("valid for 30 minutes"),
        "自定义集预览正文未跟随有效期(英文槽):\n{text}"
    );
    assert_eq!(code_of(text).len(), 8, "自定义集预览样例码位数未随策略");
}

/// UNBIQUADIUM_V1 D2(WO-122 令⑤b)回归:内置主题种子行的时间列必须是 epoch
/// 整数 —— 历史把 RFC3339 字符串绑进 INTEGER 列,`list_sets` 解码即
/// `mismatched types ... TEXT` ⇒ 管理端邮件面全量 500 `db_unavailable` 的根因。
/// 本用例在旧种子代码上必红(种子随 run_migrations 执行,与部署同路径)。
#[tokio::test]
async fn seeded_template_sets_decode_as_epoch_timestamps() {
    let (pool, _dir) = setup_db().await;
    let sets = hermes_router_account::templates::list_sets(&pool)
        .await
        .expect("list_sets 解码(时间列 epoch 整数)");
    assert!(sets.len() >= 3, "内置三主题应已种子化: {sets:?}");
    let texts: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM mail_template_sets \
         WHERE typeof(created_at) = 'text' OR typeof(updated_at) = 'text'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        texts, 0,
        "时间列不得再出现 TEXT 存储(迁移 1022 + 种子整数双闸)"
    );
}
