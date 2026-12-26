//! 管理端 · 系统设置(platform 域,TERRA_V1 D2/VM-02;APEX_V1 D6 二期摘出)。
//!
//! `GET/PUT /admin/settings` = 可控变量全登记面(V8 无孤儿变量纪律):业务键经
//! `db::settings`、身份与邮件域键经 `account::settings`(皆平台套件),四端对等由
//! `tests/settings_seed_parity.rs` 护航;启动生效档如实附 `restart_required`。
//! 端点路径与出参形状零变更。
// serde_json json! 字面量递归上限(与网关 lib.rs 同因同解;APOGEE D6)
use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::db;
use crate::error::GatewayError;
use crate::PlatformState;
use hermes_router_http_auth::AdminContext;

/// 通用域路由聚合(TERRA_V1 D2;`platform::routes()` 单点 merge)。
pub fn routes() -> Router<PlatformState> {
    Router::new().route("/admin/settings", get(get_settings).patch(update_settings))
}

/// SAMARIUM_V1 D6:协议注册表快照(读侧;json! 宏内不能放 await 块 ⇒ 单源函数)。
async fn protocols_snapshot(
    app: &PlatformState,
    pool: &sqlx::SqlitePool,
) -> Result<Value, GatewayError> {
    let mut m = serde_json::Map::new();
    for (wire, _display, ingress_prefix) in app.protocol_catalog.protocol_specs() {
        let enabled = db::settings::protocol_enabled(pool, &wire)
            .await
            .map_err(GatewayError::from)?;
        m.insert(
            wire.clone(),
            serde_json::json!({
                "enabled": enabled,
                "ingress_prefix": ingress_prefix,
            }),
        );
    }
    Ok(Value::Object(m))
}

