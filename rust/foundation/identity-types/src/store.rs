//! users 表仓储(自 hermes-router-gateway db/users.rs 迁入,RECTIFY_V3 D7)。
//! 纯 SQL + 领域类型;无网关/HTTP 语义。
//!
//! APOGEE_V1 1007:全时间列 = INTEGER unix epoch 秒(不变量 V2);serde 边界
//! 经 [`hermes_core_data::TimeStamp`] 派生 RFC3339 出参,API 契约零变化。

use hermes_core_data::TimeStamp;
use hermes_router_db::changes::{self, Scope};
use serde::Serialize;
use sqlx::{FromRow, SqlitePool};

/// RFC3339 UTC 时间戳(`Z` 后缀;FULL_V2 W4 时区纪律)。
/// APOGEE_V1:存储写入一律 [`TimeStamp::now`],本函数仅供出参兼容/测试断言。
pub fn now_ts() -> String {
    hermes_core_primitives::time::now_ts()
}

fn b2i(b: bool) -> i64 {
    if b {
        1
    } else {
        0
    }
}

/// 派生新用户唯一 ID(RECTIFY_V3 D8):**UUIDv7**(RFC 9562)——
/// 时间有序利于 B 树局部性、CSPRNG 随机段不可枚举、与可变 username 解耦。
pub fn new_user_id() -> String {
    uuid::Uuid::now_v7().to_string()
}

#[derive(Debug, Clone, FromRow)]
pub struct UserRow {
    pub id: String,
    pub username: String,
    /// 可空(ATLAS_V1 D4:NULL = 未绑定邮箱;迁移 019 起)
    pub email: Option<String>,
    pub password_hash: String,
    pub is_admin: i64,
    /// 启停位(0 = 停用:全部 API 401 + login 403)
    pub is_active: i64,
    /// 邮箱验证位(0 = 未验证:开关开启时 login/refresh 403;无邮箱用户豁免)
    pub email_verified: i64,
    pub token_version: i64,
    pub created_at: TimeStamp,
    pub updated_at: TimeStamp,
    /// 初始管理员(ORBIT_V1 D4:首个用户,恒与 is_admin=1 同置;无 API 写路径)
    pub is_initial_admin: i64,
    /// 最近一次成功登录快照(GRANITE_V1 D11;明细事实源 = auth_events)
    pub last_login_ip: String,
    pub last_login_at: Option<TimeStamp>,
    /// COBALT_V1 D14(V355,account 1017):测试人员(1 = 可调用测试档平台模型)
    #[sqlx(default)]
    pub is_tester: i64,
    /// PLUTONIUM_V1 D9(account 1019):管理角色闭集；`none` = 非角色化存量管理员
    /// （财务面兼容放行）；显式设置后按角色判定。
    #[sqlx(default)]
    pub admin_role: String,
}

