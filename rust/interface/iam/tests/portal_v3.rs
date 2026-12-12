//! iam 集成测试(PORTAL_V3 D4/D5):验证码三流程 + 自助资料 + 链接退役。
//! 脚手架:临时库 + 内联建表 + CapturingMailer(记录发送,供消费用例取码)。

use axum::body::Body;
use axum::http::{Request, StatusCode};
use hermes_router_account::jwt::JwtService;
use hermes_router_account::mailer::{Locale, Mailer};
use hermes_router_account::verification::CodePurpose;
use hermes_router_iam::{routes, IamState};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use sqlx::SqlitePool;
use std::sync::{Arc, Mutex};
use tempfile::TempDir;
use tower::ServiceExt;

/// 一次发码调用的现场(收件人/码/用途/品牌/有效期秒数)。
/// `brand`/`ttl_secs` 是 V76/V22 的行为判据载体:呈现层必须把**运行时配置**
/// 透传给邮件层,而不是让邮件层自带常量。
struct SentCode {
    to: String,
    code: String,
    purpose: CodePurpose,
    brand: String,
    ttl_secs: i64,
}

/// 测试捕获器:记录 send_code 调用,供消费用例取码。
#[derive(Default)]
struct CapturingMailer {
    sent: Mutex<Vec<SentCode>>,
}

impl CapturingMailer {
    fn last_for(&self, to: &str, purpose: CodePurpose) -> Option<String> {
        self.sent
            .lock()
            .unwrap()
            .iter()
            .rev()
            .find(|s| s.to == to && s.purpose == purpose)
            .map(|s| s.code.clone())
    }