/// settings 载荷组装(GET / PUT 回读同源;GRANITE_V1 D4:零内联 SQL,
/// 经 db::settings 读取器族;增速率键 D2)。
async fn settings_payload(app: &PlatformState) -> Result<Value, GatewayError> {
    let updated_at =
        db::settings::get_with_updated(&app.pool, db::settings::KEY_MAX_API_KEYS_PER_USER)
            .await?
            .map(|(_, updated_at)| updated_at)
            .unwrap_or_else(crate::db::now_epoch);
    // SUMMIT_V1 D5(审计 K5):回读走带钳制 reader 单源,损坏值不回显越界数字
    let max_keys = db::settings::max_api_keys_per_user(&app.pool).await?;
    // PLUMBUM_V1 D4(令⑫ / 审计 PB-64):三组策略改**读出面降级读** —— 库内自相矛盾
    // (如 `max < min`)时本页仍可打开、管理员仍能写回一致值(修复通道),而不是
    // 「读不到 ⇒ 也改不了」的死锁。降级不静默:键名随 `settings_degraded` 出参。
    let mut settings_degraded: Vec<&'static str> = Vec::new();
    let (up, up_deg) = hermes_router_account::settings::username_policy_readout(&app.pool).await;
    let (pp, pp_deg) = hermes_router_account::settings::password_policy_readout(&app.pool).await;
    let (vp, vp_deg) =
        hermes_router_account::settings::verification_policy_readout(&app.pool).await;
    settings_degraded.extend([up_deg, pp_deg, vp_deg].into_iter().flatten());
    // ORION_V1 D14:推理响应文案回读(缺行/空白 = 出厂默认,OBSIDIAN D5 起
    // 默认单源 = account::settings::ERROR_MESSAGE_DEFAULTS,调用点零字面量)
    let em = (
        db::settings::effective_error_message(&app.pool, db::settings::KEY_ERROR_MODEL_NOT_FOUND)
            .await?,
        db::settings::effective_error_message(&app.pool, db::settings::KEY_ERROR_MODEL_NO_ROUTE)
            .await?,
        db::settings::effective_error_message(&app.pool, db::settings::KEY_ERROR_MODEL_INACTIVE)
            .await?,
        db::settings::effective_error_message(
            &app.pool,
            db::settings::KEY_ERROR_PROTOCOL_UNSUPPORTED,
        )
        .await?,
        db::settings::effective_error_message(&app.pool, db::settings::KEY_ERROR_API_KEY_DISABLED)
            .await?,
        // APOGEE_V1 D5(AP9):429 文案全谱补键(键常量经 db::settings re-export)
        db::settings::effective_error_message(&app.pool, db::settings::KEY_ERROR_AUTH_RATE_LIMIT)
            .await?,
        // CADMIUM_V1 R1:Offer 下架稳定码 `model_withdrawn`(503)的文案位
        db::settings::effective_error_message(&app.pool, db::settings::KEY_ERROR_MODEL_WITHDRAWN)
            .await?,
    );
    // 独立 json! 组装(嵌套宏递归上限;ORION_V1 D14)
    let error_messages = json!({
        "model_not_found": em.0,
        "model_no_route": em.1,
        "model_inactive": em.2,
        // CADMIUM_V1 R1:追加在元组尾(避开 em.n 全表重排);HYDRARGYUM_V1 D9:
        // `no_subscription` 死键退役后整体左移一位;FERRUM_V1 FR-28:
        // 订阅/限额/并发 5 枚零发射文案键退役后尾位;BERKELIUM D5:兑换码节流退役后 = em.6
        "model_withdrawn": em.6,
        "protocol_unsupported": em.3,
        "api_key_disabled": em.4,
        "auth_rate_limit": em.5,
    });
    // APOGEE_V1 D5(D-3):受信代理 CIDR —— settings 键为运行时事实源;
    // 缺行回显 env 播种串(与启动播种链同值,管理台所见即生效)
    let trusted_raw = db::settings::trusted_proxy_cidrs(&app.pool)
        .await?
        .unwrap_or_else(|| app.config.trusted_proxies.join(","));
    // APOGEE_V1 D6.2:上游超时四值预取(规避 json! 嵌套宏递归上限,同 max_keys 法)
    let upstream_request_timeout = db::settings::upstream_request_timeout_secs(&app.pool).await?;
    let upstream_list_timeout = db::settings::upstream_list_timeout_secs(&app.pool).await?;
    let stream_idle_timeout = db::settings::stream_idle_timeout_secs(&app.pool).await?;
    let upstream_connect_timeout = db::settings::upstream_connect_timeout_secs(&app.pool).await?;
    // APOGEE_V1 D6.1:容量 / 查询 / 计划域键预取(同上递归上限法)
    let body_limit_gateway = db::settings::body_limit_mb_gateway(&app.pool).await?;
    let body_limit_api = db::settings::body_limit_mb_api(&app.pool).await?;
    let batch_limit = app.gateway_settings.load().batch_limit;
    let page_size_max = db::settings::page_size_max(&app.pool).await?;
    let group_summary_limit = db::settings::group_summary_limit(&app.pool).await?;
    let by_model_limit = db::settings::by_model_limit(&app.pool).await?;
    let usage_max_range_days = app.gateway_settings.load().usage_max_range_days;
    // HYDRARGYUM_V1 D4(令① / 审计 L-12/L-16):原三枚代码常量升格为可管设置键
    let analytics_hour_max_window_secs =
        db::settings::analytics_hour_max_window_secs(&app.pool).await?;
    // UNTRITRIUM 批4(令⑫a):目录指标窗(小时)出参,接替 catalog_window_days
    let catalog_window_hours = db::settings::catalog_window_hours(&app.pool).await?;
    // IODINE_V1 D1(第八十三次业主令①):Uptime 窗口出参
    let uptime_window_days = db::settings::uptime_window_days(&app.pool).await?;
    let capacity_queue_wait_ms = db::settings::capacity_queue_wait_ms(&app.pool).await?;
    let capacity_queue_max_waiters = db::settings::capacity_queue_max_waiters(&app.pool).await?;
    let capacity_busy_ttl_secs = db::settings::capacity_busy_ttl_secs(&app.pool).await?;
    let ingress_lines_max = db::settings::ingress_lines_max(&app.pool).await?;
    // APOGEE_V1 D6.3-G4:oauth_state_ttl_secs 补写面(消孤儿;原仅键定义 + 读点)
    let oauth_state_ttl_secs =
        hermes_router_account::settings::oauth_state_ttl_secs(&app.pool).await?;
    // UNBIOCTIUM 批5 令⑦:模型数据同步器两轨自动同步四键预取(管理面首次可读;
    // 间隔域 = GATEWAY_NUMERIC_BOUNDS 单源,种子见迁移 094)
    let price_auto_sync_enabled = db::settings::price_auto_sync_enabled(&app.pool).await?;
    let price_sync_interval_hours = db::settings::price_sync_interval_hours(&app.pool).await?;
    let catalog_auto_sync_enabled = db::settings::catalog_auto_sync_enabled(&app.pool).await?;
    let catalog_sync_interval_hours = db::settings::catalog_sync_interval_hours(&app.pool).await?;
    let wallet_hold_enabled = db::settings::wallet_hold_enabled(&app.pool).await?;
    let wallet_hold_ttl_secs = db::settings::wallet_hold_ttl_secs(&app.pool).await?;
    // UNTRIHEXIUM_V1(134次令⑪):调用资金冻结启停 + TTL 预取(字面量外插入,同 YT-12 律)
    // FERRUM_V1(INV-2 补面):错误率熔断三键预取(同上宏递归上限法)
    let resilience_error_rate_window_secs =
        db::settings::resilience_error_rate_window_secs(&app.pool).await?;
    let resilience_error_rate_min_samples =
        db::settings::resilience_error_rate_min_samples(&app.pool).await?;
    let resilience_error_rate_threshold_permille =
        db::settings::resilience_error_rate_threshold_permille(&app.pool).await?;
    let mut payload = json!({
        "settings": {
            "max_api_keys_per_user": max_keys,
            "registration_enabled": db::settings::registration_enabled(&app.pool).await?,
            "login_password_enabled": db::settings::login_password_enabled(&app.pool).await?,
            // 业主令②:邮箱验证码登录(预置 false = 出厂停用)
            "email_otp_login_enabled": db::settings::email_otp_login_enabled(&app.pool).await?,
            // HARMONY_V1 D8:OAuth 建号总闸(与站内注册门解耦)
            "oauth_signup_enabled": db::settings::oauth_signup_enabled(&app.pool).await?,
            // OBSIDIAN_V2 要求⑩:第三方账号解绑总闸(预置 false = 关闭自助解绑)
            "oauth_unbind_enabled": db::settings::oauth_unbind_enabled(&app.pool).await?,
            // RUTHENIUM_V1 D11:邀请机制总闸(V8 四端对等)
            "invite_enabled": db::settings::invite_enabled(&app.pool).await?,
            // 邀请码必填(注册面强制;默认关)
            "invite_required": db::settings::invite_required(&app.pool).await?,
            // OPAL_V1 D4:公开门户首页总闸(063 播种 true;关 ⇒ `/` 守卫分流)
            "landing_enabled": db::settings::landing_enabled(&app.pool).await?,
            // OPAL_V1 D6/D7:公网开放面两总闸(063 播种 false = 出厂关;
            // 图鉴开 ⇒ `/ecosystem` 匿名可达;排行榜开 ⇒ 匿名面按两级 AND 放行)
            "ecosystem_public": db::settings::ecosystem_public(&app.pool).await?,
            "rankings_public": db::settings::rankings_public(&app.pool).await?,
            // STRONTIUM_V1 D6(业主令⑦):模型列表免鉴权总闸(071 播种 false)
            "models_public": db::settings::models_public(&app.pool).await?,
            // STRONTIUM_V1 D14(业主令⑲):网站图标 URL(空串 = 未设置)
            "site_avatar_url": db::settings::site_avatar_url(&app.pool).await?,
            // MOSCOVIUM_V1 D7(令⑦):兑换码获取地址/说明(空串 = 未配置)
            "redeem_code_url": db::settings::redeem_code_url(&app.pool).await?,
            "redeem_code_note": db::settings::redeem_code_note(&app.pool).await?,
            // 令①:社群群组(公共配置下发;空数组 = 未配置)
            "community_groups": db::settings::community_groups(&app.pool).await?,
            // WO-162 令⑤:公共页脚四键(匿名面下发;管理台可改)
            "footer_enabled": db::settings::footer_enabled(&app.pool).await?,
            "footer_tagline": db::settings::footer_tagline(&app.pool).await?,
            "footer_links": db::settings::footer_links(&app.pool).await?,
            "footer_legal": db::settings::footer_legal(&app.pool).await?,
            "email_enabled": db::settings::email_enabled(&app.pool).await?,
            "email_verification_enabled": db::settings::email_verification_enabled(&app.pool).await?,
            "api_key_prefix": db::settings::api_key_prefix(&app.pool).await?,
            "brand_name": db::settings::brand_name(&app.pool).await?,
            // IRIDIUM D5:品牌色回读(空串 = 未设置,前端用 CSS 出厂色)
            "brand_color": db::settings::brand_color(&app.pool).await?,
            "protocol_conversion_enabled": db::settings::protocol_conversion_enabled(&app.pool).await?,
            // WO-141 令⑤:响应压缩开关回读(进程内缓存值 = 运行行为真值)
            "response_compression_enabled": db::settings::response_compression_cached(),
            // FENCE_V2:安全围栏总开关(默认关)与三组开关(管理员决定处理范围)
            "security_fence_enabled": db::settings::security_fence_enabled(&app.pool).await?,
            "security_fence_malware": db::settings::security_fence_malware(&app.pool).await?,
            "security_fence_fraud_abuse": db::settings::security_fence_fraud_abuse(&app.pool).await?,
            "security_fence_prohibited_material": db::settings::security_fence_prohibited_material(&app.pool).await?,
            // SAMARIUM_V1 D5/D6:协议注册表(编译期声明)× 逐协议启停(缺行 = 启用)
            "protocols": protocols_snapshot(app, &app.pool).await?,
            // ZIRCONIUM_V1 D2:开放调用分布分析总闸(出厂 true = 业主令②)
            "usage_analytics_public": db::settings::usage_analytics_public(&app.pool).await?,
            // CADMIUM_V1 R8:上游身份回显开关(X-Upstream-Model;缺省停用)
            "expose_upstream_model": db::settings::expose_upstream_model(&app.pool).await?,
            // SUMMIT_V1 D1:rate_limit_rpm/rate_limit_tpm 系统默认键退役
            // (推理限额唯一事实源 = 订阅计划三轴,见 /admin/plans)
            // HARMONY_V1 D9:auth 面 per-IP 节流(0 = 不限)
            "auth_rate_limit_rpm": db::settings::auth_rate_limit_rpm(&app.pool).await?,
            // APOGEE_V1 D4.3:JWT 会话 TTL(逐请求读;改后新签发即生效;即时登出
            // 由 access `ver` 比对兑现,与 TTL 正交)
            "jwt_access_ttl_secs": db::settings::jwt_access_ttl_secs(&app.pool).await?,
            "jwt_refresh_ttl_secs": db::settings::jwt_refresh_ttl_secs(&app.pool).await?,
            // SILICON_V1 D7/V272:账户级登录防爆破三键收编为**可控设置**
            // (旧形态只在 `bounds` 里露脸:管理员看得见边界、看不见值、改不了)
            "login_throttle_max_fails": db::settings::login_throttle_max_fails(&app.pool).await?,
            "login_throttle_max_delay_secs": db::settings::login_throttle_max_delay_secs(&app.pool).await?,
            "login_throttle_base_delay_secs": db::settings::login_throttle_base_delay_secs(&app.pool).await?,
            // APOGEE_V1 D6.2:上游超时注入链(前三键每请求/每流建立读库即时生效;
            // connect 键 = 启动生效档,改动须重启方反映到 reqwest Client)
            "upstream_request_timeout_secs": upstream_request_timeout,
            "upstream_list_timeout_secs": upstream_list_timeout,
            "stream_idle_timeout_secs": stream_idle_timeout,
            // CADMIUM_V1 R5:候选腿冷却时长(秒;0 = 关闭失败域记忆 = 回滚位)
            "leg_cooldown_secs": db::settings::leg_cooldown_secs(&app.pool).await?,
            // YTTRIUM_V1 D1.1:单渠道尝试序列上限(V233)
            "upstream_attempt_cap": db::settings::upstream_attempt_cap(&app.pool).await?,
            // PRASEODYMIUM_V1 D3(ADR-P2):弹性参数键组(缺省 = 现状等值)
            "resilience_backoff_multiplier_permille": db::settings::resilience_backoff_multiplier_permille(&app.pool).await?,
            "resilience_backoff_cap_secs": db::settings::resilience_backoff_cap_secs(&app.pool).await?,
            "resilience_backoff_growth": db::settings::resilience_backoff_growth(&app.pool).await?,
            "resilience_max_cooldowns": db::settings::resilience_max_cooldowns(&app.pool).await?,
            "resilience_failure_threshold": db::settings::resilience_failure_threshold(&app.pool).await?,
            "resilience_half_open_probes": db::settings::resilience_half_open_probes(&app.pool).await?,
            // PRASEODYMIUM_V1 D4(ADR-P5):重试预算栈
            "retry_same_leg_max": db::settings::retry_same_leg_max(&app.pool).await?,
            "retry_total_time_budget_ms": db::settings::retry_total_time_budget_ms(&app.pool).await?,
            // UNBITRIUM_V1 D4(业主令⑦⑩):重撮合次数 + 空回复重撮合开关
            "rematch_max_attempts": db::settings::rematch_max_attempts(&app.pool).await?,
            "rematch_on_empty": db::settings::rematch_on_empty(&app.pool).await?,
            // PRASEODYMIUM_V1 D6(ADR-P3):归因规则表启用位
            "attribution_rules_enabled": db::settings::attribution_rules_enabled(&app.pool).await?,
            // UNQUADPENTIUM_V1 令⑤:估算用量计费开关(缺省开)
            "billing_bill_estimated_usage": db::settings::billing_bill_estimated_usage(&app.pool).await?,
            // PRASEODYMIUM_V1 D7(ADR-P6):决策链采样率(千分;1000 = 1.0)
            "decision_sample_rate_permille": db::settings::decision_sample_rate_permille(&app.pool).await?,
            "payment_order_ttl_secs": db::settings::payment_order_ttl_secs(&app.pool).await?,
            "payment_max_pending_orders": db::settings::payment_max_pending_orders(&app.pool).await?,
            "payment_create_rpm": db::settings::payment_create_rpm(&app.pool).await?,
            "payment_notify_rpm": db::settings::payment_notify_rpm(&app.pool).await?,
            "payment_daily_limit_usd": db::settings::payment_daily_limit_usd(&app.pool).await?,
            "payment_topup_min_usd": db::settings::payment_topup_min_usd(&app.pool).await?,
            "payment_topup_max_usd": db::settings::payment_topup_max_usd(&app.pool).await?,
            "payment_request_timeout_secs": db::settings::payment_request_timeout_secs(&app.pool).await?,
            "payment_cny_per_usd_micros": db::settings::payment_cny_per_usd_micros(&app.pool).await?,
            // SAMARIUM_V1(V-SM-19):收银台 SSRF 守卫豁免(内网自建 PSP 显式放开)
            "payment_checkout_guard_bypassed": db::settings::payment_checkout_guard_bypassed(&app.pool).await?,
            // URANIUM_V1 D3(业主第九十一次令⑤):充/提入口启停(缺行 = 启用)
            "topup_enabled": db::settings::topup_enabled(&app.pool).await?,
            "withdraw_enabled": db::settings::withdraw_enabled(&app.pool).await?,
            "upstream_connect_timeout_secs": upstream_connect_timeout,
            // APOGEE_V1 D6.1:容量 / 查询 / 计划域键(body_limit_* 为启动生效档,
            // 管理台据 `restart_required` 语义提示重启;其余每请求读库即时生效)
            "body_limit_mb_gateway": body_limit_gateway,
            "body_limit_mb_api": body_limit_api,
            "batch_limit": batch_limit,
            "page_size_max": page_size_max,
            "group_summary_limit": group_summary_limit,
            "by_model_limit": by_model_limit,
            "usage_max_range_days": usage_max_range_days,
            // APOGEE_V1 D6.3-G4:OAuth state TTL(消孤儿:补 GET 回读)
            "oauth_state_ttl_secs": oauth_state_ttl_secs,
            // RHODIUM_V1 D11(要求⑪):账号年龄/邮箱资格门槛已按平台化
            // (载体 = oauth_providers.config),全局两键整体退役。
            // ZENITH_V1 D5:验证码策略(位数/有效期/重发限频/尝试阈值)
            "verification_code_length": vp.code_length,
            "verification_code_ttl_secs": vp.ttl_secs,
            "verification_resend_interval_secs": vp.resend_interval_secs,
            "verification_daily_limit": vp.daily_limit,
            "verification_max_attempts": vp.max_attempts,
            // GRANITE_V1 D12:身份策略
            "username_min_length": up.min,
            "username_max_length": up.max,
            "username_charset": up.charset.as_str(),
            "password_min_length": pp.min,
            "password_max_length": pp.max,
            "password_require_upper": pp.require_upper,
            "password_require_lower": pp.require_lower,
            "password_require_digit": pp.require_digit,
            "password_require_symbol": pp.require_symbol,
            // MERIDIAN_V1 D8:邮箱准入策略
            "email_domain_policy": hermes_router_account::settings::email_domain_policy_value(&app.pool).await?,            "email_domain_whitelist": db::settings::get(&app.pool, hermes_router_account::settings::KEY_EMAIL_DOMAIN_WHITELIST).await?.unwrap_or_default(),
            "email_domain_blacklist": db::settings::get(&app.pool, hermes_router_account::settings::KEY_EMAIL_DOMAIN_BLACKLIST).await?.unwrap_or_default(),
            "email_block_disposable": hermes_router_account::settings::email_block_disposable(&app.pool).await?,
            "email_reject_aliases": hermes_router_account::settings::email_reject_aliases(&app.pool).await?,
            // APOGEE_V1 D5(D-3):受信代理 CIDR 原始文本(管理台可改,写后热重建)
            "trusted_proxy_cidrs": trusted_raw,
            // ORION_V1 D14:推理响应文案(回读当前生效值;缺行/空白 = 内置默认)
            "error_messages": error_messages,
            // HORIZON_V1 D5:数值键合法域 + 缺省登记快照(NM-35 根除)—— 管理台
            // 「范围 / 默认值」类文案一律插值本快照,不再在词典里复述数字
            "bounds": db::settings::numeric_bounds_json(),
            "updated_at": updated_at,
        }
    });
    if let Some(settings) = payload.get_mut("settings").and_then(Value::as_object_mut) {
        // HYDRARGYUM_V1 D4(令① / 审计 L-12/L-16):读侧容量硬顶三键出参(原为代码常量)。
        // 同 YT-12/D1 律:新增键走字面量之外的插入路径(免动 `json!` 递归旋钮)。
        for (key, value) in [
            (
                db::settings::KEY_ANALYTICS_HOUR_MAX_WINDOW_SECS,
                analytics_hour_max_window_secs,
            ),
            (db::settings::KEY_CATALOG_WINDOW_HOURS, catalog_window_hours),
            (db::settings::KEY_WALLET_HOLD_TTL_SECS, wallet_hold_ttl_secs),
            (db::settings::KEY_INGRESS_LINES_MAX, ingress_lines_max),
            // IODINE_V1 D1(令①):Uptime 窗口
            (db::settings::KEY_UPTIME_WINDOW_DAYS, uptime_window_days),
            (
                db::settings::KEY_CAPACITY_QUEUE_WAIT_MS,
                capacity_queue_wait_ms,
            ),
            (
                db::settings::KEY_CAPACITY_QUEUE_MAX_WAITERS,
                capacity_queue_max_waiters,
            ),
            (
                db::settings::KEY_CAPACITY_BUSY_TTL_SECS,
                capacity_busy_ttl_secs,
            ),
            // FERRUM_V1(INV-2 补面):错误率熔断三键(PLATINUM_V2 D7/AC-10;
            // 域 = GATEWAY_NUMERIC_BOUNDS 单源;字面量外插入同 YT-12 律)
            (
                db::settings::KEY_RESILIENCE_ERROR_RATE_WINDOW_SECS,
                resilience_error_rate_window_secs,
            ),
            (
                db::settings::KEY_RESILIENCE_ERROR_RATE_MIN_SAMPLES,
                resilience_error_rate_min_samples,
            ),
            (
                db::settings::KEY_RESILIENCE_ERROR_RATE_THRESHOLD_PERMILLE,
                resilience_error_rate_threshold_permille,
            ),
            // UNBIOCTIUM 批5 令⑦:两轨自动同步间隔(域见 GATEWAY_NUMERIC_BOUNDS)
            (
                db::settings::KEY_PRICE_SYNC_INTERVAL_HOURS,
                price_sync_interval_hours,
            ),
            (
                db::settings::KEY_CATALOG_SYNC_INTERVAL_HOURS,
                catalog_sync_interval_hours,
            ),
        ] {
            settings.insert(key.to_string(), json!(value));
        }
        // UNBIOCTIUM 批5 令⑦:两轨自动同步开关(布尔,同字面量外插入律)
        settings.insert(
            db::settings::KEY_PRICE_AUTO_SYNC_ENABLED.to_string(),
            json!(price_auto_sync_enabled),
        );
        settings.insert(
            db::settings::KEY_CATALOG_AUTO_SYNC_ENABLED.to_string(),
            json!(catalog_auto_sync_enabled),
        );
        settings.insert(
            db::settings::KEY_WALLET_HOLD_ENABLED.to_string(),
            json!(wallet_hold_enabled),
        );
    }
    // PLUMBUM_V1 D4(令⑫):降级可见位 —— 非空 = 该域库内不自洽,管理端应提示
    // 「写回一致值」修复(D4 写侧合并校验保证此态不可再经 API 产生)。
    if let Some(settings) = payload.get_mut("settings").and_then(Value::as_object_mut) {
        settings.insert("settings_degraded".to_string(), json!(settings_degraded));
    }
    Ok(payload)
}

