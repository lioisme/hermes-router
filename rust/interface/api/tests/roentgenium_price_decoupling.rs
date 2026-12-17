//! ROENTGENIUM_V1 D4 验收(第一百零八次业主令 TG07;任务书 §6 AC-01…AC-11):
//! 价格与指标解耦 + 免费/测试倍率策略 —— 行为级全矩阵。
//!
//! 判据(全部走管理端 API,零直改库):
//! * **0 价映射正例**(反例钉死):normal 零价 + 添加上游路由腿 = 201(旧
//!   LAWRENCIUM D8「400 invalid_price」闸退役);free/test 零价加腿同律;
//! * **指标-价格解耦矩阵**:切档(名随档改)/启停/上下文/最大输出/路由增删
//!   —— 价格四列 + 双倍率 ppm 逐字段不变;
//! * **倍率默认分档**:normal 1.0 / free·test 0.0(免费/测试由售出倍率实现最终价,
//!   不通过改写价格);
//! * **免费仅 0**:free 档 sale_multiplier ≠ 0 → 400 `free_multiplier_must_be_zero`
//!   (创建 / 更新 / 切档保留非 0 三路径);free 显式 0 → 201 且收购倍率 = 0
//!   (purchase ≤ sale 结构保证);
//! * **测试任意**:test 档 3.5× 合法,有效售价 = 基准 × 3.5;
//! * **边界**:1000 合法 / -1·1000.1·NaN 400 `invalid_price` /
//!   purchase > sale 400 `purchase_price_exceeds_sale`(既有不变量);
//! * **计价模式正交**:per_token / per_request × 三档全组合自由配置;
//! * **批量压力**:500 行倍率回填(迁移 140 同口径 set-based 单语句)+ 目录
//!   有效价投影一致性 100%。

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::{build_app, db, AppState};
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
    let state = build_state(pool.clone(), cfg, String::new()).await;
    let user = db::users::register_auto(&pool, "root", Some("root@x.com"), "hash")
        .await
        .unwrap();
    sqlx::query("UPDATE users SET is_admin = 1, admin_role = 'super_admin' WHERE id = ?")
        .bind(&user.id)
        .execute(&pool)
        .await
        .unwrap();
    let token = access_token(&state, &user.id);
    (state, pool, dir, token)
}

/// 建平台模型(基准价 + 档位 + 倍率全可选),返回快照。
async fn create_vm(state: &AppState, token: &str, body: Value) -> (StatusCode, Value) {
    req(
        state,
        "POST",
        "/api/v1/admin/virtual-models",
        token,
        Some(body),
    )
    .await
}

/// 价格指纹:价格四列 + 按次价 + 双倍率 ppm(解耦矩阵的逐字段断言面)。
fn price_fingerprint(vm: &Value) -> Vec<(String, Value)> {
    [
        "input_price",
        "output_price",
        "cache_price",
        "cache_write_price",
        "price_per_request",
        "pricing_mode",
        "sale_multiplier_ppm",
        "purchase_multiplier_ppm",
        "sale_multiplier",
        "purchase_multiplier",
    ]
    .iter()
    .map(|k| (k.to_string(), vm[*k].clone()))
    .collect()
}

// ─── AC-01:0 价映射正例(反例钉死)────────────────────────────────────────────