impl UserRow {
    /// 对外安全视图(绝不泄露 password_hash)。
    /// HARMONY_V1 D9:兑现 last_login 快照(/auth/me 与管理端用户列表回传;
    /// last_login_ip 为用户自身/审计既有展示口径,与 call_logs.client_ip 同级)。
    pub fn public(&self) -> UserPublic {
        UserPublic {
            id: self.id.clone(),
            username: self.username.clone(),
            email: self.email.clone(),
            is_admin: self.is_admin != 0,
            is_active: self.is_active != 0,
            email_verified: self.email_verified != 0,
            is_initial_admin: self.is_initial_admin != 0,
            is_tester: self.is_tester != 0,
            admin_role: self.admin_role.clone(),
            created_at: self.created_at,
            last_login_at: self.last_login_at,
            last_login_ip: self.last_login_ip.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct UserPublic {
    pub id: String,
    pub username: String,
    /// ATLAS_V1 D4:null = 未绑定
    pub email: Option<String>,
    pub is_admin: bool,
    pub is_active: bool,
    pub email_verified: bool,
    /// ORBIT_V1 D4:初始管理员(部署锚点,管理面只读展示 + 防护矩阵依据)
    pub is_initial_admin: bool,
    /// COBALT_V1 D14(V355):测试人员(可调用测试档平台模型)
    pub is_tester: bool,
    /// PLUTONIUM_V1 D9:管理角色（none/super_admin/finance_admin/...）。
    pub admin_role: String,
    pub created_at: TimeStamp,
    /// HARMONY_V1 D9:最近一次成功登录快照(GRANITE_V1 D11 入库,本期兑现回传)
    pub last_login_at: Option<TimeStamp>,
    pub last_login_ip: String,
}

/// 注册:以调用方派生的 user_id 入库(呈现层负责 now_v7 生成)。
///
/// **YTTERBIUM_V1 D2(业主令②):`is_admin` 由本函数独占判定 —— 库内零用户时置位
/// 「管理员 + 初始管理员」,否则恒 false。** 旧形参 `is_admin`/`is_initial_admin`
/// 已被删除:「首个注册用户是管理员、且只有首个注册用户能成管」现在是领域层
/// 不变量,调用方无法携带(管理后台建户/OAuth 建号/未来任何新建号路径都共享
/// 同一闸门)。此前这些路径靠调用方自觉传 false(`rust/interface/platform/src/api/platform/users.rs`
/// 可带 `is_admin: true`),现改为在类型上不可表达。
/// ATLAS_V1 D4:`email` 可空(None = 未绑定;迁移 019 起 schema 允许 NULL)。
pub async fn register<'e, E>(
    exec: E,
    id: &str,
    username: &str,
    email: Option<&str>,
    password_hash: &str,
) -> Result<UserRow, sqlx::Error>
where
    E: sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let now = TimeStamp::now();
    // UNQUADBIUM_V1 令④:首管理员晋升即 super_admin(角色闭合;'none' 缺省不再
    // 产生可登录管理员,AdminContext 侧 fail-closed 同批收紧)。
    let user = sqlx::query_as::<_, UserRow>(
        "INSERT INTO users (id, username, email, password_hash, is_admin, is_initial_admin, admin_role, created_at, updated_at) \
         SELECT ?, ?, ?, ?, \
                CASE WHEN (SELECT COUNT(*) FROM users) = 0 THEN 1 ELSE 0 END, \
                CASE WHEN (SELECT COUNT(*) FROM users) = 0 THEN 1 ELSE 0 END, \
                CASE WHEN (SELECT COUNT(*) FROM users) = 0 THEN 'super_admin' ELSE 'none' END, \
                ?, ? \
         RETURNING *",
    )
    .bind(id)
    .bind(username)
    .bind(email.map(|e| e.to_lowercase()))
    .bind(password_hash)
    .bind(now)
    .bind(now)
    .fetch_one(exec)
    .await?;
    Ok(user)
}

/// 注册(自动派生 ID):测试与内部种子便捷入口;「首用户成管」判定已内置于
/// [`register`](领域层单源),本函数不再显式传旗标。
pub async fn register_auto(
    pool: &SqlitePool,
    username: &str,
    email: Option<&str>,
    password_hash: &str,
) -> Result<UserRow, sqlx::Error> {
    let id = new_user_id();
    let user = register(pool, &id, username, email, password_hash).await?;
    Ok(user)
}

/// 空库判断(bootstrap 管理员种子用;RECTIFY_V3 D7 自 api/auth.rs 内联查询上移)。
pub async fn count(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT COUNT(*) FROM users")
        .fetch_one(pool)
        .await
}

pub async fn find_by_id(pool: &SqlitePool, id: &str) -> Result<Option<UserRow>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM users WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await
}

/// 批量用户名(VANTAGE_V1 D6 / VO-09 绑定统计呈现;零 N+1)。
/// 占位符逐个生成、值一律 bind(无字符串插值,零注入面)。
pub async fn usernames_for_ids(
    pool: &SqlitePool,
    ids: &[String],
) -> Result<std::collections::HashMap<String, String>, sqlx::Error> {
    let mut out = std::collections::HashMap::new();
    if ids.is_empty() {
        return Ok(out);
    }
    let marks = vec!["?"; ids.len()].join(", ");
    let sql = format!("SELECT id, username FROM users WHERE id IN ({marks})");
    let mut q = sqlx::query_as::<_, (String, String)>(&sql);
    for id in ids {
        q = q.bind(id);
    }
    for (id, username) in q.fetch_all(pool).await? {
        out.insert(id, username);
    }
    Ok(out)
}

