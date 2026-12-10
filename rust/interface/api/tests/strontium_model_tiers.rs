//! STRONTIUM_V1 D5 验收(业主令⑥;任务书 §6 AC-04 / V369):
//! 同名不同类型(普通/免费/测试)多模型共存 —— 069 后缀机制语义核。
//!
//! 裁定(任务书 §8 裁定②):保持 `:test`/`:free` 后缀机制 —— 同 base 名的
//! normal/test/free 三档可共存(落库名不同 ⇒ `name UNIQUE` 不冲突),冲突
//! 仅判「同 base 名同档」。判据全部是**行为级**:
//! * 同 base 名连续创建 normal+test+free 三行全 201;
//! * 再创建同 base 同档(normal)→ 409 `virtual_model_name_conflict`;
//! * 落库名 = base + 档后缀(test/free);normal 保持裸名;
//! * (LAWRENCIUM D6 改判 + ROENTGENIUM TG07 终局)free 档三价非 0 合法 ——
//!   类型与价格解耦,免费最终价由售出倍率实现(缺省 0),后缀机制不计入价格约束。

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::{build_app, db, AppState};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

async fn admin_req(
    state: &AppState,
    method: &str,
    uri: &str,
    token: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    builder = builder.header("authorization", format!("Bearer {token}"));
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

async fn setup() -> (AppState, sqlx::SqlitePool, tempfile::TempDir, String) {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, String::new());
    let user = db::users::register_auto(&pool, "root", Some("root@x.com"), "hash")
        .await
        .unwrap();
    sqlx::query("UPDATE users SET is_admin = 1, admin_role = 'super_admin' WHERE id = ?")
        .bind(&user.id)
        .execute(&pool)
        .await
        .unwrap();
    let token = state.platform.jwt.issue_access(&user.id, 0, 900).unwrap();
    (state, pool, dir, token)
}

#[tokio::test]
async fn same_base_name_three_tiers_coexist() {
    let (state, _pool, _dir, token) = setup().await;
    const BASE: &str = "gpt-x";

    // 三档同名 base 连续创建:全 201
    let mut names = Vec::new();
    for (tier, prices) in [
        (
            "normal",
            json!({"input_price": 1_000, "output_price": 3_000, "cache_price": 100}),
        ),
        // free 档三价恒 0(事实约束)
        (
            "free",
            json!({"input_price": 0, "output_price": 0, "cache_price": 0}),
        ),
        (
            "test",
            json!({"input_price": 500, "output_price": 1_500, "cache_price": 50}),
        ),
    ] {
        let mut payload = json!({"name": BASE, "model_tier": tier});
        if let (Some(dst), Some(src)) = (payload.as_object_mut(), prices.as_object()) {
            for (k, v) in src {
                dst.insert(k.clone(), v.clone());
            }
        }
        let (status, body) = admin_req(
            &state,
            "POST",
            "/api/v1/admin/virtual-models",
            &token,
            Some(payload),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "tier={tier}: {body}");
        let vm = body.get("virtual_model").unwrap_or(&body);
        names.push(vm["name"].as_str().unwrap().to_string());
        assert_eq!(vm["model_tier"], tier, "档位回显: {vm}");
    }
    // 落库名 = base + 档后缀(顺序:normal/free/test)
    assert_eq!(names[0], "gpt-x", "normal 保持裸名");
    assert_eq!(names[1], "gpt-x:free", "free 补 :free 后缀");
    assert_eq!(names[2], "gpt-x:test", "test 补 :test 后缀");

    // 三行共存:列表全见
    let (status, body) =
        admin_req(&state, "GET", "/api/v1/admin/virtual-models", &token, None).await;
    assert_eq!(status, StatusCode::OK);
    let listed: Vec<String> = body["virtual_models"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["name"].as_str().unwrap().to_string())
        .collect();
    for expect in ["gpt-x", "gpt-x:free", "gpt-x:test"] {
        assert!(
            listed.iter().any(|n| n == expect),
            "列表须含 {expect}: {listed:?}"
        );
    }

    // 同 base 同档(normal)再创建 → 409(冲突仅判同名同档)
    let (status, body) = admin_req(
        &state,
        "POST",
        "/api/v1/admin/virtual-models",
        &token,
        Some(json!({"name": BASE, "model_tier": "normal",
                    "input_price": 1, "output_price": 1, "cache_price": 1})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], "virtual_model_name_conflict");

    // LAWRENCIUM_V1 D6(令⑩):free 档价格非 0 合法(类型不影响价格;payer = 平台)
    let (status, body) = admin_req(
        &state,
        "POST",
        "/api/v1/admin/virtual-models",
        &token,
        Some(json!({"name": "another", "model_tier": "free",
                    "input_price": 1, "output_price": 0, "cache_price": 0})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert!(body["virtual_model"]["name"]
        .as_str()
        .unwrap()
        .ends_with(":free"));
}
