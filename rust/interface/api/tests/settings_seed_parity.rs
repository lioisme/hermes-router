//! OBSIDIAN_V1 D5 对账门禁:预置默认值终态(业主要求⑥「预置数据,而不是
//! 硬编码到代码中」)。
//!
//! 三条断言臂,任一失效即红测:
//! ① **零未 seed 键**:代码定义的每一个设置键都必须有库内预置行
//! (迁移 1000/1007/1009 身份域 + 017/020/030/038 网关域);
//! ② **播种值 = 代码登记的预置值**(`NumericBound::seed` /
//! `ERROR_MESSAGE_DEFAULTS` / `BRAND_NAME_SEED` 等)逐字段对账 —— 常量与迁移
//! 漂移即刻暴露(旧形态「常量悄悄生效」的根除);
//! ③ **读取层零代码兜底**:删掉预置行 ⇒ 读取器返回 `ConfigError::Missing`
//! 而不是回落某个常量(唯一登记豁免 = 错误文案 fail-open,见 ④)。
//! ④ 错误文案:删键后仍出厂默认(设置面故障不得掩盖原始错误)。

use hermes_router_account::settings as acct;
use hermes_router_gateway::config::Config;
use hermes_router_gateway::db::settings as gw;
use hermes_router_gateway::db_init;
use sqlx::{Row, SqlitePool};
use std::collections::BTreeSet;

/// 「仅预置行、零测试夹具」的库:跑完整迁移链(宿主 001-038 + 组件 1000-1009)
/// 后不做任何改写 —— 与 `common::setup_db` 的区别即在于此(后者把
/// `auth_rate_limit_rpm` 置 0 以让既有测试免触 429,本文件要的正是出厂预置态)。
async fn preset_pool() -> (SqlitePool, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let cfg = Config {
        bind_addr: "127.0.0.1".into(),
        port: 0,
        database_url: dir.path().join("preset.db").to_string_lossy().to_string(),
        jwt_secret_hex: "b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2".into(),
        jwt_secret_old_hex: None,
        channel_secret: "0011223344556677889900aabbccddee0011223344556677889900aabbccddee".into(),
        channel_secret_source: "explicit".into(),
        static_dir: String::new(),
        environment: "test".into(),
        deployment_role: "standalone".into(),
        trusted_proxies: Vec::new(),
        metrics_token: String::new(),
        db_max_connections: 1,
        db_busy_timeout_ms: 5000,
        public_base_url: None,
    };
    let pool = db_init::init_pool(&cfg).await.unwrap();
    db_init::init_fresh_database(&cfg).await.unwrap();
    (pool, dir)
}