/// 用户名模糊匹配 → 用户 id 集(大小写不敏感;UNTRINILIUM_V1 D3,WO-129 令⑤
/// 「全站钱包流水」的用户名筛选)。空结果由调用方短路,避免无界流水查询。
pub async fn ids_by_username_pattern(
    pool: &SqlitePool,
    pattern: &str,
) -> Result<Vec<String>, sqlx::Error> {
    let like = format!("%{}%", pattern.trim().to_lowercase());
    let rows: Vec<(String,)> = sqlx::query_as("SELECT id FROM users WHERE lower(username) LIKE ?")
        .bind(like)
        .fetch_all(pool)
        .await?;
    Ok(rows.into_iter().map(|(id,)| id).collect())
}

pub async fn find_by_username(
    pool: &SqlitePool,
    username: &str,
) -> Result<Option<UserRow>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM users WHERE username = ?")
        .bind(username)
        .fetch_optional(pool)
        .await
}

/// 邮箱标识符大小写归一查找(email 列 COLLATE NOCASE,此处显式小写化入参)
pub async fn find_by_email(pool: &SqlitePool, email: &str) -> Result<Option<UserRow>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM users WHERE email = ?")
        .bind(email.to_lowercase())
        .fetch_optional(pool)
        .await
}

pub async fn bump_token_version(pool: &SqlitePool, id: &str) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE users SET token_version = token_version + 1, updated_at = ? WHERE id = ?")
        .bind(TimeStamp::now())
        .bind(id)
        .execute(pool)
        .await?;
    // CURIUM D6(CU-14):鉴权纪元推高 —— 关节缓存的用户行整代失效(即时登出语义保持)
    hermes_core_primitives::auth_epoch::bump();
    changes::notify(pool, Scope::AccountRevoked(id.to_owned()));
    Ok(())
}

/// 启停:enable/disable 用户账号。
pub async fn set_active(pool: &SqlitePool, id: &str, is_active: bool) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE users SET is_active = ?, updated_at = ? WHERE id = ?")
        .bind(b2i(is_active))
        .bind(TimeStamp::now())
        .bind(id)
        .execute(pool)
        .await?;
    // CURIUM D6(CU-14):鉴权纪元推高(停用/启用即时生效)
    hermes_core_primitives::auth_epoch::bump();
    if !is_active {
        changes::notify(pool, Scope::AccountRevoked(id.to_owned()));
    }
    Ok(())
}

/// 物理删除用户(ORBIT_V1 D5)。级联语义由迁移 014 外键承担:
/// subscriptions/api_keys/email_verifications CASCADE,call_logs user_id/
/// api_key_id SET NULL(行保留 = 用量零丢失)。返回是否存在。
/// UNPENTENNIUM D6(令⑤):删户必须**同事务**回填 rollup 用户维墓碑 ——
/// 调用方(呈现层删除路径)以 [`delete_user_tx`] 持事务变体并入
/// `unbind_rollup_user_tx`(CU-12 崩溃窗纪律:提交后另起事务/不解绑两形态
/// 都留漂移窗 = rollup 行残留旧 user_id,桶键错位,3600s 巡检才显形)。
pub async fn delete_user(pool: &SqlitePool, id: &str) -> Result<bool, sqlx::Error> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let deleted = delete_user_tx(&mut tx, id).await?;
    tx.commit().await?;
    // CURIUM D6(CU-14):鉴权纪元推高(删户后缓存行即时失效)
    hermes_core_primitives::auth_epoch::bump();
    changes::notify(pool, Scope::AccountRevoked(id.to_owned()));
    Ok(deleted)
}

/// 事务内删户(调用方持事务边界;归因同步 unbind_rollup_user_tx 同事务并入)。
pub async fn delete_user_tx(
    conn: &mut sqlx::SqliteConnection,
    id: &str,
) -> Result<bool, sqlx::Error> {
    // oauth_binding_tokens 无外键(历史洁癖:删表重建代价);删户显式清理,
    // 否则孤儿密文行会永久留库且仍可被主密钥解密。
    sqlx::query("DELETE FROM oauth_binding_tokens WHERE user_id = ?")
        .bind(id)
        .execute(&mut *conn)
        .await?;
    let res = sqlx::query("DELETE FROM users WHERE id = ?")
        .bind(id)
        .execute(&mut *conn)
        .await?;
    Ok(res.rows_affected() > 0)
}

