//! 运行时系统设置仓储(PORTAL_V1 §6.1,KV 表 `system_settings`)。
//!
//! 与编译期常量/环境变量的分工:需要管理员在运行期调整的项入此表;
//! 读路径不做进程内缓存,保证「改完立即生效」可测试。
//!
//! ATLAS_V1 D10 键所有权:身份语义键(四开关/品牌名)的键名、预置值、布尔
//! 解析唯一来源 = `hermes_router_account::settings`;本模块 re-export 以维持
//! 网关内部调用点稳定(`db::settings::email_enabled(...)` 形态不变),
//! 双实现退役。业务键(api_key_prefix/max_api_keys_per_user)归属网关。
//!
//! OBSIDIAN_V1 D5(预置默认值终态):全部键的出厂值以**数据**形态由迁移播种
//! (身份域 1009 / 网关域 038 + 既有 017/020/030/1007 播种链),身份域读取器
//! 已撤代码缺省位 ⇒ 缺行/非法值返回 [`ConfigError`](呈现层 → 500
//! `config_unavailable`)。网关域 APOGEE 容量/超时键组在读取侧做「越界回缺省」
//! 钳制:直接改库或旧版本残留值不得把进程带进非法区间,这是有意的读侧硬化,
//! 与 `clamp_page_size` 等同一契约;写入侧仍由管理端表单边界校验。

use sqlx::SqlitePool;

pub use hermes_router_account::settings::{
    auth_rate_limit_rpm,
    bool_setting,
    brand_color,
    brand_name,
    email_enabled,
    email_otp_login_enabled,
    email_verification_enabled,
    get,
    invite_enabled,
    invite_required,
    is_valid_brand_color,
    is_valid_brand_name,
    jwt_access_ttl_secs,
    jwt_refresh_ttl_secs,
    login_password_enabled,
    login_throttle_base_delay_secs,
    login_throttle_max_delay_secs,
    login_throttle_max_fails,
    oauth_signup_enabled,
    oauth_unbind_enabled,
    registration_enabled,
    split_cidr_list,
    ConfigError,
    AUTH_RATE_LIMIT_RPM_DEFAULT,
    BRAND_COLOR_SEED,
    BRAND_NAME_SEED,
    // PLATINUM_V1 D8:平台属主文案键(auth 面节流;iam 同源)—— 键定义留 account
    ERROR_AUTH_RATE_LIMIT_DEFAULT,
    JWT_ACCESS_TTL_DEFAULT,
    JWT_REFRESH_TTL_DEFAULT,
    KEY_AUTH_RATE_LIMIT_RPM,
    KEY_BRAND_COLOR,
    KEY_BRAND_NAME,
    KEY_EMAIL_ENABLED,
    KEY_EMAIL_OTP_LOGIN_ENABLED,
    KEY_EMAIL_VERIFICATION_ENABLED,
    KEY_ERROR_AUTH_RATE_LIMIT,
    KEY_INVITE_ENABLED,
    KEY_INVITE_REQUIRED,
    KEY_JWT_ACCESS_TTL_SECS,
    KEY_JWT_REFRESH_TTL_SECS,
    KEY_LOGIN_PASSWORD_ENABLED,
    KEY_LOGIN_THROTTLE_BASE_DELAY_SECS,
    KEY_LOGIN_THROTTLE_MAX_DELAY_SECS,
    KEY_LOGIN_THROTTLE_MAX_FAILS,
    KEY_OAUTH_SIGNUP_ENABLED,
    KEY_OAUTH_UNBIND_ENABLED,
    KEY_REGISTRATION_ENABLED,
    KEY_TRUSTED_PROXY_CIDRS,
};

// ─── PLATINUM_V1 D8(判例 P-8):**Business 属主键组** ────────────────────────
// 推理/兑换面业务错误文案键(8 枚)与渲染器 = 网关业务属主(auth 面节流键留平台属主,iam 消费)(键名常量、出厂默认
// 单表、fail-open 渲染单源);account::settings 自本波起只承载平台键 + KV 原语
// (PL-11 禁业务键回潮)。迁移 038/1009 播种行 = 数据,属主改判零迁移。
// FERRUM_V1(FR-28):订阅/限额/并发域退役 ⇒ 5 枚零发射文案键
// (subscription_expired / rate_limit_requests / rate_limit_tokens /
// quota_window / concurrency_exceeded)同批清算(键 + 控件 + 迁移 105 行)。
// 数值键属主注册制:平台数值域 = `account::settings::NUMERIC_BOUNDS`,
// 业务数值域 = 本模块 `GATEWAY_NUMERIC_BOUNDS`(既有两登记表合并读法不变)。

/// 错误文案默认表(OBSIDIAN D5:**唯一**缺省文案来源)。
///
/// 键 = settings 键名,值 = 出厂标准英文文案(038/1009 迁移播种同值,对账测试
/// 逐键核)。`rendered_error_message` 与网关 `effective_error_message` 均从此
/// 取默认,调用点不再传字面量。
pub const ERROR_MESSAGE_DEFAULTS: [(&str, &str); 7] = [
    (
        KEY_ERROR_MODEL_NOT_FOUND,
        "The model `{model}` does not exist or you do not have access to it.",
    ),
    (
        KEY_ERROR_MODEL_NO_ROUTE,
        "The requested model has no physical models routed; contact the administrator.",
    ),
    (
        KEY_ERROR_MODEL_INACTIVE,
        "No routable upstream: every routed physical model or its channel is inactive; an administrator must re-enable at least one candidate.",
    ),
    (
        KEY_ERROR_MODEL_WITHDRAWN,
        "The model `{model}` exists but its offering is disabled by the administrator; pick another model or retry later.",
    ),
    (
        KEY_ERROR_INSUFFICIENT_BALANCE,
        ERROR_INSUFFICIENT_BALANCE_DEFAULT,
    ),
    (
        KEY_ERROR_PROTOCOL_UNSUPPORTED,
        "no native route for protocol '{protocol}'; this model is served only via its routed upstream protocols (protocol conversion is disabled)",
    ),
    (KEY_ERROR_API_KEY_DISABLED, "API key is disabled."),
];

/// 错误文案键全集(迁移播种 + 对账测试消费)。
pub const ERROR_MESSAGE_KEYS: [&str; 7] = [
    KEY_ERROR_MODEL_NOT_FOUND,
    KEY_ERROR_MODEL_NO_ROUTE,
    KEY_ERROR_MODEL_INACTIVE,
    KEY_ERROR_MODEL_WITHDRAWN,
    KEY_ERROR_INSUFFICIENT_BALANCE,
    KEY_ERROR_PROTOCOL_UNSUPPORTED,
    KEY_ERROR_API_KEY_DISABLED,
];

/// 出厂默认文案解析 —— **登记按属主分表,解析跨属主可寻址**。
///
/// 业务 8 键住在 [`ERROR_MESSAGE_DEFAULTS`](本模块),平台键住在
/// `account::settings::PLATFORM_MESSAGE_DEFAULTS`;调用点(管理端 settings 回读、
/// 三类 429 渲染)只持有**键名**,不得知道某键归属哪张表 —— 否则每新增一个属主表
/// 就漏一处解析。PLATINUM D8 落地后 `error_auth_rate_limit` 正是这样每次写设置打两条
/// error 日志,并在管理员「恢复默认」(= 删行)时把 auth 面 429 文案降级成空串
/// (本函数是 fail-open 的唯一回落源,查不到即无文案可回落)。
pub fn error_message_default(key: &str) -> Option<&'static str> {
    ERROR_MESSAGE_DEFAULTS
        .into_iter()
        .find(|(k, _)| *k == key)
        .map(|(_, v)| v)
        .or_else(|| hermes_router_account::settings::error_message_default(key))
}

/// 单键错误文案读取 + 占位符渲染(ORION_V1 D14 机制,APOGEE D4 下沉共用面,
/// OBSIDIAN D5 收口默认值单源)。
///
/// **V20 的唯一登记豁免**:缺行/空白/DB 故障一律回落 [`error_message_default`]
/// (fail-open)。理由 = 错误文案是展示层内容,设置面故障或管理员「恢复默认」
/// (= 删键)都不得掩盖**原始错误本身**,故此处不得 fail-closed。
/// 缺省值取自本模块单表 ⇒ 调用点零字面量。
pub async fn rendered_error_message(
    pool: &SqlitePool,
    key: &'static str,
    vars: &[(&str, String)],
) -> String {
    let default = error_message_default(key).unwrap_or_else(|| {
        tracing::error!(key, "error message key has no registered default");
        ""
    });
    let raw = get(pool, key).await.ok().flatten();
    let template = raw
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(default);
    let owned: Vec<(&str, &str)> = vars.iter().map(|(k, v)| (*k, v.as_str())).collect();
    hermes_core_primitives::message_template::render_message_template(template, &owned)
}

/// 401 `api_key_disabled` 文案键(鉴权管线命中停用密钥;ORION D14 settings 化)。
pub const KEY_ERROR_API_KEY_DISABLED: &str = "error_api_key_disabled";
pub const ERROR_API_KEY_DISABLED_DEFAULT: &str = "API key is disabled.";

/// OBSIDIAN_V1 D5(自网关侧上移为单表成员;网关 `db::settings` re-export):
/// 推理面文案键(键名常量与默认文案的权威定义在本模块)。
pub const KEY_ERROR_MODEL_NOT_FOUND: &str = "error_model_not_found";
pub const ERROR_MODEL_NOT_FOUND_DEFAULT: &str =
    "The model `{model}` does not exist or you do not have access to it.";
pub const KEY_ERROR_MODEL_NO_ROUTE: &str = "error_model_no_route";
pub const ERROR_MODEL_NO_ROUTE_DEFAULT: &str =
    "The requested model has no physical models routed; contact the administrator.";
pub const KEY_ERROR_MODEL_INACTIVE: &str = "error_model_inactive";
pub const ERROR_MODEL_INACTIVE_DEFAULT: &str =
    "No routable upstream: every routed physical model or its channel is inactive; \
     an administrator must re-enable at least one candidate.";
/// CADMIUM_V1 R1(V138/V140):**Offer 下架**与**目录无此项**是两件事。
/// 旧形态把「名字不存在 / 管理员已停这个平台模型 / 无权限」三态压成一枚
/// `404 model_not_found`(单条 JOIN + `is_active=1`,见 `invoker::authorize`),
/// 于是客户端读到一句**在事实上为假**的话并持续重试(生产取证:同一被停模型
/// 3 天 3 866 次)。本键承载「存在但已下架」的稳定码 `model_withdrawn`(503)。
pub const KEY_ERROR_MODEL_WITHDRAWN: &str = "error_model_withdrawn";
pub const ERROR_MODEL_WITHDRAWN_DEFAULT: &str =
    "The model `{model}` exists but its offering is disabled by the administrator; \
     pick another model or retry later.";
/// LUTETIUM_V2 D3(令①⑨):余额不足(预授权冻结失败)的 402 文案键。
pub const KEY_ERROR_INSUFFICIENT_BALANCE: &str = "error_insufficient_balance";
pub const ERROR_INSUFFICIENT_BALANCE_DEFAULT: &str =
    "Insufficient wallet balance to cover this request; top up your balance and retry.";

pub const KEY_ERROR_PROTOCOL_UNSUPPORTED: &str = "error_protocol_unsupported";
pub const ERROR_PROTOCOL_UNSUPPORTED_DEFAULT: &str =
    "no native route for protocol '{protocol}'; this model is served only via its routed \
     upstream protocols (protocol conversion is disabled)";

/// 设置键:每用户 API 密钥上限(PORTAL_V1 D4)
pub const KEY_MAX_API_KEYS_PER_USER: &str = "max_api_keys_per_user";
/// 上限缺省值(缺行/值损坏时回退;迁移播种同值)
pub const MAX_API_KEYS_DEFAULT: i64 = 10;
/// 上限合法区间(管理端 PUT 校验同源)
pub const MAX_API_KEYS_MIN: i64 = 1;
pub const MAX_API_KEYS_MAX: i64 = 100;

// 读取原始设置值(缺行 None)—— KV 原语单源已下沉 `account::settings::get`
// (本模块经文件头 re-export 消费)。

/// 读取原始值 + updated_at(管理端 settings 载荷展示用;APOGEE V2:
/// updated_at = epoch 整数,序列化边界 TimeStamp 派生 RFC3339)。
pub async fn get_with_updated(
    pool: &SqlitePool,
    key: &str,
) -> Result<Option<(String, super::TimeStamp)>, sqlx::Error> {
    sqlx::query_as("SELECT value, updated_at FROM system_settings WHERE key = ?")
        .bind(key)
        .fetch_optional(pool)
        .await
}

/// 写入(upsert)并回写 updated_at。
pub async fn set(pool: &SqlitePool, key: &str, value: &str) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO system_settings (key, value, updated_at) VALUES (?, ?, ?) \
         ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
    )
    .bind(key)
    .bind(value)
    .bind(super::now_epoch())
    .execute(pool)
    .await?;
    Ok(())
}

// APOGEE_V1 D6.3-G1:原 `ensure_setting`(启动播种)死函数物理退役 —— 全仓零调用者,
// 播种链随 SUMMIT_V1 D1 速率键退役后不再有任何使用者(孤儿,AP13 禁回潮)。

/// 整数设置键**预置直取**(OBSIDIAN_V1 D5:无代码缺省形参):缺行 = `Missing`,
/// 解析失败或越出 `[min, max]` = `Invalid`(呈现层 → 500 `config_unavailable`)。
async fn preset_int_setting(
    pool: &SqlitePool,
    key: &'static str,
    min: i64,
    max: i64,
) -> Result<i64, ConfigError> {
    let raw = get(pool, key).await?;
    let trimmed = match raw.as_deref() {
        Some(v) => v.trim(),
        None => return Err(ConfigError::Missing(key)),
    };
    let parsed: i64 = trimmed.parse().map_err(|_| ConfigError::Invalid {
        key,
        value: trimmed.to_string(),
    })?;
    if (min..=max).contains(&parsed) {
        Ok(parsed)
    } else {
        Err(ConfigError::Invalid {
            key,
            value: trimmed.to_string(),
        })
    }
}

// ─── 速率域(SUMMIT_V1 D1 终态)────────────────────────────────────────────────
//
// 推理限额(`rate_limit_rpm`/`rate_limit_tpm` 系统默认键 + env 播种链)已整体
// 退役:业主要求①② —— 限额唯一事实源 = 订阅计划(无有效订阅回落内置默认
// 计划,见 db::plans)。本域仅存**安全节流**键(/auth 面 per-IP 防爆破、
// 兑换码防爆破),它们不是用户推理额度,保留在管理员 settings 控制内。

/// 上限保险丝(计划三轴录入与各节流键共用;防误配置超巨值导致窗口内存膨胀)
pub const RATE_LIMIT_VALUE_MAX: i64 = 10_000_000;

// ─── APOGEE_V1 D6.2:上游超时受控化(注入链;E11 硬编码清算)───────────────
//
// 非流式请求 / 目录列表 / 流空闲三键 = 每请求或每流建立读库(改完即生效,
// 零进程内缓存,同错误文案纪律);connect 超时属 reqwest Client 构造
// (`upstream_connect_timeout_secs`) = 启动生效档(仅启动读一次,文档化
// 不留幽灵热更新)。驱动层经 `OutboundPolicy` 形参接收,零硬编码。

/// 非流式上游请求挂钟上限(秒);域 10..=3600(与旧常量 600 兼容)。
pub const KEY_UPSTREAM_REQUEST_TIMEOUT_SECS: &str = "upstream_request_timeout_secs";
pub const UPSTREAM_REQUEST_TIMEOUT_DEFAULT: i64 = 600;
pub const UPSTREAM_REQUEST_TIMEOUT_MIN: i64 = 10;
pub const UPSTREAM_REQUEST_TIMEOUT_MAX: i64 = 3600;

/// 目录/列表类短请求上限(秒);域 5..=300。
pub const KEY_UPSTREAM_LIST_TIMEOUT_SECS: &str = "upstream_list_timeout_secs";
pub const UPSTREAM_LIST_TIMEOUT_DEFAULT: i64 = 30;
pub const UPSTREAM_LIST_TIMEOUT_MIN: i64 = 5;
pub const UPSTREAM_LIST_TIMEOUT_MAX: i64 = 300;

/// 流式空闲超时(秒;env 键 `HERMES_ROUTER_STREAM_IDLE_TIMEOUT_SECS` 升格,
/// 缺省 120 → 120 兼容现 config);域 10..=3600。每流建立读取。
pub const KEY_STREAM_IDLE_TIMEOUT_SECS: &str = "stream_idle_timeout_secs";
pub const STREAM_IDLE_TIMEOUT_DEFAULT: i64 = 120;
pub const STREAM_IDLE_TIMEOUT_MIN: i64 = 10;
pub const STREAM_IDLE_TIMEOUT_MAX: i64 = 3600;

/// CADMIUM_V1 R5(不变量 V144):一条候选腿失败后被**降级**的时长(秒)。
///
/// 病灶 = 全仓零失败域记忆(`grep -rn "cooldown|circuit|breaker" rust/` 命中 0,
/// `docs/ARCHITECTURE.md` 把健康检查标成「可选」且从未实现),于是饱和/坏腿
/// 每一次都被按权重优先选中(生产取证:上游回 `free tier allows 1 request
/// every 1 min` 与「All providers busy」共 8 次,全部先撞同一条腿)。
/// **0 = 关闭**(本键即 R5 的回滚位,行为逐字节回到旧判据);域 0..=3600。
/// 谁会被降级由语义类别单源决定(`drivers/trait::fault::FailureClass::cool_down`)——
/// 参数方言分歧**不**降级,免得一次客户端参数问题放大成一段时间的整体不可用。
pub const KEY_LEG_COOLDOWN_SECS: &str = "leg_cooldown_secs";
pub const LEG_COOLDOWN_DEFAULT: i64 = 60;
pub const LEG_COOLDOWN_MIN: i64 = 0;
pub const LEG_COOLDOWN_MAX: i64 = 3600;

/// 启动生效档:装配层构造 reqwest Client 的 connect 超时(秒);域 1..=120。
pub const KEY_UPSTREAM_CONNECT_TIMEOUT_SECS: &str = "upstream_connect_timeout_secs";
pub const UPSTREAM_CONNECT_TIMEOUT_DEFAULT: i64 = 10;
pub const UPSTREAM_CONNECT_TIMEOUT_MIN: i64 = 1;
pub const UPSTREAM_CONNECT_TIMEOUT_MAX: i64 = 120;

/// 带域钳制的整数读取(缺行/损坏回退缺省;越界回退缺省,防直接改库)。
async fn bounded_int_setting(
    pool: &SqlitePool,
    key: &str,
    default: i64,
    min: i64,
    max: i64,
) -> Result<i64, sqlx::Error> {
    let raw = get(pool, key).await?.unwrap_or_default();
    let v: i64 = raw.trim().parse().unwrap_or(default);
    Ok(if (min..=max).contains(&v) { v } else { default })
}

/// R5 冷却时长读取(带域钳制;损坏/越界回缺省,防直接改库)。
pub async fn leg_cooldown_secs(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    bounded_int_setting(
        pool,
        KEY_LEG_COOLDOWN_SECS,
        LEG_COOLDOWN_DEFAULT,
        LEG_COOLDOWN_MIN,
        LEG_COOLDOWN_MAX,
    )
    .await
}

/// YTTRIUM_V1 D1.1(V233):单渠道尝试序列上限(业主 Q1 拍板缺省 6;域 1..=32)。
/// `resolve_channel_attempts` 的截断闸 —— 修「凭据主序穷尽」修复引入的长尾
/// (|keys|×|endpoints| 可达 30+),上限 = 运维可调的失败转移预算。
/// 与 `leg_cooldown_secs` 同范式:每请求读库即时生效,损坏/越界回缺省。
pub const KEY_UPSTREAM_ATTEMPT_CAP: &str = "upstream_attempt_cap";
pub const UPSTREAM_ATTEMPT_CAP_DEFAULT: i64 = 6;
pub const UPSTREAM_ATTEMPT_CAP_MIN: i64 = 1;
pub const UPSTREAM_ATTEMPT_CAP_MAX: i64 = 32;

pub async fn upstream_attempt_cap(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    bounded_int_setting(
        pool,
        KEY_UPSTREAM_ATTEMPT_CAP,
        UPSTREAM_ATTEMPT_CAP_DEFAULT,
        UPSTREAM_ATTEMPT_CAP_MIN,
        UPSTREAM_ATTEMPT_CAP_MAX,
    )
    .await
}

// ─── HYDRARGYUM_V1 D1(第七十次业主令①):按量档平台安全闸三键已整体物理退役
//
// LUTETIUM_V2 D2 曾为「无订阅 / 计划外 / 超限降级」流量播种
// `按量档 RPM / TPM / 并发` 三键(出厂 60 / 200000 / 8),即
// 在订阅计划之外另立第二套平台默认限额 —— 违反本仓不变量「推理限额唯一事实源
// = 订阅计划三轴」(见 `docs/ARCHITECTURE.md` 限额计划单源终态段),且三键在
// webui 零界面可管 = 隐性限制。现网反例 = NAS 2026-10-15 的 97 条
// `error_source=platform` 429(100% `billing_tier='standard'`,出厂 TPM 窗被
// 代理型流量单分钟打穿)。按量档自此**只定档定价、不拦停**；禁回潮臂 = HG-01。

// 预扣 / hold 相关设置已随请求终态结算退役：只读余额闸仍使用代码内的
// 估算上界常量（`router::invoker::WALLET_GATE_*`）。

// ─── PRASEODYMIUM_V1 D3(ADR-P2):弹性参数键组(9 枚;HotCache 热交换)────────
//
// 病灶(G-2):退避倍率 2 / 封顶 3600 / 触发线 1 / 半开探测 1 全是 health.rs
// 常量;管理员改任何一项 = 改代码重编。本键组把弹性参数升格为 settings 事实
// (写入即时生效:reader 每请求读库或 HotCache 快照热交换),缺省 = 现状等值。
// 判定单源 = `core::routing::ResilienceParams`(本组读取函数只做「键 → 值」)。

/// 冷却地板(承 `leg_cooldown_secs` 别名,ADR-P2:两键并存期以旧键为准,
/// 新键是语义正名;0 = 关闭 = 回滚位)。域 0..=3600。
/// CURIUM CU-17:原 `KEY_RESILIENCE_COOLDOWN_FLOOR_SECS` 字符串常量**零消费**
/// (getter 委派 canonical 行)—— 死键删除,注册表只登记真实拥有的键。
pub const RESILIENCE_COOLDOWN_FLOOR_DEFAULT: i64 = LEG_COOLDOWN_DEFAULT;
pub const RESILIENCE_COOLDOWN_FLOOR_MIN: i64 = 0;
pub const RESILIENCE_COOLDOWN_FLOOR_MAX: i64 = 3600;

pub async fn resilience_cooldown_floor_secs(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    leg_cooldown_secs(pool).await
}

/// 退避倍率(千分;2000 = ×2.0)。域 1000..=10000。
pub const KEY_RESILIENCE_BACKOFF_MULTIPLIER_PERMILLE: &str =
    "resilience_backoff_multiplier_permille";
pub const RESILIENCE_BACKOFF_MULTIPLIER_DEFAULT: i64 = 2000;
pub const RESILIENCE_BACKOFF_MULTIPLIER_MIN: i64 = 1000;
pub const RESILIENCE_BACKOFF_MULTIPLIER_MAX: i64 = 10000;

pub async fn resilience_backoff_multiplier_permille(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    bounded_int_setting(
        pool,
        KEY_RESILIENCE_BACKOFF_MULTIPLIER_PERMILLE,
        RESILIENCE_BACKOFF_MULTIPLIER_DEFAULT,
        RESILIENCE_BACKOFF_MULTIPLIER_MIN,
        RESILIENCE_BACKOFF_MULTIPLIER_MAX,
    )
    .await
}

/// 退避封顶(秒)。域 60..=86400。
pub const KEY_RESILIENCE_BACKOFF_CAP_SECS: &str = "resilience_backoff_cap_secs";
pub const RESILIENCE_BACKOFF_CAP_DEFAULT: i64 = 3600;
pub const RESILIENCE_BACKOFF_CAP_MIN: i64 = 60;
pub const RESILIENCE_BACKOFF_CAP_MAX: i64 = 86400;

