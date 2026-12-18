//! PINNACLE_V1 D0:主密钥轮换端到端(密文域重密封 + 内存热换 + 守卫矩阵)。
//!
//! 覆盖:①happy path 七域计数与新钥解密往返 + OAuth/凭据 reveal 证明内存已
//! 热换(DARMSTADTIUM D6/D7 扩:flows/mail_outbox/redeem 三域入矩阵);
//! ②旧钥不符/新钥形态/同钥拒绝;③非初始管理员 403;④任一行解密失败
//! 整事务回滚(fail-closed,零半迁移态)。

mod common;

use axum::body::Body;
use axum::http::{header, HeaderMap, HeaderValue, Request, StatusCode};
use serde_json::json;
use tower::ServiceExt;

use common::{access_token, bearer, build_state, pool_path, setup_db, test_config};
use hermes_core_primitives::crypto as raw_crypto;
use hermes_router_gateway::db::{api_keys, channel_credentials, channels, mail_senders, users};
use hermes_router_gateway::{db, AppState};
use hermes_router_platform::crypto;

const OLD: &str = "abababababababababababababababababababababababababababababababab";
const NEW: &str = "55667788aabbccdd00112233445566778899aabbccddeeff0011223344556677";

fn auth_headers(token: &str) -> HeaderMap {
    let mut h = bearer(token);
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    h
}

/// `http::request::Builder` 无批量 `.headers()`:逐条注入。
fn with_headers(
    mut b: axum::http::request::Builder,
    headers: HeaderMap,
) -> axum::http::request::Builder {
    for (k, v) in headers {
        if let Some(k) = k {
            b = b.header(k, v);
        }
    }
    b
}

/// (cred_id, api_key_id, sender_id, channel_id)
async fn seed_four_domains(pool: &sqlx::SqlitePool, user_id: &str) -> (i64, i64, i64, i64) {
    seed_domains(pool, user_id).await.0
}