/// 代码定义的全部设置键(身份域登记面 ∪ 网关域登记面 ∪ 离散键)。
fn code_defined_keys() -> BTreeSet<&'static str> {
    let mut out: BTreeSet<&'static str> = BTreeSet::new();
    // 身份域:数值键登记表(15)+ 布尔键组(11)+ 字符串/枚举键
    for b in acct::NUMERIC_BOUNDS {
        out.insert(b.key);
    }
    for k in acct::IDENTITY_BOOL_KEYS {
        out.insert(k);
    }
    for k in acct::IDENTITY_POLICY_KEYS {
        out.insert(k);
    }
    for k in acct::VERIFICATION_POLICY_KEYS {
        out.insert(k);
    }
    for k in acct::EMAIL_POLICY_KEYS {
        out.insert(k);
    }
    for k in acct::JWT_TTL_KEYS {
        out.insert(k);
    }
    // PLATINUM_V1 D8:错误文案键属主 = 网关(db::settings)
    for k in gw::ERROR_MESSAGE_KEYS {
        out.insert(k);
    }
    out.insert(acct::KEY_BRAND_NAME);
    out.insert(acct::KEY_BRAND_COLOR);
    out.insert(acct::KEY_TRUSTED_PROXY_CIDRS);
    out.insert(acct::KEY_OAUTH_STATE_TTL_SECS);
    // 网关域:数值键登记表(14)+ 布尔/字符串键
    for b in gw::GATEWAY_NUMERIC_BOUNDS {
        out.insert(b.key);
    }
    out.insert(gw::KEY_API_KEY_PREFIX);
    out.insert(gw::KEY_PROTOCOL_CONVERSION_ENABLED);
    // WO-153 令②:收款总闸退役 ⇒ 不再预置(键出现即「开一半」的误配置源)
    // OPAL_V1 D4:公开门户首页总闸(063 播种 true)
    out.insert(gw::KEY_LANDING_ENABLED);
    // OPAL_V1 D6/D7:公网开放面两总闸(063 播种 false = 出厂关)
    out.insert(gw::KEY_ECOSYSTEM_PUBLIC);
    out.insert(gw::KEY_RANKINGS_PUBLIC);
    // STRONTIUM_V1 D6/D14:模型列表免鉴权总闸(071 播种 false)+ 网站图标(071 播种空串)
    out.insert(gw::KEY_MODELS_PUBLIC);
    out.insert(gw::KEY_SITE_AVATAR_URL);
    // MOSCOVIUM_V1 D2(令⑦):兑换码获取地址/说明(146 播种空串)
    out.insert(gw::KEY_REDEEM_CODE_URL);
    out.insert(gw::KEY_REDEEM_CODE_NOTE);
    // 令①(第一百一十九次):社群群组(148 播种 `[]`)
    out.insert(gw::KEY_COMMUNITY_GROUPS);
    // WO-162 令⑤:公共页脚四键(gen 12 播种 true/''/'[]'/'' )
    out.insert(gw::KEY_FOOTER_ENABLED);
    out.insert(gw::KEY_FOOTER_TAGLINE);
    out.insert(gw::KEY_FOOTER_LINKS);
    out.insert(gw::KEY_FOOTER_LEGAL);
    // UNTRIHEXIUM_V1 令②:充/提入口两键改判「缺行 = 停用」+ 164 播种 'false'
    out.insert(gw::KEY_TOPUP_ENABLED);
    out.insert(gw::KEY_WITHDRAW_ENABLED);
    // UNTRIHEXIUM_V1 令⑪(改判 POLONIUM 72次令⑥):冻结启停键回归(164 播种
    // 'true';TTL 键走 GATEWAY_NUMERIC_BOUNDS 自动登记);估算上界仍住
    // `router::invoker` 代码常量(`WALLET_GATE_*`),另两退役键不复活
    // (`obsidian_retired_wallet_hold_keys_are_gone` 收窄为二键)。
    out.insert(gw::KEY_WALLET_HOLD_ENABLED);
    out
}

async fn db_keys(pool: &SqlitePool) -> BTreeSet<String> {
    let rows = sqlx::query("SELECT key FROM system_settings")
        .fetch_all(pool)
        .await
        .unwrap();
    rows.iter()
        .map(|r| r.try_get::<String, _>("key").unwrap())
        .collect()
}

async fn value(pool: &SqlitePool, key: &str) -> Option<String> {
    sqlx::query_scalar("SELECT value FROM system_settings WHERE key = ?")
        .bind(key)
        .fetch_optional(pool)
        .await
        .unwrap()
}