pub async fn resilience_backoff_cap_secs(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    bounded_int_setting(
        pool,
        KEY_RESILIENCE_BACKOFF_CAP_SECS,
        RESILIENCE_BACKOFF_CAP_DEFAULT,
        RESILIENCE_BACKOFF_CAP_MIN,
        RESILIENCE_BACKOFF_CAP_MAX,
    )
    .await
}

/// 冷却增长形态(业主令⑤):`linear` = N、2N、3N……(默认);
/// `exponential` = N、2N、4N……(旧形态回退)。未知值按 linear。
pub const KEY_RESILIENCE_BACKOFF_GROWTH: &str = "resilience_backoff_growth";
pub const RESILIENCE_BACKOFF_GROWTH_DEFAULT: &str = "linear";

pub async fn resilience_backoff_growth(pool: &SqlitePool) -> Result<String, sqlx::Error> {
    let raw = get(pool, KEY_RESILIENCE_BACKOFF_GROWTH)
        .await?
        .unwrap_or_default();
    Ok(match raw.trim().to_ascii_lowercase().as_str() {
        "exponential" => "exponential".to_string(),
        _ => RESILIENCE_BACKOFF_GROWTH_DEFAULT.to_string(),
    })
}

/// 连续冷却达到该次数即熔断停用。域 1..=20;默认 5。
pub const KEY_RESILIENCE_MAX_COOLDOWNS: &str = "resilience_max_cooldowns";
pub const RESILIENCE_MAX_COOLDOWNS_DEFAULT: i64 = 5;
pub const RESILIENCE_MAX_COOLDOWNS_MIN: i64 = 1;
pub const RESILIENCE_MAX_COOLDOWNS_MAX: i64 = 20;

pub async fn resilience_max_cooldowns(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    bounded_int_setting(
        pool,
        KEY_RESILIENCE_MAX_COOLDOWNS,
        RESILIENCE_MAX_COOLDOWNS_DEFAULT,
        RESILIENCE_MAX_COOLDOWNS_MIN,
        RESILIENCE_MAX_COOLDOWNS_MAX,
    )
    .await
}

/// 进入冷却的连续失败数(1 = 现状:首败即冷;>1 = 容忍窗)。域 1..=10。
pub const KEY_RESILIENCE_FAILURE_THRESHOLD: &str = "resilience_failure_threshold";
pub const RESILIENCE_FAILURE_THRESHOLD_DEFAULT: i64 = 1;
pub const RESILIENCE_FAILURE_THRESHOLD_MIN: i64 = 1;
pub const RESILIENCE_FAILURE_THRESHOLD_MAX: i64 = 10;

pub async fn resilience_failure_threshold(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    bounded_int_setting(
        pool,
        KEY_RESILIENCE_FAILURE_THRESHOLD,
        RESILIENCE_FAILURE_THRESHOLD_DEFAULT,
        RESILIENCE_FAILURE_THRESHOLD_MIN,
        RESILIENCE_FAILURE_THRESHOLD_MAX,
    )
    .await
}

/// 半开在途探测数(1 = 现状;>1 允许并发探测)。域 1..=10。
pub const KEY_RESILIENCE_HALF_OPEN_PROBES: &str = "resilience_half_open_probes";
pub const RESILIENCE_HALF_OPEN_PROBES_DEFAULT: i64 = 1;
pub const RESILIENCE_HALF_OPEN_PROBES_MIN: i64 = 1;
pub const RESILIENCE_HALF_OPEN_PROBES_MAX: i64 = 10;

pub async fn resilience_half_open_probes(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    bounded_int_setting(
        pool,
        KEY_RESILIENCE_HALF_OPEN_PROBES,
        RESILIENCE_HALF_OPEN_PROBES_DEFAULT,
        RESILIENCE_HALF_OPEN_PROBES_MIN,
        RESILIENCE_HALF_OPEN_PROBES_MAX,
    )
    .await
}

/// 错误率滑动窗时长(秒;0 = 关闭 = 回滚位,PLATINUM_V2 D7 / AC-10)。域 0..=3600。
pub const KEY_RESILIENCE_ERROR_RATE_WINDOW_SECS: &str = "resilience_error_rate_window_secs";
pub const RESILIENCE_ERROR_RATE_WINDOW_DEFAULT: i64 = 60;
pub const RESILIENCE_ERROR_RATE_WINDOW_MIN: i64 = 0;
pub const RESILIENCE_ERROR_RATE_WINDOW_MAX: i64 = 3600;

pub async fn resilience_error_rate_window_secs(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    bounded_int_setting(
        pool,
        KEY_RESILIENCE_ERROR_RATE_WINDOW_SECS,
        RESILIENCE_ERROR_RATE_WINDOW_DEFAULT,
        RESILIENCE_ERROR_RATE_WINDOW_MIN,
        RESILIENCE_ERROR_RATE_WINDOW_MAX,
    )
    .await
}

/// 错误率窗最少样本数(不足不判 Open)。域 1..=1000。
pub const KEY_RESILIENCE_ERROR_RATE_MIN_SAMPLES: &str = "resilience_error_rate_min_samples";
pub const RESILIENCE_ERROR_RATE_MIN_SAMPLES_DEFAULT: i64 = 20;
pub const RESILIENCE_ERROR_RATE_MIN_SAMPLES_MIN: i64 = 1;
pub const RESILIENCE_ERROR_RATE_MIN_SAMPLES_MAX: i64 = 1000;

pub async fn resilience_error_rate_min_samples(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    bounded_int_setting(
        pool,
        KEY_RESILIENCE_ERROR_RATE_MIN_SAMPLES,
        RESILIENCE_ERROR_RATE_MIN_SAMPLES_DEFAULT,
        RESILIENCE_ERROR_RATE_MIN_SAMPLES_MIN,
        RESILIENCE_ERROR_RATE_MIN_SAMPLES_MAX,
    )
    .await
}

/// 错误率触发线(千分比;650 = 65%)。域 1..=1000。
pub const KEY_RESILIENCE_ERROR_RATE_THRESHOLD_PERMILLE: &str =
    "resilience_error_rate_threshold_permille";
pub const RESILIENCE_ERROR_RATE_THRESHOLD_DEFAULT: i64 = 650;
pub const RESILIENCE_ERROR_RATE_THRESHOLD_MIN: i64 = 1;
pub const RESILIENCE_ERROR_RATE_THRESHOLD_MAX: i64 = 1000;

pub async fn resilience_error_rate_threshold_permille(
    pool: &SqlitePool,
) -> Result<i64, sqlx::Error> {
    bounded_int_setting(
        pool,
        KEY_RESILIENCE_ERROR_RATE_THRESHOLD_PERMILLE,
        RESILIENCE_ERROR_RATE_THRESHOLD_DEFAULT,
        RESILIENCE_ERROR_RATE_THRESHOLD_MIN,
        RESILIENCE_ERROR_RATE_THRESHOLD_MAX,
    )
    .await
}

/// 同腿瞬态重试上限(0 = 关,现状等值)。域 0..=5。
pub const KEY_RETRY_SAME_LEG_MAX: &str = "retry_same_leg_max";
pub const RETRY_SAME_LEG_MAX_DEFAULT: i64 = 0;
pub const RETRY_SAME_LEG_MAX_MIN: i64 = 0;
pub const RETRY_SAME_LEG_MAX_MAX: i64 = 5;

pub async fn retry_same_leg_max(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    bounded_int_setting(
        pool,
        KEY_RETRY_SAME_LEG_MAX,
        RETRY_SAME_LEG_MAX_DEFAULT,
        RETRY_SAME_LEG_MAX_MIN,
        RETRY_SAME_LEG_MAX_MAX,
    )
    .await
}

/// 请求级总耗时预算(毫秒;0 = 不限,现状等值)。域 0..=600000。
pub const KEY_RETRY_TOTAL_TIME_BUDGET_MS: &str = "retry_total_time_budget_ms";
pub const RETRY_TOTAL_TIME_BUDGET_DEFAULT: i64 = 0;
pub const RETRY_TOTAL_TIME_BUDGET_MIN: i64 = 0;
pub const RETRY_TOTAL_TIME_BUDGET_MAX: i64 = 600_000;

pub async fn retry_total_time_budget_ms(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    bounded_int_setting(
        pool,
        KEY_RETRY_TOTAL_TIME_BUDGET_MS,
        RETRY_TOTAL_TIME_BUDGET_DEFAULT,
        RETRY_TOTAL_TIME_BUDGET_MIN,
        RETRY_TOTAL_TIME_BUDGET_MAX,
    )
    .await
}

/// UNBITRIUM_V1 D4(业主令⑦⑩):单请求**候选尝试总数上限**(含首个;
/// 达到即停,客户端收耗尽终态)。域 1..=64,默认 8。
pub const KEY_REMATCH_MAX_ATTEMPTS: &str = "rematch_max_attempts";
pub const REMATCH_MAX_ATTEMPTS_DEFAULT: i64 = 8;
pub const REMATCH_MAX_ATTEMPTS_MIN: i64 = 1;
pub const REMATCH_MAX_ATTEMPTS_MAX: i64 = 64;

pub async fn rematch_max_attempts(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    bounded_int_setting(
        pool,
        KEY_REMATCH_MAX_ATTEMPTS,
        REMATCH_MAX_ATTEMPTS_DEFAULT,
        REMATCH_MAX_ATTEMPTS_MIN,
        REMATCH_MAX_ATTEMPTS_MAX,
    )
    .await
}

pub const KEY_CAPACITY_QUEUE_WAIT_MS: &str = "capacity_queue_wait_ms";
pub const CAPACITY_QUEUE_WAIT_DEFAULT: i64 = 30_000;
pub const CAPACITY_QUEUE_WAIT_MIN: i64 = 0;
pub const CAPACITY_QUEUE_WAIT_MAX: i64 = 600_000;
pub const KEY_CAPACITY_QUEUE_MAX_WAITERS: &str = "capacity_queue_max_waiters";
pub const CAPACITY_QUEUE_MAX_WAITERS_DEFAULT: i64 = 1024;
pub const CAPACITY_QUEUE_MAX_WAITERS_MIN: i64 = 1;
pub const CAPACITY_QUEUE_MAX_WAITERS_MAX: i64 = 100_000;

pub async fn capacity_queue_wait_ms(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    bounded_int_setting(
        pool,
        KEY_CAPACITY_QUEUE_WAIT_MS,
        CAPACITY_QUEUE_WAIT_DEFAULT,
        CAPACITY_QUEUE_WAIT_MIN,
        CAPACITY_QUEUE_WAIT_MAX,
    )
    .await
}

pub async fn capacity_queue_max_waiters(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    bounded_int_setting(
        pool,
        KEY_CAPACITY_QUEUE_MAX_WAITERS,
        CAPACITY_QUEUE_MAX_WAITERS_DEFAULT,
        CAPACITY_QUEUE_MAX_WAITERS_MIN,
        CAPACITY_QUEUE_MAX_WAITERS_MAX,
    )
    .await
}

/// 业主令（2026-12-11 第二批）：上游容量失败后的短 TTL 繁忙标记时长(秒)。
///
/// 这是「本地推断」而不是上游自报：一次 `FailureClass::Capacity` 后，排序把该
/// 物理模型移到队尾，直到标记过期或一次成功调用清除。`0` = 不写标记。
pub const KEY_CAPACITY_BUSY_TTL_SECS: &str = "capacity_busy_ttl_secs";
pub const CAPACITY_BUSY_TTL_DEFAULT: i64 = 30;
pub const CAPACITY_BUSY_TTL_MIN: i64 = 0;
pub const CAPACITY_BUSY_TTL_MAX: i64 = 300;

pub async fn capacity_busy_ttl_secs(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    bounded_int_setting(
        pool,
        KEY_CAPACITY_BUSY_TTL_SECS,
        CAPACITY_BUSY_TTL_DEFAULT,
        CAPACITY_BUSY_TTL_MIN,
        CAPACITY_BUSY_TTL_MAX,
    )
    .await
}

/// UNBITRIUM_V1 D4(业主令⑤⑪):200-空回复重撮合开关(默认开;
/// 关闭时空回复仍按失败记账,但不再换腿 —— 延迟敏感形态)。
pub const KEY_REMATCH_ON_EMPTY: &str = "rematch_on_empty";

pub async fn rematch_on_empty(pool: &SqlitePool) -> Result<bool, ConfigError> {
    hermes_router_account::settings::bool_setting(pool, KEY_REMATCH_ON_EMPTY).await
}

/// DB 归因规则表启用位(1 = 规则表一线,0 = 通用分类器全量接管,回滚位)。
pub const KEY_ATTRIBUTION_RULES_ENABLED: &str = "attribution_rules_enabled";
pub const ATTRIBUTION_RULES_ENABLED_DEFAULT: i64 = 1;
pub const ATTRIBUTION_RULES_ENABLED_MIN: i64 = 0;
pub const ATTRIBUTION_RULES_ENABLED_MAX: i64 = 1;

pub async fn attribution_rules_enabled(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    bounded_int_setting(
        pool,
        KEY_ATTRIBUTION_RULES_ENABLED,
        ATTRIBUTION_RULES_ENABLED_DEFAULT,
        ATTRIBUTION_RULES_ENABLED_MIN,
        ATTRIBUTION_RULES_ENABLED_MAX,
    )
    .await
}

/// UNQUADPENTIUM_V1 令⑤(业主裁决 2026-11-24):估算用量计费开关
/// (1 = 估算行照常计费,缺省;0 = 估算行落 zero_value 不计费)。
pub const KEY_BILLING_BILL_ESTIMATED_USAGE: &str = "billing_bill_estimated_usage";
pub const BILLING_BILL_ESTIMATED_USAGE_DEFAULT: i64 = 1;
pub const BILLING_BILL_ESTIMATED_USAGE_MIN: i64 = 0;
pub const BILLING_BILL_ESTIMATED_USAGE_MAX: i64 = 1;

pub async fn billing_bill_estimated_usage(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    bounded_int_setting(
        pool,
        KEY_BILLING_BILL_ESTIMATED_USAGE,
        BILLING_BILL_ESTIMATED_USAGE_DEFAULT,
        BILLING_BILL_ESTIMATED_USAGE_MIN,
        BILLING_BILL_ESTIMATED_USAGE_MAX,
    )
    .await
}

// ─── PLUTONIUM_V1 D6/D7/D8 退役可控路径开关：整族清账（FERRUM_V1 D5）─────────
// `marketplace_enabled` / `legacy_subscriptions_enabled` / `legacy_rate_limits_enabled`
// / `legacy_vendor_drivers_enabled` 四键的宿主域（市场 / 订阅 / 限流 / 厂商目录）
// 均已物理退役 ⇒ 键零读取者，随 FERRUM 101/102 迁移行删除 + 本处常量/读取器删除。

/// 决策链采样率(D7;百分位 ×100 存储 = 整数轨道,1000 = 1.0)。域 0..=1000。
pub const KEY_DECISION_SAMPLE_RATE_PERMILLE: &str = "decision_sample_rate";
pub const DECISION_SAMPLE_RATE_DEFAULT: i64 = 1000;
pub const DECISION_SAMPLE_RATE_MIN: i64 = 0;
pub const DECISION_SAMPLE_RATE_MAX: i64 = 1000;

pub async fn decision_sample_rate_permille(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    bounded_int_setting(
        pool,
        KEY_DECISION_SAMPLE_RATE_PERMILLE,
        DECISION_SAMPLE_RATE_DEFAULT,
        DECISION_SAMPLE_RATE_MIN,
        DECISION_SAMPLE_RATE_MAX,
    )
    .await
}

pub async fn upstream_request_timeout_secs(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    bounded_int_setting(
        pool,
        KEY_UPSTREAM_REQUEST_TIMEOUT_SECS,
        UPSTREAM_REQUEST_TIMEOUT_DEFAULT,
        UPSTREAM_REQUEST_TIMEOUT_MIN,
        UPSTREAM_REQUEST_TIMEOUT_MAX,
    )
    .await
}

pub async fn upstream_list_timeout_secs(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    bounded_int_setting(
        pool,
        KEY_UPSTREAM_LIST_TIMEOUT_SECS,
        UPSTREAM_LIST_TIMEOUT_DEFAULT,
        UPSTREAM_LIST_TIMEOUT_MIN,
        UPSTREAM_LIST_TIMEOUT_MAX,
    )
    .await
}

pub async fn stream_idle_timeout_secs(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    bounded_int_setting(
        pool,
        KEY_STREAM_IDLE_TIMEOUT_SECS,
        STREAM_IDLE_TIMEOUT_DEFAULT,
        STREAM_IDLE_TIMEOUT_MIN,
        STREAM_IDLE_TIMEOUT_MAX,
    )
    .await
}

pub async fn upstream_connect_timeout_secs(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    bounded_int_setting(
        pool,
        KEY_UPSTREAM_CONNECT_TIMEOUT_SECS,
        UPSTREAM_CONNECT_TIMEOUT_DEFAULT,
        UPSTREAM_CONNECT_TIMEOUT_MIN,
        UPSTREAM_CONNECT_TIMEOUT_MAX,
    )
    .await
}

// ─── APOGEE_V1 D6.1:容量 / 查询 / 计划域键(要求⑥「限制全可控」)──────────────
//
// 全部键 = 现状硬编码常量的唯一读取点(常量本体物理退役,禁回潮):
//   · body_limit_mb_* = axum `DefaultBodyLimit` 路由层静态件 → **启动生效档**
//     (装配期读一次;PUT 成功响应附 `restart_required: true`,GET 值即生效值,
//     管理台横幅提示重启 —— 诚实登记,不留幽灵热更新);
//   · 其余五键 = 每请求读库(改完即生效,零进程内缓存,同错误文案纪律)。

/// 网关推理/管理面请求体上限(MB);域 1..=256。**启动生效档**。
pub const KEY_BODY_LIMIT_MB_GATEWAY: &str = "body_limit_mb_gateway";
/// 推理面请求体**缺省**上限(64MB)。
///
/// POLONIUM_V1 D6a(第七十二次业主令⑤ / 审计 CR-04)说明:本常量**保持 64** ——
/// 它与迁移 030 的播种值受「四端对等」不变量约束(`settings_seed_parity` 断言
/// 库值 == 本登记值),而**已应用的迁移不可改**(校验和)。收紧后的策略由
/// {@link BODY_LIMIT_MB_GATEWAY_HARD_MAX} 表达:无论配置/种子写多少,读取处一律
/// 夹紧到硬界 —— 对新旧实例同时生效,且不破坏播种对等不变量。
pub const BODY_LIMIT_MB_GATEWAY_DEFAULT: i64 = 64;

/// 推理面请求体**硬界 (8MB)**(POLONIUM D6a,第七十二次业主令⑤ / 审计 CR-04):
/// 无论设置键写多少(存量库 030 种子 = 64),读取处一律 `min(设置, 本值)`。
///
/// 根因:请求体被整包解析成 `Value` 并在归一化时 `clone()` 一份留 `raw_body`
/// ⇒ 单请求峰值可达数百 MB;叠加「NAS 无 cgroup 上限 + 按量档无并发闸」
/// = OOM/整体停摆的放大器。硬界落**读取处**才对新旧实例同时生效(改已应用迁移
/// 违校验和);被夹紧时记一次 WARN(可观测、不静默)。多模态/超长上下文确需更大
/// 体量时,走 ADR 与驱动侧收敛声明,不得在此静默放宽。
pub const BODY_LIMIT_MB_GATEWAY_HARD_MAX: i64 = 8;
pub const BODY_LIMIT_MB_GATEWAY_MIN: i64 = 1;
pub const BODY_LIMIT_MB_GATEWAY_MAX: i64 = 256;

// ─── WO-164 令③:调试模式原始报文留存(热路径零回源,快照消费)──────────────
pub const KEY_DEBUG_CAPTURE_ENABLED: &str = "debug_capture_enabled";
pub const DEBUG_CAPTURE_ENABLED_DEFAULT: bool = false;
pub const KEY_DEBUG_CAPTURE_LIMIT: &str = "debug_capture_limit";
pub const DEBUG_CAPTURE_LIMIT_DEFAULT: i64 = 500;
pub const DEBUG_CAPTURE_LIMIT_MIN: i64 = 1;
pub const DEBUG_CAPTURE_LIMIT_MAX: i64 = 5000;
pub const KEY_DEBUG_CAPTURE_BODY_MAX_KB: &str = "debug_capture_body_max_kb";
pub const DEBUG_CAPTURE_BODY_MAX_KB_DEFAULT: i64 = 8192;
pub const DEBUG_CAPTURE_BODY_MAX_KB_MIN: i64 = 16;
pub const DEBUG_CAPTURE_BODY_MAX_KB_MAX: i64 = 8192;
pub const KEY_DEBUG_CAPTURE_TOTAL_MB: &str = "debug_capture_total_mb";
pub const DEBUG_CAPTURE_TOTAL_MB_DEFAULT: i64 = 512;
pub const DEBUG_CAPTURE_TOTAL_MB_MIN: i64 = 16;
pub const DEBUG_CAPTURE_TOTAL_MB_MAX: i64 = 4096;

// ─── WO-164 令⑦:隐私政策/服务条款(默认停用;内容按语言 JSON 映射)──────────
pub const KEY_LEGAL_PRIVACY_ENABLED: &str = "legal_privacy_enabled";
pub const KEY_LEGAL_TERMS_ENABLED: &str = "legal_terms_enabled";
pub const KEY_LEGAL_PRIVACY_CONTENT: &str = "legal_privacy_content";
pub const KEY_LEGAL_TERMS_CONTENT: &str = "legal_terms_content";
pub const LEGAL_CONTENT_LANGS: [&str; 5] = ["zh", "en", "ja", "ko", "pt"];
pub const LEGAL_CONTENT_MAX_CHARS: usize = 262_144;

/// 身份/公开面请求体上限(MB);域 1..=64。**启动生效档**。
/// 缺省 2 → **8**(终态上调:容纳备份/恢复与批量 JSON;原值 = axum 默认件)。
pub const KEY_BODY_LIMIT_MB_API: &str = "body_limit_mb_api";
pub const BODY_LIMIT_MB_API_DEFAULT: i64 = 8;
pub const BODY_LIMIT_MB_API_MIN: i64 = 1;
pub const BODY_LIMIT_MB_API_MAX: i64 = 64;

/// 批量端点单批条目上限(ids / items 通用);域 10..=2000。
pub const KEY_BATCH_LIMIT: &str = "batch_limit";
pub const BATCH_LIMIT_DEFAULT: i64 = 500;
pub const BATCH_LIMIT_MIN: i64 = 10;
pub const BATCH_LIMIT_MAX: i64 = 2000;

/// 列表分页 page_size 上限;域 10..=1000。
pub const KEY_PAGE_SIZE_MAX: &str = "page_size_max";
pub const PAGE_SIZE_MAX_DEFAULT: i64 = 100;
pub const PAGE_SIZE_MAX_MIN: i64 = 10;
pub const PAGE_SIZE_MAX_MAX: i64 = 1000;

// T13(2026-12-14 大令⑬):按表归档阈值(system_settings 热层;env 为初值源,
// 缺行回落 env/缺省,见 archive::run 的解析口径)。每表三键:
// {table}_archive_rows(热行上限)/ _low_water_pct / _batch_rows。
// wallet_transactions 仅导出不删(用户存活禁删,见 docs/DATA.md),
// 阈值键同样登记供管理面热调导出触发点。
pub const KEY_ARCHIVE_CALL_LOGS_ROWS: &str = "archive_call_logs_rows";
pub const KEY_ARCHIVE_WALLET_TX_ROWS: &str = "archive_wallet_tx_rows";
pub const KEY_ARCHIVE_QUOTA_USAGE_ROWS: &str = "archive_quota_usage_rows";
pub const KEY_ARCHIVE_LOW_WATER_PCT: &str = "archive_low_water_pct";
pub const KEY_ARCHIVE_BATCH_ROWS: &str = "archive_batch_rows";
pub const ARCHIVE_ROWS_DEFAULT: i64 = 1_000_000;
pub const ARCHIVE_QUOTA_USAGE_ROWS_DEFAULT: i64 = 500_000;
pub const ARCHIVE_ROWS_MIN: i64 = 10_000;
pub const ARCHIVE_ROWS_MAX: i64 = 20_000_000;
pub const ARCHIVE_LOW_WATER_DEFAULT: i64 = 50;
pub const ARCHIVE_LOW_WATER_MIN: i64 = 10;
pub const ARCHIVE_LOW_WATER_MAX: i64 = 90;
pub const ARCHIVE_BATCH_DEFAULT: i64 = 100_000;
pub const ARCHIVE_BATCH_MIN: i64 = 5_000;
pub const ARCHIVE_BATCH_MAX: i64 = 500_000;

