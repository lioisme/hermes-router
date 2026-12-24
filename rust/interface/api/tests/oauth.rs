//! OAuth 授权码登录端到端(AURUM_V1 D8;HARMONY_V1 D7/D8 收口):mock 提供方
//! 注入注册表,覆盖 start/callback 登录-建号、用户名冲突/保留名后缀、state CSRF
//! (错误路径清 cookie)、绑定/解绑守卫、门禁拆分(oauth_signup_disabled 与
//! registration_disabled 解耦)、404/503/403 提供方三态分码、PUT client_id 保留、
//! public/config providers 数组。

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::{build_app, config::Config, db::users, AppState};
use hermes_router_oauth::port::OAuthSecretBox;
use hermes_router_oauth::{
    OAuthError, OAuthProfile, OAuthProvider, OAuthRegistry, ProviderCredentials,
};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use sqlx::SqlitePool;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use tower::ServiceExt;

/// mock 提供方:exchange/profile 纯内存合成(免 HTTP mock server);
/// code 单次消费 + 可配置失败,覆盖重放与上游故障路径。
struct MockProvider {
    id: &'static str,
    state: Arc<MockState>,
}

/// ⚠ `declares_level`(PALLADIUM D10 / V87)不参与 derive 的 false 缺省 ——
/// 构造点 `mock_state()` 一律显式置 true,以保持既有语义「mock 恒声明等级」。
#[derive(Default)]
struct MockState {
    fail_exchange: AtomicBool,
    used_codes: Mutex<std::collections::HashSet<String>>,
    login: Mutex<String>,
    account_id: AtomicI64,
    email: Mutex<Option<String>>,
    /// FORGE_V1 D10:mock 账号注册时间(epoch 秒;None = 未声明)
    created_at: Mutex<Option<i64>>,
    // OSMIUM_V1 D12:提供方账号等级(等级门禁断言源;None = 声明而未取得)
    level: Mutex<Option<String>>,
    /// FORGE_V1 D9:提供方原始档案 JSON(档案 raw 落库断言源)
    raw: Mutex<Option<Value>>,
    /// FORGE_V1 D9:`public_profile`(手动刷新腿)出站次数
    public_calls: AtomicI64,
    /// PALLADIUM_V1 D10(V87):该平台是否**声明**等级 claim。缺省 true(既有语义不变);
    /// 置 false 即模拟「自建平台不返回等级」—— 门槛序列必须继续判下一闸,不得整段放行。
    declares_level: AtomicBool,
}

impl MockState {
    /// 唯一构造入口(derive 的 bool 缺省是 false ⇒ 会让等级闸静默失效,故显式工厂)
    fn new() -> Self {
        Self {
            declares_level: AtomicBool::new(true),
            ..Self::default()
        }
    }
}

impl MockState {
    /// PALLADIUM D10:翻转等级声明旗标(true = 该平台会返回 level)
    fn set_declares_level(&self, on: bool) {
        self.declares_level.store(on, Ordering::SeqCst);
    }

    fn set_profile(&self, account_id: i64, login: &str, email: Option<&str>) {
        self.account_id.store(account_id, Ordering::SeqCst);
        *self.login.lock().unwrap() = login.to_string();
        *self.email.lock().unwrap() = email.map(String::from);
    }

    /// FORGE_V1 D10:附加 created_at(账号年龄门禁断言源)
    fn set_created_at(&self, created_at: Option<i64>) {
        *self.created_at.lock().unwrap() = created_at;
    }

    // OSMIUM_V1 D12:附加等级(逗号白名单在小写归一后比对)
    fn set_level(&self, level: Option<&str>) {
        *self.level.lock().unwrap() = level.map(String::from);
    }

    /// FORGE_V1 D9:附加原始档案(仅 public_profile 腿回传,模拟刷新补拉)
    fn set_raw(&self, raw: Option<Value>) {
        *self.raw.lock().unwrap() = raw;
    }

    fn public_calls(&self) -> i64 {
        self.public_calls.load(Ordering::SeqCst)
    }
}

#[async_trait::async_trait]
impl OAuthProvider for MockProvider {
    fn id(&self) -> &str {
        self.id
    }

    fn scope(&self) -> &str {
        "read:user"
    }

    /// 2026-12-18:让绑定/登录回调真实走 `oauth_binding_tokens` 落库路径
    /// (旧测试声明位缺省 false,整条持久化路径是 no-op)。
    fn persists_access_token(&self) -> bool {
        true
    }

    /// FORGE_V1 D10:mock 声明 created_at 路径(年龄门禁生效前提)
    fn declares_created_at(&self) -> bool {
        true
    }

    // OSMIUM_V1 D12:等级门禁同样按声明主体生效(等级值由 `set_level` 给;
    // PALLADIUM_V1 D10 加一枚**声明旗标**,用于证「未声明等级 ⇒ 本闸不判并继续下一闸」)
    fn declares_level(&self) -> bool {
        self.state.declares_level.load(Ordering::SeqCst)
    }

    fn authorize_url(
        &self,
        creds: &ProviderCredentials,
        state: &str,
        redirect_uri: Option<&str>,
        _pkce_verifier: Option<&str>,
    ) -> String {
        // PINNACLE_V1 D2:回显 redirect_uri(多线路派生端到端断言源)
        let mut url = format!(
            "https://auth.example.test/authorize?client_id={}&state={}",
            creds.client_id, state
        );
        if let Some(r) = redirect_uri {
            url.push_str(&format!("&redirect_uri={r}"));
        }
        url
    }

    async fn exchange(
        &self,
        _http: &reqwest::Client,
        _creds: &ProviderCredentials,
        code: &str,
        _redirect_uri: Option<&str>,
        _pkce_verifier: Option<&str>,
    ) -> Result<hermes_router_oauth::OAuthToken, OAuthError> {
        if self.state.fail_exchange.load(Ordering::SeqCst) {
            return Err(OAuthError::Exchange("mock upstream down".into()));
        }
        let mut used = self.state.used_codes.lock().unwrap();
        if !used.insert(code.to_string()) {
            return Err(OAuthError::Exchange("code reused".into()));
        }
        Ok(hermes_router_oauth::OAuthToken {
            access_token: "tok-1".into(),
            refresh_token: Some("refresh-1".into()),
            expires_in: Some(3600),
            scope: Some("read:user".into()),
        })
    }

    /// 刷新腿:轮换 access + refresh,供领取路径无感续期测试。
    async fn refresh(
        &self,
        _http: &reqwest::Client,
        _creds: &ProviderCredentials,
        _refresh_token: &str,
    ) -> Result<hermes_router_oauth::OAuthToken, OAuthError> {
        Ok(hermes_router_oauth::OAuthToken {
            access_token: "tok-2".into(),
            refresh_token: Some("refresh-2".into()),
            expires_in: Some(3600),
            scope: Some("read:user".into()),
        })
    }

    async fn profile(
        &self,
        _http: &reqwest::Client,
        _creds: &ProviderCredentials,
        _token: &str,
    ) -> Result<OAuthProfile, OAuthError> {
        Ok(OAuthProfile {
            provider_account_id: self.state.account_id.load(Ordering::SeqCst).to_string(),
            username: self.state.login.lock().unwrap().clone(),
            created_at_epoch: *self.state.created_at.lock().unwrap(),
            level: self.state.level.lock().unwrap().clone(),
            raw: self.state.raw.lock().unwrap().clone(),
            email: self.state.email.lock().unwrap().clone(),
        })
    }

    /// FORGE_V1 D9:公开档案腿(免 token 手动刷新;出站计数 = 刷新真实发生证据)
    async fn public_profile(
        &self,
        _http: &reqwest::Client,
        username: &str,
    ) -> Result<OAuthProfile, OAuthError> {
        self.state.public_calls.fetch_add(1, Ordering::SeqCst);
        Ok(OAuthProfile {
            provider_account_id: self.state.account_id.load(Ordering::SeqCst).to_string(),
            username: username.to_string(),
            created_at_epoch: *self.state.created_at.lock().unwrap(),
            level: self.state.level.lock().unwrap().clone(),
            raw: self.state.raw.lock().unwrap().clone(),
            email: self.state.email.lock().unwrap().clone(),
        })
    }
}

/// 测试密文盒:明文直存(功能等价;reload 解密往返可用)
struct TestSecretBox;

impl OAuthSecretBox for TestSecretBox {
    fn seal(&self, _k: &str, _p: &str, plain: &str) -> Result<Vec<u8>, String> {
        Ok(plain.as_bytes().to_vec())
    }
    fn unseal(&self, _k: &str, _p: &str, cipher: &[u8]) -> Result<String, String> {
        String::from_utf8(cipher.to_vec()).map_err(|e| e.to_string())
    }
    fn rotate(&self, _o: &str, _n: &str, _p: &str, cipher: &[u8]) -> Result<Vec<u8>, String> {
        Ok(cipher.to_vec())
    }
}

async fn req(
    state: &AppState,
    method: &str,
    uri: &str,
    token: Option<&str>,
    cookies: &[String],
    body: Option<Value>,
) -> (StatusCode, Value, Vec<String>) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(t) = token {
        builder = builder.header("authorization", format!("Bearer {t}"));
    }
    if !cookies.is_empty() {
        builder = builder.header("cookie", cookies.join("; "));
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
    let set_cookies: Vec<String> = resp
        .headers()
        .get_all(axum::http::header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok().map(String::from))
        .collect();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        set_cookies,
    )
}

/// SPECTRUM D8-F3:state cookie = `{provider}:{mode}:{nonce}`,测试侧剥出末段
/// nonce 作为回调 state(nonce 为 hex,provider/mode 无冒号)。
/// TUNGSTEN_V1 D4:state 原值改从 start 响应的 `authorize_url` query 提取
/// (前端真实路径;cookie 现为 `sha256(state)` 不透明引用,不可逆解析)。
fn state_nonce_from_url(authorize_url: &str) -> Option<String> {
    let q = authorize_url.split('?').nth(1)?;
    q.split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=')?;
        (k == "state").then(|| v.to_string())
    })
}

fn state_cookie_raw(set_cookies: &[String]) -> Option<String> {
    set_cookies.iter().find_map(|c| {
        let (k, v) = c.split_once('=')?;
        (k.trim() == "tr_oauth").then(|| v.split(';').next().unwrap_or_default().trim().to_string())
    })
}

async fn app_with_mock() -> (
    AppState,
    SqlitePool,
    tempfile::TempDir,
    Arc<MockState>,
    String,
    String,
) {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg.clone(), "http://127.0.0.1:1".into()).await;
    // root 管理员 + alice 普通用户(绑定/守卫用例数据)
    let admin = users::register_auto(&pool, "root", Some("root@x.com"), "h")
        .await
        .unwrap();
    sqlx::query("UPDATE users SET is_admin = 1, admin_role = 'super_admin' WHERE id = ?")
        .bind(&admin.id)
        .execute(&pool)
        .await
        .unwrap();
    let alice = users::register_auto(&pool, "alice", Some("alice@x.com"), "h")
        .await
        .unwrap();
    let admin_token = access_token(&state, &admin.id);
    let user_token = access_token(&state, &alice.id);

    let (mock_state, registry) = mock_registry(&cfg);
    (
        state.with_oauth(Arc::new(registry)),
        pool,
        dir,
        mock_state,
        admin_token,
        user_token,
    )
}

