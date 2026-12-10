//! 客户端身份白名单仓储(OPAL_V1 D11,宿主迁移 065;平台域数据治理)。
//!
//! 表 = `client_whitelist`:`name`(slug 键,UNIQUE NOCASE;WO-150 T4 起该键
//! 仅作规则身份,统计/展示键 = UA 原串事实)、`display_name`(呈现名)、
//! `ua_pattern`(`contains:…` / `prefix:…`)、
//! `priority`(小者先 = 分类先匹配)、`is_active`(停用 = 排除兜底,「停用必须生效」)、
//! `color`(可空展示色)、`builtin`(内置种子标记,restore 幂等重现)。
//! 分类引擎与注册表热重建住统计核心 `hermes-core-usage::client_registry`。
//! 列表序 = 功能序豁免(R8):优先级序即分类语义,不做名称序。

use sqlx::{Arguments, SqlitePool};

use super::b2i;

/// 白名单行视图(列表/快照契约共用;`builtin`/`is_active` 为 INTEGER 0/1)。
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct WhitelistRow {
    pub id: i64,
    pub name: String,
    pub display_name: String,
    pub ua_pattern: String,
    pub priority: i64,
    pub is_active: i64,
    pub color: Option<String>,
    pub builtin: i64,
    pub created_at: i64,
}

/// 全量列表(priority, id 序 = 分类先匹配序)。
pub async fn list(pool: &SqlitePool) -> Result<Vec<WhitelistRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, name, display_name, ua_pattern, priority, is_active, color, builtin, created_at \
         FROM client_whitelist ORDER BY priority, id",
    )
    .fetch_all(pool)
    .await
}

/// 启用的识别条目存在性(营销任务配置校验；键 = `name` 识别键，非 UA 原文)。
pub async fn exists_active(pool: &SqlitePool, name: &str) -> Result<bool, sqlx::Error> {
    let n: i64 = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM client_whitelist WHERE name = ? AND is_active = 1)",
    )
    .bind(name)
    .fetch_one(pool)
    .await?;
    Ok(n != 0)
}

/// 新建(UNIQUE NOCASE 冲突 → None)。
#[allow(clippy::too_many_arguments)]
pub async fn create(
    pool: &SqlitePool,
    name: &str,
    display_name: &str,
    ua_pattern: &str,
    priority: i64,
    color: Option<&str>,
    builtin: bool,
    now_epoch: i64,
) -> Result<Option<WhitelistRow>, sqlx::Error> {
    let res = sqlx::query(
        "INSERT INTO client_whitelist \
         (name, display_name, ua_pattern, priority, is_active, color, builtin, created_at) \
         VALUES (?, ?, ?, ?, 1, ?, ?, ?)",
    )
    .bind(name)
    .bind(display_name)
    .bind(ua_pattern)
    .bind(priority)
    .bind(color)
    .bind(b2i(builtin))
    .bind(now_epoch)
    .execute(pool)
    .await;
    let id = match res {
        Ok(r) => r.last_insert_rowid(),
        Err(e) if super::is_unique_violation(&e) => return Ok(None),
        Err(e) => return Err(e),
    };
    get(pool, id).await
}

/// 按 id 取单行(不存在 → None)。
pub async fn get(pool: &SqlitePool, id: i64) -> Result<Option<WhitelistRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, name, display_name, ua_pattern, priority, is_active, color, builtin, created_at \
         FROM client_whitelist WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
}

/// 单实体补丁(全字段可选;缺省 = 保留)。`is_active` 行级启停同径。
pub async fn update(
    pool: &SqlitePool,
    id: i64,
    display_name: Option<&str>,
    ua_pattern: Option<&str>,
    priority: Option<i64>,
    color: Option<Option<&str>>,
    is_active: Option<bool>,
) -> Result<Option<WhitelistRow>, sqlx::Error> {
    // 动态 SET:SQL 拼接仅表内常量列名(无用户输入位),参数全 bind。
    let mut sets: Vec<&str> = Vec::new();
    let mut args = sqlx::sqlite::SqliteArguments::default();
    if let Some(d) = display_name {
        sets.push("display_name = ?");
        let _ = args.add(d.to_string());
    }
    if let Some(p) = ua_pattern {
        sets.push("ua_pattern = ?");
        let _ = args.add(p.to_string());
    }
    if let Some(p) = priority {
        sets.push("priority = ?");
        let _ = args.add(p);
    }
    if let Some(c) = color {
        sets.push("color = ?");
        let _ = args.add(c.map(<str>::to_string));
    }
    if let Some(a) = is_active {
        sets.push("is_active = ?");
        let _ = args.add(i64::from(a));
    }
    if sets.is_empty() {
        return get(pool, id).await;
    }
    let sql = format!(
        "UPDATE client_whitelist SET {} WHERE id = ?",
        sets.join(", ")
    );
    let _ = args.add(id);
    sqlx::query_with(&sql, args).execute(pool).await?;
    get(pool, id).await
}

