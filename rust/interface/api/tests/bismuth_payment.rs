//! BISMUTH_V1 支付域集成验收(任务书 §10 AC-01..AC-19 的行为半区)。
//!
//! 判据纪律:量**结果**不量实现 —— mock PSP 收到的签名表单、钱包余额、
//! 通知 ack 体、重复通知的幂等成功、金额篡改的拒入,全部走
//! `build_app` + oneshot(与生产同一装配);签名在测试侧**独立复算**
//! (md5/hmac 直接用 crate 依赖,不走被测实现 ⇒ 金向量与行为判据互不回声)。

mod common;

use hermes_router_gateway::AppState;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use hmac::{Hmac, KeyInit, Mac};
use serde_json::{json, Value};
use sha2::Sha256;
use tower::ServiceExt;

use common::*;

const MASTER: &str = "0011223344556677889900aabbccddee0011223344556677889900aabbccddee";
const PSP_SECRET: &str = "psp-test-secret";

// ── 测试侧独立签名实现(与被测代码零共享) ─────────────────────────────────

fn canonical_of(pairs: &[(String, String)]) -> String {
    let mut parts: Vec<String> = pairs
        .iter()
        .filter(|(_, v)| !v.is_empty())
        .map(|(k, v)| format!("{k}={v}"))
        .collect();
    parts.sort();
    parts.join("&")
}

fn epay_sign(params: &[(String, String)], key: &str) -> String {
    let canon = canonical_of(
        &params
            .iter()
            .filter(|(k, _)| k != "sign" && k != "sign_type")
            .cloned()
            .collect::<Vec<_>>(),
    );
    use md5::{Digest, Md5};
    let mut h = Md5::new();
    h.update(canon.as_bytes());
    h.update(key.as_bytes());
    hex::encode(h.finalize())
}

fn gmpay_sign(pairs: &[(String, String)], key: &str) -> String {
    let canon = canonical_of(
        &pairs
            .iter()
            .filter(|(k, _)| k != "signature")
            .cloned()
            .collect::<Vec<_>>(),
    );
    let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(key.as_bytes()).unwrap();
    mac.update(canon.as_bytes());
    hex::encode(mac.finalize().into_bytes())
}

// ── mock PSP(GMPay 形态) ────────────────────────────────────────────────

async fn spawn_gmpay_mock(check_status: i64) -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    let seq_create = std::sync::Arc::new(AtomicU64::new(1));
    let seq_create = seq_create.clone();
    let app = axum::Router::new()
        .route(
            "/payments/gmpay/v1/order/create-transaction",
            axum::routing::post(move || async move {
                // trade_id 每次递增:部分唯一索引 (provider_id, provider_trade_no)
                // 会正确拒绝 PSP 重号(守卫自证)
                let trade_id = format!("PSP-TRADE-{}", seq_create.fetch_add(1, Ordering::SeqCst));
                axum::Json(json!({
                    "status_code": 200,
                    "message": "success",
                    "data": {
                        "trade_id": trade_id,
                        "order_id": "ignored-here",
                        "amount": 10,
                        "currency": "USD",
                        "actual_amount": 0.071,
                        "receive_address": "TTestAddress",
                        "token": "USDT",
                        "status": 1,
                        "expiration_time": 1779530812,
                        "payment_url": "/checkout/PSP-TRADE-CURRENT",
                    }
                }))
            }),
        )
        .route(
            "/pay/check-status/{trade_id}",
            axum::routing::get(move |trade_id: axum::extract::Path<String>| async move {
                axum::Json(json!({
                    "status_code": 200,
                    "message": "success",
                    "data": {"trade_id": trade_id.0, "status": check_status}
                }))
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}")
}

// ── 夹具 ─────────────────────────────────────────────────────────────────

struct Rig {
    state: AppState,
    pool: sqlx::SqlitePool,
    admin: String,
    user: String,
    _dir: tempfile::TempDir,
}

async fn rig(public_base: &str, psp_check_status: i64) -> (Rig, String) {
    let _ = tracing_subscriber::fmt::try_init(); // 资金路径故障可见(无订阅者时 tracing 静默)
    let (pool, dir) = setup_db().await;
    let mut cfg = test_config(&pool_path(&dir));
    cfg.public_base_url = Some(public_base.into());
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into());
    // WO-153 令②:收款总闸已退役(充值入口闸 = 唯一开关)⇒ 只开充值闸即可收单。
    // UNTRIHEXIUM_V1 令②:充/提出厂 = 停用(164 播种 'false';业主明令默认停用)
    // ⇒ 支付流程用例显式开闸(等价生产管理员动作;入口闸默认值判据住 settings_seed_parity)
    sqlx::query("UPDATE system_settings SET value = 'true' WHERE key = 'topup_enabled'")
        .execute(&pool)
        .await
        .unwrap();
    // mock PSP 回环地址(127.0.0.1)触发收银台 SSRF 守卫 ⇒ 用例显式豁免
    // (V-SM-19 的豁免键语义:显式管理员决定,不是静默放行)
    sqlx::query(
        "UPDATE system_settings SET value = 'true' WHERE key = 'payment_checkout_guard_bypassed'",
    )
    .execute(&pool)
    .await
    .unwrap();
    // WO-156:测试装置放开在途上限(缺省 1 会让「同一用户连建多单」的老用例撞闸;
    // 上限语义由 `user_payment_orders_list_cancel_and_pending_cap` 定向钉住)
    sqlx::query("UPDATE system_settings SET value = '10' WHERE key = 'payment_max_pending_orders'")
        .execute(&pool)
        .await
        .unwrap();
    let admin_row =
        hermes_router_gateway::db::users::register_auto(&pool, "root", Some("root@x.com"), "hash")
            .await
            .unwrap();
    let user_row = hermes_router_gateway::db::users::register_auto(
        &pool,
        "alice2",
        Some("alice2@x.com"),
        "hash",
    )
    .await
    .unwrap();
    let admin_id = admin_row.id.clone();
    let user_id = user_row.id.clone();
    let admin = state.platform.jwt.issue_access(&admin_id, 0, 900).unwrap();
    let user = state.platform.jwt.issue_access(&user_id, 0, 900).unwrap();
    let psp = spawn_gmpay_mock(psp_check_status).await;
    (
        Rig {
            state,
            pool,
            admin,
            user,
            _dir: dir,
        },
        psp,
    )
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
    let req = builder
        .header("content-type", "application/json")
        .body(Body::from(body.map(|b| b.to_string()).unwrap_or_default()))
        .unwrap();
    let resp = hermes_router_gateway::build_app(state.clone())
        .oneshot(req)
        .await
        .unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), 1 << 20)
        .await
        .unwrap();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes)
            .unwrap_or(Value::String(String::from_utf8_lossy(&bytes).into_owned()))
    };
    (status, body)
}