/// PINNACLE_V1 D2:派生用例复用同一 mock 注册表构造(与 app_with_mock 同径)。
fn mock_registry(cfg: &Config) -> (Arc<MockState>, OAuthRegistry) {
    let mock_state = Arc::new(MockState {
        account_id: AtomicI64::new(4242),
        ..MockState::new()
    });
    let registry = OAuthRegistry::new(
        reqwest::Client::new(),
        Arc::new(TestSecretBox),
        vec![Arc::new(MockProvider {
            id: "mock",
            state: mock_state.clone(),
        })],
        [(
            "mock".to_string(),
            ProviderCredentials::new("cid", "secret"),
        )]
        .into_iter()
        .collect(),
    )
    // ZENITH_V1 D16:主密钥与 config 同源 —— PUT 写密文后热重建可解密,
    // 覆盖「写凭据 → reload → 合成 is_enabled 生效」全链(原 harness 缺失,
    // reload 解密 fail-closed 跳过,恰为线上「凭据保存不上」盲区)。
    .with_master_key(cfg.channel_secret.clone());
    (mock_state, registry)
}

#[tokio::test]
async fn oauth_start_returns_authorize_url_and_state_cookie() {
    let (state, _pool, _dir, _mock, _, _) = app_with_mock().await;
    let (status, body, cookies) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/mock/start",
        None,
        &[],
        None,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert!(
        body["authorize_url"]
            .as_str()
            .unwrap()
            .contains("client_id=cid&state="),
        "{body}"
    );
    assert!(
        cookies.iter().any(|c| c.starts_with("tr_oauth=")),
        "state cookie 必须下发"
    );
    let any_cookie = cookies
        .iter()
        .any(|c| c.contains("HttpOnly") && c.contains("SameSite=Lax"));
    assert!(any_cookie, "state cookie 必须 HttpOnly + SameSite=Lax");
    // 未注册提供方 → 404;已注册未配置凭据 → 503
    let (status, body, _) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/nope/start",
        None,
        &[],
        None,
    )
    .await;
    assert_eq!(status, 404);
    assert_eq!(body["error"]["code"], json!("oauth_provider_not_found"));
    let bare_registry = OAuthRegistry::new(
        reqwest::Client::new(),
        Arc::new(TestSecretBox),
        vec![Arc::new(MockProvider {
            id: "mock",
            state: Arc::new(MockState::new()),
        })],
        Default::default(),
    );
    let state2 = state.with_oauth(Arc::new(bare_registry));
    let (status, body, _) = req(
        &state2,
        "POST",
        "/api/v1/auth/oauth/mock/start",
        None,
        &[],
        None,
    )
    .await;
    assert_eq!(status, 503);
    assert_eq!(body["error"]["code"], json!("oauth_provider_unconfigured"));
}

/// OGANESSON_V1 T2.3(要求 5):前后端分域部署下三方 cookie 不可依赖 ——
/// start 响应把 state 直接交给前端(浏览器 nonce),回调**无 cookie** 仍完成;
/// 未知 state 依旧 401(服务端行 = 单次消费 + TTL + provider 绑定)。
#[tokio::test]
async fn oauth_callback_accepts_browser_nonce_without_cookie() {
    let (state, _pool, _dir, mock, _, _) = app_with_mock().await;
    let (status, body, _cookies) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/mock/start",
        None,
        &[],
        None,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let nonce = body["state"]
        .as_str()
        .expect("redirect start must return the browser nonce")
        .to_string();
    assert_eq!(
        Some(nonce.clone()),
        state_nonce_from_url(body["authorize_url"].as_str().unwrap()),
        "响应 state 与授权 URL 内嵌同源"
    );

    mock.set_profile(88, "cookie-less", None);
    let (status, body, _) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/mock/callback",
        None,
        &[],
        Some(json!({ "code": "c-nocookie", "state": nonce })),
    )
    .await;
    assert_eq!(status, 200, "无 cookie 的浏览器 nonce 回调必须成功: {body}");

    // 未知 state(前端未发起)→ 401
    let (status, body, _) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/mock/callback",
        None,
        &[],
        Some(json!({ "code": "c-bogus", "state": "deadbeef" })),
    )
    .await;
    assert_eq!(status, 401);
    assert_eq!(body["error"]["code"], json!("oauth_state_invalid"));
}

#[tokio::test]
async fn oauth_state_cookie_binds_provider() {
    // AURORA_V1:state cookie = `{provider}:{nonce}` —— 回调 path provider 与
    // cookie 提供方不一致 → 401 state invalid(nonce 相同也拒绝,杜绝跨提供方
    // state 混淆);旧格式裸 nonce cookie 解析失败同径。
    let (state, _pool, _dir, mock, _, _) = app_with_mock().await;
    // 注册第二提供方 mock2(同凭据),构造跨提供方回调面
    let registry = OAuthRegistry::new(
        reqwest::Client::new(),
        Arc::new(TestSecretBox),
        vec![
            Arc::new(MockProvider {
                id: "mock",
                state: mock.clone(),
            }),
            Arc::new(MockProvider {
                id: "mock2",
                state: Arc::new(MockState::new()),
            }),
        ],
        [
            (
                "mock".to_string(),
                ProviderCredentials::new("cid", "secret"),
            ),
            (
                "mock2".to_string(),
                ProviderCredentials::new("cid2", "secret2"),
            ),
        ]
        .into_iter()
        .collect(),
    );
    let state = state.with_oauth(Arc::new(registry));

    let (s1, b1, cookies) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/mock/start",
        None,
        &[],
        None,
    )
    .await;
    assert_eq!(s1, 200, "{b1}");
    let nonce = state_nonce_from_url(b1["authorize_url"].as_str().unwrap()).unwrap();
    // TUNGSTEN_V1 D4:cookie = sha256(state) 不透明引用(provider/mode 在服务端行)
    {
        let raw = state_cookie_raw(&cookies).unwrap();
        assert_eq!(
            raw,
            hermes_core_primitives::crypto::sha256_hex(nonce.as_bytes()),
            "cookie 必须为 state 哈希引用: {raw}"
        );
    }

    // 同提供方 + 正确 nonce → 通过(建号,后续断言只看状态码)
    mock.set_profile(77, "provider-bound", None);
    let (status, body, _) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/mock/callback",
        None,
        &cookies,
        Some(json!({"code": "c-bound", "state": nonce})),
    )
    .await;
    assert_eq!(status, 200, "{body}");

    // 跨提供方:start 于 mock,回调投递 mock2(nonce 一致)→ 401
    let (s2, b2, cookies) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/mock/start",
        None,
        &[],
        None,
    )
    .await;
    assert_eq!(s2, 200, "{b2}");
    let nonce = state_nonce_from_url(b2["authorize_url"].as_str().unwrap()).unwrap();
    let (status, body, _) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/mock2/callback",
        None,
        &cookies,
        Some(json!({"code": "c-x", "state": nonce})),
    )
    .await;
    assert_eq!(status, 401);
    assert_eq!(body["error"]["code"], json!("oauth_state_invalid"));

    // 旧格式裸 nonce cookie(升级前残留)→ 解析失败 401
    let legacy = vec!["tr_oauth=deadbeef".to_string()];
    let (status, body, _) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/mock/callback",
        None,
        &legacy,
        Some(json!({"code": "c-y", "state": "deadbeef"})),
    )
    .await;
    assert_eq!(status, 401);
    assert_eq!(body["error"]["code"], json!("oauth_state_invalid"));
}

#[tokio::test]
async fn oauth_state_cookie_embeds_mode_and_rejects_legacy_shapes() {
    // SPECTRUM D8-F3:mode 编入 state cookie(单一事实源);旧两段格式与
    // 非法 mode 一律 401 —— 消灭 mode cookie 丢失时静默回落 login 的身份错绑路径。
    let (state, pool, _dir, mock, _, user_token) = app_with_mock().await;
    let (uid,): (String,) = sqlx::query_as("SELECT id FROM users WHERE username='alice'")
        .fetch_one(&pool)
        .await
        .unwrap();
    let h = hermes_router_account::password::hash_password("Passw0rd8").unwrap();
    sqlx::query("UPDATE users SET password_hash = ? WHERE id = ?")
        .bind(&h)
        .bind(&uid)
        .execute(&pool)
        .await
        .unwrap();
    // CURIUM D6(CU-14):直改库 = 带外写,显式推高鉴权纪元(生产对应 = set_password)
    hermes_core_primitives::auth_epoch::bump();
    // link/start → cookie 单枚哈希引用(mode 在服务端行;TUNGSTEN_V1 D4)
    let (_, b_link, cookies) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/mock/link/start",
        Some(&user_token),
        &[],
        Some(json!({"current_password": "Passw0rd8"})),
    )
    .await;
    let nonce_a = state_nonce_from_url(b_link["authorize_url"].as_str().unwrap()).unwrap();
    let raw = state_cookie_raw(&cookies).unwrap();
    // TUNGSTEN_V1 D4:cookie = sha256(state) 单枚不透明引用(mode 在服务端行)
    assert_eq!(
        raw.len(),
        64,
        "cookie 必须为 64 位十六进制 state 哈希: {raw}"
    );
    // 旧两段格式 {provider}:{nonce}(AURORA 残留)→ 401
    let nonce2 = "b".repeat(64);
    let legacy2 = vec![format!("tr_oauth=mock:{nonce2}")];
    let (status, body, _) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/mock/callback",
        Some(&user_token),
        &legacy2,
        Some(json!({"code": "c-legacy2", "state": nonce2})),
    )
    .await;
    assert_eq!(status, 401);
    assert_eq!(body["error"]["code"], json!("oauth_state_invalid"));
    // 非法 mode 段 → 401(即便其余全对)
    let nonce3 = "c".repeat(64);
    let bad_mode = vec![format!("tr_oauth=mock:admin:{nonce3}")];
    let (status, body, _) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/mock/callback",
        Some(&user_token),
        &bad_mode,
        Some(json!({"code": "c-badmode", "state": nonce3})),
    )
    .await;
    assert_eq!(status, 401);
    assert_eq!(body["error"]["code"], json!("oauth_state_invalid"));
    // link cookie 无 JWT 回调 → 401 invalid_credentials(mode 不再可被
    // 「无 mode cookie」降级为 login —— 旧缺陷路径已根除)
    let (status, body, _) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/mock/callback",
        None,
        &cookies,
        Some(json!({"code": "c-nojwt", "state": nonce_a})),
    )
    .await;
    assert_eq!(status, 401, "{body}");
    assert_eq!(body["error"]["code"], json!("invalid_credentials"));
    // PALLADIUM_V1 D10b(V86):上面那次**被拒**的回调已经把 this nonce 消费掉了 ——
    // 服务端在途表单次使用,失败重试不得复用同一枚 state(旧形态可无限重放)。
    // 因此这里如实断「复用即拒」,再按浏览器真实行为**重新发起** link/start。
    let (status, body, _) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/mock/callback",
        Some(&user_token),
        &cookies,
        Some(json!({"code": "c-retry", "state": nonce_a})),
    )
    .await;
    assert_eq!(status, 401, "被拒过的 state 不得再被接受: {body}");
    assert_eq!(body["error"]["code"], json!("oauth_state_invalid"));

    // 带 JWT 走 link → 绑定成功(新一轮 state)
    let (_, b_fresh, fresh) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/mock/link/start",
        Some(&user_token),
        &[],
        Some(json!({"current_password": "Passw0rd8"})),
    )
    .await;
    let nonce_fresh = state_nonce_from_url(b_fresh["authorize_url"].as_str().unwrap()).unwrap();
    mock.set_profile(202, "mode-bound", None);
    let (status, body, _) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/mock/callback",
        Some(&user_token),
        &fresh,
        Some(json!({"code": "c-final", "state": nonce_fresh})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["linked"], json!(true));
}