/// 资料编辑:username/email/email_verified 任选更新,
/// 存在性校验与 UNIQUE 409 映射由呈现层承担。
/// ATLAS_V1 D4:email 传 `None` = 不动;解绑(NULL)走 [`unbind_email`]。
pub async fn update_profile(
    pool: &SqlitePool,
    id: &str,
    username: Option<&str>,
    email: Option<&str>,
    email_verified: Option<bool>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE users SET \
         username = COALESCE(?, username), \
         email = COALESCE(?, email), \
         email_verified = COALESCE(?, email_verified), \
         updated_at = ? \
         WHERE id = ?",
    )
    .bind(username)
    .bind(email.map(|e| e.to_lowercase()))
    .bind(email_verified.map(b2i))
    .bind(TimeStamp::now())
    .bind(id)
    .execute(pool)
    .await?;
    Ok(())
}

/// 解绑邮箱(ATLAS_V1 D4:管理端编辑显式 null → email = NULL)。
pub async fn unbind_email(pool: &SqlitePool, id: &str) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE users SET email = NULL, updated_at = ? WHERE id = ?")
        .bind(TimeStamp::now())
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

/// COBALT_V1 D14(V355):置测试人员标记(`PUT /admin/users/{id}` 的 `is_tester` 三态;
/// 仅显式提供时调用 —— 缺省 = 保留)。
pub async fn set_tester(pool: &SqlitePool, id: &str, is_tester: bool) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE users SET is_tester = ?, updated_at = ? WHERE id = ?")
        .bind(b2i(is_tester))
        .bind(TimeStamp::now())
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn set_password(
    pool: &SqlitePool,
    id: &str,
    password_hash: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE users SET password_hash = ?, updated_at = ? WHERE id = ?")
        .bind(password_hash)
        .bind(TimeStamp::now())
        .bind(id)
        .execute(pool)
        .await?;
    // CURIUM D6(CU-14) 设计缺口修复(收口期实锤):改密是鉴权相关变更 ——
    // 关节缓存的 UserRow 携带 password_hash,必须整代失效,否则改密后 ≤TTL
    // 窗口内旧口令仍可校验通过(安全语义违背)。
    hermes_core_primitives::auth_epoch::bump();
    Ok(())
}

/// LIKE 通配符转义(配合 `ESCAPE '\'`),防止用户输入注入 `%`/`_` 通配。
fn escape_like(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

/// 单框用户标识解析(UNQUADUNIUM_V1 令⑫):UUID/邮箱精确命中,或 id/username/email
/// 全列 LIKE 唯一命中 ⇒ `Some(user_id)`;否则 `None`(调用方回落 username LIKE)。
/// SQL 归账户域(C15:API handler 禁内联 SQL)。
pub async fn resolve_identifier(
    pool: &SqlitePool,
    raw: &str,
) -> Result<Option<String>, sqlx::Error> {
    let q = raw.trim();
    if q.is_empty() {
        return Ok(None);
    }
    let exact: Option<String> = sqlx::query_scalar(
        "SELECT id FROM users WHERE id = ?1 OR LOWER(email) = LOWER(?1) LIMIT 1",
    )
    .bind(q)
    .fetch_optional(pool)
    .await?;
    if let Some(id) = exact {
        return Ok(Some(id));
    }
    let like = format!("%{}%", escape_like(q));
    let rows: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM users WHERE id LIKE ?1 ESCAPE '\\' OR username LIKE ?1 ESCAPE '\\' \
         OR LOWER(email) LIKE LOWER(?1) ESCAPE '\\' LIMIT 2",
    )
    .bind(&like)
    .fetch_all(pool)
    .await?;
    Ok(if rows.len() == 1 {
        rows.into_iter().next()
    } else {
        None
    })
}

/// 调用方生成的 SQL 文本谓词(WO-162:识别规则筛选下推;store 只负责拼接,
/// 不认识邮箱规则/厂商规则等域知识)。
#[derive(Debug, Clone)]
pub struct SqlTextFilter {
    /// 自带上括号的布尔条件(列名由调用方给出;占位符 `?` 与 binds 同序)。
    pub sql: String,
    pub binds: Vec<String>,
}