async fn get_settings(
    State(app): State<PlatformState>,
    _admin: AdminContext,
) -> Result<Json<Value>, GatewayError> {
    Ok(Json(settings_payload(&app).await?))
}

#[derive(Debug, Deserialize)]
struct UpdateSettingsRequest {
    #[serde(default)]
    max_api_keys_per_user: Option<i64>,
    // RECTIFY_V3 D6:四开关(全可选,PATCH 语义;缺省 = 保留)
    #[serde(default)]
    registration_enabled: Option<bool>,
    #[serde(default)]
    login_password_enabled: Option<bool>,
    /// 业主令②:邮箱验证码登录(缺省 = 保留;预置 false)
    #[serde(default)]
    email_otp_login_enabled: Option<bool>,
    // HARMONY_V1 D8:OAuth 建号总闸(缺省 = 保留;与站内注册门解耦)
    #[serde(default)]
    oauth_signup_enabled: Option<bool>,
    // OBSIDIAN_V2 要求⑩:第三方账号解绑总闸(缺省 = 保留)
    #[serde(default)]
    oauth_unbind_enabled: Option<bool>,
    // RUTHENIUM_V1 D11:邀请机制总闸(缺省 = 保留)
    #[serde(default)]
    invite_enabled: Option<bool>,
    // 邀请码必填(缺省 = 保留)
    #[serde(default)]
    invite_required: Option<bool>,
    // OPAL_V1 D4:公开门户首页总闸(缺省 = 保留)
    #[serde(default)]
    landing_enabled: Option<bool>,
    // OPAL_V1 D6/D7:公网开放面两总闸(缺省 = 保留;布尔,写规范形态)
    #[serde(default)]
    ecosystem_public: Option<bool>,
    #[serde(default)]
    rankings_public: Option<bool>,
    // STRONTIUM_V1 D6:模型列表免鉴权总闸(缺省 = 保留;布尔,写规范形态)
    #[serde(default)]
    models_public: Option<bool>,
    // STRONTIUM_V1 D14:网站图标 URL(缺省 = 不改;空串 = 清除;http(s) 绝对 URL)
    #[serde(default)]
    site_avatar_url: Option<String>,
    // MOSCOVIUM_V1 D7(令⑦):兑换码获取地址/说明(缺省 = 不改;URL 空串 = 清除;
    // http(s) 绝对 URL;说明 ≤ 500 字符)
    #[serde(default)]
    redeem_code_url: Option<String>,
    #[serde(default)]
    redeem_code_note: Option<String>,
    // 令①(第一百一十九次):社群群组列表(缺省 = 不改;`[]` = 清空 ⇒ 顶栏无群组菜单)
    #[serde(default)]
    community_groups: Option<serde_json::Value>,
    // WO-162 令⑤:公共页脚四键(缺省 = 不改;links `[]` = 清空)
    #[serde(default)]
    footer_enabled: Option<bool>,
    #[serde(default)]
    footer_tagline: Option<String>,
    #[serde(default)]
    footer_links: Option<serde_json::Value>,
    #[serde(default)]
    footer_legal: Option<String>,
    // UNBIOCTIUM 批5 令⑦:模型数据同步器两轨自动同步四键(缺省 = 不改;
    // 间隔域 = GATEWAY_NUMERIC_BOUNDS 单源:价格 1..=168 小时 / 目录 1..=720 小时)
    #[serde(default)]
    price_auto_sync_enabled: Option<bool>,
    #[serde(default)]
    price_sync_interval_hours: Option<i64>,
    #[serde(default)]
    catalog_auto_sync_enabled: Option<bool>,
    #[serde(default)]
    catalog_sync_interval_hours: Option<i64>,
    #[serde(default)]
    email_enabled: Option<bool>,
    #[serde(default)]
    email_verification_enabled: Option<bool>,
    // PORTAL_V3 D10:密钥前缀(仅影响此后生成的密钥)
    #[serde(default)]
    api_key_prefix: Option<String>,
    // CRAFT_V1 D11:品牌名(缺省 = 不改;trim 后 1..=32 可见字符)
    #[serde(default)]
    brand_name: Option<String>,
    // IRIDIUM_V1 D5(业主要求⑤):品牌色(缺省 = 不改;`#RRGGBB` 或空串 = 恢复默认)
    #[serde(default)]
    brand_color: Option<String>,
    // CALIBER_V1 D7:协议转换开关(缺省 = 保留)
    #[serde(default)]
    protocol_conversion_enabled: Option<bool>,
    // WO-141 令⑤:响应压缩开关(缺省 = 保留;出厂启用)
    #[serde(default)]
    response_compression_enabled: Option<bool>,
    // FENCE_V2:安全围栏总开关(缺省 = 保留;出厂关闭)与三个违法违规规则组
    #[serde(default)]
    security_fence_enabled: Option<bool>,
    #[serde(default)]
    security_fence_malware: Option<bool>,
    #[serde(default)]
    security_fence_fraud_abuse: Option<bool>,
    #[serde(default)]
    security_fence_prohibited_material: Option<bool>,
    // SAMARIUM_V1 D6:逐协议启停(wire 名 → bool;未注册名忽略 = 注册表收口)
    #[serde(default)]
    protocols: Option<std::collections::HashMap<String, bool>>,
    // ZIRCONIUM_V1 D2:开放调用分布分析总闸(缺省 = 保留;出厂 true)
    #[serde(default)]
    usage_analytics_public: Option<bool>,
    // CADMIUM_V1 R8:上游身份回显开关(缺省 = 保留;true ⇒ 非流式响应携
    // `X-Upstream-Model` = 上游自报的应答模型名)
    #[serde(default)]
    expose_upstream_model: Option<bool>,
    // SUMMIT_V1 D1:rate_limit_rpm/rate_limit_tpm 系统默认 PUT 字段退役
    // (限额收归订阅计划;以下两键为安全节流,非推理额度)
    // HARMONY_V1 D9:auth 面 per-IP 节流(0 = 不限;缺省 = 保留)
    #[serde(default)]
    auth_rate_limit_rpm: Option<i64>,
    // POLONIUM_V1 D8e(令⑥):预扣四键 PUT 字段随预扣制退役 —— 旧载荷携这些字段
    // 一律按未知字段忽略(serde 缺省行为),不再写库;键行已由迁移 2014 清算。
    // APOGEE_V1 D4.3:JWT 会话 TTL(access 60..=86400 / refresh 3600..=2592000;
    // 缺省 = 保留;越界 400 invalid_jwt_ttl)
    #[serde(default)]
    jwt_access_ttl_secs: Option<i64>,
    #[serde(default)]
    jwt_refresh_ttl_secs: Option<i64>,
    // SILICON_V1 D7:账户级登录防爆破三键(0 = 关闭该闸;缺省 = 保留;
    // 界 = 身份域 NUMERIC_BOUNDS 单源)
    #[serde(default)]
    login_throttle_max_fails: Option<i64>,
    #[serde(default)]
    login_throttle_max_delay_secs: Option<i64>,
    #[serde(default)]
    login_throttle_base_delay_secs: Option<i64>,
    // WO-153 令②:收款总闸 `payment_enabled` 已退役(充值入口闸 = 唯一开关);
    // 旧客户端仍发该字段 = serde 静默丢弃(不影响其余键写入)。
    // SAMARIUM_V1(V-SM-19):收银台 SSRF 守卫豁免(缺省 = 保留原值)
    #[serde(default)]
    payment_checkout_guard_bypassed: Option<bool>,
    // URANIUM_V1 D3(业主第九十一次令⑤):充/提入口启停(缺省 = 保留原值;
    // UNTRIHEXIUM 令②:启用充值闸须过「有效充值配置」校验)
    #[serde(default)]
    topup_enabled: Option<bool>,
    #[serde(default)]
    withdraw_enabled: Option<bool>,
    #[serde(default)]
    wallet_hold_enabled: Option<bool>,
    #[serde(default)]
    wallet_hold_ttl_secs: Option<i64>,
    #[serde(default)]
    payment_order_ttl_secs: Option<i64>,
    #[serde(default)]
    payment_max_pending_orders: Option<i64>,
    #[serde(default)]
    payment_create_rpm: Option<i64>,
    #[serde(default)]
    payment_notify_rpm: Option<i64>,
    #[serde(default)]
    payment_daily_limit_usd: Option<i64>,
    #[serde(default)]
    payment_topup_min_usd: Option<i64>,
    #[serde(default)]
    payment_topup_max_usd: Option<i64>,
    #[serde(default)]
    payment_request_timeout_secs: Option<i64>,
    // TELLUR:人民币通道折算率(micro 口径;0 = 未配置 ⇒ CNY 通道建单 400)
    payment_cny_per_usd_micros: Option<i64>,
    // APOGEE_V1 D6.2:上游超时注入链(域校验越界 400 invalid_timeout_setting;
    // connect 键存库但启动生效档,改动需重启方作用于 reqwest Client)
    #[serde(default)]
    upstream_request_timeout_secs: Option<i64>,
    #[serde(default)]
    upstream_list_timeout_secs: Option<i64>,
    #[serde(default)]
    stream_idle_timeout_secs: Option<i64>,
    // CADMIUM_V1 R5(V144):腿冷却时长(秒;0 = 关闭;越界 400 invalid_rate_limit,
    // 与本循环既有节流键同族同码 —— 一个域一个码,不为单个键再造一枚稳定码)
    #[serde(default)]
    leg_cooldown_secs: Option<i64>,
    // PRASEODYMIUM_V1 D3/D4/D6/D12:弹性参数 / 预算 / 归因闸 / 总开关(全可选 PATCH)
    resilience_backoff_multiplier_permille: Option<i64>,
    resilience_backoff_cap_secs: Option<i64>,
    #[serde(default)]
    resilience_backoff_growth: Option<String>,
    #[serde(default)]
    resilience_max_cooldowns: Option<i64>,
    resilience_failure_threshold: Option<i64>,
    resilience_half_open_probes: Option<i64>,
    // FERRUM_V1(INV-2 补面):错误率熔断三键(域 = GATEWAY_NUMERIC_BOUNDS 单源)
    resilience_error_rate_window_secs: Option<i64>,
    resilience_error_rate_min_samples: Option<i64>,
    resilience_error_rate_threshold_permille: Option<i64>,
    retry_same_leg_max: Option<i64>,
    retry_total_time_budget_ms: Option<i64>,
    // UNBITRIUM_V1 D4(业主令⑦⑩):重撮合次数 + 空回复重撮合开关
    rematch_max_attempts: Option<i64>,
    rematch_on_empty: Option<bool>,
    attribution_rules_enabled: Option<i64>,
    /// UNQUADPENTIUM_V1 令⑤:估算用量计费开关(None = 保留)。
    billing_bill_estimated_usage: Option<i64>,
    decision_sample_rate_permille: Option<i64>,
    // YTTRIUM_V1 D1.1(V233):尝试上限(域 = GATEWAY_NUMERIC_BOUNDS 单源)
    #[serde(default)]
    upstream_attempt_cap: Option<i64>,
    #[serde(default)]
    upstream_connect_timeout_secs: Option<i64>,
    // APOGEE_V1 D6.1:容量 / 查询 / 计划域键(逐键域校验,越界 400
    // `invalid_setting_range`;body_limit_* 为启动生效档,PUT 成功响应附
    // `restart_required: true`)
    #[serde(default)]
    body_limit_mb_gateway: Option<i64>,
    #[serde(default)]
    body_limit_mb_api: Option<i64>,
    #[serde(default)]
    batch_limit: Option<i64>,
    #[serde(default)]
    page_size_max: Option<i64>,
    #[serde(default)]
    group_summary_limit: Option<i64>,
    #[serde(default)]
    by_model_limit: Option<i64>,
    #[serde(default)]
    usage_max_range_days: Option<i64>,
    // HYDRARGYUM_V1 D4(令① / L-12/L-16):读侧容量硬顶三键写面(域见 GATEWAY_NUMERIC_BOUNDS)
    #[serde(default)]
    analytics_hour_max_window_secs: Option<i64>,
    #[serde(default)]
    catalog_window_hours: Option<i64>,
    #[serde(default)]
    ingress_lines_max: Option<i64>,
    // IODINE_V1 D1(令①):Uptime 窗口
    #[serde(default)]
    uptime_window_days: Option<i64>,
    capacity_queue_wait_ms: Option<i64>,
    capacity_queue_max_waiters: Option<i64>,
    /// 容量失败后的本地短 TTL 繁忙标记(0 = 关闭)。
    #[serde(default)]
    capacity_busy_ttl_secs: Option<i64>,
    // APOGEE_V1 D6.3-G4:OAuth state TTL(消孤儿:补写面;域 120..=1800)
    #[serde(default)]
    oauth_state_ttl_secs: Option<i64>,
    // RHODIUM_V1 D11:账号年龄策略两键退役(改按平台,见 oauth_providers.config)。
    // ZENITH_V1 D5:验证码策略(缺省 = 保留;域校验 400 invalid_verification_setting)
    #[serde(default)]
    verification_code_length: Option<usize>,
    #[serde(default)]
    verification_code_ttl_secs: Option<i64>,
    #[serde(default)]
    verification_resend_interval_secs: Option<i64>,
    #[serde(default)]
    verification_daily_limit: Option<i64>,
    #[serde(default)]
    verification_max_attempts: Option<i64>,
    // GRANITE_V1 D12:身份策略(缺省 = 保留)
    #[serde(default)]
    username_min_length: Option<usize>,
    #[serde(default)]
    username_max_length: Option<usize>,
    #[serde(default)]
    username_charset: Option<String>,
    #[serde(default)]
    password_min_length: Option<usize>,
    #[serde(default)]
    password_max_length: Option<usize>,
    #[serde(default)]
    password_require_upper: Option<bool>,
    #[serde(default)]
    password_require_lower: Option<bool>,
    #[serde(default)]
    password_require_digit: Option<bool>,
    #[serde(default)]
    password_require_symbol: Option<bool>,
    // MERIDIAN_V1 D8:邮箱准入(缺省 = 保留;列表为原始文本,逗号/换行分隔)
    #[serde(default)]
    email_domain_policy: Option<String>,
    #[serde(default)]
    email_domain_whitelist: Option<String>,
    #[serde(default)]
    email_domain_blacklist: Option<String>,
    #[serde(default)]
    email_block_disposable: Option<bool>,
    #[serde(default)]
    email_reject_aliases: Option<bool>,
    // T7(2026-12-15 令⑦):归档阈值七键(缺省 = 保留;域 = GATEWAY_NUMERIC_BOUNDS;
    // 自动/手动归档两路同吃 settings,env 仅初值回退)
    #[serde(default)]
    archive_call_logs_rows: Option<i64>,
    #[serde(default)]
    archive_wallet_tx_rows: Option<i64>,
    #[serde(default)]
    archive_quota_usage_rows: Option<i64>,
    #[serde(default)]
    archive_low_water_pct: Option<i64>,
    #[serde(default)]
    archive_batch_rows: Option<i64>,
    // APOGEE_V1 D5(D-3):受信代理 CIDR 列表(逗号/换行分隔;空串 = 零信任;
    // 任一非法条目 400;写后 `HttpAuth::rebuild_trusted` 热重建即时生效)
    #[serde(default)]
    trusted_proxy_cidrs: Option<String>,
    // ORION_V1 D14:推理响应文案(缺省 = 保留;空串 = 恢复内置默认)
    #[serde(default)]
    error_messages: Option<ErrorMessagesPatch>,
}