/// ① + ② 键集合与播种值对账。
#[tokio::test]
async fn obsidian_every_setting_key_is_preset_in_db() {
    let (pool, _dir) = preset_pool().await;
    let have = db_keys(&pool).await;
    let want = code_defined_keys();
    let missing: Vec<&&str> = want.iter().filter(|k| !have.contains(**k)).collect();
    assert!(
        missing.is_empty(),
        "OBSIDIAN D5:以下代码定义键缺预置行 = 读取将直接 500: {missing:?}"
    );

    // 品牌名预置 = 出厂值(业主点名场景:一开始就用项目名设置默认网站名称)
    assert_eq!(
        value(&pool, acct::KEY_BRAND_NAME).await.as_deref(),
        Some(acct::BRAND_NAME_SEED),
        "brand_name 预置值须等于代码登记的播种值"
    );
    assert_eq!(acct::BRAND_NAME_SEED, "Hermes Router");

    // WO-162 令⑤:页脚出厂预置值(启停 true;链接空数组)
    assert_eq!(
        value(&pool, gw::KEY_FOOTER_ENABLED).await.as_deref(),
        Some("true"),
        "footer_enabled 预置值 = 启用"
    );
    assert_eq!(
        value(&pool, gw::KEY_FOOTER_LINKS).await.as_deref(),
        Some("[]")
    );

    // 数值键:库值 == bound.seed(逐键)
    for b in acct::NUMERIC_BOUNDS
        .into_iter()
        .chain(gw::GATEWAY_NUMERIC_BOUNDS)
    {
        assert_eq!(
            value(&pool, b.key).await.as_deref(),
            Some(b.seed.to_string().as_str()),
            "数值键 {} 播种值漂移(库值 != 登记 seed)",
            b.key
        );
    }

    // 布尔键:库值 ∈ {true,false} 且与 1009/038 播种口径一致
    for k in acct::IDENTITY_BOOL_KEYS {
        let v = value(&pool, k).await.expect("bool key preset");
        assert!(
            v == "true" || v == "false",
            "布尔键 {k} 预置值必须是 \"true\"/\"false\",实得 {v:?}"
        );
    }

    // 枚举/字符串键
    assert_eq!(
        value(&pool, acct::KEY_USERNAME_CHARSET).await.as_deref(),
        Some("alnum")
    );
    assert_eq!(
        value(&pool, acct::KEY_EMAIL_DOMAIN_POLICY).await.as_deref(),
        Some("off")
    );
    assert_eq!(
        value(&pool, gw::KEY_API_KEY_PREFIX).await.as_deref(),
        Some("sk")
    );
    // FERRUM_V1(ADR-FR-07/DYZPROSIUM D9):跨协议转换出厂开(迁移 100 翻转),
    // 关闭 = 管理员显式回滚位。
    assert_eq!(
        value(&pool, gw::KEY_PROTOCOL_CONVERSION_ENABLED)
            .await
            .as_deref(),
        Some("true")
    );
    // WO-153 令②:收款总闸退役 —— 预置库不得再出现该键(孤儿键 = 幽灵开关)
    assert_eq!(value(&pool, "payment_enabled").await, None);
    // OPAL_V1 D4:公开门户首页总闸出厂 = true(063 播种;管理员可关)
    assert_eq!(
        value(&pool, gw::KEY_LANDING_ENABLED).await.as_deref(),
        Some("true")
    );
    // EINSTEINIUM_V1 D4(第九十六次令④):公开面四键出厂 = true(127 回正;
    // 关 = 运营急停,管理员可即时回关)
    assert_eq!(
        value(&pool, gw::KEY_ECOSYSTEM_PUBLIC).await.as_deref(),
        Some("true")
    );
    assert_eq!(
        value(&pool, gw::KEY_RANKINGS_PUBLIC).await.as_deref(),
        Some("true")
    );
    // STRONTIUM_V1 D6/D14 → EINSTEINIUM_V1 D4:模型目录总闸出厂 = true;
    // site icon 出厂 = 空串
    assert_eq!(
        value(&pool, gw::KEY_MODELS_PUBLIC).await.as_deref(),
        Some("true")
    );
    assert_eq!(
        value(&pool, gw::KEY_USAGE_ANALYTICS_PUBLIC)
            .await
            .as_deref(),
        Some("true")
    );
    assert_eq!(
        value(&pool, gw::KEY_SITE_AVATAR_URL).await.as_deref(),
        Some(gw::SITE_AVATAR_URL_DEFAULT)
    );
    assert_eq!(
        value(&pool, acct::KEY_TRUSTED_PROXY_CIDRS).await.as_deref(),
        Some(acct::TRUSTED_PROXY_CIDRS_SEED),
        "受信代理预置 = 空集(不信任任何代理);env/CLI 仅在行缺失或为空时播种"
    );

    // 错误文案 8 键:库值 == 默认表单值(渲染侧 fail-open 与播种同源)
    for (key, default) in gw::ERROR_MESSAGE_DEFAULTS {
        assert_eq!(
            value(&pool, key).await.as_deref(),
            Some(default),
            "文案键 {key} 播种值漂移(库值 != ERROR_MESSAGE_DEFAULTS)"
        );
    }
}

/// POLONIUM_V1 D8e(第七十二次业主令⑥;ADR-PO-06)→ UNTRIHEXIUM_V1 令⑪改判:
/// 预扣四键中**仅二键**仍退役(`_default_completion_tokens` / `_prompt_bound_tokens`,
/// 估算上界住 invoker 代码常量);启停二键(`wallet_hold_enabled` / `_ttl_secs`)
/// 已随令⑪复活(164 播种,代码侧重定义)。
///
/// 退役二键既无读取器也无写入器 ⇒ 残留行 = 死键。判据与 RHODIUM 退役键同法:
/// 代码侧键集合已不含二键(① 臂覆盖),数据侧由迁移 2014 的 DELETE 清算 ——
/// 此处直接查库断言零行。
#[tokio::test]
async fn obsidian_retired_wallet_hold_keys_are_gone() {
    let (pool, _dir) = preset_pool().await;
    for retired in [
        "wallet_hold_default_completion_tokens",
        "wallet_hold_prompt_bound_tokens",
    ] {
        let n = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM system_settings WHERE key = ?")
            .bind(retired)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(n, 0, "retired pre-deduction key {retired} must be gone");
    }
}