/// 分页列出用户;`q` 非空时按 username/email/id 模糊匹配(UNQUADUNIUM_V1 令⑫:
/// 单一搜索框同时支持用户名、邮箱与 UUID,不再需要独立 UUID 框);
/// `oauth_provider` 非空时按第三方绑定平台过滤(UNTRISEPTIUM_V1 令③:
/// 第三方绑定账号独立列表页退役,按绑定筛选收敛到用户列表单源)。
pub async fn list(
    pool: &SqlitePool,
    limit: i64,
    offset: i64,
    q: Option<&str>,
    oauth_provider: Option<&str>,
    status: Option<&str>,
    email_domain_filter: Option<&SqlTextFilter>,
) -> Result<(Vec<UserRow>, i64), sqlx::Error> {
    // APOGEE_V1 D1.5:两段式分页收口 `hermes-core-data` 单源(AP16;此前本 crate
    // 声明 data 依赖却零引用 = 死依赖,现转为真实消费)。
    let f = list_filter(q, oauth_provider, status, email_domain_filter);
    let page = hermes_router_db::run_paged(
        pool,
        hermes_core_data::PagedArgs {
            count_sql: &format!("SELECT COUNT(*) FROM users{}", f.where_sql()),
            list_sql: &format!(
                "SELECT * FROM users{} ORDER BY username COLLATE NOCASE, id",
                f.where_sql()
            ),
            filter: &f,
            window: hermes_core_data::PageWindow { limit, offset },
        },
    )
    .await?;
    Ok((page.items, page.meta.total))
}

/// 用户列表过滤谓词(WO-173 令⑮):平台层 balance 排序查询复用同一份过滤语义,
/// 避免「列表默认序」与「排序列」各持一套 q/oauth/status/email_domain 条件。
/// 本层不感知排序,更不 JOIN wallets(钱包属 commerce 域)。
pub fn list_filter(
    q: Option<&str>,
    oauth_provider: Option<&str>,
    status: Option<&str>,
    email_domain_filter: Option<&SqlTextFilter>,
) -> hermes_core_data::Filter {
    // 搜索语义不变:`? IS NULL` 短路 + 三列 LIKE(同一 pattern 三绑)。
    let pattern = q.map(|s| format!("%{}%", escape_like(s.trim())));
    let mut f = hermes_core_data::Filter::new();
    match &pattern {
        // 搜索态:username/email/id 三列 LIKE(同一 pattern 三绑,OR 合并)
        Some(p) => {
            f.cond_multi(
                "(username LIKE ? ESCAPE '\\' OR email LIKE ? ESCAPE '\\' OR id LIKE ? ESCAPE '\\')",
                vec![
                    hermes_core_data::Bind::Text(p.clone()),
                    hermes_core_data::Bind::Text(p.clone()),
                    hermes_core_data::Bind::Text(p.clone()),
                ],
            );
        }
        // 无搜索:恒真谓词(与原 `? IS NULL` 短路等价)
        None => {
            f.cond("1 = 1", None);
        }
    }
    // 状态筛选(UNQUADBIUM_V1 令⑦):active/disabled 闭集;其它值忽略(宁缺毋滥)
    match status.map(str::trim).filter(|s| !s.is_empty()) {
        Some("active") => {
            f.cond("users.is_active = 1", None);
        }
        Some("disabled") => {
            f.cond("users.is_active = 0", None);
        }
        _ => {}
    }
    // 邮箱识别筛选(WO-162 令④):谓词由平台层按识别规则生成(目标规则命中 ∧
    // 更高优先级规则不命中;other = 全部规则均不命中),本层零规则知识。
    if let Some(filter) = email_domain_filter {
        f.cond_multi(
            &filter.sql,
            filter
                .binds
                .iter()
                .cloned()
                .map(hermes_core_data::Bind::Text)
                .collect(),
        );
    }
    // 绑定平台筛选(令③):EXISTS 半连接,命中即收,不展宽行
    if let Some(p) = oauth_provider.map(str::trim).filter(|s| !s.is_empty()) {
        f.cond_multi(
            "EXISTS (SELECT 1 FROM user_oauth_identities o \
             WHERE o.user_id = users.id AND o.provider = ?)",
            vec![hermes_core_data::Bind::Text(p.to_string())],
        );
    }
    f
}