async fn code_of(body: &Value) -> String {
    body.get("error")
        .and_then(|e| e.get("code"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

async fn seed_provider(rig: &Rig, kind: &str, base: &str, enabled: bool) -> i64 {
    let (status, body) = req(
        &rig.state,
        "POST",
        "/api/v1/admin/payment-providers",
        Some(&rig.admin),
        Some(json!({
            "kind": kind,
            "name": format!("prov-{kind}"),
            "api_base_url": base,
            "pid": "1000",
            "secret": PSP_SECRET,
            "enabled": enabled,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "provider create: {body}");
    body["provider"]["id"].as_i64().unwrap()
}

/// 通知腿的 GET 请求(**不带 content-type** —— 通用 `req` 会给所有请求打 JSON 头,
/// 那会把「GET query 形态」的判据悄悄换成「POST JSON 形态」(EPay 回调恒 query,
/// 上游 `src/mq/worker.go:208`),用例必须打真形态)。
async fn req_get(state: &AppState, uri: &str, headers: &[(&str, &str)]) -> (StatusCode, Value) {
    let mut builder = Request::builder().method("GET").uri(uri);
    for (k, v) in headers {
        builder = builder.header(*k, *v);
    }
    let resp = hermes_router_gateway::build_app(state.clone())
        .oneshot(builder.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), 1 << 20)
        .await
        .unwrap();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes)
            .unwrap_or(Value::String(String::from_utf8_lossy(&bytes).into_owned()))
    };
    (status, body)
}

/// 最近一枚回调尝试的结局(台账面判据:被拒的原因要能归因,不许只知「失败了」)。
async fn last_attempt_outcome(rig: &Rig) -> String {
    sqlx::query_scalar::<_, String>(
        "SELECT outcome FROM payment_notify_attempts ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&rig.pool)
    .await
    .unwrap()
}

async fn create_order(rig: &Rig, provider_id: i64, amount_usd: f64) -> (StatusCode, Value) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let key = format!(
        "key-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::SeqCst)
    );
    create_order_with_key(rig, provider_id, amount_usd, &key).await
}

fn order_headers(no: &str) -> String {
    format!("/api/v1/payment/orders/{no}")
}

async fn create_order_with_key(
    rig: &Rig,
    provider_id: i64,
    amount_usd: f64,
    key: &str,
) -> (StatusCode, Value) {
    let body = json!({
        "provider_id": provider_id,
        "purpose": "topup",
        "amount_usd": amount_usd,
    });
    let req = Request::builder()
        .method("POST")
        .uri("/api/v1/payment/orders")
        .header("authorization", format!("Bearer {}", rig.user))
        .header("content-type", "application/json")
        .header("idempotency-key", key)
        .body(Body::from(body.to_string()))
        .unwrap();
    let resp = hermes_router_gateway::build_app(rig.state.clone())
        .oneshot(req)
        .await
        .unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), 1 << 20)
        .await
        .unwrap();
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    if status != StatusCode::CREATED {
        eprintln!("[debug] create_order status={status} body={body}");
    }
    (status, body)
}

async fn wallet_balance(rig: &Rig) -> f64 {
    let (status, body) = req(&rig.state, "GET", "/api/v1/wallet", Some(&rig.user), None).await;
    assert_eq!(status, StatusCode::OK);
    body["balance"].as_f64().unwrap()
}

// ── 验收用例 ─────────────────────────────────────────────────────────────

/// AC-01:总闸关 ⇒ 用户面 403 payment_disabled(出厂缺省;存量资金不受影响)。
#[tokio::test]
async fn payment_disabled_by_default() {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into());
    let user = hermes_router_gateway::db::users::register_auto(&pool, "u", Some("u@x.com"), "h")
        .await
        .unwrap();
    let token = state.platform.jwt.issue_access(&user.id, 0, 900).unwrap();
    let (status, body) = req(
        &state,
        "POST",
        "/api/v1/payment/orders",
        Some(&token),
        Some(json!({
            "provider_id": 1, "purpose": "topup", "amount_usd": 10
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    // WO-153 令②:总闸退役 ⇒ 出厂态(充值闸停用)的稳定码 = topup_disabled
    assert_eq!(code_of(&body).await, "topup_disabled");
}

/// AC-20(关闸的第二半):充值闸关闭必须让**后台对账也停摆**(WO-153 令② 后
/// 唯一开关 = `topup_enabled`)。只挡创建腿 = 「关闸」名不副实:存量单仍会在后台
/// 被结算,用户侧出现「闸已关却还在进账」的第三种状态。故:关闸 ⇒ sweep 零动作;
/// 开闸 ⇒ 同一笔单被结算。
#[tokio::test]
async fn disabled_gate_freezes_the_background_reconcile_leg() {
    // mock 的 check-status 恒「已付」(2)⇒ 开闸后 sweep 必然把它结算掉
    let (rig, psp) = rig("http://pay-merchant.test", 2).await;
    let provider_id = seed_provider(&rig, "gmpay", &psp, true).await;
    let (status, body) = create_order(&rig, provider_id, 10.0).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let topup_no = body["topup"]["topup_no"].as_str().unwrap().to_string();

    let set_gate = |on: bool| {
        let pool = rig.pool.clone();
        async move {
            sqlx::query("UPDATE system_settings SET value = ? WHERE key = 'topup_enabled'")
                .bind(if on { "true" } else { "false" })
                .execute(&pool)
                .await
                .unwrap();
        }
    };

    // 主动查询腿有 2 分钟的「给异步通知留窗」豁免(§7.9:创建 120s 内的单不进 probe
    // 集,否则与通知腿抢跑)⇒ 先把单回填到窗口外,让「可被对账」成为既定事实,
    // 于是 ① 的「不动」只可能来自闸,而 ② 的「动了」只可能来自闸的开。
    sqlx::query("UPDATE wallet_topups SET created_at = created_at - 300 WHERE topup_no = ?")
        .bind(&topup_no)
        .execute(&rig.pool)
        .await
        .unwrap();

    // ① 关闸:后台对账零动作(单仍 pending、余额零变)
    set_gate(false).await;
    hermes_router_gateway::api::platform::payments::payment_reconcile_sweep(&rig.state.platform)
        .await;
    let status1: String = sqlx::query_scalar("SELECT status FROM wallet_topups WHERE topup_no = ?")
        .bind(&topup_no)
        .fetch_one(&rig.pool)
        .await
        .unwrap();
    assert_eq!(status1, "pending", "关闸期间不得被后台结算");
    assert_eq!(wallet_balance(&rig).await, 0.0);

    // ② 开闸:同一笔单被对账结算(证明 ① 的「不动」是闸的作用,不是链路本身不通)
    set_gate(true).await;
    hermes_router_gateway::api::platform::payments::payment_reconcile_sweep(&rig.state.platform)
        .await;
    let status2: String = sqlx::query_scalar("SELECT status FROM wallet_topups WHERE topup_no = ?")
        .bind(&topup_no)
        .fetch_one(&rig.pool)
        .await
        .unwrap();
    assert_eq!(
        status2, "settled",
        "开闸后对账腿必须真的能结算(否则 ① 空转)"
    );
    assert_eq!(wallet_balance(&rig).await, 10.0);
}

/// AC-02/12/13 通道治理:创建/reveal/List 零密文;EPay 探测诚实 409(V192);
/// 非法 kind 拒;重名 409。
#[tokio::test]
async fn provider_crud_reveal_and_probe_honesty() {
    let (rig, _psp) = rig("http://pay-merchant.test", 1).await;
    let id = seed_provider(&rig, "epay", "http://127.0.0.1:1", true).await;
    // reveal 回明文
    let (status, body) = req(
        &rig.state,
        "POST",
        &format!("/api/v1/admin/payment-providers/{id}/reveal"),
        Some(&rig.admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["secret"].as_str().unwrap(), PSP_SECRET);
    // 列表零密钥材料
    let (_, body) = req(
        &rig.state,
        "GET",
        "/api/v1/admin/payment-providers",
        Some(&rig.admin),
        None,
    )
    .await;
    assert!(!body.to_string().contains("psp-test-secret"));
    assert!(!body.to_string().contains("secret_cipher"));
    // EPay probe = 诚实 409
    let (status, body) = req(
        &rig.state,
        "POST",
        &format!("/api/v1/admin/payment-providers/{id}/probe"),
        Some(&rig.admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(code_of(&body).await, "payment_probe_unsupported");
    // 非法 kind
    let (status, body) = req(
        &rig.state,
        "POST",
        "/api/v1/admin/payment-providers",
        Some(&rig.admin),
        Some(json!({"kind": "stripe", "name": "x", "api_base_url": "http://a", "pid": "1", "secret": "s"})),
    ).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(code_of(&body).await, "payment_invalid_provider");
    // EPay PID 必须数字(面板约定)
    let (status, body) = req(
        &rig.state,
        "POST",
        "/api/v1/admin/payment-providers",
        Some(&rig.admin),
        Some(json!({"kind": "epay", "name": "y", "api_base_url": "http://a", "pid": "abc", "secret": "s"})),
    ).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(code_of(&body).await, "payment_invalid_provider");
}

/// UNHEXTRIUM W5：通道级资产/币种写入期校验 —— 成对、归一、白名单、kind 约束。
#[tokio::test]
async fn provider_asset_and_currency_write_validation() {
    let (rig, _psp) = rig("http://pay-merchant.test", 1).await;

    // 只填 token = 400（旧形态静默两个都不发）
    let (status, body) = req(
        &rig.state,
        "POST",
        "/api/v1/admin/payment-providers",
        Some(&rig.admin),
        Some(json!({
            "kind": "gmpay", "name": "half", "api_base_url": "http://pay.test",
            "pid": "1000", "secret": PSP_SECRET, "token": "USDT"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(code_of(&body).await, "payment_invalid_asset");

    // 法币白名单外 = 400
    let (status, body) = req(
        &rig.state,
        "POST",
        "/api/v1/admin/payment-providers",
        Some(&rig.admin),
        Some(json!({
            "kind": "gmpay", "name": "eur", "api_base_url": "http://pay.test",
            "pid": "1000", "secret": PSP_SECRET, "currency": "eur"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(code_of(&body).await, "payment_invalid_currency");

    // 合法：CNY + token/network 成对，写入归一（token 大写 / network 小写）
    let (status, body) = req(
        &rig.state,
        "POST",
        "/api/v1/admin/payment-providers",
        Some(&rig.admin),
        Some(json!({
            "kind": "gmpay", "name": "cny-usdt", "api_base_url": "http://pay.test",
            "pid": "1000", "secret": PSP_SECRET, "currency": "cny",
            "token": " usdt ", "network": " TRON "
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["provider"]["currency"].as_str(), Some("cny"));
    assert_eq!(body["provider"]["token"].as_str(), Some("USDT"));
    assert_eq!(body["provider"]["network"].as_str(), Some("tron"));
    let id = body["provider"]["id"].as_i64().unwrap();

    // 仅改名称：资产轴保持（缺省 = 不动）
    let (status, body) = req(
        &rig.state,
        "PATCH",
        &format!("/api/v1/admin/payment-providers/{id}"),
        Some(&rig.admin),
        Some(json!({ "name": "renamed" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["provider"]["token"].as_str(), Some("USDT"));
    assert_eq!(body["provider"]["network"].as_str(), Some("tron"));
    assert_eq!(body["provider"]["currency"].as_str(), Some("cny"));
}

/// AC-03/06/08/09:EPay 全链 —— 创建(签名 URL)→ 通知(独立复算 MD5 验签)
/// → 入账恰一次 → 重复通知幂等成功 → 金额篡改拒入。
#[tokio::test]
async fn epay_end_to_end_settles_once_and_rejects_tampering() {
    let (rig, _psp) = rig("http://pay-merchant.test", 1).await;
    let provider_id = seed_provider(&rig, "epay", "http://pay.test", true).await;
    // 创建:Idempotency-Key 必填
    let (status, _) = req(
        &rig.state,
        "POST",
        "/api/v1/payment/orders",
        Some(&rig.user),
        Some(json!({
            "provider_id": provider_id, "purpose": "topup", "amount_usd": 10
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "缺幂等键必须拒");
    let (status, body) = create_order_with_key(&rig, provider_id, 10.0, "key-1").await;
    assert_eq!(status, StatusCode::CREATED);
    common::assert_envelope(&body, "topup");
    let checkout = body["topup"]["checkout_url"].as_str().unwrap();
    assert!(checkout.contains("sign="), "EPay checkout = 完整签名 URL");
    assert!(checkout.contains("currency=usd"), "币种单轨(V193)");
    assert!(checkout.contains("money=10"), "金额串化 = 最短精确十进制");
    let topup_no = body["topup"]["topup_no"].as_str().unwrap().to_string();
    assert_eq!(topup_no.len(), 32, "V194:UUIDv7 去连字符");

    // 通知(独立复算签名;money 以上游 %.4f 形态出站)
    let trade_no = "20260523171652123456001";
    let mut params: Vec<(String, String)> = vec![
        ("pid".into(), "1000".into()),
        ("trade_no".into(), trade_no.into()),
        ("out_trade_no".into(), topup_no.clone()),
        ("type".into(), "alipay".into()),
        ("name".into(), "VIP".into()),
        ("money".into(), "10.0000".into()),
        ("trade_status".into(), "TRADE_SUCCESS".into()),
    ];
    let sign = epay_sign(&params, PSP_SECRET);
    params.push(("sign".into(), sign));
    let query: String = params
        .iter()
        .map(|(k, v)| format!("{k}={}", urlencoding_of(v)))
        .collect::<Vec<_>>()
        .join("&");
    let resp = hermes_router_gateway::build_app(rig.state.clone())
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/payments/notify/{provider_id}?{query}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(resp.into_body(), 4096).await.unwrap();
    assert_eq!(bytes.as_ref(), b"success", "ack 文本单源(V190)");
    assert_eq!(wallet_balance(&rig).await, 10.0);

    // 重复通知 = 幂等成功,余额零变(AC-08/V191)
    let resp = hermes_router_gateway::build_app(rig.state.clone())
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/payments/notify/{provider_id}?{query}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(wallet_balance(&rig).await, 10.0);

    // 篡改金额(合法重签,0.01)⇒ 验签过、金额等值闸拒(V183)⇒ 409 + 余额零变
    let (status2, body2) = create_order(&rig, provider_id, 10.0).await;
    assert_eq!(status2, StatusCode::CREATED);
    let topup_no2 = body2["topup"]["topup_no"].as_str().unwrap().to_string();
    let mut tampered: Vec<(String, String)> = vec![
        ("pid".into(), "1000".into()),
        ("trade_no".into(), "TAMPER-1".into()),
        ("out_trade_no".into(), topup_no2.clone()),
        ("type".into(), "alipay".into()),
        ("name".into(), "VIP".into()),
        ("money".into(), "0.0100".into()),
        ("trade_status".into(), "TRADE_SUCCESS".into()),
    ];
    let bad = epay_sign(&tampered, PSP_SECRET);
    tampered.push(("sign".into(), bad));
    let query: String = tampered
        .iter()
        .map(|(k, v)| format!("{k}={}", urlencoding_of(v)))
        .collect::<Vec<_>>()
        .join("&");
    let resp = hermes_router_gateway::build_app(rig.state.clone())
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/payments/notify/{provider_id}?{query}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::CONFLICT,
        "重签篡改金额 = 验签过、金额等值闸拒(V183)"
    );
    assert_eq!(wallet_balance(&rig).await, 10.0);

    // 本人状态查询;他人单同码防枚举(AC-03)
    let (status, body) = req(
        &rig.state,
        "GET",
        &order_headers(&topup_no),
        Some(&rig.user),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["topup"]["status"].as_str().unwrap(), "settled");
    let (status, body) = req(
        &rig.state,
        "GET",
        &order_headers("f".repeat(32).as_str()),
        Some(&rig.user),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(code_of(&body).await, "payment_order_not_found");
}

fn urlencoding_of(v: &str) -> String {
    // query 串构造(本测试只含 URL 安全字符;含 & 的值不存在于判据集)
    v.replace(' ', "%20")
}

/// AC-07/10/18:GMPay 全链 —— 出站创建打 mock PSP(签名表单)、JSON 通知验签入账、
/// 主动对账腿补结算(通知丢失形态)。
#[tokio::test]
async fn gmpay_end_to_end_with_mock_psp_and_reconcile() {
    let (rig, psp) = rig("http://pay-merchant.test", 1).await; // check-status = 1(未付)
    let provider_id = seed_provider(&rig, "gmpay", &psp, true).await;
    let (status, body) = create_order(&rig, provider_id, 10.0).await;
    assert_eq!(status, StatusCode::CREATED);
    let checkout = body["topup"]["checkout_url"].as_str().unwrap();
    assert!(
        checkout.contains("/checkout/PSP-TRADE-"),
        "相对 payment_url 以通道 base 拼接"
    );
    let topup_no = body["topup"]["topup_no"].as_str().unwrap().to_string();

    // JSON 通知(HMAC;amount = JSON 数字 100 ⇒ "100",签名按标量形态复算)
    let amount = 10.0;
    let pairs: Vec<(String, String)> = vec![
        ("pid".into(), "1000".into()),
        ("trade_id".into(), "PSP-TRADE-REPLAY".into()),
        ("order_id".into(), topup_no.clone()),
        ("amount".into(), format!("{amount:.0}")),
        ("actual_amount".into(), "0.071".into()),
        ("receive_address".into(), "TTestAddress".into()),
        ("token".into(), "USDT".into()),
        ("block_transaction_id".into(), "0xabc".into()),
        ("status".into(), "2".into()),
    ];
    let signature = gmpay_sign(&pairs, PSP_SECRET);
    let mut obj = serde_json::Map::new();
    for (k, v) in &pairs {
        obj.insert(
            k.clone(),
            if k == "amount" {
                json!(amount)
            } else {
                json!(v)
            },
        );
    }
    obj.insert("signature".into(), json!(signature));
    let resp = hermes_router_gateway::build_app(rig.state.clone())
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/payments/notify/{provider_id}"))
                .header("content-type", "application/json")
                .body(Body::from(Value::Object(obj).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(wallet_balance(&rig).await, 10.0);

    // 通知丢失形态 = 对账腿:第二笔单在 PSP 侧已付(check-status 翻 2)⇒
    // 管理端 reconcile 主动补结算(AC-18)
    let (rig2_state, rig2) = {
        // 复用同一 rig;再创建一笔单(mock create 恒 200)
        let (status, body) = create_order(&rig, provider_id, 5.0).await;
        assert_eq!(status, StatusCode::CREATED);
        let id = body["topup"]["topup_no"].as_str().unwrap().to_string();
        (rig.state.clone(), id)
    };
    // flip mock:重新起一台 check-status=2 的 PSP 并把通道指向它
    let psp2 = spawn_gmpay_mock(2).await;
    sqlx::query("UPDATE payment_providers SET api_base_url = ? WHERE id = ?")
        .bind(&psp2)
        .bind(provider_id)
        .execute(&rig.pool)
        .await
        .unwrap();
    let order_row: i64 = sqlx::query_scalar("SELECT id FROM wallet_topups WHERE topup_no = ?")
        .bind(&rig2)
        .fetch_one(&rig.pool)
        .await
        .unwrap();
    let (status, body) = req(
        &rig2_state,
        "POST",
        &format!("/api/v1/admin/payment-orders/{order_row}/reconcile"),
        Some(&rig.admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body["settled"].as_bool().unwrap());
    assert_eq!(wallet_balance(&rig).await, 15.0);
    let _ = rig2_state; // 命名消除未用告警
}

/// AC-14/15:未注册通道 404;错误子路径回 JSON(非 SPA HTML 200)。
#[tokio::test]
async fn notify_unknown_provider_and_unknown_path() {
    let (rig, _psp) = rig("http://pay-merchant.test", 1).await;
    let (status, body) = req(&rig.state, "GET", "/payments/notify/99999?x=1", None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(code_of(&body).await, "payment_provider_not_found");
    let resp = hermes_router_gateway::build_app(rig.state.clone())
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/payments/notify/99999/typo")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    let content_type = resp
        .headers()
        .get("content-type")
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert!(
        content_type.starts_with("application/json"),
        "V-004:未知子路径 = JSON 404 非 SPA HTML"
    );
}

/// AC-19:手工补单四重约束(force 显式 + 金额必须等于冻结报价 + admin_events)。
#[tokio::test]
async fn manual_settle_requires_force_and_honors_frozen_amount() {
    let (rig, _psp) = rig("http://pay-merchant.test", 1).await;
    let provider_id = seed_provider(&rig, "epay", "http://pay.test", true).await;
    let (status, body) = create_order(&rig, provider_id, 10.0).await;
    assert_eq!(status, StatusCode::CREATED);
    let topup_no = body["topup"]["topup_no"].as_str().unwrap().to_string();
    let order_row: i64 = sqlx::query_scalar("SELECT id FROM wallet_topups WHERE topup_no = ?")
        .bind(&topup_no)
        .fetch_one(&rig.pool)
        .await
        .unwrap();
    // 无 force = 拒
    let (status, body) = req(
        &rig.state,
        "POST",
        &format!("/api/v1/admin/payment-orders/{order_row}/settle-manual"),
        Some(&rig.admin),
        Some(json!({"provider_trade_no": "MANUAL-1"})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(code_of(&body).await, "payment_manual_confirm_required");
    // force = 结算;金额 = 库内冻结报价(接口根本不收金额 ⇒ 结构上不可能补错额)
    let (status, body) = req(
        &rig.state,
        "POST",
        &format!("/api/v1/admin/payment-orders/{order_row}/settle-manual"),
        Some(&rig.admin),
        Some(json!({"provider_trade_no": "MANUAL-1", "force": true})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(wallet_balance(&rig).await, 10.0);
    // admin_events 留痕(管理台写审计中间件单点,ops.rs:614)
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM admin_events WHERE path = ?")
        .bind(format!(
            "/api/v1/admin/payment-orders/{order_row}/settle-manual"
        ))
        .fetch_one(&rig.pool)
        .await
        .unwrap();
    assert!(n >= 1, "手工补单必须留审计痕");
    // 已结算单再补 = 拒
    let (status, _) = req(
        &rig.state,
        "POST",
        &format!("/api/v1/admin/payment-orders/{order_row}/settle-manual"),
        Some(&rig.admin),
        Some(json!({"provider_trade_no": "MANUAL-2", "force": true})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
}

/// AC-11:主密钥轮换覆盖第五密文域 —— 轮换后 reveal 仍可解密(V189/R-04)。
#[tokio::test]
async fn rotate_secret_covers_payment_domain() {
    let (rig, _psp) = rig("http://pay-merchant.test", 1).await;
    let provider_id = seed_provider(&rig, "gmpay", "http://127.0.0.1:1", true).await;
    let new_secret = "fedcba98765432100123456789abcdeffedcba98765432100123456789abcdef";
    let (status, body) = req(
        &rig.state,
        "POST",
        "/api/v1/admin/rotate-secret",
        Some(&rig.admin),
        Some(json!({"old_secret": MASTER, "new_secret": new_secret})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["rotated"]["payment_providers"].as_u64().unwrap(),
        1,
        "RotateReport 第五域必须计数"
    );
    let (status, body) = req(
        &rig.state,
        "POST",
        &format!("/api/v1/admin/payment-providers/{provider_id}/reveal"),
        Some(&rig.admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "轮换后第五域必须仍可解密: {body}");
    assert_eq!(body["secret"].as_str().unwrap(), PSP_SECRET);
}

/// TL-02(行为判据,不是数字段):主密钥轮换必须**同时**重密封支付通道的两枚密文列。
///
/// 只换 `secret_cipher` 的后果 = 「入账腿活、签名腿死」的半坏态:轮换报告非零、
/// reveal 仍正常、日志无声,直到第一笔人民币建单去签名才 5xx —— 最难查的那类缺陷。
/// 判据因此打在**轮换后的业务能力**上:换钥后 Native 建单仍可出门(mock 侧独立验签)、
/// 通知仍可解密入账(APIv3 密钥列也被换过)。
#[tokio::test]
async fn rotate_secret_reseals_both_payment_cipher_columns() {
    let (rig, _) = rig("http://pay-merchant.test", 1).await;
    let base = spawn_wechat_mock().await;
    let provider_id = seed_wechat_provider(&rig, &base).await;
    set_cny_rate(&rig, 7_150_000).await;

    let new_secret = "fedcba98765432100123456789abcdeffedcba98765432100123456789abcdef";
    let (status, body) = req(
        &rig.state,
        "POST",
        "/api/v1/admin/rotate-secret",
        Some(&rig.admin),
        Some(json!({"old_secret": MASTER, "new_secret": new_secret})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "rotate: {body}");
    assert_eq!(body["rotated"]["payment_providers"].as_u64().unwrap(), 1);

    // ① 签名腿:私钥列若没被重密封,这里会拿不到可解析的 PEM ⇒ 建单 5xx
    let (status, body) = create_order(&rig, provider_id, 10.0).await;
    assert_eq!(status, StatusCode::CREATED, "轮换后 Native 建单: {body}");
    assert_eq!(body["topup"]["checkout_kind"], "qrcode");

    // ② 入账腿:APIv3 密钥列若没被重密封,通知解不开 ⇒ 非 2xx 且零动账
    seed_wechat_topup(&rig, provider_id).await;
    let (status, ack) = req(
        &rig.state,
        "POST",
        &format!("/payments/notify/{provider_id}"),
        None,
        Some(wechat_envelope(WX_NOTIFY_CIPHER)),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "轮换后通知解密: {ack}");
    assert_eq!(ack["code"], "SUCCESS");
    assert_eq!(wallet_balance(&rig).await, 10.0, "两列都换新后必须仍能入账");

    // ③ 旧钥不得再解(violation 面):用旧 master 直解密文必失败
    let cipher: Vec<u8> =
        sqlx::query_scalar("SELECT secret_cipher FROM payment_providers WHERE id = ?")
            .bind(provider_id)
            .fetch_one(&rig.pool)
            .await
            .unwrap();
    assert!(
        hermes_router_platform::crypto::payment_secret::decrypt(MASTER, provider_id, &cipher)
            .is_err(),
        "轮换后旧主密钥必须解不开"
    );
}

// ─── TELLUR_V1 批次三:支付宝电脑网站支付(签名即创建 + 查单金额闸)────────────

/// mock 支付宝网关:只实现 `alipay.trade.query`(建单腿是本地 BuildURL,零往返)。
/// `total_amount` 由参数钉死 ⇒ 「应答少报一分」这条伪造/错配形态可测。
async fn spawn_alipay_mock(total_amount: &str, trade_status: &str) -> String {
    let total = total_amount.to_string();
    let status = trade_status.to_string();
    let app = axum::Router::new().route(
        "/gateway.do",
        axum::routing::post(move |form: String| {
            let total = total.clone();
            let status = status.clone();
            async move {
                let query: std::collections::HashMap<String, String> =
                    url::form_urlencoded::parse(form.as_bytes())
                        .map(|(k, v)| (k.into_owned(), v.into_owned()))
                        .collect();
                let method = query.get("method").map(String::as_str).unwrap_or_default();
                if method != "alipay.trade.query" {
                    return (
                        StatusCode::BAD_REQUEST,
                        axum::Json(json!({"error_response": {"code": "40002", "msg": "Invalid Arguments"}})),
                    );
                }
                let out_trade_no = query
                    .get("biz_content")
                    .and_then(|b| serde_json::from_str::<Value>(b).ok())
                    .and_then(|b| b["out_trade_no"].as_str().map(str::to_string))
                    .unwrap_or_default();
                // 探测腿打的是不存在的单号 ⇒ 如实回业务码(真支付宝即 40004/
                // ACQ.TRADE_NOT_EXIST)。判据要的是「服务可达而单不在」这一格。
                if out_trade_no == "__probe__" {
                    return (
                        StatusCode::OK,
                        axum::Json(json!({"error_response": {
                            "code": "40004",
                            "msg": "Business Failed",
                            "sub_code": "ACQ.TRADE_NOT_EXIST",
                            "sub_msg": "交易不存在",
                        }})),
                    );
                }
                (
                    StatusCode::OK,
                    axum::Json(json!({
                        "alipay_trade_query_response": {
                            "code": "10000",
                            "msg": "Success",
                            "trade_no": "2026100422001",
                            "out_trade_no": out_trade_no,
                            "buyer_logon_id": "t***@test.com",
                            "trade_status": status,
                            "total_amount": total,
                            "receipt_amount": total,
                        },
                        "sign": "mock-response-signature",
                    })),
                )
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}")
}

/// 支付宝通道建档(应用私钥 + `params.app_id` + 支付宝公钥落 `secret` 位)。
async fn seed_alipay_provider(rig: &Rig, base: &str) -> i64 {
    let (status, body) = req(
        &rig.state,
        "POST",
        "/api/v1/admin/payment-providers",
        Some(&rig.admin),
        Some(json!({
            "kind": "alipay",
            "name": "prov-alipay",
            "api_base_url": base,
            "pid": "2088100",
            // 通知验签用公钥(非私密,但同样入库加密 —— 与发件池同规)
            "secret": ALI_PUBLIC_PEM,
            "private_key": ALI_PRIVATE_PEM.replace("TESTING KEY", "PRIVATE KEY"),
            "params": {"app_id": "2021001"},
            "enabled": true,
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "alipay provider create: {body}"
    );
    assert_eq!(body["provider"]["currency"], "cny");
    // 回读形态 = **对象**(与写侧 `params_of` 对称)。原样吐 TEXT 就是把二次解析
    // 外包给调用方 ⇒ 前端得自己写第二份 JSON.parse,建档与回读成两把尺。
    assert_eq!(body["provider"]["params"]["app_id"], "2021001");
    assert_eq!(body["provider"]["has_private_key"], true);
    body["provider"]["id"].as_i64().unwrap()
}

/// 支付宝侧测试密钥(PEM 与 `payment::alipay` 单测同源;OpenSSL 生成,脚本写入)。
const ALI_PRIVATE_PEM: &str = "-----BEGIN TESTING KEY-----
MIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQC3DlOkaweX3TRY
ZCAExU+tI6GjMBgO1dcF4ojVa30GCsagebI7wo9Ls0Gvtd2lEXqANEEP+fNZiWwC
VNlxNFPyysOHUgCKWPAgvi9EXC8YUKSxUHK9KHnapKUIfteHzo4hZO05rvDtJXP3
ox/r88rU42st7GYStXX02wWwu/s1bipixBoFN5JWvGytyLCk52e80tb/WRI1V0J1
AbkgzuF5Qxd15BvwHUtddnBqBrovtdCMgxKNFell7YVB5w8o8FdaGTaY1Ox3j1fD
wUtDTZ6OI0WydtQzD92nJjZGLjk8AKaFZ2lGWwYxtXB18FhnP1SNulvrNjV8kboS
TjlFVZZRAgMBAAECggEABTLjtrtwbYRzgGAllaUZ6G+m30jWIhO6Jdlja/Y/yHxl
XDjgkjhqE+sNHkWivBWlPj9dqqu9WMlhlyZcP44OJUrTZ0Qxrjws460rD/yzPLRL
nRqNC6i63zYGVtmtWtbHrBSe9SCuCHokE0Aff7a+h7HGwTjhxD3BkhjnTjfkgEWq
maqBPFiAKi2twnsAUhZetsUIp9DEy+p6xDnDJyB9WkueaBbzFL+ROPLBH/bNhJaX
4gBdvHBLbAAz1/mUOuu72KNLK19o4g9KCqqrL//j4ysO+X25pXqfue3qsNoBImxK
E2/3WMYdjWLSpzjLGAUOIqPllW0BC78vTmbJRIE87QKBgQDq7er19YgKXZsXbtI5
JpGDkrQed1zhfM8Yzh3k7OCQsrLuB/h/2238wsLLtu7EdQKqvtDY7SJd34FCvMgc
JVzUA0GcbcM0UlC/WYV3GqKq+4whHr2wvZSJbU5bkGBrYh5C137WSXHlOSTaBvo/
a5e1PG9YFubZVKgY8EAY/G8prQKBgQDHeV9lNTyLa+VoV6ZpChYZX8L9mRXKxt32
u7Bwdzz1PJP8N9oMs1Gt6zOMHkh69CSFR2vFXCOQ/HOAj7jmOPta2cwcDcMLZZ/2
DYBhDCbKBuO772bel1B02bdPIw3dv0fK1sl8KEalmHl5pYnX0FfK0pzJiTMzwLly
s2PTbXN7tQKBgAdo15dIVjEVgLW9fg3lZIOE1f97/kbyW8nJfnHg8rg9mp0dTT4j
GpX1QpWQQHmbwyjFeerNl97kFLyZHaqdlw7sx136rERzMC7I0QfPpD/GTUYiJRN0
90FaXDVRGWlpn9C14T8688eqBLqHq87iQtepf02E82T5YY/fy/W9yHfFAoGAE2sx
ajzghAIg9yNxQ9CDjjzQUrfQc0kg2qAy8P/qo0UecvNM+ueKEBBRmFZqX+3ckEz/
pNrva3HoHJ/hNChf79w8Do8Yacee5ukxkkEIlapOCUGpFgpM/tMjEUUsWGYCqzB1
tOyG1CAf00PWQ3g407nlIYmFvogIha4JDdAd6fECgYEA6sq6XsfxmaWUB2y0dTTN
mSwKvgXig/7YP/Ar37MMMQday0/INx6XTKwpsE1/dCAa81C1nTbcuWImYItPBn1d
JkJN21UwoefeL2GgDv/3K1AQSlMa194LBlxabxhim2ey0YHonSBWqRBWCh3k4ITc
ok3aoQnZg9/JVLiUy1pK4co=
-----END TESTING KEY-----
";
const ALI_PUBLIC_PEM: &str = "-----BEGIN PUBLIC KEY-----
MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEAtw5TpGsHl900WGQgBMVP
rSOhozAYDtXXBeKI1Wt9BgrGoHmyO8KPS7NBr7XdpRF6gDRBD/nzWYlsAlTZcTRT
8srDh1IAiljwIL4vRFwvGFCksVByvSh52qSlCH7Xh86OIWTtOa7w7SVz96Mf6/PK
1ONrLexmErV19NsFsLv7NW4qYsQaBTeSVrxsrciwpOdnvNLW/1kSNVdCdQG5IM7h
eUMXdeQb8B1LXXZwaga6L7XQjIMSjRXpZe2FQecPKPBXWhk2mNTsd49Xw8FLQ02e
jiNFsnbUMw/dpyY2Ri45PACmhWdpRlsGMbVwdfBYZz9Ujbpb6zY1fJG6Ek45RVWW
UQIDAQAB
-----END PUBLIC KEY-----
";

/// AC-33:电脑网站支付 = **本地 BuildURL**(签名即创建,零服务端往返),且签出的
/// URL 必须能被独立解析回同一份参数(biz_content 里的金额是「元两位小数」)。
#[tokio::test]
async fn alipay_create_is_local_signed_url() {
    let (rig, _) = rig("http://pay-merchant.test", 1).await;
    let base = spawn_alipay_mock("71.50", "TRADE_SUCCESS").await;
    let provider_id = seed_alipay_provider(&rig, &base).await;
    set_cny_rate(&rig, 7_150_000).await;

    // ASTATINE_V1 D4（令④）：编辑回填必须同时回读 secret 与 private_key。
    let (status, creds) = req(
        &rig.state,
        "POST",
        &format!("/api/v1/admin/payment-providers/{provider_id}/reveal"),
        Some(&rig.admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{creds}");
    assert_eq!(
        creds["secret"].as_str().unwrap().trim(),
        ALI_PUBLIC_PEM.trim()
    );
    assert!(
        creds["private_key"]
            .as_str()
            .is_some_and(|p| p.contains("BEGIN PRIVATE KEY")),
        "private_key 必须可回读: {creds}"
    );

    let (status, body) = create_order(&rig, provider_id, 10.0).await;
    assert_eq!(status, StatusCode::CREATED, "alipay create: {body}");
    assert_eq!(body["topup"]["checkout_kind"], "redirect");
    assert_eq!(body["topup"]["provider_amount"], 71.5);
    let url = body["topup"]["checkout_url"].as_str().unwrap();
    let parsed = reqwest::Url::parse(url).unwrap();
    assert_eq!(parsed.path(), "/gateway.do");
    let query: Vec<(String, String)> = parsed.query_pairs().into_owned().collect();
    let get = |k: &str| {
        query
            .iter()
            .find(|(q, _)| q == k)
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    };
    assert_eq!(get("method"), "alipay.trade.page.pay");
    assert_eq!(get("sign_type"), "RSA2");
    assert_eq!(get("app_id"), "2021001");
    assert!(get("sign").len() > 200, "RSA2 签名必是 344 字符 base64");
    let biz: Value = serde_json::from_str(&get("biz_content")).unwrap();
    assert_eq!(biz["total_amount"], "71.50", "元两位小数(禁浮点串)");
    assert_eq!(biz["product_code"], "FAST_INSTANT_TRADE_PAY");
    assert_eq!(
        biz["out_trade_no"].as_str().unwrap(),
        body["topup"]["topup_no"].as_str().unwrap()
    );
    // 建单期无支付宝交易号(查单以我方单号寻址 ⇒ 对账不受影响)
    assert!(body["topup"]
        .get("provider_trade_no")
        .map(|v| v.is_null())
        .unwrap_or(true));
}

/// 查单金额闸:应答少报一分 ⇒ 拒结算、零动账(V183 的出站半区 ——
/// `settle_manual` 的等值判定是行内自洽的,唯一外部约束就在这道闸上)。
#[tokio::test]
async fn alipay_reconcile_requires_amount_equality() {
    let (rig, _) = rig("http://pay-merchant.test", 1).await;
    let short = spawn_alipay_mock("71.49", "TRADE_SUCCESS").await;
    let provider_id = seed_alipay_provider(&rig, &short).await;
    set_cny_rate(&rig, 7_150_000).await;
    let (status, body) = create_order(&rig, provider_id, 10.0).await;
    assert_eq!(status, StatusCode::CREATED, "create: {body}");
    let row_id: i64 = sqlx::query_scalar("SELECT id FROM wallet_topups WHERE topup_no = ?")
        .bind(body["topup"]["topup_no"].as_str().unwrap())
        .fetch_one(&rig.pool)
        .await
        .unwrap();

    let (status, out) = req(
        &rig.state,
        "POST",
        &format!("/api/v1/admin/payment-orders/{row_id}/reconcile"),
        Some(&rig.admin),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_GATEWAY, "错额应答: {out}");
    assert_eq!(out["error"]["code"], "payment_response_unrecognized");
    assert_eq!(
        wallet_balance(&rig).await,
        0.0,
        "应答金额与冻结额不等 ⇒ 绝不入账"
    );
    let status_col: String = sqlx::query_scalar("SELECT status FROM wallet_topups WHERE id = ?")
        .bind(row_id)
        .fetch_one(&rig.pool)
        .await
        .unwrap();
    assert_eq!(status_col, "pending", "被拒的查单不得改单态(幂等可重试)");
}

/// 查单成功态 + 金额等值 ⇒ 结算并回填支付宝交易号(建单期无号 ⇒ 这一列只能由此回填)。
#[tokio::test]
async fn alipay_reconcile_settles_and_records_trade_no() {
    let (rig, _) = rig("http://pay-merchant.test", 1).await;
    let ok = spawn_alipay_mock("71.50", "TRADE_SUCCESS").await;
    let provider_id = seed_alipay_provider(&rig, &ok).await;
    set_cny_rate(&rig, 7_150_000).await;
    let (status, body) = create_order(&rig, provider_id, 10.0).await;
    assert_eq!(status, StatusCode::CREATED, "create: {body}");
    let row_id: i64 = sqlx::query_scalar("SELECT id FROM wallet_topups WHERE topup_no = ?")
        .bind(body["topup"]["topup_no"].as_str().unwrap())
        .fetch_one(&rig.pool)
        .await
        .unwrap();

    let (status, out) = req(
        &rig.state,
        "POST",
        &format!("/api/v1/admin/payment-orders/{row_id}/reconcile"),
        Some(&rig.admin),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "reconcile: {out}");
    assert_eq!(out["settled"], true);
    assert_eq!(
        wallet_balance(&rig).await,
        10.0,
        "入账额仍是冻结的 USD,与应答报的元无关"
    );
    let trade_no: Option<String> =
        sqlx::query_scalar("SELECT provider_trade_no FROM wallet_topups WHERE id = ?")
            .bind(row_id)
            .fetch_one(&rig.pool)
            .await
            .unwrap();
    assert_eq!(trade_no.as_deref(), Some("2026100422001"));
}

/// 未支付态应答(`WAIT_BUYER_PAY`)⇒ `settled:false` 且零动账(不伪装成失败,也不结算)。
#[tokio::test]
async fn alipay_reconcile_of_unpaid_order_has_no_side_effects() {
    let (rig, _) = rig("http://pay-merchant.test", 1).await;
    let base = spawn_alipay_mock("71.50", "WAIT_BUYER_PAY").await;
    let provider_id = seed_alipay_provider(&rig, &base).await;
    set_cny_rate(&rig, 7_150_000).await;
    let (status, body) = create_order(&rig, provider_id, 10.0).await;
    assert_eq!(status, StatusCode::CREATED, "create: {body}");
    let row_id: i64 = sqlx::query_scalar("SELECT id FROM wallet_topups WHERE topup_no = ?")
        .bind(body["topup"]["topup_no"].as_str().unwrap())
        .fetch_one(&rig.pool)
        .await
        .unwrap();
    let (status, out) = req(
        &rig.state,
        "POST",
        &format!("/api/v1/admin/payment-orders/{row_id}/reconcile"),
        Some(&rig.admin),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "unpaid reconcile: {out}");
    assert_eq!(out["settled"], false);
    assert_eq!(wallet_balance(&rig).await, 0.0);
}

/// 探测腿:业务码非 10000(单不存在)= 服务可达 ⇒ `ok:true` + 码位如实回显;
/// 缺应用私钥的通道必须写入期即拒(四件不齐不进生产)。
#[tokio::test]
async fn alipay_probe_reports_business_code_and_create_validates_material() {
    let (rig, _) = rig("http://pay-merchant.test", 1).await;
    let base = spawn_alipay_mock("71.50", "TRADE_SUCCESS").await;
    let provider_id = seed_alipay_provider(&rig, &base).await;
    // 探测以不存在的单号寻址 ⇒ 支付宝回业务码 40004(服务在,单不在)
    let (status, body) = req(
        &rig.state,
        "POST",
        &format!("/api/v1/admin/payment-providers/{provider_id}/probe"),
        Some(&rig.admin),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "alipay probe: {body}");
    assert_eq!(body["ok"], true);
    assert_eq!(body["probe_code"], 40004, "支付宝业务码必须能原样回显");

    let no_key = json!({"kind":"alipay","name":"a-nokey","api_base_url":base,"pid":"2088100",
                        "secret":ALI_PUBLIC_PEM,"params":{"app_id":"2021001"}});
    let (status, out) = req(
        &rig.state,
        "POST",
        "/api/v1/admin/payment-providers",
        Some(&rig.admin),
        Some(no_key),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "缺私钥建档: {out}");
    assert_eq!(out["error"]["code"], "payment_invalid_provider");

    // 支付宝的身份位是 `params.app_id`,适配器零消费 `cfg.pid` ⇒ 缺 pid 建档应当**成功**
    // (强填一个永不发声的数 = 让管理员编造假事实);缺 app_id 才是缺件。
    // 与微信侧的不对称(`w-nopid` ⇒ 400)互为判据:两侧的「必填」都跟着适配器读谁走。
    let pem = ALI_PRIVATE_PEM.replace("TESTING KEY", "PRIVATE KEY");
    let no_pid = json!({"kind":"alipay","name":"a-nopid","api_base_url":base,
                        "secret":ALI_PUBLIC_PEM,"private_key":pem,
                        "params":{"app_id":"2021001"}});
    let (status, out) = req(
        &rig.state,
        "POST",
        "/api/v1/admin/payment-providers",
        Some(&rig.admin),
        Some(no_pid),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "alipay 无 pid 应可建档: {out}");
    let no_app = json!({"kind":"alipay","name":"a-noapp","api_base_url":base,
                        "secret":ALI_PUBLIC_PEM,"private_key":pem,"params":{}});
    let (status, out) = req(
        &rig.state,
        "POST",
        "/api/v1/admin/payment-providers",
        Some(&rig.admin),
        Some(no_app),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "alipay 缺 app_id 应拒: {out}"
    );
}

/// 微信与支付宝都以**我方单号**寻址 ⇒ 「必须有 PSP 交易号」不再适用于它们;
/// 而 GMPay 以 trade_id 寻址 ⇒ 无号仍回 409(守卫归协议,不在呈现层一刀切)。
#[tokio::test]
async fn reconcile_trade_no_requirement_is_per_protocol() {
    let (rig, psp) = rig("http://pay-merchant.test", 1).await;
    let gmpay = seed_provider(&rig, "gmpay", &psp, true).await;
    let (status, body) = create_order(&rig, gmpay, 10.0).await;
    assert_eq!(status, StatusCode::CREATED, "gmpay create: {body}");
    // 抹掉建单期回写好的交易号 = 「无号」态
    sqlx::query("UPDATE wallet_topups SET provider_trade_no = NULL")
        .execute(&rig.pool)
        .await
        .unwrap();
    let row_id: i64 = sqlx::query_scalar("SELECT id FROM wallet_topups LIMIT 1")
        .fetch_one(&rig.pool)
        .await
        .unwrap();
    let (status, out) = req(
        &rig.state,
        "POST",
        &format!("/api/v1/admin/payment-orders/{row_id}/reconcile"),
        Some(&rig.admin),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "gmpay 无号: {out}");
    assert_eq!(out["error"]["code"], "payment_reconcile_unavailable");
}

/// AC-08 并发半区:同一通知并发重放 ⇒ 恰一次入账,两腿均 ack 200。
#[tokio::test]
async fn concurrent_notify_credits_once() {
    let (rig, _psp) = rig("http://pay-merchant.test", 1).await;
    let provider_id = seed_provider(&rig, "epay", "http://pay.test", true).await;
    let (status, body) = create_order(&rig, provider_id, 10.0).await;
    assert_eq!(status, StatusCode::CREATED);
    let topup_no = body["topup"]["topup_no"].as_str().unwrap().to_string();
    let trade_no = "CONCURRENT-1";
    let mut params: Vec<(String, String)> = vec![
        ("pid".into(), "1000".into()),
        ("trade_no".into(), trade_no.into()),
        ("out_trade_no".into(), topup_no.clone()),
        ("money".into(), "10.0000".into()),
        ("trade_status".into(), "TRADE_SUCCESS".into()),
        ("type".into(), "alipay".into()),
    ];
    let sign = epay_sign(&params, PSP_SECRET);
    params.push(("sign".into(), sign));
    let query: String = params
        .iter()
        .map(|(k, v)| format!("{k}={}", urlencoding_of(v)))
        .collect::<Vec<_>>()
        .join("&");
    let leg = || {
        let state = rig.state.clone();
        let q = query.clone();
        async move {
            hermes_router_gateway::build_app(state)
                .oneshot(
                    Request::builder()
                        .method("GET")
                        .uri(format!("/payments/notify/{provider_id}?{q}"))
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap()
                .status()
        }
    };
    let (a, b) = tokio::join!(leg(), leg());
    assert_eq!(a, StatusCode::OK);
    assert_eq!(b, StatusCode::OK, "重复通知 = 幂等成功(非错误)");
    assert_eq!(wallet_balance(&rig).await, 10.0, "并发重放恰一次入账");
}

/// V176 回归臂(**必须带前端真实发送形态**):两枚管理台账端点的查询串含
/// `page/page_size`,而 `Query` 提取器对 `serde(flatten)` 的 URL 反序列化恒 400
/// —— SELENIUM 期订阅台账正是这个形态。本令新写的 `OrdersQuery`/`AttemptsQuery`
/// 一度复发了同一缺陷(臂 `SL-03b` 因 rustfmt 把属性拆到独立行而没抓到,
/// 判据只能吃行为)。故:这里断的不是「结构体没 flatten」,而是
/// 「带分页串的请求返回本人/本单的行」。
#[tokio::test]
async fn admin_payment_ledgers_accept_the_frontend_page_query() {
    let (rig, _psp) = rig("http://pay-merchant.test", 1).await;
    let provider_id = seed_provider(&rig, "epay", "http://pay.test", true).await;
    let (status, body) = create_order(&rig, provider_id, 10.0).await;
    assert_eq!(status, StatusCode::CREATED);
    let topup_no = body["topup"]["topup_no"].as_str().unwrap().to_string();

    // 台账:前端 PagerBar 的真实形态(page/页大小都带)
    let (status, ledger) = req(
        &rig.state,
        "GET",
        "/api/v1/admin/payment-orders?page=1&page_size=20",
        Some(&rig.admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "带分页串的台账: {ledger}");
    assert_eq!(
        ledger["total"].as_i64(),
        Some(1),
        "台账 total 应为 1: {ledger}"
    );
    let rows = ledger["payment_orders"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(rows.len(), 1, "台账行集: {ledger}");
    assert_eq!(rows[0]["topup_no"].as_str(), Some(topup_no.as_str()));

    // 回调尝试台账:同形态(此时零行,但请求必须 200 而不是 400)
    let (status, attempts) = req(
        &rig.state,
        "GET",
        "/api/v1/admin/payment-notify-attempts?page=1&page_size=20",
        Some(&rig.admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "带分页串的尝试台账: {attempts}");
    assert_eq!(attempts["total"].as_i64(), Some(0));

    // 筛选维度与分页串同时存在(前端「按状态筛」的真实形态)
    let (status, filtered) = req(
        &rig.state,
        "GET",
        "/api/v1/admin/payment-orders?page=1&page_size=20&status=pending",
        Some(&rig.admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "分页 + 状态筛选: {filtered}");
    assert_eq!(filtered["total"].as_i64(), Some(1));
    let (status, none) = req(
        &rig.state,
        "GET",
        "/api/v1/admin/payment-orders?page=1&page_size=20&status=settled",
        Some(&rig.admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "筛未结算态不得空转: {none}");
    assert_eq!(
        none["total"].as_i64(),
        Some(0),
        "未通知的单不该进 settled 集: {none}"
    );
}
/// AC-16:回调源 CIDR 白名单 + 伪造 XFF 不生效(对端不受信恒取对端,PRISM D8 同边界)。
/// 测试装配无 `ConnectInfo` ⇒ `ClientIp` 落 `0.0.0.0`(UNSPECIFIED 兜底,可排查),
/// 于是「白名单不含 0.0.0.0 ⇒ 拒」与「0.0.0.0/0 ⇒ 放行」两侧都是真判据;
/// 而带 `X-Forwarded-For: 203.0.113.9` 的同一请求仍被拒 ⇒ 头不得成为第二条信任腿。
#[tokio::test]
async fn notify_source_cidr_allowlist_gates_the_inbound_leg() {
    let (rig, _psp) = rig("http://pay-merchant.test", 1).await;
    let provider_id = seed_provider(&rig, "epay", "http://pay.test", true).await;
    let (status, body) = create_order(&rig, provider_id, 10.0).await;
    assert_eq!(status, StatusCode::CREATED);
    let topup_no = body["topup"]["topup_no"].as_str().unwrap().to_string();

    let mut params: Vec<(String, String)> = vec![
        ("pid".into(), "1000".into()),
        ("trade_no".into(), "CIDR-1".into()),
        ("out_trade_no".into(), topup_no.clone()),
        ("money".into(), "10.0000".into()),
        ("trade_status".into(), "TRADE_SUCCESS".into()),
        ("sign_type".into(), "MD5".into()),
    ];
    let sign = epay_sign(&params, PSP_SECRET);
    params.push(("sign".into(), sign));
    let q: String = params
        .iter()
        .map(|(k, v)| format!("{k}={}", urlencoding_of(v)))
        .collect::<Vec<_>>()
        .join("&");
    let uri = format!("/payments/notify/{provider_id}?{q}");

    // ① 白名单外(不含 0.0.0.0)⇒ 403、零入账、单仍 pending
    sqlx::query("UPDATE payment_providers SET notify_allow_cidrs = '203.0.113.0/24' WHERE id = ?")
        .bind(provider_id)
        .execute(&rig.pool)
        .await
        .unwrap();
    let (status, body) = req_get(&rig.state, &uri, &[]).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "白名单外应拒: {body}");
    assert_eq!(body["error"]["code"], "payment_notify_rejected");
    assert_eq!(last_attempt_outcome(&rig).await, "rejected_ip");
    assert_eq!(wallet_balance(&rig).await, 0.0, "被拒的通知不得动账");

    // ② 伪造 XFF 声称在白名单内 ⇒ 仍拒(对端不受信 ⇒ 头不是第二把尺)
    let resp = hermes_router_gateway::build_app(rig.state.clone())
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(&uri)
                .header("x-forwarded-for", "203.0.113.9")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::FORBIDDEN,
        "伪造头不得改判(同一请求被两把尺判出两种结果)"
    );
    assert_eq!(last_attempt_outcome(&rig).await, "rejected_ip");

    // ③ 放行侧:白名单覆盖兜底对端 ⇒ 正常结算且恰一次入账
    sqlx::query("UPDATE payment_providers SET notify_allow_cidrs = '0.0.0.0/0' WHERE id = ?")
        .bind(provider_id)
        .execute(&rig.pool)
        .await
        .unwrap();
    let (status, body) = req_get(&rig.state, &uri, &[]).await;
    assert_eq!(status, StatusCode::OK, "白名单内应放行: {body}");
    assert_eq!(wallet_balance(&rig).await, 10.0, "放行腿应恰一次入账");
    let status2: String = sqlx::query_scalar("SELECT status FROM wallet_topups WHERE topup_no = ?")
        .bind(&topup_no)
        .fetch_one(&rig.pool)
        .await
        .unwrap();
    assert_eq!(status2, "settled");
}

/// WO-156 令①**改判**(推翻 BERKELIUM D5 的「回调永不限流」):公开回调面
/// 必须有 per-IP 频率闸;缺省 120/min,此处降到 3 验证超窗 429。
/// 被放行的请求仍走验签 fail-closed;被限流的请求不进验签(不写台账)。
#[tokio::test]
async fn notify_rate_limit_gates_the_inbound_leg() {
    let (rig, _psp) = rig("http://pay-merchant.test", 1).await;
    sqlx::query("UPDATE system_settings SET value = '12' WHERE key = 'payment_notify_rpm'")
        .execute(&rig.pool)
        .await
        .unwrap();
    let provider_id = seed_provider(&rig, "epay", "http://pay.test", true).await;
    let mut codes = Vec::new();
    for i in 0..15 {
        let q = format!(
            "pid=1000&trade_no=R-{i}&out_trade_no=deadbeef&money=1&trade_status=TRADE_SUCCESS&sign=bad&sign_type=MD5"
        );
        let resp = hermes_router_gateway::build_app(rig.state.clone())
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri(format!("/payments/notify/{provider_id}?{q}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        codes.push(resp.status());
    }
    assert!(
        codes.contains(&StatusCode::TOO_MANY_REQUESTS),
        "超窗必须 429,实得 {codes:?}"
    );
    assert_eq!(
        codes
            .iter()
            .filter(|s| **s == StatusCode::TOO_MANY_REQUESTS)
            .count(),
        3,
        "窗口 12 次超额 3 次,实得 {codes:?}"
    );
    assert!(
        codes
            .iter()
            .filter(|s| **s != StatusCode::TOO_MANY_REQUESTS)
            .all(|s| s.is_client_error()),
        "被放行的坏签名必须被拒(4xx fail-closed),实得 {codes:?}"
    );
    let attempts: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM payment_notify_attempts")
        .fetch_one(&rig.pool)
        .await
        .unwrap();
    assert_eq!(
        attempts, 12,
        "仅放行的 12 发进验签并写台账(限流 3 发不写,实得 {attempts})"
    );
}

/// AC-13:主密钥缺失 = 三腿一律 503 `payment_secret_unavailable`(fail-closed,
/// 无静默降级)。缺失形态 = 热换持位为空串(`shared::crypto::aead` 对空密钥直接
/// 报错 ⇒ 不存在「用空串加密也算成功」的第二形态)。
#[tokio::test]
async fn missing_master_secret_fails_closed_on_create_reveal_and_notify() {
    let (rig, _psp) = rig("http://pay-merchant.test", 1).await;
    let provider_id = seed_provider(&rig, "epay", "http://pay.test", true).await;
    // 密钥还在时先验一次 reveal 正常(排除「测试装配本来就坏」的假绿)
    let (status, body) = req(
        &rig.state,
        "POST",
        &format!("/api/v1/admin/payment-providers/{provider_id}/reveal"),
        Some(&rig.admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "有密钥时 reveal 应成功: {body}");

    *rig.state.platform.master_secret.write() = zeroize::Zeroizing::new(String::new());

    let (status, body) = req(
        &rig.state,
        "POST",
        &format!("/api/v1/admin/payment-providers/{provider_id}/reveal"),
        Some(&rig.admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "reveal: {body}");
    assert_eq!(body["error"]["code"], "payment_secret_unavailable");

    let (status, body) = create_order(&rig, provider_id, 10.0).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "create: {body}");
    assert_eq!(body["error"]["code"], "payment_secret_unavailable");

    let q = "pid=1000&trade_no=T-1&out_trade_no=whatever&money=10.0000&trade_status=TRADE_SUCCESS&sign=deadbeef&sign_type=MD5";
    let (status, body) = req_get(
        &rig.state,
        &format!("/payments/notify/{provider_id}?{q}"),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "notify: {body}");
    assert_eq!(body["error"]["code"], "payment_secret_unavailable");
    assert_eq!(wallet_balance(&rig).await, 0.0);
}

/// AC-09 / V-005:GMPay 建的单被 **EPay 形态** 的 GET 通知打(缺 `order_id`)⇒
/// 判为参数不合法(400)而非「验签失败」或「结算成功」;台账留下可归因的一行,
/// 单仍 pending、余额零变。这条钉的是「回调形状按通道方言判」,
/// 不接受任何「另一种形状也许能凑」的实现。
#[tokio::test]
async fn gmpay_order_rejects_epay_shaped_notify_without_side_effects() {
    let (rig, psp) = rig("http://pay-merchant.test", 1).await;
    let provider_id = seed_provider(&rig, "gmpay", &psp, true).await;
    let (status, body) = create_order(&rig, provider_id, 10.0).await;
    assert_eq!(status, StatusCode::CREATED, "gmpay create: {body}");

    // **合法 GMPay 签名** + EPay 字段名 ⇒ 拒的原因只能是形状,不能是签名。
    let mut pairs: Vec<(String, String)> = vec![
        ("pid".into(), "1000".into()),
        ("trade_no".into(), "T-EPAY-SHAPED".into()),
        (
            "out_trade_no".into(),
            "deadbeefdeadbeefdeadbeefdeadbeef".into(),
        ),
        ("money".into(), "10.0000".into()),
        ("trade_status".into(), "TRADE_SUCCESS".into()),
        ("sign_type".into(), "MD5".into()),
    ];
    let signature = gmpay_sign(&pairs, PSP_SECRET);
    let gmpay_hex = signature.clone();
    pairs.push(("signature".into(), signature));
    let q: String = pairs
        .iter()
        .map(|(k, v)| format!("{k}={}", urlencoding_of(v)))
        .collect::<Vec<_>>()
        .join("&");
    let (status, body) = req_get(
        &rig.state,
        &format!("/payments/notify/{provider_id}?{q}"),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "跨方言通知: {body}");
    assert_eq!(body["error"]["code"], "payment_notify_rejected");
    assert_eq!(wallet_balance(&rig).await, 0.0, "被拒的通知不得动账");
    let outcome: String =
        sqlx::query_scalar("SELECT outcome FROM payment_notify_attempts ORDER BY id DESC LIMIT 1")
            .fetch_one(&rig.pool)
            .await
            .unwrap();
    // 结局标签集是**八值闭集**(设计 §7.2 钉死,不加第九枚):
    // 「形状不合法」与「未知」共用 `rejected_unknown`,而真正的归因证据在 `excerpt`
    // —— 它记录字段名并把签面值打成 `***`,于是「对方发的是另一种方言」一眼可辨。
    assert_eq!(outcome, "rejected_unknown");
    let excerpt: String =
        sqlx::query_scalar("SELECT excerpt FROM payment_notify_attempts ORDER BY id DESC LIMIT 1")
            .fetch_one(&rig.pool)
            .await
            .unwrap();
    assert!(
        excerpt.contains("out_trade_no=") && !excerpt.contains("order_id="),
        "excerpt 必须留下形状证据(EPay 字段名在、GMPay 字段名不在): {excerpt}"
    );
    assert!(
        excerpt.contains("signature=***") && !excerpt.contains(&gmpay_hex),
        "excerpt 必把签面值脱敏(V195/C-6): {excerpt}"
    );
    let status2: String = sqlx::query_scalar("SELECT status FROM wallet_topups")
        .fetch_one(&rig.pool)
        .await
        .unwrap();
    assert_eq!(status2, "pending", "跨方言通知不得改变单状态");
}

/// 关闸边界(AA-20 的对照半区 / WO-153 令② Q2):`topup_enabled=false` 挡新单、
/// 挡主动对账,但**入站合法通知照收照结**(已付 = 刚性负债,不得拒付)。理由不是遗漏而是取舍 —— 用户已在 PSP 侧付了钱,
/// 拒收通知等于让这笔钱只能靠人工补单;「彻底停收款」的正确手段是撤通道启用位
/// (回调 404 同态)。本例钉住这条边界,防止日后有人「顺手」在回调腿加闸。
#[tokio::test]
async fn disabled_gate_still_credits_inbound_notify() {
    let (rig, _psp) = rig("http://pay-merchant.test", 1).await;
    let provider_id = seed_provider(&rig, "epay", "http://pay.test", true).await;
    let (status, body) = create_order(&rig, provider_id, 10.0).await;
    assert_eq!(status, StatusCode::CREATED);
    let topup_no = body["topup"]["topup_no"].as_str().unwrap().to_string();

    sqlx::query("UPDATE system_settings SET value = 'false' WHERE key = 'topup_enabled'")
        .execute(&rig.pool)
        .await
        .unwrap();
    // 新单确实被挡(闸的作用面 = 创建腿)
    let (blocked, _) = create_order(&rig, provider_id, 10.0).await;
    assert_eq!(blocked, StatusCode::FORBIDDEN);

    // 存量单的合法通知仍被接受并结算
    let mut params: Vec<(String, String)> = vec![
        ("pid".into(), "1000".into()),
        ("trade_no".into(), "GATE-OFF-1".into()),
        ("out_trade_no".into(), topup_no.clone()),
        ("money".into(), "10.0000".into()),
        ("trade_status".into(), "TRADE_SUCCESS".into()),
        ("sign_type".into(), "MD5".into()),
    ];
    let sign = epay_sign(&params, PSP_SECRET);
    params.push(("sign".into(), sign));
    let q: String = params
        .iter()
        .map(|(k, v)| format!("{k}={}", urlencoding_of(v)))
        .collect::<Vec<_>>()
        .join("&");
    let (status, body) = req_get(
        &rig.state,
        &format!("/payments/notify/{provider_id}?{q}"),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "关闸不得拒收已付款的通知: {body}");
    assert_eq!(wallet_balance(&rig).await, 10.0);
}

/// TELLUR_V1 业主拍板 A(AC-36 + AC-35):人民币通道在**未配置折算率**时建单必 400
/// `payment_fx_unconfigured`(不猜率、不静默 1:1、零单行残留);率经管理端 PUT 落库后
/// 建单成功,出参两轴各自如实 —— 入账轴恒 USD、通道侧按分归整、率随单冻结。
/// 通道币种以 SQL 直改 = 本批次 `kind` 闭集尚未放开 wechat/alipay 的如实替代:
/// 判据打在**建单腿与出参**上,不打在管理表单上(表单随批次四)。
#[tokio::test]
async fn cny_channel_requires_rate_before_order_is_created() {
    let (rig, psp) = rig("http://pay-merchant.test", 1).await;
    let provider_id = seed_provider(&rig, "gmpay", &psp, true).await;
    sqlx::query("UPDATE payment_providers SET currency = 'cny' WHERE id = ?")
        .bind(provider_id)
        .execute(&rig.pool)
        .await
        .unwrap();

    let (status, body) = create_order(&rig, provider_id, 10.0).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "rate-less cny: {body}");
    assert_eq!(body["error"]["code"], "payment_fx_unconfigured");
    assert_eq!(wallet_balance(&rig).await, 0.0);
    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM wallet_topups")
        .fetch_one(&rig.pool)
        .await
        .unwrap();
    assert_eq!(rows, 0, "拒建单必须零残留(不是「建了单再标失败」)");

    let (status, body) = req(
        &rig.state,
        "PATCH",
        "/api/v1/admin/settings",
        Some(&rig.admin),
        Some(json!({ "payment_cny_per_usd_micros": 7_150_000 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "rate put: {body}");
    assert_eq!(
        body["settings"]["payment_cny_per_usd_micros"].as_i64(),
        Some(7_150_000),
        "GET 回读与 PUT 同值(四端对等)"
    );

    let (status, body) = create_order(&rig, provider_id, 10.0).await;
    assert_eq!(status, StatusCode::CREATED, "cny create: {body}");
    assert_eq!(body["topup"]["currency"], "cny");
    assert_eq!(body["topup"]["amount_usd"], 10.0, "入账轴仍是 USD 那一个数");
    assert_eq!(body["topup"]["provider_amount"], 71.5, "通道侧 ¥71.50");
    assert_eq!(body["topup"]["fx_rate"], 7.15, "率随单冻结外显");

    // USD 通道零受率影响(同库同率位);同币单不携率 = 不缺省伪造
    let usd_provider = seed_provider(&rig, "epay", &psp, true).await;
    let (status, body) = create_order(&rig, usd_provider, 10.0).await;
    assert_eq!(status, StatusCode::CREATED, "usd create: {body}");
    assert_eq!(body["topup"]["currency"], "usd");
    assert!(
        body["topup"]["fx_rate"].is_null(),
        "同币单 fx_rate 恒 null: {body}"
    );
    assert_eq!(body["topup"]["provider_amount"], 10.0);
}

// ─── TELLUR_V1 批次二:微信 Native(出站签名腿 + qrcode 载体 + AEAD 通知)────────
//
// 判据纪律:PEM 私钥、公钥与通知密文全部来自 OpenSSL(python-cryptography)侧独立
// 生成,测试**不在本站实现里现编加密**(自生成基线 = 实现自证;且 W3 禁止
// AES-GCM 原语出现在 shared::crypto 之外)。私钥仅用于钉住签名数学结果,非任何凭据。

const WX_APIV3_KEY: &str = "tellur-test-apiv3-key-32-bytes!!";
/// 外部向量对应关系:密文明文 = `out_trade_no = WX_TOPUP_NO`、¥71.50、SUCCESS。
const WX_TOPUP_NO: &str = "0192f2b6e5a24c73b4f7d1a4c3b2e9aa";
const WX_MCHID: &str = "1900000001";
const WX_NOTIFY_CIPHER: &str = "F0sr08HbS4hfx2o26EsAvtNy56/MLqakJAdISv/dBf3SXMqCK+lAElGPqs7Z+8wMK69MP17KLAMHB8246LHJUJ41MUGEfijSafiHGZrvPB7/fuz3qvpNTWLhnaNIU1U5bdf27JS8m+xAzFZrYZLbiTrtx7nb4KBpnAFcGhXfbi+yTCJHjhUNrl2/vMlzaujn3RVlKSpr0443k08tZuFYKFjQDqUhFnf0aPVi/hjx32kGiylLMZpS9c55V4U=";
const WX_NOTIFY_CIPHER_SHORT: &str = "F0sr08HbS4hfx2o26EsAvtNy56/ML6+kJAdISv/dBf3SXMqCK+lAElGPqs7Z+8wMK69MP17KLAMHB8246LHJUJ41MUGEfijSafiHGZrvPB7/fuz3qvpNTWLhnaNIU1U5bdf27JS8m+xAzFZrYZLbiTrtx7nb4KBpnAFcGhXfbi+yTCJHjhUNrl2/vMlzaujn3RVlKSpr0443k08tZuFYKFjQDqUhFnf0aPdi/lF0UEJflXfAb/qhiBCZeMQ=";
const WX_PUBLIC_PEM: &str = "-----BEGIN PUBLIC KEY-----\nMIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEAyp/iTpB8wui6Bw7V6vQA\nhu+gv4TtZdtzHEvJ2+NWz4uIWxy73gSWyBwQxljPnKcyqKJiA+OF5bbh8ha2pWWr\nyRqeff2suGyLnllA+Qflc+9Xcg4P4UQGPWr+EtZpbCKW1MwpyrSyNoM/NOyRsNhT\nKFNAYMHxFiP8af3qE2DbrlzvUWupxg8WSEwOYYGsNyFtYB9AOdkw1R3prPUQceK0\nD8lR/x3jVcnB7/Q+wkA6BLZwq0jdT+gNPlt5dSV3ooaoHGQhpU8CMOk6uxiYBm/O\n5DQ4Xq8zEwoEvuxutT9nLNTP0lAVqdNhOXJKmckAjFj3fj/wnVNtQ4FCeaMxbBFA\njwIDAQAB\n-----END PUBLIC KEY-----\n";
const WX_PRIVATE_PEM_ARMORED: &str = "-----BEGIN TESTING KEY-----\nMIIEvgIBADANBgkqhkiG9w0BAQEFAASCBKgwggSkAgEAAoIBAQDKn+JOkHzC6LoH\nDtXq9ACG76C/hO1l23McS8nb41bPi4hbHLveBJbIHBDGWM+cpzKoomID44XltuHy\nFralZavJGp59/ay4bIueWUD5B+Vz71dyDg/hRAY9av4S1mlsIpbUzCnKtLI2gz80\n7JGw2FMoU0BgwfEWI/xp/eoTYNuuXO9Ra6nGDxZITA5hgaw3IW1gH0A52TDVHems\n9RBx4rQPyVH/HeNVycHv9D7CQDoEtnCrSN1P6A0+W3l1JXeihqgcZCGlTwIw6Tq7\nGJgGb87kNDherzMTCgS+7G61P2cs1M/SUBWp02E5ckqZyQCMWPd+P/CdU21DgUJ5\nozFsEUCPAgMBAAECggEAM8fgIYuzFmw6/grAiCaK6/DY95iUwm7uX9DOaS8TxD44\nPnB9YiNyFPl3H/kaNUJVI9s7iRrf4PB3lVJQorv0xpPS5Qeq2AaFN5Y/kGSAMrx7\ncF4/mKW1ooRxIYdBsay1NvRlybObx2qLAI9kO/lMZwW/cfqeDbZsjvmglAswmMIa\neekA1EO7CV/oAUHvuqctiApk0+HbPpWWyNqxfgIofg7FYr8CWQAb7NWRA29rx3HE\n6CNj067NaYswiKOzuxMJz4cc3BswaRwgGEg+Gacqw9SHChpLkW4EVfAJi7qCTFWp\ns/jz9pD4oaFP7H9pScFcoTrtv4SB0UvNbsTl56M0wQKBgQD1jmSC9A26AVqFNnpx\nkFL7q5t4HIowUWsazLiZr94kgFYbUlp/kgUn2nNMTkUo4ZHURIi9o4np4OW2TxiC\nLUliaZAd4U5p6VJ2Z5nQZQZTn0zVtIuWCBXbt7nI5LJ41IKVrcdWRr85yzfVqB9D\nm/94arxtS1X5r2C7oklD2DzGZwKBgQDTPg2HlpEtHrp8vRDf2OXrczd2sz98QiRT\nwq6j/fEkAkkIy6I79hxywWlBzLDKuC7BTT/4rdsn8gZkQmqu61KY34Izh3irSkVe\ndT2BWY0e5kR10qfWVjHi5jyfJ17r6sGI7eTjlxiRiF4EehSGcZ+miLqeAHQrCX6F\nVaJe3V3LmQKBgHm/5hn/w6aL8UPHZSJVeq+JwIXnMKUQWVhqVMTuq+fRMeBODszd\nq2y9JRmaXTQN0245pMrSARlTBtJDmVVB+vaufGQ0R9q/csF+UIdA78gaXdA/uk3j\nKGNOTvFKYysBwtVP2lvuq/WNyttGhmnROPONiGtwROqNiBrANi9LUabVAoGBAL3k\nPUNSfYTC5780MlQXZW/HbeddcMdhqchF7LnskHXfPAoVC+y864vZA6aru40wDo+j\nwsrodmatMUO1VLOTRPe5jBCISlgodr1XxQdfGfXZ51bHHCsX5tZiQ8KKINEQghN2\nTtisPeCtZl6942+L+ok4xhE8tTDu4vY3KbP/aM6ZAoGBAOig0SrFdvMzSGN51ukj\n5knQatKMGASRY6gmVVnDdmtYbeBw/fO/+UQSYsrkyafODBduTv8IxKO1A2PnRzS9\n8JKAOKq0Vh1SL5/XBxsjbEJwD875aApTBW+cIe6iSl2OmVDIF52uqjJLpGpth33Q\nyMAD6VgRaW0iQY9GAvUQWAJU\n-----END TESTING KEY-----\n";

fn wx_private_pem() -> String {
    WX_PRIVATE_PEM_ARMORED.replace("TESTING KEY", "PRIVATE KEY")
}

/// mock 微信:Native 下单 + 按我方单号查单。
/// **签名在这里被独立验回**(公钥 = 私钥配对位):验不过即 400 ⇒ 建单腿必红,
/// 判据因此打在「对方能否验通」而不是「我们是否发出了点什么」。
/// mock 侧独立验签:重建签名串(`METHOD\nURL\nts\nnonce\nbody\n`)并用**配对公钥**验回。
/// 公钥与私钥同源自 OpenSSL 向量 ⇒ 本站签名实现只要串错一个字,这里就验不过。
fn wx_signature_ok(headers: &axum::http::HeaderMap, body: &str) -> bool {
    let Some(auth) = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
    else {
        return false;
    };
    let field = |key: &str| {
        auth.split(&format!("{key}=\""))
            .nth(1)
            .and_then(|rest| rest.split('\"').next())
            .unwrap_or_default()
            .to_string()
    };
    let message = format!(
        "POST\n/v3/pay/transactions/native\n{}\n{}\n{body}\n",
        field("timestamp"),
        field("nonce_str")
    );
    hermes_core_primitives::crypto::rsa_verify_sha256_base64(
        WX_PUBLIC_PEM,
        &message,
        &field("signature"),
    )
    .unwrap_or(false)
}

async fn spawn_wechat_mock() -> String {
    use axum::extract::{Path, Query};
    let app = axum::Router::new()
        .route(
            "/v3/pay/transactions/native",
            axum::routing::post(
                |headers: axum::http::HeaderMap, body: String| async move {
                    if !wx_signature_ok(&headers, &body) {
                        return (
                            StatusCode::BAD_REQUEST,
                            axum::Json(json!({"code":"SIGN_ERROR","message":"signature mismatch"})),
                        );
                    }
                    let parsed: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
                    // 协议形态判据(不锁具体金额:率是经营参数,改率后分位必然跟着变;
                    // 「¥71.50 ↔ 7150 分」这一格由 `fen_of` 与 `native_body` 的单测钉)
                    let total = parsed["amount"]["total"].as_i64().unwrap_or_default();
                    if !(1..=100_000_000).contains(&total)
                        || parsed["amount"]["currency"].as_str() != Some("CNY")
                        || parsed["out_trade_no"].as_str().unwrap_or_default().len() != 32
                        || parsed["mchid"].as_str() != Some(WX_MCHID)
                    {
                        return (
                            StatusCode::BAD_REQUEST,
                            axum::Json(json!({"code":"BODY_ERROR","message":format!("bad prepay body: {parsed}")})),
                        );
                    }
                    (
                        StatusCode::OK,
                        axum::Json(json!({"code_url": "weixin://wxpay/bizpayurl?pr=TELLURTEST"})),
                    )
                },
            ),
        )
        .route(
            "/v3/pay/transactions/out-trade-no/{out_trade_no}",
            axum::routing::get(
                |Path(out_trade_no): Path<String>, _q: Query<Vec<(String, String)>>| async move {
                    // 探测腿的单号是 `__probe__` ⇒ 如实回 ORDER_NOT_EXIST(呈现层判「服务在,单不在」)
                    if out_trade_no == "__probe__" {
                        return (
                            StatusCode::NOT_FOUND,
                            axum::Json(json!({"code":"ORDER_NOT_EXIST","message":"not found"})),
                        );
                    }
                    (
                        StatusCode::OK,
                        axum::Json(json!({
                            "trade_state": "SUCCESS",
                            "transaction_id": "42000tellurquery0001",
                            "out_trade_no": out_trade_no,
                            "mchid": WX_MCHID,
                            "amount": {"total": 7150, "currency": "CNY"},
                        })),
                    )
                },
            ),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}")
}

/// 微信通道建档(pid = 数字 mchid + params + 私钥三件齐;缺任一 = 写入期 400)。
async fn seed_wechat_provider(rig: &Rig, base: &str) -> i64 {
    let (status, body) = req(
        &rig.state,
        "POST",
        "/api/v1/admin/payment-providers",
        Some(&rig.admin),
        Some(json!({
            "kind": "wechat",
            "name": "prov-wechat",
            "api_base_url": base,
            "pid": WX_MCHID,
            "secret": WX_APIV3_KEY,
            "private_key": wx_private_pem(),
            "params": {"appid":"wxtestappid0001","serial_no":"SERIAL0001"},
            "enabled": true,
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "wechat provider create: {body}"
    );
    assert_eq!(body["provider"]["currency"], "cny", "币种由 kind 派生");
    assert_eq!(body["provider"]["has_private_key"], true);
    body["provider"]["id"].as_i64().unwrap()
}

/// 人民币折算率经管理端 PUT 落库(7.15 ⇒ micro 口径 7_150_000)。
async fn set_cny_rate(rig: &Rig, micros: i64) {
    let (status, body) = req(
        &rig.state,
        "PATCH",
        "/api/v1/admin/settings",
        Some(&rig.admin),
        Some(json!({ "payment_cny_per_usd_micros": micros })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "rate put: {body}");
}

/// 直接落一张外部向量对应的待付单(单号必须等于密文里的 `out_trade_no`)。
async fn seed_wechat_topup(rig: &Rig, provider_id: i64) {
    let user_id: String = sqlx::query_scalar("SELECT id FROM users WHERE username = 'alice2'")
        .fetch_one(&rig.pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO wallet_topups (topup_no, user_id, provider_id, purpose, amount_micros, \
         currency, provider_amount_micros, fx_rate_micros, status, expires_at, created_at, updated_at) \
         VALUES (?, ?, ?, 'topup', 10_000_000, 'cny', 71_500_000, 7_150_000, 'pending', \
                 CAST(strftime('%s','now') AS INTEGER) + 900, CAST(strftime('%s','now') AS INTEGER), \
                 CAST(strftime('%s','now') AS INTEGER))",
    )
    .bind(WX_TOPUP_NO)
    .bind(user_id)
    .bind(provider_id)
    .execute(&rig.pool)
    .await
    .unwrap();
}

/// 微信通知包络(测试共用;`ciphertext` 换成哪条外部向量就测哪条臂)。
fn wechat_envelope(ciphertext: &str) -> Value {
    json!({
        "id": "evt-tellur-1",
        "event_type": "TRANSACTION.SUCCESS",
        "resource_type": "encrypt_resource",
        "summary": "成功",
        "resource": {
            "original_type": "transaction",
            "algorithm": "AEAD_AES_256_GCM",
            "ciphertext": ciphertext,
            "associated_data": "transaction",
            "nonce": "123456789012",
        }
    })
}

/// AC-31:建单腿出 `code_url` 且载体形态 = qrcode,并**落表可重放**
/// (刷新结果页仍拿得到同一张二维码;签名在 mock 侧被独立验回)。
#[tokio::test]
async fn wechat_create_leg_returns_verifiable_qrcode_payload() {
    let (rig, _) = rig("http://pay-merchant.test", 1).await;
    let base = spawn_wechat_mock().await;
    let provider_id = seed_wechat_provider(&rig, &base).await;
    set_cny_rate(&rig, 7_150_000).await;

    let (status, body) = create_order(&rig, provider_id, 10.0).await;
    assert_eq!(status, StatusCode::CREATED, "wechat create: {body}");
    assert_eq!(body["topup"]["checkout_kind"], "qrcode");
    assert_eq!(
        body["topup"]["checkout_url"],
        "weixin://wxpay/bizpayurl?pr=TELLURTEST"
    );
    assert_eq!(body["topup"]["currency"], "cny");
    assert_eq!(body["topup"]["provider_amount"], 71.5);
    assert_eq!(body["topup"]["amount_usd"], 10.0, "入账轴仍是 USD");
    assert!(
        body["topup"]["provider_trade_no"].is_null()
            || body["topup"].get("provider_trade_no").is_none(),
        "Native 建单期无 PSP 交易号"
    );

    // 载体必须已落表:重读单(结果页轮询同一条腿)仍给出同一载体
    let no = body["topup"]["topup_no"].as_str().unwrap().to_string();
    let (status, again) = req(
        &rig.state,
        "GET",
        &format!("/api/v1/payment/orders/{no}"),
        Some(&rig.user),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(again["topup"]["checkout_kind"], "qrcode");
    assert_eq!(
        again["topup"]["checkout_url"],
        "weixin://wxpay/bizpayurl?pr=TELLURTEST"
    );
}

/// AC-32:通知 = AEAD 解密 → 等值谓词 → 入账一次;重复通知幂等成功;
/// 密文被改一字节 ⇒ 非 2xx、零动账、台账留归因。
#[tokio::test]
async fn wechat_notify_settles_once_and_rejects_tampering() {
    let (rig, _) = rig("http://pay-merchant.test", 1).await;
    let base = spawn_wechat_mock().await;
    let provider_id = seed_wechat_provider(&rig, &base).await;
    set_cny_rate(&rig, 7_150_000).await;
    seed_wechat_topup(&rig, provider_id).await;

    let envelope = |cipher: &str| {
        json!({
            "id": "evt-tellur-1",
            "event_type": "TRANSACTION.SUCCESS",
            "resource_type": "encrypt_resource",
            "summary": "成功",
            "resource": {
                "original_type": "transaction",
                "algorithm": "AEAD_AES_256_GCM",
                "ciphertext": cipher,
                "associated_data": "transaction",
                "nonce": "123456789012",
            }
        })
    };
    let uri = format!("/payments/notify/{provider_id}");
    let (status, ack) = req(
        &rig.state,
        "POST",
        &uri,
        None,
        Some(envelope(WX_NOTIFY_CIPHER)),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "wechat notify: {ack}");
    // 微信判 JSON `code == SUCCESS`(纯文本 success 在它那边等于「没收到」)
    assert_eq!(ack["code"], "SUCCESS", "ack 体按方言出: {ack}");
    assert_eq!(
        wallet_balance(&rig).await,
        10.0,
        "入账 = 冻结的 USD 额,与通道侧 ¥71.50 无关"
    );

    // 重复通知:仍回成功 ack,但零二次入账(V191 幂等 = 条件态迁)
    let (status, _) = req(
        &rig.state,
        "POST",
        &uri,
        None,
        Some(envelope(WX_NOTIFY_CIPHER)),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(wallet_balance(&rig).await, 10.0, "重复通知不得二次入账");

    // 篡改密文 ⇒ 解密失败 = 验签档;非 2xx(微信据此继续重投,而本仓已入账的不受影响)
    let mut tail: Vec<char> = WX_NOTIFY_CIPHER.chars().collect();
    // 翻中间一位而非串尾:base64 末组的补位比特会被解码丢弃,改它可能不改变任何字节
    // ⇒「测试本体必须真的改了」这条自证就是为这种情况留的。
    let mid = tail.len() / 2;
    tail[mid] = if tail[mid] == 'A' { 'B' } else { 'A' };
    let tampered: String = tail.into_iter().collect();
    assert_ne!(tampered, WX_NOTIFY_CIPHER, "测试本体必须真的改了");
    let (status, _) = req(&rig.state, "POST", &uri, None, Some(envelope(&tampered))).await;
    assert!(
        !status.is_success(),
        "解密失败必须非 2xx(否则对方以为已送达): {status}"
    );
    assert_eq!(wallet_balance(&rig).await, 10.0, "攻击臂零动账");
    assert_eq!(last_attempt_outcome(&rig).await, "rejected_signature");
}

/// AC-34:成功通知把金额改少一分 ⇒ 等值谓词拒(V183 的通道侧形态),零动账。
#[tokio::test]
async fn wechat_notify_amount_changed_by_one_fen_is_rejected() {
    let (rig, _) = rig("http://pay-merchant.test", 1).await;
    let base = spawn_wechat_mock().await;
    let provider_id = seed_wechat_provider(&rig, &base).await;
    set_cny_rate(&rig, 7_150_000).await;
    seed_wechat_topup(&rig, provider_id).await;

    let envelope = json!({
        "resource": {
            "original_type": "transaction",
            "algorithm": "AEAD_AES_256_GCM",
            "ciphertext": WX_NOTIFY_CIPHER_SHORT,
            "associated_data": "transaction",
            "nonce": "123456789012",
        }
    });
    let (status, body) = req(
        &rig.state,
        "POST",
        &format!("/payments/notify/{provider_id}"),
        None,
        Some(envelope),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "改额通知: {body}");
    assert_eq!(wallet_balance(&rig).await, 0.0, "少一分也不入账");
    assert_eq!(last_attempt_outcome(&rig).await, "rejected_amount");
}

/// 对账腿按**我方单号**寻址:建单期没有 PSP 交易号也必须能主动查 ⇒ 手工补单不再是
/// 微信唯一出路(旧形态一刀切要 trade_no,把这条腿写死;守卫现归协议)。
#[tokio::test]
async fn wechat_reconcile_works_without_provider_trade_no() {
    let (rig, _) = rig("http://pay-merchant.test", 1).await;
    let base = spawn_wechat_mock().await;
    let provider_id = seed_wechat_provider(&rig, &base).await;
    set_cny_rate(&rig, 7_150_000).await;
    let (status, body) = create_order(&rig, provider_id, 10.0).await;
    assert_eq!(status, StatusCode::CREATED, "create: {body}");
    let id = body["topup"]["id"].as_i64().unwrap_or_default();
    assert_eq!(id, 0, "用户面出参零内部编号(V91)");

    // 以单号定位行 id(管理端台账按 id 操作;此处取回真实 id)
    let row_id: i64 = sqlx::query_scalar("SELECT id FROM wallet_topups WHERE topup_no = ?")
        .bind(body["topup"]["topup_no"].as_str().unwrap())
        .fetch_one(&rig.pool)
        .await
        .unwrap();
    let (status, body) = req(
        &rig.state,
        "POST",
        &format!("/api/v1/admin/payment-orders/{row_id}/reconcile"),
        Some(&rig.admin),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "reconcile: {body}");
    assert_eq!(body["settled"], true, "无 trade_no 也能对账入账: {body}");
    assert_eq!(wallet_balance(&rig).await, 10.0);
    let trade_no: Option<String> =
        sqlx::query_scalar("SELECT provider_trade_no FROM wallet_topups WHERE id = ?")
            .bind(row_id)
            .fetch_one(&rig.pool)
            .await
            .unwrap();
    assert_eq!(
        trade_no.as_deref(),
        Some("42000tellurquery0001"),
        "查询带回的号必须回填"
    );
}

/// 能力诚实:探测腿对 `__probe__` 回 `ORDER_NOT_EXIST` = 服务可达而单不存在 ⇒
/// 管理端判「通道可用」;EPay 仍回 409 `payment_probe_unsupported`(V192)。
#[tokio::test]
async fn wechat_probe_reports_reachable_and_epay_still_unsupported() {
    let (rig, _) = rig("http://pay-merchant.test", 1).await;
    let base = spawn_wechat_mock().await;
    let provider_id = seed_wechat_provider(&rig, &base).await;
    let (status, body) = req(
        &rig.state,
        "POST",
        &format!("/api/v1/admin/payment-providers/{provider_id}/probe"),
        Some(&rig.admin),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "wechat probe: {body}");
    assert_eq!(body["ok"], true);
    assert_eq!(body["probe_code"], 404, "「服务在,单不在」是可达证明");

    let epay_id = seed_provider(&rig, "epay", &base, true).await;
    let (status, body) = req(
        &rig.state,
        "POST",
        &format!("/api/v1/admin/payment-providers/{epay_id}/probe"),
        Some(&rig.admin),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "epay probe: {body}");
    assert_eq!(body["error"]["code"], "payment_probe_unsupported");
}

/// 建档即校验:微信缺私钥 / 缺 appid / mchid 非数字,都必须写入期 400
/// (运行期 5xx 的归因成本远高于一次 400;V94「配了不生效」同型纪律)。
#[tokio::test]
async fn wechat_provider_create_validates_required_material() {
    let (rig, _) = rig("http://pay-merchant.test", 1).await;
    let base = spawn_wechat_mock().await;
    let attempts = vec![
        json!({"kind":"wechat","name":"w-nokey","api_base_url":base,"pid":WX_MCHID,
               "secret":WX_APIV3_KEY,"params":{"appid":"a","serial_no":"s"}}),
        json!({"kind":"wechat","name":"w-noappid","api_base_url":base,"pid":WX_MCHID,
               "secret":WX_APIV3_KEY,"private_key":wx_private_pem(),"params":{"serial_no":"s"}}),
        json!({"kind":"wechat","name":"w-badpid","api_base_url":base,"pid":"mch-x",
               "secret":WX_APIV3_KEY,"private_key":wx_private_pem(),
               "params":{"appid":"a","serial_no":"s"}}),
        // 与 alipay 的不对称即判据:微信的 pid **就是** mchid(签名与查单都吃它)⇒ 缺位必拒
        json!({"kind":"wechat","name":"w-nopid","api_base_url":base,
               "secret":WX_APIV3_KEY,"private_key":wx_private_pem(),
               "params":{"appid":"a","serial_no":"s"}}),
        json!({"kind":"alipay","name":"a-later","api_base_url":base,"pid":"2088",
               "secret":WX_APIV3_KEY}),
    ];
    for body in attempts {
        let (status, out) = req(
            &rig.state,
            "POST",
            "/api/v1/admin/payment-providers",
            Some(&rig.admin),
            Some(body),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "建档校验: {out}");
        assert_eq!(out["error"]["code"], "payment_invalid_provider");
    }
    // 未建档 = 零残留(校验在写之前)
    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM payment_providers")
        .fetch_one(&rig.pool)
        .await
        .unwrap();
    assert_eq!(rows, 0);
}

/// AC-35 + 运维语义:改率**不回溯**已建单 —— 旧单仍按自己的冻结率与通道额结算。
#[tokio::test]
async fn rate_change_never_rewrites_existing_orders() {
    let (rig, _) = rig("http://pay-merchant.test", 1).await;
    let base = spawn_wechat_mock().await;
    let provider_id = seed_wechat_provider(&rig, &base).await;
    set_cny_rate(&rig, 7_150_000).await;
    let (status, body) = create_order(&rig, provider_id, 10.0).await;
    assert_eq!(status, StatusCode::CREATED, "create: {body}");
    let no = body["topup"]["topup_no"].as_str().unwrap().to_string();
    assert_eq!(body["topup"]["fx_rate"], 7.15);
    assert_eq!(body["topup"]["provider_amount"], 71.5);

    // 管理员改率(经营决策变了)
    set_cny_rate(&rig, 8_000_000).await;
    let (status, again) = req(
        &rig.state,
        "GET",
        &format!("/api/v1/payment/orders/{no}"),
        Some(&rig.user),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(again["topup"]["fx_rate"], 7.15, "旧单率不回溯");
    assert_eq!(again["topup"]["provider_amount"], 71.5, "旧单通道额不回溯");
    // 新单吃新率
    let (status, fresh) = create_order(&rig, provider_id, 10.0).await;
    assert_eq!(status, StatusCode::CREATED, "second create: {fresh}");
    assert_eq!(fresh["topup"]["provider_amount"], 80.0);
    assert_eq!(fresh["topup"]["fx_rate"], 8.0);
}

/// **YTTERBIUM_V1 D7(业主令⑦)**:支付通道删除**始终可用**。
///
/// * 无历史单 ⇒ 物理删(列表消失、DB 行消失);
/// * 有历史单 ⇒ 软删(归档):列表不可见但行仍在 ⇒ 历史单 FK 不破、可回查。
///
/// 旧形态对「有历史单」的通道返回 409 `payment_provider_in_use`(拒删),与令⑦
/// 「始终都支持被删除」直接冲突 ⇒ 本用例是该冲突的验收判据。
#[tokio::test]
async fn delete_provider_always_succeeds_with_soft_delete_fallback() {
    let (rig, mock) = rig("https://psp.example", 200).await;

    // ① 无历史单 ⇒ 物理删
    let clean = seed_provider(&rig, "epay", "https://psp.example", false).await;
    let (status, body) = req(
        &rig.state,
        "DELETE",
        &format!("/api/v1/admin/payment-providers/{clean}"),
        Some(&rig.admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "无历史单应可删: {body}");
    assert_eq!(body["archived"], false, "无历史单 ⇒ 物理删");
    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM payment_providers WHERE id = ?")
        .bind(clean)
        .fetch_one(&rig.state.platform.pool)
        .await
        .unwrap();
    assert_eq!(rows, 0, "物理删后行消失");

    // ② 有历史单 ⇒ 软删(归档)
    let busy = seed_provider(&rig, "epay", "https://psp.example", true).await;
    // 直插一笔历史单(FK RESTRICT 会让物理删失败,旧形态据此 409);
    // 形态同 seed_wechat_topup(DDL 必填项齐:amount_micros>0、
    // provider_amount_micros>0、expires_at/created_at/updated_at)
    let seed_user: String = sqlx::query_scalar("SELECT id FROM users WHERE username = 'alice2'")
        .fetch_one(&rig.pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO wallet_topups (topup_no, user_id, provider_id, purpose, amount_micros, \
         currency, provider_amount_micros, fx_rate_micros, status, expires_at, created_at, updated_at) \
         VALUES ('ytterbium-d7-probe', ?, ?, 'topup', 10_000_000, 'usd', 10_000_000, 0, 'pending', \
                 CAST(strftime('%s','now') AS INTEGER) + 900, CAST(strftime('%s','now') AS INTEGER), \
                 CAST(strftime('%s','now') AS INTEGER))",
    )
    .bind(seed_user)
    .bind(busy)
    .execute(&rig.pool)
    .await
    .expect("seed history topup");
    let history: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM wallet_topups WHERE provider_id = ?")
            .bind(busy)
            .fetch_one(&rig.state.platform.pool)
            .await
            .unwrap();
    assert!(history > 0, "本用例须有历史单才测得到软删分支");

    let (status, body) = req(
        &rig.state,
        "DELETE",
        &format!("/api/v1/admin/payment-providers/{busy}"),
        Some(&rig.admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "有历史单也应可删(令⑦): {body}");
    assert_eq!(body["archived"], true, "有历史单 ⇒ 软删归档");
    // 行仍在(历史 FK 不破),但列表不可见
    let (list_status, listed) = req(
        &rig.state,
        "GET",
        "/api/v1/admin/payment-providers",
        Some(&rig.admin),
        None,
    )
    .await;
    assert_eq!(list_status, StatusCode::OK, "list: {listed}");
    let visible = listed
        .get("items")
        .and_then(Value::as_array)
        .map(|a| a.iter().any(|p| p["id"].as_i64() == Some(busy)))
        .unwrap_or(false);
    assert!(!visible, "归档行不得出现在管理列表");
    let archived_at: Option<i64> =
        sqlx::query_scalar("SELECT archived_at FROM payment_providers WHERE id = ?")
            .bind(busy)
            .fetch_one(&rig.state.platform.pool)
            .await
            .unwrap();
    assert!(archived_at.is_some(), "归档时间戳须置位");

    drop(mock);
}

/// UNHEXBIUM W5(令⑤):「已删除的条目重建同名提示名称已存在」根修 ——
/// 支付通道唯一键改**部分唯一索引**(仅 `archived_at IS NULL` 行):归档行让位,
/// 同名可重建;在用同名仍 409(唯一性本身不变)。
#[tokio::test]
async fn archived_provider_name_is_reusable_and_active_duplicate_conflicts() {
    let (rig, psp) = rig("http://pay-merchant.test", 1).await;
    let id = seed_provider(&rig, "gmpay", &psp, true).await; // name = prov-gmpay
                                                             // 造历史单 ⇒ DELETE 走软删归档(无历史单走物理删,测不到本缺陷)
    let (status, order) = create_order(&rig, id, 10.0).await;
    assert_eq!(status, StatusCode::CREATED, "{order}");
    let (status, body) = req(
        &rig.state,
        "DELETE",
        &format!("/api/v1/admin/payment-providers/{id}"),
        Some(&rig.admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "archive: {body}");
    assert_eq!(body["archived"], true, "有历史单 ⇒ 软删归档");

    // ① 归档后同名可重建(旧形态 = 必 409「名称已存在」)
    let (status, body) = req(
        &rig.state,
        "POST",
        "/api/v1/admin/payment-providers",
        Some(&rig.admin),
        Some(json!({
            "kind": "gmpay",
            "name": "prov-gmpay",
            "api_base_url": "http://pay2.test",
            "pid": "1001",
            "secret": PSP_SECRET,
            "enabled": true,
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "归档行不得再占用名字(W5 部分唯一索引): {body}"
    );
    // ② 在用同名仍 409(唯一性不因部分谓词失效)
    let (status, body) = req(
        &rig.state,
        "POST",
        "/api/v1/admin/payment-providers",
        Some(&rig.admin),
        Some(json!({
            "kind": "gmpay",
            "name": "prov-gmpay",
            "api_base_url": "http://pay3.test",
            "pid": "1002",
            "secret": PSP_SECRET,
            "enabled": true,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "在用同名仍须冲突: {body}");
    assert_eq!(code_of(&body).await, "payment_provider_conflict");
}

/// WO-156 令①:用户支付单列表 + 自助取消 + 同用户在途上限。
#[tokio::test]
async fn user_payment_orders_list_cancel_and_pending_cap() {
    let (rig, psp) = rig("http://pay-merchant.test", 1).await;
    sqlx::query("UPDATE system_settings SET value = '1' WHERE key = 'payment_max_pending_orders'")
        .execute(&rig.pool)
        .await
        .unwrap();
    let provider_id = seed_provider(&rig, "gmpay", &psp, true).await;

    let (status, first) = create_order(&rig, provider_id, 10.0).await;
    assert_eq!(status, StatusCode::CREATED, "{first}");
    let first_no = first["topup"]["topup_no"].as_str().unwrap().to_string();

    // 默认上限 1:第二单 409 + 稳定码 + 现存单号
    let (status, body) = create_order_with_key(&rig, provider_id, 10.0, "cap-second").await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(
        body["error"]["code"].as_str(),
        Some("payment_order_limit_reached")
    );
    assert!(body["error"]["message"]
        .as_str()
        .unwrap()
        .contains(&first_no));

    // 列表:本人可见 1 张 pending
    let (status, body) = req(
        &rig.state,
        "GET",
        "/api/v1/payment/orders?status=pending",
        Some(&rig.user),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["total"].as_i64(), Some(1));
    assert_eq!(
        body["orders"][0]["topup_no"].as_str(),
        Some(first_no.as_str())
    );
    assert_eq!(
        body["orders"][0]["provider_name"].as_str(),
        Some("prov-gmpay")
    );

    // 他人列表零可见
    let (status, body) = req(
        &rig.state,
        "GET",
        "/api/v1/payment/orders",
        Some(&rig.admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["total"].as_i64(), Some(0));

    // 跨用户取消 = 404(不泄露存在性)
    let (status, _) = req(
        &rig.state,
        "POST",
        &format!("/api/v1/payment/orders/{first_no}/cancel"),
        Some(&rig.admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // 本人取消 200,幂等再取消仍 200
    for _ in 0..2 {
        let (status, body) = req(
            &rig.state,
            "POST",
            &format!("/api/v1/payment/orders/{first_no}/cancel"),
            Some(&rig.user),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["topup"]["status"].as_str(), Some("canceled"));
        assert!(!body["topup"]["canceled_at"].is_null());
    }

    // 取消释放额度 ⇒ 新单可建
    let (status, again) = create_order_with_key(&rig, provider_id, 10.0, "cap-third").await;
    assert_eq!(status, StatusCode::CREATED, "{again}");

    // 已取消单不再出现在 pending 列表
    let (status, body) = req(
        &rig.state,
        "GET",
        "/api/v1/payment/orders?status=pending",
        Some(&rig.user),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["total"].as_i64(), Some(1));
    drop(rig);
}
