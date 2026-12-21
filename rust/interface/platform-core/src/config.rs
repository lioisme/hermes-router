//! 配置加载(BP §12.2)。优先级:环境变量 > 配置文件(`--config`) > 默认值。
//! 配置文件缺失非错误;监听地址与数据库路径亦可由命令行覆盖(见 hermes-router)。

use std::env;
use std::path::Path;

/// 本地配置文件(单机内嵌模式遗留;字段均可选,与环境变量合并)。
///
/// **YTTERBIUM_V1 D2(业主令②):旧种子字段 `admin_password`/`admin_email` 已删除** ——
/// 管理员 = 首个注册用户(账号域独占判定),部署方无「配置即生成管理员」通道。
/// 历史配置文件里残留的这两个键被 serde 忽略(未知字段默认容忍,不解析失败)。
#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct ConfigFile {
    pub jwt_secret: Option<String>,
    /// 渠道凭据 AEAD 主密钥(PORTAL_V2 D1:配置文件支持,优先级低于 env)
    pub channel_secret: Option<String>,
}

impl ConfigFile {
    /// 读取配置文件;不存在返回 `Ok(None)`(非错误)。容忍 UTF-8 BOM。
    pub fn load(path: &Path) -> Result<Option<Self>, String> {
        if !path.exists() {
            return Ok(None);
        }
        let raw = std::fs::read_to_string(path)
            .map_err(|e| format!("read config file {}: {e}", path.display()))?;
        let raw = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
        let file: Self = serde_json::from_str(raw)
            .map_err(|e| format!("parse config file {}: {e}", path.display()))?;
        Ok(Some(file))
    }
}

/// 取值优先级:环境变量 → 配置文件 → 默认值。
fn pick(env_name: &str, file: Option<&str>, default: &str) -> String {
    env::var(env_name)
        .map(|v| v.trim().to_string())
        .ok()
        .filter(|v| !v.is_empty())
        .or_else(|| file.map(str::to_string))
        .unwrap_or_else(|| default.to_string())
}

fn env_or(name: &str, default: &str) -> String {
    env::var(name)
        .map(|v| v.trim().to_string())
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| default.to_string())
}

/// 数据库后端类型(T4 数据库抽象;配置面判定,不新增 `Config` 字段)。
///
/// 本期仅 SQLite 可运行;Postgres 的 DSN 能被识别但后端未编译进二进制,
/// 启动期显式失败(`init_pool`),禁止静默回落 SQLite。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DbKind {
    Sqlite,
    Postgres,
}

impl DbKind {
    /// `DATABASE_URL` 判定:仅 `postgres://` / `postgresql://` 前缀为 Postgres;
    /// 其余(SQLite 文件路径、`sqlite:` URL、`:memory:`)一律 SQLite。
    /// 大小写不敏感,前后空白容忍。
    pub fn from_database_url(url: &str) -> Self {
        let url = url.trim().to_ascii_lowercase();
        if url.starts_with("postgres://") || url.starts_with("postgresql://") {
            Self::Postgres
        } else {
            Self::Sqlite
        }
    }
}