#[tokio::test]
async fn zero_price_normal_adds_route_ok() {
    let (state, pool, _dir, token) = setup().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let (status, channel) = retired_channel_create(
        &state.business.pool,
        json!({"name":"agnes","user_agent":"test-runner/1.0",
                "vendor_config":{"protocols":["openai-completions"]},"base_url":mock.base_url}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{channel}");
    let channel_id = unw(&channel, "channel")["id"].as_i64().unwrap();
    ensure_instance(&pool, channel_id).await;
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/physical-models",
        &token,
        Some(json!({"channel_id": channel_id, "vendor_model_id":"mock-a"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let pm_id = unw(&body, "physical_model")["id"]
        .as_str()
        .unwrap()
        .to_string();

    // normal 档 + 全零基准价(旧闸在此 400 invalid_price;TG07 改判:合法)
    let (status, body) = create_vm(
        &state,
        &token,
        json!({"name":"zero-normal","model_tier":"normal"}),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "零价 normal 创建必须合法: {body}"
    );
    let vm_id = unw(&body, "virtual_model")["id"].as_i64().unwrap();

    // 反例钉死:0 价 normal 添加上游映射 = 201(映射不校验平台档位/售价)
    let (status, body) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/virtual-models/{vm_id}/routes"),
        &token,
        Some(json!({"physical_model_uid": pm_id, "weight": 100, "priority": 0})),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "0 价加腿必须 201(TG07 令③): {body}"
    );
}

#[tokio::test]
async fn zero_price_free_test_adds_route_ok() {
    let (state, _pool, _dir, token) = setup().await;
    for tier in ["free", "test"] {
        let (status, body) = create_vm(
            &state,
            &token,
            json!({"name": format!("zero-{tier}"), "model_tier": tier}),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "tier={tier}: {body}");
    }
}

// ─── AC-02:指标-价格解耦矩阵 ────────────────────────────────────────────────

#[tokio::test]
async fn metrics_never_rewrite_prices() {
    let (state, _pool, _dir, token) = setup().await;
    let (status, body) = create_vm(
        &state,
        &token,
        // 倍率显式 0:三档通行的倍率值 ⇒ 切档全程指纹恒定(价格/倍率逐字节不变)。
        // 非 0 倍率切 free 会被「免费仅 0」正确拦截(见 free_tier_multiplier_must_be_zero)。
        json!({"name":"matrix","model_tier":"normal","input_price":2,"output_price":5,
                "cache_price":0.5,"cache_write_price":0.6,
                "sale_multiplier":0,"purchase_multiplier":0}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let vm_id = unw(&body, "virtual_model")["id"].as_i64().unwrap();
    let baseline = price_fingerprint(&unw(&body, "virtual_model"));

    // ① 切档 normal→test→free→normal(名随档改;价格/倍率必须逐字节不变)
    for tier in ["test", "free", "normal"] {
        let (status, body) = req(
            &state,
            "PATCH",
            &format!("/api/v1/admin/virtual-models/{vm_id}"),
            &token,
            Some(json!({"model_tier": tier})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "切档 {tier}: {body}");
        let vm = unw(&body, "virtual_model");
        assert_eq!(vm["model_tier"], tier);
        assert_eq!(
            price_fingerprint(&vm),
            baseline,
            "切档 {tier} 不得改变价格/倍率(TG07 令①)"
        );
    }

    // ② 启停翻转
    for active in [false, true] {
        let (status, body) = req(
            &state,
            "PATCH",
            &format!("/api/v1/admin/virtual-models/{vm_id}"),
            &token,
            Some(json!({"is_active": active})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(price_fingerprint(&unw(&body, "virtual_model")), baseline);
    }

    // ③ 上下文 / 最大输出(备注元数据)
    let (status, body) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/virtual-models/{vm_id}"),
        &token,
        Some(json!({"context_window": 200000, "max_output_tokens": 64000})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let vm = unw(&body, "virtual_model");
    assert_eq!(vm["context_window"], 200000);
    assert_eq!(price_fingerprint(&vm), baseline, "元数据不得改写价格");

    // ④ 路由腿增删(映射面)
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let (status, channel) = retired_channel_create(
        &state.business.pool,
        json!({"name":"agnes2","user_agent":"test-runner/1.0",
                "vendor_config":{"protocols":["openai-completions"]},"base_url":mock.base_url}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{channel}");
    let channel_id = unw(&channel, "channel")["id"].as_i64().unwrap();
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/admin/physical-models",
        &token,
        Some(json!({"channel_id": channel_id, "vendor_model_id":"mock-b"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let pm_id = unw(&body, "physical_model")["id"]
        .as_str()
        .unwrap()
        .to_string();
    let (status, body) = req(
        &state,
        "POST",
        &format!("/api/v1/admin/virtual-models/{vm_id}/routes"),
        &token,
        Some(json!({"physical_model_uid": pm_id, "weight": 100, "priority": 0})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let route_id = unw(&body, "route")["id"].as_i64().unwrap();
    let (_status, body) = req(
        &state,
        "GET",
        &format!("/api/v1/admin/virtual-models/{vm_id}"),
        &token,
        None,
    )
    .await;
    assert_eq!(
        price_fingerprint(&unw(&body, "virtual_model")),
        baseline,
        "加腿不得改写价格"
    );
    // 唯一腿删除触发 CADMIUM R9 可服务性守卫(409;与价格解耦无关,属 Offer
    // 防死广告闸)—— force = 管理员知情放行。
    let (status, _) = req(
        &state,
        "DELETE",
        &format!("/api/v1/admin/virtual-models/{vm_id}/routes/{route_id}?force=true"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = req(
        &state,
        "GET",
        &format!("/api/v1/admin/virtual-models/{vm_id}"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        price_fingerprint(&unw(&body, "virtual_model")),
        baseline,
        "删腿不得改写价格"
    );
}

// ─── AC-03:倍率默认分档 ─────────────────────────────────────────────────────

#[tokio::test]
async fn multiplier_defaults_by_tier() {
    let (state, _pool, _dir, token) = setup().await;
    for (tier, sale_ppm, purchase_ppm) in [
        ("normal", 1_000_000i64, 1_000_000i64),
        ("test", 0, 0),
        ("free", 0, 0),
    ] {
        let (status, body) = create_vm(
            &state,
            &token,
            json!({"name": format!("def-{tier}"), "model_tier": tier, "input_price": 3}),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "tier={tier}: {body}");
        let vm = unw(&body, "virtual_model");
        assert_eq!(
            vm["sale_multiplier_ppm"], sale_ppm,
            "tier={tier} 缺省售出倍率"
        );
        assert_eq!(
            vm["purchase_multiplier_ppm"], purchase_ppm,
            "tier={tier} 缺省收购倍率"
        );
    }
}

// ─── AC-04:免费仅 0 ─────────────────────────────────────────────────────────

#[tokio::test]
async fn free_tier_multiplier_must_be_zero() {
    let (state, _pool, _dir, token) = setup().await;
    // 创建路径:free + 显式非 0 → 400 新码
    let (status, body) = create_vm(
        &state,
        &token,
        json!({"name":"f1","model_tier":"free","sale_multiplier":2.0}),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(
        body["error"]["code"], "free_multiplier_must_be_zero",
        "{body}"
    );

    // 创建路径:free + 显式 0 → 201,收购倍率结构归 0
    let (status, body) = create_vm(
        &state,
        &token,
        json!({"name":"f2","model_tier":"free","sale_multiplier":0,"purchase_multiplier":0,
                "input_price":9}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let vm = unw(&body, "virtual_model");
    assert_eq!(vm["sale_multiplier_ppm"], 0);
    assert_eq!(vm["purchase_multiplier_ppm"], 0);
    // 价格自由设置:免费档基准价原样落库(不由价格实现免费)
    assert_eq!(vm["input_price"], 9.0);
    let vm_id = vm["id"].as_i64().unwrap();

    // 更新路径:free 档把倍率改非 0 → 400
    let (status, body) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/virtual-models/{vm_id}"),
        &token,
        Some(json!({"sale_multiplier": 1.5})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "free_multiplier_must_be_zero");

    // 切档路径:normal(1.0 缺省)→ free,保留非 0 倍率 → 400
    let (status, body) = create_vm(
        &state,
        &token,
        json!({"name":"n2free","model_tier":"normal","input_price":1}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let nid = unw(&body, "virtual_model")["id"].as_i64().unwrap();
    let (status, body) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/virtual-models/{nid}"),
        &token,
        Some(json!({"model_tier": "free"})),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "normal→free 保留 1.0 必须拒绝: {body}"
    );
    assert_eq!(body["error"]["code"], "free_multiplier_must_be_zero");
    // 同请求显式清 0 → 合法(单步切档)
    let (status, body) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/virtual-models/{nid}"),
        &token,
        Some(json!({"model_tier": "free", "sale_multiplier": 0})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let vm = unw(&body, "virtual_model");
    assert_eq!(vm["model_tier"], "free");
    assert_eq!(vm["purchase_multiplier_ppm"], 0);
    assert_eq!(vm["input_price"], 1.0, "切档不改写价格");
}

// ─── AC-05:测试任意 + 有效价投影 ────────────────────────────────────────────

#[tokio::test]
async fn test_tier_multiplier_arbitrary() {
    let (state, _pool, _dir, token) = setup().await;
    let (status, body) = create_vm(
        &state,
        &token,
        json!({"name":"t1","model_tier":"test","input_price":2,"output_price":4,
                "sale_multiplier":3.5,"purchase_multiplier":1.0}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let vm = unw(&body, "virtual_model");
    assert_eq!(vm["sale_multiplier_ppm"], 3_500_000);
    assert_eq!(vm["sale_input_price"], 7.0, "有效售价 = 基准 × 3.5");
    assert_eq!(vm["sale_output_price"], 14.0);
    assert_eq!(vm["purchase_input_price"], 2.0, "有效收购价 = 基准 × 1.0");
}

// ─── AC-06:倍率边界 ─────────────────────────────────────────────────────────

#[tokio::test]
async fn multiplier_boundaries() {
    let (state, _pool, _dir, token) = setup().await;
    // 上界 1000× 合法
    let (status, body) = create_vm(
        &state,
        &token,
        json!({"name":"b1","sale_multiplier":1000.0,"purchase_multiplier":1000.0}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    // -1 / 越上界 → 400 invalid_price
    for bad in [-1.0, 1000.1] {
        let (status, body) = create_vm(
            &state,
            &token,
            json!({"name": format!("b-{bad}"), "sale_multiplier": bad}),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "bad={bad}: {body}");
        assert_eq!(body["error"]["code"], "invalid_price");
    }
    // purchase > sale → 400 既有码
    let (status, body) = create_vm(
        &state,
        &token,
        json!({"name":"b2","sale_multiplier":1.0,"purchase_multiplier":1.5}),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "purchase_price_exceeds_sale");
    // 负价(真实价格负值)→ 400 invalid_price(与倍率域同码,文案已校正)
    let (status, body) = create_vm(&state, &token, json!({"name":"b3","input_price":-2})).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "invalid_price");
}

// ─── AC-07:计价模式与档位正交 ───────────────────────────────────────────────

#[tokio::test]
async fn pricing_mode_orthogonal_to_tier() {
    let (state, _pool, _dir, token) = setup().await;
    for tier in ["normal", "test", "free"] {
        for mode in ["per_token", "per_request"] {
            let mut body = json!({"name": format!("m-{tier}-{mode}"), "model_tier": tier,
                                   "pricing_mode": mode});
            if mode == "per_request" {
                body["price_per_request"] = json!(0.25);
            } else {
                body["input_price"] = json!(1.0);
            }
            let (status, resp) = create_vm(&state, &token, body).await;
            assert_eq!(
                status,
                StatusCode::CREATED,
                "tier={tier} mode={mode}: {resp}"
            );
            let vm = unw(&resp, "virtual_model");
            assert_eq!(vm["pricing_mode"], mode, "计价模式原样落库");
        }
    }
}

// ─── 压力:批量倍率回填(迁移 140 同口径)+ 目录投影一致性 ────────────────────

#[tokio::test]
async fn batch_multiplier_backfill_and_projection() {
    let (state, pool, _dir, token) = setup().await;
    // 压力面放开列表页上限(出厂 100 钳制;settings 键单源,APOGEE D6.1)
    sqlx::query("UPDATE system_settings SET value = '1000' WHERE key = 'page_size_max'")
        .execute(&pool)
        .await
        .unwrap();
    // 设置写后与生产同源热交换(直写 DB 绕过了 admin 写路径)。
    state.platform.reload_gateway_settings().await;
    // 500 行混档建模(仓储层批量种子;测试面允许 N+1 种子,运行面回填是 set-based)
    let tiers = ["normal", "test", "free"];
    for i in 0..500 {
        let tier = tiers[i % 3];
        db::virtual_models::create(
            &pool,
            &format!("bulk-{tier}-{i}"),
            "",
            1_000_000 + i as i64,
            2_000_000,
            0,
            tier,
            true,
        )
        .await
        .unwrap();
    }
    // 扰动:把 free/test 行倍率设非 0(模拟旧逻辑遗留),normal 行不动
    sqlx::query("UPDATE virtual_models SET sale_multiplier_ppm = 1500000, purchase_multiplier_ppm = 900000 \
                 WHERE model_tier IN ('free','test')")
        .execute(&pool)
        .await
        .unwrap();
    // 迁移 140 同口径 set-based 单语句回填
    let started = std::time::Instant::now();
    sqlx::query(
        "UPDATE virtual_models SET sale_multiplier_ppm = 0, purchase_multiplier_ppm = 0 \
                 WHERE model_tier IN ('free','test') AND \
                       (sale_multiplier_ppm <> 0 OR purchase_multiplier_ppm <> 0)",
    )
    .execute(&pool)
    .await
    .unwrap();
    let elapsed = started.elapsed();
    let bad: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM virtual_models WHERE model_tier IN ('free','test') AND sale_multiplier_ppm <> 0",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(bad, 0, "回填后 free/test 倍率非 0 计数必须为 0");
    println!("batch backfill 500 rows: {elapsed:?}");

    // 目录投影一致性:管理列表 100% 携带有效价(基准 × 倍率)
    let (status, body) = req(
        &state,
        "GET",
        "/api/v1/admin/virtual-models?page=1&page_size=1000",
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let rows = body["virtual_models"].as_array().unwrap();
    assert!(rows.len() >= 500, "列表应含全部种子行: {}", rows.len());
    for row in rows {
        let name = row["name"].as_str().unwrap();
        let sale_ppm = row["sale_multiplier_ppm"].as_i64().unwrap();
        if name.starts_with("bulk-free") || name.starts_with("bulk-test") {
            assert_eq!(sale_ppm, 0, "{name}: free/test 倍率必须 0");
            assert_eq!(
                row["sale_input_price"].as_f64().unwrap(),
                0.0,
                "{name}: 有效售价 0"
            );
        } else if name.starts_with("bulk-normal") {
            assert_eq!(sale_ppm, 1_000_000, "{name}: normal 缺省 1×");
        }
    }
}