/// 用户邮箱域名分布(UNTRISEPTIUM_V1 令④):识别管理「邮箱识别」Tab 与
/// 邮件中心「邮箱分布」图表的**同源事实**。域名小写归一(邮箱域 RFC 不分
/// 大小写);无 `@` 的脏行不计入(宁缺毋造);提供商归类在呈现层(纯函数)。
pub async fn email_domain_counts(pool: &SqlitePool) -> Result<Vec<(String, i64)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT LOWER(SUBSTR(email, INSTR(email, '@') + 1)) AS domain, COUNT(*) AS n \
         FROM users \
         WHERE email IS NOT NULL AND email != '' AND INSTR(email, '@') > 0 \
         GROUP BY domain ORDER BY n DESC, domain",
    )
    .fetch_all(pool)
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn pool() -> (SqlitePool, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let url = format!("sqlite://{}/test.db", dir.path().display());
        // account crate 不持有迁移;建最小 users 表供单测
        // (镜像迁移 019 终态:email 可空,ATLAS_V1 D4)
        let pool = sqlx::SqlitePool::connect(&format!(
            "sqlite://{}/test.db?mode=rwc",
            dir.path().display()
        ))
        .await
        .unwrap();
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS users (\
             id TEXT PRIMARY KEY, username TEXT NOT NULL UNIQUE, \
             email TEXT UNIQUE COLLATE NOCASE, password_hash TEXT NOT NULL, \
             is_admin INTEGER NOT NULL DEFAULT 0, is_active INTEGER NOT NULL DEFAULT 1, \
             email_verified INTEGER NOT NULL DEFAULT 1, token_version INTEGER NOT NULL DEFAULT 0, \
             is_initial_admin INTEGER NOT NULL DEFAULT 0, \
             admin_role TEXT NOT NULL DEFAULT 'none', \
             last_login_ip TEXT NOT NULL DEFAULT '', last_login_at INTEGER, \
             created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL)",
        )
        .execute(&pool)
        .await
        .unwrap();
        // 2026-12-18:删户显式清理绑定令牌(无外键域);单测最小表面同步。
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS oauth_binding_tokens (\
             user_id TEXT NOT NULL, provider TEXT NOT NULL, token_cipher BLOB NOT NULL, \
             refresh_token_cipher BLOB, expires_at INTEGER, scope TEXT NOT NULL DEFAULT '', \
             provider_account_id TEXT NOT NULL DEFAULT '', updated_at INTEGER NOT NULL, \
             PRIMARY KEY (user_id, provider))",
        )
        .execute(&pool)
        .await
        .unwrap();
        let _ = url;
        (pool, dir)
    }

    #[tokio::test]
    async fn register_first_user_is_admin_and_lookup_paths_work() {
        let (pool, _dir) = pool().await;
        // YTTERBIUM_V1 D2(令②):首用户成管由 register 独占判定(零用户分支)
        let u1 = register(&pool, "id-1", "root", Some("root@X.com"), "h")
            .await
            .unwrap();
        assert!(u1.is_admin == 1);
        assert!(u1.is_initial_admin == 1, "首用户同时带初始管理员旗标");
        // email 大小写归一查找
        assert!(find_by_email(&pool, "ROOT@x.com").await.unwrap().is_some());
        assert!(find_by_username(&pool, "root").await.unwrap().is_some());
        let u2 = register(&pool, "id-2", "plain", Some("p@x.com"), "h")
            .await
            .unwrap();
        assert!(
            !find_by_id(&pool, &u2.id)
                .await
                .unwrap()
                .unwrap()
                .public()
                .is_admin
        );
        // profile 更新 + email 归一
        update_profile(&pool, &u2.id, Some("plain2"), Some("P2@X.com"), Some(false))
            .await
            .unwrap();
        let after = find_by_id(&pool, &u2.id).await.unwrap().unwrap();
        assert_eq!(after.username, "plain2");
        assert_eq!(after.email.as_deref(), Some("p2@x.com"));
        assert_eq!(after.email_verified, 0);
        // token_version bump
        bump_token_version(&pool, &u1.id).await.unwrap();
        assert_eq!(
            find_by_id(&pool, &u1.id)
                .await
                .unwrap()
                .unwrap()
                .token_version,
            1
        );
        // list 分页 + LIKE 转义
        let (rows, total) = list(&pool, 10, 0, Some("plain%"), None, None, None)
            .await
            .unwrap();
        assert_eq!((rows.len(), total), (0, 0)); // % 被转义,不匹配
        let (_, total_all) = list(&pool, 10, 0, None, None, None, None).await.unwrap();
        assert_eq!(total_all, 2);
    }

    /// ATLAS_V1 D4:email 可空注册 + 多行 NULL 不触发 UNIQUE + 解绑回写。
    #[tokio::test]
    async fn register_accepts_null_email_and_unique_ignores_nulls() {
        let (pool, _dir) = pool().await;
        let a = register_auto(&pool, "a", None, "h").await.unwrap();
        let b = register_auto(&pool, "b", None, "h").await.unwrap();
        assert!(a.email.is_none() && b.email.is_none());
        // 先落一个已绑定邮箱的用户,再用不同大小写注册 → UNIQUE 冲突
        let c = register_auto(&pool, "c", Some("c@x.com"), "h")
            .await
            .unwrap();
        assert_eq!(c.email.as_deref(), Some("c@x.com"));
        let dup = register_auto(&pool, "d", Some("C@X.com"), "h").await;
        assert!(dup.is_err(), "duplicate email must violate UNIQUE");
        // 解绑:已绑定 → NULL → 可再次绑定
        unbind_email(&pool, &a.id).await.unwrap();
        assert!(find_by_id(&pool, &a.id)
            .await
            .unwrap()
            .unwrap()
            .email
            .is_none());
        update_profile(&pool, &a.id, None, Some("NEW@x.com"), Some(true))
            .await
            .unwrap();
        assert_eq!(
            find_by_id(&pool, &a.id)
                .await
                .unwrap()
                .unwrap()
                .email
                .as_deref(),
            Some("new@x.com")
        );
        // 无邮箱用户不参与 email LIKE 检索
        let (rows, _) = list(&pool, 10, 0, Some("a@"), None, None, None)
            .await
            .unwrap();
        assert!(rows.is_empty());
    }

    /// UNTRISEPTIUM_V1 令④:邮箱域名分布 —— 域名小写归一(大小写同域合并),
    /// 无 `@` 的脏行不计入(宁缺毋造),计数降序。
    #[tokio::test]
    async fn email_domain_counts_groups_by_lowered_domain() {
        let (pool, _dir) = pool().await;
        register_auto(&pool, "a", Some("A@Gmail.com"), "h")
            .await
            .unwrap();
        register_auto(&pool, "b", Some("b@gmail.com"), "h")
            .await
            .unwrap();
        register_auto(&pool, "c", Some("c@qq.com"), "h")
            .await
            .unwrap();
        // 脏行:无 @(绕过注册校验直插,验证统计面自身的防御)
        sqlx::query(
            "INSERT INTO users (id, username, password_hash, email, created_at, updated_at) \
             VALUES ('dirty', 'dirty', 'h', 'no-at-symbol', 0, 0)",
        )
        .execute(&pool)
        .await
        .unwrap();
        let rows = email_domain_counts(&pool).await.unwrap();
        assert_eq!(
            rows,
            vec![("gmail.com".to_string(), 2), ("qq.com".to_string(), 1)]
        );
    }

    /// ORBIT_V1 D4 + **YTTERBIUM_V1 D2(业主令②):管理员仅首个注册用户**。
    /// 领域层 `register` 独占判定:零用户分支 = 管理员 + 初始管理员,其余恒 false
    /// ⇒ 管理后台建户 / OAuth 建号 / 任何未来的新建号路径都不可能造出第二个
    /// 管理员(旧形态靠调用方自觉传 `is_admin=false`,现改为不可表达)。
    #[tokio::test]
    async fn initial_admin_flag_only_on_first_registered_user() {
        let (pool, _dir) = pool().await;
        let first = register_auto(&pool, "root", Some("root@x.com"), "h")
            .await
            .unwrap();
        assert_eq!(first.is_initial_admin, 1);
        assert_eq!(first.is_admin, 1);
        // 第二个账号即使「长得像管理员」也不得携带旗标(调用方无旗标可传)
        let second = register(&pool, "id-2", "admin2", None, "h").await.unwrap();
        assert_eq!(second.is_initial_admin, 0, "次建账号不带初始旗标");
        assert_eq!(second.is_admin, 0, "次建账号不是管理员(令②)");
        let plain = register_auto(&pool, "plain", None, "h").await.unwrap();
        assert_eq!(plain.is_initial_admin, 0);
        assert_eq!(plain.is_admin, 0);
        // public() 视图贯通
        assert!(
            find_by_id(&pool, &first.id)
                .await
                .unwrap()
                .unwrap()
                .public()
                .is_initial_admin
        );
        assert!(
            !find_by_id(&pool, &second.id)
                .await
                .unwrap()
                .unwrap()
                .public()
                .is_initial_admin
        );
    }

    /// ORBIT_V1 D5:物理删除(级联由外键承担;此处验证删除本身与存在性)。
    #[tokio::test]
    async fn delete_user_removes_row() {
        let (pool, _dir) = pool().await;
        let u = register_auto(&pool, "gone", None, "h").await.unwrap();
        assert!(delete_user(&pool, &u.id).await.unwrap());
        assert!(find_by_id(&pool, &u.id).await.unwrap().is_none());
        // 重复删除 = 不存在(false),非错误
        assert!(!delete_user(&pool, &u.id).await.unwrap());
    }
}