/// ③ 全部 typed 读取器在「仅预置行」的库上必须成功(证明预置与读取口径一致)。
#[tokio::test]
async fn obsidian_all_readers_succeed_on_preset_db() {
    let (pool, _dir) = preset_pool().await;
    // WO-153 令②:收款总闸 `payment_enabled` 已退役(充值入口闸 = 唯一开关)⇒
    // 基线不再播种该键(孤儿键会诱导「开一半」的误配置)。
    let retired: Option<String> =
        sqlx::query_scalar("SELECT value FROM system_settings WHERE key = 'payment_enabled'")
            .fetch_optional(&pool)
            .await
            .unwrap();
    assert_eq!(retired, None, "payment_enabled 不得再预置");
    assert_eq!(gw::payment_order_ttl_secs(&pool).await.unwrap(), 900);
    assert_eq!(gw::payment_topup_min_usd(&pool).await.unwrap(), 5);
    assert_eq!(gw::payment_topup_max_usd(&pool).await.unwrap(), 1000);
    assert_eq!(gw::payment_request_timeout_secs(&pool).await.unwrap(), 10);
    // UNTRIHEXIUM_V1 令②:充/提出厂 = 停用(164 播种 'false';业主明令默认停用)
    assert!(!gw::topup_enabled(&pool).await.unwrap());
    assert!(!gw::withdraw_enabled(&pool).await.unwrap());
    // UNTRIHEXIUM_V1 令⑪:冻结出厂 = 启用 + TTL 900s(业主明令「默认启用」)
    assert!(gw::wallet_hold_enabled(&pool).await.unwrap());
    assert_eq!(gw::wallet_hold_ttl_secs(&pool).await.unwrap(), 900);
    assert!(!acct::brand_name(&pool).await.unwrap().is_empty());
    assert!(acct::registration_enabled(&pool).await.unwrap());
    assert!(acct::login_password_enabled(&pool).await.unwrap());
    assert!(acct::email_enabled(&pool).await.unwrap());
    assert!(!acct::email_verification_enabled(&pool).await.unwrap());
    assert!(acct::oauth_signup_enabled(&pool).await.unwrap());
    assert_eq!(acct::auth_rate_limit_rpm(&pool).await.unwrap(), 30);
    assert_eq!(acct::jwt_access_ttl_secs(&pool).await.unwrap(), 900);
    assert_eq!(acct::jwt_refresh_ttl_secs(&pool).await.unwrap(), 604_800);
    assert_eq!(acct::oauth_state_ttl_secs(&pool).await.unwrap(), 600);
    // RHODIUM_V1 D11(业主要求⑪):账号年龄门槛已按平台化,全局两键必须
    // **数据面同时清算**(account 迁移 1012)—— 只删代码定义不删行 = V8 孤儿键,
    // 且「管理台旧值仍被别处读到」的静默放宽不可达。
    for retired in [
        "oauth_signup_min_account_age_days",
        "subscription_min_oauth_account_age_days",
    ] {
        let n = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM system_settings WHERE key = ?")
            .bind(retired)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(n, 0, "retired global oauth age key {retired} must be gone");
    }
    let vp = acct::verification_policy(&pool).await.unwrap();
    assert_eq!(vp, acct::VerificationPolicy::SEED);
    let up = acct::username_policy(&pool).await.unwrap();
    assert_eq!(
        (up.min, up.max),
        (
            acct::USERNAME_MIN_LENGTH_BOUND.seed as usize,
            acct::USERNAME_MAX_LENGTH_BOUND.seed as usize
        )
    );
    let pp = acct::password_policy(&pool).await.unwrap();
    assert_eq!(
        (pp.min, pp.max),
        (
            acct::PASSWORD_MIN_LENGTH_BOUND.seed as usize,
            acct::PASSWORD_MAX_LENGTH_BOUND.seed as usize
        )
    );
    assert_eq!(acct::email_domain_policy_value(&pool).await.unwrap(), "off");
    assert!(acct::email_block_disposable(&pool).await.unwrap());
    assert!(!acct::email_reject_aliases(&pool).await.unwrap());
    // 邮箱准入门(五键齐备 ⇒ 装配成功)
    hermes_router_account::email_policy::ensure_email_allowed(&pool, "someone@example.com")
        .await
        .expect("preset-backed admission gate");
    // 网关域 reader
    // DYZPROSIUM_V1 R-07:出厂改判 true(令⑥ 协议转换完美可用)
    assert!(gw::protocol_conversion_enabled(&pool).await.unwrap());
    assert_eq!(gw::max_api_keys_per_user(&pool).await.unwrap(), 10);
    assert_eq!(gw::api_key_prefix(&pool).await.unwrap(), "sk");
    // OPAL_V1 D4:公开门户首页总闸(063 播种 true = 出厂开放)
    assert!(gw::landing_enabled(&pool).await.unwrap());
    // EINSTEINIUM_V1 D4(第九十六次令④):非控制台公共面出厂开放(127 回正)
    assert!(gw::ecosystem_public(&pool).await.unwrap());
    assert!(gw::rankings_public(&pool).await.unwrap());
    assert!(gw::models_public(&pool).await.unwrap());
    assert!(gw::usage_analytics_public(&pool).await.unwrap());
}