// NEODYMIUM_V1 ADR-ND-2:分组上限两键(GADOLINIUM_V1 D4 呈现属主面 =
// 本面:GET/PUT/数值域在此;usage::settings 保留同值常量与读取器供查询侧
// —— 双向禁边(platform↔usage)下绝对单源不可达,登记例外(GOVERNANCE
// §5.4):常量字面两处同值,由 contract.rs 契约测试钉一致)。
pub const KEY_GROUP_SUMMARY_LIMIT: &str = "group_summary_limit";
pub const GROUP_SUMMARY_LIMIT_MIN: i64 = 20;
pub const GROUP_SUMMARY_LIMIT_MAX: i64 = 2000;
pub const GROUP_SUMMARY_LIMIT_DEFAULT: i64 = 200;
pub const KEY_BY_MODEL_LIMIT: &str = "by_model_limit";
pub const BY_MODEL_LIMIT_MIN: i64 = 10;
pub const BY_MODEL_LIMIT_MAX: i64 = 500;
pub const BY_MODEL_LIMIT_DEFAULT: i64 = 50;

/// 分组上限两键读取器(域钳制;与 usage::settings 同域同缺省)。
pub async fn group_summary_limit(pool: &sqlx::SqlitePool) -> Result<i64, sqlx::Error> {
    Ok(get(pool, KEY_GROUP_SUMMARY_LIMIT)
        .await?
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(GROUP_SUMMARY_LIMIT_DEFAULT)
        .clamp(GROUP_SUMMARY_LIMIT_MIN, GROUP_SUMMARY_LIMIT_MAX))
}

pub async fn by_model_limit(pool: &sqlx::SqlitePool) -> Result<i64, sqlx::Error> {
    Ok(get(pool, KEY_BY_MODEL_LIMIT)
        .await?
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(BY_MODEL_LIMIT_DEFAULT)
        .clamp(BY_MODEL_LIMIT_MIN, BY_MODEL_LIMIT_MAX))
}

/// 用量查询区间跨度上限(天);域 7..=3660。每请求读取。
pub const KEY_USAGE_MAX_RANGE_DAYS: &str = "usage_max_range_days";
pub const USAGE_MAX_RANGE_DAYS_DEFAULT: i64 = 366;
pub const USAGE_MAX_RANGE_DAYS_MIN: i64 = 7;
pub const USAGE_MAX_RANGE_DAYS_MAX: i64 = 3660;

// ─── HYDRARGYUM_V1 D4(第七十次业主令① / 审计 L-12/L-16):读侧容量硬顶升为设置键 ──
// 三枚此前都是**纯代码常量**(`api/analytics.rs` / `api/catalog.rs` /
// `db::ingress_lines`),管理员无任何配置通道 = 隐性限制。现与同族容量键同屏可管
// (域校验走 `GATEWAY_NUMERIC_BOUNDS`,出参走 `GET /admin/settings`,控件在设置页
// 「容量与查询上限」卡;机检 = `limit_registry_parity.mjs` 的 INV-2 三件齐)。
// 出厂值 = 原常量逐字不变 ⇒ 零行为变化(仅「不可见」变「可见可管」)。

/// 排行榜 hour 档窗口上限(秒);域 1h..=30d。原 `analytics.rs::HOUR_MAX_WINDOW_SECS`。
pub const KEY_ANALYTICS_HOUR_MAX_WINDOW_SECS: &str = "analytics_hour_max_window_secs";
pub const ANALYTICS_HOUR_MAX_WINDOW_SECS_DEFAULT: i64 = 172_800;
pub const ANALYTICS_HOUR_MAX_WINDOW_SECS_MIN: i64 = 3_600;
pub const ANALYTICS_HOUR_MAX_WINDOW_SECS_MAX: i64 = 2_592_000;

/// 目录面指标窗口（小时；延迟/吞吐/成功率/状态四指标同窗）；域 1..=2160（1h–90d），默认 3。
/// UNTRITRIUM 批4（令⑫a / 业主 Q5 裁决单键）：替换退役的 `catalog_window_days`。
pub const KEY_CATALOG_WINDOW_HOURS: &str = "catalog_window_hours";
pub const CATALOG_WINDOW_HOURS_DEFAULT: i64 = 3;
pub const CATALOG_WINDOW_HOURS_MIN: i64 = 1;
pub const CATALOG_WINDOW_HOURS_MAX: i64 = 2_160;

// ─── IODINE_V1 D1/D7(第八十三次业主令①⑤)──────────────────────────────────
// 两个**不同语义**的时间窗，刻意不复用同一键：
//   * `uptime_window_days` = Uptime Bars 的日桶窗口（默认 30，域 1..=90）；
//   * `catalog_window_hours` = 目录面指标窗（小时粒度，默认 3；UNTRITRIUM 批4 起
//     接替 `catalog_window_days`，日粒度聚合窗退役）。
// 同名复用会把两种口径绑死（业主令⑨「信息漂移」的结构性来源之一）。

/// Uptime Bars 日桶窗口（天）；域 1..=90，默认 30。
pub const KEY_UPTIME_WINDOW_DAYS: &str = "uptime_window_days";
pub const UPTIME_WINDOW_DAYS_DEFAULT: i64 = 30;
pub const UPTIME_WINDOW_DAYS_MIN: i64 = 1;
pub const UPTIME_WINDOW_DAYS_MAX: i64 = 90;

/// 对外线路登记条数上限;域 1..=100。原 `INGRESS_LINES_MAX`(登记面硬顶,
/// 超限此前表现为「保存失败」而非「上限提示」= L-16)。
pub const KEY_INGRESS_LINES_MAX: &str = "ingress_lines_max";
pub const INGRESS_LINES_MAX_DEFAULT: i64 = 10;
pub const INGRESS_LINES_MAX_MIN: i64 = 1;
pub const INGRESS_LINES_MAX_MAX: i64 = 100;

pub async fn body_limit_mb_gateway(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    let raw = bounded_int_setting(
        pool,
        KEY_BODY_LIMIT_MB_GATEWAY,
        BODY_LIMIT_MB_GATEWAY_DEFAULT,
        BODY_LIMIT_MB_GATEWAY_MIN,
        BODY_LIMIT_MB_GATEWAY_MAX,
    )
    .await?;
    // POLONIUM_V1 D6a:硬界夹紧(存量种子64也收紧到BODY_LIMIT_MB_GATEWAY_HARD_MAX)
    if raw > BODY_LIMIT_MB_GATEWAY_HARD_MAX {
        tracing::warn!(
            configured_mb = raw,
            clamped_mb = BODY_LIMIT_MB_GATEWAY_HARD_MAX,
            "body_limit_mb_gateway clamped to hard ceiling"
        );
        return Ok(BODY_LIMIT_MB_GATEWAY_HARD_MAX);
    }
    Ok(raw)
}

pub async fn body_limit_mb_api(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    bounded_int_setting(
        pool,
        KEY_BODY_LIMIT_MB_API,
        BODY_LIMIT_MB_API_DEFAULT,
        BODY_LIMIT_MB_API_MIN,
        BODY_LIMIT_MB_API_MAX,
    )
    .await
}

/// T13 按表归档阈值读取器(settings 热层)— 缺行/非法回落缺省种子值钳制。
/// 归档引擎另有 env 初值覆盖层(env 显式设置时优先于种子缺省,见
/// `db::archive::threshold_for`);此处仅 settings 层。
pub async fn archive_thresholds(
    pool: &SqlitePool,
) -> Result<(std::collections::HashMap<String, i64>, i64, i64), sqlx::Error> {
    let mut per_table = std::collections::HashMap::new();
    for (key, default) in [
        (KEY_ARCHIVE_CALL_LOGS_ROWS, ARCHIVE_ROWS_DEFAULT),
        (KEY_ARCHIVE_WALLET_TX_ROWS, ARCHIVE_ROWS_DEFAULT),
        (
            KEY_ARCHIVE_QUOTA_USAGE_ROWS,
            ARCHIVE_QUOTA_USAGE_ROWS_DEFAULT,
        ),
    ] {
        let v = bounded_int_setting(pool, key, default, ARCHIVE_ROWS_MIN, ARCHIVE_ROWS_MAX).await?;
        per_table.insert(key.to_string(), v);
    }
    let low = bounded_int_setting(
        pool,
        KEY_ARCHIVE_LOW_WATER_PCT,
        ARCHIVE_LOW_WATER_DEFAULT,
        ARCHIVE_LOW_WATER_MIN,
        ARCHIVE_LOW_WATER_MAX,
    )
    .await?;
    let batch = bounded_int_setting(
        pool,
        KEY_ARCHIVE_BATCH_ROWS,
        ARCHIVE_BATCH_DEFAULT,
        ARCHIVE_BATCH_MIN,
        ARCHIVE_BATCH_MAX,
    )
    .await?;
    Ok((per_table, low, batch))
}

pub async fn batch_limit(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    // MIGRATION_LEDGER_V1:读取失败补业务日志(旧直传 `?` 无日志→排查无痕)。
    bounded_int_setting(
        pool,
        KEY_BATCH_LIMIT,
        BATCH_LIMIT_DEFAULT,
        BATCH_LIMIT_MIN,
        BATCH_LIMIT_MAX,
    )
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "batch_limit setting read failed");
        e
    })
}

pub async fn page_size_max(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    bounded_int_setting(
        pool,
        KEY_PAGE_SIZE_MAX,
        PAGE_SIZE_MAX_DEFAULT,
        PAGE_SIZE_MAX_MIN,
        PAGE_SIZE_MAX_MAX,
    )
    .await
}

pub async fn usage_max_range_days(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    bounded_int_setting(
        pool,
        KEY_USAGE_MAX_RANGE_DAYS,
        USAGE_MAX_RANGE_DAYS_DEFAULT,
        USAGE_MAX_RANGE_DAYS_MIN,
        USAGE_MAX_RANGE_DAYS_MAX,
    )
    .await
}

/// HYDRARGYUM_V1 D4(令①):排行榜 hour 档窗口上限(秒)。每请求读取。
pub async fn analytics_hour_max_window_secs(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    bounded_int_setting(
        pool,
        KEY_ANALYTICS_HOUR_MAX_WINDOW_SECS,
        ANALYTICS_HOUR_MAX_WINDOW_SECS_DEFAULT,
        ANALYTICS_HOUR_MAX_WINDOW_SECS_MIN,
        ANALYTICS_HOUR_MAX_WINDOW_SECS_MAX,
    )
    .await
}

/// UNTRITRIUM 批4(令⑫a):目录面指标窗口(小时)。每请求读取(快照热生效)。
pub async fn catalog_window_hours(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    bounded_int_setting(
        pool,
        KEY_CATALOG_WINDOW_HOURS,
        CATALOG_WINDOW_HOURS_DEFAULT,
        CATALOG_WINDOW_HOURS_MIN,
        CATALOG_WINDOW_HOURS_MAX,
    )
    .await
}

/// IODINE_V1 D1(令①):Uptime Bars 日桶窗口(天)。每请求读取（保存后热生效）。
pub async fn uptime_window_days(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    bounded_int_setting(
        pool,
        KEY_UPTIME_WINDOW_DAYS,
        UPTIME_WINDOW_DAYS_DEFAULT,
        UPTIME_WINDOW_DAYS_MIN,
        UPTIME_WINDOW_DAYS_MAX,
    )
    .await
}

/// HYDRARGYUM_V1 D4(令①):对外线路登记条数上限。写前读取。
pub async fn ingress_lines_max(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    bounded_int_setting(
        pool,
        KEY_INGRESS_LINES_MAX,
        INGRESS_LINES_MAX_DEFAULT,
        INGRESS_LINES_MAX_MIN,
        INGRESS_LINES_MAX_MAX,
    )
    .await
}

/// 列表分页 page_size 归一单点(settings `page_size_max` 唯一消费口):
/// 缺省 20,钳制到 `1..=page_size_max`。全部列表 handler 经此取值,
/// 禁止在 handler 内写裸 `clamp(1, 100)`(AP12 键对等 + 限制可控)。
pub async fn clamp_page_size(
    pool: &SqlitePool,
    requested: Option<i64>,
) -> Result<i64, sqlx::Error> {
    let max = page_size_max(pool).await?;
    Ok(requested.unwrap_or(20).clamp(1, max))
}

// ─── HORIZON_V1 D5:网关域数值键合法域登记(NM-35)────────────────────────────
//
// 与身份域登记表(`hermes_router_account::settings::NUMERIC_BOUNDS`)合并成
// `GET /admin/settings` 的 `bounds` 快照:管理台「范围 / 默认值」文案一律插值
// 服务端下发值,不再以 i18n 散文复述(后端改默认 → 文案成谎言的缺陷根除)。
// 条目直接引用既有 `*_MIN`/`*_MAX`/`*_DEFAULT` 常量 ⇒ 零新增事实源。

pub use hermes_router_account::settings::NumericBound;

/// 网关域数值键登记全集(POLONIUM_V1 D8e:预扣估算三键退役;
/// FERRUM_V1 FR-33:`quota_window_max` 随订阅计划域退役;
/// IODINE_V1 D1/D7:Uptime 窗口 + 每用户上游连接上限两键入册 ⇒ 39 枚)。
// ─── CURIUM_V1 CU-17(第九十三次业主令⑤):设置键**类型化注册表** ─────────────
//
// 病灶 = 68 个 KEY_* 字符串常量 + 85 个手写访问器,无单一可枚举目录。本注册表
// = 键的**唯一声明面**:每个键恰一行,kind 声明其语义面;机器臂三向校验
// (本文件单元测试):
//   ① 完备性:每个 `pub const KEY_` 恰登记一行(漏登记 = 新键无目录);
//   ② Int 类 ⟺ GATEWAY_NUMERIC_BOUNDS 键集(数值键必有 min/max/seed);
//   ③ Bool 类 ⟺ 源码中 bool 消费集(`bool_setting(…, KEY_X)`;双向,防
//      「登记了却不是 bool」与「是 bool 却没登记」)。Template = 错误文案
//      覆写键;Internal = 迁移标记/内部键。
// 语义别名(`resilience_cooldown_floor_secs` getter 委派 canonical 行)不拥有
// 键本行,故不登记(死字符串常量已随本批删除)。访问器增量迁移到注册表驱动;
// 本批建目录与校验,零行为变化。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingKind {
    /// 布尔闸
    Bool,
    /// 数值域(必须同时登记于 [`GATEWAY_NUMERIC_BOUNDS`])
    Int,
    /// 自由字符串
    Str,
    /// 错误文案覆写模板(rendered_error_message 消费)
    Template,
    /// 内部键(迁移标记等,不经管理面)
    Internal,
}

/// 网关设置键类型化注册表(唯一声明面;87 键恰一行)。
pub const GATEWAY_SETTING_KINDS: [(&str, SettingKind); 100] = [
    (KEY_ERROR_API_KEY_DISABLED, SettingKind::Template),
    (KEY_ERROR_MODEL_NOT_FOUND, SettingKind::Template),
    (KEY_ERROR_MODEL_NO_ROUTE, SettingKind::Template),
    (KEY_ERROR_MODEL_INACTIVE, SettingKind::Template),
    (KEY_ERROR_MODEL_WITHDRAWN, SettingKind::Template),
    (KEY_ERROR_INSUFFICIENT_BALANCE, SettingKind::Template),
    (KEY_ERROR_PROTOCOL_UNSUPPORTED, SettingKind::Template),
    (KEY_MAX_API_KEYS_PER_USER, SettingKind::Int),
    (KEY_UPSTREAM_REQUEST_TIMEOUT_SECS, SettingKind::Int),
    (KEY_UPSTREAM_LIST_TIMEOUT_SECS, SettingKind::Int),
    (KEY_STREAM_IDLE_TIMEOUT_SECS, SettingKind::Int),
    (KEY_LEG_COOLDOWN_SECS, SettingKind::Int),
    (KEY_UPSTREAM_CONNECT_TIMEOUT_SECS, SettingKind::Int),
    (KEY_UPSTREAM_ATTEMPT_CAP, SettingKind::Int),
    (KEY_RESILIENCE_BACKOFF_MULTIPLIER_PERMILLE, SettingKind::Int),
    (KEY_RESILIENCE_BACKOFF_CAP_SECS, SettingKind::Int),
    (KEY_RESILIENCE_BACKOFF_GROWTH, SettingKind::Str),
    (KEY_RESILIENCE_MAX_COOLDOWNS, SettingKind::Int),
    (KEY_RESILIENCE_FAILURE_THRESHOLD, SettingKind::Int),
    (KEY_RESILIENCE_HALF_OPEN_PROBES, SettingKind::Int),
    (KEY_RESILIENCE_ERROR_RATE_WINDOW_SECS, SettingKind::Int),
    (KEY_RESILIENCE_ERROR_RATE_MIN_SAMPLES, SettingKind::Int),
    (
        KEY_RESILIENCE_ERROR_RATE_THRESHOLD_PERMILLE,
        SettingKind::Int,
    ),
    (KEY_RETRY_SAME_LEG_MAX, SettingKind::Int),
    (KEY_RETRY_TOTAL_TIME_BUDGET_MS, SettingKind::Int),
    (KEY_CAPACITY_QUEUE_WAIT_MS, SettingKind::Int),
    (KEY_CAPACITY_QUEUE_MAX_WAITERS, SettingKind::Int),
    (KEY_CAPACITY_BUSY_TTL_SECS, SettingKind::Int),
    (KEY_ATTRIBUTION_RULES_ENABLED, SettingKind::Int),
    (KEY_BILLING_BILL_ESTIMATED_USAGE, SettingKind::Int),
    (KEY_DECISION_SAMPLE_RATE_PERMILLE, SettingKind::Int),
    // UNBITRIUM_V1 D4(业主令⑦⑩):重撮合次数 + 空回复开关(156 播种)。
    (KEY_REMATCH_MAX_ATTEMPTS, SettingKind::Int),
    (KEY_REMATCH_ON_EMPTY, SettingKind::Bool),
    (KEY_BODY_LIMIT_MB_GATEWAY, SettingKind::Int),
    (KEY_BODY_LIMIT_MB_API, SettingKind::Int),
    (KEY_BATCH_LIMIT, SettingKind::Int),
    (KEY_PAGE_SIZE_MAX, SettingKind::Int),
    (KEY_GROUP_SUMMARY_LIMIT, SettingKind::Int),
    (KEY_BY_MODEL_LIMIT, SettingKind::Int),
    (KEY_USAGE_MAX_RANGE_DAYS, SettingKind::Int),
    (KEY_ANALYTICS_HOUR_MAX_WINDOW_SECS, SettingKind::Int),
    (KEY_CATALOG_WINDOW_HOURS, SettingKind::Int),
    (KEY_UPTIME_WINDOW_DAYS, SettingKind::Int),
    (KEY_INGRESS_LINES_MAX, SettingKind::Int),
    (KEY_API_KEY_PREFIX, SettingKind::Str),
    (KEY_PRICE_AUTO_SYNC_ENABLED, SettingKind::Bool),
    (KEY_PRICE_SYNC_INTERVAL_HOURS, SettingKind::Int),
    (KEY_CATALOG_AUTO_SYNC_ENABLED, SettingKind::Bool),
    (KEY_CATALOG_SYNC_INTERVAL_HOURS, SettingKind::Int),
    (KEY_PROTOCOL_CONVERSION_ENABLED, SettingKind::Bool),
    (KEY_EXPOSE_UPSTREAM_MODEL, SettingKind::Bool),
    (KEY_USAGE_ANALYTICS_PUBLIC, SettingKind::Bool),
    (KEY_LANDING_ENABLED, SettingKind::Bool),
    (KEY_ECOSYSTEM_PUBLIC, SettingKind::Bool),
    (KEY_RANKINGS_PUBLIC, SettingKind::Bool),
    (KEY_MODELS_PUBLIC, SettingKind::Bool),
    (KEY_SITE_AVATAR_URL, SettingKind::Str),
    // MOSCOVIUM_V1 D2(令⑦):兑换码获取地址/说明(146 播种空串)
    (KEY_REDEEM_CODE_URL, SettingKind::Str),
    (KEY_REDEEM_CODE_NOTE, SettingKind::Str),
    (KEY_PAYMENT_CHECKOUT_GUARD_BYPASSED, SettingKind::Bool),
    (KEY_TOPUP_ENABLED, SettingKind::Bool),
    (KEY_WITHDRAW_ENABLED, SettingKind::Bool),
    (KEY_WALLET_HOLD_ENABLED, SettingKind::Bool),
    (KEY_WALLET_HOLD_TTL_SECS, SettingKind::Int),
    (KEY_PAYMENT_ORDER_TTL_SECS, SettingKind::Int),
    // WO-156:支付风控四键
    (KEY_PAYMENT_MAX_PENDING_ORDERS, SettingKind::Int),
    (KEY_PAYMENT_CREATE_RPM, SettingKind::Int),
    (KEY_PAYMENT_NOTIFY_RPM, SettingKind::Int),
    (KEY_PAYMENT_DAILY_LIMIT_USD, SettingKind::Int),
    (KEY_PAYMENT_TOPUP_MIN_USD, SettingKind::Int),
    (KEY_PAYMENT_TOPUP_MAX_USD, SettingKind::Int),
    (KEY_PAYMENT_REQUEST_TIMEOUT_SECS, SettingKind::Int),
    (KEY_PAYMENT_CNY_PER_USD_MICROS, SettingKind::Int),
    // WO-119 令①(148 播种):社群群组 JSON 串;值域由 `normalize_community_groups` 收口。
    (KEY_COMMUNITY_GROUPS, SettingKind::Str),
    // WO-162 令⑤(gen 12 播种):公共页脚四键(启停 + 简介 + 链接组 + 法务行)
    (KEY_FOOTER_ENABLED, SettingKind::Bool),
    (KEY_FOOTER_TAGLINE, SettingKind::Str),
    (KEY_FOOTER_LINKS, SettingKind::Str),
    (KEY_FOOTER_LEGAL, SettingKind::Str),
    // WO-141 令⑤:响应压缩开关(gzip/brotli;默认启用;进程内缓存热路径零 DB)
    (KEY_RESPONSE_COMPRESSION_ENABLED, SettingKind::Bool),
    // FENCE_V2:公共安全围栏总开关(默认关)与三个违法违规规则组(默认开)
    (KEY_SECURITY_FENCE_ENABLED, SettingKind::Bool),
    (KEY_SECURITY_FENCE_MALWARE, SettingKind::Bool),
    (KEY_SECURITY_FENCE_FRAUD_ABUSE, SettingKind::Bool),
    (KEY_SECURITY_FENCE_PROHIBITED_MATERIAL, SettingKind::Bool),
    (KEY_SECURITY_FENCE_DEFENSIVE_EXEMPT, SettingKind::Bool),
    (KEY_SECURITY_FENCE_RULES, SettingKind::Str),
    (KEY_SECURITY_FENCE_TEMPLATE_ZH, SettingKind::Str),
    (KEY_SECURITY_FENCE_TEMPLATE_EN, SettingKind::Str),
    // WO-164 令③⑦:调试模式四键 + 法务四键
    (KEY_DEBUG_CAPTURE_ENABLED, SettingKind::Bool),
    (KEY_DEBUG_CAPTURE_LIMIT, SettingKind::Int),
    (KEY_DEBUG_CAPTURE_BODY_MAX_KB, SettingKind::Int),
    (KEY_DEBUG_CAPTURE_TOTAL_MB, SettingKind::Int),
    (KEY_LEGAL_PRIVACY_ENABLED, SettingKind::Bool),
    (KEY_LEGAL_TERMS_ENABLED, SettingKind::Bool),
    (KEY_LEGAL_PRIVACY_CONTENT, SettingKind::Str),
    (KEY_LEGAL_TERMS_CONTENT, SettingKind::Str),
    // T13:按表归档阈值七键。
    (KEY_ARCHIVE_CALL_LOGS_ROWS, SettingKind::Int),
    (KEY_ARCHIVE_WALLET_TX_ROWS, SettingKind::Int),
    (KEY_ARCHIVE_QUOTA_USAGE_ROWS, SettingKind::Int),
    (KEY_ARCHIVE_LOW_WATER_PCT, SettingKind::Int),
    (KEY_ARCHIVE_BATCH_ROWS, SettingKind::Int),
];

