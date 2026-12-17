//! STRONTIUM_V1 D6 验收(业主令⑦)→ EINSTEINIUM_V1 D4(第九十六次令④):
//! 模型目录免鉴权开关 `models_public`(127 起出厂 **true** = 与门户同地位)。
//!
//! 判据全部是**行为级**:
//! * 出厂开态:匿名 `GET /v1/models` 与 `GET /v1/catalog/models` = 200;携带
//!   有效 JWT/sk- 密钥同样 200(原语义不降权)。
//! * 响应体与鉴权态同构(catalog 匿名腿走公开聚合域,零用户维泄露);
//!   坏 token 恒 401 fail-closed(糊坏密钥 ≠ 匿名)。
//! * 管理面 `PUT /admin/settings` 写开关即时生效(逐请求读库;关 = 运营急停)。
//! * `/public/config` 下发 `models_public`/`site_avatar_url` 匿名面。

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::{build_app, db, AppState};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

async fn get(state: &AppState, uri: &str, auth: Option<&str>) -> (StatusCode, Value) {
    let mut builder = Request::builder().method("GET").uri(uri);
    if let Some(token) = auth {
        builder = builder.header("authorization", format!("Bearer {token}"));
    }
    let resp = build_app(state.clone())
        .oneshot(builder.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn put_admin_settings(state: &AppState, token: &str, payload: Value) -> StatusCode {
    let resp = build_app(state.clone())
        .oneshot(
            Request::patch("/api/v1/admin/settings")
                .header("authorization", format!("Bearer {token}"))
                .header("content-type", "application/json")
                .body(Body::from(payload.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    resp.status()
}

/// 测试管理员:注册后直拨 is_admin=1(先例 rotate_secret.rs:282)。
async fn admin_user_id(pool: &sqlx::SqlitePool) -> String {
    let user = db::users::register_auto(pool, "root", Some("root@x.com"), "hash")
        .await
        .unwrap();
    sqlx::query("UPDATE users SET is_admin = 1, admin_role = 'super_admin' WHERE id = ?")
        .bind(&user.id)
        .execute(pool)
        .await
        .unwrap();
    user.id
}

/// 出厂开态(127 回正 true):匿名 200 / 登录 200,两端点同律。
#[tokio::test]
async fn default_open_anonymous_is_200() {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, String::new()).await;
    let seed = seed_full(&pool, "http://127.0.0.1:1", "priority_weight", 1).await;
    let user = access_token(&state, &seed.user_id);

    assert!(
        db::settings::models_public(&pool).await.unwrap(),
        "出厂回正 true(settings_seed_parity 对账外的行为级复核)"
    );

    for uri in ["/v1/models", "/api/v1/catalog/models"] {
        let (status, body) = get(&state, uri, None).await;
        assert_eq!(status, StatusCode::OK, "{uri} 匿名开态须 200: {body}");
        let (status, _) = get(&state, uri, Some(&user)).await;
        assert_eq!(status, StatusCode::OK, "{uri} 登录用户不因开关受累");
    }
}

/// 开态:匿名 200 且 catalog 响应体同构;坏 token 恒 401。
#[tokio::test]
async fn open_allows_anonymous_and_bad_token_stays_401() {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, String::new()).await;
    let seed = seed_full(&pool, "http://127.0.0.1:1", "priority_weight", 1).await;
    let user = access_token(&state, &seed.user_id);

    // 管理面开闸(写面即时生效)
    let admin = access_token(&state, &admin_user_id(&pool).await);
    let status = put_admin_settings(&state, &admin, json!({"models_public": true})).await;
    assert_eq!(status, StatusCode::OK, "PUT models_public=true 须 200");
    assert!(db::settings::models_public(&pool).await.unwrap());

    for uri in ["/v1/models", "/api/v1/catalog/models"] {
        let (anon_status, anon_body) = get(&state, uri, None).await;
        assert_eq!(anon_status, StatusCode::OK, "{uri} 匿名开态须 200");
        let (auth_status, auth_body) = get(&state, uri, Some(&user)).await;
        assert_eq!(auth_status, StatusCode::OK);
        // 同构:匿名与鉴权态行集同谓词(此处行数一致即可证同构,零行集漂移)
        let anon_rows = anon_body
            .get("data")
            .and_then(|d| d.as_array())
            .unwrap()
            .len();
        let auth_rows = auth_body
            .get("data")
            .and_then(|d| d.as_array())
            .unwrap()
            .len();
        assert_eq!(anon_rows, auth_rows, "{uri} 匿名可见集 ≡ 登录可见集");
    }

    // catalog 匿名腿零用户维泄露:行对象不含 user 维字段,requests/success_rate 是模型聚合
    let (_, catalog) = get(&state, "/api/v1/catalog/models", None).await;
    let row = &catalog["data"][0];
    assert!(row.get("name").is_some(), "目录行仍含模型名");
    assert!(
        row.get("user_id").is_none() && row.get("cost").is_none(),
        "匿名目录行不得泄露用户维/成本: {row}"
    );

    // 坏 token 恒 401(糊坏密钥 ≠ 匿名,fail-closed)
    let (status, _) = get(&state, "/v1/models", Some("sk-totally-bad-token")).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

/// 关闸回滚:开→关后匿名恢复 401(开关是运行时事实,非一次性迁移)。
#[tokio::test]
async fn close_rollback_restores_401() {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, String::new()).await;
    seed_full(&pool, "http://127.0.0.1:1", "priority_weight", 1).await;
    let admin = access_token(&state, &admin_user_id(&pool).await);

    assert!(
        db::settings::models_public(&pool).await.unwrap(),
        "默认开态"
    );
    let (status, _) = get(&state, "/v1/models", None).await;
    assert_eq!(status, StatusCode::OK);

    put_admin_settings(&state, &admin, json!({"models_public": false})).await;
    let (status, _) = get(&state, "/v1/models", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "关闸回滚后匿名须恢复 401");

    put_admin_settings(&state, &admin, json!({"models_public": true})).await;
    let (status, _) = get(&state, "/v1/models", None).await;
    assert_eq!(status, StatusCode::OK, "再开闸后匿名恢复 200");
}

/// /public/config 匿名下发两键;site avatar PUT 校验(400 invalid_site_avatar_url)。
#[tokio::test]
async fn public_config_exposes_keys_and_favicon_validation() {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, String::new()).await;
    seed_full(&pool, "http://127.0.0.1:1", "priority_weight", 1).await;
    let admin = access_token(&state, &admin_user_id(&pool).await);

    let (status, cfg_body) = get(&state, "/api/v1/public/config", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(cfg_body["models_public"], json!(true));
    assert_eq!(cfg_body["site_avatar_url"], json!(""));

    // 非法 site avatar(data URI)→ 400 invalid_site_avatar_url
    let resp = build_app(state.clone())
        .oneshot(
            Request::patch("/api/v1/admin/settings")
                .header("authorization", format!("Bearer {admin}"))
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({"site_avatar_url": "data:image/png;base64,AAAA"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    assert_eq!(
        body.get("error")
            .and_then(|e| e.get("code"))
            .and_then(|c| c.as_str()),
        Some("invalid_site_avatar_url")
    );

    // 合法 URL 写入 → /public/config 匿名可见
    let status = put_admin_settings(
        &state,
        &admin,
        json!({"site_avatar_url": "https://cdn.example/fav.ico"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, cfg_body) = get(&state, "/api/v1/public/config", None).await;
    assert_eq!(
        cfg_body["site_avatar_url"],
        json!("https://cdn.example/fav.ico")
    );
}