/// 删除(不存在 → false;内置行同律可删,restore 幂等重现)。
pub async fn delete(pool: &SqlitePool, id: i64) -> Result<bool, sqlx::Error> {
    let res = sqlx::query("DELETE FROM client_whitelist WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(res.rows_affected() > 0)
}

/// STRONTIUM_V1 D10(V368,业主令⑱):批量启停(单事务;返回实际命中行数)。
/// 调用方负责 builtin 保护面(端点层逐行判定,见 batch-op handler)。
pub async fn set_active_many(
    pool: &SqlitePool,
    ids: &[i64],
    is_active: bool,
) -> Result<u64, sqlx::Error> {
    // **PLUMBUM_V1 D5(令⑫ / 审计 PB-61/PB-81)**:逐行 UPDATE → 单条
    // `UPDATE … WHERE id IN (…)`(N 个写锁窗口折为 1;理由与同型修法见
    // `model_vendor_rules::set_active_many`)。
    if ids.is_empty() {
        return Ok(0);
    }
    let mut qb =
        sqlx::QueryBuilder::<sqlx::Sqlite>::new("UPDATE client_whitelist SET is_active = ");
    qb.push_bind(i64::from(is_active)).push(" WHERE id IN (");
    let mut sep = qb.separated(", ");
    for id in ids {
        sep.push_bind(*id);
    }
    sep.push_unseparated(")");
    let res = qb.build().execute(pool).await?;
    Ok(res.rows_affected())
}

/// STRONTIUM_V1 D10(V368):批量删除(set-based 单语句;返回实际命中行数)。
/// 内置行保护在端点层判定后传入(此处不做 builtin 过滤 —— 与单删同律分层)。
pub async fn delete_many(pool: &SqlitePool, ids: &[i64]) -> Result<u64, sqlx::Error> {
    if ids.is_empty() {
        return Ok(0);
    }
    let mut qb =
        sqlx::QueryBuilder::<sqlx::Sqlite>::new("DELETE FROM client_whitelist WHERE id IN (");
    let mut sep = qb.separated(", ");
    for id in ids {
        sep.push_bind(*id);
    }
    sep.push_unseparated(")");
    let res = qb.build().execute(pool).await?;
    Ok(res.rows_affected())
}

/// 内置种子全量(key, display_name, ua_pattern;priority 按目录序)。
/// 目录单源 = `shared::client::{BUILTIN_PATTERNS, BUILTIN_DISPLAY}`;
/// 同键多 needle 折叠为一行 `|` 分隔备选(RUBIDIUM_V1 D6:DB 行单 pattern
/// 契约不变,`contains:a|b|c` = 任一命中即该键 —— 注册表 `parse_pattern`
/// 展开逐枚规则,与原内置规则表逐枚等价;首现序保留,先专后泛不受损)。
/// `ua_pattern` 落 wire 契约 = `{mode}:{needle1[|needle2…]}`
/// (`contains:`/`prefix:`,与端点校验、注册表解析同源)。
pub fn builtin_seed() -> Vec<(String, String, String)> {
    let mut out: Vec<(String, String, String)> = Vec::new();
    // 同键多 needle 折叠:保留首现序,`|` 连接(展开语义 = 原规则表逐枚)
    let mut grouped: Vec<(String, String, Vec<&str>)> = Vec::new(); // (key, display, needles)
    for (mode, needle, key) in hermes_core_ai_lexicon::client::BUILTIN_PATTERNS
        .iter()
        .copied()
    {
        let display = hermes_core_ai_lexicon::client::BUILTIN_DISPLAY
            .iter()
            .find(|(dk, _)| *dk == key)
            .map(|(_, d)| *d)
            .unwrap_or(key);
        match grouped.iter_mut().find(|(k, _, _)| k.as_str() == key) {
            Some((_, _, ns)) => {
                if !ns.contains(&needle) {
                    ns.push(needle);
                }
            }
            None => grouped.push((key.to_string(), display.to_string(), vec![needle])),
        }
        let _ = mode; // 模式同键恒一致(目录纪律),取首现
    }
    for (key, display, needles) in grouped {
        // 模式取自该键首现条目(contains/prefix 不混用)
        let first = hermes_core_ai_lexicon::client::BUILTIN_PATTERNS
            .iter()
            .find(|(_, _, k)| *k == key)
            .map(|(m, _, _)| *m)
            .unwrap();
        let mode_prefix = match first {
            hermes_core_ai_lexicon::client::Mode::Prefix => "prefix",
            hermes_core_ai_lexicon::client::Mode::Contains => "contains",
        };
        out.push((key, display, format!("{mode_prefix}:{}", needles.join("|"))));
    }
    out
}

/// 幂等 upsert 单条内置种子(restore 同律:缺名补名,已存在不覆盖管理员定制;
/// 返回 (created, updated))。
///
/// **PLUMBUM_V1 D1(第七十一次业主令⑩ / 审计 PB-02/PB-33)**:退役**过期内置行**。
///
/// 背景:识别值域改建到 lobe「应用」列表后,旧自建键(`curl`/`python`/`go-http`/
/// `undici`/`browser`/`android`/`ai-sdk`/`openai-sdk`/`codex`… 共 23 枚)
/// **必须停止产生规则** —— 注册表快照 = 「仅 DB active 行」,若不退役,老库上
/// 值域改建不生效(键仍在表里活跃)。
///
/// 纪律:
/// * **只动 `builtin = 1` 行**:管理员自建条目(含其自定义键)一律不碰
///   (那是运营资产,不是内置面);
/// * **软退役**(`is_active = 0`)而非删除:行可回看,`restore_builtin` 可复活
///   (与白名单「可删可恢复」语义一致),且不动 `created_at` 证据;
/// * 幂等:再次启动时这些行已 `builtin = 1 ∧ is_active = 0`,更新数为 0。
pub async fn retire_stale_builtins(conn: &mut sqlx::SqliteConnection) -> Result<u64, sqlx::Error> {
    // 现值域 = 内置种子键集(集合查表,零分配泄漏)。
    let live: std::collections::HashSet<String> = builtin_seed()
        .into_iter()
        .map(|(name, _, _)| name)
        .collect();
    let rows: Vec<(i64, String)> =
        sqlx::query_as("SELECT id, name FROM client_whitelist WHERE builtin = 1 AND is_active = 1")
            .fetch_all(&mut *conn)
            .await?;
    let mut retired = 0u64;
    for (id, name) in rows {
        if live.contains(name.as_str()) {
            continue;
        }
        sqlx::query("UPDATE client_whitelist SET is_active = 0 WHERE id = ?")
            .bind(id)
            .execute(&mut *conn)
            .await?;
        retired += 1;
    }
    Ok(retired)
}

/// 连接态(与 `account::reserved::restore_builtin` 同范式):`db_init` 启动种入
/// 传迁移连接(RUBIDIUM_V1 D6);restore 端点走 [`upsert_builtin_pool`]。
pub async fn upsert_builtin(
    conn: &mut sqlx::SqliteConnection,
    name: &str,
    display_name: &str,
    ua_pattern: &str,
    priority: i64,
    now_epoch: i64,
) -> Result<(bool, bool), sqlx::Error> {
    let existing: Option<WhitelistRow> = sqlx::query_as(
        "SELECT id, name, display_name, ua_pattern, priority, is_active, color, builtin, created_at \
         FROM client_whitelist WHERE name = ? COLLATE NOCASE",
    )
    .bind(name)
    .fetch_optional(&mut *conn)
    .await?;
    if let Some(row) = existing {
        if row.builtin == 0 {
            // 同名自定义行 → 标记内置位(restore 后该键仍可被内置兜底)
            sqlx::query("UPDATE client_whitelist SET builtin = 1 WHERE id = ?")
                .bind(row.id)
                .execute(&mut *conn)
                .await?;
        }
        return Ok((false, false));
    }
    sqlx::query(
        "INSERT INTO client_whitelist \
         (name, display_name, ua_pattern, priority, is_active, color, builtin, created_at) \
         VALUES (?, ?, ?, ?, 1, ?, ?, ?)",
    )
    .bind(name)
    .bind(display_name)
    .bind(ua_pattern)
    .bind(priority)
    .bind(Option::<&str>::None)
    .bind(b2i(true))
    .bind(now_epoch)
    .execute(&mut *conn)
    .await?;
    Ok((true, false))
}

/// 池态包装(restore 端点用;逐条从池取连接,语义与连接态等价)。
pub async fn upsert_builtin_pool(
    pool: &SqlitePool,
    name: &str,
    display_name: &str,
    ua_pattern: &str,
    priority: i64,
    now_epoch: i64,
) -> Result<(bool, bool), sqlx::Error> {
    let mut conn = pool.acquire().await?;
    upsert_builtin(
        &mut conn,
        name,
        display_name,
        ua_pattern,
        priority,
        now_epoch,
    )
    .await
}