pub const GATEWAY_NUMERIC_BOUNDS: [&NumericBound; 55] = {
    use NumericBound as B;
    [
        &B {
            key: KEY_MAX_API_KEYS_PER_USER,
            min: MAX_API_KEYS_MIN,
            max: MAX_API_KEYS_MAX,
            seed: MAX_API_KEYS_DEFAULT,
        },
        &B {
            key: KEY_UPSTREAM_REQUEST_TIMEOUT_SECS,
            min: UPSTREAM_REQUEST_TIMEOUT_MIN,
            max: UPSTREAM_REQUEST_TIMEOUT_MAX,
            seed: UPSTREAM_REQUEST_TIMEOUT_DEFAULT,
        },
        &B {
            key: KEY_UPSTREAM_LIST_TIMEOUT_SECS,
            min: UPSTREAM_LIST_TIMEOUT_MIN,
            max: UPSTREAM_LIST_TIMEOUT_MAX,
            seed: UPSTREAM_LIST_TIMEOUT_DEFAULT,
        },
        &B {
            key: KEY_STREAM_IDLE_TIMEOUT_SECS,
            min: STREAM_IDLE_TIMEOUT_MIN,
            max: STREAM_IDLE_TIMEOUT_MAX,
            seed: STREAM_IDLE_TIMEOUT_DEFAULT,
        },
        &B {
            key: KEY_LEG_COOLDOWN_SECS,
            min: LEG_COOLDOWN_MIN,
            max: LEG_COOLDOWN_MAX,
            seed: LEG_COOLDOWN_DEFAULT,
        },
        &B {
            key: KEY_UPSTREAM_ATTEMPT_CAP,
            min: UPSTREAM_ATTEMPT_CAP_MIN,
            max: UPSTREAM_ATTEMPT_CAP_MAX,
            seed: UPSTREAM_ATTEMPT_CAP_DEFAULT,
        },
        &B {
            key: KEY_UPSTREAM_CONNECT_TIMEOUT_SECS,
            min: UPSTREAM_CONNECT_TIMEOUT_MIN,
            max: UPSTREAM_CONNECT_TIMEOUT_MAX,
            seed: UPSTREAM_CONNECT_TIMEOUT_DEFAULT,
        },
        &B {
            key: KEY_BODY_LIMIT_MB_GATEWAY,
            min: BODY_LIMIT_MB_GATEWAY_MIN,
            max: BODY_LIMIT_MB_GATEWAY_MAX,
            seed: BODY_LIMIT_MB_GATEWAY_DEFAULT,
        },
        &B {
            key: KEY_BODY_LIMIT_MB_API,
            min: BODY_LIMIT_MB_API_MIN,
            max: BODY_LIMIT_MB_API_MAX,
            seed: BODY_LIMIT_MB_API_DEFAULT,
        },
        &B {
            key: KEY_BATCH_LIMIT,
            min: BATCH_LIMIT_MIN,
            max: BATCH_LIMIT_MAX,
            seed: BATCH_LIMIT_DEFAULT,
        },
        &B {
            key: KEY_PAGE_SIZE_MAX,
            min: PAGE_SIZE_MAX_MIN,
            max: PAGE_SIZE_MAX_MAX,
            seed: PAGE_SIZE_MAX_DEFAULT,
        },
        &B {
            key: KEY_GROUP_SUMMARY_LIMIT,
            min: GROUP_SUMMARY_LIMIT_MIN,
            max: GROUP_SUMMARY_LIMIT_MAX,
            seed: GROUP_SUMMARY_LIMIT_DEFAULT,
        },
        &B {
            key: KEY_BY_MODEL_LIMIT,
            min: BY_MODEL_LIMIT_MIN,
            max: BY_MODEL_LIMIT_MAX,
            seed: BY_MODEL_LIMIT_DEFAULT,
        },
        &B {
            key: KEY_USAGE_MAX_RANGE_DAYS,
            min: USAGE_MAX_RANGE_DAYS_MIN,
            max: USAGE_MAX_RANGE_DAYS_MAX,
            seed: USAGE_MAX_RANGE_DAYS_DEFAULT,
        },
        &B {
            key: KEY_PAYMENT_ORDER_TTL_SECS,
            min: PAYMENT_ORDER_TTL_MIN,
            max: PAYMENT_ORDER_TTL_MAX,
            seed: PAYMENT_ORDER_TTL_DEFAULT,
        },
        &B {
            key: KEY_WALLET_HOLD_TTL_SECS,
            min: WALLET_HOLD_TTL_MIN,
            max: WALLET_HOLD_TTL_MAX,
            seed: WALLET_HOLD_TTL_DEFAULT,
        },
        &B {
            key: KEY_PAYMENT_TOPUP_MIN_USD,
            min: PAYMENT_TOPUP_MIN_MIN,
            max: PAYMENT_TOPUP_MIN_MAX,
            seed: PAYMENT_TOPUP_MIN_DEFAULT,
        },
        &B {
            key: KEY_PAYMENT_TOPUP_MAX_USD,
            min: PAYMENT_TOPUP_MAX_MIN,
            max: PAYMENT_TOPUP_MAX_MAX,
            seed: PAYMENT_TOPUP_MAX_DEFAULT,
        },
        &B {
            key: KEY_PAYMENT_REQUEST_TIMEOUT_SECS,
            min: PAYMENT_REQUEST_TIMEOUT_MIN,
            max: PAYMENT_REQUEST_TIMEOUT_MAX,
            seed: PAYMENT_REQUEST_TIMEOUT_DEFAULT,
        },
        &B {
            key: KEY_PAYMENT_CNY_PER_USD_MICROS,
            min: PAYMENT_CNY_RATE_MIN,
            max: PAYMENT_CNY_RATE_MAX,
            seed: PAYMENT_CNY_RATE_DEFAULT,
        },
        // ── PRASEODYMIUM_V1 D3(ADR-P2):弹性参数键组 ──
        // 冷却地板键 = 既有 KEY_LEG_COOLDOWN_SECS(别名读法
        // `resilience_cooldown_floor_secs` 读同一行,不重复登记)。
        &B {
            key: KEY_RESILIENCE_BACKOFF_MULTIPLIER_PERMILLE,
            min: RESILIENCE_BACKOFF_MULTIPLIER_MIN,
            max: RESILIENCE_BACKOFF_MULTIPLIER_MAX,
            seed: RESILIENCE_BACKOFF_MULTIPLIER_DEFAULT,
        },
        &B {
            key: KEY_RESILIENCE_BACKOFF_CAP_SECS,
            min: RESILIENCE_BACKOFF_CAP_MIN,
            max: RESILIENCE_BACKOFF_CAP_MAX,
            seed: RESILIENCE_BACKOFF_CAP_DEFAULT,
        },
        &B {
            key: KEY_RESILIENCE_MAX_COOLDOWNS,
            min: RESILIENCE_MAX_COOLDOWNS_MIN,
            max: RESILIENCE_MAX_COOLDOWNS_MAX,
            seed: RESILIENCE_MAX_COOLDOWNS_DEFAULT,
        },
        &B {
            key: KEY_RESILIENCE_FAILURE_THRESHOLD,
            min: RESILIENCE_FAILURE_THRESHOLD_MIN,
            max: RESILIENCE_FAILURE_THRESHOLD_MAX,
            seed: RESILIENCE_FAILURE_THRESHOLD_DEFAULT,
        },
        &B {
            key: KEY_RESILIENCE_HALF_OPEN_PROBES,
            min: RESILIENCE_HALF_OPEN_PROBES_MIN,
            max: RESILIENCE_HALF_OPEN_PROBES_MAX,
            seed: RESILIENCE_HALF_OPEN_PROBES_DEFAULT,
        },
        // PLATINUM_V2 D7(ADR-PT-08):错误率滑动窗(0 = 关闭 = 回滚位)
        &B {
            key: KEY_RESILIENCE_ERROR_RATE_WINDOW_SECS,
            min: RESILIENCE_ERROR_RATE_WINDOW_MIN,
            max: RESILIENCE_ERROR_RATE_WINDOW_MAX,
            seed: RESILIENCE_ERROR_RATE_WINDOW_DEFAULT,
        },
        &B {
            key: KEY_RESILIENCE_ERROR_RATE_MIN_SAMPLES,
            min: RESILIENCE_ERROR_RATE_MIN_SAMPLES_MIN,
            max: RESILIENCE_ERROR_RATE_MIN_SAMPLES_MAX,
            seed: RESILIENCE_ERROR_RATE_MIN_SAMPLES_DEFAULT,
        },
        &B {
            key: KEY_RESILIENCE_ERROR_RATE_THRESHOLD_PERMILLE,
            min: RESILIENCE_ERROR_RATE_THRESHOLD_MIN,
            max: RESILIENCE_ERROR_RATE_THRESHOLD_MAX,
            seed: RESILIENCE_ERROR_RATE_THRESHOLD_DEFAULT,
        },
        &B {
            key: KEY_RETRY_SAME_LEG_MAX,
            min: RETRY_SAME_LEG_MAX_MIN,
            max: RETRY_SAME_LEG_MAX_MAX,
            seed: RETRY_SAME_LEG_MAX_DEFAULT,
        },
        &B {
            key: KEY_RETRY_TOTAL_TIME_BUDGET_MS,
            min: RETRY_TOTAL_TIME_BUDGET_MIN,
            max: RETRY_TOTAL_TIME_BUDGET_MAX,
            seed: RETRY_TOTAL_TIME_BUDGET_DEFAULT,
        },
        &B {
            key: KEY_CAPACITY_QUEUE_WAIT_MS,
            min: CAPACITY_QUEUE_WAIT_MIN,
            max: CAPACITY_QUEUE_WAIT_MAX,
            seed: CAPACITY_QUEUE_WAIT_DEFAULT,
        },
        &B {
            key: KEY_CAPACITY_QUEUE_MAX_WAITERS,
            min: CAPACITY_QUEUE_MAX_WAITERS_MIN,
            max: CAPACITY_QUEUE_MAX_WAITERS_MAX,
            seed: CAPACITY_QUEUE_MAX_WAITERS_DEFAULT,
        },
        &B {
            key: KEY_CAPACITY_BUSY_TTL_SECS,
            min: CAPACITY_BUSY_TTL_MIN,
            max: CAPACITY_BUSY_TTL_MAX,
            seed: CAPACITY_BUSY_TTL_DEFAULT,
        },
        &B {
            key: KEY_REMATCH_MAX_ATTEMPTS,
            min: REMATCH_MAX_ATTEMPTS_MIN,
            max: REMATCH_MAX_ATTEMPTS_MAX,
            seed: REMATCH_MAX_ATTEMPTS_DEFAULT,
        },
        &B {
            key: KEY_ATTRIBUTION_RULES_ENABLED,
            min: ATTRIBUTION_RULES_ENABLED_MIN,
            max: ATTRIBUTION_RULES_ENABLED_MAX,
            seed: ATTRIBUTION_RULES_ENABLED_DEFAULT,
        },
        &B {
            key: KEY_BILLING_BILL_ESTIMATED_USAGE,
            min: BILLING_BILL_ESTIMATED_USAGE_MIN,
            max: BILLING_BILL_ESTIMATED_USAGE_MAX,
            seed: BILLING_BILL_ESTIMATED_USAGE_DEFAULT,
        },
        &B {
            key: KEY_DECISION_SAMPLE_RATE_PERMILLE,
            min: DECISION_SAMPLE_RATE_MIN,
            max: DECISION_SAMPLE_RATE_MAX,
            seed: DECISION_SAMPLE_RATE_DEFAULT,
        },
        // HYDRARGYUM_V1 D4(令① / L-12/L-16):原三枚代码常量升格为可管设置键
        &B {
            key: KEY_ANALYTICS_HOUR_MAX_WINDOW_SECS,
            min: ANALYTICS_HOUR_MAX_WINDOW_SECS_MIN,
            max: ANALYTICS_HOUR_MAX_WINDOW_SECS_MAX,
            seed: ANALYTICS_HOUR_MAX_WINDOW_SECS_DEFAULT,
        },
        // UNTRITRIUM 批4(令⑫a):目录面指标窗小时化,接替 catalog_window_days
        &B {
            key: KEY_CATALOG_WINDOW_HOURS,
            min: CATALOG_WINDOW_HOURS_MIN,
            max: CATALOG_WINDOW_HOURS_MAX,
            seed: CATALOG_WINDOW_HOURS_DEFAULT,
        },
        &B {
            key: KEY_INGRESS_LINES_MAX,
            min: INGRESS_LINES_MAX_MIN,
            max: INGRESS_LINES_MAX_MAX,
            seed: INGRESS_LINES_MAX_DEFAULT,
        },
        // IODINE_V1 D1(第八十三次业主令①):Uptime 窗口
        &B {
            key: KEY_UPTIME_WINDOW_DAYS,
            min: UPTIME_WINDOW_DAYS_MIN,
            max: UPTIME_WINDOW_DAYS_MAX,
            seed: UPTIME_WINDOW_DAYS_DEFAULT,
        },
        &B {
            key: KEY_PRICE_SYNC_INTERVAL_HOURS,
            min: PRICE_SYNC_INTERVAL_HOURS_MIN,
            max: PRICE_SYNC_INTERVAL_HOURS_MAX,
            seed: PRICE_SYNC_INTERVAL_HOURS_DEFAULT,
        },
        &B {
            key: KEY_CATALOG_SYNC_INTERVAL_HOURS,
            min: CATALOG_SYNC_INTERVAL_HOURS_MIN,
            max: CATALOG_SYNC_INTERVAL_HOURS_MAX,
            seed: CATALOG_SYNC_INTERVAL_HOURS_DEFAULT,
        },
        &B {
            key: KEY_PAYMENT_MAX_PENDING_ORDERS,
            min: PAYMENT_MAX_PENDING_ORDERS_MIN,
            max: PAYMENT_MAX_PENDING_ORDERS_MAX,
            seed: PAYMENT_MAX_PENDING_ORDERS_DEFAULT,
        },
        &B {
            key: KEY_PAYMENT_CREATE_RPM,
            min: PAYMENT_CREATE_RPM_MIN,
            max: PAYMENT_CREATE_RPM_MAX,
            seed: PAYMENT_CREATE_RPM_DEFAULT,
        },
        &B {
            key: KEY_PAYMENT_NOTIFY_RPM,
            min: PAYMENT_NOTIFY_RPM_MIN,
            max: PAYMENT_NOTIFY_RPM_MAX,
            seed: PAYMENT_NOTIFY_RPM_DEFAULT,
        },
        &B {
            key: KEY_PAYMENT_DAILY_LIMIT_USD,
            min: PAYMENT_DAILY_LIMIT_USD_MIN,
            max: PAYMENT_DAILY_LIMIT_USD_MAX,
            seed: PAYMENT_DAILY_LIMIT_USD_DEFAULT,
        },
        &B {
            key: KEY_DEBUG_CAPTURE_LIMIT,
            min: DEBUG_CAPTURE_LIMIT_MIN,
            max: DEBUG_CAPTURE_LIMIT_MAX,
            seed: DEBUG_CAPTURE_LIMIT_DEFAULT,
        },
        &B {
            key: KEY_DEBUG_CAPTURE_BODY_MAX_KB,
            min: DEBUG_CAPTURE_BODY_MAX_KB_MIN,
            max: DEBUG_CAPTURE_BODY_MAX_KB_MAX,
            seed: DEBUG_CAPTURE_BODY_MAX_KB_DEFAULT,
        },
        &B {
            key: KEY_DEBUG_CAPTURE_TOTAL_MB,
            min: DEBUG_CAPTURE_TOTAL_MB_MIN,
            max: DEBUG_CAPTURE_TOTAL_MB_MAX,
            seed: DEBUG_CAPTURE_TOTAL_MB_DEFAULT,
        },
        &B {
            key: KEY_ARCHIVE_CALL_LOGS_ROWS,
            min: ARCHIVE_ROWS_MIN,
            max: ARCHIVE_ROWS_MAX,
            seed: ARCHIVE_ROWS_DEFAULT,
        },
        &B {
            key: KEY_ARCHIVE_WALLET_TX_ROWS,
            min: ARCHIVE_ROWS_MIN,
            max: ARCHIVE_ROWS_MAX,
            seed: ARCHIVE_ROWS_DEFAULT,
        },
        &B {
            key: KEY_ARCHIVE_QUOTA_USAGE_ROWS,
            min: ARCHIVE_ROWS_MIN,
            max: ARCHIVE_ROWS_MAX,
            seed: ARCHIVE_QUOTA_USAGE_ROWS_DEFAULT,
        },
        &B {
            key: KEY_ARCHIVE_LOW_WATER_PCT,
            min: ARCHIVE_LOW_WATER_MIN,
            max: ARCHIVE_LOW_WATER_MAX,
            seed: ARCHIVE_LOW_WATER_DEFAULT,
        },
        &B {
            key: KEY_ARCHIVE_BATCH_ROWS,
            min: ARCHIVE_BATCH_MIN,
            max: ARCHIVE_BATCH_MAX,
            seed: ARCHIVE_BATCH_DEFAULT,
        },
    ]
};

/// 全谱数值键查表(网关域 ∪ 身份域)。
pub fn numeric_bound(key: &str) -> Option<&'static NumericBound> {
    GATEWAY_NUMERIC_BOUNDS
        .into_iter()
        .find(|b| b.key == key)
        .or_else(|| hermes_router_account::settings::bound_for(key))
}

/// PUT 域校验单源(越界 = Err(可读域串))。
/// 未登记键视为编程错误:新增数值键必须先入登记表,否则 PUT 直接拒绝
/// (而非静默放行 → 落库后 reader 又按缺省钳制的「已保存但值不对」形态)。
pub fn check_numeric_bound(key: &str, v: i64) -> Result<(), String> {
    match numeric_bound(key) {
        Some(b) if b.accepts(v) => Ok(()),
        Some(b) => Err(format!("{key} must be between {} and {}", b.min, b.max)),
        None => Err(format!("{key} has no registered numeric bound")),
    }
}

/// `GET /admin/settings` 的 `bounds` 快照(前端文案插值唯一来源)。
pub fn numeric_bounds_json() -> serde_json::Value {
    let mut map = serde_json::Map::new();
    for b in GATEWAY_NUMERIC_BOUNDS
        .into_iter()
        .chain(hermes_router_account::settings::NUMERIC_BOUNDS)
    {
        // 线上契约键名维持 `default`(前端 useSettingsBounds 消费;OBSIDIAN D5
        // 仅改 Rust 字段名 ⇒ 出厂预置值,不再是读时回落值)
        map.insert(
            b.key.to_string(),
            serde_json::json!({ "min": b.min, "max": b.max, "default": b.seed }),
        );
    }
    serde_json::Value::Object(map)
}

/// D6.1「启动生效档」键清单(装配期读一次;PUT 成功响应据此附 `restart_required`)。
/// 三项 = axum `DefaultBodyLimit` 路由层静态件 ×2 + reqwest Client `connect_timeout` ×1。
pub const RESTART_REQUIRED_KEYS: [&str; 3] = [
    KEY_BODY_LIMIT_MB_GATEWAY,
    KEY_BODY_LIMIT_MB_API,
    KEY_UPSTREAM_CONNECT_TIMEOUT_SECS,
];

/// 每用户 API 密钥上限:缺行/解析失败回退缺省,并钳制到合法区间。
pub async fn max_api_keys_per_user(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    let raw = get(pool, KEY_MAX_API_KEYS_PER_USER)
        .await?
        .unwrap_or_default();
    let parsed = raw.trim().parse::<i64>().unwrap_or(MAX_API_KEYS_DEFAULT);
    Ok(parsed.clamp(MAX_API_KEYS_MIN, MAX_API_KEYS_MAX))
}

// ─── 功能四开关(RECTIFY_V3 D4/D6)—— ATLAS_V1 D10 起实现收归 account::settings ──
// 本段旧双实现(键名常量/bool_setting/四读取函数)已退役:见文件头 re-export。

/// 布尔开关的规范序列化形态(管理端 PUT 校验同源)。
pub fn canonical_bool(v: bool) -> &'static str {
    if v {
        "true"
    } else {
        "false"
    }
}

// ─── APOGEE_V1 D5(D-3):受信代理 CIDR 设置键化(运行时唯一事实源)──────────
//
// 缺省 = 空;首次播种链取 env `HERMES_ROUTER_TRUSTED_PROXIES`(compose 网段串),
// 此后 env 降级为纯播种源。PUT 逐条校验(任一非法 → 400
// `invalid_trusted_proxy_cidr`),成功后 `HttpAuth::rebuild_trusted` 热重建
// (Arc 快照换页,iam 投影实例同源即时生效)。
//
// VANTAGE_V1 D10:旧「`/v1/models` 目录开放单开关」键与读取函数整体退役
// —— 目录可见集恒等于订阅计划所含模型,系统不再存在目录访问配置位
// (不变量 V16;审计 VX8 臂已反转禁回潮)。

/// 设置键原始值读取(缺行 = None → 播种链)。
pub async fn trusted_proxy_cidrs(pool: &SqlitePool) -> Result<Option<String>, sqlx::Error> {
    get(
        pool,
        hermes_router_account::settings::KEY_TRUSTED_PROXY_CIDRS,
    )
    .await
}

/// 解析 + 严格校验(写侧与启动播种共用;任一非法条目返回该条目文本)。
pub fn parse_trusted_proxy_list(
    raw: &str,
) -> Result<Vec<hermes_core_primitives::net::Cidr>, String> {
    let mut out = Vec::new();
    for item in hermes_router_account::settings::split_cidr_list(raw) {
        match hermes_core_primitives::net::Cidr::parse(&item) {
            Some(c) => out.push(c),
            None => return Err(item),
        }
    }
    Ok(out)
}

// ─── API 密钥前缀(PORTAL_V3 D10)────────────────────────────────────────────

/// 设置键:API 密钥前缀(默认 sk;仅影响此后生成的密钥,存量密钥零兼容)
pub const KEY_API_KEY_PREFIX: &str = "api_key_prefix";
/// 前缀缺省值(缺行/值损坏时回退;迁移 017 播种同值)
pub const API_KEY_PREFIX_DEFAULT: &str = "sk";
/// 前缀合法形态:1-8 字符,小写字母开头,仅小写字母/数字(管理端 PUT 校验同源)
pub const API_KEY_PREFIX_PATTERN: &str = "^[a-z][a-z0-9]{0,7}$";

/// API 密钥前缀读取:缺行/损坏一律回缺省(容错纪律同四开关)。
/// 读路径不做进程内缓存——管理员改前缀后下一次创建密钥即生效。
pub async fn api_key_prefix(pool: &SqlitePool) -> Result<String, sqlx::Error> {
    let raw = get(pool, KEY_API_KEY_PREFIX).await?.unwrap_or_default();
    let trimmed = raw.trim();
    if is_valid_api_key_prefix(trimmed) {
        Ok(trimmed.to_string())
    } else {
        Ok(API_KEY_PREFIX_DEFAULT.to_string())
    }
}

