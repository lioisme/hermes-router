//! 模型厂商识别规则仓储(YTTERBIUM_V1 D3,业主令③;平台域数据治理)。
//!
//! 表 = `model_vendor_rules`(迁移 076):`name`(slug 键,UNIQUE NOCASE,=
//! `call_logs.model_vendor` 值域成员)、`display_name`(权威展示名)、
//! `match_pattern`(wire 契约 `starts:needle1|needle2` / `dot:needle1`;
//! `starts` = 归一化串起点锚定,`dot` = 任一点段锚定 —— bedrock 虚线 ARN
//! 形态)、`priority`(小者先 = 分类先匹配)、`is_active`(停用即排除)、
//! `color`(可空展示色)、`builtin`(内置种子标记)。
//! 分类引擎与注册表热重建住统计核心 `hermes-core-usage::vendor_registry`
//! (冷启动零规则**回落编译期常量** —— 与客户端侧归 `other` 的关键差异:
//! 厂商侧失败兜底会破坏既有语料归因)。
//! 形态对标 `client_whitelist`(065);列表序 = 功能序豁免(R8):优先级序即
//! 分类语义,不做名称序。

use sqlx::{Arguments, SqlitePool};

use super::b2i;

/// wire 契约前缀(`match_pattern` 的 mode 段;与 `shared::modelvendor::Kind`
/// 两态一一对应,注册表解析同源)。
pub const PATTERN_MODE_STARTS: &str = "starts";
pub const PATTERN_MODE_DOT: &str = "dot";

/// 厂商规则行视图(列表/快照契约共用;`builtin`/`is_active` 为 INTEGER 0/1)。
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct VendorRuleRow {
    pub id: i64,
    pub name: String,
    pub display_name: String,
    pub match_pattern: String,
    pub priority: i64,
    pub is_active: i64,
    pub color: Option<String>,
    pub builtin: i64,
    pub created_at: i64,
}

/// 全量列表(priority, id 序 = 分类先匹配序)。
pub async fn list(pool: &SqlitePool) -> Result<Vec<VendorRuleRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at \
         FROM model_vendor_rules ORDER BY priority, id",
    )
    .fetch_all(pool)
    .await
}

/// 新建(UNIQUE NOCASE 冲突 → None)。
#[allow(clippy::too_many_arguments)]
pub async fn create(
    pool: &SqlitePool,
    name: &str,
    display_name: &str,
    match_pattern: &str,
    priority: i64,
    color: Option<&str>,
    builtin: bool,
    now_epoch: i64,
) -> Result<Option<VendorRuleRow>, sqlx::Error> {
    let res = sqlx::query(
        "INSERT INTO model_vendor_rules \
         (name, display_name, match_pattern, priority, is_active, color, builtin, created_at) \
         VALUES (?, ?, ?, ?, 1, ?, ?, ?)",
    )
    .bind(name)
    .bind(display_name)
    .bind(match_pattern)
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
pub async fn get(pool: &SqlitePool, id: i64) -> Result<Option<VendorRuleRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at \
         FROM model_vendor_rules WHERE id = ?",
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
    match_pattern: Option<&str>,
    priority: Option<i64>,
    color: Option<Option<&str>>,
    is_active: Option<bool>,
) -> Result<Option<VendorRuleRow>, sqlx::Error> {
    // 动态 SET:SQL 拼接仅表内常量列名(无用户输入位),参数全 bind。
    let mut sets: Vec<&str> = Vec::new();
    let mut args = sqlx::sqlite::SqliteArguments::default();
    if let Some(d) = display_name {
        sets.push("display_name = ?");
        let _ = args.add(d.to_string());
    }
    if let Some(p) = match_pattern {
        sets.push("match_pattern = ?");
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
        "UPDATE model_vendor_rules SET {} WHERE id = ?",
        sets.join(", ")
    );
    let _ = args.add(id);
    sqlx::query_with(&sql, args).execute(pool).await?;
    get(pool, id).await
}