#[derive(Debug, Clone)]
pub struct Config {
    pub bind_addr: String,
    pub port: u16,
    /// BP §12.2 `DATABASE_URL`:SQLite 文件路径
    pub database_url: String,
    /// BP §12.2 `JWT_SECRET`(hex,≥32 字节)。未设置时生成随机密钥并告警。
    pub jwt_secret_hex: String,
    /// 旧 JWT 密钥(平滑轮换;BP §11 "定期轮换")
    pub jwt_secret_old_hex: Option<String>,
    // APOGEE_V1 D4.3:`JWT_ACCESS_TTL/JWT_REFRESH_TTL` env 通道物理退役 ——
    // 会话 TTL 升格 settings 键(`jwt_*_ttl_secs`,逐请求读取,改后新签发即生效);
    // AP11 禁 env 回潮。
    // APOGEE_V1 D6.3-G7:OpenAI/Anthropic 接入点覆盖两死字段物理退役 —— 015/016
    // 驱动体系接管后全仓零消费者(env 播种链早已死,AP13 禁回潮);
    // `.env.example` 对应「服务商凭据」示例同步清除。
    /// CHANNEL_V1 D1 `HERMES_ROUTER_CHANNEL_SECRET`:渠道凭据 AEAD 主密钥(hex/base64 32 字节
    /// 或任意口令 SHA-256 派生);未配置时拒绝创建/更新带凭据的渠道(fail-closed)
    pub channel_secret: String,
    /// CURIUM_V1 D1(令① / CU-04):主密钥来源可观测位
    /// (explicit | file | auto-generated | unset)。由
    /// [`Config::ensure_master_secret`] 就位;/ready 出参与密钥丢失预判
    /// (存量密文行在而来源为自动生成 ⇒ 降级)只读本位,不重读文件。
    pub channel_secret_source: String,
    // SUMMIT_V1 D1:BP §12.2 `RATE_LIMIT_PER_MIN` / `HERMES_ROUTER_RATE_LIMIT_TPM`
    // 两字段随系统默认限速整体退役 —— 推理限额唯一事实源 = 订阅计划三轴,
    // env 不再播种任何限额。
    /// BP §12.2 `STATIC_DIR`:前端构建产物目录(后端托管)
    pub static_dir: String,
    // YTTERBIUM_V1 D2(业主令②):旧管理员种子面 `admin_email`/`admin_email_explicit`
    // /`admin_password` 已整条退役 —— 管理员 = 首个注册用户(账号域独占判定)。
    // 字段从结构体中删除,`ADMIN_EMAIL`/`ADMIN_PASSWORD` env 不再被读取。
    /// 部署环境:dev | production(决定 Cookie Secure 等默认行为)
    pub environment: String,
    /// 部署角色(CALIFORNIUM_V1 D1 / CF-02 `HERMES_ROUTER_DEPLOYMENT_ROLE`):
    /// `standalone`(缺省)| `staging`(持久化测试环境 —— 独立库,发版默认保留)
    /// | `test-replica`(历史角色 —— 库为生产在线备份副本、每次发版覆盖;
    /// 仅保留解析兼容,EINSTEINIUM_V1 起新部署禁用)。
    /// /ready 与 /public/config 下发,管理台按角色渲染徽章。
    /// 非法值启动即 panic(fail-closed,与受信代理 CIDR 同律)。
    pub deployment_role: String,
    /// 受信代理 CIDR 列表(PRISM_V1 D8 `HERMES_ROUTER_TRUSTED_PROXIES`,逗号分隔;
    /// 配置面三通道 = CLI `--trusted-proxy` / env / 配置文件)。真实 IP 解析
    /// 信任边界 —— 直连对端命中网段才采纳转发头(XFF 右→左逐跳解析)。
    /// APOGEE_V1 D5:env 降级为**首次播种源** —— settings 键
    /// `trusted_proxy_cidrs` 为运行时唯一事实源(管理台可改,热重建);
    /// 本字段仅在键缺行时被播种链消费。空(缺省)= 恒取对端(防伪造)。
    pub trusted_proxies: Vec<String>,
    /// /metrics 鉴权 token(空 = 仅环回可读)
    pub metrics_token: String,
    /// SQLite 连接池上限
    pub db_max_connections: u32,
    /// SQLite 忙等超时毫秒
    pub db_busy_timeout_ms: u64,
    /// HARMONY_V1 D7 + PINNACLE_V1 D2:`HERMES_ROUTER_PUBLIC_BASE_URL` 显式覆盖位。
    /// Some → OAuth 全链携带 `redirect_uri = {base}/auth?provider={id}`(单线路
    /// 锁定);None/空 = 随当前访问域派生(受信 XFH/Host,多线路),无合法来源
    /// 时不携带(GitHub 登记回调兜底;Google 等强制平台须配置)。
    pub public_base_url: Option<String>,
    /// OGANESSON_V1 T2.3(要求 5):**控制台/前端对外基址**
    /// (`HERMES_ROUTER_CONSOLE_BASE_URL` / `--console-base-url`;仅部署期配置,
    /// 不是运行时设置)。OAuth 回调落前端域、支付 `return_url` 指向控制台;
    /// None/空 = 回落 `public_base_url` / 请求域派生(单线路既有语义不变)。
    pub console_base_url: Option<String>,
    /// OGANESSON_V1 T2.3:跨源白名单(`HERMES_ROUTER_CORS_ALLOWED_ORIGINS`,逗号
    /// 分隔的完整 origin;空 = 不启用 CORS,同源部署零变化)。不启 credentials
    /// (前端用 Authorization 头,不依赖跨站 cookie)。
    pub cors_allowed_origins: Vec<String>,
    /// OGANESSON_V1 T2.4:内嵌前端启停(`HERMES_ROUTER_WEBUI_ENABLED`,缺省 true;
    /// false ⇒ 文档腿统一 JSON 404、`/health.webui = "disabled"`)。Docker
    /// compose 可配置;前后端分离部署可关闭以缩小二进制面。
    pub webui_enabled: bool,
}