    /// 轮询等待异步 spawn 的发送落账(发码路径 tokio::spawn,与请求响应异步)。
    async fn wait_for(&self, to: &str, purpose: CodePurpose) -> String {
        for _ in 0..200 {
            if let Some(code) = self.last_for(to, purpose) {
                return code;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        panic!("no mail captured for {to} / {}", purpose.as_str());
    }

    /// 最近一次调用的完整现场(判据用;等待语义同 `wait_for`)。
    async fn wait_last(&self, to: &str, purpose: CodePurpose) -> SentCode {
        for _ in 0..200 {
            if let Some(s) = self
                .sent
                .lock()
                .unwrap()
                .iter()
                .rev()
                .find(|s| s.to == to && s.purpose == purpose)
            {
                return SentCode {
                    to: s.to.clone(),
                    code: s.code.clone(),
                    purpose: s.purpose,
                    brand: s.brand.clone(),
                    ttl_secs: s.ttl_secs,
                };
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        panic!("no mail captured for {to} / {}", purpose.as_str());
    }
}

#[async_trait::async_trait]
impl Mailer for CapturingMailer {
    async fn send_code(
        &self,
        to: &str,
        code: &str,
        purpose: CodePurpose,
        _locale: Locale,
        brand: &str,
        ttl_secs: i64,
        _brand_color: &str,
    ) -> hermes_router_account::AccountResult<String> {
        self.sent.lock().unwrap().push(SentCode {
            to: to.to_string(),
            code: code.to_string(),
            purpose,
            brand: brand.to_string(),
            ttl_secs,
        });
        Ok(String::new())
    }
}

struct Harness {
    app: axum::Router,
    pool: SqlitePool,
    mailer: Arc<CapturingMailer>,
    jwt: JwtService,
    _dir: TempDir,
}

async fn harness() -> Harness {
    let dir = tempfile::tempdir().unwrap();
    let pool =
        sqlx::SqlitePool::connect(&format!("sqlite://{}/t.db?mode=rwc", dir.path().display()))
            .await
            .unwrap();
    for ddl in [
        "CREATE TABLE IF NOT EXISTS users (\
         id TEXT PRIMARY KEY, username TEXT NOT NULL UNIQUE, \
         email TEXT UNIQUE COLLATE NOCASE, password_hash TEXT NOT NULL, \
         is_admin INTEGER NOT NULL DEFAULT 0, is_active INTEGER NOT NULL DEFAULT 1, \
         email_verified INTEGER NOT NULL DEFAULT 1, token_version INTEGER NOT NULL DEFAULT 0, \
         is_initial_admin INTEGER NOT NULL DEFAULT 0, \
         admin_role TEXT NOT NULL DEFAULT 'none', \
         last_login_ip TEXT NOT NULL DEFAULT '', last_login_at INTEGER, \
         created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL)",
        "CREATE TABLE IF NOT EXISTS email_verifications (\
         id INTEGER PRIMARY KEY AUTOINCREMENT, user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE, \
         token_hash TEXT NOT NULL UNIQUE, purpose TEXT NOT NULL DEFAULT 'verify_email', \
         target TEXT NOT NULL DEFAULT '', expires_at INTEGER NOT NULL, used_at INTEGER, \
         attempts INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL)",
        "CREATE TABLE IF NOT EXISTS reserved_groups (\
         id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL UNIQUE COLLATE NOCASE, \
         is_builtin INTEGER NOT NULL DEFAULT 0, \
         created_at INTEGER NOT NULL DEFAULT (CAST(strftime('%s','now') AS INTEGER)))",
        "CREATE TABLE IF NOT EXISTS reserved_names (\
         name TEXT PRIMARY KEY, group_id INTEGER NOT NULL REFERENCES reserved_groups(id) ON DELETE CASCADE, \
         source TEXT NOT NULL DEFAULT 'custom', reason TEXT NOT NULL DEFAULT '', \
         created_at INTEGER NOT NULL DEFAULT (CAST(strftime('%s','now') AS INTEGER)))",
        "CREATE TABLE IF NOT EXISTS user_oauth_identities (\
         id INTEGER PRIMARY KEY AUTOINCREMENT, user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE, \
         provider TEXT NOT NULL, provider_account_id TEXT NOT NULL, \
         provider_username TEXT NOT NULL DEFAULT '', created_at INTEGER NOT NULL, \
         UNIQUE (provider, provider_account_id))",
        "CREATE TABLE IF NOT EXISTS system_settings (\
         key TEXT PRIMARY KEY, value TEXT NOT NULL, updated_at TEXT)",
        // 2026-12-13: per-session entity (access/refresh carry sid).
        "CREATE TABLE IF NOT EXISTS user_sessions (\
         id TEXT PRIMARY KEY, user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE, \
         refresh_jti TEXT NOT NULL, user_agent TEXT NOT NULL DEFAULT '', \
         ip TEXT NOT NULL DEFAULT '', created_at INTEGER NOT NULL, \
         last_seen_at INTEGER NOT NULL, expires_at INTEGER NOT NULL, \
         revoked_at INTEGER, revoked_reason TEXT NOT NULL DEFAULT '')",
        "CREATE TABLE IF NOT EXISTS oauth_states (\
         state_hash TEXT PRIMARY KEY, provider TEXT NOT NULL, \
         mode TEXT NOT NULL CHECK (mode IN ('login','link')), user_id TEXT, \
         verifier TEXT NOT NULL, expires_at INTEGER NOT NULL)",
        "CREATE TABLE IF NOT EXISTS login_throttle (\
         username_hash TEXT NOT NULL, ip_hash TEXT NOT NULL, \
         fail_count INTEGER NOT NULL DEFAULT 0, last_fail_at INTEGER NOT NULL, \
         PRIMARY KEY (username_hash, ip_hash))",
        // UNTRIOCTIUM T12 归因修复:夹具 DDL 随迁移 1023 改列(to_addr/from_addr
        // 明文运维列)—— 旧形态缺列 ⇒ enqueue_code INSERT 必败(火后不理)⇒
        // 全套「no mail captured」(基线 HEAD 复跑同红 = 存量缺陷,非本批引入)。
        "CREATE TABLE IF NOT EXISTS mail_outbox (\
         id TEXT PRIMARY KEY, payload BLOB NOT NULL, \
         status TEXT NOT NULL DEFAULT 'queued' CHECK (status IN ('queued','sent','dead')), \
         attempts INTEGER NOT NULL DEFAULT 0, next_attempt_at INTEGER NOT NULL, \
         last_error TEXT, created_at INTEGER NOT NULL, sent_at INTEGER, \
         to_addr TEXT, from_addr TEXT)",
    ] {
        sqlx::query(ddl).execute(&pool).await.unwrap();
    }
    // TUNGSTEN_V1 D1/D3/D4 的安全语义三表(`used_refresh_jti` / `oauth_states` /
    // `login_throttle`)DDL = 全仓基线 `rust/db/schema_baseline.sql` 的对应原文
    // (UNQUADBIUM 令③:迁移体系退役,基线为唯一 schema 事实源;漂移由基线
    // 对账门禁兜底)。缺表的失败形态是 500 `no such table`。
    sqlx::raw_sql(
        "CREATE TABLE IF NOT EXISTS user_sessions (id TEXT PRIMARY KEY, \
           user_id TEXT NOT NULL, refresh_jti TEXT NOT NULL, user_agent TEXT NOT NULL DEFAULT '', \
           ip TEXT NOT NULL DEFAULT '', created_at INTEGER NOT NULL, last_seen_at INTEGER NOT NULL, \
           expires_at INTEGER NOT NULL, revoked_at INTEGER, revoked_reason TEXT NOT NULL DEFAULT '');\
         CREATE TABLE IF NOT EXISTS oauth_states (state_hash TEXT PRIMARY KEY, provider TEXT NOT NULL,\
           mode TEXT NOT NULL CHECK (mode IN ('login','link')), user_id TEXT, verifier TEXT NOT NULL,\
           expires_at INTEGER NOT NULL);\
         CREATE TABLE IF NOT EXISTS login_throttle (username_hash TEXT NOT NULL, ip_hash TEXT NOT NULL,\
           fail_count INTEGER NOT NULL DEFAULT 0, last_fail_at INTEGER NOT NULL,\
           PRIMARY KEY (username_hash, ip_hash));",
    )
    .execute(&pool)
    .await
    .unwrap();
    // 出厂预置行(PORTAL_V3 四开关 + OBSIDIAN_V1 D5 身份策略/验证码/文案全键)。
    // 身份读取已撤代码兜底 ⇒ 副本必须来自 `account::settings::preset_rows()` 单源,
    // 逐键自抄会随登记面扩张而漂移(曾致本套 15 例以 500 config_unavailable 全红)。
    for (k, v) in hermes_router_account::settings::preset_rows() {
        sqlx::query(
            "INSERT INTO system_settings (key, value, updated_at) VALUES (?, ?, '2026-01-01T00:00:00.000Z') ON CONFLICT(key) DO NOTHING",
        )
        .bind(k)
        .bind(&v)
        .execute(&pool)
        .await
        .unwrap();
    }
    let mailer = Arc::new(CapturingMailer::default());
    // TUNGSTEN_V1 D17:主密钥句柄(outbox 载荷密封)+ 测试投递 worker
    // (100ms 节奏;生产 5s 在 bootstrap)—— 断言轮询(SentCode 10ms sleep)
    // 与投递节奏解耦
    let master_key = std::sync::Arc::new(parking_lot::RwLock::new("ab".repeat(32)));
    {
        let pool = pool.clone();
        let mailer = mailer.clone() as Arc<dyn Mailer>;
        let master_key = master_key.clone();
        tokio::spawn(async move {
            let mut t = tokio::time::interval(std::time::Duration::from_millis(100));
            t.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                t.tick().await;
                let key = master_key.read().clone();
                let _ = hermes_router_account::mail_outbox::deliver_due(
                    &pool,
                    mailer.as_ref(),
                    &key,
                    hermes_core_primitives::time::now_epoch(),
                    20,
                )
                .await;
            }
        });
    }
    let jwt = JwtService::new(
        "b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2",
        None,
    );
    // UNQUADBIUM_V1 令⑧:/auth/* 生产挂载位 = /api/v1 嵌套(api/src/lib.rs
    // platform_api_v1 同构);harness 同形,否则 /api/v1/auth/** 全 404。
    let app = axum::Router::new()
        .nest(
            "/api/v1",
            routes(IamState {
                pool: pool.clone(),
                jwt: jwt.clone(),
                mailer: mailer.clone(),
                oauth_port: std::sync::Arc::new(
                    hermes_router_account::oauth_port::AccountOAuthPort,
                ),
                oauth: Arc::new(hermes_router_oauth::OAuthRegistry::from_inventory(
                    reqwest::Client::new(),
                    std::sync::Arc::new(hermes_router_account::oauth_port::AccountOAuthSecretBox),
                    Default::default(),
                )),
                cookie_secure: false,
                auth: hermes_router_http_auth::HttpAuth::new(
                    pool.clone(),
                    jwt.clone(),
                    Vec::new(),
                    String::new(),
                    std::sync::Arc::new(hermes_router_http_auth::NoCredentials),
                ),
                // HARMONY_V1 D7/D9:测试装配补齐新依赖面(节流关闭 = 不挂限流断言;
                // 无对外基址 = 不发 redirect_uri)
                auth_rate: hermes_core_primitives::ratelimit::RateLimiter::new(),
                public_base_url: None,
                master_key: std::sync::Arc::new(parking_lot::RwLock::new(zeroize::Zeroizing::new(
                    "ab".repeat(32),
                ))),
            }),
        )
        .with_state(IamState {
            pool: pool.clone(),
            jwt: jwt.clone(),
            mailer: mailer.clone(),
            oauth_port: std::sync::Arc::new(hermes_router_account::oauth_port::AccountOAuthPort),
            oauth: Arc::new(hermes_router_oauth::OAuthRegistry::from_inventory(
                reqwest::Client::new(),
                std::sync::Arc::new(hermes_router_account::oauth_port::AccountOAuthSecretBox),
                Default::default(),
            )),
            cookie_secure: false,
            auth: hermes_router_http_auth::HttpAuth::new(
                pool.clone(),
                jwt.clone(),
                Vec::new(),
                String::new(),
                std::sync::Arc::new(hermes_router_http_auth::NoCredentials),
            ),
            // HARMONY_V1 D7/D9:测试装配补齐新依赖面(节流关闭 = 不挂限流断言;
            // 无对外基址 = 不发 redirect_uri)
            auth_rate: hermes_core_primitives::ratelimit::RateLimiter::new(),
            public_base_url: None,
            master_key: std::sync::Arc::new(parking_lot::RwLock::new(zeroize::Zeroizing::new(
                "ab".repeat(32),
            ))),
        });
    Harness {
        app,
        pool,
        mailer,
        jwt,
        _dir: dir,
    }
}

impl Harness {
    /// Seed a session row and return `(access, refresh)`.
    async fn session_tokens(&self, user_id: &str) -> (String, String) {
        let sid = format!("test-session-{user_id}");
        let jti = format!("test-jti-{user_id}");
        let now = hermes_core_primitives::time::now_epoch();
        sqlx::query(
            "INSERT OR REPLACE INTO user_sessions \
             (id, user_id, refresh_jti, user_agent, ip, created_at, last_seen_at, expires_at) \
             VALUES (?, ?, ?, 'test', '127.0.0.1', ?, ?, ?)",
        )
        .bind(&sid)
        .bind(user_id)
        .bind(&jti)
        .bind(now)
        .bind(now)
        .bind(now + 604_800)
        .execute(&self.pool)
        .await
        .unwrap();
        (
            self.jwt.issue_access(user_id, 0, &sid, 900).unwrap(),
            self.jwt
                .issue_refresh(user_id, 0, &sid, &jti, 604_800)
                .unwrap(),
        )
    }

    async fn req(&self, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
        self.req_authed(method, uri, body, None).await
    }

    async fn req_authed(
        &self,
        method: &str,
        uri: &str,
        body: Value,
        bearer: Option<&str>,
    ) -> (StatusCode, Value) {
        let mut builder = Request::builder().method(method).uri(uri);
        if let Some(t) = bearer {
            builder = builder.header("authorization", format!("Bearer {t}"));
        }
        let resp = self
            .app
            .clone()
            .oneshot(
                builder
                    .header("content-type", "application/json")
                    .body(Body::from(body.to_string()))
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

    fn access(&self, user_id: &str) -> String {
        let sid = format!("test-session-{user_id}");
        let pool = self.pool.clone();
        let uid = user_id.to_string();
        let sid_db = sid.clone();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            rt.block_on(async move {
                let now = hermes_core_primitives::time::now_epoch();
                sqlx::query(
                    "INSERT OR IGNORE INTO user_sessions \
                     (id, user_id, refresh_jti, user_agent, ip, created_at, last_seen_at, expires_at) \
                     VALUES (?, ?, 'test', 'test', '127.0.0.1', ?, ?, ?)",
                )
                .bind(&sid_db)
                .bind(&uid)
                .bind(now)
                .bind(now)
                .bind(now + 604_800)
                .execute(&pool)
                .await
                .unwrap();
            });
        })
        .join()
        .unwrap();
        self.jwt.issue_access(user_id, 0, &sid, 900).unwrap()
    }

    /// 直接种子一个非管理员用户(首个用户会自动晋升 admin,此处显式回置;
    /// 需要管理员的用例自行 UPDATE is_admin=1)。
    async fn seed_user(&self, username: &str, email: &str, password: &str) -> String {
        let hash = hermes_router_account::password::hash_password(password).unwrap();
        let user =
            hermes_router_account::store::register_auto(&self.pool, username, Some(email), &hash)
                .await
                .unwrap();
        sqlx::query("UPDATE users SET is_admin = 0 WHERE id = ?")
            .bind(&user.id)
            .execute(&self.pool)
            .await
            .unwrap();
        user.id
    }
}

const PW: &str = "Passw0rd8";

// ─── 注册验证码流 ───────────────────────────────────────────────────────────

/// PALLADIUM_V1 D7(不变量 V76「TTL 不说谎」+ V22「名称零代码兜底」的行为判据):
/// 呈现层必须把**运行时配置**透传给邮件层 —— 邮件收到的 `ttl_secs` 与 `brand`
/// 要等于 settings 行值,并且等于本次落库的实际有效期。旧实现邮件层自带
/// `&'static str "10"`,于是管理台把 TTL 配成 1800 秒后正文仍承诺 10 分钟,
/// 用户按正文等待即消费失败(而库里 30 分钟才过期,两侧都说谎)。
#[tokio::test]
async fn mail_carries_configured_ttl_and_brand() {
    let h = harness().await;
    h.seed_user("root-seed", "root-seed@x.com", PW).await;
    for (key, value) in [
        ("email_verification_enabled", "true"),
        ("verification_code_ttl_secs", "1800"),
        ("brand_name", "Acme Cloud"),
    ] {
        sqlx::query(
            "INSERT INTO system_settings (key, value, updated_at) VALUES (?, ?, 'x') \
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        )
        .bind(key)
        .bind(value)
        .execute(&h.pool)
        .await
        .unwrap();
    }
    let (status, _) = h
        .req(
            "POST",
            "/api/v1/auth/register",
            json!({"username": "nora", "email": "nora@x.com", "password": PW}),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);

    let sent = h
        .mailer
        .wait_last("nora@x.com", CodePurpose::Register)
        .await;
    assert_eq!(
        sent.ttl_secs, 1800,
        "邮件层收到的是自带常量而非 settings 值 ⇒ 正文有效期必然说谎"
    );
    assert_eq!(
        sent.brand, "Acme Cloud",
        "品牌名必须来自 settings 行(零代码兜底,V22)"
    );
    // 第三侧对账:落库的过期时刻差 == 邮件承诺的秒数(缺一臂即两轨漂移)
    let (stored,): (i64,) = sqlx::query_as(
        "SELECT expires_at - created_at FROM email_verifications \
         WHERE user_id = (SELECT id FROM users WHERE username='nora') AND purpose='register'",
    )
    .fetch_one(&h.pool)
    .await
    .unwrap();
    assert_eq!(
        stored, sent.ttl_secs,
        "落库 TTL 与邮件正文 TTL 必须同源(同一枚 settings 值)"
    );
}

#[tokio::test]
async fn register_sends_code_when_verification_enabled() {
    let h = harness().await;
    // 垫底用户:避免注册的首个用户晋升 admin(admin 豁免邮箱验证门)
    h.seed_user("root-seed", "root-seed@x.com", PW).await;
    sqlx::query("UPDATE system_settings SET value='true' WHERE key='email_verification_enabled'")
        .execute(&h.pool)
        .await
        .unwrap();
    let (status, body) = h
        .req(
            "POST",
            "/api/v1/auth/register",
            json!({"username": "alice", "email": "alice@x.com", "password": PW}),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(body["email_verification_required"], json!(true));
    // 置未验证 + 码落库(哈希)
    let (verified,): (i64,) =
        sqlx::query_as("SELECT email_verified FROM users WHERE username='alice'")
            .fetch_one(&h.pool)
            .await
            .unwrap();
    assert_eq!(verified, 0);
    let (n,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM email_verifications WHERE purpose='register' AND used_at IS NULL",
    )
    .fetch_one(&h.pool)
    .await
    .unwrap();
    assert_eq!(n, 1);
    // 未验证登录被拒(既有门禁保持)
    let (status, body) = h
        .req(
            "POST",
            "/api/v1/auth/login",
            json!({"username": "alice", "password": PW}),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["error"]["code"], json!("email_not_verified"));
    // 输码验证 → 登录放行
    let code = h
        .mailer
        .wait_for("alice@x.com", CodePurpose::Register)
        .await;
    let (status, _) = h
        .req(
            "POST",
            "/api/v1/auth/email/verify",
            json!({"username_or_email": "alice", "code": code}),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (verified,): (i64,) =
        sqlx::query_as("SELECT email_verified FROM users WHERE username='alice'")
            .fetch_one(&h.pool)
            .await
            .unwrap();
    assert_eq!(verified, 1);
    let (status, _) = h
        .req(
            "POST",
            "/api/v1/auth/login",
            json!({"username": "alice", "password": PW}),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn register_verification_off_when_switch_off() {
    let h = harness().await;
    let (status, body) = h
        .req(
            "POST",
            "/api/v1/auth/register",
            json!({"username": "bobby", "email": "bobby@x.com", "password": PW}),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(body["email_verification_required"], json!(false));
    let (verified,): (i64,) =
        sqlx::query_as("SELECT email_verified FROM users WHERE username='bobby'")
            .fetch_one(&h.pool)
            .await
            .unwrap();
    assert_eq!(verified, 1);
}

#[tokio::test]
async fn register_respects_email_enabled_gate_and_reserved_names() {
    let h = harness().await;
    sqlx::query("UPDATE system_settings SET value='false' WHERE key='email_enabled'")
        .execute(&h.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE system_settings SET value='true' WHERE key='email_verification_enabled'")
        .execute(&h.pool)
        .await
        .unwrap();
    // ATLAS_V1 D4:email_enabled=false 时注册忽略邮箱(即使提供也存 NULL),
    // 正常 201;无邮箱用户不发码、不置未验证,注册零阻断。
    let (status, body) = h
        .req(
            "POST",
            "/api/v1/auth/register",
            json!({"username": "carol", "email": "carol@x.com", "password": PW}),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["user"]["email"], Value::Null);
    assert_eq!(body["email_verification_required"], json!(false));
    // 保留名(大小写变体)拒绝(AURUM_V1:内置目录经 reserved_names 表强制;
    // support 属内置「系统与官方角色」组,直插组+名模拟)
    sqlx::query("UPDATE system_settings SET value='true' WHERE key='email_enabled'")
        .execute(&h.pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO reserved_groups (name) VALUES ('测试组')")
        .execute(&h.pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO reserved_names (name, group_id, source, reason) \
         VALUES ('support', (SELECT id FROM reserved_groups WHERE name = '测试组'), 'custom', '测试')",
    )
    .execute(&h.pool)
    .await
    .unwrap();
    let (status, body) = h
        .req(
            "POST",
            "/api/v1/auth/register",
            json!({"username": "Support", "email": "s@x.com", "password": PW}),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error"]["code"], json!("username_reserved"));
}

/// ATLAS_V1 D4:email_enabled=true 且缺邮箱 → 400 email_required;
/// 提供非法邮箱 → 400 invalid_email;无邮箱用户 verify → email_not_bound,resend → 202。
#[tokio::test]
async fn register_email_required_when_enabled_and_unbound_rejections() {
    let h = harness().await;
    // 开关开启(缺省 true)但未提供邮箱 → email_required
    let (status, body) = h
        .req(
            "POST",
            "/api/v1/auth/register",
            json!({"username": "nomail", "password": PW}),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"]["code"], json!("email_required"));
    // 开关开启 + 非法邮箱 → invalid_email
    let (status, body) = h
        .req(
            "POST",
            "/api/v1/auth/register",
            json!({"username": "badmail", "email": "not-an-email", "password": PW}),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"]["code"], json!("invalid_email"));
    // 正常注册(验证开关缺省关闭 → 无需验证码)
    let (status, body) = h
        .req(
            "POST",
            "/api/v1/auth/register",
            json!({"username": "unbound", "email": "unbound@x.com", "password": PW}),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    // 模拟解绑 → 无邮箱状态
    sqlx::query("UPDATE users SET email = NULL WHERE username = 'unbound'")
        .execute(&h.pool)
        .await
        .unwrap();
    // verify:无邮箱 → 400 email_not_bound
    let (status, body) = h
        .req(
            "POST",
            "/api/v1/auth/email/verify",
            json!({"username_or_email": "unbound", "code": "123456"}),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"]["code"], json!("email_not_bound"));
    // resend:无邮箱 → 恒 202(防枚举,不泄露无邮箱属性)
    let (status, _) = h
        .req(
            "POST",
            "/api/v1/auth/resend-verification",
            json!({"username": "unbound"}),
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED);
}

#[tokio::test]
async fn email_verify_invalid_and_expired() {
    let h = harness().await;
    let uid = h.seed_user("dave", "dave@x.com", PW).await;
    // 无码 → invalid_code
    let (status, body) = h
        .req(
            "POST",
            "/api/v1/auth/email/verify",
            json!({"username_or_email": "dave", "code": "123456"}),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"]["code"], json!("invalid_code"));
    // 未知用户 → 同形 invalid_code(不泄露存在性)
    let (status, body) = h
        .req(
            "POST",
            "/api/v1/auth/email/verify",
            json!({"username_or_email": "ghost", "code": "123456"}),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"]["code"], json!("invalid_code"));
    // 过期码 → code_expired(APOGEE epoch 化:2020-01-01 = 1577836800 秒)
    sqlx::query(
        "INSERT INTO email_verifications (user_id, token_hash, purpose, target, expires_at, created_at) \
         VALUES (?, 'deadbeef', 'register', '', 1577836800, 1577836800)",
    )
    .bind(&uid)
    .execute(&h.pool)
    .await
    .unwrap();
    let (status, body) = h
        .req(
            "POST",
            "/api/v1/auth/email/verify",
            json!({"username_or_email": "dave", "code": "999999"}),
        )
        .await;
    // 过期判定先于哈希比对:码 999999 的哈希 != deadbeef,但行已过期 → code_expired
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"]["code"], json!("code_expired"));
}

#[tokio::test]
async fn resend_202_no_enumeration_and_rate_limited() {
    let h = harness().await;
    // 未知用户 → 202
    let (status, _) = h
        .req(
            "POST",
            "/api/v1/auth/resend-verification",
            json!({"username": "ghost"}),
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    // 已验证用户 → 202(不发)
    let uid = h.seed_user("erin", "erin@x.com", PW).await;
    let (status, _) = h
        .req(
            "POST",
            "/api/v1/auth/resend-verification",
            json!({"username": "erin"}),
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert!(h
        .mailer
        .last_for("erin@x.com", CodePurpose::Register)
        .is_none());
    // 未验证用户 → 202 + 发码;60s 内重发 → 429
    sqlx::query("UPDATE users SET email_verified=0 WHERE id=?")
        .bind(&uid)
        .execute(&h.pool)
        .await
        .unwrap();
    let (status, _) = h
        .req(
            "POST",
            "/api/v1/auth/resend-verification",
            json!({"username": "erin"}),
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    h.mailer.wait_for("erin@x.com", CodePurpose::Register).await;
    let (status, body) = h
        .req(
            "POST",
            "/api/v1/auth/resend-verification",
            json!({"username": "erin"}),
        )
        .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(body["error"]["code"], json!("email_resend_limited"));
}

#[tokio::test]
async fn link_verify_endpoint_retired_404() {
    let h = harness().await;
    let (status, body) = h
        .req("GET", "/api/v1/auth/verify?token=deadbeef", json!(null))
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["error"]["code"], json!("invalid_token"));
}

// ─── 换绑邮箱 ───────────────────────────────────────────────────────────────

#[tokio::test]
async fn email_change_requires_password_then_202_with_target() {
    let h = harness().await;
    let uid = h.seed_user("frank", "frank@x.com", PW).await;
    let token = h.access(&uid);
    // 旧密码错 → 401
    let (status, _) = h
        .req_authed(
            "POST",
            "/api/v1/auth/email/change",
            json!({"new_email": "new@x.com", "current_password": "wrongpass1"}),
            Some(&token),
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    // 新邮箱被占 → 409
    h.seed_user("other", "new@x.com", PW).await;
    let (status, body) = h
        .req_authed(
            "POST",
            "/api/v1/auth/email/change",
            json!({"new_email": "new@x.com", "current_password": PW}),
            Some(&token),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error"]["code"], json!("email_taken"));
    // 正常 → 202 + 码发新邮箱 + target 绑定
    let (status, _) = h
        .req_authed(
            "POST",
            "/api/v1/auth/email/change",
            json!({"new_email": "fresh@x.com", "current_password": PW}),
            Some(&token),
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    h.mailer
        .wait_for("fresh@x.com", CodePurpose::RebindEmail)
        .await;
    let (target,): (String,) = sqlx::query_as(
        "SELECT target FROM email_verifications WHERE user_id=? AND purpose='rebind_email'",
    )
    .bind(&uid)
    .fetch_one(&h.pool)
    .await
    .unwrap();
    assert_eq!(target, "fresh@x.com");
}

#[tokio::test]
async fn email_change_confirm_binds_target_and_updates() {
    let h = harness().await;
    let uid = h.seed_user("grace", "grace@x.com", PW).await;
    let token = h.access(&uid);
    let (status, _) = h
        .req_authed(
            "POST",
            "/api/v1/auth/email/change",
            json!({"new_email": "grace2@x.com", "current_password": PW}),
            Some(&token),
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    let code = h
        .mailer
        .wait_for("grace2@x.com", CodePurpose::RebindEmail)
        .await;
    // 目标不符(拿 A 地址的码改绑 B 地址)→ invalid_code
    let (status, body) = h
        .req_authed(
            "POST",
            "/api/v1/auth/email/change/confirm",
            json!({"new_email": "evil@x.com", "code": code}),
            Some(&token),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"]["code"], json!("invalid_code"));
    // 目标一致 → 200,email 变更 + verified=1
    let (status, body) = h
        .req_authed(
            "POST",
            "/api/v1/auth/email/change/confirm",
            json!({"new_email": "grace2@x.com", "code": code}),
            Some(&token),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["email"], json!("grace2@x.com"));
    let (email, verified): (String, i64) =
        sqlx::query_as("SELECT email, email_verified FROM users WHERE id=?")
            .bind(&uid)
            .fetch_one(&h.pool)
            .await
            .unwrap();
    assert_eq!(email, "grace2@x.com");
    assert_eq!(verified, 1);
    // 码已消费:重复确认 → invalid_code
    let (status, _) = h
        .req_authed(
            "POST",
            "/api/v1/auth/email/change/confirm",
            json!({"new_email": "grace2@x.com", "code": code}),
            Some(&token),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

// ─── 忘记密码 ───────────────────────────────────────────────────────────────

#[tokio::test]
async fn password_reset_202_no_enumeration_then_confirm_revokes_sessions() {
    let h = harness().await;
    let uid = h.seed_user("henry", "henry@x.com", PW).await;
    // 未知用户 → 202(不泄露)
    let (status, _) = h
        .req(
            "POST",
            "/api/v1/auth/password/reset",
            json!({"username_or_email": "ghost"}),
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    // 命中 → 202 + 发码
    let (status, _) = h
        .req(
            "POST",
            "/api/v1/auth/password/reset",
            json!({"username_or_email": "henry@x.com"}),
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    let code = h
        .mailer
        .wait_for("henry@x.com", CodePurpose::PasswordReset)
        .await;
    // 旧 refresh token(模拟其他会话)
    let (_, old_refresh) = h.session_tokens(&uid).await;
    // 新密码格式非法 → invalid_password(码不被烧)
    let (status, _) = h
        .req(
            "POST",
            "/api/v1/auth/password/reset/confirm",
            json!({"username_or_email": "henry", "code": code, "new_password": "short"}),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    // 确认 → 200
    let (status, _) = h
        .req(
            "POST",
            "/api/v1/auth/password/reset/confirm",
            json!({"username_or_email": "henry", "code": code, "new_password": "NewPass99x"}),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    // 全端登出:旧 refresh 失效(session_revoked)
    let (status, body) = h
        .req(
            "POST",
            "/api/v1/auth/refresh",
            json!({"refresh_token": old_refresh}),
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"]["code"], json!("session_revoked"));
    // 旧密码登录失败,新密码成功
    let (status, _) = h
        .req(
            "POST",
            "/api/v1/auth/login",
            json!({"username": "henry", "password": PW}),
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = h
        .req(
            "POST",
            "/api/v1/auth/login",
            json!({"username": "henry", "password": "NewPass99x"}),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn password_reset_confirm_rejects_admin_and_bad_code() {
    let h = harness().await;
    // admin 种子(首个用户即 admin;此处直接置位)
    let uid = h.seed_user("boss", "boss@x.com", PW).await;
    sqlx::query("UPDATE users SET is_admin=1 WHERE id=?")
        .bind(&uid)
        .execute(&h.pool)
        .await
        .unwrap();
    let (status, _) = h
        .req(
            "POST",
            "/api/v1/auth/password/reset",
            json!({"username_or_email": "boss"}),
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert!(h
        .mailer
        .last_for("boss@x.com", CodePurpose::PasswordReset)
        .is_none());
    let (status, body) = h
        .req(
            "POST",
            "/api/v1/auth/password/reset/confirm",
            json!({"username_or_email": "boss", "code": "123456", "new_password": "NewPass99x"}),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"]["code"], json!("invalid_code"));
}

// ─── 自助资料 ───────────────────────────────────────────────────────────────

#[tokio::test]
async fn username_change_requires_password_reserved_and_conflict() {
    let h = harness().await;
    let uid = h.seed_user("iris", "iris@x.com", PW).await;
    h.seed_user("taken", "taken@x.com", PW).await;
    // AURUM_V1 群组化:直插组 + 名('abuse' ≤7 字符,适配 GRANITE_V1 D12 缺省策略窗)
    sqlx::query("INSERT INTO reserved_groups (name) VALUES ('测试组')")
        .execute(&h.pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO reserved_names (name, group_id, source, reason) \
         VALUES ('abuse', (SELECT id FROM reserved_groups WHERE name = '测试组'), 'custom', 'RFC 2142')",
    )
    .execute(&h.pool)
    .await
    .unwrap();
    let token = h.access(&uid);
    // 旧密码错 → 401
    let (status, _) = h
        .req_authed(
            "PATCH",
            "/api/v1/auth/username",
            json!({"username": "iris2", "current_password": "wrongpass1"}),
            Some(&token),
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    // 保留名(大小写变体)→ 409 username_reserved
    let (status, body) = h
        .req_authed(
            "PATCH",
            "/api/v1/auth/username",
            json!({"username": "ABUSE", "current_password": PW}),
            Some(&token),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error"]["code"], json!("username_reserved"));
    // 已占用 → 409 username_taken
    let (status, body) = h
        .req_authed(
            "PATCH",
            "/api/v1/auth/username",
            json!({"username": "taken", "current_password": PW}),
            Some(&token),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error"]["code"], json!("username_taken"));
    // 成功 → 200 + DB 变更
    let (status, body) = h
        .req_authed(
            "PATCH",
            "/api/v1/auth/username",
            json!({"username": "iris2", "current_password": PW}),
            Some(&token),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["username"], json!("iris2"));
    let (name,): (String,) = sqlx::query_as("SELECT username FROM users WHERE id=?")
        .bind(&uid)
        .fetch_one(&h.pool)
        .await
        .unwrap();
    assert_eq!(name, "iris2");
    // 缺 Bearer → 401
    let (status, _) = h
        .req(
            "PATCH",
            "/api/v1/auth/username",
            json!({"username": "iris3", "current_password": PW}),
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn password_change_requires_old_and_bumps_token_version() {
    let h = harness().await;
    let uid = h.seed_user("jack", "jack@x.com", PW).await;
    let token = h.access(&uid);
    let (_, refresh) = h.session_tokens(&uid).await;
    // 旧密码错 → 401
    let (status, _) = h
        .req_authed(
            "PATCH",
            "/api/v1/auth/password",
            json!({"current_password": "wrongpass1", "new_password": "NewPass99x"}),
            Some(&token),
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    // 新密码非法 → 400
    let (status, body) = h
        .req_authed(
            "PATCH",
            "/api/v1/auth/password",
            json!({"current_password": PW, "new_password": "weak"}),
            Some(&token),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"]["code"], json!("invalid_password"));
    // 成功 → 200;旧会话全端登出;新密码生效
    let (status, _) = h
        .req_authed(
            "PATCH",
            "/api/v1/auth/password",
            json!({"current_password": PW, "new_password": "NewPass99x"}),
            Some(&token),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = h
        .req(
            "POST",
            "/api/v1/auth/refresh",
            json!({"refresh_token": refresh}),
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"]["code"], json!("session_revoked"));
    let (version,): (i64,) = sqlx::query_as("SELECT token_version FROM users WHERE id=?")
        .bind(&uid)
        .fetch_one(&h.pool)
        .await
        .unwrap();
    assert_eq!(version, 1);
    let (status, _) = h
        .req(
            "POST",
            "/api/v1/auth/login",
            json!({"username": "jack", "password": "NewPass99x"}),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
}

// ─── 装配完整性 ─────────────────────────────────────────────────────────────

#[tokio::test]
async fn register_validation_and_conflicts_unchanged() {
    let h = harness().await;
    // 保留名之外:非法用户名/邮箱/密码 → 400
    for (payload, code) in [
        (
            json!({"username": "", "email": "a@x.com", "password": PW}),
            "invalid_username",
        ),
        (
            json!({"username": "okay1", "email": "bad", "password": PW}),
            "invalid_email",
        ),
        (
            json!({"username": "okay2", "email": "b@x.com", "password": "short"}),
            "invalid_password",
        ),
    ] {
        let (status, body) = h.req("POST", "/api/v1/auth/register", payload).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body["error"]["code"], json!(code));
    }
    // 冲突:重名/重邮箱(409)
    h.seed_user("dupsy", "dup@x.com", PW).await;
    let (status, body) = h
        .req(
            "POST",
            "/api/v1/auth/register",
            json!({"username": "dupsy", "email": "other@x.com", "password": PW}),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error"]["code"], json!("username_taken"));
    let (status, body) = h
        .req(
            "POST",
            "/api/v1/auth/register",
            json!({"username": "dup2x", "email": "DUP@x.com", "password": PW}),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error"]["code"], json!("email_taken"));
}

// ─── ORBIT_V1 D4:初始管理员旗标 ────────────────────────────────────────────

/// 空库首个注册用户 = admin + 初始管理员;第二个用户两者皆非。
#[tokio::test]
async fn first_user_is_initial_admin() {
    let h = harness().await;
    let (status, body) = h
        .req(
            "POST",
            "/api/v1/auth/register",
            json!({"username": "root", "email": "root@x.com", "password": PW}),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["user"]["is_admin"], true);
    assert_eq!(body["user"]["is_initial_admin"], true);

    let (status, body) = h
        .req(
            "POST",
            "/api/v1/auth/register",
            json!({"username": "alice", "email": "alice@x.com", "password": PW}),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(body["user"]["is_admin"], false);
    assert_eq!(body["user"]["is_initial_admin"], false);

    // DB 层恰一行携带旗标
    let flagged: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE is_initial_admin = 1")
        .fetch_one(&h.pool)
        .await
        .unwrap();
    assert_eq!(flagged, 1);
}

/// 非首用户经管理员提权(is_admin=1)也不获得初始管理员旗标。
#[tokio::test]
async fn second_user_not_initial_admin() {
    let h = harness().await;
    h.seed_user("root-seed", "root-seed@x.com", PW).await;
    let id = h.seed_user(" promoted", "promoted@x.com", PW).await;
    sqlx::query("UPDATE users SET is_admin = 1, admin_role = 'super_admin' WHERE id = ?")
        .bind(&id)
        .execute(&h.pool)
        .await
        .unwrap();
    let (is_admin, is_initial): (i64, i64) =
        sqlx::query_as("SELECT is_admin, is_initial_admin FROM users WHERE id = ?")
            .bind(&id)
            .fetch_one(&h.pool)
            .await
            .unwrap();
    assert_eq!((is_admin, is_initial), (1, 0));
}

// ─── MERIDIAN_V1 D8:邮箱准入(域名白/黑名单 + 别名拒绝;六插桩之一 = 注册面)──

#[tokio::test]
async fn email_admission_policy_gates_registration() {
    let h = harness().await;
    // 白名单模式:仅 example.com 放行
    sqlx::query(
        "INSERT INTO system_settings (key, value, updated_at) VALUES \
         ('email_domain_policy', 'whitelist', 'x'), ('email_domain_whitelist', 'example.com', 'x') \
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
    )
    .execute(&h.pool)
    .await
    .unwrap();
    // 白名单外 → 400 email_domain_not_allowed
    let (status, body) = h
        .req(
            "POST",
            "/api/v1/auth/register",
            json!({"username": "alice", "password": PW, "email": "alice@gmail.com"}),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], json!("email_domain_not_allowed"));
    // 白名单内、别名开关关 → 正常注册
    let (status, _) = h
        .req(
            "POST",
            "/api/v1/auth/register",
            json!({"username": "alice", "password": PW, "email": "alice@example.com"}),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    // 别名开关开 → +tag 拒绝(即使域名在白名单;拍板 = 拒绝式开关)
    sqlx::query("INSERT INTO system_settings (key, value, updated_at) VALUES ('email_reject_aliases', 'true', 'x') ON CONFLICT(key) DO UPDATE SET value = excluded.value")
        .execute(&h.pool)
        .await
        .unwrap();
    let (status, body) = h
        .req(
            "POST",
            "/api/v1/auth/register",
            json!({"username": "bobby", "password": PW, "email": "bobby+1@example.com"}),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], json!("email_alias_not_allowed"));
    // 黑名单模式:命中即拒(域名大小写归一)
    sqlx::query("INSERT INTO system_settings (key, value, updated_at) VALUES ('email_domain_policy', 'blacklist', 'x') ON CONFLICT(key) DO UPDATE SET value = excluded.value")
        .execute(&h.pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO system_settings (key, value, updated_at) VALUES ('email_domain_blacklist', 'gmail.com', 'x') ON CONFLICT(key) DO UPDATE SET value = excluded.value")
        .execute(&h.pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO system_settings (key, value, updated_at) VALUES ('email_reject_aliases', 'false', 'x') ON CONFLICT(key) DO UPDATE SET value = excluded.value")
        .execute(&h.pool)
        .await
        .unwrap();
    let (status, body) = h
        .req(
            "POST",
            "/api/v1/auth/register",
            json!({"username": "bobby", "password": PW, "email": "bobby@GMAIL.com"}),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], json!("email_domain_not_allowed"));
}

/// 业主令②:邮箱验证码登录默认停用;开启后发码→校验→令牌,重放拒绝。
#[tokio::test]
async fn email_otp_login_is_disabled_by_default_and_logs_in_when_enabled() {
    let h = harness().await;
    let id = h.seed_user("otp-user", "otp@example.com", PW).await;
    assert!(!id.is_empty());

    // 默认停用:请求腿 403,且不泄露账号存在性。
    let (status, body) = h
        .req(
            "POST",
            "/api/v1/auth/email-otp/request",
            json!({"email": "otp@example.com"}),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"]["code"], json!("login_disabled"));

    sqlx::query(
        "INSERT INTO system_settings (key, value, updated_at) \
         VALUES ('email_otp_login_enabled', 'true', 'x') \
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
    )
    .execute(&h.pool)
    .await
    .unwrap();

    // 存在邮箱:202 + 实发 Login 码。
    let (status, body) = h
        .req(
            "POST",
            "/api/v1/auth/email-otp/request",
            json!({"email": "otp@example.com"}),
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    let code = h
        .mailer
        .wait_for("otp@example.com", CodePurpose::Login)
        .await;

    // 未知邮箱:同样 202(防枚举),不阻塞、不实发。
    let (status, _) = h
        .req(
            "POST",
            "/api/v1/auth/email-otp/request",
            json!({"email": "nobody@example.com"}),
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED);

    let (status, body) = h
        .req(
            "POST",
            "/api/v1/auth/email-otp/verify",
            json!({"email": "otp@example.com", "code": code}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body["access_token"].as_str().is_some_and(|s| !s.is_empty()));
    assert!(body["refresh_token"]
        .as_str()
        .is_some_and(|s| !s.is_empty()));

    // 一次性:同码重放拒绝。
    let (status, body) = h
        .req(
            "POST",
            "/api/v1/auth/email-otp/verify",
            json!({"email": "otp@example.com", "code": code}),
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    assert_eq!(body["error"]["code"], json!("invalid_credentials"));
}

#[tokio::test]
async fn sessions_list_revoke_and_logout() {
    let h = harness().await;
    let uid = h.seed_user("sess", "sess@x.com", PW).await;
    let (token, refresh) = h.session_tokens(&uid).await;

    let (status, body) = h
        .req_authed(
            "GET",
            "/api/v1/auth/sessions",
            serde_json::Value::Null,
            Some(&token),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["total"], json!(1), "{body}");
    assert_eq!(body["data"][0]["current"], json!(true));
    let sid = body["data"][0]["id"].as_str().unwrap().to_string();

    // Revoking the current session must block the token immediately
    // (auth epoch drops the cached row).
    let (status, body) = h
        .req_authed(
            "POST",
            "/api/v1/auth/sessions/batch",
            json!({"ids": [sid], "op": "revoke"}),
            Some(&token),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["succeeded"], json!(1));
    let (status, _) = h
        .req_authed(
            "GET",
            "/api/v1/auth/oauth/identities",
            serde_json::Value::Null,
            Some(&token),
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // Refresh token of the revoked session is rejected as well.
    let (status, _) = h
        .req(
            "POST",
            "/api/v1/auth/refresh",
            json!({"refresh_token": refresh}),
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}