/// 前缀形态校验(单测与端点校验共用单一来源;正则等价手工判定,免 regex 依赖)
pub fn is_valid_api_key_prefix(prefix: &str) -> bool {
    let bytes = prefix.as_bytes();
    let first = match bytes.first() {
        Some(b) => *b,
        None => return false,
    };
    if !first.is_ascii_lowercase() {
        return false;
    }
    prefix.len() <= 8
        && bytes[1..]
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

// ─── PLATINUM_V2 D3/D4:目录/价格自动同步(出厂关闭)──────────────────────────
// 新语义默认 false = 存量行为零漂移;管理员显式开启后按间隔执行。
pub const KEY_PRICE_AUTO_SYNC_ENABLED: &str = "price_auto_sync_enabled";
pub const PRICE_AUTO_SYNC_ENABLED_DEFAULT: bool = false;
pub const KEY_PRICE_SYNC_INTERVAL_HOURS: &str = "price_sync_interval_hours";
pub const PRICE_SYNC_INTERVAL_HOURS_DEFAULT: i64 = 6;
pub const PRICE_SYNC_INTERVAL_HOURS_MIN: i64 = 1;
pub const PRICE_SYNC_INTERVAL_HOURS_MAX: i64 = 168;
pub const KEY_CATALOG_AUTO_SYNC_ENABLED: &str = "catalog_auto_sync_enabled";
pub const CATALOG_AUTO_SYNC_ENABLED_DEFAULT: bool = false;
pub const KEY_CATALOG_SYNC_INTERVAL_HOURS: &str = "catalog_sync_interval_hours";
pub const CATALOG_SYNC_INTERVAL_HOURS_DEFAULT: i64 = 24;
pub const CATALOG_SYNC_INTERVAL_HOURS_MIN: i64 = 1;
pub const CATALOG_SYNC_INTERVAL_HOURS_MAX: i64 = 720;

pub async fn price_auto_sync_enabled(pool: &SqlitePool) -> Result<bool, ConfigError> {
    hermes_router_account::settings::bool_setting(pool, KEY_PRICE_AUTO_SYNC_ENABLED).await
}

pub async fn price_sync_interval_hours(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    bounded_int_setting(
        pool,
        KEY_PRICE_SYNC_INTERVAL_HOURS,
        PRICE_SYNC_INTERVAL_HOURS_DEFAULT,
        PRICE_SYNC_INTERVAL_HOURS_MIN,
        PRICE_SYNC_INTERVAL_HOURS_MAX,
    )
    .await
}

pub async fn catalog_auto_sync_enabled(pool: &SqlitePool) -> Result<bool, ConfigError> {
    hermes_router_account::settings::bool_setting(pool, KEY_CATALOG_AUTO_SYNC_ENABLED).await
}

pub async fn catalog_sync_interval_hours(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    bounded_int_setting(
        pool,
        KEY_CATALOG_SYNC_INTERVAL_HOURS,
        CATALOG_SYNC_INTERVAL_HOURS_DEFAULT,
        CATALOG_SYNC_INTERVAL_HOURS_MIN,
        CATALOG_SYNC_INTERVAL_HOURS_MAX,
    )
    .await
}

// ─── 对外推理线路(STRATUM_V1 D8,业主要求⑦「接入方式支持管理员添加线路」)────
//
// **与 `INGRESS_LEGS` 正交**:腿 = 协议方言入口路径(编译期单源,与路由装配同吃
// 一张表);线路 = 本实例对客户端暴露的 **origin**(反代/多域名/自建场景)。
// 服务端**不猜**调用 origin(反代下必错),故这里只登记「运维已确认对外可用的入口」,
// 由 `/public/config` 与本次请求 origin 求并集下发。
//
// CHROMA_V1 D4(业主要求④「支持启用、停用」)兑现了当年记在下面的例外条件:
// 逐行属性一旦出现,载体就该是表 —— 本文件因此只留**纯形状函数**,仓储见 db/ingress_lines.rs。

/// 对外接入地址的展示名上限(CHROMIUM_V1 D5/业主 R4「支持名称」)。
/// 纯展示字段 ⇒ 只限长度,不进唯一性约束(允许多条同名:名称不是身份)。
pub const INGRESS_LINE_NAME_MAX: usize = 64;

/// 单条线路合法形态 = `http(s)://host[:port]`,**不得带路径**(路径属腿,不属线路)。
pub fn is_valid_ingress_line(line: &str) -> bool {
    let rest = match line
        .strip_prefix("https://")
        .or_else(|| line.strip_prefix("http://"))
    {
        Some(r) => r,
        None => return false,
    };
    !rest.is_empty() && !rest.contains('/') && !rest.chars().any(char::is_whitespace)
}

/// 多值串 → 归一 origin 清单(去空/去重/去尾斜杠,保序)。
pub fn parse_ingress_lines(raw: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for part in raw.split([',', '\n', '\r']) {
        let v = part.trim().trim_end_matches('/');
        if v.is_empty() || out.iter().any(|seen| seen == v) {
            continue;
        }
        out.push(v.to_string());
    }
    out
}

// 线路的**读**已随 CHROMA_V1 D4 迁到 `db::ingress_lines`(实体表);
// 本文件仅保留 origin 形状校验与多值串归一(一套口径,搬运钩子与批量入口共用)。

// ─── 品牌名(CRAFT_V1 D11)—— ATLAS_V1 D10 起实现收归 account::settings ──────
// 键名/缺省/读取与校验见文件头 re-export 与 account::settings(单一来源);
// 网关侧仅保留展示常量引用与管理端校验入口。

// ─── 协议转换开关(CALIBER_V1 D7)────────────────────────────────────────────

/// 设置键:协议转换开关。当前 `system_settings` 种子 = `true`(缺省开启);
/// NOVA_V1 D4 语义收窄:停用时推理入口仅路由「入口方言 ∈ 提供商有效集」的原生
/// 候选(egress = 入口方言,原生直连);启用后任意入口经 canonical 转换
/// (egress = 有效集首项)。「/v1/models 按协议族过滤」的旧语义随 VERTEX_V1 D1
/// 能力无关化(V9)退役。
pub const KEY_PROTOCOL_CONVERSION_ENABLED: &str = "protocol_conversion_enabled";
/// 预置停用(迁移 020 播种值;OBSIDIAN D5 起仅作播种对账锚点,不再是读时回落)
pub const PROTOCOL_CONVERSION_DEFAULT: bool = false;

/// 协议转换开关读取(OBSIDIAN D5:预置行直取;缺行/非法值 = `ConfigError` →
/// 500,不再静默回停用);读路径不做进程内缓存——管理员切换后下一次调用即生效。
pub async fn protocol_conversion_enabled(pool: &SqlitePool) -> Result<bool, ConfigError> {
    hermes_router_account::settings::bool_setting(pool, KEY_PROTOCOL_CONVERSION_ENABLED).await
}

// ─── CADMIUM_V1 R8(上游身份回显开关)────────────────────────────────────────

/// 设置键:是否在推理响应头回显 `X-Upstream-Model`(047 播种 false)。
/// 缺省停用 = 拓扑与经营信息不外泄(转售/多租户形态下「谁在应答」是商业秘密);
/// 打开后仅非流式响应携该头(流式身份需第二枚槽,登记在册)。
pub const KEY_EXPOSE_UPSTREAM_MODEL: &str = "expose_upstream_model";

/// 读取(与 `protocol_conversion_enabled` 同规:预置行直取,缺行/非法值 = 500 fail-closed)。
pub async fn expose_upstream_model(pool: &SqlitePool) -> Result<bool, ConfigError> {
    hermes_router_account::settings::bool_setting(pool, KEY_EXPOSE_UPSTREAM_MODEL).await
}

// ─── FENCE_V2(公共安全围栏:默认关闭,仅违法违规规则组)─────────────────────

/// 公共安全围栏总开关。**默认关闭**;管理员显式开启后才按组执行拒绝。
pub const KEY_SECURITY_FENCE_ENABLED: &str = "security_fence_enabled";
pub const SECURITY_FENCE_ENABLED_DEFAULT: bool = false;
/// 违法违规规则组开关(仅在总开关开启时生效;默认全部勾选,管理员可逐组关闭)。
pub const KEY_SECURITY_FENCE_MALWARE: &str = "security_fence_malware";
pub const KEY_SECURITY_FENCE_FRAUD_ABUSE: &str = "security_fence_fraud_abuse";
pub const KEY_SECURITY_FENCE_PROHIBITED_MATERIAL: &str = "security_fence_prohibited_material";
pub const SECURITY_FENCE_RULE_GROUP_DEFAULT: bool = true;
/// 管理员可配置的规则列表（JSON 数组：id/group/pattern/enabled）。
pub const KEY_SECURITY_FENCE_RULES: &str = "security_fence_rules";
/// 管理员可配置的拒绝文案（中/英）。
pub const KEY_SECURITY_FENCE_TEMPLATE_ZH: &str = "security_fence_template_zh";
pub const KEY_SECURITY_FENCE_TEMPLATE_EN: &str = "security_fence_template_en";
/// 是否启用防御/安全研究语境豁免（默认 true）。
pub const KEY_SECURITY_FENCE_DEFENSIVE_EXEMPT: &str = "security_fence_defensive_exempt";
pub const SECURITY_FENCE_DEFENSIVE_EXEMPT_DEFAULT: bool = true;

/// 读取总开关。存量库缺行时回落出厂默认(false),不因未播种而阻断启动。
pub async fn security_fence_enabled(pool: &crate::db::DbPool) -> Result<bool, ConfigError> {
    match bool_setting(pool, KEY_SECURITY_FENCE_ENABLED).await {
        Ok(v) => Ok(v),
        Err(ConfigError::Missing(_)) => Ok(SECURITY_FENCE_ENABLED_DEFAULT),
        Err(e) => Err(e),
    }
}

pub async fn security_fence_malware(pool: &crate::db::DbPool) -> Result<bool, ConfigError> {
    match bool_setting(pool, KEY_SECURITY_FENCE_MALWARE).await {
        Ok(v) => Ok(v),
        Err(ConfigError::Missing(_)) => Ok(SECURITY_FENCE_RULE_GROUP_DEFAULT),
        Err(e) => Err(e),
    }
}

pub async fn security_fence_fraud_abuse(pool: &crate::db::DbPool) -> Result<bool, ConfigError> {
    match bool_setting(pool, KEY_SECURITY_FENCE_FRAUD_ABUSE).await {
        Ok(v) => Ok(v),
        Err(ConfigError::Missing(_)) => Ok(SECURITY_FENCE_RULE_GROUP_DEFAULT),
        Err(e) => Err(e),
    }
}

pub async fn security_fence_prohibited_material(
    pool: &crate::db::DbPool,
) -> Result<bool, ConfigError> {
    match bool_setting(pool, KEY_SECURITY_FENCE_PROHIBITED_MATERIAL).await {
        Ok(v) => Ok(v),
        Err(ConfigError::Missing(_)) => Ok(SECURITY_FENCE_RULE_GROUP_DEFAULT),
        Err(e) => Err(e),
    }
}

pub async fn security_fence_defensive_exempt(
    pool: &crate::db::DbPool,
) -> Result<bool, ConfigError> {
    match bool_setting(pool, KEY_SECURITY_FENCE_DEFENSIVE_EXEMPT).await {
        Ok(v) => Ok(v),
        Err(ConfigError::Missing(_)) => Ok(SECURITY_FENCE_DEFENSIVE_EXEMPT_DEFAULT),
        Err(e) => Err(e),
    }
}

/// 规则/文案原始值；缺行返回空串（旧库/未保存时由 API 层回落出厂默认数据）。
async fn fence_string_setting(
    pool: &crate::db::DbPool,
    key: &'static str,
) -> Result<String, ConfigError> {
    Ok(get(pool, key).await?.unwrap_or_default())
}

pub async fn security_fence_rules(pool: &crate::db::DbPool) -> Result<String, ConfigError> {
    fence_string_setting(pool, KEY_SECURITY_FENCE_RULES).await
}

pub async fn security_fence_template_zh(pool: &crate::db::DbPool) -> Result<String, ConfigError> {
    fence_string_setting(pool, KEY_SECURITY_FENCE_TEMPLATE_ZH).await
}

pub async fn security_fence_template_en(pool: &crate::db::DbPool) -> Result<String, ConfigError> {
    fence_string_setting(pool, KEY_SECURITY_FENCE_TEMPLATE_EN).await
}

// ─── WO-141 令⑤(响应压缩开关)──────────────────────────────────────────────

/// 设置键:HTTP 响应压缩(gzip/brotli 按 Accept-Encoding 协商)启用开关。
/// 出厂**启用** —— 无损压缩降带宽/流量成本,对用户近乎无感知;停用 = 完全直出。
pub const KEY_RESPONSE_COMPRESSION_ENABLED: &str = "response_compression_enabled";
pub const RESPONSE_COMPRESSION_DEFAULT: bool = true;

/// 进程内缓存(原子量;热路径**零 DB 查询** —— 140 批令② P0「每请求点查 settings」
/// 病灶禁回潮)。启动时装载一次,管理端写路径同步翻转。
static RESPONSE_COMPRESSION_CACHE: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(RESPONSE_COMPRESSION_DEFAULT);

/// 热路径读取(缓存值;启动装载前 = 出厂默认)。
pub fn response_compression_cached() -> bool {
    RESPONSE_COMPRESSION_CACHE.load(std::sync::atomic::Ordering::Relaxed)
}

/// 管理端写路径同步(下一次请求即生效)。
pub fn set_response_compression_cached(enabled: bool) {
    RESPONSE_COMPRESSION_CACHE.store(enabled, std::sync::atomic::Ordering::Relaxed);
}

/// 启动装载(bootstrap 建池后调用一次):预置行直取;缺行/非法按出厂默认
/// 容错(启动种子保证有行,此处不因缺行阻断起服)。
pub async fn init_response_compression_cache(pool: &SqlitePool) {
    let enabled = response_compression_enabled(pool).await.unwrap_or(true);
    set_response_compression_cached(enabled);
}

/// 库值读取(启动装载与管理端展示;缺行/非法值 = `ConfigError` → 500 fail-closed)。
pub async fn response_compression_enabled(pool: &SqlitePool) -> Result<bool, ConfigError> {
    hermes_router_account::settings::bool_setting(pool, KEY_RESPONSE_COMPRESSION_ENABLED).await
}

// ─── ZIRCONIUM_V1 D2:开放调用分布分析总闸(业主令②)────────────────────────

/// 设置键:开放调用分布分析(058 播种 true = 业主令②「所有用户都可以看到」;
/// 关 ⇒ 用户面 403 `analytics_disabled`)。公开面**结构性去 PII**:
/// 仅聚合维(模型/客户端/入口/流式/失败码)+ 时间区间;用户/上游身份维禁入
/// (`UsageScope::Public` 守卫);`cost` 不出公开面(经营信息,ADR-ZR-1)。
pub const KEY_USAGE_ANALYTICS_PUBLIC: &str = "usage_analytics_public";
pub const USAGE_ANALYTICS_PUBLIC_DEFAULT: bool = true;

/// 读取(预置行直取;缺行/非法值 = `ConfigError` → 500 fail-closed,
/// 同 `protocol_conversion_enabled` 判例)。
pub async fn usage_analytics_public(pool: &SqlitePool) -> Result<bool, ConfigError> {
    hermes_router_account::settings::bool_setting(pool, KEY_USAGE_ANALYTICS_PUBLIC).await
}

// ─── OPAL_V1 D4:公开门户首页总闸(业主令④)─────────────────────────────────

/// 设置键:公开门户首页(063 播种 true = 出厂开放)。true → 未登录访问 `/`
/// 直渲 `LandingPage`(无侧栏门户壳);false → 守卫按会话态分流:
/// 未登录 → `/login`、已登录 → `/usage`。`/public/config` 下发同名键,
/// 前端守卫与页态单源(e2e j31 四态判据)。
pub const KEY_LANDING_ENABLED: &str = "landing_enabled";
/// 预置开放(063 播种值,`settings_seed_parity.rs` 对账锚点)。
pub const LANDING_ENABLED_DEFAULT: bool = true;

/// 读取(预置行直取;缺行/非法值 = `ConfigError` → 500 fail-closed,
/// 同 `usage_analytics_public` 判例)。
pub async fn landing_enabled(pool: &SqlitePool) -> Result<bool, ConfigError> {
    hermes_router_account::settings::bool_setting(pool, KEY_LANDING_ENABLED).await
}

// ─── OPAL_V1 D6/D7 → EINSTEINIUM_V1 D4:公网开放面两总闸(出厂开)───────────

/// 设置键:生态图鉴公网开放总闸(出厂 **true**;开 ⇒ `/ecosystem` 匿名可访问,
/// 前端守卫经 `/public/config` 同名键放行,番外入口随之渲染)。
/// EINSTEINIUM_V1 D4(业主令④):与门户同地位 —— 非控制台功能界面默认免登录;
/// 关 = 运营急停闸(匿名回登录),不再是「默认要求登录」。
pub const KEY_ECOSYSTEM_PUBLIC: &str = "ecosystem_public";
/// 预置开放(127 回正值,`settings_seed_parity.rs` 对账锚点)。
pub const ECOSYSTEM_PUBLIC_DEFAULT: bool = true;

/// 读取(预置行直取;缺行/非法值 = `ConfigError` → 500 fail-closed,
/// 同 `landing_enabled` 判例)。
pub async fn ecosystem_public(pool: &SqlitePool) -> Result<bool, ConfigError> {
    hermes_router_account::settings::bool_setting(pool, KEY_ECOSYSTEM_PUBLIC).await
}

/// 设置键:排行榜公网开放总闸(出厂 **true**;开 ⇒ `/v1/analytics/rankings`
/// 允许匿名,匿名面孔道 = `rankings_public ∧ usage_analytics_public` 两级 AND)。
/// 关 = 运营急停闸。
pub const KEY_RANKINGS_PUBLIC: &str = "rankings_public";
/// 预置开放(127 回正值,`settings_seed_parity.rs` 对账锚点)。
pub const RANKINGS_PUBLIC_DEFAULT: bool = true;

/// 读取(预置行直取;缺行/非法值 = `ConfigError` → 500 fail-closed)。
pub async fn rankings_public(pool: &SqlitePool) -> Result<bool, ConfigError> {
    hermes_router_account::settings::bool_setting(pool, KEY_RANKINGS_PUBLIC).await
}

// ─── STRONTIUM_V1 D6 → EINSTEINIUM_V1 D4:模型目录免鉴权开关(出厂开;V366)──

/// 设置键:模型目录公网开放总闸(出厂 **true**)。true ⇒
/// `GET /v1/models` 与 `GET /v1/catalog/models` 匿名可达(仅目录信息,响应体
/// 与鉴权态同构);false ⇒ 运营急停(缺凭证 401,语义与关态逐字节兼容)。
/// 有凭证仍按原语义解析(不因开关降权);坏凭证恒 401 fail-closed
/// (`OptionalGatewayAuth` 提取器纪律)。
pub const KEY_MODELS_PUBLIC: &str = "models_public";
/// 预置开放(127 回正值,`settings_seed_parity.rs` 对账锚点)。
pub const MODELS_PUBLIC_DEFAULT: bool = true;

/// 读取(预置行直取;缺行/非法值 = `ConfigError` → 500 fail-closed)。
pub async fn models_public(pool: &SqlitePool) -> Result<bool, ConfigError> {
    hermes_router_account::settings::bool_setting(pool, KEY_MODELS_PUBLIC).await
}

// ─── STRONTIUM_V1 D14:网站图标自定义(V372)────────────────────────────────

/// 设置键:网站图标 URL(071 播种空串 = 未设置,前端用项目出厂图标)。
/// 值域 = 空串 或 `https?://…`(http/https 绝对 URL);data URI 显式排除
/// (防滥用:base64 巨行入库与 CSP 面不可控)。消费 = `/public/config`
/// 匿名下发 + index.html 运行时覆写 favicon link;版权/关于恒用项目图标。
pub const KEY_SITE_AVATAR_URL: &str = "site_avatar_url";
/// 预置空串(071 播种值,`settings_seed_parity.rs` 对账锚点)。
pub const SITE_AVATAR_URL_DEFAULT: &str = "";

/// site avatar URL 校验(单测与端点校验共用单一来源):空串合法(未设置);
/// 非空必须 http(s) 绝对 URL、长度 ≤ 2048、无控制字符/空白。
pub fn is_valid_site_avatar_url(value: &str) -> bool {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return value.is_empty() || *value == *trimmed;
    }
    if value != trimmed || trimmed.len() > 2048 {
        return false;
    }
    trimmed.starts_with("https://")
        || trimmed.starts_with("http://") && trimmed.len() > "http://".len()
}

/// 读取(预置行直取;空串 = 未设置;缺行 = `ConfigError` → 500 fail-closed,
/// 与 `brand_color` 同判例)。
pub async fn site_avatar_url(pool: &SqlitePool) -> Result<String, ConfigError> {
    let raw = hermes_router_account::settings::get(pool, KEY_SITE_AVATAR_URL)
        .await?
        .ok_or(ConfigError::Missing(KEY_SITE_AVATAR_URL))?;
    if is_valid_site_avatar_url(&raw) {
        Ok(raw.trim().to_string())
    } else {
        Err(ConfigError::Invalid {
            key: KEY_SITE_AVATAR_URL,
            value: raw,
        })
    }
}

// ─── MOSCOVIUM_V1 D2(令⑦):兑换码获取地址/说明(146 播种空串)──────────────

/// 设置键:兑换码获取地址(钱包兑换码板块二维码呈现;空串 = 未配置 = 零新增元素)。
/// 值域 = 空串 或 `https?://…`(复用 site_avatar_url 校验律:http/https 绝对
/// URL、≤2048、无控制字符;`javascript:` 等协议 fail-closed)。
pub const KEY_REDEEM_CODE_URL: &str = "redeem_code_url";
/// 设置键:兑换码说明(二维码随附文字;空串 = 前端回落内置词典)。
pub const KEY_REDEEM_CODE_NOTE: &str = "redeem_code_note";
/// 预置空串(146 播种值,`settings_seed_parity.rs` 对账锚点)。
pub const REDEEM_CODE_URL_DEFAULT: &str = "";
pub const REDEEM_CODE_NOTE_DEFAULT: &str = "";

/// 兑换码获取地址校验(与 site_avatar_url 同律;单测与端点校验共用)。
pub fn is_valid_redeem_code_url(value: &str) -> bool {
    is_valid_site_avatar_url(value)
}

/// 兑换码说明校验:空串合法;非空 ≤ 500 字符、无控制字符(换行/制表允许)。
pub fn is_valid_redeem_code_note(value: &str) -> bool {
    if value.is_empty() {
        return true;
    }
    value.chars().count() <= 500
        && !value
            .chars()
            .any(|c| c.is_control() && c != '\n' && c != '\r' && c != '\t')
}

/// 读取(预置行直取;空串 = 未配置;缺行 = `ConfigError` fail-closed)。
pub async fn redeem_code_url(pool: &SqlitePool) -> Result<String, ConfigError> {
    let raw = hermes_router_account::settings::get(pool, KEY_REDEEM_CODE_URL)
        .await?
        .ok_or(ConfigError::Missing(KEY_REDEEM_CODE_URL))?;
    if is_valid_redeem_code_url(&raw) {
        Ok(raw.trim().to_string())
    } else {
        Err(ConfigError::Invalid {
            key: KEY_REDEEM_CODE_URL,
            value: raw,
        })
    }
}

/// 读取(预置行直取;空串 = 未配置回落内置词典)。
pub async fn redeem_code_note(pool: &SqlitePool) -> Result<String, ConfigError> {
    let raw = hermes_router_account::settings::get(pool, KEY_REDEEM_CODE_NOTE)
        .await?
        .ok_or(ConfigError::Missing(KEY_REDEEM_CODE_NOTE))?;
    if is_valid_redeem_code_note(&raw) {
        Ok(raw)
    } else {
        Err(ConfigError::Invalid {
            key: KEY_REDEEM_CODE_NOTE,
            value: raw,
        })
    }
}

// ─── BISMUTH_V1:支付域运行时键(四端对等,AP12;任务书 §7.11)───────────────

// WO-153 令②(业主:充值/提现「开关仅实现一个」):收款总闸 `payment_enabled`
// 与充值入口闸 `topup_enabled` 同义并存 ⇒ 总闸退役,充值入口闸 = 唯一开关
// (关闸 = 停建单 + 停主动对账;已付款回调恒入账 = 刚性负债)。

/// 设置键:收银台 URL SSRF 守卫豁免(V-SM-19;出厂 false = 守卫恒开)。
/// 自建/内网 PSP(如 GMPay 回 `http://192.0.2.10:8000/...`)显式放开;
/// 豁免是管理员决定且经 settings 审计,禁按测试特征静默放行。
pub const KEY_PAYMENT_CHECKOUT_GUARD_BYPASSED: &str = "payment_checkout_guard_bypassed";
pub const PAYMENT_CHECKOUT_GUARD_BYPASSED_DEFAULT: bool = false;

/// 读取(预置行直取;缺行/非法值 = `ConfigError` → 500 fail-closed)。
pub async fn payment_checkout_guard_bypassed(pool: &SqlitePool) -> Result<bool, ConfigError> {
    hermes_router_account::settings::bool_setting(pool, KEY_PAYMENT_CHECKOUT_GUARD_BYPASSED).await
}