/// 删除(不存在 → false)。WO-120 令⑦:内置行 = 普通数据,可删(旧 409
/// `model_vendor_rule_builtin` 保护已退役);删规则只影响后续落账归因,
/// 历史行事实列不改写。
pub async fn delete(pool: &SqlitePool, id: i64) -> Result<bool, sqlx::Error> {
    let res = sqlx::query("DELETE FROM model_vendor_rules WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(res.rows_affected() > 0)
}

/// 批量启停(单语句 set-based;返回实际命中行数。内置行可停用 —— 「停用即生效」)。
///
/// **PLUMBUM_V1 D5(第七十一次业主令⑫ / 审计 PB-61/PB-81)**:由「事务内逐行
/// `UPDATE`」折成单条 `UPDATE … WHERE id IN (…)`。旧形态 = N 个写锁窗口(WAL 下
/// 写锁排他):批量选择几十行即几十次抢锁,与推理落账/预授权相撞即 `SQLITE_BUSY`
/// (现网实测 `db_busy`,审计 PB-81)。绑定上限:批量端点由 `batch_limit`
/// (≤2000)约束,单条语句变量数远低于 SQLite 上限(32766)。
pub async fn set_active_many(
    pool: &SqlitePool,
    ids: &[i64],
    is_active: bool,
) -> Result<u64, sqlx::Error> {
    if ids.is_empty() {
        return Ok(0);
    }
    let mut qb =
        sqlx::QueryBuilder::<sqlx::Sqlite>::new("UPDATE model_vendor_rules SET is_active = ");
    qb.push_bind(i64::from(is_active)).push(" WHERE id IN (");
    let mut sep = qb.separated(", ");
    for id in ids {
        sep.push_bind(*id);
    }
    sep.push_unseparated(")");
    let res = qb.build().execute(pool).await?;
    Ok(res.rows_affected())
}

/// 批量删除(单语句 set-based;返回实际命中行数)。内置行保护在端点层判定后传入
/// (此处不做 builtin 过滤 —— 与单删同律分层);写形态理由同 [`set_active_many`]。
pub async fn delete_many(pool: &SqlitePool, ids: &[i64]) -> Result<u64, sqlx::Error> {
    if ids.is_empty() {
        return Ok(0);
    }
    let mut qb =
        sqlx::QueryBuilder::<sqlx::Sqlite>::new("DELETE FROM model_vendor_rules WHERE id IN (");
    let mut sep = qb.separated(", ");
    for id in ids {
        sep.push_bind(*id);
    }
    sep.push_unseparated(")");
    let res = qb.build().execute(pool).await?;
    Ok(res.rows_affected())
}

/// 内置种子全量(key, display_name, match_pattern)。
///
/// 目录单源 = `hermes_core_ai_lexicon::modelvendor::vendor_pattern_rows()`(PATTERNS
/// 编译期投影,黄金语料 1003 条判定基准)。同键多 needle 折叠为一行
/// `|` 分隔(`starts:a|b` = 任一命中即该键;`dot:` 同律),同键内 kind 恒一致
/// (目录纪律:锚定方式由 needle 语义决定,同键不混用 starts/dot)。同键
/// **多 kind 行保留为多枚种子行**(不同锚定方式各自成行,priority 按
/// PATTERNS 目录序 —— 先专后泛不受损)。
///
/// `match_pattern` 落 wire 契约 = `{starts|dot}:{needle1[|needle2…]}`。
/// 哨兵键 `other`/`unknown` 不进种子(分类出参而非 needle)。
pub fn builtin_seed() -> Vec<(String, String, String)> {
    // 折叠键 = (name, [(is_dot, needle)]);needle 去重,首现序保留。
    // **同键混合锚定合并为单行**(编译期 `anthropic` 键同时有 Dot 与 Starts 规则,
    // `name` 列 UNIQUE 装不下两行)⇒ wire 串按「先 starts 段、后 dot 段」输出,
    // 与 `vendor_registry::parse_pattern` 的多段契约对齐。
    let mut groups: Vec<(String, Vec<String>, Vec<String>)> = Vec::new(); // (key, starts, dots)
    for (kind, needle, vendor) in hermes_core_ai_lexicon::modelvendor::vendor_pattern_rows()
        .iter()
        .copied()
    {
        let key = vendor.as_str();
        // 哨兵键不进种子(无锚 = 分类出参,不是可匹配 needle)
        if matches!(
            vendor,
            hermes_core_ai_lexicon::modelvendor::ModelVendor::Other
        ) || key == "unknown"
        {
            continue;
        }
        let needle = needle.to_string();
        match groups.iter_mut().find(|(k, _, _)| *k == key) {
            Some((_, starts, dots)) => {
                let bucket = if matches!(kind, hermes_core_ai_lexicon::modelvendor::Kind::Dot) {
                    dots
                } else {
                    starts
                };
                if !bucket.contains(&needle) {
                    bucket.push(needle);
                }
            }
            None => {
                let (starts, dots) =
                    if matches!(kind, hermes_core_ai_lexicon::modelvendor::Kind::Dot) {
                        (Vec::new(), vec![needle])
                    } else {
                        (vec![needle], Vec::new())
                    };
                groups.push((key.to_string(), starts, dots));
            }
        }
    }
    groups
        .into_iter()
        .map(|(key, starts, dots)| {
            let mut segs: Vec<String> = Vec::new();
            if !starts.is_empty() {
                segs.push(format!("{PATTERN_MODE_STARTS}:{}", starts.join("|")));
            }
            if !dots.is_empty() {
                segs.push(format!("{PATTERN_MODE_DOT}:{}", dots.join("|")));
            }
            // WO-152 令②:展示名 = lobe 权威名(与客户端种子同律;旧形写 slug
            // 会让榜面显示 `openai` 而非 `OpenAI`)。
            let display = hermes_core_ai_lexicon::modelvendor::ModelVendor::display_of(&key)
                .unwrap_or(key.as_str())
                .to_string();
            (key, display, segs.join(","))
        })
        .collect()
}

/// 幂等 upsert 单条内置种子(restore 同律:缺名补名,已存在不覆盖管理员定制;
/// 返回 (created, updated))。
///
/// 连接态(与 `account::reserved::restore_builtin` 同范式):`db_init` 启动种入
/// 传迁移连接;restore 端点走 [`upsert_builtin_pool`]。
pub async fn upsert_builtin(
    conn: &mut sqlx::SqliteConnection,
    name: &str,
    display_name: &str,
    match_pattern: &str,
    priority: i64,
    now_epoch: i64,
) -> Result<(bool, bool), sqlx::Error> {
    let existing: Option<VendorRuleRow> = sqlx::query_as(
        "SELECT id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at \
         FROM model_vendor_rules WHERE name = ? COLLATE NOCASE",
    )
    .bind(name)
    .fetch_optional(&mut *conn)
    .await?;
    if let Some(row) = existing {
        if row.builtin == 0 {
            // 同名自定义行 → 标记内置位(restore 后该键仍可被内置兜底)
            sqlx::query("UPDATE model_vendor_rules SET builtin = 1 WHERE id = ?")
                .bind(row.id)
                .execute(&mut *conn)
                .await?;
        }
        return Ok((false, false));
    }
    sqlx::query(
        "INSERT INTO model_vendor_rules \
         (name, display_name, match_pattern, priority, is_active, color, builtin, created_at) \
         VALUES (?, ?, ?, ?, 1, ?, ?, ?)",
    )
    .bind(name)
    .bind(display_name)
    .bind(match_pattern)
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
    match_pattern: &str,
    priority: i64,
    now_epoch: i64,
) -> Result<(bool, bool), sqlx::Error> {
    let mut conn = pool.acquire().await?;
    upsert_builtin(
        &mut conn,
        name,
        display_name,
        match_pattern,
        priority,
        now_epoch,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 内置种子形态契约(YTTERBIUM_V1 D3 令③):wire 形态合法、同键 needle
    /// 去重、哨兵键缺席、展示名权威(闭集内键 display_of 必命中)。
    #[test]
    fn builtin_seed_shape() {
        let seed = builtin_seed();
        assert!(!seed.is_empty(), "内置种子不得为空");
        let mut keys = std::collections::HashSet::new();
        for (name, display, pattern) in &seed {
            // 键 = ModelVendor 闭集成员,小写字母数字
            assert!(
                hermes_core_ai_lexicon::modelvendor::ModelVendor::parse(name).is_some(),
                "种子键须在闭集:{name}"
            );
            assert!(!display.is_empty(), "展示名不得为空:{name}");
            let authoritative = hermes_core_ai_lexicon::modelvendor::ModelVendor::display_of(name);
            assert!(authoritative.is_some(), "种子键须有权威展示名:{name}");
            // WO-152 令②:种子展示名 = lobe 权威名(禁再写 slug)
            assert_eq!(
                Some(display.as_str()),
                authoritative,
                "展示名须为权威名:{name}"
            );
            // wire 契约(YTTERBIUM_V1 D3 令③ 多段):`,` 分段,每段
            // `{starts|dot}:` + `|` 分隔非空 needle;同键混合锚定合法
            // (编译期 claude 键 = Starts:"claude" + Dot:"anthropic")
            let mut segs_seen = 0usize;
            for seg in pattern.split(',') {
                let (mode, needles) = seg.split_once(':').expect("wire 契约须含 ':'");
                assert!(
                    matches!(mode.trim(), PATTERN_MODE_STARTS | PATTERN_MODE_DOT),
                    "mode 仅 starts/dot:{pattern}"
                );
                let ns: Vec<&str> = needles.split('|').collect();
                assert!(!ns.is_empty() && ns.iter().all(|s| !s.trim().is_empty()));
                segs_seen += 1;
            }
            assert!(segs_seen >= 1, "至少一段:{pattern}");
            // 同键不重复成行(needle 已折叠)
            assert!(keys.insert(name.clone()), "同键重复成种:{name}");
        }
        // 哨兵键不进种子
        assert!(!keys.contains("other"), "other 不得进种子");
        assert!(!keys.contains("unknown"), "unknown 不得进种子");
        // 主流厂商键在册(黄金语料覆盖面)
        for k in [
            "openai", "claude", "google", "deepseek", "chatglm", "qwen", "moonshot",
        ] {
            assert!(keys.contains(k), "主流键缺席:{k}");
        }
    }
}

/// YTTERBIUM_V1 D3(令③):种子键序 = `PATTERNS` **首现序**(先专后泛)。
/// 回归背景:`create`/`upsert_builtin` 的 INSERT 曾漏绑 `priority` 列
/// ⇒ 全落 DEFAULT 0,`ORDER BY priority, id` 仍可经 id 保序,但 priority
/// 单列作为「管理员显式调序」的语义基准必须真实落库。此处锁**键序契约**,
/// 落库正确性由 `platform` 集成侧(`registry` reload 后 priority 序)覆盖。
#[test]
fn builtin_seed_key_order_matches_catalog_first_seen() {
    let seed = builtin_seed();
    let seed_keys: Vec<&str> = seed.iter().map(|(k, _, _)| k.as_str()).collect();
    // 编译期表的首现序(去重)
    let mut catalog: Vec<&str> = Vec::new();
    for (_kind, _needle, vendor) in hermes_core_ai_lexicon::modelvendor::vendor_pattern_rows()
        .iter()
        .copied()
    {
        if matches!(
            vendor,
            hermes_core_ai_lexicon::modelvendor::ModelVendor::Other
        ) || vendor.as_str() == "unknown"
        {
            continue;
        }
        if !catalog.contains(&vendor.as_str()) {
            catalog.push(vendor.as_str());
        }
    }
    assert_eq!(seed_keys, catalog, "种子键序须与 PATTERNS 首现序一致");
}
