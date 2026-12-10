//! PLUMBUM_V1 D4（第七十一次业主令⑫ / 审计 **PB-64**）：设置域自洽回归。
//!
//! 病灶（审计册 §3.3.2）：`PUT /admin/settings` 只在「min ∧ max 同请求」时做跨键
//! 校验，单值分支看不到库内对侧值 ⇒ **两次各自合法**的写入（`min=12` 然后
//! `max=9`）即可把库写成 `max < min`；读侧 fail-closed 随即把 `/public/config`
//! （**匿名面**）与身份面全线打成 500，且管理端自己也 500 = 无自愈通道。
//!
//! 本件四条判据（AC-10）：
//!   ① 合并校验：第二笔「合法单值」写必须 400（不是落库后再读崩）；
//!   ② 匿名面免疫：`GET /public/config` 恒 200；
//!   ③ 修复通道：写回一致值成功，且此后策略回到可读；
//!   ④ 读侧降级（存量脏库）：人工改库制造 `max < min` ⇒ 匿名面仍 200 且
//!      `settings_degraded` 指名到键；**执行路径仍 fail-closed**（注册不得放行）。
//!
//! 负控口径：把写侧合并校验删掉 ⇒ ① 必红（这正是审计轮实测到的形态）。

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::{build_app, db::users, AppState};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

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
    let req = match body {
        Some(v) => builder
            .header("content-type", "application/json")
            .body(Body::from(v.to_string()))
            .unwrap(),
        None => builder.body(Body::empty()).unwrap(),
    };
    let resp = build_app(state.clone()).oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let json: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, json)
}

/// 管理员态 AppState（首个注册用户提权；与 `oauth.rs` 引导同径）。
async fn app() -> (AppState, sqlx::SqlitePool, tempfile::TempDir, String) {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, String::new());
    let admin = users::register_auto(&pool, "root", Some("root@x.com"), "h")
        .await
        .unwrap();
    sqlx::query("UPDATE users SET is_admin = 1, admin_role = 'super_admin' WHERE id = ?")
        .bind(&admin.id)
        .execute(&pool)
        .await
        .unwrap();
    let token = state.platform.jwt.issue_access(&admin.id, 0, 900).unwrap();
    (state, pool, dir, token)
}