/// ③ 品牌名:删预置行 ⇒ Err(旧「回落 Hermes Router 常量」的兜底位不存在)。
#[tokio::test]
async fn obsidian_deleting_brand_row_errors_instead_of_constant() {
    let (pool, _dir) = preset_pool().await;
    assert_eq!(acct::brand_name(&pool).await.unwrap(), "Hermes Router");
    sqlx::query("DELETE FROM system_settings WHERE key = 'brand_name'")
        .execute(&pool)
        .await
        .unwrap();
    let err = acct::brand_name(&pool)
        .await
        .expect_err("缺预置行必须 Err,绝不回落代码常量");
    assert!(matches!(
        err,
        acct::ConfigError::Missing(acct::KEY_BRAND_NAME)
    ));
    assert_eq!(err.code(), "config_unavailable");
}

/// ③ 任一预置行缺失/非法 ⇒ 对应读取器 Err(fail-closed 覆盖面)。
#[tokio::test]
async fn obsidian_missing_or_illegal_preset_rows_are_errors() {
    let (pool, _dir) = preset_pool().await;

    // 缺行
    sqlx::query("DELETE FROM system_settings WHERE key = 'verification_code_length'")
        .execute(&pool)
        .await
        .unwrap();
    assert!(matches!(
        acct::verification_policy(&pool).await,
        Err(acct::ConfigError::Missing(
            acct::KEY_VERIFICATION_CODE_LENGTH
        ))
    ));

    // 越界值(绕过 PUT 直改库)= Invalid,不再静默钳制
    let (pool2, _dir2) = preset_pool().await;
    sqlx::query("UPDATE system_settings SET value = '9999' WHERE key = 'verification_daily_limit'")
        .execute(&pool2)
        .await
        .unwrap();
    assert!(matches!(
        acct::verification_policy(&pool2).await,
        Err(acct::ConfigError::Invalid { key, .. }) if key == acct::KEY_VERIFICATION_DAILY_LIMIT
    ));

    // 布尔键非规范值 = Invalid(旧「回落 true/false」已删)
    sqlx::query("UPDATE system_settings SET value = 'yes' WHERE key = 'email_enabled'")
        .execute(&pool2)
        .await
        .unwrap();
    assert!(matches!(
        acct::email_enabled(&pool2).await,
        Err(acct::ConfigError::Invalid { key, .. }) if key == acct::KEY_EMAIL_ENABLED
    ));
}

/// ⑤ 预置行**单源**对账:`account::settings::preset_rows()` 是测试夹具的唯一取源
/// (iam `portal_v3` 与 account 内建夹具都从这里播种;PLATINUM D8 起该表 =
/// 平台键属主面,业务文案键对账由 `gw::ERROR_MESSAGE_DEFAULTS` 臂承担)。逐键核「代码预置 == 迁移落库」,
/// 并把「代码定义的身份键必须全部在册」钉成集合断言 ⇒ 新增严格读取键若忘了登记预置,
/// 或某份手写副本漂移,都在这一点红,而不是在 15 个业务用例里伪装成 500。
#[tokio::test]
async fn obsidian_preset_rows_are_the_single_fixture_source() {
    let (pool, _dir) = preset_pool().await;
    let rows = acct::preset_rows();
    let mut seen = BTreeSet::new();
    for (key, want) in &rows {
        assert!(
            seen.insert(*key),
            "preset_rows 键重复 = 夹具播种顺序依赖: {key}"
        );
        assert_eq!(
            value(&pool, key).await.as_deref(),
            Some(want.as_str()),
            "预置行 {key} 与迁移落库值漂移(夹具将把库写成非出厂态)"
        );
    }
    let identity: BTreeSet<&'static str> = acct::NUMERIC_BOUNDS
        .into_iter()
        .map(|b| b.key)
        .chain(acct::IDENTITY_BOOL_KEYS)
        .chain(acct::IDENTITY_POLICY_KEYS)
        .chain(acct::VERIFICATION_POLICY_KEYS)
        .chain(acct::EMAIL_POLICY_KEYS)
        .chain(acct::JWT_TTL_KEYS)
        // PLATINUM_V1 D8:业务文案键(12)属主 = 网关,预置对账走
        // `gw::ERROR_MESSAGE_DEFAULTS` 臂(②),不入身份域集合
        .chain([
            acct::KEY_BRAND_NAME,
            acct::KEY_BRAND_COLOR,
            acct::KEY_TRUSTED_PROXY_CIDRS,
        ])
        .collect();
    let uncovered: Vec<&&str> = identity.iter().filter(|k| !seen.contains(**k)).collect();
    assert!(
        uncovered.is_empty(),
        "身份域代码定义键缺预置登记(读取将 500): {uncovered:?}"
    );
}