/// ORION_V1 D14:推理响应文案 PATCH(全可选;None = 保留原值;空白串 =
/// 恢复内置默认即删键;非空校验 ≤512 可见字符 → 400 invalid_error_message)。
#[derive(Debug, Deserialize)]
struct ErrorMessagesPatch {
    #[serde(default)]
    model_not_found: Option<String>,
    #[serde(default)]
    model_no_route: Option<String>,
    #[serde(default)]
    model_inactive: Option<String>,
    // CADMIUM_V1 R1:Offer 已下架(存在但被管理员停用;稳定码 model_withdrawn)
    #[serde(default)]
    model_withdrawn: Option<String>,
    #[serde(default)]
    protocol_unsupported: Option<String>,
    #[serde(default)]
    api_key_disabled: Option<String>,
    // APOGEE_V1 D5(AP9):429 文案补键(auth per-IP;兑换码键随 BERKELIUM D5 退役)
    #[serde(default)]
    auth_rate_limit: Option<String>,
}

/// ORION_V1 D14:文案 PATCH 落库(校验 + set/clear;域常量单源 db::settings)。
async fn apply_error_messages_patch(
    app: &PlatformState,
    patch: &ErrorMessagesPatch,
) -> Result<(), GatewayError> {
    const KEYS: [(&str, &str); 7] = [
        ("model_not_found", db::settings::KEY_ERROR_MODEL_NOT_FOUND),
        ("model_no_route", db::settings::KEY_ERROR_MODEL_NO_ROUTE),
        ("model_inactive", db::settings::KEY_ERROR_MODEL_INACTIVE),
        ("model_withdrawn", db::settings::KEY_ERROR_MODEL_WITHDRAWN),
        (
            "protocol_unsupported",
            db::settings::KEY_ERROR_PROTOCOL_UNSUPPORTED,
        ),
        ("api_key_disabled", db::settings::KEY_ERROR_API_KEY_DISABLED),
        // APOGEE_V1 D5(AP9):429 文案补键(键名常量为 &'static)
        ("auth_rate_limit", db::settings::KEY_ERROR_AUTH_RATE_LIMIT),
    ];
    let provided = [
        patch.model_not_found.as_deref(),
        patch.model_no_route.as_deref(),
        patch.model_inactive.as_deref(),
        patch.model_withdrawn.as_deref(),
        patch.protocol_unsupported.as_deref(),
        patch.api_key_disabled.as_deref(),
        patch.auth_rate_limit.as_deref(),
    ];
    for (value, (name, key)) in provided.into_iter().zip(KEYS) {
        let Some(raw) = value else {
            continue;
        };
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            // 空串 = 恢复内置默认(删键回落)
            db::settings::clear_setting(&app.pool, key).await?;
            continue;
        }
        if trimmed.chars().any(char::is_control)
            || trimmed.chars().count() > db::settings::ERROR_MESSAGE_MAX_CHARS
        {
            return Err(GatewayError::new(
                axum::http::StatusCode::BAD_REQUEST,
                crate::error::ApiError::new(
                    format!(
                        "error message '{name}' must be at most {} visible characters",
                        db::settings::ERROR_MESSAGE_MAX_CHARS
                    ),
                    crate::error::ERROR_TYPE_INVALID_REQUEST,
                )
                .with_code("invalid_error_message"),
            ));
        }
        db::settings::set(&app.pool, key, trimmed).await?;
    }
    Ok(())
}

/// PLUMBUM_V1 D4(令⑫ / 审计 PB-64):读库内整数现值 —— 跨键校验的**对侧输入**。
/// 缺行/非整数 = `None`(缺行态由读侧 fail-closed 负责,不在此处误判)。
async fn current_i64(pool: &sqlx::SqlitePool, key: &str) -> Option<i64> {
    db::settings::get(pool, key)
        .await
        .ok()
        .flatten()
        .and_then(|v| v.trim().parse::<i64>().ok())
}