async fn setting(pool: &sqlx::SqlitePool, key: &str) -> Option<String> {
    sqlx::query_scalar::<_, String>("SELECT value FROM system_settings WHERE key = ?")
        .bind(key)
        .fetch_optional(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn cross_key_merge_validation_blocks_the_brick() {
    let (state, pool, _dir, token) = app().await;

    // ① 历史触发点（PB-64 实况）：播种策略 = 4..=7，而 `min=12` 单写在**域内合法**
    //    （12 ∈ 3..=32）⇒ 旧形态直接落库，库内随即 `min=12 > max=7`。现必须 400。
    let (s0, b0) = req(
        &state,
        "PATCH",
        "/api/v1/admin/settings",
        Some(&token),
        Some(json!({ "username_min_length": 12 })),
    )
    .await;
    assert_eq!(
        s0,
        StatusCode::BAD_REQUEST,
        "单写 min=12 与库内 max=7 冲突，必须被合并校验拦下，实得 {s0} {b0}"
    );
    assert_eq!(b0["error"]["code"], "invalid_username_policy", "{b0}");
    assert_eq!(
        setting(&pool, "username_min_length").await.as_deref(),
        Some("4"),
        "被拒的写不得落库"
    );

    // 一致的单值写仍必须放行（判据不得把正常路径一起封死）。
    let (s1, b1) = req(
        &state,
        "PATCH",
        "/api/v1/admin/settings",
        Some(&token),
        Some(json!({ "username_min_length": 5 })),
    )
    .await;
    assert_eq!(s1, StatusCode::OK, "一致单值写应 200，实得 {s1} {b1}");
    assert_eq!(
        setting(&pool, "username_min_length").await.as_deref(),
        Some("5")
    );

    // 第二笔：max=4 < 库内 min=5 ⇒ 400（跨键）。
    let (s2, b2) = req(
        &state,
        "PATCH",
        "/api/v1/admin/settings",
        Some(&token),
        Some(json!({ "username_max_length": 4 })),
    )
    .await;
    assert_eq!(
        s2,
        StatusCode::BAD_REQUEST,
        "max < min 必须被拦下，实得 {s2} {b2}"
    );
    assert_eq!(b2["error"]["code"], "invalid_username_policy", "{b2}");
    // 库里不得留下自相矛盾态（校验先于写）
    assert_eq!(
        setting(&pool, "username_max_length").await.as_deref(),
        Some("7"),
        "被拒的写不得落库"
    );

    // ② 匿名面免疫（旧形态此处 500 config_unavailable）。
    let (s3, b3) = req(&state, "GET", "/api/v1/public/config", None, None).await;
    assert_eq!(s3, StatusCode::OK, "匿名面必须 200：{s3} {b3}");
    assert_eq!(
        b3["settings_degraded"].as_array().map(Vec::len),
        Some(0),
        "健康库不得报降级：{b3}"
    );

    // ③ 修复通道与策略可读：写回一致值（min=5/max=32）成功。
    let (s4, b4) = req(
        &state,
        "PATCH",
        "/api/v1/admin/settings",
        Some(&token),
        Some(json!({ "username_max_length": 32 })),
    )
    .await;
    assert_eq!(s4, StatusCode::OK, "一致值应写成功：{s4} {b4}");
    assert_eq!(
        setting(&pool, "username_max_length").await.as_deref(),
        Some("32")
    );
    let (s5, b5) = req(&state, "GET", "/api/v1/admin/settings", Some(&token), None).await;
    assert_eq!(s5, StatusCode::OK, "管理端设置面必须可读：{s5}");
    assert_eq!(b5["settings"]["username_max_length"], json!(32));
    assert_eq!(b5["settings"]["username_min_length"], json!(5));
}

#[tokio::test]
async fn readout_degrades_but_execution_path_stays_fail_closed() {
    let (state, pool, _dir, token) = app().await;

    // ④ 模拟**存量脏库**（人工改库/历史迁移）：max < min。
    sqlx::query("UPDATE system_settings SET value = '12' WHERE key = 'username_min_length'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE system_settings SET value = '9' WHERE key = 'username_max_length'")
        .execute(&pool)
        .await
        .unwrap();

    // 匿名面：壳必须照常起来，降级**可见**（键名指名）。
    let (s, b) = req(&state, "GET", "/api/v1/public/config", None, None).await;
    assert_eq!(s, StatusCode::OK, "匿名面降级后仍须 200：{s} {b}");
    let degraded = b["settings_degraded"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert!(
        degraded.iter().any(|k| k == "username_max_length"),
        "降级键须指名：{b}"
    );

    // 管理端：仍可打开（否则「读不到 ⇒ 也改不了」= PB-64 的死锁）。
    let (s2, b2) = req(&state, "GET", "/api/v1/admin/settings", Some(&token), None).await;
    assert_eq!(s2, StatusCode::OK, "管理端须可读以修复：{s2} {b2}");
    assert!(
        b2["settings"]["settings_degraded"]
            .as_array()
            .map(|a| !a.is_empty())
            .unwrap_or(false),
        "管理端降级位须可见：{b2}"
    );

    // 执行路径 fail-closed：注册不得因降级而放行（严格读仍 Err）。
    let (s3, b3) = req(
        &state,
        "POST",
        "/api/v1/auth/register",
        None,
        Some(json!({ "username": "degraded1", "password": "Passw0rd!23", "email": "degraded1@x.com" })),
    )
    .await;
    assert_eq!(
        s3,
        StatusCode::INTERNAL_SERVER_ERROR,
        "执行路径必须 fail-closed（503/500 均可，但不得 200 放行）：{s3} {b3}"
    );

    // 修复后一切回归正常（写侧合并校验允许「一次性写回一致值」）。
    let (s4, b4) = req(
        &state,
        "PATCH",
        "/api/v1/admin/settings",
        Some(&token),
        Some(json!({ "username_min_length": 4, "username_max_length": 32 })),
    )
    .await;
    assert_eq!(s4, StatusCode::OK, "一致值应写成功：{s4} {b4}");
    let (s5, b5) = req(&state, "GET", "/api/v1/public/config", None, None).await;
    assert_eq!(s5, StatusCode::OK);
    assert_eq!(
        b5["settings_degraded"].as_array().map(Vec::len),
        Some(0),
        "修复后不得再报降级：{b5}"
    );
    let (s6, _) = req(
        &state,
        "POST",
        "/api/v1/auth/register",
        None,
        Some(json!({ "username": "fixed1", "password": "Passw0rd!23", "email": "fixed1@x.com" })),
    )
    .await;
    assert!(
        s6.is_success() || s6 == StatusCode::CONFLICT,
        "修复后注册应恢复可用，实得 {s6}"
    );
}

/// WO-153 令②(业主:充值开关「两个且是坏的」):**整批原子**回归。
///
/// 根因形态:旧实现逐键 `set(&pool, …)` 各自提交,而「有效充值配置」互锁写在
/// 写入之后 ⇒ 同一请求里靠前的键已落库、接口却回 422,前端回弹后刷新又变
/// (开关看起来"点了没反应/自己跳回去")。本用例用**先写成功 + 后置校验失败**
/// 的批次证明:被拒的批次零落库。
#[tokio::test]
async fn rejected_batch_leaves_no_partial_write() {
    let (state, pool, _dir, token) = app().await;
    // 前置:零已启用通道(出厂态)⇒ 开充值闸必被互锁拒。
    let before_keys = setting(&pool, "max_api_keys_per_user").await;
    let before_topup = setting(&pool, "topup_enabled").await;

    let (status, body) = req(
        &state,
        "PATCH",
        "/api/v1/admin/settings",
        Some(&token),
        // max_api_keys_per_user 写点在前且域内合法;topup_enabled 触发后置互锁。
        Some(json!({ "max_api_keys_per_user": 20, "topup_enabled": true })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "无有效充值配置时开充值闸必须 422,实得 {status} {body}"
    );
    assert_eq!(
        body["error"]["code"], "topup_enable_requires_provider",
        "{body}"
    );
    assert_eq!(
        setting(&pool, "max_api_keys_per_user").await,
        before_keys,
        "整批被拒:请求里靠前已写成功的键也不得落库"
    );
    assert_eq!(setting(&pool, "topup_enabled").await, before_topup);
}