/// DARMSTADTIUM D6/D7:七域夹具(四既有域 + 在途流/邮件出站/兑换码)。
/// 返回 (四域 id 束, flow_id, outbox_id, redeem code 明文)。
async fn seed_domains(
    pool: &sqlx::SqlitePool,
    user_id: &str,
) -> ((i64, i64, i64, i64), String, String, String) {
    // FERRUM_V1 D3：vendor 表退役 —— 渠道直持 owner + 协议集。
    let ch = channels::create(pool, "rot1", user_id, "", true, "[]")
        .await
        .unwrap();
    // DUBNIUM D8:夹具凭据域单源(占位落行后以行 id 重封;运行时唯一
    // 解密入口 = credential_secret,轮换同域)。
    let cred = channel_credentials::create(pool, ch.id, "primary", b"", "••••-1")
        .await
        .unwrap();
    let cipher = crypto::credential_secret::encrypt(OLD, cred.id, "sk-upstream-1").unwrap();
    sqlx::query("UPDATE channel_credentials SET key_cipher = ? WHERE id = ?")
        .bind(&cipher)
        .bind(cred.id)
        .execute(pool)
        .await
        .unwrap();
    let full = "sk-abcdef123456";
    let hash = crypto::sha256_hex(full.as_bytes());
    let key = api_keys::create(
        pool,
        api_keys::NewApiKey {
            user_id,
            name: "k1",
            key_prefix: "sk-abc",
            key_suffix: "56",
            key_hash: &hash,
            full_key: full,
            master_secret: OLD,
            now: db::now_epoch(),
        },
    )
    .await
    .unwrap();
    let sender = mail_senders::create(
        pool,
        "m1",
        "smtp.example",
        587,
        "u@example",
        "p@ss-word",
        "u@example",
        "starttls",
        true,
        OLD,
        db::now_epoch(),
    )
    .await
    .unwrap();
    hermes_router_oauth::upsert_provider_config(
        pool,
        &hermes_router_account::oauth_port::AccountOAuthSecretBox,
        OLD,
        "github",
        "client-id-1",
        Some("gh-secret-1"),
        true,
        None,
        None,
        None,
        "builtin",
    )
    .await
    .unwrap();
    // DARMSTADTIUM D6/D7:新三域夹具(在途流 / 邮件出站 / 兑换码,均以 OLD 密封)
    let flow_id = "flowtest12345678901234567890123456";
    // WO-111 S01 改判(判据对齐,非放宽):夹具 kind 停留 068 前旧值 `oauth_code`,
    // 与迁移 068/138 的在途流型 CHECK 五值闭集失配(CHECK constraint failed)——
    // rotate_secret 组在此前 fail-fast 全量轮中恒被更早红组遮蔽而从未执行。
    // 对齐现行闭集(`UpstreamFlowKind::ALL` 单源):authorization_code。
    let flow_plain = json!({ "kind": "authorization_code", "probe": true }).to_string();
    let flow_cipher = raw_crypto::seal(
        OLD,
        &format!("{}{flow_id}", crypto::UPSTREAM_FLOW_AAD_PREFIX),
        flow_plain.as_bytes(),
    )
    .unwrap();
    sqlx::query(
        "INSERT INTO upstream_oauth_flows (id, channel_id, provider_id, kind, payload, expires_at) \
         VALUES (?, ?, 'zcode', 'authorization_code', ?, 9999999999)",
    )
    .bind(flow_id)
    .bind(ch.id)
    .bind(&flow_cipher)
    .execute(pool)
    .await
    .unwrap();
    let outbox_id = "outboxtest12345678901234567890123";
    let outbox_plain = json!({ "code": "123456" }).to_string();
    let outbox_cipher = raw_crypto::seal(
        OLD,
        &format!(
            "{}{outbox_id}",
            hermes_router_account::mail_outbox::PAYLOAD_AAD_PREFIX
        ),
        outbox_plain.as_bytes(),
    )
    .unwrap();
    sqlx::query(
        "INSERT INTO mail_outbox (id, payload, status, attempts, next_attempt_at, created_at) \
         VALUES (?, ?, 'queued', 0, 0, 0)",
    )
    .bind(outbox_id)
    .bind(&outbox_cipher)
    .execute(pool)
    .await
    .unwrap();
    let redeem_plain = "ABCDEFGH1JK1MNOPQR22".to_string();
    let code_hash = raw_crypto::sha256_hex(redeem_plain.as_bytes());
    let code_cipher = crypto::redeem_secret::encrypt(OLD, &code_hash, &redeem_plain).unwrap();
    sqlx::query(
        "INSERT INTO gifts (id, code, kind, title, amount_micros, valid_days, created_at, updated_at) \
         VALUES (9001, 'rotate-gift', 'balance', 'rotate', 1000000, 0, 0, 0)",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO gift_code_batches (id, batch_uid, title, quantity, created_at) \
         VALUES (9001, 'rotate-batch', 'rotate', 1, 0)",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO gift_code_batch_gifts (batch_id, gift_id) VALUES (9001, 9001)")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO gift_codes (batch_id, code_hash, code_cipher, code_hint, created_at) \
         VALUES (9001, ?, ?, 'ABCDEF…QR22', 0)",
    )
    .bind(&code_hash)
    .bind(&code_cipher)
    .execute(pool)
    .await
    .unwrap();
    (
        (cred.id, key.id, sender.id, ch.id),
        flow_id.to_string(),
        outbox_id.to_string(),
        redeem_plain,
    )
}

async fn post_json(
    state: &AppState,
    token: &str,
    uri: &str,
    body: serde_json::Value,
) -> (StatusCode, serde_json::Value) {
    let resp = hermes_router_gateway::build_app(state.clone())
        .oneshot(
            with_headers(
                Request::builder().method("POST").uri(uri),
                auth_headers(token),
            )
            .body(Body::from(body.to_string()))
            .unwrap(),
        )
        .await
        .unwrap();
    let status = resp.status();
    let json = serde_json::from_slice(
        &axum::body::to_bytes(resp.into_body(), 1 << 20)
            .await
            .unwrap(),
    )
    .unwrap_or(serde_json::Value::Null);
    (status, json)
}