// ─── auth 事件审计(GRANITE_V1 D11)──────────────────────────────────────────

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct AuthEventRow {
    pub id: i64,
    pub user_id: Option<String>,
    pub username: String,
    pub event: String,
    pub ip: String,
    pub user_agent: String,
    pub detail: String,
    pub created_at: TimeStamp,
}

/// 记录 auth 事件(审计旁路:落库失败仅记日志,绝不阻断主流程;
/// user_agent 截断 ≤256 字符;APOGEE 1007:created_at 显式传参)。
#[allow(clippy::too_many_arguments)]
/// 登录事件保留期(UNPENTENNIUM D6,业主令⑥:auth_events 每登录一行,
/// 零清理 = 无界增长;180 天审计窗,登录审计语义与 oauth_states TTL 同族)。
pub const AUTH_EVENTS_RETAIN_SECS: i64 = 180 * 86_400;

/// 登录事件保留期清理(UNPENTENNIUM D6 接线维护闸;返回删除行数)。
pub async fn prune_auth_events_older_than(
    pool: &SqlitePool,
    cutoff_epoch: i64,
) -> Result<u64, sqlx::Error> {
    let r = sqlx::query("DELETE FROM auth_events WHERE created_at < ?")
        .bind(cutoff_epoch)
        .execute(pool)
        .await?;
    Ok(r.rows_affected())
}