/// 主密钥持久化文件名(与数据库同目录;PORTAL_V2 §5.1.1)。
const MASTER_SECRET_FILE: &str = "hermes-router.secret";

/// JWT 签名密钥持久化文件名(YTTRIUM_V1 D4.5/V240;与数据库同目录)。
const JWT_SECRET_FILE: &str = "hermes-router.jwt-secret";

impl Config {
    /// 当前 `DATABASE_URL` 的后端类型(T4;纯判定,不触碰连接)。
    pub fn db_kind(&self) -> DbKind {
        DbKind::from_database_url(&self.database_url)
    }

    /// 受信代理解析(PRISM_V1 D8;APOGEE_V1 D5 语义收窄 = 播种源解析):
    /// 原始 CIDR 串 → 解析核 `net::Cidr`。非法条目启动失败(fail-closed,
    /// 同 public_base_url 处置)。旧过渡布尔 `HERMES_ROUTER_TRUST_PROXY` 物理退役。
    pub fn resolved_trusted_proxies(&self) -> Vec<hermes_core_primitives::net::Cidr> {
        let mut out = Vec::with_capacity(self.trusted_proxies.len());
        for raw in &self.trusted_proxies {
            match hermes_core_primitives::net::Cidr::parse(raw) {
                Some(c) => out.push(c),
                None => {
                    panic!("HERMES_ROUTER_TRUSTED_PROXIES contains an invalid CIDR entry: `{raw}`")
                }
            }
        }
        out
    }