/// PUT /admin/settings:改系统设置(全字段可选,仅更新显式提供项;改后立即生效)。
async fn update_settings(
    State(app): State<PlatformState>,
    _admin: AdminContext,
    Json(body): Json<UpdateSettingsRequest>,
) -> Result<Json<Value>, GatewayError> {
    // WO-153 令②(业主:充值开关「两个且是坏的」):互锁**前置**到任何写入之前。
    // 旧形把本校验写在 payment/topup 落库之后 ⇒ 422 时开关已落库(前端回弹、刷新又变)。
    // 校验只读 body + 已提交现值,不依赖写入;写入保持逐键(与整批事务化拆开登记)。
    // UNTRIHEXIUM_V1 令②「有效充值配置」互锁(WO-153 令②收窄):启用充值闸只须
    // 存在至少一枚已启用支付通道 —— 收款总闸已退役,不再有两闸组合态要算。
    // 无有效配置的启用 = 管理员自我欺骗(用户一进收银台即 400),422 拒写。
    let final_topup = body
        .topup_enabled
        .unwrap_or(db::settings::topup_enabled(&app.pool).await?);
    if final_topup {
        let providers = hermes_router_commerce::topup::enabled_provider_count(&app.pool).await?;
        if providers == 0 {
            return Err(GatewayError::new(
                axum::http::StatusCode::UNPROCESSABLE_ENTITY,
                crate::error::ApiError::new(
                    format!(
                        "cannot enable topup: enabled payment providers = {providers}; configure a payment provider first"
                    ),
                    crate::error::ERROR_TYPE_INVALID_REQUEST,
                )
                .with_code("topup_enable_requires_provider"),
            ));
        }
    }

    if let Some(v) = body.max_api_keys_per_user {
        if !(db::settings::MAX_API_KEYS_MIN..=db::settings::MAX_API_KEYS_MAX).contains(&v) {
            return Err(GatewayError::bad_request(&format!(
                "max_api_keys_per_user must be an integer between {} and {}",
                db::settings::MAX_API_KEYS_MIN,
                db::settings::MAX_API_KEYS_MAX
            )));
        }
        db::settings::set(
            &app.pool,
            db::settings::KEY_MAX_API_KEYS_PER_USER,
            &v.to_string(),
        )
        .await?;
    }

    // ORION_V1 D14:推理响应文案(全可选 PATCH;空串 = 恢复内置默认)
    if let Some(patch) = body.error_messages.as_ref() {
        apply_error_messages_patch(&app, patch).await?;
    }
    // RECTIFY_V3 D6:互锁校验 —— 开邮箱验证须邮箱能力开启(考虑同请求联动的最终态)
    let email_enabled = body
        .email_enabled
        .unwrap_or(db::settings::email_enabled(&app.pool).await?);
    if body.email_verification_enabled == Some(true) && !email_enabled {
        return Err(GatewayError::new(
            axum::http::StatusCode::BAD_REQUEST,
            crate::error::ApiError::new(
                "email_verification_enabled requires email_enabled = true",
                crate::error::ERROR_TYPE_INVALID_REQUEST,
            )
            .with_code("email_verification_requires_email"),
        ));
    }
    if let Some(v) = body.registration_enabled {
        db::settings::set(
            &app.pool,
            db::settings::KEY_REGISTRATION_ENABLED,
            db::settings::canonical_bool(v),
        )
        .await?;
    }
    if let Some(v) = body.login_password_enabled {
        db::settings::set(
            &app.pool,
            db::settings::KEY_LOGIN_PASSWORD_ENABLED,
            db::settings::canonical_bool(v),
        )
        .await?;
    }
    if let Some(v) = body.email_otp_login_enabled {
        db::settings::set(
            &app.pool,
            db::settings::KEY_EMAIL_OTP_LOGIN_ENABLED,
            db::settings::canonical_bool(v),
        )
        .await?;
    }
    if let Some(v) = body.email_enabled {
        db::settings::set(
            &app.pool,
            db::settings::KEY_EMAIL_ENABLED,
            db::settings::canonical_bool(v),
        )
        .await?;
    }
    if let Some(v) = body.email_verification_enabled {
        db::settings::set(
            &app.pool,
            db::settings::KEY_EMAIL_VERIFICATION_ENABLED,
            db::settings::canonical_bool(v),
        )
        .await?;
    }
    // HARMONY_V1 D8:OAuth 建号总闸(与站内注册门解耦,布尔规范形态)
    if let Some(v) = body.oauth_signup_enabled {
        db::settings::set(
            &app.pool,
            db::settings::KEY_OAUTH_SIGNUP_ENABLED,
            db::settings::canonical_bool(v),
        )
        .await?;
    }
    // OBSIDIAN_V2 要求⑩:第三方账号解绑总闸(默认关;OV2-5(a) 管理员本人同受约束)
    if let Some(v) = body.invite_enabled {
        db::settings::set(
            &app.pool,
            db::settings::KEY_INVITE_ENABLED,
            db::settings::canonical_bool(v),
        )
        .await?;
    }
    // 邀请码必填(与总闸分离;开 ⇒ 注册腿强制携带有效邀请码)
    if let Some(v) = body.invite_required {
        db::settings::set(
            &app.pool,
            db::settings::KEY_INVITE_REQUIRED,
            db::settings::canonical_bool(v),
        )
        .await?;
    }
    // OPAL_V1 D4:公开门户首页总闸(布尔,写规范形态;关 ⇒ 守卫按会话态分流)
    if let Some(v) = body.landing_enabled {
        db::settings::set(
            &app.pool,
            db::settings::KEY_LANDING_ENABLED,
            db::settings::canonical_bool(v),
        )
        .await?;
    }
    // OPAL_V1 D6/D7:公网开放面两总闸(布尔,写规范形态;开 ⇒ 匿名可达面)
    if let Some(v) = body.ecosystem_public {
        db::settings::set(
            &app.pool,
            db::settings::KEY_ECOSYSTEM_PUBLIC,
            db::settings::canonical_bool(v),
        )
        .await?;
    }
    if let Some(v) = body.rankings_public {
        db::settings::set(
            &app.pool,
            db::settings::KEY_RANKINGS_PUBLIC,
            db::settings::canonical_bool(v),
        )
        .await?;
    }
    // POLONIUM_V1 D8e(第七十二次业主令⑥;ADR-PO-06):按次付费预授权总开关随
    // 预扣制整链退役 —— 请求前不再冻结资金,只读余额闸恒定生效(402 仍走既有
    // 错误码/文案;「余额不足 ⇒ 402」不再是可关能力,而是无状态的一致性检查)。
    // STRONTIUM_V1 D6(业主令⑦):模型列表免鉴权总闸(布尔,写规范形态;
    // 开 ⇒ /v1/models 与 /v1/catalog/models 匿名可达,关 = 出厂鉴权态)
    if let Some(v) = body.models_public {
        db::settings::set(
            &app.pool,
            db::settings::KEY_MODELS_PUBLIC,
            db::settings::canonical_bool(v),
        )
        .await?;
    }
    // STRONTIUM_V1 D14(业主令⑲):网站图标 URL —— 入参校验在信任边界
    //(空串 = 清除回项目出厂图标;http(s) 绝对 URL;data URI 显式排除)
    if let Some(url) = &body.site_avatar_url {
        if !db::settings::is_valid_site_avatar_url(url) {
            return Err(GatewayError::bad_request(
                "site_avatar_url must be empty (use built-in icon) or an http(s) URL",
            )
            .with_code("invalid_site_avatar_url"));
        }
        let normalized = url.trim().to_string();
        db::settings::set(&app.pool, db::settings::KEY_SITE_AVATAR_URL, &normalized).await?;
    }
    // MOSCOVIUM_V1 D7(令⑦):兑换码获取地址/说明 —— 入参校验在信任边界
    //(URL 空串 = 清除 = 钱包零新增元素;http(s) 绝对 URL,`javascript:` 等
    // 协议 fail-closed;说明 ≤ 500 字符、无控制字符)
    if let Some(url) = &body.redeem_code_url {
        if !db::settings::is_valid_redeem_code_url(url) {
            return Err(GatewayError::bad_request(
                "redeem_code_url must be empty (feature hidden) or an http(s) URL",
            )
            .with_code("invalid_redeem_code_url"));
        }
        let normalized = url.trim().to_string();
        db::settings::set(&app.pool, db::settings::KEY_REDEEM_CODE_URL, &normalized).await?;
    }
    if let Some(groups) = &body.community_groups {
        let normalized = db::settings::normalize_community_groups(&groups.to_string())
            .map_err(|_| {
                GatewayError::bad_request(
                    "community_groups must be a JSON array of {kind: qq|telegram|other, name, url}; \
                     <=20 items, http(s) urls only",
                )
                .with_code("invalid_community_groups")
            })?;
        db::settings::set(&app.pool, db::settings::KEY_COMMUNITY_GROUPS, &normalized).await?;
    }
    // WO-162 令⑤:公共页脚四键(信任边界校验;非法即 400 fail-closed)
    if let Some(enabled) = body.footer_enabled {
        db::settings::set(
            &app.pool,
            db::settings::KEY_FOOTER_ENABLED,
            db::settings::canonical_bool(enabled),
        )
        .await?;
    }
    if let Some(tagline) = &body.footer_tagline {
        if tagline.chars().count() > 500 || tagline.chars().any(char::is_control) {
            return Err(GatewayError::bad_request(
                "footer_tagline must be at most 500 characters without control chars",
            )
            .with_code("invalid_footer_tagline"));
        }
        db::settings::set(&app.pool, db::settings::KEY_FOOTER_TAGLINE, tagline.trim()).await?;
    }
    if let Some(links) = &body.footer_links {
        let normalized =
            db::settings::normalize_footer_links(&links.to_string()).map_err(|_| {
                GatewayError::bad_request(
                    "footer_links must be a JSON array of {title, links:[{label,url}]}; \
                 <=6 groups x <=8 links; urls are http(s) or /relative",
                )
                .with_code("invalid_footer_links")
            })?;
        db::settings::set(&app.pool, db::settings::KEY_FOOTER_LINKS, &normalized).await?;
    }
    if let Some(legal) = &body.footer_legal {
        if legal.chars().count() > 500 || legal.chars().any(char::is_control) {
            return Err(GatewayError::bad_request(
                "footer_legal must be at most 500 characters without control chars",
            )
            .with_code("invalid_footer_legal"));
        }
        db::settings::set(&app.pool, db::settings::KEY_FOOTER_LEGAL, legal.trim()).await?;
    }
    if let Some(note) = &body.redeem_code_note {
        if !db::settings::is_valid_redeem_code_note(note) {
            return Err(GatewayError::bad_request(
                "redeem_code_note must be empty or at most 500 characters without control chars",
            )
            .with_code("invalid_redeem_code_note"));
        }
        db::settings::set(&app.pool, db::settings::KEY_REDEEM_CODE_NOTE, note).await?;
    }
    if let Some(v) = body.oauth_unbind_enabled {
        db::settings::set(
            &app.pool,
            db::settings::KEY_OAUTH_UNBIND_ENABLED,
            db::settings::canonical_bool(v),
        )
        .await?;
    }
    // PORTAL_V3 D10:密钥前缀(仅影响此后生成的密钥;形态校验 400 invalid_api_key_prefix)
    if let Some(prefix) = body.api_key_prefix.as_deref() {
        if !db::settings::is_valid_api_key_prefix(prefix) {
            return Err(GatewayError::bad_request(
                "api_key_prefix must be 1-8 chars: lowercase letter first, then lowercase letters or digits",
            )
            .with_code("invalid_api_key_prefix"));
        }
        db::settings::set(&app.pool, db::settings::KEY_API_KEY_PREFIX, prefix).await?;
    }
    // UNBIOCTIUM 批5 令⑦:模型数据同步器两轨自动同步开关(布尔,写规范形态)
    if let Some(v) = body.price_auto_sync_enabled {
        db::settings::set(
            &app.pool,
            db::settings::KEY_PRICE_AUTO_SYNC_ENABLED,
            db::settings::canonical_bool(v),
        )
        .await?;
    }
    if let Some(v) = body.catalog_auto_sync_enabled {
        db::settings::set(
            &app.pool,
            db::settings::KEY_CATALOG_AUTO_SYNC_ENABLED,
            db::settings::canonical_bool(v),
        )
        .await?;
    }
    // CRAFT_V1 D11:品牌名(trim 后 1..=32 可见字符;400 invalid_brand_name)
    if let Some(name) = &body.brand_name {
        if !db::settings::is_valid_brand_name(name) {
            return Err(GatewayError::bad_request(
                "brand_name must be 1-32 visible characters (no control characters)",
            )
            .with_code("invalid_brand_name"));
        }
        db::settings::set(&app.pool, db::settings::KEY_BRAND_NAME, name.trim()).await?;
    }
    // IRIDIUM_V1 D5(业主要求⑤):品牌色 —— 入参校验在信任边界(形状恒定 `#RRGGBB`,
    // 前端亮度派生与暗档提生才有一致的输入);空串 = 清除覆写回到 CSS 出厂色。
    if let Some(color) = &body.brand_color {
        if !db::settings::is_valid_brand_color(color) {
            return Err(GatewayError::bad_request(
                "brand_color must be empty (use built-in default) or #RRGGBB",
            )
            .with_code("invalid_brand_color"));
        }
        let normalized = color.trim().to_lowercase();
        db::settings::set(&app.pool, db::settings::KEY_BRAND_COLOR, &normalized).await?;
    }
    // SAMARIUM_V1 D6:逐协议启停(注册表闭集校验;未注册 wire 名忽略)
    if let Some(map) = &body.protocols {
        let registered: Vec<String> = app
            .protocol_catalog
            .protocol_specs()
            .into_iter()
            .map(|(w, _, _)| w)
            .collect();
        for (wire, on) in map {
            if registered.iter().any(|k| k == wire) {
                db::settings::set(
                    &app.pool,
                    &format!("protocol_enabled_{wire}"),
                    db::settings::canonical_bool(*on),
                )
                .await?;
            }
        }
    }
    // CALIBER_V1 D7:协议转换开关(布尔,写规范形态)
    if let Some(v) = body.protocol_conversion_enabled {
        db::settings::set(
            &app.pool,
            db::settings::KEY_PROTOCOL_CONVERSION_ENABLED,
            db::settings::canonical_bool(v),
        )
        .await?;
    }
    // WO-141 令⑤:响应压缩开关(布尔;进程内缓存同步翻转,下一次请求即生效)
    if let Some(v) = body.response_compression_enabled {
        db::settings::set(
            &app.pool,
            db::settings::KEY_RESPONSE_COMPRESSION_ENABLED,
            db::settings::canonical_bool(v),
        )
        .await?;
        db::settings::set_response_compression_cached(v);
    }
    // FENCE_V2:安全围栏四键(布尔;写规范形态,下一次请求经网关快照生效)
    for (value, key) in [
        (
            body.security_fence_enabled,
            db::settings::KEY_SECURITY_FENCE_ENABLED,
        ),
        (
            body.security_fence_malware,
            db::settings::KEY_SECURITY_FENCE_MALWARE,
        ),
        (
            body.security_fence_fraud_abuse,
            db::settings::KEY_SECURITY_FENCE_FRAUD_ABUSE,
        ),
        (
            body.security_fence_prohibited_material,
            db::settings::KEY_SECURITY_FENCE_PROHIBITED_MATERIAL,
        ),
    ] {
        if let Some(v) = value {
            db::settings::set(&app.pool, key, db::settings::canonical_bool(v)).await?;
        }
    }
    // UNBITRIUM_V1 D4(业主令⑪):200-空回复重撮合开关(布尔,写规范形态)
    if let Some(v) = body.rematch_on_empty {
        db::settings::set(
            &app.pool,
            db::settings::KEY_REMATCH_ON_EMPTY,
            db::settings::canonical_bool(v),
        )
        .await?;
    }
    // ZIRCONIUM_V1 D2:开放调用分布分析总闸(布尔,写规范形态;关 ⇒
    // /v1/analytics/* 403 analytics_disabled)
    if let Some(v) = body.usage_analytics_public {
        db::settings::set(
            &app.pool,
            db::settings::KEY_USAGE_ANALYTICS_PUBLIC,
            db::settings::canonical_bool(v),
        )
        .await?;
    }
    // URANIUM_V1 D3(业主第九十一次令⑤):充/提入口启停(布尔,写规范形态)
    if let Some(v) = body.topup_enabled {
        db::settings::set(
            &app.pool,
            db::settings::KEY_TOPUP_ENABLED,
            db::settings::canonical_bool(v),
        )
        .await?;
    }
    if let Some(v) = body.withdraw_enabled {
        db::settings::set(
            &app.pool,
            db::settings::KEY_WITHDRAW_ENABLED,
            db::settings::canonical_bool(v),
        )
        .await?;
    }
    if let Some(v) = body.wallet_hold_enabled {
        db::settings::set(
            &app.pool,
            db::settings::KEY_WALLET_HOLD_ENABLED,
            db::settings::canonical_bool(v),
        )
        .await?;
    }
    if let Some(v) = body.wallet_hold_ttl_secs {
        db::settings::check_numeric_bound(db::settings::KEY_WALLET_HOLD_TTL_SECS, v)
            .map_err(|msg| GatewayError::bad_request(&msg).with_code("invalid_rate_limit"))?;
        db::settings::set(
            &app.pool,
            db::settings::KEY_WALLET_HOLD_TTL_SECS,
            &v.to_string(),
        )
        .await?;
    }
    // UNTRIHEXIUM_V1(134次令⑪):调用资金冻结启停 + TTL(布尔写规范形态;
    // TTL 域 = GATEWAY_NUMERIC_BOUNDS 单源,越界 400 同族)
    // SAMARIUM_V1(V-SM-19):收银台 SSRF 守卫豁免(布尔,写规范形态)
    if let Some(v) = body.payment_checkout_guard_bypassed {
        db::settings::set(
            &app.pool,
            db::settings::KEY_PAYMENT_CHECKOUT_GUARD_BYPASSED,
            db::settings::canonical_bool(v),
        )
        .await?;
    }
    // CADMIUM_V1 R8:上游身份回显开关(写规范形态,与协议转换开关同规)
    if let Some(v) = body.expose_upstream_model {
        db::settings::set(
            &app.pool,
            db::settings::KEY_EXPOSE_UPSTREAM_MODEL,
            db::settings::canonical_bool(v),
        )
        .await?;
    }
    // 冷却增长形态(linear|exponential;未知值 fail-closed)
    if let Some(growth) = body.resilience_backoff_growth.as_deref() {
        let normalized = growth.trim().to_ascii_lowercase();
        if normalized != "linear" && normalized != "exponential" {
            return Err(GatewayError::bad_request(
                "resilience_backoff_growth must be 'linear' or 'exponential'",
            )
            .with_code("invalid_rate_limit"));
        }
        db::settings::set(
            &app.pool,
            db::settings::KEY_RESILIENCE_BACKOFF_GROWTH,
            &normalized,
        )
        .await?;
    }
    // 安全节流键(SUMMIT_V1 D1:推理限额两键已退役;负值/超保险丝
    // 400 invalid_rate_limit)
    for (key, value) in [
        // HARMONY_V1 D9:auth 面 per-IP 节流(0 = 不限;同一保险丝上限)
        (
            db::settings::KEY_AUTH_RATE_LIMIT_RPM,
            body.auth_rate_limit_rpm,
        ),
        // POLONIUM_V1 D8e(令⑥):预扣估算三键(域校验 + 写库)随预扣制退役
        // SILICON_V1 D7:账户级登录防爆破三键(0 = 关闭该闸)
        (
            db::settings::KEY_LOGIN_THROTTLE_MAX_FAILS,
            body.login_throttle_max_fails,
        ),
        (
            db::settings::KEY_LOGIN_THROTTLE_MAX_DELAY_SECS,
            body.login_throttle_max_delay_secs,
        ),
        (
            db::settings::KEY_LOGIN_THROTTLE_BASE_DELAY_SECS,
            body.login_throttle_base_delay_secs,
        ),
        // CADMIUM_V1 R5:冷却时长(登记表 = GATEWAY_NUMERIC_BOUNDS 单源)
        (db::settings::KEY_LEG_COOLDOWN_SECS, body.leg_cooldown_secs),
        // PRASEODYMIUM_V1 D3(ADR-P2):弹性参数键组(登记表单源;改完即生效)
        (
            db::settings::KEY_RESILIENCE_BACKOFF_MULTIPLIER_PERMILLE,
            body.resilience_backoff_multiplier_permille,
        ),
        (
            db::settings::KEY_RESILIENCE_BACKOFF_CAP_SECS,
            body.resilience_backoff_cap_secs,
        ),
        (
            db::settings::KEY_RESILIENCE_MAX_COOLDOWNS,
            body.resilience_max_cooldowns,
        ),
        (
            db::settings::KEY_RESILIENCE_FAILURE_THRESHOLD,
            body.resilience_failure_threshold,
        ),
        (
            db::settings::KEY_RESILIENCE_HALF_OPEN_PROBES,
            body.resilience_half_open_probes,
        ),
        // FERRUM_V1(INV-2 补面):错误率熔断三键(登记表单源;改完即生效)
        (
            db::settings::KEY_RESILIENCE_ERROR_RATE_WINDOW_SECS,
            body.resilience_error_rate_window_secs,
        ),
        (
            db::settings::KEY_RESILIENCE_ERROR_RATE_MIN_SAMPLES,
            body.resilience_error_rate_min_samples,
        ),
        (
            db::settings::KEY_RESILIENCE_ERROR_RATE_THRESHOLD_PERMILLE,
            body.resilience_error_rate_threshold_permille,
        ),
        // PRASEODYMIUM_V1 D4(ADR-P5):重试预算栈
        (
            db::settings::KEY_RETRY_SAME_LEG_MAX,
            body.retry_same_leg_max,
        ),
        (
            db::settings::KEY_RETRY_TOTAL_TIME_BUDGET_MS,
            body.retry_total_time_budget_ms,
        ),
        // UNBITRIUM_V1 D4(业主令⑦):重撮合次数上限
        (
            db::settings::KEY_REMATCH_MAX_ATTEMPTS,
            body.rematch_max_attempts,
        ),
        // PRASEODYMIUM_V1 D6(ADR-P3):归因规则表启用位(0 = 通用分类器接管)
        (
            db::settings::KEY_ATTRIBUTION_RULES_ENABLED,
            body.attribution_rules_enabled,
        ),
        // UNQUADPENTIUM_V1 令⑤:估算用量计费开关(缺省开)
        (
            db::settings::KEY_BILLING_BILL_ESTIMATED_USAGE,
            body.billing_bill_estimated_usage,
        ),
        // PRASEODYMIUM_V1 D7(ADR-P6):决策链采样率(千分)
        (
            db::settings::KEY_DECISION_SAMPLE_RATE_PERMILLE,
            body.decision_sample_rate_permille,
        ),
        // YTTRIUM_V1 D1.1:尝试上限(登记表 = GATEWAY_NUMERIC_BOUNDS 单源)
        (
            db::settings::KEY_UPSTREAM_ATTEMPT_CAP,
            body.upstream_attempt_cap,
        ),
        // BISMUTH_V1:支付域数值键(单 TTL/充值界/出站超时,同尺登记表)
        (
            db::settings::KEY_PAYMENT_ORDER_TTL_SECS,
            body.payment_order_ttl_secs,
        ),
        (
            db::settings::KEY_PAYMENT_MAX_PENDING_ORDERS,
            body.payment_max_pending_orders,
        ),
        (
            db::settings::KEY_PAYMENT_CREATE_RPM,
            body.payment_create_rpm,
        ),
        (
            db::settings::KEY_PAYMENT_NOTIFY_RPM,
            body.payment_notify_rpm,
        ),
        (
            db::settings::KEY_PAYMENT_DAILY_LIMIT_USD,
            body.payment_daily_limit_usd,
        ),
        (
            db::settings::KEY_PAYMENT_TOPUP_MIN_USD,
            body.payment_topup_min_usd,
        ),
        (
            db::settings::KEY_PAYMENT_TOPUP_MAX_USD,
            body.payment_topup_max_usd,
        ),
        (
            db::settings::KEY_PAYMENT_REQUEST_TIMEOUT_SECS,
            body.payment_request_timeout_secs,
        ),
        (
            db::settings::KEY_PAYMENT_CNY_PER_USD_MICROS,
            body.payment_cny_per_usd_micros,
        ),
    ] {
        if let Some(v) = value {
            // HORIZON_V1 D5:域校验改走数值登记表(reader 钳制域 = PUT 合法域 =
            // 前端下发域,三处单源;旧 `RATE_LIMIT_VALUE_MAX` 保险丝与 reader
            // 上限不一致,曾允许 PUT 收下 5000 而读取钳到 600 = 「已保存但值不对」)
            db::settings::check_numeric_bound(key, v)
                .map_err(|msg| GatewayError::bad_request(&msg).with_code("invalid_rate_limit"))?;
            db::settings::set(&app.pool, key, &v.to_string()).await?;
        }
    }
    // APOGEE_V1 D6.2:上游超时键(逐键域校验,越界 400 invalid_timeout_setting;
    // request/list/stream_idle 每请求或每流建立读库即时生效,connect 启动生效档)
    // APOGEE_V1 D6.1:写中「启动生效档」键(connect / body_limit_*)→ 响应附
    // `restart_required`(装配期静态件,诚实登记不假装热更)
    let mut restart_required = false;
    for (key, value) in [
        (
            db::settings::KEY_UPSTREAM_REQUEST_TIMEOUT_SECS,
            body.upstream_request_timeout_secs,
        ),
        (
            db::settings::KEY_UPSTREAM_LIST_TIMEOUT_SECS,
            body.upstream_list_timeout_secs,
        ),
        (
            db::settings::KEY_STREAM_IDLE_TIMEOUT_SECS,
            body.stream_idle_timeout_secs,
        ),
        (
            db::settings::KEY_UPSTREAM_CONNECT_TIMEOUT_SECS,
            body.upstream_connect_timeout_secs,
        ),
    ] {
        if let Some(v) = value {
            db::settings::check_numeric_bound(key, v).map_err(|msg| {
                GatewayError::bad_request(&msg).with_code("invalid_timeout_setting")
            })?;
        }
    }
    // 第二遍:全部合法后统一落库(先校验后写入 —— 任一越界则整请求零副作用)
    for (key, value) in [
        (
            db::settings::KEY_UPSTREAM_REQUEST_TIMEOUT_SECS,
            body.upstream_request_timeout_secs,
        ),
        (
            db::settings::KEY_UPSTREAM_LIST_TIMEOUT_SECS,
            body.upstream_list_timeout_secs,
        ),
        (
            db::settings::KEY_STREAM_IDLE_TIMEOUT_SECS,
            body.stream_idle_timeout_secs,
        ),
        (
            db::settings::KEY_UPSTREAM_CONNECT_TIMEOUT_SECS,
            body.upstream_connect_timeout_secs,
        ),
    ] {
        if let Some(v) = value {
            db::settings::set(&app.pool, key, &v.to_string()).await?;
            if db::settings::RESTART_REQUIRED_KEYS.contains(&key) {
                restart_required = true;
            }
        }
    }
    // APOGEE_V1 D6.1:容量 / 查询 / 计划域键(逐键域校验 = 数值登记表单源,
    // 越界 400 `invalid_setting_range`;body_limit_* 为启动生效档 → 响应附
    // `restart_required`;其余键每请求读库即时生效)
    for (key, value) in [
        (
            db::settings::KEY_BODY_LIMIT_MB_GATEWAY,
            body.body_limit_mb_gateway,
        ),
        (db::settings::KEY_BODY_LIMIT_MB_API, body.body_limit_mb_api),
        (db::settings::KEY_BATCH_LIMIT, body.batch_limit),
        (db::settings::KEY_PAGE_SIZE_MAX, body.page_size_max),
        (
            db::settings::KEY_GROUP_SUMMARY_LIMIT,
            body.group_summary_limit,
        ),
        (db::settings::KEY_BY_MODEL_LIMIT, body.by_model_limit),
        (
            db::settings::KEY_USAGE_MAX_RANGE_DAYS,
            body.usage_max_range_days,
        ),
        // HYDRARGYUM_V1 D4(令① / L-12/L-16):读侧容量硬顶三键(域校验与落库同两遍律)
        (
            db::settings::KEY_ANALYTICS_HOUR_MAX_WINDOW_SECS,
            body.analytics_hour_max_window_secs,
        ),
        (
            db::settings::KEY_CATALOG_WINDOW_HOURS,
            body.catalog_window_hours,
        ),
        (db::settings::KEY_INGRESS_LINES_MAX, body.ingress_lines_max),
        // IODINE_V1 D1(令①):域校验与落库同两遍律
        (
            db::settings::KEY_UPTIME_WINDOW_DAYS,
            body.uptime_window_days,
        ),
        (
            db::settings::KEY_CAPACITY_QUEUE_WAIT_MS,
            body.capacity_queue_wait_ms,
        ),
        (
            db::settings::KEY_CAPACITY_QUEUE_MAX_WAITERS,
            body.capacity_queue_max_waiters,
        ),
        (
            db::settings::KEY_CAPACITY_BUSY_TTL_SECS,
            body.capacity_busy_ttl_secs,
        ),
        // UNBIOCTIUM 批5 令⑦:两轨自动同步间隔(域校验与落库同两遍律)
        (
            db::settings::KEY_PRICE_SYNC_INTERVAL_HOURS,
            body.price_sync_interval_hours,
        ),
        (
            db::settings::KEY_CATALOG_SYNC_INTERVAL_HOURS,
            body.catalog_sync_interval_hours,
        ),
        // T7(2026-12-15 令⑦):归档阈值七键(域校验与落库同两遍律)
        (
            db::settings::KEY_ARCHIVE_CALL_LOGS_ROWS,
            body.archive_call_logs_rows,
        ),
        (
            db::settings::KEY_ARCHIVE_WALLET_TX_ROWS,
            body.archive_wallet_tx_rows,
        ),
        (
            db::settings::KEY_ARCHIVE_QUOTA_USAGE_ROWS,
            body.archive_quota_usage_rows,
        ),
        (
            db::settings::KEY_ARCHIVE_LOW_WATER_PCT,
            body.archive_low_water_pct,
        ),
        (
            db::settings::KEY_ARCHIVE_BATCH_ROWS,
            body.archive_batch_rows,
        ),
    ] {
        if let Some(v) = value {
            db::settings::check_numeric_bound(key, v).map_err(|msg| {
                GatewayError::bad_request(&msg).with_code("invalid_setting_range")
            })?;
        }
    }
    // 第二遍:全部合法后统一落库(先校验后写入 —— 任一越界则整请求零副作用)
    for (key, value) in [
        (
            db::settings::KEY_BODY_LIMIT_MB_GATEWAY,
            body.body_limit_mb_gateway,
        ),
        (db::settings::KEY_BODY_LIMIT_MB_API, body.body_limit_mb_api),
        (db::settings::KEY_BATCH_LIMIT, body.batch_limit),
        (db::settings::KEY_PAGE_SIZE_MAX, body.page_size_max),
        (
            db::settings::KEY_GROUP_SUMMARY_LIMIT,
            body.group_summary_limit,
        ),
        (db::settings::KEY_BY_MODEL_LIMIT, body.by_model_limit),
        (
            db::settings::KEY_USAGE_MAX_RANGE_DAYS,
            body.usage_max_range_days,
        ),
        // HYDRARGYUM_V1 D4(令① / L-12/L-16):读侧容量硬顶三键(域校验与落库同两遍律)
        (
            db::settings::KEY_ANALYTICS_HOUR_MAX_WINDOW_SECS,
            body.analytics_hour_max_window_secs,
        ),
        (
            db::settings::KEY_CATALOG_WINDOW_HOURS,
            body.catalog_window_hours,
        ),
        (db::settings::KEY_INGRESS_LINES_MAX, body.ingress_lines_max),
        // IODINE_V1 D1(令①):域校验与落库同两遍律
        (
            db::settings::KEY_UPTIME_WINDOW_DAYS,
            body.uptime_window_days,
        ),
        (
            db::settings::KEY_CAPACITY_QUEUE_WAIT_MS,
            body.capacity_queue_wait_ms,
        ),
        (
            db::settings::KEY_CAPACITY_QUEUE_MAX_WAITERS,
            body.capacity_queue_max_waiters,
        ),
        (
            db::settings::KEY_CAPACITY_BUSY_TTL_SECS,
            body.capacity_busy_ttl_secs,
        ),
        // UNBIOCTIUM 批5 令⑦:两轨自动同步间隔(域校验与落库同两遍律)
        (
            db::settings::KEY_PRICE_SYNC_INTERVAL_HOURS,
            body.price_sync_interval_hours,
        ),
        (
            db::settings::KEY_CATALOG_SYNC_INTERVAL_HOURS,
            body.catalog_sync_interval_hours,
        ),
        // T7(2026-12-15 令⑦):归档阈值七键
        (
            db::settings::KEY_ARCHIVE_CALL_LOGS_ROWS,
            body.archive_call_logs_rows,
        ),
        (
            db::settings::KEY_ARCHIVE_WALLET_TX_ROWS,
            body.archive_wallet_tx_rows,
        ),
        (
            db::settings::KEY_ARCHIVE_QUOTA_USAGE_ROWS,
            body.archive_quota_usage_rows,
        ),
        (
            db::settings::KEY_ARCHIVE_LOW_WATER_PCT,
            body.archive_low_water_pct,
        ),
        (
            db::settings::KEY_ARCHIVE_BATCH_ROWS,
            body.archive_batch_rows,
        ),
    ] {
        if let Some(v) = value {
            db::settings::set(&app.pool, key, &v.to_string()).await?;
            if db::settings::RESTART_REQUIRED_KEYS.contains(&key) {
                restart_required = true;
            }
        }
    }
    // APOGEE_V1 D6.3-G4 + FORGE_V1 D10:OAuth state TTL
    // (HORIZON_V1 D5:域校验改走数值登记表;先校验后落库 —— 任一越界整请求零副作用;
    //  RHODIUM_V1 D11:账号年龄两键已按平台化,不在此列)
    let oauth_numeric = [(
        hermes_router_account::settings::KEY_OAUTH_STATE_TTL_SECS,
        body.oauth_state_ttl_secs,
    )];
    for (key, value) in oauth_numeric {
        if let Some(v) = value {
            db::settings::check_numeric_bound(key, v).map_err(|msg| {
                GatewayError::bad_request(&msg).with_code("invalid_setting_range")
            })?;
        }
    }
    for (key, value) in oauth_numeric {
        if let Some(v) = value {
            db::settings::set(&app.pool, key, &v.to_string()).await?;
        }
    }
    // APOGEE_V1 D4.3:JWT 会话 TTL(域校验 = 数值登记表单源;越界 400
    // invalid_jwt_ttl;写后新签发即生效,无需重启)
    for (key, value) in [
        (
            db::settings::KEY_JWT_ACCESS_TTL_SECS,
            body.jwt_access_ttl_secs,
        ),
        (
            db::settings::KEY_JWT_REFRESH_TTL_SECS,
            body.jwt_refresh_ttl_secs,
        ),
    ] {
        if let Some(v) = value {
            db::settings::check_numeric_bound(key, v)
                .map_err(|msg| GatewayError::bad_request(&msg).with_code("invalid_jwt_ttl"))?;
            db::settings::set(&app.pool, key, &v.to_string()).await?;
        }
    }
    // VANTAGE_V1 D10:VERTEX 期「目录开放单开关」写路径退役 —— `/v1/models`
    // 不再有访问配置位,可见集恒为订阅计划所含模型(不变量 V16)。
    // APOGEE_V1 D5(D-3):受信代理 CIDR —— 逐条严格校验(任一非法 400
    // `invalid_trusted_proxy_cidr`,先校验后落库),成功写入后枢纽热换页
    // (`HttpAuth::rebuild_trusted`;iam 投影共享同一持位,即时全网生效)。
    if let Some(raw) = body.trusted_proxy_cidrs.as_deref() {
        let cidrs = db::settings::parse_trusted_proxy_list(raw).map_err(|bad| {
            GatewayError::bad_request(&format!(
                "trusted_proxy_cidrs contains an invalid CIDR entry: `{bad}`"
            ))
            .with_code("invalid_trusted_proxy_cidr")
        })?;
        db::settings::set(&app.pool, db::settings::KEY_TRUSTED_PROXY_CIDRS, raw.trim()).await?;
        app.auth.rebuild_trusted(cidrs);
    }
    // ZENITH_V1 D5:验证码策略(合并当前值做整域校验,任一越界 400;仅写显式提供项)
    {
        let cur = hermes_router_account::settings::verification_policy(&app.pool).await?;
        let cand = (
            body.verification_code_length.unwrap_or(cur.code_length),
            body.verification_code_ttl_secs.unwrap_or(cur.ttl_secs),
            body.verification_resend_interval_secs
                .unwrap_or(cur.resend_interval_secs),
            body.verification_daily_limit.unwrap_or(cur.daily_limit),
            body.verification_max_attempts.unwrap_or(cur.max_attempts),
        );
        hermes_router_account::settings::VerificationPolicy::check_bounds(
            cand.0, cand.1, cand.2, cand.3, cand.4,
        )
        .map_err(|_| {
            GatewayError::bad_request(
                "verification policy out of range: code_length 4..=10, ttl 60..=86400, \
                 resend_interval 10..=3600, daily_limit 1..=100, max_attempts 3..=10",
            )
            .with_code("invalid_verification_setting")
        })?;
        for (key, value) in [
            (
                hermes_router_account::settings::KEY_VERIFICATION_CODE_LENGTH,
                body.verification_code_length.map(|v| v as i64),
            ),
            (
                hermes_router_account::settings::KEY_VERIFICATION_CODE_TTL_SECS,
                body.verification_code_ttl_secs,
            ),
            (
                hermes_router_account::settings::KEY_VERIFICATION_RESEND_INTERVAL_SECS,
                body.verification_resend_interval_secs,
            ),
            (
                hermes_router_account::settings::KEY_VERIFICATION_DAILY_LIMIT,
                body.verification_daily_limit,
            ),
            (
                hermes_router_account::settings::KEY_VERIFICATION_MAX_ATTEMPTS,
                body.verification_max_attempts,
            ),
        ] {
            if let Some(v) = value {
                db::settings::set(&app.pool, key, &v.to_string()).await?;
            }
        }
    }
    // MERIDIAN_V1 D8:邮箱准入(策略档位闭集校验;列表原样存储,读取时归一)
    if let Some(policy) = &body.email_domain_policy {
        if hermes_router_account::email_policy::EmailPolicyMode::parse(policy).is_none() {
            return Err(GatewayError::bad_request(
                "email_domain_policy must be one of off, whitelist, blacklist",
            )
            .with_code("invalid_email_domain_policy"));
        }
        db::settings::set(
            &app.pool,
            hermes_router_account::settings::KEY_EMAIL_DOMAIN_POLICY,
            policy.trim(),
        )
        .await?;
    }
    for (key, value) in [
        (
            hermes_router_account::settings::KEY_EMAIL_DOMAIN_WHITELIST,
            &body.email_domain_whitelist,
        ),
        (
            hermes_router_account::settings::KEY_EMAIL_DOMAIN_BLACKLIST,
            &body.email_domain_blacklist,
        ),
    ] {
        if let Some(list) = value {
            db::settings::set(&app.pool, key, list.trim()).await?;
        }
    }
    if let Some(v) = body.email_block_disposable {
        db::settings::set(
            &app.pool,
            hermes_router_account::settings::KEY_EMAIL_BLOCK_DISPOSABLE,
            db::settings::canonical_bool(v),
        )
        .await?;
    }
    if let Some(v) = body.email_reject_aliases {
        db::settings::set(
            &app.pool,
            hermes_router_account::settings::KEY_EMAIL_REJECT_ALIASES,
            db::settings::canonical_bool(v),
        )
        .await?;
    }
    // GRANITE_V1 D12:身份策略九键(边界校验单源 = policy::check_bounds)
    //
    // PLUMBUM_V1 D4(第七十一次业主令⑫ / 审计 PB-64):**校验对象 = 提交后的物化状态**。
    // 旧形态只在「min ∧ max 同请求」时做跨键校验,单值分支分别调
    // `check_bounds(min, 64)` / `check_bounds(1, max)` —— 两者都看不到库内对侧值,
    // 于是两次**各自合法**的写入(min=12 然后 max=9)即可把库写成 `max < min`,
    // 读侧 fail-closed 随即把 `/public/config`(匿名面)与身份面全线打成 500。
    // 现:先把补丁与库内现值**合并**,再对合并结果做整体域校验(含 `min ≤ max`)。
    {
        let cur_min = current_i64(
            &app.pool,
            hermes_router_account::settings::KEY_USERNAME_MIN_LENGTH,
        )
        .await;
        let cur_max = current_i64(
            &app.pool,
            hermes_router_account::settings::KEY_USERNAME_MAX_LENGTH,
        )
        .await;
        let merged_min = body.username_min_length.map(|v| v as i64).or(cur_min);
        let merged_max = body.username_max_length.map(|v| v as i64).or(cur_max);
        if let (Some(min), Some(max)) = (merged_min, merged_max) {
            hermes_router_account::validation::UsernamePolicy::check_bounds(
                min.max(0) as usize,
                max.max(0) as usize,
            )
            .map_err(|_| {
                GatewayError::bad_request("invalid username length bounds")
                    .with_code("invalid_username_policy")
            })?;
        }
    }
    if let Some(min) = body.username_min_length {
        hermes_router_account::validation::UsernamePolicy::check_bounds(min, 64).map_err(|_| {
            GatewayError::bad_request("invalid username length bounds")
                .with_code("invalid_username_policy")
        })?;
    }
    if let Some(max) = body.username_max_length {
        hermes_router_account::validation::UsernamePolicy::check_bounds(1, max).map_err(|_| {
            GatewayError::bad_request("invalid username length bounds")
                .with_code("invalid_username_policy")
        })?;
    }
    {
        let cur_min = current_i64(
            &app.pool,
            hermes_router_account::settings::KEY_PASSWORD_MIN_LENGTH,
        )
        .await;
        let cur_max = current_i64(
            &app.pool,
            hermes_router_account::settings::KEY_PASSWORD_MAX_LENGTH,
        )
        .await;
        let merged_min = body.password_min_length.map(|v| v as i64).or(cur_min);
        let merged_max = body.password_max_length.map(|v| v as i64).or(cur_max);
        if let (Some(min), Some(max)) = (merged_min, merged_max) {
            hermes_router_account::validation::PasswordPolicy::check_bounds(
                min.max(0) as usize,
                max.max(0) as usize,
            )
            .map_err(|_| {
                GatewayError::bad_request("invalid password length bounds")
                    .with_code("invalid_password_policy")
            })?;
        }
    }
    if let Some(min) = body.password_min_length {
        hermes_router_account::validation::PasswordPolicy::check_bounds(min, 256).map_err(
            |_| {
                GatewayError::bad_request("invalid password length bounds")
                    .with_code("invalid_password_policy")
            },
        )?;
    }
    if let Some(max) = body.password_max_length {
        hermes_router_account::validation::PasswordPolicy::check_bounds(6, max).map_err(|_| {
            GatewayError::bad_request("invalid password length bounds")
                .with_code("invalid_password_policy")
        })?;
    }
    if let Some(charset) = body.username_charset.as_deref() {
        if hermes_router_account::validation::UsernameCharset::parse(charset).is_none() {
            return Err(GatewayError::bad_request(
                "username_charset must be alnum, alnum_underscore or free",
            )
            .with_code("invalid_username_policy"));
        }
    }
    for (key, value, name) in [
        (
            hermes_router_account::settings::KEY_USERNAME_MIN_LENGTH,
            body.username_min_length,
            "username_min_length",
        ),
        (
            hermes_router_account::settings::KEY_USERNAME_MAX_LENGTH,
            body.username_max_length,
            "username_max_length",
        ),
        (
            hermes_router_account::settings::KEY_PASSWORD_MIN_LENGTH,
            body.password_min_length,
            "password_min_length",
        ),
        (
            hermes_router_account::settings::KEY_PASSWORD_MAX_LENGTH,
            body.password_max_length,
            "password_max_length",
        ),
    ] {
        if let Some(v) = value {
            db::settings::set(&app.pool, key, &v.to_string()).await?;
            let _ = name;
        }
    }
    if let Some(charset) = body.username_charset.as_deref() {
        db::settings::set(
            &app.pool,
            hermes_router_account::settings::KEY_USERNAME_CHARSET,
            charset.trim(),
        )
        .await?;
    }
    for (key, value) in [
        (
            hermes_router_account::settings::KEY_PASSWORD_REQUIRE_UPPER,
            body.password_require_upper,
        ),
        (
            hermes_router_account::settings::KEY_PASSWORD_REQUIRE_LOWER,
            body.password_require_lower,
        ),
        (
            hermes_router_account::settings::KEY_PASSWORD_REQUIRE_DIGIT,
            body.password_require_digit,
        ),
        (
            hermes_router_account::settings::KEY_PASSWORD_REQUIRE_SYMBOL,
            body.password_require_symbol,
        ),
    ] {
        if let Some(v) = value {
            db::settings::set(&app.pool, key, db::settings::canonical_bool(v)).await?;
        }
    }
    tracing::info!(admin = true, "system settings updated");
    // IRIDIUM_V1 D4(令⑩):无缓存 —— 读路径逐请求回源,写后即生效。
    // PRASEODYMIUM_V1 D7:决策链采样率热改(千分 → 0..=1.0;写后立即生效)
    if body.decision_sample_rate_permille.is_some() {
        let permille = db::settings::decision_sample_rate_permille(&app.pool).await?;
        *app.decision_sample_rate.write() = permille as f64 / 1000.0;
    }
    // 直接回读组装(与 get_settings 同源口径),避免在非请求上下文构造 AdminContext
    let mut payload = settings_payload(&app).await?;
    // APOGEE_V1 D6.1:「启动生效档」键被写 → 明确告知须重启方生效
    // (axum DefaultBodyLimit / reqwest connect_timeout 均为装配期静态件;
    // 诚实登记,不留幽灵热更新 —— 前端设置页据本键渲染横幅)
    if restart_required {
        if let Some(obj) = payload.as_object_mut() {
            obj.insert("restart_required".into(), Value::Bool(true));
        }
    }
    // CURIUM D6(CU-13):热路径设置快照即时热交换(写后读一致性;失败保留旧快照)
    app.reload_gateway_settings().await;
    Ok(Json(payload))
}