pub async fn record_auth_event(
    pool: &SqlitePool,
    user_id: Option<&str>,
    username: &str,
    event: &str,
    ip: &str,
    user_agent: &str,
    detail: &str,
) {
    let ua: String = user_agent.chars().take(256).collect();
    if let Err(e) = sqlx::query(
        "INSERT INTO auth_events (user_id, username, event, ip, user_agent, detail, created_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(user_id)
    .bind(username)
    .bind(event)
    .bind(ip)
    .bind(ua)
    .bind(detail)
    .bind(TimeStamp::now())
    .execute(pool)
    .await
    {
        tracing::error!(error = %e, event, "auth event insert failed (audit bypassed)");
    }
}

/// 登录成功快照(users.last_login_ip/at;审计旁路语义同上)。
pub async fn touch_login_snapshot(pool: &SqlitePool, user_id: &str, ip: &str) {
    if let Err(e) =
        sqlx::query("UPDATE users SET last_login_ip = ?, last_login_at = ? WHERE id = ?")
            .bind(ip)
            .bind(TimeStamp::now())
            .bind(user_id)
            .execute(pool)
            .await
    {
        tracing::error!(error = %e, "login snapshot update failed");
    }
}

/// 管理端:按用户分页倒序(事件 + 总数)。
pub async fn list_auth_events(
    pool: &SqlitePool,
    user_id: &str,
    limit: i64,
    offset: i64,
) -> Result<(Vec<AuthEventRow>, i64), sqlx::Error> {
    // APOGEE_V1 D1.5:两段式分页收口 data crate 单源(AP16)
    let mut f = hermes_core_data::Filter::new();
    f.cond(
        "user_id = ?",
        Some(hermes_core_data::Bind::Text(user_id.to_string())),
    );
    let page = hermes_router_db::run_paged(
        pool,
        hermes_core_data::PagedArgs {
            count_sql: &format!("SELECT COUNT(*) FROM auth_events{}", f.where_sql()),
            list_sql: &format!(
                "SELECT * FROM auth_events{} ORDER BY id DESC",
                f.where_sql()
            ),
            filter: &f,
            window: hermes_core_data::PageWindow { limit, offset },
        },
    )
    .await?;
    Ok((page.items, page.meta.total))
}

/// APEX_V1 D2(要求②):最早 `register` 事件的 IP —— 用户信息页「注册 IP」单源。
/// (事件列表 id DESC,分页首屏不可靠,单查询直读;前代无事件账号 → None)
pub async fn register_ip(pool: &SqlitePool, user_id: &str) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT ip FROM auth_events WHERE user_id = ? AND event = 'register' ORDER BY id LIMIT 1",
    )
    .bind(user_id)
    .fetch_optional(pool)
    .await
}