    /// 渠道主密钥加载链(PORTAL_V2 §5.1.1,D1)。由启动装配层在确定**最终**
    /// 数据库路径后调用(嵌入式部署可覆盖 database_url):
    ///
    /// 1. env `HERMES_ROUTER_CHANNEL_SECRET` / 配置文件字段(非空)→ 直接使用;
    /// 2. 数据库同目录 `hermes-router.secret` 已存在 → 读取使用;
    /// 3. 否则生成 32 字节 CSPRNG 随机数(hex)落盘(0600)后使用。
    ///
    /// 失败策略:落盘失败 → 保持空串(凭据写入/回看维持既有 fail-closed 语义),
    /// 绝不静默用临时密钥启动(跨重启密文失效)。日志只输出来源与路径,不输出密钥。
    pub fn ensure_master_secret(&mut self) {
        if !self.channel_secret.is_empty() {
            self.channel_secret_source = "explicit".into();
            tracing::info!("master secret source: explicit (env or config file)");
            return;
        }
        let Some(path) = master_secret_path(&self.database_url) else {
            tracing::warn!(
                "cannot derive master secret file location from database path; \
                 master secret stays unset (fail-closed)"
            );
            return;
        };
        if let Ok(existing) = std::fs::read_to_string(&path) {
            let trimmed = existing.trim();
            if !trimmed.is_empty() {
                self.channel_secret = trimmed.to_string();
                self.channel_secret_source = "file".into();
                tracing::info!(
                    source = "file",
                    "master secret loaded from persisted key file"
                );
                return;
            }
            // 损坏文件(空白/空行):先移除,否则 unix create_new 会 AlreadyExists
            let _ = std::fs::remove_file(&path);
        }
        let secret = generate_hex_secret();
        match persist_secret_file(&path, &secret) {
            Ok(()) => {
                self.channel_secret = secret;
                self.channel_secret_source = "auto-generated".into();
                tracing::info!(
                    source = "auto-generated",
                    "master secret generated and persisted next to the database"
                );
            }
            Err(e) => tracing::error!(
                error = %e,
                "failed to persist master secret; it stays unset (fail-closed)"
            ),
        }
    }
    /// JWT 签名密钥持久化(YTTRIUM_V1 D4.5/V240,业主令④「重启免登录」的根因
    /// 修复)。加载链与主密钥同范式:env/配置字段 > DB 同目录
    /// `hermes-router.jwt-secret`(0600,首启生成 / 次启复用)> 临时密钥兜底。
    /// 病灶:缺省路径每次启动即时生成临时密钥(`build_jwt`),所有 access/refresh
    /// 令牌跨重启验签必败 = 默认部署形态下每次发版全员强制重登录。
    /// 失败策略:文件不可读写 = 回落临时密钥 + warn(JWT 无落库密文依赖,
    /// 不像主密钥必须 fail-closed;会话损失已由日志声明)。
    pub fn ensure_jwt_secret(&mut self) {
        if !self.jwt_secret_hex.is_empty() {
            tracing::info!("jwt secret source: explicit (env or config file)");
            return;
        }
        let Some(path) = jwt_secret_path(&self.database_url) else {
            tracing::warn!(
                "cannot derive jwt secret file location from database path;                  sessions will not survive restart (ephemeral key)"
            );
            return;
        };
        if let Ok(existing) = std::fs::read_to_string(&path) {
            let trimmed = existing.trim();
            if !trimmed.is_empty() {
                self.jwt_secret_hex = trimmed.to_string();
                tracing::info!(
                    source = "file",
                    "jwt secret loaded from persisted key file (sessions survive restarts)"
                );
                return;
            }
            let _ = std::fs::remove_file(&path);
        }
        let secret = generate_hex_secret();
        match persist_secret_file(&path, &secret) {
            Ok(()) => {
                self.jwt_secret_hex = secret;
                tracing::info!(
                    source = "auto-generated",
                    "jwt secret generated and persisted next to the database"
                );
            }
            Err(e) => tracing::error!(
                error = %e,
                "failed to persist jwt secret; falling back to ephemeral key                  (sessions will not survive restart)"
            ),
        }
    }
}

/// 从数据库路径推导主密钥文件路径(同目录 `hermes-router.secret`)。
/// `:memory:` / 空路径无持久化语义,返回 None(密钥保持空,维持 fail-closed)。
/// PINNACLE_V1 D0:对轮换端点可达(pub(crate)),用于密钥文件同步覆写判定。
pub fn master_secret_path(database_url: &str) -> Option<std::path::PathBuf> {
    let url = database_url.trim();
    if url.is_empty() || url == ":memory:" {
        return None;
    }
    let db = std::path::Path::new(url);
    let dir = db
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(std::path::Path::new("."));
    Some(dir.join(MASTER_SECRET_FILE))
}

/// 从数据库路径推导 JWT 密钥文件路径(YTTRIUM_V1 D4.5;同 master_secret_path)。
fn jwt_secret_path(database_url: &str) -> Option<std::path::PathBuf> {
    let url = database_url.trim();
    if url.is_empty() || url == ":memory:" {
        return None;
    }
    let db = std::path::Path::new(url);
    let dir = db
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(std::path::Path::new("."));
    Some(dir.join(JWT_SECRET_FILE))
}

/// 32 字节 CSPRNG → 64 位小写 hex(与 crypto::master_key 的 32B-hex 直取路径对齐)。
fn generate_hex_secret() -> String {
    use rand::RngCore;
    let mut bytes = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    let mut out = String::with_capacity(64);
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

/// 落盘主密钥:独占创建 + Unix 0600;Windows 无可移植 0600,尽力而为并交由部署收紧。
fn persist_secret_file(path: &std::path::Path, secret: &str) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)?;
        f.write_all(secret.as_bytes())?;
        Ok(())
    }
    #[cfg(not(unix))]
    {
        let _ = secret;
        std::fs::write(path, secret)
    }
}