async fn get_json(state: &AppState, token: &str, uri: &str) -> (StatusCode, serde_json::Value) {
    let resp = hermes_router_gateway::build_app(state.clone())
        .oneshot(
            with_headers(Request::builder().method("GET").uri(uri), bearer(token))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let status = resp.status();
    let json = serde_json::from_slice(
        &axum::body::to_bytes(resp.into_body(), 1 << 20)
            .await
            .unwrap(),
    )
    .unwrap_or(serde_json::Value::Null);
    (status, json)
}

#[tokio::test]
async fn rotate_happy_path_reseals_all_domains_and_swaps_memory() {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, String::new()).await;
    let root = users::register_auto(&pool, "root", None, "hash")
        .await
        .unwrap();
    // YTTERBIUM_V1 D2(业主令②):首个注册用户 = 管理员 + 初始管理员(领域层独占判定)
    assert_eq!(root.is_admin, 1);
    assert_eq!(root.is_initial_admin, 1);
    let ((cred_id, key_id, sender_id, channel_id), flow_id, outbox_id, redeem_plain) =
        seed_domains(&pool, &root.id).await;
    // 2026-12-18:第 9 密文域(绑定令牌 access + refresh 两列)必须在轮换闭包内。
    hermes_router_oauth::binding_token::store(
        &pool,
        &root.id,
        "github",
        &hermes_router_oauth::binding_token::BindingToken {
            access_token: "gho-rotate".into(),
            refresh_token: Some("ghr-rotate".into()),
            expires_at: Some(9_999_999_999),
            scope: "read:user".into(),
            provider_account_id: "42".into(),
        },
        OLD,
        hermes_core_primitives::time::now_epoch(),
    )
    .await
    .unwrap();
    let token = access_token(&state, &root.id);

    let (status, body) = post_json(
        &state,
        &token,
        "/api/v1/admin/rotate-secret",
        json!({ "old_secret": OLD, "new_secret": NEW }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "rotate: {body}");
    assert_eq!(body["ok"], json!(true));
    assert_eq!(body["rotated"]["channel_credentials"], json!(1));
    assert_eq!(body["rotated"]["api_keys"], json!(1));
    assert_eq!(body["rotated"]["mail_senders"], json!(1));
    assert_eq!(body["rotated"]["oauth_providers"], json!(1));
    // DARMSTADTIUM D6/D7:新三域计数在册(漏注册 = 轮换后不可解,本臂钉闭包)
    assert_eq!(body["rotated"]["upstream_oauth_flows"], json!(1));
    assert_eq!(body["rotated"]["mail_outbox"], json!(1));
    assert_eq!(body["rotated"]["gift_codes"], json!(1));
    assert_eq!(body["rotated"]["oauth_binding_tokens"], json!(1));

    // 1) 渠道凭据:新钥可解、旧钥必败(DUBNIUM D8:credential 域按凭据行 id)
    let row = channel_credentials::find_by_id(&pool, channel_id, cred_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        crypto::credential_secret::decrypt(NEW, cred_id, &row.key_cipher).unwrap(),
        "sk-upstream-1"
    );
    assert!(crypto::credential_secret::decrypt(OLD, cred_id, &row.key_cipher).is_err());

    // 2) API 密钥:新钥可解
    let cipher: Vec<u8> = sqlx::query_scalar("SELECT key_cipher FROM api_keys WHERE id = ?")
        .bind(key_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        crypto::api_key_secret::decrypt(NEW, key_id, &cipher).unwrap(),
        "sk-abcdef123456"
    );
    assert!(crypto::api_key_secret::decrypt(OLD, key_id, &cipher).is_err());

    // 3) 发件口令:reveal_password 以新钥可解
    let sender = mail_senders::get(&pool, sender_id).await.unwrap().unwrap();
    assert_eq!(
        mail_senders::reveal_password(&sender, NEW).as_deref(),
        Some("p@ss-word")
    );
    assert!(mail_senders::reveal_password(&sender, OLD).is_none());

    // 4) OAuth reveal 端点(经内存持位解密)→ 证明内存已热换
    let (status, body) = get_json(
        &state,
        &token,
        "/api/v1/admin/oauth-providers/github/reveal",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "oauth reveal: {body}");
    assert!(
        serde_json::to_string(&body)
            .unwrap()
            .contains("gh-secret-1"),
        "reveal must surface plaintext via in-memory new key: {body}"
    );

    // 5) 渠道凭据 reveal 端点(同为内存持位消费路径)
    let (status, body) = get_json(
        &state,
        &token,
        &format!("/api/v1/admin/channels/{channel_id}/credentials/{cred_id}/reveal"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "cred reveal: {body}");
    assert!(
        serde_json::to_string(&body)
            .unwrap()
            .contains("sk-upstream-1"),
        "credential reveal must decrypt with new key: {body}"
    );

    // 6-8) DARMSTADTIUM D6/D7 新三域:新钥可解、旧钥必败(轮换闭包判据)
    let (flow_cipher,): (Vec<u8>,) =
        sqlx::query_as("SELECT payload FROM upstream_oauth_flows WHERE id = ?")
            .bind(&flow_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let flow_aad = format!("{}{flow_id}", crypto::UPSTREAM_FLOW_AAD_PREFIX);
    assert!(raw_crypto::open(NEW, &flow_aad, &flow_cipher).is_ok());
    assert!(raw_crypto::open(OLD, &flow_aad, &flow_cipher).is_err());

    let (outbox_cipher,): (Vec<u8>,) =
        sqlx::query_as("SELECT payload FROM mail_outbox WHERE id = ?")
            .bind(&outbox_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let outbox_aad = format!(
        "{}{outbox_id}",
        hermes_router_account::mail_outbox::PAYLOAD_AAD_PREFIX
    );
    assert!(raw_crypto::open(NEW, &outbox_aad, &outbox_cipher).is_ok());
    assert!(raw_crypto::open(OLD, &outbox_aad, &outbox_cipher).is_err());

    // 9) 绑定令牌:access + refresh 两列都随轮换重密封(漏一列 = 过期后无法续期)
    let rotated = hermes_router_oauth::binding_token::load(&pool, &root.id, "github", NEW)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(rotated.access_token, "gho-rotate");
    assert_eq!(rotated.refresh_token.as_deref(), Some("ghr-rotate"));
    assert!(
        hermes_router_oauth::binding_token::load(&pool, &root.id, "github", OLD)
            .await
            .is_err()
    );

    let (code_hash, code_cipher): (String, Vec<u8>) = sqlx::query_as(
        "SELECT code_hash, code_cipher FROM gift_codes WHERE code_cipher IS NOT NULL",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        crypto::redeem_secret::decrypt(NEW, &code_hash, &code_cipher).unwrap(),
        redeem_plain
    );
    assert!(crypto::redeem_secret::decrypt(OLD, &code_hash, &code_cipher).is_err());
}

#[tokio::test]
async fn rotate_validates_old_new_and_identity() {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, String::new()).await;
    let root = users::register_auto(&pool, "root", None, "hash")
        .await
        .unwrap();
    seed_four_domains(&pool, &root.id).await;
    let token = access_token(&state, &root.id);

    // 旧钥不符 → 400 old_secret_mismatch
    let (status, body) = post_json(
        &state,
        &token,
        "/api/v1/admin/rotate-secret",
        json!({ "old_secret": "ff".repeat(32), "new_secret": NEW }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"]["code"], json!("old_secret_mismatch"));

    // 新钥形态非法 → 400 invalid_new_secret
    let (status, body) = post_json(
        &state,
        &token,
        "/api/v1/admin/rotate-secret",
        json!({ "old_secret": OLD, "new_secret": "AABBccdd" }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"]["code"], json!("invalid_new_secret"));

    // 新旧相同 → 400 invalid_new_secret
    let (status, body) = post_json(
        &state,
        &token,
        "/api/v1/admin/rotate-secret",
        json!({ "old_secret": OLD, "new_secret": OLD }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"]["code"], json!("invalid_new_secret"));

    // 非初始管理员(is_admin=1)→ 403 initial_admin_required
    let bob = users::register_auto(&pool, "bob", None, "hash")
        .await
        .unwrap();
    sqlx::query("UPDATE users SET is_admin = 1, admin_role = 'super_admin' WHERE id = ?")
        .bind(&bob.id)
        .execute(&pool)
        .await
        .unwrap();
    let bob_token = access_token(&state, &bob.id);
    let (status, body) = post_json(
        &state,
        &bob_token,
        "/api/v1/admin/rotate-secret",
        json!({ "old_secret": OLD, "new_secret": NEW }),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "expected 403: {body}");
    assert_eq!(body["error"]["code"], json!("initial_admin_required"));
}

#[tokio::test]
async fn rotate_rolls_back_entirely_when_any_row_is_undecryptable() {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, String::new()).await;
    let root = users::register_auto(&pool, "root", None, "hash")
        .await
        .unwrap();
    let (_, key_id, _, channel_id) = seed_four_domains(&pool, &root.id).await;

    // 掺入一行不可解密的渠道凭据(随机字节,非本域密文)→ 整事务必须回滚
    channel_credentials::create(&pool, channel_id, "garbage", &[0u8; 40], "••••x")
        .await
        .unwrap();

    let token = access_token(&state, &root.id);
    let (status, body) = post_json(
        &state,
        &token,
        "/api/v1/admin/rotate-secret",
        json!({ "old_secret": OLD, "new_secret": NEW }),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "expected 409: {body}");
    assert_eq!(body["error"]["code"], json!("secret_rotation_failed"));

    // fail-closed:先处理的可解行(api_keys)密文必须仍是旧钥形态(零半迁移)
    let cipher: Vec<u8> = sqlx::query_scalar("SELECT key_cipher FROM api_keys WHERE id = ?")
        .bind(key_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        crypto::api_key_secret::decrypt(OLD, key_id, &cipher).unwrap(),
        "sk-abcdef123456"
    );
    assert!(crypto::api_key_secret::decrypt(NEW, key_id, &cipher).is_err());
}