/// SAMARIUM_V1 D6(业主要求⑤):逐协议启停读取(`protocol_enabled_<wire>`;
/// 缺行 = 启用 = 业主令「默认全部启用」语义;`bool_setting` 对缺键的行为见
/// account 组件 —— 此处改用原始 `get` 语义:缺行返回 true,不预播种四键,
/// 新协议注册即活)。停用协议:该方言推理入口 404 `protocol_disabled` +
/// 调用期候选过滤跳过。
pub async fn protocol_enabled(pool: &SqlitePool, wire: &str) -> Result<bool, ConfigError> {
    let raw =
        sqlx::query_scalar::<_, Option<String>>("SELECT value FROM system_settings WHERE key = ?")
            .bind(format!("protocol_enabled_{wire}"))
            .fetch_optional(pool)
            .await?
            .flatten();
    match raw.as_deref() {
        None => Ok(true),
        Some("true") => Ok(true),
        Some("false") => Ok(false),
        // 脏值 fail-closed?否 —— 启停开关是可用性控制面,脏值按启用放行并靠
        // 写路径规范形态兜底(bool_setting 同判据);资金面才用 500 fail-closed。
        Some(_) => Ok(true),
    }
}

// ─── CURIUM_V1 D6(第九十三次业主令⑤ / CU-13):热路径设置快照 ────────────────
//
// 旧形态 = 每请求对同一批键反复点查(网关 16 处 + 路由器 7 处 + 目录 2 处),
// SQLite 单写者上每笔推理付 5–10 次 SELECT + 池竞争税。快照 = 进程内不可变
// 结构,启动装载 + admin 写后热交换(arc-swap;STACK_V1 S5.2 悬空意图落地),
// **请求路径零回源**。语义保持纪律:装载即逐键调用既有 getter(单源,含
// clamp/缺行回缺省/脏值放行,本模块不复制第二份判定);reload 失败 = 保留
// 旧快照 + ERROR(可用性优先);60s 维护闸兜底 reconcile(非 TTL:主闸 =
// 写路径即时,兜底只接漏网写点)。错误文案模板(rendered_error_message)**
// 不入快照** —— 它只走错误分支(冷路径),成功流量零税。

/// 网关协议面闭集(`protocol_enabled` 消费面;新增 wire = 追加此处即可入快照)。
pub const GATEWAY_WIRES: [&str; 7] = [
    "openai-completions",
    "openai-images",
    "openai-speech",
    "openai-videos",
    "openai-responses",
    "gemini",
    "anthropic-messages",
];

/// 热路径设置快照(字段 = 成功路径消费键闭集;装载单源 = 既有 getter)。
#[derive(Debug, Clone)]
pub struct GatewaySnapshot {
    pub protocol_enabled: std::collections::HashMap<&'static str, bool>,
    pub protocol_conversion_enabled: bool,
    pub expose_upstream_model: bool,
    /// FENCE_V2:公共安全围栏总开关与三个违法违规规则组(默认关/组默认开)。
    pub security_fence_enabled: bool,
    pub security_fence_malware: bool,
    pub security_fence_fraud_abuse: bool,
    pub security_fence_prohibited_material: bool,
    pub security_fence_defensive_exempt: bool,
    pub security_fence_rules: String,
    pub security_fence_template_zh: String,
    pub security_fence_template_en: String,
    pub models_public: bool,
    /// UNTRIPENTIUM_V1(133次令⑧):热路径读面设置入快照 —— analytics/rankings
    /// 每请求 2-4 次点查归零(读数走本快照;写路径热交换机理不变)。
    pub usage_analytics_public: bool,
    pub rankings_public: bool,
    pub analytics_hour_max_window_secs: i64,
    pub brand_name: String,
    pub usage_max_range_days: i64,
    pub page_size_max: i64,
    pub batch_limit: i64,
    pub uptime_window_days: i64,
    pub catalog_window_hours: i64,
    pub leg_cooldown_secs: i64,
    pub upstream_attempt_cap: i64,
    pub upstream_request_timeout_secs: i64,
    pub upstream_list_timeout_secs: i64,
    pub stream_idle_timeout_secs: i64,
    pub resilience_backoff_multiplier_permille: i64,
    pub resilience_backoff_cap_secs: i64,
    pub resilience_backoff_growth: String,
    pub resilience_max_cooldowns: i64,
    pub resilience_failure_threshold: i64,
    pub resilience_half_open_probes: i64,
    pub resilience_error_rate_window_secs: i64,
    pub resilience_error_rate_min_samples: i64,
    pub resilience_error_rate_threshold_permille: i64,
    pub retry_same_leg_max: i64,
    pub retry_total_time_budget_ms: i64,
    pub attribution_rules_enabled: i64,
    /// UNQUADPENTIUM_V1 令⑤:估算用量计费开关(缺省开)。
    pub billing_bill_estimated_usage: i64,
    pub capacity_queue_wait_ms: i64,
    pub capacity_queue_max_waiters: i64,
    /// 容量失败后的本地短 TTL 繁忙标记(0 = 关闭)。
    pub capacity_busy_ttl_secs: i64,
    /// UNBITRIUM_V1 D4:单请求候选尝试总数上限(含首个;业主令⑦)。
    pub rematch_max_attempts: i64,
    /// UNBITRIUM_V1 D4:200-空回复重撮合开关(业主令⑤⑪)。
    pub rematch_on_empty: bool,
    /// 调用资金冻结启停与 TTL（请求内内存预留；无持久化/后台回收）。
    pub wallet_hold_enabled: bool,
    pub wallet_hold_ttl_secs: i64,
    /// WO-164 令③:调试报文留存(热路径中间件只读本快照)。
    pub debug_capture_enabled: bool,
    pub debug_capture_limit: i64,
    pub debug_capture_body_max_kb: i64,
    pub debug_capture_total_mb: i64,
    /// 热路径错误契约登记簿与归因规则(管理写/60s reconcile 后 reload;
    /// 推理与失败路径零回源)。
    pub error_registry: std::sync::Arc<crate::db::error_registry::ErrorRegistry>,
    pub error_rules: std::sync::Arc<Vec<crate::db::error_rules::ErrorRuleRow>>,
}

impl GatewaySnapshot {
    /// 语义与 [`protocol_enabled`] 逐字一致:缺行/脏值/未知 wire = 启用放行。
    pub fn protocol_enabled(&self, wire: &str) -> bool {
        self.protocol_enabled.get(wire).copied().unwrap_or(true)
    }

    /// 语义与 [`clamp_page_size`] 逐字一致:缺省 20,钳 1..=max。
    pub fn clamp_page_size(&self, requested: Option<i64>) -> i64 {
        requested.unwrap_or(20).clamp(1, self.page_size_max)
    }

    /// 预装载缺省(组合根构造期占位;启动装配立即被 [`load_gateway_snapshot`]
    /// 覆盖,窗口内仅「出厂语义」可见)。**取值 = 迁移链终态种子真值**(127:
    /// models_public **true**(EINSTEINIUM D4 公开面回正);020 初值 false 经
    /// **100 翻转 true**(FERRUM D9 跨协议转换出厂开);047:expose false;
    /// 协议闸缺行 = 启用)—— 与「空库迁移后」状态逐键同构,
    /// 测试 harness 不跑启动装载也不漂移。
    pub fn fallback() -> Self {
        Self {
            protocol_enabled: GATEWAY_WIRES.into_iter().map(|w| (w, true)).collect(),
            protocol_conversion_enabled: true,
            expose_upstream_model: false,
            security_fence_enabled: SECURITY_FENCE_ENABLED_DEFAULT,
            security_fence_malware: SECURITY_FENCE_RULE_GROUP_DEFAULT,
            security_fence_fraud_abuse: SECURITY_FENCE_RULE_GROUP_DEFAULT,
            security_fence_prohibited_material: SECURITY_FENCE_RULE_GROUP_DEFAULT,
            security_fence_defensive_exempt: SECURITY_FENCE_DEFENSIVE_EXEMPT_DEFAULT,
            security_fence_rules: String::new(),
            security_fence_template_zh: String::new(),
            security_fence_template_en: String::new(),
            models_public: MODELS_PUBLIC_DEFAULT,
            usage_analytics_public: USAGE_ANALYTICS_PUBLIC_DEFAULT,
            rankings_public: RANKINGS_PUBLIC_DEFAULT,
            analytics_hour_max_window_secs: ANALYTICS_HOUR_MAX_WINDOW_SECS_DEFAULT,
            brand_name: String::new(),
            usage_max_range_days: USAGE_MAX_RANGE_DAYS_DEFAULT,
            page_size_max: PAGE_SIZE_MAX_DEFAULT,
            batch_limit: BATCH_LIMIT_DEFAULT,
            uptime_window_days: UPTIME_WINDOW_DAYS_DEFAULT,
            catalog_window_hours: CATALOG_WINDOW_HOURS_DEFAULT,
            leg_cooldown_secs: LEG_COOLDOWN_DEFAULT,
            upstream_attempt_cap: UPSTREAM_ATTEMPT_CAP_DEFAULT,
            upstream_request_timeout_secs: UPSTREAM_REQUEST_TIMEOUT_DEFAULT,
            upstream_list_timeout_secs: UPSTREAM_LIST_TIMEOUT_DEFAULT,
            stream_idle_timeout_secs: STREAM_IDLE_TIMEOUT_DEFAULT,
            resilience_backoff_multiplier_permille: RESILIENCE_BACKOFF_MULTIPLIER_DEFAULT,
            resilience_backoff_cap_secs: RESILIENCE_BACKOFF_CAP_DEFAULT,
            resilience_backoff_growth: RESILIENCE_BACKOFF_GROWTH_DEFAULT.to_string(),
            resilience_max_cooldowns: RESILIENCE_MAX_COOLDOWNS_DEFAULT,
            resilience_failure_threshold: RESILIENCE_FAILURE_THRESHOLD_DEFAULT,
            resilience_half_open_probes: RESILIENCE_HALF_OPEN_PROBES_DEFAULT,
            resilience_error_rate_window_secs: RESILIENCE_ERROR_RATE_WINDOW_DEFAULT,
            resilience_error_rate_min_samples: RESILIENCE_ERROR_RATE_MIN_SAMPLES_DEFAULT,
            resilience_error_rate_threshold_permille: RESILIENCE_ERROR_RATE_THRESHOLD_DEFAULT,
            retry_same_leg_max: RETRY_SAME_LEG_MAX_DEFAULT,
            retry_total_time_budget_ms: RETRY_TOTAL_TIME_BUDGET_DEFAULT,
            attribution_rules_enabled: ATTRIBUTION_RULES_ENABLED_DEFAULT,
            billing_bill_estimated_usage: BILLING_BILL_ESTIMATED_USAGE_DEFAULT,
            capacity_queue_wait_ms: CAPACITY_QUEUE_WAIT_DEFAULT,
            capacity_queue_max_waiters: CAPACITY_QUEUE_MAX_WAITERS_DEFAULT,
            capacity_busy_ttl_secs: CAPACITY_BUSY_TTL_DEFAULT,
            rematch_max_attempts: REMATCH_MAX_ATTEMPTS_DEFAULT,
            rematch_on_empty: true,
            wallet_hold_enabled: WALLET_HOLD_ENABLED_DEFAULT,
            wallet_hold_ttl_secs: WALLET_HOLD_TTL_DEFAULT,
            debug_capture_enabled: DEBUG_CAPTURE_ENABLED_DEFAULT,
            debug_capture_limit: DEBUG_CAPTURE_LIMIT_DEFAULT,
            debug_capture_body_max_kb: DEBUG_CAPTURE_BODY_MAX_KB_DEFAULT,
            debug_capture_total_mb: DEBUG_CAPTURE_TOTAL_MB_DEFAULT,
            error_registry: std::sync::Arc::new(crate::db::error_registry::ErrorRegistry::default()),
            error_rules: std::sync::Arc::new(Vec::new()),
        }
    }
}

/// 一次装载 = 全部热路径键**各一次**点查(逐键走既有 getter = 判定单源)。
/// 调用点 = 启动装配 + admin 写后热交换 + 60s 维护兜底;任何失败由调用方
/// 决策(启动 = fail-fast;热交换 = 保留旧快照)。
pub async fn load_gateway_snapshot(pool: &SqlitePool) -> Result<GatewaySnapshot, sqlx::Error> {
    let config_bool = |r: Result<bool, ConfigError>| {
        r.map_err(|e| sqlx::Error::Protocol(format!("gateway snapshot: {e}")))
    };
    let mut protocols = std::collections::HashMap::new();
    for wire in GATEWAY_WIRES {
        let enabled = protocol_enabled(pool, wire).await.map_err(|e| {
            sqlx::Error::Protocol(format!("gateway snapshot: protocol_enabled({wire}): {e}"))
        })?;
        protocols.insert(wire, enabled);
    }
    let config_str = |r: Result<String, ConfigError>| {
        r.map_err(|e| sqlx::Error::Protocol(format!("gateway snapshot: {e}")))
    };
    let error_registry = crate::db::error_registry::ErrorRegistry::load(pool)
        .await
        .map(std::sync::Arc::new)
        .unwrap_or_else(|e| {
            tracing::warn!(error = %e, "error_registry snapshot load failed; using empty registry");
            std::sync::Arc::new(crate::db::error_registry::ErrorRegistry::default())
        });
    let error_rules = crate::db::error_rules::active_error_rules(pool)
        .await
        .map(std::sync::Arc::new)
        .unwrap_or_else(|e| {
            tracing::warn!(error = %e, "error_rules snapshot load failed; using empty rules");
            std::sync::Arc::new(Vec::new())
        });
    Ok(GatewaySnapshot {
        protocol_enabled: protocols,
        protocol_conversion_enabled: config_bool(protocol_conversion_enabled(pool).await)?,
        expose_upstream_model: config_bool(expose_upstream_model(pool).await)?,
        security_fence_enabled: config_bool(security_fence_enabled(pool).await)?,
        security_fence_malware: config_bool(security_fence_malware(pool).await)?,
        security_fence_fraud_abuse: config_bool(security_fence_fraud_abuse(pool).await)?,
        security_fence_prohibited_material: config_bool(
            security_fence_prohibited_material(pool).await,
        )?,
        security_fence_defensive_exempt: config_bool(security_fence_defensive_exempt(pool).await)?,
        security_fence_rules: config_str(security_fence_rules(pool).await)?,
        security_fence_template_zh: config_str(security_fence_template_zh(pool).await)?,
        security_fence_template_en: config_str(security_fence_template_en(pool).await)?,
        models_public: config_bool(models_public(pool).await)?,
        usage_analytics_public: config_bool(usage_analytics_public(pool).await)?,
        rankings_public: config_bool(rankings_public(pool).await)?,
        analytics_hour_max_window_secs: analytics_hour_max_window_secs(pool).await?,
        brand_name: config_str(hermes_router_account::settings::brand_name(pool).await)?,
        usage_max_range_days: usage_max_range_days(pool).await?,
        page_size_max: page_size_max(pool).await?,
        batch_limit: batch_limit(pool).await?,
        uptime_window_days: uptime_window_days(pool).await?,
        catalog_window_hours: catalog_window_hours(pool).await?,
        leg_cooldown_secs: leg_cooldown_secs(pool).await?,
        upstream_attempt_cap: upstream_attempt_cap(pool).await?,
        upstream_request_timeout_secs: upstream_request_timeout_secs(pool).await?,
        upstream_list_timeout_secs: upstream_list_timeout_secs(pool).await?,
        stream_idle_timeout_secs: stream_idle_timeout_secs(pool).await?,
        wallet_hold_enabled: wallet_hold_enabled(pool)
            .await
            .unwrap_or(WALLET_HOLD_ENABLED_DEFAULT),
        wallet_hold_ttl_secs: wallet_hold_ttl_secs(pool)
            .await
            .unwrap_or(WALLET_HOLD_TTL_DEFAULT),
        debug_capture_enabled: debug_capture_enabled(pool)
            .await
            .unwrap_or(DEBUG_CAPTURE_ENABLED_DEFAULT),
        debug_capture_limit: debug_capture_limit(pool)
            .await
            .unwrap_or(DEBUG_CAPTURE_LIMIT_DEFAULT),
        debug_capture_body_max_kb: debug_capture_body_max_kb(pool)
            .await
            .unwrap_or(DEBUG_CAPTURE_BODY_MAX_KB_DEFAULT),
        debug_capture_total_mb: debug_capture_total_mb(pool)
            .await
            .unwrap_or(DEBUG_CAPTURE_TOTAL_MB_DEFAULT),
        resilience_backoff_multiplier_permille: resilience_backoff_multiplier_permille(pool)
            .await
            .unwrap_or(RESILIENCE_BACKOFF_MULTIPLIER_DEFAULT),
        resilience_backoff_cap_secs: resilience_backoff_cap_secs(pool)
            .await
            .unwrap_or(RESILIENCE_BACKOFF_CAP_DEFAULT),
        resilience_backoff_growth: resilience_backoff_growth(pool)
            .await
            .unwrap_or_else(|_| RESILIENCE_BACKOFF_GROWTH_DEFAULT.to_string()),
        resilience_max_cooldowns: resilience_max_cooldowns(pool)
            .await
            .unwrap_or(RESILIENCE_MAX_COOLDOWNS_DEFAULT),
        resilience_failure_threshold: resilience_failure_threshold(pool)
            .await
            .unwrap_or(RESILIENCE_FAILURE_THRESHOLD_DEFAULT),
        resilience_half_open_probes: resilience_half_open_probes(pool)
            .await
            .unwrap_or(RESILIENCE_HALF_OPEN_PROBES_DEFAULT),
        resilience_error_rate_window_secs: resilience_error_rate_window_secs(pool)
            .await
            .unwrap_or(RESILIENCE_ERROR_RATE_WINDOW_DEFAULT),
        resilience_error_rate_min_samples: resilience_error_rate_min_samples(pool)
            .await
            .unwrap_or(RESILIENCE_ERROR_RATE_MIN_SAMPLES_DEFAULT),
        resilience_error_rate_threshold_permille: resilience_error_rate_threshold_permille(pool)
            .await
            .unwrap_or(RESILIENCE_ERROR_RATE_THRESHOLD_DEFAULT),
        retry_same_leg_max: retry_same_leg_max(pool)
            .await
            .unwrap_or(RETRY_SAME_LEG_MAX_DEFAULT),
        retry_total_time_budget_ms: retry_total_time_budget_ms(pool)
            .await
            .unwrap_or(RETRY_TOTAL_TIME_BUDGET_DEFAULT),
        attribution_rules_enabled: attribution_rules_enabled(pool)
            .await
            .unwrap_or(ATTRIBUTION_RULES_ENABLED_DEFAULT),
        billing_bill_estimated_usage: billing_bill_estimated_usage(pool)
            .await
            .unwrap_or(BILLING_BILL_ESTIMATED_USAGE_DEFAULT),
        capacity_queue_wait_ms: capacity_queue_wait_ms(pool).await?,
        capacity_queue_max_waiters: capacity_queue_max_waiters(pool).await?,
        capacity_busy_ttl_secs: capacity_busy_ttl_secs(pool).await?,
        rematch_max_attempts: rematch_max_attempts(pool).await?,
        rematch_on_empty: config_bool(rematch_on_empty(pool).await)?,
        error_registry,
        error_rules,
    })
}

/// 设置键:充值入口启停(URANIUM_V1 D3,业主第九十一次令⑤;UNTRIHEXIUM 令②改判
/// 缺省语义:缺行 = **停用**,迁移 164 播种 'false')。开 ⇒ 还须过「有效充值配置」
/// 校验(PUT 写入口 + 建单入口双闸);关 ⇒ 建充值单 403 `topup_disabled`
/// (WO-153 令②:本键 = 充值侧**唯一**开关,收款总闸已退役)。
pub const KEY_TOPUP_ENABLED: &str = "topup_enabled";
/// 设置键:提现入口启停(URANIUM_V1 D3,业主第九十一次令⑤;UNTRIHEXIUM 令②改判
/// 缺省语义:缺行 = 停用,迁移 164 播种 'false';无配置依赖 —— 打款为人工侧)。
/// 关 ⇒ 提现申请 403 `withdraw_disabled`。
pub const KEY_WITHDRAW_ENABLED: &str = "withdraw_enabled";

/// 充/提入口闸读取(UNTRIHEXIUM 令②改判:缺行/脏值一律 = **停用**,显式 'true'
/// 才放行 —— 资金入口与安全同向 fail-closed;旧「缺行 = 启用」泛化语义废止)。
async fn entry_gate_enabled(pool: &SqlitePool, key: &str) -> Result<bool, ConfigError> {
    Ok(
        sqlx::query_scalar::<_, Option<String>>("SELECT value FROM system_settings WHERE key = ?")
            .bind(key)
            .fetch_optional(pool)
            .await?
            .flatten()
            .as_deref()
            .map(|v| v == "true")
            .unwrap_or(false),
    )
}

/// 读取:充值入口闸(缺行 = 停用)。
pub async fn topup_enabled(pool: &SqlitePool) -> Result<bool, ConfigError> {
    entry_gate_enabled(pool, KEY_TOPUP_ENABLED).await
}

/// 读取:提现入口闸(缺行 = 停用)。
pub async fn withdraw_enabled(pool: &SqlitePool) -> Result<bool, ConfigError> {
    entry_gate_enabled(pool, KEY_WITHDRAW_ENABLED).await
}

// 调用资金冻结设置：开关 + TTL（内存预留，无数据库 hold 表、无后台回收）。
pub const KEY_WALLET_HOLD_ENABLED: &str = "wallet_hold_enabled";
pub const WALLET_HOLD_ENABLED_DEFAULT: bool = true;
pub const KEY_WALLET_HOLD_TTL_SECS: &str = "wallet_hold_ttl_secs";
pub const WALLET_HOLD_TTL_DEFAULT: i64 = 900;
pub const WALLET_HOLD_TTL_MIN: i64 = 60;
pub const WALLET_HOLD_TTL_MAX: i64 = hermes_core_primitives::time::DAY_SECS;

pub async fn wallet_hold_enabled(pool: &SqlitePool) -> Result<bool, ConfigError> {
    hermes_router_account::settings::bool_setting(pool, KEY_WALLET_HOLD_ENABLED).await
}

pub async fn wallet_hold_ttl_secs(pool: &SqlitePool) -> Result<i64, ConfigError> {
    preset_int_setting(
        pool,
        KEY_WALLET_HOLD_TTL_SECS,
        WALLET_HOLD_TTL_MIN,
        WALLET_HOLD_TTL_MAX,
    )
    .await
}

// WO-164 令③:调试模式四键(快照装载;缺行回落出厂值)
pub async fn debug_capture_enabled(pool: &SqlitePool) -> Result<bool, ConfigError> {
    hermes_router_account::settings::bool_setting(pool, KEY_DEBUG_CAPTURE_ENABLED).await
}
pub async fn debug_capture_limit(pool: &SqlitePool) -> Result<i64, ConfigError> {
    preset_int_setting(
        pool,
        KEY_DEBUG_CAPTURE_LIMIT,
        DEBUG_CAPTURE_LIMIT_MIN,
        DEBUG_CAPTURE_LIMIT_MAX,
    )
    .await
}
pub async fn debug_capture_body_max_kb(pool: &SqlitePool) -> Result<i64, ConfigError> {
    preset_int_setting(
        pool,
        KEY_DEBUG_CAPTURE_BODY_MAX_KB,
        DEBUG_CAPTURE_BODY_MAX_KB_MIN,
        DEBUG_CAPTURE_BODY_MAX_KB_MAX,
    )
    .await
}
pub async fn debug_capture_total_mb(pool: &SqlitePool) -> Result<i64, ConfigError> {
    preset_int_setting(
        pool,
        KEY_DEBUG_CAPTURE_TOTAL_MB,
        DEBUG_CAPTURE_TOTAL_MB_MIN,
        DEBUG_CAPTURE_TOTAL_MB_MAX,
    )
    .await
}

// WO-164 令⑦:法务两组(启用开关 + 语言 JSON 映射)
pub async fn legal_privacy_enabled(pool: &SqlitePool) -> Result<bool, ConfigError> {
    hermes_router_account::settings::bool_setting(pool, KEY_LEGAL_PRIVACY_ENABLED).await
}

pub async fn legal_terms_enabled(pool: &SqlitePool) -> Result<bool, ConfigError> {
    hermes_router_account::settings::bool_setting(pool, KEY_LEGAL_TERMS_ENABLED).await
}

pub async fn legal_enabled(pool: &SqlitePool, kind: &str) -> Result<bool, ConfigError> {
    if kind == "privacy" {
        legal_privacy_enabled(pool).await
    } else if kind == "terms" {
        legal_terms_enabled(pool).await
    } else {
        Ok(false)
    }
}