/// HARMONY_V1 D7:对外基址归一与校验。空/缺省 = None(不发 redirect_uri);
/// 须为 http(s) URL 且去尾斜杠;非法值启动即 panic(fail-fast —— 该值错误
/// 会导致 OAuth 回调整体失效,静默降级只会延迟暴露)。
fn normalize_public_base_url(raw: &str) -> Option<String> {
    normalize_base_url(raw, "HERMES_ROUTER_PUBLIC_BASE_URL")
}

/// 基址归一(public/console 同形;空 = None,非法启动即 panic)。
fn normalize_base_url(raw: &str, env_name: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let stripped = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"));
    match stripped {
        Some(rest) if !rest.is_empty() => Some(trimmed.trim_end_matches('/').to_string()),
        _ => panic!(
            "{env_name} is not a valid base URL (expected absolute URL with scheme https:// or http://, no query/fragment): `{trimmed}`"
        ),
    }
}

impl Config {
    pub fn load_with_file(path: Option<&Path>) -> Self {
        let file = match path {
            Some(p) => ConfigFile::load(p).unwrap_or_else(|e| panic!("{e}")),
            None => None,
        };
        let file = file.as_ref();

        let environment = env_or("HERMES_ROUTER_ENV", "dev");
        let deployment_role = {
            let v = env_or("HERMES_ROUTER_DEPLOYMENT_ROLE", "standalone")
                .trim()
                .to_ascii_lowercase();
            match v.as_str() {
                "standalone" | "staging" | "test-replica" => v,
                other => panic!(
                    "HERMES_ROUTER_DEPLOYMENT_ROLE invalid: `{other}` (expected `standalone`, `staging` or legacy `test-replica`)"
                ),
            }
        };
        Self {
            bind_addr: env_or("BIND_ADDR", "0.0.0.0"),
            port: env::var("PORT")
                .ok()
                .and_then(|t| t.trim().parse().ok())
                .unwrap_or(2017),
            database_url: env_or("DATABASE_URL", "hermes-router.db"),
            jwt_secret_hex: pick("JWT_SECRET", file.and_then(|f| f.jwt_secret.as_deref()), ""),
            jwt_secret_old_hex: {
                let v = env::var("JWT_SECRET_OLD").unwrap_or_default();
                let v = v.trim().to_string();
                if v.is_empty() {
                    None
                } else {
                    Some(v)
                }
            },
            // APOGEE_V1 D6.3-G7:服务商接入点覆盖 env 读取随死字段退役移除
            // PORTAL_V2 D1:env > 配置文件;两者皆空时由 ensure_master_secret
            // 在启动装配阶段回退到 hermes-router.secret / 自动生成(见 bootstrap)
            channel_secret: pick(
                "HERMES_ROUTER_CHANNEL_SECRET",
                file.and_then(|f| f.channel_secret.as_deref()),
                "",
            ),
            channel_secret_source: "unset".into(),
            static_dir: env_or("STATIC_DIR", ""),

            environment,
            deployment_role,
            // PRISM_V1 D8:受信代理列表(env 逗号分隔;CLI/文件经装配层覆盖)
            trusted_proxies: env_or("HERMES_ROUTER_TRUSTED_PROXIES", "")
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect(),
            // APOGEE_V1 D5:旧过渡布尔 `HERMES_ROUTER_TRUST_PROXY` 物理退役
            // (受信边界 = settings 键 `trusted_proxy_cidrs`,env 列表仅播种源)
            metrics_token: env::var("HERMES_ROUTER_METRICS_TOKEN")
                .unwrap_or_default()
                .trim()
                .to_string(),
            db_max_connections: env::var("DB_MAX_CONNECTIONS")
                .ok()
                .and_then(|t| t.trim().parse::<u32>().ok())
                .filter(|n| *n > 0)
                // UNPENTENNIUM D5(令⑤):缺省 2→8 与 Default(test)档统一 —— WO-148
                // 根修当年只固化了 Default 档,from_env 生产路径仍 2 = 口径分叉
                // (两卡长读 + 2 连接饥饿,/ready 5s 窗 503 同律;WAL 读并发写串行)。
                .unwrap_or(8),
            db_busy_timeout_ms: env::var("HERMES_ROUTER_DB_BUSY_TIMEOUT_MS")
                .ok()
                .and_then(|t| t.trim().parse().ok())
                .unwrap_or(10_000),
            // PHOSPHORUS_V1(业主令):全局在飞准入闸物理退役 —— 有多少请求接待
            // 多少请求,产品侧不设并发/内存类门槛;写侧由 sink 队列背压保零丢失。
            // APOGEE_V1 D6.2:流式空闲超时 env 键升格 settings(物理退役 env 通道;
            // `stream_idle_timeout_secs` 每流建立读库)。
            // HARMONY_V1 D7:对外基址(空 = None;非法启动失败)
            public_base_url: normalize_public_base_url(&env_or(
                "HERMES_ROUTER_PUBLIC_BASE_URL",
                "",
            )),
            // OGANESSON_V1 T2.3:控制台基址(空 = None,回落 public_base_url/请求域)
            console_base_url: normalize_base_url(
                &env_or("HERMES_ROUTER_CONSOLE_BASE_URL", ""),
                "HERMES_ROUTER_CONSOLE_BASE_URL",
            ),
            // OGANESSON_V1 T2.3:跨源白名单(默认空 = 不启用)
            cors_allowed_origins: env_or("HERMES_ROUTER_CORS_ALLOWED_ORIGINS", "")
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| s.trim_end_matches('/').to_string())
                .collect(),
            // OGANESSON_V1 T2.4:内嵌前端启停(默认 on)
            webui_enabled: !matches!(
                env_or("HERMES_ROUTER_WEBUI_ENABLED", "true")
                    .to_ascii_lowercase()
                    .as_str(),
                "false" | "0" | "off" | "no"
            ),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests_support_config {
    use super::Config;
    /// 最小配置构造(与网关 tests_support::test_config 同形;platform 测试
    /// 零网关装配依赖)。
    pub(crate) fn platform_test_config(db_url: &str) -> Config {
        Config {
            bind_addr: "127.0.0.1".into(),
            port: 0,
            database_url: db_url.to_string(),
            jwt_secret_hex: "b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2".into(),
            jwt_secret_old_hex: None,
            channel_secret: "abababababababababababababababababababababababababababababababab"
                .into(),
            channel_secret_source: "explicit".into(),
            static_dir: String::new(),
            environment: "test".into(),
            deployment_role: "standalone".into(),
            trusted_proxies: Vec::new(),
            metrics_token: String::new(),
            // 单进程单库只有一个 SQLite 写者；单连接串行化请求，消除池内锁竞争。
            db_max_connections: 1,
            db_busy_timeout_ms: 0,
            public_base_url: None,
            console_base_url: None,
            cors_allowed_origins: Vec::new(),
            webui_enabled: true,
        }
    }

    #[cfg(test)]
    mod tests {}
    use super::*;
    use std::io::Write;
    use std::sync::{Mutex, MutexGuard};

    static ENV_LOCK: Mutex<()> = Mutex::new(());

    fn env_lock() -> MutexGuard<'static, ()> {
        ENV_LOCK.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn write_tmp(json: &str) -> (tempfile::NamedTempFile, String) {
        let mut f = tempfile::NamedTempFile::new().unwrap();
        let path = f.path().to_string_lossy().to_string();
        f.write_all(json.as_bytes()).unwrap();
        (f, path)
    }

    #[test]
    fn defaults_match_blueprint_section_12_2() {
        let _guard = env_lock();
        for k in ["DATABASE_URL", "STATIC_DIR", "PORT"] {
            std::env::remove_var(k);
        }
        let cfg = Config::load_with_file(None);
        // APOGEE_V1 D4.3:JWT TTL 断言随 env 通道退役(改 settings 键,见
        // `hermes-router-account settings::jwt_*_ttl_secs` 测试)
        assert_eq!(cfg.database_url, "hermes-router.db");
        assert_eq!(cfg.static_dir, "");
    }

    #[test]
    fn admin_seed_env_retired_ignores_legacy_file_keys() {
        // YTTERBIUM_V1 D2(业主令②):`ADMIN_EMAIL`/`ADMIN_PASSWORD` 不再被读取 ——
        // 配置文件里残留的旧种子键(`admin_email`)必须被 serde 容忍忽略而不炸,
        // 管理员 = 首个注册用户(账号域独占判定),部署方无「配置即生成管理员」通道。
        let _guard = env_lock();
        std::env::set_var("ADMIN_EMAIL", "env@hermes-router.local");
        std::env::set_var("ADMIN_PASSWORD", "legacySecret123");
        let (_f, path) =
            write_tmp(r#"{"admin_email":"file@hermes-router.local","admin_password":"x"}"#);
        let cfg = Config::load_with_file(Some(std::path::Path::new(&path)));
        std::env::remove_var("ADMIN_EMAIL");
        std::env::remove_var("ADMIN_PASSWORD");
        assert_eq!(cfg.database_url, "hermes-router.db");
    }

    #[test]
    fn public_base_url_normalized_or_none() {
        assert_eq!(normalize_public_base_url(""), None);
        assert_eq!(normalize_public_base_url("   "), None);
        assert_eq!(
            normalize_public_base_url("https://auth.example.com/"),
            Some("https://auth.example.com".to_string())
        );
        assert_eq!(
            normalize_public_base_url("  http://10.0.0.8:2017  "),
            Some("http://10.0.0.8:2017".to_string())
        );
        // 非法 scheme/裸主机名 → 启动失败(fail-fast)
        for bad in ["ftp://x", "auth.example.com", "https://"] {
            let result = std::panic::catch_unwind(|| normalize_public_base_url(bad));
            assert!(result.is_err(), "`{bad}` must be rejected");
        }
    }

    /// YTTERBIUM_V1 D2(业主令②):`ADMIN_PASSWORD` 配置面退役 —— 旧两个弱口令
    /// 用例(种子面 panic)改判为「弱口令 env 不再影响加载」。弱口令拦截的权威
    /// 判据已由账号域注册/密码策略承担(`account::settings::password_policy`),
    /// 与管理员来源无关 ⇒ 本面不再有口令闸。
    #[test]
    fn retired_admin_password_env_is_inert() {
        let _guard = env_lock();
        for weak in ["admin123", "short", ""] {
            std::env::set_var("ADMIN_PASSWORD", weak);
            let result = std::panic::catch_unwind(|| Config::load_with_file(None));
            std::env::remove_var("ADMIN_PASSWORD");
            assert!(result.is_ok(), "`{weak}` must no longer gate config load");
        }
    }

    // ─── PORTAL_V2 §5.1.1:主密钥加载链 ─────────────────────────────────────────

    fn secret_config(dir: &tempfile::TempDir) -> Config {
        // load_with_file 读 env,须持 env_lock 与其他 env 操作测试互斥
        let _guard = env_lock();
        let db = dir.path().join("test.db");
        Config {
            database_url: db.to_string_lossy().to_string(),
            channel_secret: String::new(),
            environment: "test".into(),
            deployment_role: "standalone".into(),
            ..Config::load_with_file(None)
        }
    }

    #[test]
    fn master_secret_generated_persisted_and_reused() {
        let dir = tempfile::tempdir().unwrap();
        let mut cfg = secret_config(&dir);
        cfg.ensure_master_secret();
        let first = cfg.channel_secret.clone();
        assert_eq!(first.len(), 64, "32B hex");
        assert!(first.chars().all(|c| c.is_ascii_hexdigit()));

        // 落盘文件与密钥一致
        let file = dir.path().join(MASTER_SECRET_FILE);
        assert_eq!(std::fs::read_to_string(&file).unwrap().trim(), first);

        // 重启(新 Config 实例)复用同一密钥(密文跨重启可解)
        let mut cfg2 = secret_config(&dir);
        cfg2.ensure_master_secret();
        assert_eq!(cfg2.channel_secret, first);
    }

    #[test]
    fn master_secret_explicit_source_wins_without_side_effects() {
        let dir = tempfile::tempdir().unwrap();
        let mut cfg = secret_config(&dir);
        cfg.channel_secret = "aabbccdd".repeat(8);
        cfg.ensure_master_secret();
        assert_eq!(cfg.channel_secret, "aabbccdd".repeat(8));
        assert!(!dir.path().join(MASTER_SECRET_FILE).exists());
    }

    #[test]
    fn master_secret_corrupt_file_regenerated() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(MASTER_SECRET_FILE), "   \n").unwrap();
        let mut cfg = secret_config(&dir);
        cfg.ensure_master_secret();
        assert_eq!(cfg.channel_secret.len(), 64, "空文件应重新生成");
    }

    #[test]
    fn master_secret_memory_db_stays_fail_closed() {
        let _guard = env_lock();
        let mut cfg = Config {
            database_url: ":memory:".into(),
            channel_secret: String::new(),
            ..Config::load_with_file(None)
        };
        cfg.ensure_master_secret();
        assert!(
            cfg.channel_secret.is_empty(),
            "内存库无持久化语义,维持 fail-closed"
        );
    }
}

#[cfg(test)]
mod jwt_secret_tests {
    use super::tests_support_config::platform_test_config;