#[tokio::test]
async fn oauth_callback_registers_and_logs_in() {
    let (state, pool, _dir, mock, _, _) = app_with_mock().await;
    mock.set_profile(4242, "octocat", Some("octo@example.com"));
    // start 拿 state(模拟浏览器 cookie 往返)
    let (_s1, b1, cookies) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/mock/start",
        None,
        &[],
        None,
    )
    .await;
    assert_eq!(_s1, 200, "{b1}");
    let nonce1 = state_nonce_from_url(b1["authorize_url"].as_str().unwrap()).unwrap();
    // state 错配 → 401
    let (status, body, _) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/mock/callback",
        None,
        &cookies,
        Some(json!({"code": "c1", "state": "wrong"})),
    )
    .await;
    assert_eq!(status, 401);
    assert_eq!(body["error"]["code"], json!("oauth_state_invalid"));
    // 正常回调 → 自动建号 + 签发双 token
    let (status, body, cleared) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/mock/callback",
        None,
        &cookies,
        Some(json!({"code": "c1", "state": nonce1})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let access = body["access_token"].as_str().unwrap().to_string();
    assert!(body["refresh_token"].as_str().is_some());
    assert!(
        cleared.iter().any(|c| c.contains("Max-Age=0")),
        "state cookie 必须单次消费"
    );
    // 账号语义:username 取 login;密码空串哨兵;身份表落行
    let row: (String, String) = sqlx::query_as(
        "SELECT username, password_hash FROM users WHERE email = 'octo@example.com'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(row.0, "octocat");
    assert_eq!(row.1, "", "OAuth 账号无密码(空串哨兵)");
    let identities: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM user_oauth_identities WHERE provider='mock'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(identities, 1);
    // access token 可用(/auth/me);再次回调同身份 → 直接登录(非建号)
    let (status, me, _) = req(&state, "GET", "/api/v1/auth/me", Some(&access), &[], None).await;
    assert_eq!(status, 200);
    assert_eq!(me["user"]["username"], json!("octocat"));
    let users_before: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
        .fetch_one(&pool)
        .await
        .unwrap();
    let (_s1, b1, cookies2) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/mock/start",
        None,
        &[],
        None,
    )
    .await;
    assert_eq!(_s1, 200, "{b1}");
    let nonce2 = state_nonce_from_url(b1["authorize_url"].as_str().unwrap()).unwrap();
    let (status, body, _) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/mock/callback",
        None,
        &cookies2,
        Some(json!({"code": "c2", "state": nonce2})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let users_after: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(users_before, users_after, "已绑身份二次登录不建号");
    // code 重放(同 code 二次交换)→ mock 单次消费 → 502 oauth_exchange_failed
    let (_s1, b1, cookies3) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/mock/start",
        None,
        &[],
        None,
    )
    .await;
    assert_eq!(_s1, 200, "{b1}");
    let nonce3 = state_nonce_from_url(b1["authorize_url"].as_str().unwrap()).unwrap();
    let (status, body, _) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/mock/callback",
        None,
        &cookies3,
        Some(json!({"code": "c1", "state": nonce3})),
    )
    .await;
    assert_eq!(status, 502);
    assert_eq!(body["error"]["code"], json!("oauth_exchange_failed"));
    let _ = pool;
}

#[tokio::test]
async fn oauth_username_conflict_and_reserved_suffix() {
    let (state, pool, _dir, mock, _, _) = app_with_mock().await;
    // 占用既有用户名 → 后缀 -gh
    users::register_auto(&pool, "octocat", None, "h")
        .await
        .unwrap();
    mock.set_profile(1, "octocat", None);
    let (_s1, b1, cookies) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/mock/start",
        None,
        &[],
        None,
    )
    .await;
    assert_eq!(_s1, 200, "{b1}");
    let nonce = state_nonce_from_url(b1["authorize_url"].as_str().unwrap()).unwrap();
    let (status, _, _) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/mock/callback",
        None,
        &cookies,
        Some(json!({"code": "c1", "state": nonce})),
    )
    .await;
    assert_eq!(status, 200);
    let (username,): (String,) = sqlx::query_as(
        "SELECT username FROM users u JOIN user_oauth_identities o ON o.user_id = u.id \
         WHERE o.provider = 'mock' AND o.provider_account_id = '1'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    // FORGE_V1 D6:候选链通用化(零 `-gh` 具名;provider id 进链)——
    // 策略窗(4..=7 alnum)下 sanitize:"octocat-mock"→"octocatmock"(11>7)✗ →
    // "octocat-mock1"→"octocatmock1"(12)✗ → "mock1"(5)✓
    // "octocat-gh"→"octocatgh"(9>7)✗ → "user1"(5)✓
    assert_eq!(username, "mock1");

    // 保留名 test → 后缀 test-gh(内置目录经迁移种子已生效)
    mock.set_profile(2, "test", None);
    let (_s1, b1, cookies) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/mock/start",
        None,
        &[],
        None,
    )
    .await;
    assert_eq!(_s1, 200, "{b1}");
    let nonce = state_nonce_from_url(b1["authorize_url"].as_str().unwrap()).unwrap();
    let (status, _, _) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/mock/callback",
        None,
        &cookies,
        Some(json!({"code": "c2", "state": nonce})),
    )
    .await;
    assert_eq!(status, 200);
    let (username,): (String,) = sqlx::query_as(
        "SELECT username FROM users u JOIN user_oauth_identities o ON o.user_id = u.id \
         WHERE o.provider = 'mock' AND o.provider_account_id = '2'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    // "test" 保留 → "test-gh" sanitize 为 "testgh"(6,非保留)✓
    assert_eq!(username, "mock2");
}

#[tokio::test]
async fn oauth_signup_ignores_password_registration_gate() {
    // HARMONY_V1 D8:门禁拆分 —— registration_enabled=false(站内注册关)
    // 不再阻断 OAuth 建号;`oauth_signup_enabled` 是 OAuth 建号唯一总闸。
    let (state, _pool, _dir, mock, _, _) = app_with_mock().await;
    sqlx::query("UPDATE system_settings SET value = 'false' WHERE key = 'registration_enabled'")
        .execute(&_pool)
        .await
        .unwrap();
    mock.set_profile(7, "newbie", None);
    let (_s1, b1, cookies) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/mock/start",
        None,
        &[],
        None,
    )
    .await;
    assert_eq!(_s1, 200, "{b1}");
    let nonce = state_nonce_from_url(b1["authorize_url"].as_str().unwrap()).unwrap();
    let (status, body, _) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/mock/callback",
        None,
        &cookies,
        Some(json!({"code": "c1", "state": nonce})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert!(
        body["access_token"].is_string(),
        "关站内注册后 OAuth 建号放行"
    );
}

#[tokio::test]
async fn oauth_signup_disabled_gate() {
    // HARMONY_V1 D8:oauth_signup_enabled=false → 403 oauth_signup_disabled
    // (与站内注册门 403 registration_disabled 可辨)
    let (state, _pool, _dir, mock, _, _) = app_with_mock().await;
    // 新键无迁移播种行 → 用 upsert(UPDATE 不命中即零行)
    sqlx::query(
        "INSERT INTO system_settings(key, value, updated_at) VALUES ('oauth_signup_enabled', 'false', 'test') \
         ON CONFLICT(key) DO UPDATE SET value = 'false'",
    )
    .execute(&_pool)
    .await
    .unwrap();
    mock.set_profile(8, "blocked", None);
    let (_s1, b1, cookies) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/mock/start",
        None,
        &[],
        None,
    )
    .await;
    assert_eq!(_s1, 200, "{b1}");
    let nonce = state_nonce_from_url(b1["authorize_url"].as_str().unwrap()).unwrap();
    let (status, body, cleared) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/mock/callback",
        None,
        &cookies,
        Some(json!({"code": "c1", "state": nonce})),
    )
    .await;
    assert_eq!(status, 403);
    assert_eq!(body["error"]["code"], json!("oauth_signup_disabled"));
    // F15:错误路径同样清除 state/mode cookie(单次消费语义贯穿失败路径)
    assert!(
        cleared.iter().any(|c| c.starts_with("tr_oauth=;")),
        "state cookie must be cleared on error path: {cleared:?}"
    );
    assert!(
        cleared.iter().any(|c| c.starts_with("tr_oauth_mode=;")),
        "mode cookie must be cleared on error path: {cleared:?}"
    );
}

#[tokio::test]
async fn oauth_disabled_provider_distinct_from_unconfigured() {
    // HARMONY_V1 F14 三态分码:停用(DB is_enabled=0)→ 403
    // oauth_provider_disabled;启用但无密文 → 503 oauth_provider_unconfigured
    let (state, pool, _dir, _mock, _, _) = app_with_mock().await;
    sqlx::query(
        "INSERT INTO oauth_providers(provider, client_id, client_secret_cipher, is_enabled, updated_at) \
         VALUES ('mock', 'cid', NULL, 0, 1767225600)",
    )
    .execute(&pool)
    .await
    .unwrap();
    state.platform.oauth.reload(&pool).await.unwrap();
    let (status, body, _) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/mock/start",
        None,
        &[],
        None,
    )
    .await;
    assert_eq!(status, 403);
    assert_eq!(body["error"]["code"], json!("oauth_provider_disabled"));

    // 管理员重新启用(仍无密文)→ 503 未配置(与停用可辨)
    sqlx::query("UPDATE oauth_providers SET is_enabled = 1 WHERE provider = 'mock'")
        .execute(&pool)
        .await
        .unwrap();
    state.platform.oauth.reload(&pool).await.unwrap();
    let (status, body, _) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/mock/start",
        None,
        &[],
        None,
    )
    .await;
    assert_eq!(status, 503);
    assert_eq!(body["error"]["code"], json!("oauth_provider_unconfigured"));
}