pub async fn legal_content_raw(pool: &SqlitePool, kind: &str) -> Result<String, sqlx::Error> {
    let key = if kind == "privacy" {
        KEY_LEGAL_PRIVACY_CONTENT
    } else {
        KEY_LEGAL_TERMS_CONTENT
    };
    Ok(hermes_router_account::settings::get(pool, key)
        .await?
        .unwrap_or_else(|| "{}".to_string()))
}

/// 设置键:充值单有效期(秒;对齐上游缺省 10 分钟)。
pub const KEY_PAYMENT_ORDER_TTL_SECS: &str = "payment_order_ttl_secs";
pub const PAYMENT_ORDER_TTL_DEFAULT: i64 = 900;
pub const PAYMENT_ORDER_TTL_MIN: i64 = 60;
pub const PAYMENT_ORDER_TTL_MAX: i64 = hermes_core_primitives::time::DAY_SECS;

pub async fn payment_order_ttl_secs(pool: &SqlitePool) -> Result<i64, ConfigError> {
    preset_int_setting(
        pool,
        KEY_PAYMENT_ORDER_TTL_SECS,
        PAYMENT_ORDER_TTL_MIN,
        PAYMENT_ORDER_TTL_MAX,
    )
    .await
}

/// 设置键:同一用户同时在途待付单上限(WO-156 令①;1..=10,缺省 1)。
pub const KEY_PAYMENT_MAX_PENDING_ORDERS: &str = "payment_max_pending_orders";
pub const PAYMENT_MAX_PENDING_ORDERS_DEFAULT: i64 = 1;
pub const PAYMENT_MAX_PENDING_ORDERS_MIN: i64 = 1;
pub const PAYMENT_MAX_PENDING_ORDERS_MAX: i64 = 10;

/// 设置键:同一用户建单频率(次/分;1..=120,缺省 10)。
pub const KEY_PAYMENT_CREATE_RPM: &str = "payment_create_rpm";
pub const PAYMENT_CREATE_RPM_DEFAULT: i64 = 10;
pub const PAYMENT_CREATE_RPM_MIN: i64 = 1;
pub const PAYMENT_CREATE_RPM_MAX: i64 = 120;

/// 设置键:支付回调按来源 IP 的频率上限(次/分;10..=6000,缺省 120)。
pub const KEY_PAYMENT_NOTIFY_RPM: &str = "payment_notify_rpm";
pub const PAYMENT_NOTIFY_RPM_DEFAULT: i64 = 120;
pub const PAYMENT_NOTIFY_RPM_MIN: i64 = 10;
pub const PAYMENT_NOTIFY_RPM_MAX: i64 = 6000;

/// 设置键:同一用户当日充值累计上限(USD;0 = 关闭,缺省 0)。
pub const KEY_PAYMENT_DAILY_LIMIT_USD: &str = "payment_daily_limit_usd";
pub const PAYMENT_DAILY_LIMIT_USD_DEFAULT: i64 = 0;
pub const PAYMENT_DAILY_LIMIT_USD_MIN: i64 = 0;
pub const PAYMENT_DAILY_LIMIT_USD_MAX: i64 = 1_000_000;

pub async fn payment_max_pending_orders(pool: &SqlitePool) -> Result<i64, ConfigError> {
    preset_int_setting(
        pool,
        KEY_PAYMENT_MAX_PENDING_ORDERS,
        PAYMENT_MAX_PENDING_ORDERS_MIN,
        PAYMENT_MAX_PENDING_ORDERS_MAX,
    )
    .await
}

pub async fn payment_create_rpm(pool: &SqlitePool) -> Result<i64, ConfigError> {
    preset_int_setting(
        pool,
        KEY_PAYMENT_CREATE_RPM,
        PAYMENT_CREATE_RPM_MIN,
        PAYMENT_CREATE_RPM_MAX,
    )
    .await
}

pub async fn payment_notify_rpm(pool: &SqlitePool) -> Result<i64, ConfigError> {
    preset_int_setting(
        pool,
        KEY_PAYMENT_NOTIFY_RPM,
        PAYMENT_NOTIFY_RPM_MIN,
        PAYMENT_NOTIFY_RPM_MAX,
    )
    .await
}

pub async fn payment_daily_limit_usd(pool: &SqlitePool) -> Result<i64, ConfigError> {
    preset_int_setting(
        pool,
        KEY_PAYMENT_DAILY_LIMIT_USD,
        PAYMENT_DAILY_LIMIT_USD_MIN,
        PAYMENT_DAILY_LIMIT_USD_MAX,
    )
    .await
}

/// 设置键:充值额下界/上界(USD 整数;出参经 providers 端点下发,前端零自算)。
pub const KEY_PAYMENT_TOPUP_MIN_USD: &str = "payment_topup_min_usd";
pub const PAYMENT_TOPUP_MIN_DEFAULT: i64 = 5;
pub const PAYMENT_TOPUP_MIN_MIN: i64 = 1;
pub const PAYMENT_TOPUP_MIN_MAX: i64 = 100;

pub const KEY_PAYMENT_TOPUP_MAX_USD: &str = "payment_topup_max_usd";
pub const PAYMENT_TOPUP_MAX_DEFAULT: i64 = 1000;
pub const PAYMENT_TOPUP_MAX_MIN: i64 = 2;
pub const PAYMENT_TOPUP_MAX_MAX: i64 = 10_000;

pub async fn payment_topup_min_usd(pool: &SqlitePool) -> Result<i64, ConfigError> {
    preset_int_setting(
        pool,
        KEY_PAYMENT_TOPUP_MIN_USD,
        PAYMENT_TOPUP_MIN_MIN,
        PAYMENT_TOPUP_MIN_MAX,
    )
    .await
}

pub async fn payment_topup_max_usd(pool: &SqlitePool) -> Result<i64, ConfigError> {
    preset_int_setting(
        pool,
        KEY_PAYMENT_TOPUP_MAX_USD,
        PAYMENT_TOPUP_MAX_MIN,
        PAYMENT_TOPUP_MAX_MAX,
    )
    .await
}

/// 设置键:支付出站请求挂钟上限(秒;每请求 `.timeout()`,改完即生效)。
pub const KEY_PAYMENT_REQUEST_TIMEOUT_SECS: &str = "payment_request_timeout_secs";
pub const PAYMENT_REQUEST_TIMEOUT_DEFAULT: i64 = 10;
pub const PAYMENT_REQUEST_TIMEOUT_MIN: i64 = 1;
pub const PAYMENT_REQUEST_TIMEOUT_MAX: i64 = 120;

pub async fn payment_request_timeout_secs(pool: &SqlitePool) -> Result<i64, ConfigError> {
    preset_int_setting(
        pool,
        KEY_PAYMENT_REQUEST_TIMEOUT_SECS,
        PAYMENT_REQUEST_TIMEOUT_MIN,
        PAYMENT_REQUEST_TIMEOUT_MAX,
    )
    .await
}

/// 设置键:人民币通道的固定折算率(TELLUR_V1 业主拍板 A;micro 口径 = 率 × 1e6)。
/// **0 = 未配置** ⇒ CNY 通道建单一律 400 `payment_fx_unconfigured`(不猜率、不静默 1:1)。
/// 缺省 0 是刻意选择:人民币价由管理员显式背书,系统不替经营者定价(也避免
/// 「升级后突然可按外币收款而价格从未核对」)。率改动**不回溯**已建单(单据自带
/// 冻结率与冻结通道侧额)。
pub const KEY_PAYMENT_CNY_PER_USD_MICROS: &str = "payment_cny_per_usd_micros";
pub const PAYMENT_CNY_RATE_DEFAULT: i64 = 0;
pub const PAYMENT_CNY_RATE_MIN: i64 = 0;
/// 上限 = 1000 CNY / USD(远大于任何现实汇率;真实用途是挡住误填整数值如 7)
pub const PAYMENT_CNY_RATE_MAX: i64 = 1_000_000_000;

pub async fn payment_cny_per_usd_micros(pool: &SqlitePool) -> Result<i64, ConfigError> {
    preset_int_setting(
        pool,
        KEY_PAYMENT_CNY_PER_USD_MICROS,
        PAYMENT_CNY_RATE_MIN,
        PAYMENT_CNY_RATE_MAX,
    )
    .await
}

// ─── ORION_V1 D14:推理响应文案治理(管理员可定制,缺省 = 标准英文)──────────
//
// 面向 /v1 调用方的错误 message 编译期英文 → settings 化:管理员在设置页
// 覆盖(如中文化或品牌化),空白/缺行回落内置标准文案。code 面不变(仅新增
// `model_inactive` 稳定 code);占位符渲染单源 `shared::message_template`。
// 键值上限 [`ERROR_MESSAGE_MAX_CHARS`] 可见字符,PUT 校验同源。
// 渲染机制与 KV 读取单源 = `account::settings`(re-export 在文件头部)。

/// 文案键值上限(可见字符;PUT 校验同源)
pub const ERROR_MESSAGE_MAX_CHARS: usize = 512;

// 8 枚业务文案键与出厂默认值:单源 = 本模块 `ERROR_MESSAGE_DEFAULTS`
// (PLATINUM_V1 D8 属主改判,原 account::settings 表迁此;auth 面节流键留
// 平台属主 account::settings)。`rendered_error_message` /
// `effective_error_message` 的默认值一律由该表派生,调用点不再传字面量。

/// ORION_V1 D14:清除键(管理端「恢复默认」= 空串提交时调用)。
pub async fn clear_setting(pool: &SqlitePool, key: &str) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM system_settings WHERE key = ?")
        .bind(key)
        .execute(pool)
        .await?;
    Ok(())
}

/// ORION_V1 D14:键当前生效文案(管理端 settings 回读;缺行/空白 = 出厂默认,
/// 默认值取自本模块属主表 [`error_message_default`])。
pub async fn effective_error_message(
    pool: &SqlitePool,
    key: &'static str,
) -> Result<String, sqlx::Error> {
    let default = error_message_default(key).unwrap_or_else(|| {
        tracing::error!(key, "error message key has no registered default");
        ""
    });
    Ok(get(pool, key)
        .await?
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(default)
        .to_string())
}

#[cfg(test)]
mod tests {

    /// MOSCOVIUM_V1 D7(令⑦):兑换码 URL/说明校验律(URL 与 site_avatar_url 同源;
    /// 说明 = ≤500 字符且无控制字符 —— `javascript:` 等协议 fail-closed)。
    #[test]
    fn redeem_code_url_and_note_validation() {
        assert!(is_valid_redeem_code_url(""));
        assert!(is_valid_redeem_code_url("https://shop.example.com/redeem"));
        assert!(!is_valid_redeem_code_url("javascript:alert(1)"));
        assert!(!is_valid_redeem_code_url("ftp://x"));
        assert!(is_valid_redeem_code_note(""));
        assert!(is_valid_redeem_code_note("下单后扫码领取"));
        assert!(!is_valid_redeem_code_note(&"长".repeat(501)));
        assert!(!is_valid_redeem_code_note("bad\u{7}control"));
    }