    /// YTTRIUM_V1 D4.5(V240):JWT 密钥持久化往返 —— 首启生成落盘,次启复用
    /// 同值(重启会话存活的机制本体)。
    #[test]
    fn jwt_secret_persists_and_reloads() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("test.sqlite");
        let db_url = db.to_string_lossy().to_string();
        let mut cfg = platform_test_config(&db_url);
        cfg.jwt_secret_hex = String::new();
        cfg.ensure_jwt_secret();
        assert_eq!(cfg.jwt_secret_hex.len(), 64, "32B hex");
        let first = cfg.jwt_secret_hex.clone();
        // 次启:新实例同路径 → 读回同密钥(验签跨重启成立的前提)
        let mut cfg2 = platform_test_config(&db_url);
        cfg2.jwt_secret_hex = String::new();
        cfg2.ensure_jwt_secret();
        assert_eq!(cfg2.jwt_secret_hex, first, "次启必须复用持久化密钥");
        // 显式 env/配置字段 = 最高优先(不读写文件)
        let mut cfg3 = platform_test_config(&db_url);
        cfg3.jwt_secret_hex = "explicit".into();
        cfg3.ensure_jwt_secret();
        assert_eq!(cfg3.jwt_secret_hex, "explicit");
    }
}

#[cfg(test)]
mod db_kind_tests {
    use super::tests_support_config::platform_test_config;
    use super::DbKind;

    /// T4:URL 判定闭集 —— 文件路径 / sqlite: / :memory: = SQLite;
    /// postgres:// / postgresql:// = Postgres(大小写与空白容忍)。
    #[test]
    fn from_database_url_classifies_backends() {
        for sqlite in [
            "hermes-router.db",
            "/var/lib/hermes/router.db",
            "sqlite:///tmp/router.db",
            ":memory:",
            "file:router.db?mode=rwc",
        ] {
            assert_eq!(
                DbKind::from_database_url(sqlite),
                DbKind::Sqlite,
                "`{sqlite}` must classify as SQLite"
            );
        }
        for pg in [
            "postgres://user:pass@localhost:5432/hermes",
            "postgresql://user@db.internal/hermes",
            "  POSTGRES://host/hermes  ",
        ] {
            assert_eq!(
                DbKind::from_database_url(pg),
                DbKind::Postgres,
                "`{pg}` must classify as Postgres"
            );
        }
    }

    #[test]
    fn config_db_kind_follows_database_url() {
        assert_eq!(
            platform_test_config("postgresql://u@h/db").db_kind(),
            DbKind::Postgres
        );
        assert_eq!(
            platform_test_config("hermes-router.db").db_kind(),
            DbKind::Sqlite
        );
    }
}