#[tokio::test]
async fn oauth_provider_put_preserves_client_id() {
    // HARMONY_V1 F13:PUT 仅携带 {is_enabled} → client_id 保留(不再清空);
    // 显式空串 → 清空;非空 → 更新。
    // ZENITH_V1 D16:is_enabled 三态(缺省 = 保留原行值/无行缺省启用)+
    // 启用前置校验(无凭据 → 400 oauth_provider_incomplete)。
    let (state, pool, _dir, _mock, admin_token, _) = app_with_mock().await;
    // 首配保存凭据(前端 save 真实载荷形态,无 is_enabled)→ 缺省启用且凭据齐备
    let (status, body, _) = req(
        &state,
        "PATCH",
        "/api/v1/admin/oauth-providers/mock",
        Some(&admin_token),
        &[],
        Some(json!({"client_id": "cid-original", "client_secret": "sec-1"})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["provider"]["client_id"], json!("cid-original"));
    assert_eq!(body["provider"]["is_enabled"], json!(true));
    let (enabled,): (i64,) =
        sqlx::query_as("SELECT is_enabled FROM oauth_providers WHERE provider = 'mock'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(enabled, 1, "首配保存(缺省 is_enabled)= 启用");
    // 仅更新 client_id(无 is_enabled)→ 启用位保留
    let (status, body, _) = req(
        &state,
        "PATCH",
        "/api/v1/admin/oauth-providers/mock",
        Some(&admin_token),
        &[],
        Some(json!({"client_id": "cid-new"})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["provider"]["client_id"], json!("cid-new"));
    assert_eq!(body["provider"]["is_enabled"], json!(true));
    // 停用后 client_id/密文保留
    let (status, body, _) = req(
        &state,
        "PATCH",
        "/api/v1/admin/oauth-providers/mock",
        Some(&admin_token),
        &[],
        Some(json!({"is_enabled": false})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["provider"]["is_enabled"], json!(false));
    let (client_id,): (String,) =
        sqlx::query_as("SELECT client_id FROM oauth_providers WHERE provider = 'mock'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(client_id, "cid-new");
    // 重新启用(凭据已在)→ 200
    let (status, body, _) = req(
        &state,
        "PATCH",
        "/api/v1/admin/oauth-providers/mock",
        Some(&admin_token),
        &[],
        Some(json!({"is_enabled": true})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
}

#[tokio::test]
async fn oauth_custom_provider_icon_url_tristate() {
    // BERKELIUM_V1 D4(第九十四次业主令③):自建平台图标 URL —— 创建可配、
    // PUT 三态(缺省保留 / 空串清除 / 非空更新)、形态非法 400、列表回显。
    let (state, _pool, _dir, _mock, admin_token, _) = app_with_mock().await;
    let create = json!({
        "provider": "corp-idp",
        "display_name": "Corp IdP",
        "icon_url": "https://cdn.example.com/idp.svg",
        "config": {
            "authorize_url": "https://idp.example.com/authorize",
            "token_url": "https://idp.example.com/token",
            "userinfo_url": "https://idp.example.com/userinfo",
            "scope": "openid profile email",
            "id_path": "sub",
            "username_path": "preferred_username",
            "email_path": "email"
        },
        "client_id": "cid-1",
        "client_secret": "sec-1"
    });
    let (status, body, _) = req(
        &state,
        "POST",
        "/api/v1/admin/oauth-providers",
        Some(&admin_token),
        &[],
        Some(create),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    assert_eq!(
        body["provider"]["icon_url"],
        json!("https://cdn.example.com/idp.svg"),
        "{body}"
    );

    // 缺省 = 保留(改显示名不误清图标)
    let (status, body, _) = req(
        &state,
        "PATCH",
        "/api/v1/admin/oauth-providers/corp-idp",
        Some(&admin_token),
        &[],
        Some(json!({ "display_name": "Corp IdP 2" })),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        body["provider"]["icon_url"],
        json!("https://cdn.example.com/idp.svg")
    );

    // 形态非法 → 400 invalid_oauth_provider_icon(ftp / 相对路径 / 空白符)
    for bad in [
        "ftp://idp.example.com/i.svg",
        "/static/i.svg",
        "https://a b/i.svg",
    ] {
        let (status, body, _) = req(
            &state,
            "PATCH",
            "/api/v1/admin/oauth-providers/corp-idp",
            Some(&admin_token),
            &[],
            Some(json!({ "icon_url": bad })),
        )
        .await;
        assert_eq!(status, 400, "{bad}: {body}");
        assert_eq!(
            body["error"]["code"],
            json!("invalid_oauth_provider_icon"),
            "{bad}: {body}"
        );
    }

    // 非空更新
    let (status, body, _) = req(
        &state,
        "PATCH",
        "/api/v1/admin/oauth-providers/corp-idp",
        Some(&admin_token),
        &[],
        Some(json!({ "icon_url": "https://new.example.com/i.png" })),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        body["provider"]["icon_url"],
        json!("https://new.example.com/i.png")
    );

    // 显式空串 = 清除(三态第三档)
    let (status, body, _) = req(
        &state,
        "PATCH",
        "/api/v1/admin/oauth-providers/corp-idp",
        Some(&admin_token),
        &[],
        Some(json!({ "icon_url": "" })),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert!(body["provider"]["icon_url"].is_null(), "{body}");

    // 列表回显同一字段(管理面读源)
    let (status, body, _) = req(
        &state,
        "GET",
        "/api/v1/admin/oauth-providers",
        Some(&admin_token),
        &[],
        None,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let row = body["providers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["provider"] == "corp-idp")
        .expect("自建平台必须出现在列表");
    assert!(row["icon_url"].is_null(), "{row}");
}

#[tokio::test]
async fn oauth_level_gate_config_is_validated() {
    // RUTHENIUM_V1 D5/V94:等级门槛 = 单数值 + 「配置即校验」。
    // ① 声明位平台(mock 缺省 declares_level=true)设门槛 → 200;
    // ② 翻转声明位=false 后设 >0 → 400 `oauth_level_gate_unsupported`
    //    (「配了不生效」在写路径即拒 = PA-A8 名实纪律);
    // ③ 同平台设 0(不限)→ 200(不限态不依赖能力位);
    // ④ 旧白名单键 `signup_required_levels` → 400(声明面已退役 = 未知键)。
    let (state, _pool, _dir, mock, admin_token, _) = app_with_mock().await;
    let (status, body, _) = req(
        &state,
        "PATCH",
        "/api/v1/admin/oauth-providers/mock",
        Some(&admin_token),
        &[],
        Some(
            json!({"client_id": "cid", "client_secret": "sec", "config": {"signup_min_level": 3}}),
        ),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    mock.set_declares_level(false);
    let (status, body, _) = req(
        &state,
        "PATCH",
        "/api/v1/admin/oauth-providers/mock",
        Some(&admin_token),
        &[],
        Some(
            json!({"client_id": "cid", "client_secret": "sec", "config": {"signup_min_level": 5}}),
        ),
    )
    .await;
    assert_eq!(status, 400, "{body}");
    assert_eq!(
        body["error"]["code"],
        json!("oauth_level_gate_unsupported"),
        "{body}"
    );
    let (status, body, _) = req(
        &state,
        "PATCH",
        "/api/v1/admin/oauth-providers/mock",
        Some(&admin_token),
        &[],
        Some(
            json!({"client_id": "cid", "client_secret": "sec", "config": {"signup_min_level": 0}}),
        ),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let (status, body, _) = req(
        &state,
        "PATCH",
        "/api/v1/admin/oauth-providers/mock",
        Some(&admin_token),
        &[],
        Some(json!({"client_id": "cid", "client_secret": "sec", "config": {"signup_required_levels": "pro"}})),
    )
    .await;
    assert_eq!(status, 400, "{body}");
}

#[tokio::test]
async fn oauth_provider_enable_requires_credentials() {
    // ZENITH_V1 D16:启用前置校验 —— 无凭据启用 400 oauth_provider_incomplete
    // (消灭「保存成功但静默不可用」与「未保存」在 UI 上不可区分的歧义)。
    let (state, pool, _dir, _mock, admin_token, _) = app_with_mock().await;
    // 空库直接启用 → 400(缺 client_id + secret)
    let (status, body, _) = req(
        &state,
        "PATCH",
        "/api/v1/admin/oauth-providers/mock",
        Some(&admin_token),
        &[],
        Some(json!({"is_enabled": true})),
    )
    .await;
    assert_eq!(status, 400, "{body}");
    assert_eq!(body["error"]["code"], json!("oauth_provider_incomplete"));
    // 仅 client_id(无 secret)→ 仍 400
    let (status, body, _) = req(
        &state,
        "PATCH",
        "/api/v1/admin/oauth-providers/mock",
        Some(&admin_token),
        &[],
        Some(json!({"client_id": "cid-1", "is_enabled": true})),
    )
    .await;
    assert_eq!(status, 400, "{body}");
    assert_eq!(body["error"]["code"], json!("oauth_provider_incomplete"));
    // 显式空串 secret = 清除语义 → 禁用态可写,启用态拒绝
    let (status, body, _) = req(
        &state,
        "PATCH",
        "/api/v1/admin/oauth-providers/mock",
        Some(&admin_token),
        &[],
        Some(json!({"client_id": "cid-1", "client_secret": "sec-1"})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let (status, body, _) = req(
        &state,
        "PATCH",
        "/api/v1/admin/oauth-providers/mock",
        Some(&admin_token),
        &[],
        Some(json!({"client_secret": "", "is_enabled": true})),
    )
    .await;
    assert_eq!(status, 400, "{body}");
    assert_eq!(body["error"]["code"], json!("oauth_provider_incomplete"));
    // 400 路径不落半态:补齐凭据后可重建启用
    let (status, body, _) = req(
        &state,
        "PATCH",
        "/api/v1/admin/oauth-providers/mock",
        Some(&admin_token),
        &[],
        Some(json!({"client_id": "cid-2", "client_secret": "sec-2", "is_enabled": true})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["provider"]["is_enabled"], json!(true));
    let (enabled,): (i64,) =
        sqlx::query_as("SELECT is_enabled FROM oauth_providers WHERE provider = 'mock'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(enabled, 1);
}

#[tokio::test]
async fn oauth_link_bind_unbind_guards() {
    let (state, pool, _dir, mock, _, user_token) = app_with_mock().await;
    // OBSIDIAN_V2 要求⑩:解绑总闸预置关闭 ⇒ 本用例先开启,再验原有守卫链
    enable_unbind(&pool).await;
    let (uid,): (String,) = sqlx::query_as("SELECT id FROM users WHERE username='alice'")
        .fetch_one(&pool)
        .await
        .unwrap();
    // 测试账号 alice 的种子哈希是占位串("h",Argon2 校验必败),先置为已知强口令
    {
        let h = hermes_router_account::password::hash_password("Passw0rd8").unwrap();
        sqlx::query("UPDATE users SET password_hash = ? WHERE id = ?")
            .bind(&h)
            .bind(&uid)
            .execute(&pool)
            .await
            .unwrap();
        // CURIUM D6(CU-14):直改库 = 带外写,显式推高鉴权纪元(生产对应 = set_password)
        hermes_core_primitives::auth_epoch::bump();
    }
    // 绑定发起:缺 JWT → 401
    let (status, _, _) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/mock/link/start",
        None,
        &[],
        Some(json!({"current_password": "Passw0rd8"})),
    )
    .await;
    assert_eq!(status, 401);
    // 错误当前密码 → 401
    let (status, _, _) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/mock/link/start",
        Some(&user_token),
        &[],
        Some(json!({"current_password": "WrongPass1"})),
    )
    .await;
    assert_eq!(status, 401);
    // 正确密码 → link cookie(模式 link)
    let (_s1, b1, cookies) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/mock/link/start",
        Some(&user_token),
        &[],
        Some(json!({"current_password": "Passw0rd8"})),
    )
    .await;
    assert_eq!(_s1, 200, "{b1}");
    let nonce = state_nonce_from_url(b1["authorize_url"].as_str().unwrap()).unwrap();
    mock.set_profile(99, "alice-gh", None);
    let (status, body, _) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/mock/callback",
        Some(&user_token),
        &cookies,
        Some(json!({"code": "c1", "state": nonce})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["linked"], json!(true));
    // 2026-12-18:绑定回调必须真实落库完整 token 快照(access/refresh/expiry/账号),
    // 而不是「UI 说绑定成功、领取时 409」。
    let secret = state.platform.master_secret.read().clone();
    let stored = hermes_router_oauth::binding_token::load(&pool, &uid, "mock", &secret)
        .await
        .unwrap()
        .expect("binding token persisted");
    assert_eq!(stored.access_token, "tok-1");
    assert_eq!(stored.refresh_token.as_deref(), Some("refresh-1"));
    assert_eq!(stored.provider_account_id, "99");
    assert!(stored.expires_at.is_some());
    // 身份列表可见
    let (status, body, _) = req(
        &state,
        "GET",
        "/api/v1/auth/oauth/identities",
        Some(&user_token),
        &[],
        None,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["identities"][0]["provider"], json!("mock"));
    assert_eq!(
        body["identities"][0]["provider_username"],
        json!("alice-gh")
    );
    // 已登录 + login 模式回调同身份 → 直接登录(不再建号)
    let (_s1, b1, cookies) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/mock/start",
        None,
        &[],
        None,
    )
    .await;
    assert_eq!(_s1, 200, "{b1}");
    let nonce = state_nonce_from_url(b1["authorize_url"].as_str().unwrap()).unwrap();
    let (status, body, _) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/mock/callback",
        None,
        &cookies,
        Some(json!({"code": "c2", "state": nonce})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let access = body["access_token"].as_str().unwrap();
    let (_, me, _) = req(&state, "GET", "/api/v1/auth/me", Some(access), &[], None).await;
    assert_eq!(me["user"]["username"], json!("alice"));
    // 解绑守卫:alice 有密码 → 可解绑
    let (status, _, _) = req(
        &state,
        "DELETE",
        "/api/v1/auth/oauth/mock",
        Some(&user_token),
        &[],
        None,
    )
    .await;
    assert_eq!(status, 200);
    // 再次解绑 → 404
    let (status, body, _) = req(
        &state,
        "DELETE",
        "/api/v1/auth/oauth/mock",
        Some(&user_token),
        &[],
        None,
    )
    .await;
    assert_eq!(status, 404);
    assert_eq!(body["error"]["code"], json!("oauth_identity_not_found"));
}

#[tokio::test]
async fn oauth_unbind_blocked_for_passwordless_account() {
    let (state, pool, _dir, mock, _, _) = app_with_mock().await;
    // OBSIDIAN_V2 要求⑩:解绑总闸预置关闭 ⇒ 先开启,再验「最后一种登录方式」守卫
    enable_unbind(&pool).await;
    // 无密码账号(mock 建号)→ 解绑 409 oauth_last_auth_method
    mock.set_profile(55, "passless", None);
    let (_s1, b1, cookies) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/mock/start",
        None,
        &[],
        None,
    )
    .await;
    assert_eq!(_s1, 200, "{b1}");
    let nonce = state_nonce_from_url(b1["authorize_url"].as_str().unwrap()).unwrap();
    let (status, body, _) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/mock/callback",
        None,
        &cookies,
        Some(json!({"code": "c1", "state": nonce})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let access = body["access_token"].as_str().unwrap().to_string();
    let (status, body, _) = req(
        &state,
        "DELETE",
        "/api/v1/auth/oauth/mock",
        Some(&access),
        &[],
        None,
    )
    .await;
    assert_eq!(status, 409);
    assert_eq!(body["error"]["code"], json!("oauth_last_auth_method"));
    // 首次设密免验当前密码(无密码账号分支)→ 解绑放行
    let (status, body, _) = req(
        &state,
        "PATCH",
        "/api/v1/auth/password",
        Some(&access),
        &[],
        Some(json!({"current_password": "", "new_password": "Passw0rd8"})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    // APOGEE_V1 D4.4(不变量 V6):改密 bump token_version → 旧 access 即时失效;
    // 解绑须携新 token_version 重签的 access(等价客户端刷新会话)。
    let (uid, tv): (String, i64) = sqlx::query_as(
        "SELECT id, token_version FROM users WHERE \
         last_login_at = (SELECT MAX(last_login_at) FROM users)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let fresh = access_token_with_version(&state, &uid, tv);
    let (status, body, _) = req(
        &state,
        "DELETE",
        "/api/v1/auth/oauth/mock",
        Some(&fresh),
        &[],
        None,
    )
    .await;
    assert_eq!(status, 200, "设密后携新会话解绑放行: {body}");
}

#[tokio::test]
async fn oauth_exchange_upstream_failure_maps_502() {
    let (state, _pool, _dir, mock, _, _) = app_with_mock().await;
    mock.fail_exchange.store(true, Ordering::SeqCst);
    let (_s1, b1, cookies) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/mock/start",
        None,
        &[],
        None,
    )
    .await;
    assert_eq!(_s1, 200, "{b1}");
    let nonce = state_nonce_from_url(b1["authorize_url"].as_str().unwrap()).unwrap();
    let (status, body, _) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/mock/callback",
        None,
        &cookies,
        Some(json!({"code": "c1", "state": nonce})),
    )
    .await;
    assert_eq!(status, 502);
    assert_eq!(body["error"]["code"], json!("oauth_exchange_failed"));
}

#[tokio::test]
async fn public_config_exposes_oauth_providers_array() {
    // HARMONY_V1 D7:public/config 下发可用 provider id 数组(声明面 ∩ 凭据
    // 齐备);`oauth.github` 单布尔具名形态退役。mock 已配置凭据 → ["mock"]。
    let (state, _pool, _dir, _mock, _, _) = app_with_mock().await;
    let (status, body, _) = req(&state, "GET", "/api/v1/public/config", None, &[], None).await;
    assert_eq!(status, 200);
    // APEX_V1 D7:providers 升格对象数组(声明元数据下发,前端零具名感知)
    let providers = body["oauth"]["providers"].as_array().unwrap();
    assert_eq!(providers.len(), 1, "{body}");
    assert_eq!(providers[0]["id"], json!("mock"));
    assert_eq!(providers[0]["kind"], json!("builtin"));
    assert_eq!(providers[0]["display_name"], json!("mock"));
    // VANTAGE_V1 D6(VO-10):匿名面裁剪 = 登录按钮四字段,零管理表单 schema
    assert_eq!(
        providers[0]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect::<Vec<_>>()
            .into_iter()
            .collect::<std::collections::BTreeSet<_>>(),
        // YTTRIUM_V1 D4.3(Q4/V238):远程 icon_url 通道退役 ⇒ 公开面四项
        ["display_name", "icon_key", "id", "kind"]
            .into_iter()
            .map(String::from)
            .collect::<std::collections::BTreeSet<_>>(),
        "公开面字段集必须恰为登录所需四项(V238 icon_url 退役): {providers:?}",
    );
    assert!(
        providers[0].get("config_fields").is_none(),
        "config_fields 只属管理面: {providers:?}"
    );
}

// ─── APEX_V1 D7:自建平台(custom generic provider)全生命周期 ─────────────────

const CUSTOM_CONFIG: &str = r#"
{
  "authorize_url": "https://idp.example.test/authorize",
  "token_url": "https://idp.example.test/token",
  "userinfo_url": "https://idp.example.test/userinfo",
  "scope": "openid profile",
  "id_path": "sub",
  "username_path": "preferred_username",
  "email_path": "email"
}
"#;

#[tokio::test]
async fn oauth_custom_provider_crud_and_declaration() {
    let (state, _pool, _dir, _mock, admin_token, _) = app_with_mock().await;
    let cfg: Value = serde_json::from_str(CUSTOM_CONFIG).unwrap();

    // 新建自建平台 → 201 快照(kind=custom,config 回显,零密文)
    let (status, body, _) = req(
        &state,
        "POST",
        "/api/v1/admin/oauth-providers",
        Some(&admin_token),
        &[],
        Some(json!({
            "provider": "acme-sso",
            "display_name": "Acme SSO",
            "config": cfg,
            "client_id": "acme-cid",
            "client_secret": "acme-secret",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let snap = &body["provider"];
    assert_eq!(snap["kind"], json!("custom"));
    assert_eq!(snap["display_name"], json!("Acme SSO"));
    assert_eq!(
        snap["config"]["token_url"],
        json!("https://idp.example.test/token")
    );
    assert!(snap.get("client_secret").is_none(), "零密文回显纪律");

    // 声明面列表出现(注册表 reload 双源);public/config 含自建对象
    let (_, list, _) = req(
        &state,
        "GET",
        "/api/v1/admin/oauth-providers",
        Some(&admin_token),
        &[],
        None,
    )
    .await;
    assert!(
        list["providers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["provider"] == json!("acme-sso") && p["kind"] == json!("custom")),
        "{list}"
    );
    let (_, pubcfg, _) = req(&state, "GET", "/api/v1/public/config", None, &[], None).await;
    assert!(
        pubcfg["oauth"]["providers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["id"] == json!("acme-sso") && p["display_name"] == json!("Acme SSO")),
        "自建平台声明元数据下发: {pubcfg}"
    );

    // 校验面:标识非法 400;撞内置名 409;config 缺端点 400
    let (status, body, _) = req(
        &state,
        "POST",
        "/api/v1/admin/oauth-providers",
        Some(&admin_token),
        &[],
        Some(json!({"provider": "9bad", "display_name": "x", "config": cfg, "client_id": "a", "client_secret": "b"})),
    )
    .await;
    assert_eq!(status, 400, "{body}");
    assert_eq!(body["error"]["code"], json!("invalid_oauth_provider"));
    let (status, body, _) = req(
        &state,
        "POST",
        "/api/v1/admin/oauth-providers",
        Some(&admin_token),
        &[],
        Some(json!({"provider": "mock", "display_name": "x", "config": cfg, "client_id": "a", "client_secret": "b"})),
    )
    .await;
    assert_eq!(status, 409, "{body}");
    let (status, body, _) = req(
        &state,
        "POST",
        "/api/v1/admin/oauth-providers",
        Some(&admin_token),
        &[],
        Some(json!({
            "provider": "broken",
            "display_name": "x",
            "config": {"authorize_url": "ftp://nope"},
            "client_id": "a",
            "client_secret": "b",
        })),
    )
    .await;
    assert_eq!(status, 400, "{body}");
    assert_eq!(body["error"]["code"], json!("invalid_oauth_config"));

    // 内置驱动不可删(拆卸 = 删模块);自建删除后声明面消失
    let (status, body, _) = req(
        &state,
        "DELETE",
        "/api/v1/admin/oauth-providers/mock",
        Some(&admin_token),
        &[],
        None,
    )
    .await;
    assert_eq!(status, 400, "{body}");
    assert_eq!(
        body["error"]["code"],
        json!("oauth_provider_builtin_readonly")
    );
    let (status, body, _) = req(
        &state,
        "DELETE",
        "/api/v1/admin/oauth-providers/acme-sso",
        Some(&admin_token),
        &[],
        None,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let (_, pubcfg, _) = req(&state, "GET", "/api/v1/public/config", None, &[], None).await;
    assert!(
        !pubcfg["oauth"]["providers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["id"] == json!("acme-sso")),
        "{pubcfg}"
    );
}

// ─── PINNACLE_V1 D2:redirect_uri 随访问域派生(多线路)端到端 ───────────────

/// 带任意请求头的请求构造(派生断言专用;req() 不支持 host/XF* 注入)。
async fn req_derive(
    state: &AppState,
    headers: &[(&str, String)],
    connect: Option<std::net::SocketAddr>,
) -> (StatusCode, Value, Vec<String>) {
    use axum::extract::ConnectInfo;
    let mut builder = Request::builder()
        .method("POST")
        .uri("/api/v1/auth/oauth/mock/start")
        .header("content-type", "application/json");
    for (k, v) in headers {
        builder = builder.header(*k, v.clone());
    }
    if let Some(addr) = connect {
        builder = builder.extension(ConnectInfo(addr));
    }
    let resp = build_app(state.clone())
        .oneshot(builder.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let cookies = resp
        .headers()
        .get_all(axum::http::header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok().map(String::from))
        .collect();
    let json = serde_json::from_slice(
        &axum::body::to_bytes(resp.into_body(), 1 << 20)
            .await
            .unwrap(),
    )
    .unwrap_or(Value::Null);
    (status, json, cookies)
}

#[tokio::test]
async fn oauth_redirect_uri_derives_from_access_host() {
    let (state, _pool, _dir, _mock, _, _) = app_with_mock().await;
    // 无 public_base_url + 无 ConnectInfo(不受信):裸 Host 即访问域;
    // NEXUS_V2 D1:scheme fail-safe https(禁止硬编码 http 回落),cookie 随 scheme Secure
    let (status, body, cookies) =
        req_derive(&state, &[("host", "line-b.example".into())], None).await;
    assert_eq!(status, 200, "{body}");
    assert!(
        body["authorize_url"]
            .as_str()
            .unwrap()
            .contains("redirect_uri=https://line-b.example/auth?provider=mock"),
        "authorize_url 必须携带访问域派生回调: {body}"
    );
    let state_cookie = cookies.iter().find(|c| c.starts_with("tr_oauth=")).unwrap();
    assert!(
        state_cookie.contains("Secure"),
        "https 派生线路必须带 Secure: {state_cookie}"
    );
}

#[tokio::test]
async fn oauth_redirect_uri_ignores_spoofed_forwards_from_untrusted_peer() {
    let (state, _pool, _dir, _mock, _, _) = app_with_mock().await;
    let (status, body, _) = req_derive(
        &state,
        &[
            ("host", "real.example".into()),
            ("x-forwarded-host", "evil.example".into()),
            ("x-forwarded-proto", "https".into()),
        ],
        None, // 无 ConnectInfo = 不受信
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert!(
        body["authorize_url"]
            .as_str()
            .unwrap()
            .contains("redirect_uri=https://real.example/auth?provider=mock"),
        "伪造转发头必须被忽略(scheme fail-safe https): {body}"
    );
}

#[tokio::test]
async fn oauth_redirect_uri_adopts_forwards_from_trusted_proxy() {
    let (pool, dir) = setup_db().await;
    let mut cfg = test_config(&pool_path(&dir));
    cfg.trusted_proxies = vec!["0.0.0.0/0".into(), "::/0".into()];
    let (_, registry) = mock_registry(&cfg);
    let state = build_state(pool, cfg, "http://127.0.0.1:1".into())
        .await
        .with_oauth(Arc::new(registry));
    let (status, body, cookies) = req_derive(
        &state,
        &[
            ("host", "direct.internal".into()),
            ("x-forwarded-host", "line-a.example".into()),
            ("x-forwarded-proto", "https".into()),
        ],
        Some(std::net::SocketAddr::from(([10, 0, 0, 2], 54321))),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert!(
        body["authorize_url"]
            .as_str()
            .unwrap()
            .contains("redirect_uri=https://line-a.example/auth?provider=mock"),
        "受信代理转发头必须被采纳: {body}"
    );
    let state_cookie = cookies.iter().find(|c| c.starts_with("tr_oauth=")).unwrap();
    assert!(
        state_cookie.contains("Secure"),
        "https 线路必须带 Secure: {state_cookie}"
    );
}

#[tokio::test]
async fn oauth_public_base_url_locks_derivation() {
    let (pool, dir) = setup_db().await;
    let mut cfg = test_config(&pool_path(&dir));
    cfg.public_base_url = Some("https://locked.example".into());
    let (_, registry) = mock_registry(&cfg);
    let state = build_state(pool, cfg, "http://127.0.0.1:1".into())
        .await
        .with_oauth(Arc::new(registry));
    let (status, body, _) = req_derive(&state, &[("host", "other.example".into())], None).await;
    assert_eq!(status, 200, "{body}");
    assert!(
        body["authorize_url"]
            .as_str()
            .unwrap()
            .contains("redirect_uri=https://locked.example/auth?provider=mock"),
        "显式覆盖位必须锁定回调域: {body}"
    );
}

// ─── FORGE_V1 D10(FG-3)+ RHODIUM_V1 D11:OAuth 账号年龄门槛(按平台)────────

/// 建号门禁:min_days > 0 时,声明 created_at 的平台账号年龄不足 → 403
/// `oauth_account_too_young`;达标放行;门槛归 0 = 不限。
///
/// RHODIUM D11(业主要求⑪):门槛载体从全局 `system_settings` 单键改为
/// **该平台的** `oauth_providers.config` 行(写读同源 = `parse_gate_config`)。
async fn set_age_gate(pool: &SqlitePool, config: &str) {
    sqlx::query(
        "INSERT INTO oauth_providers(provider, client_id, is_enabled, updated_at, kind, config) \
         VALUES ('mock', 'client', 1, 0, 'builtin', ?) \
         ON CONFLICT(provider) DO UPDATE SET config = excluded.config",
    )
    .bind(config)
    .execute(pool)
    .await
    .unwrap();
}

/// 以当前门槛配置走一遍建号回调(账号年龄 = now - age_days;email 可为空)。
async fn signup(
    state: &AppState,
    mock: &Arc<MockState>,
    slot: i64,
    username: &str,
    age_days: i64,
    email: Option<&str>,
) -> (axum::http::StatusCode, Value) {
    let now = hermes_core_primitives::time::now_epoch();
    mock.set_profile(slot, username, email);
    mock.set_created_at(Some(now - age_days * 86_400));
    let (s1, b1, cookies) = req(
        state,
        "POST",
        "/api/v1/auth/oauth/mock/start",
        None,
        &[],
        None,
    )
    .await;
    assert_eq!(s1, 200, "{b1}");
    let nonce = state_nonce_from_url(b1["authorize_url"].as_str().unwrap()).unwrap();
    let (status, body, _) = req(
        state,
        "POST",
        "/api/v1/auth/oauth/mock/callback",
        None,
        &cookies,
        Some(json!({"code": format!("code-{username}"), "state": nonce})),
    )
    .await;
    (status, body)
}

#[tokio::test]
async fn oauth_signup_min_account_age_gate() {
    let (state, pool, _dir, mock, _, _) = app_with_mock().await;
    set_age_gate(&pool, r#"{"signup_min_account_age_days":3650}"#).await;

    // ① 年轻账号(30 天前注册)→ 403 稳定码,零用户零身份残留
    let (status, body) = signup(&state, &mock, 60, "youngling", 30, None).await;
    assert_eq!(status, 403, "{body}");
    assert_eq!(
        body["error"]["code"],
        json!("oauth_account_too_young"),
        "{body}"
    );
    let n: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM users WHERE username='youngling'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(n.0, 0, "拒绝建号必须零用户残留");

    // ② 达标账号(3651 天前)→ 200 建号成功
    let (status, body) = signup(&state, &mock, 61, "elder", 3651, None).await;
    assert_eq!(status, 200, "{body}");

    // ③ 门槛归 0 = 不限 → 年轻账号恢复放行
    set_age_gate(&pool, r#"{"signup_min_account_age_days":0}"#).await;
    let (status, body) = signup(&state, &mock, 62, "newcomer", 30, None).await;
    assert_eq!(status, 200, "{body}");

    // ④ config 缺该键 = 不限(与旧全局预置 0 语义等价;缺省位单源在
    //    parse_gate_config,读侧零第二份判据)
    set_age_gate(&pool, "{}").await;
    let (status, body) = signup(&state, &mock, 63, "freshling", 1, None).await;
    assert_eq!(status, 200, "{body}");

    // ⑤ 按平台的邮箱资格门槛(RHODIUM D11):开启后无验证邮箱 → 403
    set_age_gate(&pool, r#"{"require_verified_email":true}"#).await;
    let (status, body) = signup(&state, &mock, 64, "nameless", 9000, None).await;
    assert_eq!(status, 403, "{body}");
    assert_eq!(
        body["error"]["code"],
        json!("oauth_email_not_verified"),
        "{body}"
    );
    let (status, body) = signup(&state, &mock, 65, "mailed", 9000, Some("a@b.example")).await;
    assert_eq!(status, 200, "{body}");
}

/// 本地账户邮箱读回(采纳/准入判据的唯一观测点)。
async fn user_email(pool: &SqlitePool, username: &str) -> Option<String> {
    sqlx::query_as::<_, (Option<String>,)>("SELECT email FROM users WHERE username = ?")
        .bind(username)
        .fetch_one(pool)
        .await
        .unwrap()
        .0
}

/// 写一条 system_settings(测试侧播种;`ON CONFLICT` 覆盖,与既有用例同法)。
async fn set_setting(pool: &SqlitePool, key: &str, value: &str) {
    sqlx::query(
        "INSERT INTO system_settings(key, value, updated_at) VALUES (?, ?, 'test') \
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
    )
    .bind(key)
    .bind(value)
    .execute(pool)
    .await
    .unwrap();
}

/// OSMIUM_V1 D12(业主要求⑨⑩ · 不变量 V68/V69)：等级门槛按声明主体生效；
/// 邮箱「采纳开关」只决定取不取，取到的那枚仍必经用户系统邮箱准入机制。
#[tokio::test]
async fn oauth_signup_level_gate_and_email_adoption() {
    let (state, pool, _dir, mock, _, _) = app_with_mock().await;

    // ① RUTHENIUM D5/V94:等级门槛 = 单数值「最低等级」—— claim ≥ 门槛 ⇒ 放行
    set_age_gate(&pool, r#"{"signup_min_level":3}"#).await;
    mock.set_level(Some("5"));
    let (status, body) = signup(&state, &mock, 70, "lv01", 9000, None).await;
    assert_eq!(status, 200, "{body}");

    // ② 低于最低等级 ⇒ 403 `oauth_level_below_minimum`(数值比较,非集合成员判断)
    mock.set_level(Some("2"));
    let (status, body) = signup(&state, &mock, 71, "lv02", 9000, None).await;
    assert_eq!(status, 403, "{body}");
    assert_eq!(
        body["error"]["code"],
        json!("oauth_level_below_minimum"),
        "{body}"
    );
    let n: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM users WHERE username='lv02'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(n.0, 0, "等级拒绝必须零用户残留");

    // ③ 平台声明了 level 而本次没取到 ⇒ 拒(绝不静默放行 = V68)
    mock.set_level(None);
    let (status, body) = signup(&state, &mock, 72, "lv03", 9000, None).await;
    assert_eq!(status, 403, "{body}");
    assert_eq!(
        body["error"]["code"],
        json!("oauth_level_unavailable"),
        "门槛已配置而值不可得时不得放行: {body}"
    );

    // ③b RUTHENIUM D5/V94:claim 非数值 ⇒ fail-closed 同码(禁把 "vip3" 静默当 0 放行)
    mock.set_level(Some("vip3"));
    let (status, body) = signup(&state, &mock, 77, "lv07", 9000, None).await;
    assert_eq!(status, 403, "{body}");
    assert_eq!(
        body["error"]["code"],
        json!("oauth_level_unavailable"),
        "非数值等级串必须 fail-closed: {body}"
    );
    let n: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM users WHERE username='lv07'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(n.0, 0, "fail-closed 拒绝必须零用户残留");

    // ④ 门槛归零(缺省) ⇒ 等级不再参与判定
    set_age_gate(&pool, "{}").await;
    let (status, body) = signup(&state, &mock, 73, "lv04", 9000, None).await;
    assert_eq!(status, 200, "{body}");

    // ⑤ 互斥配置在解析层即拒(不留「验过邮箱却落 NULL」的假通过)
    let err = hermes_router_oauth::parse_gate_config(
        &json!({"adopt_email": false, "require_verified_email": true}),
    )
    .expect_err("互斥门槛必须被拒");
    assert!(err.contains("conflicts"), "{err}");

    // ⑥ `adopt_email=false` ⇒ 提供方邮箱不采纳,本地落 NULL 而注册继续
    set_age_gate(&pool, r#"{"adopt_email":false}"#).await;
    let (status, body) = signup(&state, &mock, 74, "ad01", 9000, Some("cool@adopt.example")).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        user_email(&pool, "ad01").await,
        None,
        "不采纳 ⇒ 本地邮箱必须为 NULL"
    );

    // ⑦ 采纳开着,但平台域名黑名单命中 ⇒ 仍落 NULL(V69:准入序压过采纳开关)
    set_age_gate(&pool, "{}").await;
    set_setting(&pool, "email_domain_policy", "blacklist").await;
    set_setting(&pool, "email_domain_blacklist", "blocked.example").await;
    let (status, body) = signup(&state, &mock, 75, "ad02", 9000, Some("x@blocked.example")).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        user_email(&pool, "ad02").await,
        None,
        "用户系统邮箱准入必须压过提供方采纳开关"
    );

    // ⑧ 反控:同一开关下,未被拉黑的邮箱确实被采纳
    //   (少这一支,⑦ 的 NULL 与「永远不采纳」在观测上完全一样 = F10 型恒真尾巴)
    set_setting(&pool, "email_domain_blacklist", "").await;
    let (status, body) = signup(&state, &mock, 76, "ad03", 9000, Some("y@adopt.example")).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        user_email(&pool, "ad03").await,
        Some("y@adopt.example".to_string()),
        "缺省 adopt_email=true 必须真采纳"
    );
}

// ─── FORGE_V1 D9(业主要求 6b/7):档案持久化 + 服务端手动刷新 ────────────────

/// 为 alice 设定已知口令并绑定 mock 身份(返回 link 流程后的档案写入前提)。
async fn link_mock_identity(
    state: &AppState,
    mock: &Arc<MockState>,
    user_token: &str,
    email: Option<&str>,
    created_at: Option<i64>,
    raw: Option<Value>,
) {
    let (uid,): (String,) = sqlx::query_as("SELECT id FROM users WHERE username='alice'")
        .fetch_one(&state.platform.pool.clone())
        .await
        .unwrap();
    let h = hermes_router_account::password::hash_password("Passw0rd8").unwrap();
    sqlx::query("UPDATE users SET password_hash = ? WHERE id = ?")
        .bind(&h)
        .bind(&uid)
        .execute(&state.platform.pool)
        .await
        .unwrap();
    // CURIUM D6(CU-14):直改库 = 带外写,显式推高鉴权纪元(生产对应 = set_password)
    hermes_core_primitives::auth_epoch::bump();
    let (s1, b1, cookies) = req(
        state,
        "POST",
        "/api/v1/auth/oauth/mock/link/start",
        Some(user_token),
        &[],
        Some(json!({"current_password": "Passw0rd8"})),
    )
    .await;
    assert_eq!(s1, 200, "{b1}");
    let nonce = state_nonce_from_url(b1["authorize_url"].as_str().unwrap()).unwrap();
    mock.set_profile(99, "octocat", email);
    mock.set_created_at(created_at);
    mock.set_raw(raw);
    let (status, body, _) = req(
        state,
        "POST",
        "/api/v1/auth/oauth/mock/callback",
        Some(user_token),
        &cookies,
        Some(json!({"code": "link-1", "state": nonce})),
    )
    .await;
    assert_eq!(status, 200, "{body}");
}

/// INF-GIT-01/02:绑定即落档案(邮箱/注册时间/raw/同步时刻)→ identities 随行
/// 出参 → 手动刷新真出站补拉并改写快照 → **零节流**(BERKELIUM_V1 D5 令④:
/// 60s 硬编码节流退役,连刷不 429、逐次真实出站)→ 未绑定用户 404 → 匿名 401。
#[tokio::test]
async fn oauth_profile_persists_and_refresh_is_server_side() {
    let (state, pool, _dir, mock, admin_token, user_token) = app_with_mock().await;
    let created = 1_700_000_000_i64;
    link_mock_identity(
        &state,
        &mock,
        &user_token,
        Some("octocat@acme.test"),
        Some(created),
        Some(json!({"id": 99, "login": "octocat", "created_at": "2023-11-14T22:13:20Z"})),
    )
    .await;

    // ① 绑定路径同事务落档案(REQ-07:provider 侧数据持久化)
    let (status, body, _) = req(
        &state,
        "GET",
        "/api/v1/auth/oauth/identities",
        Some(&user_token),
        &[],
        None,
    )
    .await;
    assert_eq!(status, 200);
    let id0 = &body["identities"][0];
    assert_eq!(id0["provider_email"], json!("octocat@acme.test"));
    assert_eq!(id0["provider_created_at"], json!(created));
    assert!(
        id0["synced_at"].as_i64().is_some(),
        "绑定即写入同步时刻: {body}"
    );
    let (raw_stored,): (Option<String>,) =
        sqlx::query_as("SELECT profile_json FROM user_oauth_identities WHERE provider = 'mock'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(
        raw_stored.as_deref().unwrap_or("").contains("octocat"),
        "原始档案必须落库(审计可回溯): {raw_stored:?}"
    );

    // ② 手动刷新 = 服务端出站(禁止前端获取),并改写快照。
    //    BERKELIUM_V1 D5(令④):60s 节流退役 ⇒ 刚绑定即刷新也直接 200 出站。
    mock.set_profile(99, "octocat", Some("renamed@acme.test"));
    let (status, body, _) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/identities/mock/refresh",
        Some(&user_token),
        &[],
        None,
    )
    .await;
    assert_eq!(status, 200, "限流已退役:刷新不得 429: {body}");
    assert_eq!(body["provider_email"], json!("renamed@acme.test"));
    assert_eq!(body["provider_created_at"], json!(created));
    assert_eq!(mock.public_calls(), 1, "刷新必须真实出站一次");
    let (email_now,): (Option<String>,) =
        sqlx::query_as("SELECT provider_email FROM user_oauth_identities WHERE provider = 'mock'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(email_now.as_deref(), Some("renamed@acme.test"));

    // ③ 零节流负控:紧接着再刷一次仍 200 且二次真实出站(无 429、无 60s 窗)。
    let (status, body, _) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/identities/mock/refresh",
        Some(&user_token),
        &[],
        None,
    )
    .await;
    assert_eq!(status, 200, "连续刷新不得被节流: {body}");
    assert_eq!(mock.public_calls(), 2, "每次刷新都必须真实出站");

    // ④ 他人(未绑定该提供方)→ 404;匿名 → 401(仅本人语义)
    let (status, body, _) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/identities/mock/refresh",
        Some(&admin_token),
        &[],
        None,
    )
    .await;
    assert_eq!(status, 404, "{body}");
    assert_eq!(body["error"]["code"], json!("oauth_identity_not_found"));
    let (status, _, _) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/identities/mock/refresh",
        None,
        &[],
        None,
    )
    .await;
    assert_eq!(status, 401);
}

/// V-OAT-05:绑定/解绑生命周期入 auth_events(审计面自动随行)。
#[tokio::test]
async fn oauth_link_and_unbind_record_auth_events() {
    let (state, pool, _dir, mock, _, user_token) = app_with_mock().await;
    // OBSIDIAN_V2 要求⑩:解绑总闸预置关闭 ⇒ 先开启(本用例测的是审计事件面)
    enable_unbind(&pool).await;
    link_mock_identity(&state, &mock, &user_token, None, None, None).await;
    let (status, _, _) = req(
        &state,
        "DELETE",
        "/api/v1/auth/oauth/mock",
        Some(&user_token),
        &[],
        None,
    )
    .await;
    assert_eq!(status, 200);

    let events: Vec<(String, String)> = sqlx::query_as(
        "SELECT event, detail FROM auth_events WHERE event IN ('oauth_linked','oauth_unlinked') ORDER BY id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        events,
        vec![
            ("oauth_linked".to_string(), "provider=mock".to_string()),
            ("oauth_unlinked".to_string(), "provider=mock".to_string()),
        ],
        "身份生命周期事件必须成对落账"
    );
}

/// VANTAGE_V1 D6(VO-07/09/10/11)— OAuth 后端补面四件:
/// ① 已鉴权互联目录 = 声明面 × 本人链接集(单请求,零前端 join);
/// ② 匿名面裁剪 `config_fields`(表单 schema 只属管理台);
/// ③ 管理端身份出参 ⊇ 用户端字段集(机器比对,禁双处手搭漂移);
/// ④ 绑定分页端点(账号域批量补用户名,零 N+1)。
#[tokio::test]
async fn vantage_oauth_directory_and_admin_binding_surface() {
    let (state, pool, _dir, mock, admin_token, user_token) = app_with_mock().await;
    // OBSIDIAN_V2 要求⑩:解绑总闸预置关闭 ⇒ 本用例末段的解绑需先开启
    enable_unbind(&pool).await;

    // ① 未绑定态:可用平台全集仍下发,linked=false(互联页据此渲染「绑定」CTA)
    let (status, dir0, _) = req(
        &state,
        "GET",
        "/api/v1/auth/oauth/directory",
        Some(&user_token),
        &[],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let p0 = &dir0["providers"][0];
    assert_eq!(p0["id"], "mock");
    assert_eq!(p0["enabled"], true);
    assert_eq!(p0["linked"], false, "未绑定应显式 linked=false: {p0}");
    assert!(p0["identity"].is_null());
    assert!(
        p0.get("config_fields").is_none(),
        "互联目录不下发表单 schema: {p0}"
    );
    // 未鉴权 401(本人视图,不属公开面)
    let (anon, _, _) = req(
        &state,
        "GET",
        "/api/v1/auth/oauth/directory",
        None,
        &[],
        None,
    )
    .await;
    assert_eq!(anon, StatusCode::UNAUTHORIZED);

    // 绑定 alice ↔ mock
    link_mock_identity(
        &state,
        &mock,
        &user_token,
        Some("octocat@acme.test"),
        Some(1_700_000_000),
        None,
    )
    .await;

    // ② 同一请求内联合出链接态与档案快照
    let (_, dir1, _) = req(
        &state,
        "GET",
        "/api/v1/auth/oauth/directory",
        Some(&user_token),
        &[],
        None,
    )
    .await;
    let p1 = &dir1["providers"][0];
    assert_eq!(p1["linked"], true);
    assert_eq!(p1["identity"]["provider_username"], "octocat");
    assert_eq!(p1["identity"]["provider_email"], "octocat@acme.test");

    // ③ 管理端 ⊇ 用户端字段集(VO-07 回归锚:单源投影,零漂移)
    let (_, mine, _) = req(
        &state,
        "GET",
        "/api/v1/auth/oauth/identities",
        Some(&user_token),
        &[],
        None,
    )
    .await;
    let (uid,): (String,) = sqlx::query_as("SELECT id FROM users WHERE username='alice'")
        .fetch_one(&pool)
        .await
        .unwrap();
    let (_, admin_view, _) = req(
        &state,
        "GET",
        &format!("/api/v1/admin/users/{uid}"),
        Some(&admin_token),
        &[],
        None,
    )
    .await;
    let a = &admin_view["oauth_identities"][0];
    let b = &mine["identities"][0];
    let keys_admin: Vec<&String> = a.as_object().expect("对象").keys().collect();
    for k in b.as_object().expect("对象").keys() {
        assert!(keys_admin.contains(&k), "管理端出参缺用户端字段 {k}: {a}");
    }
    assert_eq!(a["provider_created_at"], b["provider_created_at"]);
    assert_eq!(a["synced_at"], b["synced_at"]);

    // ④ 绑定分页(用户名由账号域补齐;分页钳制走管理列表同源)
    let (_, b1, _) = req(
        &state,
        "GET",
        "/api/v1/admin/oauth-providers/mock/bindings?page=1&page_size=1",
        Some(&admin_token),
        &[],
        None,
    )
    .await;
    assert_eq!(b1["total"], 1, "{b1}");
    assert_eq!(b1["page"], 1);
    assert_eq!(b1["page_size"], 1);
    assert_eq!(b1["bindings"][0]["username"], "alice");
    assert_eq!(b1["bindings"][0]["provider_username"], "octocat");
    // 越界页 = 空集但 total 不变(分页语义与全部管理列表一致)
    let (_, b2, _) = req(
        &state,
        "GET",
        "/api/v1/admin/oauth-providers/mock/bindings?page=9&page_size=1",
        Some(&admin_token),
        &[],
        None,
    )
    .await;
    assert!(b2["bindings"].as_array().unwrap().is_empty());
    assert_eq!(b2["total"], 1);

    // ⑤ VO-10:匿名公开面裁剪 schema(登录按钮只需四字段)
    let (_, pubcfg, _) = req(&state, "GET", "/api/v1/public/config", None, &[], None).await;
    let pp = &pubcfg["oauth"]["providers"][0];
    assert_eq!(pp["id"], "mock");
    assert!(pp["display_name"].is_string());
    assert!(
        pp.get("config_fields").is_none(),
        "public/config 不得下发管理员表单 schema: {pp}"
    );

    // ⑥ 反向不变:管理面**继续**下发 schema(裁剪只作用于匿名面)
    let (_, admin_list, _) = req(
        &state,
        "GET",
        "/api/v1/admin/oauth-providers",
        Some(&admin_token),
        &[],
        None,
    )
    .await;
    assert!(
        admin_list["providers"][0]["config_fields"].is_array(),
        "管理面 schema 下发不得被裁掉: {}",
        admin_list["providers"][0]
    );

    // ⑦ 解绑后目录回到未绑定态(链接集随本人事实走)
    let (status, _, _) = req(
        &state,
        "DELETE",
        "/api/v1/auth/oauth/mock",
        Some(&user_token),
        &[],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, dir2, _) = req(
        &state,
        "GET",
        "/api/v1/auth/oauth/directory",
        Some(&user_token),
        &[],
        None,
    )
    .await;
    assert_eq!(dir2["providers"][0]["linked"], false);
    let (_, b3, _) = req(
        &state,
        "GET",
        "/api/v1/admin/oauth-providers/mock/bindings",
        Some(&admin_token),
        &[],
        None,
    )
    .await;
    assert_eq!(b3["total"], 0, "解绑即从绑定面消失: {b3}");
}

/// OBSIDIAN_V2 要求⑩:解绑总闸预置为**关闭**,既有守卫链用例需显式开启后再测。
/// UPSERT 形态(不假设播种行存在,且与 `bool_setting` 严格读取口径同形)。
async fn enable_unbind(pool: &sqlx::SqlitePool) {
    sqlx::query(
        "INSERT INTO system_settings(key, value, updated_at) \
         VALUES ('oauth_unbind_enabled', 'true', CAST(strftime('%s','now') AS INTEGER)) \
         ON CONFLICT(key) DO UPDATE SET value = 'true'",
    )
    .execute(pool)
    .await
    .unwrap();
}

/// OBSIDIAN_V2 要求⑩(业主要求原话:「默认关闭第三方账号的解绑功能,
/// 管理员可以自行停用和启用」)的结果级判据:
/// ① 出厂态 = 关闭 ⇒ DELETE 403 `oauth_unbind_disabled`(不删行、零副作用);
/// ② 互联目录出参位与之门同源(`unbind_enabled`);
/// ③ 管理员 `PUT /admin/settings` 开启 ⇒ 即时生效(每请求读库,零重启)且 GET 回读;
/// ④ 开启后同一条 DELETE 直达原有守卫链(此处 = 200 解绑成功)。
#[tokio::test]
async fn obsidian2_oauth_unbind_gate_default_off_and_admin_toggle() {
    let (state, pool, _dir, mock, admin_token, user_token) = app_with_mock().await;
    link_mock_identity(&state, &mock, &user_token, None, None, None).await;

    // ① 出厂关闭:解绑被拒且绑定行仍在
    let (status, body, _) = req(
        &state,
        "DELETE",
        "/api/v1/auth/oauth/mock",
        Some(&user_token),
        &[],
        None,
    )
    .await;
    assert_eq!(status, 403, "默认必须关闭自助解绑: {body}");
    assert_eq!(body["error"]["code"], json!("oauth_unbind_disabled"));
    let (_, ids, _) = req(
        &state,
        "GET",
        "/api/v1/auth/oauth/identities",
        Some(&user_token),
        &[],
        None,
    )
    .await;
    assert_eq!(
        ids["identities"].as_array().unwrap().len(),
        1,
        "关态不得产生副作用"
    );

    // ② 目录位同源(前端据此隐藏入口)
    let (_, dir, _) = req(
        &state,
        "GET",
        "/api/v1/auth/oauth/directory",
        Some(&user_token),
        &[],
        None,
    )
    .await;
    assert_eq!(dir["unbind_enabled"], json!(false));

    // ③ 管理员开启 ⇒ 即时生效 + GET 回读
    let (status, after, _) = req(
        &state,
        "PATCH",
        "/api/v1/admin/settings",
        Some(&admin_token),
        &[],
        Some(json!({ "oauth_unbind_enabled": true })),
    )
    .await;
    assert_eq!(status, 200, "{after}");
    assert_eq!(after["settings"]["oauth_unbind_enabled"], json!(true));
    let (_, dir, _) = req(
        &state,
        "GET",
        "/api/v1/auth/oauth/directory",
        Some(&user_token),
        &[],
        None,
    )
    .await;
    assert_eq!(dir["unbind_enabled"], json!(true), "开态目录位须随动");

    // ④ 开启后解绑直达原有语义
    let (status, body, _) = req(
        &state,
        "DELETE",
        "/api/v1/auth/oauth/mock",
        Some(&user_token),
        &[],
        None,
    )
    .await;
    assert_eq!(status, 200, "开态应可解绑(交由原守卫裁决): {body}");
    let enabled: (String,) =
        sqlx::query_as("SELECT value FROM system_settings WHERE key = 'oauth_unbind_enabled'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(enabled.0, "true");
}

/// PALLADIUM_V1 D10b(业主要求⑦同族 · 不变量 V86「到期判定单执行点」)。
///
/// 修前的形状:`oauth_state_ttl_secs` 只被写进 cookie 的 `Max-Age`,回调期只做
/// 「cookie nonce == 查询串 state」的等值比较 ⇒ 服务端**没有任何到期或一次性判定**:
/// 一枚三天前签发、从历史 URL / Referer / 日志里 recovered 的 state 照样能完成换权,
/// 而管理台改那个 TTL 不改变任何行为(PA-A8「配了不生效」)。
///
/// 三条断言(全按**用户可见结果 + 零出网**判,不看状态码就以为安全的那类假绿这里不收):
///  ① 一次正常消费必须成功(证明表不是只拒不放,`mode` 也仍能正确分流);
///  ② 同一枚 state **重放** → 401,且上游 `exchange` 零调用(重放窗口归零);
///  ③ **超 TTL** → 401 且稳定码为 `oauth_state_expired`(配置名自此有了执行体)。
#[tokio::test]
async fn oauth_state_ttl_and_single_use_are_enforced_server_side() {
    let (state, _pool, _dir, mock, _, _) = app_with_mock().await;
    mock.set_profile(91, "ttl-user", None);

    // ① 正常一次:200,并留下 exchange 记录
    let (start_status, start_body, cookies) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/mock/start",
        None,
        &[],
        None,
    )
    .await;
    assert_eq!(start_status, 200, "{start_body}");
    let nonce = state_nonce_from_url(start_body["authorize_url"].as_str().unwrap())
        .expect("start 应下发含 state 的授权 URL");
    let (status, body, _) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/mock/callback",
        None,
        &cookies,
        Some(json!({ "code": "c-first", "state": nonce })),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert!(
        mock.used_codes.lock().unwrap().contains("c-first"),
        "正常回调必须走到 exchange(否则下面的零出网断言只是恒真)"
    );

    // ② 重放同一枚 state:服务端已摘除 ⇒ 401 `oauth_state_invalid` 且**不出网**
    let (status, body, _) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/mock/callback",
        None,
        &cookies,
        Some(json!({ "code": "c-replay", "state": nonce })),
    )
    .await;
    assert_eq!(status, 401, "重放必须被拒: {body}");
    assert_eq!(body["error"]["code"], json!("oauth_state_invalid"));
    assert!(
        !mock.used_codes.lock().unwrap().contains("c-replay"),
        "被拒的 state 不得触达上游 exchange(否则等于放行了重放)"
    );

    // ③ 超 TTL:手工登记一枚已过期行(不靠 sleep 造时序,判据必须确定可重复;
    //   TUNGSTEN_V1 D4:登记走 session_guard 落表,cookie = sha256(state))
    let expired_state = "n-expired";
    let expired_secret_snapshot = state.platform.master_secret.read().clone();
    hermes_router_account::session_guard::issue_oauth_state(
        &state.platform.pool,
        &hermes_core_primitives::crypto::sha256_hex(expired_state.as_bytes()),
        "mock",
        "login",
        None,
        "verifier-expired",
        &expired_secret_snapshot,
        1,
        0,
    )
    .await
    .unwrap();
    let expired_cookie = vec![format!(
        "tr_oauth={}; Path=/; HttpOnly; SameSite=Lax; Max-Age=600",
        hermes_core_primitives::crypto::sha256_hex(expired_state.as_bytes())
    )];
    let (status, body, _) = req(
        &state,
        "POST",
        "/api/v1/auth/oauth/mock/callback",
        None,
        &expired_cookie,
        Some(json!({ "code": "c-expired", "state": expired_state })),
    )
    .await;
    assert_eq!(status, 401, "超 TTL 必须被拒: {body}");
    assert_eq!(
        body["error"]["code"],
        json!("oauth_state_expired"),
        "到期与「从未签发」必须是可机器区分的两码(V11)"
    );
    assert!(
        !mock.used_codes.lock().unwrap().contains("c-expired"),
        "过期 state 不得触达上游"
    );
}

/// PALLADIUM_V1 D10(不变量 V87「门槛逐闸独立」·业主要求⑦同族:配了门槛却不生效)。
///
/// 修前的形状:等级闸在「该平台**未声明** level claim」时执行 `return Ok(())`,
/// 而这条 return 位于**门槛序列中间** ⇒ 后面的年龄闸被整段跳过。于是管理台
/// 同时配了「允许建号的账号等级」与「最低账号年龄」,而接的是不返回等级的自建平台时,
/// **年龄门槛静默失效** —— 界面显示已配置、数据库里也存着,行为上却永不判(= PA-A10)。
///
/// 判据 = 真端到端:同一套配置下,年轻账号必须拿到 403 `oauth_account_too_young`
/// (修前此处是 200,且建号成功 ⇒ 断言含「零用户残留」以免半态假绿)。
#[tokio::test]
async fn oauth_level_gate_not_declared_does_not_skip_age_gate() {
    let (state, pool, _dir, mock, _, _) = app_with_mock().await;
    // 两闸同配:等级单值门槛 + 最低账号年龄(10 年)(RUTHENIUM D5 后形态)
    set_age_gate(
        &pool,
        r#"{"signup_min_level":3,"signup_min_account_age_days":3650}"#,
    )
    .await;
    // 平台不返回等级 ⇒ 等级闸不适用(不得因此放行全序列)
    mock.set_declares_level(false);

    let (status, body) = signup(&state, &mock, 80, "skipme", 30, None).await;
    assert_eq!(
        status, 403,
        "年龄闸必须仍被判定(旧实现在这里 return Ok(()) ⇒ 200 建号): {body}"
    );
    assert_eq!(
        body["error"]["code"],
        json!("oauth_account_too_young"),
        "{body}"
    );
    let n: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM users WHERE username='skipme'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(n.0, 0, "拒绝必须零残留(不得先建号再回滚出半态)");

    // 反向对照:同一配置下达标账号仍放行 ⇒ 证明拒的是年龄,不是「整条门槛序列」
    let (status, body) = signup(&state, &mock, 81, "passed_age", 3651, None).await;
    assert_eq!(status, 200, "{body}");

    // 再收一层:平台**声明**等级却取不到值 ⇒ 该闸按 V68 fail-closed 拒绝(不得放行)
    mock.set_declares_level(true);
    mock.set_level(None);
    let (status, body) = signup(&state, &mock, 82, "nolevel", 3651, None).await;
    assert_eq!(status, 403, "{body}");
    assert_eq!(
        body["error"]["code"],
        json!("oauth_level_unavailable"),
        "{body}"
    );
}