    /// 平台 settings 面最小测试池(自建 settings 表;GADOLINIUM_V1 D4:
    /// platform crate 零网关装配依赖,测试不吃 db_init 全迁移)。
    async fn platform_test_pool() -> (sqlx::SqlitePool, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(
                sqlx::sqlite::SqliteConnectOptions::new()
                    .filename(dir.path().join("t.db"))
                    .create_if_missing(true),
            )
            .await
            .unwrap();
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS system_settings (key TEXT PRIMARY KEY, value TEXT NOT NULL, updated_at INTEGER NOT NULL)",
        )
        .execute(&pool)
        .await
        .unwrap();
        // 预置行(fail-closed 读判据;与迁移 1000 同源键值 —— platform 测试
        // 零迁移依赖,最小等价播种)
        let now = hermes_core_primitives::time::now_epoch();
        for (k, v) in [
            ("brand_name", BRAND_NAME_SEED),
            ("brand_color", BRAND_COLOR_SEED),
            ("protocol_conversion_enabled", "true"),
        ] {
            sqlx::query("INSERT INTO system_settings (key, value, updated_at) VALUES (?, ?, ?)")
                .bind(k)
                .bind(v)
                .bind(now)
                .execute(&pool)
                .await
                .unwrap();
        }
        (pool, dir)
    }
    use super::*;

    #[test]
    fn ingress_lines_normalise_and_validate() {
        // 归一:去空 / 去重 / 去尾斜杠 / 逗号与换行同义 / 保序
        assert_eq!(
            parse_ingress_lines("https://a.example/\n, https://b.example:8443 ,,https://a.example"),
            vec![
                "https://a.example".to_string(),
                "https://b.example:8443".to_string()
            ]
        );
        assert!(parse_ingress_lines("").is_empty());
        // 合法 = origin 形态;带路径/缺 scheme/含空白 全非法
        assert!(is_valid_ingress_line("https://a.example"));
        assert!(is_valid_ingress_line("http://127.0.0.1:8787"));
        assert!(!is_valid_ingress_line("https://a.example/v1"));
        assert!(!is_valid_ingress_line("a.example"));
        assert!(!is_valid_ingress_line("https://a.example /x"));
        assert!(!is_valid_ingress_line("https://"));
    }

    #[tokio::test]
    async fn seed_and_roundtrip() {
        let (pool, _dir) = platform_test_pool().await;
        // 迁移播种默认 10(PORTAL_V1 D4)
        assert_eq!(max_api_keys_per_user(&pool).await.unwrap(), 10);
        // upsert 覆盖并保留 updated_at 更新
        set(&pool, KEY_MAX_API_KEYS_PER_USER, "11").await.unwrap();
        assert_eq!(
            get(&pool, KEY_MAX_API_KEYS_PER_USER)
                .await
                .unwrap()
                .as_deref(),
            Some("11")
        );
        assert_eq!(max_api_keys_per_user(&pool).await.unwrap(), 11);
        set(&pool, KEY_MAX_API_KEYS_PER_USER, "100").await.unwrap();
        assert_eq!(max_api_keys_per_user(&pool).await.unwrap(), 100);
    }

    // STRONTIUM_V1 D14(V372):site avatar URL 校验闭集 —— 空串合法;
    // http(s) 绝对 URL 合法;data URI / 相对路径 / 空白 / 控制字符恒非法。
    #[test]
    fn site_avatar_url_validation_closes() {
        assert!(is_valid_site_avatar_url(""));
        assert!(is_valid_site_avatar_url("https://a.example/icon.png"));
        assert!(is_valid_site_avatar_url("http://127.0.0.1:8787/f.ico"));
        // data URI 显式排除(防 base64 巨行滥用)
        assert!(!is_valid_site_avatar_url("data:image/png;base64,AAAA"));
        // 相对路径 / 裸主机 / 缺 scheme / 带空白 / 带 scheme 无宿主
        assert!(!is_valid_site_avatar_url("/icon.png"));
        assert!(!is_valid_site_avatar_url("a.example/icon.png"));
        assert!(!is_valid_site_avatar_url("http://"));
        assert!(!is_valid_site_avatar_url(" https://a.example/icon.png"));
        assert!(!is_valid_site_avatar_url("https://a.example/icon.png "));
        // 超长界
        let long = format!("https://a.example/{}", "x".repeat(2048));
        assert!(!is_valid_site_avatar_url(&long));
    }

    #[tokio::test]
    async fn corrupt_value_falls_back_and_clamps() {
        let (pool, _dir) = platform_test_pool().await;
        set(&pool, KEY_MAX_API_KEYS_PER_USER, "not-a-number")
            .await
            .unwrap();
        assert_eq!(max_api_keys_per_user(&pool).await.unwrap(), 10);
        // 越界值被钳制(防御直接改库的场景)
        set(&pool, KEY_MAX_API_KEYS_PER_USER, "99999")
            .await
            .unwrap();
        assert_eq!(max_api_keys_per_user(&pool).await.unwrap(), 100);
        set(&pool, KEY_MAX_API_KEYS_PER_USER, "0").await.unwrap();
        assert_eq!(max_api_keys_per_user(&pool).await.unwrap(), 1);
    }

    #[tokio::test]
    async fn api_key_prefix_seeded_and_validated() {
        let (pool, _dir) = platform_test_pool().await;
        // 迁移 017 播种默认 sk(PORTAL_V3 D10)
        assert_eq!(api_key_prefix(&pool).await.unwrap(), "sk");
        // 合法值生效
        set(&pool, KEY_API_KEY_PREFIX, "rs").await.unwrap();
        assert_eq!(api_key_prefix(&pool).await.unwrap(), "rs");
        // 损坏值(大写/超长/空/非法字符)回退缺省
        for bad in ["SK", "RS", "1abc", "toolongprefix", "", "sk_1", "sk-1"] {
            set(&pool, KEY_API_KEY_PREFIX, bad).await.unwrap();
            assert_eq!(api_key_prefix(&pool).await.unwrap(), "sk", "bad: {bad}");
        }
    }

    #[test]
    fn api_key_prefix_pattern_single_source() {
        assert!(is_valid_api_key_prefix("sk"));
        assert!(is_valid_api_key_prefix("rs"));
        assert!(is_valid_api_key_prefix("a1234567")); // 8 字符上限
        assert!(!is_valid_api_key_prefix(""));
        assert!(!is_valid_api_key_prefix("Sk"));
        assert!(!is_valid_api_key_prefix("1sk"));
        assert!(!is_valid_api_key_prefix("a12345678")); // 9 字符超限
        assert!(!is_valid_api_key_prefix("sk_"));
    }

    /// OBSIDIAN_V1 D5:品牌名 = 预置行(`BRAND_NAME_SEED`)唯一来源。
    /// 非法值与缺行都是 Err(旧「回退 Hermes Router 常量」二次兜底已删)。
    /// CURIUM CU-17 三臂:注册表完备性 + Int⟺bounds + Bool⟺bool 消费集。
    #[test]
    fn setting_registry_is_complete_and_typed() {
        use std::collections::{BTreeMap, BTreeSet};
        let src = include_str!("settings.rs");
        // 常量名→值映射(注册表行以常量引用登记,比较口径 = 值字符串;跨行常量取下一行;跳过注释)。
        let mut const_map: BTreeMap<String, String> = BTreeMap::new();
        let mut lines = src.lines();
        while let Some(line) = lines.next() {
            let t = line.trim();
            if !t.starts_with("pub const KEY_") {
                continue;
            }
            let Some((lhs, rhs)) = t.split_once('=') else {
                continue;
            };
            let name = lhs
                .trim_start_matches("pub const ")
                .split(':')
                .next()
                .unwrap_or("")
                .trim()
                .to_string();
            let rhs = rhs.trim().to_string();
            let val_line = if rhs.is_empty() {
                lines.next().unwrap_or("").trim().to_string()
            } else {
                rhs
            };
            const_map.insert(
                name,
                val_line
                    .trim_end_matches(';')
                    .trim()
                    .trim_matches('"')
                    .to_string(),
            );
        }
        let consts: BTreeSet<&str> = const_map.values().map(String::as_str).collect();
        // ① 完备性 + 零重复(注册表键 = 值字符串)
        let mut seen: BTreeMap<&str, SettingKind> = BTreeMap::new();
        for (key, kind) in GATEWAY_SETTING_KINDS {
            assert!(seen.insert(key, kind).is_none(), "设置键重复登记:{key}");
        }
        let registered: BTreeSet<&str> = seen.keys().copied().collect();
        assert_eq!(
            registered, consts,
            "注册表与 KEY_ 常量集必须双向等值(漏登记 = 新键无目录;多登记 = 幽灵键)"
        );
        // ② Int ⟺ GATEWAY_NUMERIC_BOUNDS 键集
        let int_registered: BTreeSet<&str> = seen
            .iter()
            .filter(|(_, k)| **k == SettingKind::Int)
            .map(|(key, _)| *key)
            .collect();
        let bounds_keys: BTreeSet<&str> = GATEWAY_NUMERIC_BOUNDS.iter().map(|b| b.key).collect();
        assert_eq!(
            int_registered, bounds_keys,
            "Int 类注册表必须与数值域登记表逐键等值"
        );
        // ③ Bool ⟺ 源码 bool 消费集(直接 bool_setting + entry_gate_enabled;
        //    名经 const_map 归一为值;junk/注释词经映射过滤)
        let mut bool_detected: BTreeSet<String> = BTreeSet::new();
        for line in src.lines() {
            let t = line.trim();
            if t.starts_with("//") {
                continue;
            }
            for needle in [
                "bool_setting(pool, ",
                "bool_setting(\n",
                "entry_gate_enabled(pool, ",
            ] {
                let _ = needle;
            }
            let mut scan = |tail: &str| {
                if let Some(kpos) = tail.find("KEY_") {
                    let name: String = tail[kpos..]
                        .chars()
                        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                        .collect();
                    if let Some(value) = const_map.get(&name) {
                        bool_detected.insert(value.clone());
                    }
                }
            };
            if let Some(pos) = t.find("bool_setting(") {
                scan(&t[pos..]);
            }
            if let Some(pos) = t.find("entry_gate_enabled(pool, ") {
                scan(&t[pos..]);
            }
        }
        let bool_registered: BTreeSet<&str> = seen
            .iter()
            .filter(|(_, k)| **k == SettingKind::Bool)
            .map(|(key, _)| *key)
            .collect();
        let bool_detected: BTreeSet<&str> = bool_detected.iter().map(String::as_str).collect();
        assert_eq!(
            bool_registered, bool_detected,
            "Bool 类注册表必须与源码 bool 消费集双向等值"
        );
        // ④ Template 面 = KEY_ERROR_ 全族(值口径);Internal 面清单化
        let template: BTreeSet<&str> = seen
            .iter()
            .filter(|(_, k)| **k == SettingKind::Template)
            .map(|(key, _)| *key)
            .collect();
        let error_consts: BTreeSet<&str> = const_map
            .iter()
            .filter(|(name, _)| name.starts_with("KEY_ERROR_"))
            .map(|(_, v)| v.as_str())
            .collect();
        assert_eq!(template, error_consts, "Template 面 = KEY_ERROR_ 全族");
        let internal: BTreeSet<&str> = seen
            .iter()
            .filter(|(_, k)| **k == SettingKind::Internal)
            .map(|(key, _)| *key)
            .collect();
        assert_eq!(
            internal,
            BTreeSet::new(),
            "Internal 面清单化(新增内部键 = 显式改判;ingress_lines 旧键随 UNQUADBIUM 令③退役)"
        );
    }

    #[tokio::test]
    async fn gateway_snapshot_load_matches_getter_semantics() {
        // CURIUM D6(CU-13):装载 = 逐键走既有 getter(单源);迁移库缺行 = 出厂语义
        let (pool, _dir) = platform_test_pool().await;
        // 平台测试池 = 身份链迁移(无网关链种子):fail-closed 布尔键先播种
        for key in [
            KEY_PROTOCOL_CONVERSION_ENABLED,
            KEY_EXPOSE_UPSTREAM_MODEL,
            // UNBITRIUM_V1 D4:快照装载含新布尔键(生产由迁移 156 播种)
            KEY_REMATCH_ON_EMPTY,
            // UNTRIPENTIUM_V1(133次令⑧):快照装载含 analytics/rankings 闸键
            // (生产由迁移 058/063/084 播种;平台测试池无网关链种子 ⇒ 先播种)
            KEY_USAGE_ANALYTICS_PUBLIC,
            KEY_RANKINGS_PUBLIC,
        ] {
            set(&pool, key, "true").await.unwrap();
        }
        set(&pool, KEY_MODELS_PUBLIC, "true").await.unwrap();
        set(&pool, KEY_ANALYTICS_HOUR_MAX_WINDOW_SECS, "172800")
            .await
            .unwrap();
        let snap = load_gateway_snapshot(&pool).await.unwrap();
        for wire in GATEWAY_WIRES {
            assert!(snap.protocol_enabled(wire), "出厂协议闸 = 启用");
        }
        assert!(
            snap.protocol_enabled("unknown-wire"),
            "未知 wire = 启用放行(同 getter)"
        );
        assert_eq!(snap.clamp_page_size(None), 20);
        assert_eq!(snap.clamp_page_size(Some(0)), 1);
        assert_eq!(
            snap.clamp_page_size(Some(10_000)),
            PAGE_SIZE_MAX_DEFAULT.min(10_000)
        );
        assert_eq!(snap.page_size_max, PAGE_SIZE_MAX_DEFAULT);
        assert_eq!(snap.brand_name, BRAND_NAME_SEED);
    }

    #[tokio::test]
    async fn gateway_snapshot_reflects_admin_write() {
        let (pool, _dir) = platform_test_pool().await;
        for key in [
            KEY_PROTOCOL_CONVERSION_ENABLED,
            KEY_EXPOSE_UPSTREAM_MODEL,
            KEY_REMATCH_ON_EMPTY,
            // UNTRIPENTIUM_V1(133次令⑧):analytics/rankings 闸键入快照,先播种
            KEY_USAGE_ANALYTICS_PUBLIC,
            KEY_RANKINGS_PUBLIC,
        ] {
            set(&pool, key, "true").await.unwrap();
        }
        set(&pool, KEY_MODELS_PUBLIC, "true").await.unwrap();
        set(&pool, KEY_PAGE_SIZE_MAX, "55").await.unwrap();
        set(&pool, KEY_ANALYTICS_HOUR_MAX_WINDOW_SECS, "172800")
            .await
            .unwrap();
        set(&pool, KEY_RESILIENCE_BACKOFF_GROWTH, "exponential")
            .await
            .unwrap();
        set(&pool, KEY_RESILIENCE_MAX_COOLDOWNS, "7").await.unwrap();
        let snap = load_gateway_snapshot(&pool).await.unwrap();
        assert_eq!(snap.page_size_max, 55);
        assert_eq!(snap.clamp_page_size(Some(80)), 55, "钳制吃新上限");
        assert_eq!(snap.resilience_backoff_growth, "exponential");
        assert_eq!(snap.resilience_max_cooldowns, 7);
    }

    #[tokio::test]
    async fn brand_name_preset_row_is_the_only_source() {
        let (pool, _dir) = platform_test_pool().await;
        // 迁移 1000 预置 = 出厂品牌(与 BRAND_NAME_SEED 同源)
        assert_eq!(brand_name(&pool).await.unwrap(), BRAND_NAME_SEED);
        set(&pool, KEY_BRAND_NAME, "  My Brand ").await.unwrap();
        assert_eq!(brand_name(&pool).await.unwrap(), "My Brand");
        // 损坏值(超限/空/控制字符)= Invalid
        for bad in [&"x".repeat(33), "", "bad\u{7}name"] {
            set(&pool, KEY_BRAND_NAME, bad).await.unwrap();
            assert!(
                matches!(brand_name(&pool).await, Err(ConfigError::Invalid { .. })),
                "bad: {bad:?}"
            );
        }
        // 删预置行 = Missing(绝不回落任何常量)
        clear_setting(&pool, KEY_BRAND_NAME).await.unwrap();
        assert!(matches!(
            brand_name(&pool).await,
            Err(ConfigError::Missing(KEY_BRAND_NAME))
        ));
    }

    #[test]
    fn brand_name_validation_single_source() {
        // ATLAS_V1 D10:校验单源 account::settings(经本模块 re-export)
        use hermes_router_account::settings as _account_settings;
        fn is_valid_brand_name(name: &str) -> bool {
            _account_settings::is_valid_brand_name(name)
        }
        assert!(is_valid_brand_name("Hermes Router"));
        assert!(is_valid_brand_name("My Brand"));
        assert!(is_valid_brand_name(&"x".repeat(32)));
        assert!(!is_valid_brand_name(""));
        assert!(!is_valid_brand_name(&"x".repeat(33)));
        assert!(!is_valid_brand_name("bad\u{7}name"));
    }

    /// OBSIDIAN_V1 D5:协议转换开关 = 预置行直取(迁移 020 播种;DYZPROSIUM_V1 R-07
    /// 改判出厂 `true`);非法值/缺行都是 Err(旧「静默回停用」兜底已删)。
    #[tokio::test]
    async fn protocol_conversion_seeded_and_fail_closed() {
        let (pool, _dir) = platform_test_pool().await;
        assert!(protocol_conversion_enabled(&pool).await.unwrap());
        set(&pool, KEY_PROTOCOL_CONVERSION_ENABLED, "true")
            .await
            .unwrap();
        assert!(protocol_conversion_enabled(&pool).await.unwrap());
        for bad in ["TRUE", "yes", "1", "", " enabled"] {
            set(&pool, KEY_PROTOCOL_CONVERSION_ENABLED, bad)
                .await
                .unwrap();
            assert!(
                matches!(
                    protocol_conversion_enabled(&pool).await,
                    Err(ConfigError::Invalid { .. })
                ),
                "bad: {bad}"
            );
        }
        clear_setting(&pool, KEY_PROTOCOL_CONVERSION_ENABLED)
            .await
            .unwrap();
        assert!(matches!(
            protocol_conversion_enabled(&pool).await,
            Err(ConfigError::Missing(KEY_PROTOCOL_CONVERSION_ENABLED))
        ));
    }

    /// OBSIDIAN_V1 D5 唯一登记豁免(V20):错误文案 fail-open —— 缺行/空白/
    /// 删键都回落本模块默认表(默认值不再由调用点传字面量),因为设置面
    /// 故障不得掩盖原始错误。
    #[tokio::test]
    async fn rendered_error_message_set_clear_and_default_table() {
        // ORION_V1 D14:文案键 —— 播种值即出厂默认;写入(含占位符)即时生效;
        // 空白回落默认(恢复默认语义);clear 删键后回落默认表
        let (pool, _dir) = platform_test_pool().await;
        let vars = [("model", "gpt-x".to_string()), ("seconds", "7".to_string())];
        // 迁移 038 播种值 = 默认表值(四端对等)
        assert_eq!(
            rendered_error_message(&pool, KEY_ERROR_MODEL_NOT_FOUND, &vars).await,
            "The model `gpt-x` does not exist or you do not have access to it."
        );
        set(
            &pool,
            KEY_ERROR_MODEL_NOT_FOUND,
            "模型 {model} 不可用,请 {seconds} 秒后重试。",
        )
        .await
        .unwrap();
        assert_eq!(
            rendered_error_message(&pool, KEY_ERROR_MODEL_NOT_FOUND, &vars).await,
            "模型 gpt-x 不可用,请 7 秒后重试。"
        );
        set(&pool, KEY_ERROR_MODEL_NOT_FOUND, "   ").await.unwrap();
        assert_eq!(
            rendered_error_message(&pool, KEY_ERROR_MODEL_NOT_FOUND, &vars).await,
            "The model `gpt-x` does not exist or you do not have access to it."
        );
        clear_setting(&pool, KEY_ERROR_MODEL_NOT_FOUND)
            .await
            .unwrap();
        assert_eq!(
            rendered_error_message(&pool, KEY_ERROR_MODEL_NOT_FOUND, &vars).await,
            "The model `gpt-x` does not exist or you do not have access to it."
        );
        // effective_error_message(管理台回读)同源回落默认表
        assert_eq!(
            effective_error_message(&pool, KEY_ERROR_MODEL_NOT_FOUND)
                .await
                .unwrap(),
            ERROR_MODEL_NOT_FOUND_DEFAULT
        );
    }

    /// APOGEE_V1 D6.1/D6.2:容量 / 查询 / 计划域键 —— 迁移播种值即缺省、
    /// 写入即时生效、越界与损坏一律回缺省(防御直接改库)。
    #[tokio::test]
    async fn apogee_capacity_keys_seeded_roundtrip_and_bounds() {
        let (pool, _dir) = platform_test_pool().await;
        // POLONIUM_V1 D6a(第七十二次业主令⑤ / 审计 CR-04)改判:
        // ① 缺省常量保持与 030 播种值对等(64 —— 四端对等不变量,见 settings_seed_parity);
        // ② **有效值恒 ≤ 硬界**:行值(含 030 播种的 64)在读取处被夹到 8MB。
        assert_eq!(
            body_limit_mb_gateway(&pool).await.unwrap(),
            BODY_LIMIT_MB_GATEWAY_HARD_MAX
        );
        // 行可能不存在(测试池只建最小模式)⇒ 用 upsert 明确「配了 64」这一前提
        sqlx::query(
            "INSERT INTO system_settings (key, value, updated_at) VALUES (?, '64', 0) \
             ON CONFLICT(key) DO UPDATE SET value = '64'",
        )
        .bind(KEY_BODY_LIMIT_MB_GATEWAY)
        .execute(&pool)
        .await
        .unwrap();
        assert_eq!(
            body_limit_mb_gateway(&pool).await.unwrap(),
            BODY_LIMIT_MB_GATEWAY_HARD_MAX,
            "配成 64 也必须夹到硬界(存量实例同受约束)"
        );
        assert_eq!(body_limit_mb_api(&pool).await.unwrap(), 8);
        assert_eq!(batch_limit(&pool).await.unwrap(), 500);
        assert_eq!(page_size_max(&pool).await.unwrap(), 100);
        assert_eq!(group_summary_limit(&pool).await.unwrap(), 200);
        assert_eq!(by_model_limit(&pool).await.unwrap(), 50);
        assert_eq!(usage_max_range_days(&pool).await.unwrap(), 366);

        // 合法写入即时生效
        set(&pool, KEY_BATCH_LIMIT, "1000").await.unwrap();
        assert_eq!(batch_limit(&pool).await.unwrap(), 1000);
        set(&pool, KEY_USAGE_MAX_RANGE_DAYS, "30").await.unwrap();
        assert_eq!(usage_max_range_days(&pool).await.unwrap(), 30);

        // 越界 / 损坏 / 空值一律回缺省(bounded_int_setting 契约)
        for bad in ["1", "0", "99999", "abc", ""] {
            set(&pool, KEY_BATCH_LIMIT, bad).await.unwrap();
            assert_eq!(batch_limit(&pool).await.unwrap(), 500, "bad: {bad}");
        }
    }

    /// APOGEE_V1 D6.1:`clamp_page_size` 单源 —— 缺省 20,上限随 settings 键变。
    #[tokio::test]
    async fn apogee_clamp_page_size_follows_setting() {
        let (pool, _dir) = platform_test_pool().await;
        assert_eq!(clamp_page_size(&pool, None).await.unwrap(), 20);
        assert_eq!(clamp_page_size(&pool, Some(0)).await.unwrap(), 1);
        assert_eq!(clamp_page_size(&pool, Some(500)).await.unwrap(), 100);
        set(&pool, KEY_PAGE_SIZE_MAX, "1000").await.unwrap();
        assert_eq!(clamp_page_size(&pool, Some(500)).await.unwrap(), 500);
        set(&pool, KEY_PAGE_SIZE_MAX, "10").await.unwrap();
        assert_eq!(clamp_page_size(&pool, Some(500)).await.unwrap(), 10);
    }

    /// APOGEE_V1 D6.2:上游超时四键 —— 播种值、写入生效、越界回缺省;
    /// 「启动生效档」清单含 connect 与两 body_limit 键。
    #[tokio::test]
    async fn apogee_upstream_timeout_keys_and_restart_list() {
        let (pool, _dir) = platform_test_pool().await;
        assert_eq!(upstream_request_timeout_secs(&pool).await.unwrap(), 600);
        assert_eq!(upstream_list_timeout_secs(&pool).await.unwrap(), 30);
        assert_eq!(stream_idle_timeout_secs(&pool).await.unwrap(), 120);
        assert_eq!(upstream_connect_timeout_secs(&pool).await.unwrap(), 10);

        set(&pool, KEY_UPSTREAM_REQUEST_TIMEOUT_SECS, "1200")
            .await
            .unwrap();
        assert_eq!(upstream_request_timeout_secs(&pool).await.unwrap(), 1200);
        set(&pool, KEY_STREAM_IDLE_TIMEOUT_SECS, "5").await.unwrap();
        assert_eq!(stream_idle_timeout_secs(&pool).await.unwrap(), 120);

        // 启动生效档 = 三项(body_limit ×2 + connect;装配期静态件)
        assert_eq!(RESTART_REQUIRED_KEYS.len(), 3);
        assert!(RESTART_REQUIRED_KEYS.contains(&KEY_BODY_LIMIT_MB_GATEWAY));
        assert!(RESTART_REQUIRED_KEYS.contains(&KEY_BODY_LIMIT_MB_API));
        assert!(RESTART_REQUIRED_KEYS.contains(&KEY_UPSTREAM_CONNECT_TIMEOUT_SECS));
        // 非启动生效键不得混入(误登记会导致管理台虚报重启)
        assert!(!RESTART_REQUIRED_KEYS.contains(&KEY_UPSTREAM_REQUEST_TIMEOUT_SECS));
        assert!(!RESTART_REQUIRED_KEYS.contains(&KEY_STREAM_IDLE_TIMEOUT_SECS));
    }

    /// IODINE_V1 D1（令①）：Uptime 窗口默认值/合法域/越界回缺省。
    #[tokio::test]
    async fn iodine_uptime_window_key() {
        let (pool, _dir) = platform_test_pool().await;
        assert_eq!(uptime_window_days(&pool).await.unwrap(), 30);

        set(&pool, KEY_UPTIME_WINDOW_DAYS, "90").await.unwrap();
        assert_eq!(uptime_window_days(&pool).await.unwrap(), 90);

        for bad in ["0", "91", "abc", ""] {
            set(&pool, KEY_UPTIME_WINDOW_DAYS, bad).await.unwrap();
            assert_eq!(uptime_window_days(&pool).await.unwrap(), 30, "bad: {bad}");
        }
        assert!(GATEWAY_NUMERIC_BOUNDS
            .iter()
            .any(|b| b.key == KEY_UPTIME_WINDOW_DAYS));
    }

    /// UNTRITRIUM 批4（令⑫a / Q5 单键）：目录指标窗（小时）默认值/合法域/越界回缺省。
    #[tokio::test]
    async fn untritrium_catalog_window_hours_key() {
        let (pool, _dir) = platform_test_pool().await;
        assert_eq!(catalog_window_hours(&pool).await.unwrap(), 3);

        set(&pool, KEY_CATALOG_WINDOW_HOURS, "72").await.unwrap();
        assert_eq!(catalog_window_hours(&pool).await.unwrap(), 72);
        set(&pool, KEY_CATALOG_WINDOW_HOURS, "2160").await.unwrap();
        assert_eq!(catalog_window_hours(&pool).await.unwrap(), 2160);

        for bad in ["0", "2161", "abc", ""] {
            set(&pool, KEY_CATALOG_WINDOW_HOURS, bad).await.unwrap();
            assert_eq!(catalog_window_hours(&pool).await.unwrap(), 3, "bad: {bad}");
        }
        assert!(GATEWAY_NUMERIC_BOUNDS
            .iter()
            .any(|b| b.key == KEY_CATALOG_WINDOW_HOURS));
    }
}

// ─── 第一百一十九次业主令①:社群群组(QQ / Telegram / 其他)─────────────

/// 设置键:群组列表(JSON 数组;`[]` = 未配置 = 顶栏不出现群组菜单)。
/// 元素 = `{kind, name, url}`;`kind` ∈ {`qq`,`telegram`,`other`}。
pub const KEY_COMMUNITY_GROUPS: &str = "community_groups";
pub const COMMUNITY_GROUPS_DEFAULT: &str = "[]";
/// 群组上限(≤ 20 条:防御性上界,超限 400)。
pub const COMMUNITY_GROUPS_MAX: usize = 20;

/// 群组列表语法校验与归一(单源:写路径、读路径与单测共用)。
///
/// 判据:JSON 数组;每项恰 `kind/name/url` 三键;`kind` 闭集;`name` 1..=64 字符
/// 无控制字符;`url` = `https?://` 绝对 URL(复用 `is_valid_site_avatar_url`
/// —— `javascript:` 等协议 fail-closed),且总长 ≤ 2048。返回归一化 JSON 文本
/// (键序固定,空数组 = `[]`)。
/// 语法错误(调用方映射 400 `invalid_community_groups` / `ConfigError::Invalid`)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommunityGroupsInvalid;

pub fn normalize_community_groups(raw: &str) -> Result<String, CommunityGroupsInvalid> {
    let value: serde_json::Value = serde_json::from_str(raw).map_err(|_| CommunityGroupsInvalid)?;
    let Some(items) = value.as_array() else {
        return Err(CommunityGroupsInvalid);
    };
    if items.len() > COMMUNITY_GROUPS_MAX {
        return Err(CommunityGroupsInvalid);
    }
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let Some(obj) = item.as_object() else {
            return Err(CommunityGroupsInvalid);
        };
        if obj.len() != 3 {
            return Err(CommunityGroupsInvalid);
        }
        let kind = obj
            .get("kind")
            .and_then(|v| v.as_str())
            .ok_or(CommunityGroupsInvalid)?;
        if !matches!(kind, "qq" | "telegram" | "other") {
            return Err(CommunityGroupsInvalid);
        }
        let name = obj
            .get("name")
            .and_then(|v| v.as_str())
            .ok_or(CommunityGroupsInvalid)?;
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 64 || name.chars().any(char::is_control) {
            return Err(CommunityGroupsInvalid);
        }
        let url = obj
            .get("url")
            .and_then(|v| v.as_str())
            .ok_or(CommunityGroupsInvalid)?;
        if !is_valid_site_avatar_url(url) {
            return Err(CommunityGroupsInvalid);
        }
        out.push(serde_json::json!({
            "kind": kind,
            "name": name,
            "url": url.trim(),
        }));
    }
    Ok(serde_json::Value::Array(out).to_string())
}

/// 读取(预置行直取;`[]` = 未配置;缺行/非法 = `ConfigError` fail-closed)。
pub async fn community_groups(pool: &SqlitePool) -> Result<Vec<serde_json::Value>, ConfigError> {
    let raw = hermes_router_account::settings::get(pool, KEY_COMMUNITY_GROUPS)
        .await?
        .ok_or(ConfigError::Missing(KEY_COMMUNITY_GROUPS))?;
    let normalized = normalize_community_groups(&raw).map_err(|_| ConfigError::Invalid {
        key: KEY_COMMUNITY_GROUPS,
        value: raw.clone(),
    })?;
    Ok(serde_json::from_str(&normalized).unwrap_or_default())
}

// ─── WO-162 令⑤:公共页脚(gen 12 播种;匿名面下发;管理面可改)──────────────

/// 公共页脚总闸(预置 true)。
pub const KEY_FOOTER_ENABLED: &str = "footer_enabled";
/// 页脚一句话简介(空串 = 不渲染)。
pub const KEY_FOOTER_TAGLINE: &str = "footer_tagline";
/// 页脚链接组 JSON(`[{"title","links":[{"label","url"}]}]`;空数组 = 不渲染)。
pub const KEY_FOOTER_LINKS: &str = "footer_links";
/// 页脚法务行(如备案号;空串 = 不渲染)。
pub const KEY_FOOTER_LEGAL: &str = "footer_legal";
pub const FOOTER_ENABLED_DEFAULT: bool = true;
pub const FOOTER_TAGLINE_DEFAULT: &str = "";
pub const FOOTER_LINKS_DEFAULT: &str = "[]";
pub const FOOTER_LEGAL_DEFAULT: &str = "";

/// 页脚链接 URL:站内相对路径(`/...`)或 http(s) 绝对 URL;禁协议相对 `//`。
pub fn is_valid_footer_link_url(value: &str) -> bool {
    let v = value.trim();
    if v.is_empty() || v.chars().count() > 2048 || v.chars().any(char::is_control) {
        return false;
    }
    if v.starts_with('/') {
        return !v.starts_with("//");
    }
    is_valid_site_avatar_url(v)
}

fn footer_text_ok(value: &str, max: usize) -> bool {
    let t = value.trim();
    t.chars().count() <= max && !t.chars().any(char::is_control)
}

/// 页脚链接组校验失败(unit 语义;调用方统一映射 400 `invalid_footer_links`)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FooterLinksInvalid;

impl std::fmt::Display for FooterLinksInvalid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("invalid footer links")
    }
}
impl std::error::Error for FooterLinksInvalid {}

/// 归一化 + 校验页脚链接组(≤6 组 × 每组 ≤8 链接;标题/标签 1..=40 字符)。
pub fn normalize_footer_links(raw: &str) -> Result<String, FooterLinksInvalid> {
    let value: serde_json::Value = serde_json::from_str(raw).map_err(|_| FooterLinksInvalid)?;
    let groups = value.as_array().ok_or(FooterLinksInvalid)?;
    if groups.len() > 6 {
        return Err(FooterLinksInvalid);
    }
    let mut out = Vec::with_capacity(groups.len());
    for group in groups {
        let obj = group.as_object().ok_or(FooterLinksInvalid)?;
        if obj.len() != 2 {
            return Err(FooterLinksInvalid);
        }
        let title = obj
            .get("title")
            .and_then(|v| v.as_str())
            .ok_or(FooterLinksInvalid)?;
        if title.trim().is_empty()
            || title.chars().count() > 40
            || title.chars().any(char::is_control)
        {
            return Err(FooterLinksInvalid);
        }
        let links = obj
            .get("links")
            .and_then(|v| v.as_array())
            .ok_or(FooterLinksInvalid)?;
        if links.len() > 8 {
            return Err(FooterLinksInvalid);
        }
        let mut items = Vec::with_capacity(links.len());
        for link in links {
            let o = link.as_object().ok_or(FooterLinksInvalid)?;
            if o.len() != 2 {
                return Err(FooterLinksInvalid);
            }
            let label = o
                .get("label")
                .and_then(|v| v.as_str())
                .ok_or(FooterLinksInvalid)?;
            let url = o
                .get("url")
                .and_then(|v| v.as_str())
                .ok_or(FooterLinksInvalid)?;
            if label.trim().is_empty()
                || label.chars().count() > 40
                || label.chars().any(char::is_control)
                || !is_valid_footer_link_url(url)
            {
                return Err(FooterLinksInvalid);
            }
            items.push(serde_json::json!({
                "label": label.trim(),
                "url": url.trim(),
            }));
        }
        out.push(serde_json::json!({
            "title": title.trim(),
            "links": items,
        }));
    }
    Ok(serde_json::Value::Array(out).to_string())
}

/// 严格布尔读(缺行/非法 = `ConfigError`,不静默降级 —— 页脚是匿名面契约)。
async fn strict_bool_setting(
    pool: &crate::db::DbPool,
    key: &'static str,
) -> Result<bool, ConfigError> {
    let raw = hermes_router_account::settings::get(pool, key)
        .await?
        .ok_or(ConfigError::Missing(key))?;
    match raw.as_str() {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(ConfigError::Invalid { key, value: raw }),
    }
}

pub async fn footer_enabled(pool: &SqlitePool) -> Result<bool, ConfigError> {
    strict_bool_setting(pool, KEY_FOOTER_ENABLED).await
}

pub async fn footer_tagline(pool: &SqlitePool) -> Result<String, ConfigError> {
    footer_text(pool, KEY_FOOTER_TAGLINE).await
}

pub async fn footer_legal(pool: &SqlitePool) -> Result<String, ConfigError> {
    footer_text(pool, KEY_FOOTER_LEGAL).await
}

async fn footer_text(pool: &crate::db::DbPool, key: &'static str) -> Result<String, ConfigError> {
    let raw = hermes_router_account::settings::get(pool, key)
        .await?
        .ok_or(ConfigError::Missing(key))?;
    if footer_text_ok(&raw, 500) {
        Ok(raw.trim().to_string())
    } else {
        Err(ConfigError::Invalid { key, value: raw })
    }
}

/// 读取页脚链接组(预置 `[]`;缺行/非法 = `ConfigError` fail-closed)。
pub async fn footer_links(pool: &SqlitePool) -> Result<Vec<serde_json::Value>, ConfigError> {
    let raw = hermes_router_account::settings::get(pool, KEY_FOOTER_LINKS)
        .await?
        .ok_or(ConfigError::Missing(KEY_FOOTER_LINKS))?;
    let normalized = normalize_footer_links(&raw).map_err(|_| ConfigError::Invalid {
        key: KEY_FOOTER_LINKS,
        value: raw.clone(),
    })?;
    Ok(serde_json::from_str(&normalized).unwrap_or_default())
}

#[cfg(test)]
mod response_compression_tests {
    use super::*;

    /// WO-141 令⑤:出厂默认 = 启用;缓存翻转即时反映(热路径零 DB 查询,
    /// 管理端写路径同步翻转)。
    #[test]
    fn compression_cache_defaults_on_and_flips() {
        assert!(response_compression_cached());
        set_response_compression_cached(false);
        assert!(!response_compression_cached());
        set_response_compression_cached(true);
        assert!(response_compression_cached());
    }
}