/// ④ V20 唯一登记豁免:错误文案缺行仍回落默认表(不得掩盖原始错误)。
#[tokio::test]
async fn obsidian_error_texts_keep_the_registered_fail_open_arm() {
    let (pool, _dir) = preset_pool().await;
    let vars = [("model", "gpt-9".to_string())];
    assert_eq!(
        gw::rendered_error_message(&pool, gw::KEY_ERROR_MODEL_NOT_FOUND, &vars).await,
        "The model `gpt-9` does not exist or you do not have access to it."
    );
    sqlx::query("DELETE FROM system_settings WHERE key = 'error_model_not_found'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        gw::rendered_error_message(&pool, gw::KEY_ERROR_MODEL_NOT_FOUND, &vars).await,
        "The model `gpt-9` does not exist or you do not have access to it.",
        "文案键删行后仍出厂默认(V20 豁免:fail-open 而非 500)"
    );
    // 且默认值可从单表查到(调用点零字面量)
    assert_eq!(
        gw::error_message_default(gw::KEY_ERROR_MODEL_NOT_FOUND),
        Some(gw::ERROR_MODEL_NOT_FOUND_DEFAULT)
    );
}

/// ⑤ 跨属主解析完整性(PALLADIUM 长期主义收口):登记按属主分表(业务 12 键 =
/// 网关表,auth 节流键 = 平台表),但**网关解析面必须对两张表都可寻址** ——
/// `error_auth_rate_limit` 由管理端 settings 回读与 429 渲染消费,旧实现只查业务表 ⇒
/// ① 每次写设置打两条 `error message key has no registered default`,② 管理员
/// 「恢复默认」(= 删行)后 auth 面 429 回落成**空文案**(fail-open 无源可回落)。
#[tokio::test]
async fn platinum_error_text_resolution_spans_every_owner_table() {
    let (pool, _dir) = preset_pool().await;
    let vars = [("seconds", "37".to_string())];
    let with_row = gw::rendered_error_message(&pool, acct::KEY_ERROR_AUTH_RATE_LIMIT, &vars).await;
    assert!(
        with_row.contains("37"),
        "auth 面文案未渲染出 Retry-After:{with_row}"
    );

    // 删行 = 管理端「恢复默认」语义:仍必须有出厂文案,不得空串
    sqlx::query("DELETE FROM system_settings WHERE key = ?")
        .bind(acct::KEY_ERROR_AUTH_RATE_LIMIT)
        .execute(&pool)
        .await
        .unwrap();
    let without_row =
        gw::rendered_error_message(&pool, acct::KEY_ERROR_AUTH_RATE_LIMIT, &vars).await;
    assert_eq!(
        without_row, "Rate limited on authentication attempts for this IP; retry after 37 seconds.",
        "跨属主解析未接通 ⇒ fail-open 回落到空文案(429 无名可说)"
    );

    // 完整性:两张属主表的每一枚键都能被网关解析命中(新增属主表而漏接解析即红)
    for (key, default) in gw::ERROR_MESSAGE_DEFAULTS {
        assert_eq!(
            gw::error_message_default(key),
            Some(default),
            "业务属主表键解析缺失:{key}"
        );
    }
    for (key, default) in acct::PLATFORM_MESSAGE_DEFAULTS {
        assert_eq!(
            gw::error_message_default(key),
            Some(default),
            "平台属主表键未被网关解析:{key}"
        );
    }
}
