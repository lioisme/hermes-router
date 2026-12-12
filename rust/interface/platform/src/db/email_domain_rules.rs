//! 邮箱域名识别规则仓储(UNQUADUNIUM_V1 令④;平台域数据治理)。
//!
//! 表 = `email_domain_rules`(迁移 167):`name`(提供商 slug 键)、`display_name`
//! (权威展示名)、`match_pattern`(`exact:`/`suffix:`/`contains:`,逗号分段可混,
//! `|` 多备选)、`priority`(小者先)、`is_active`、`color`、`builtin`。
//!
//! 识别语义与客户端/厂商识别同构:**只做规则匹配**,不拥有域名清单;清单 = 数据。
//! 与厂商识别不同,本域只服务分布统计(不写调用账)⇒ 无需热注册表,统计时按
//! priority 序读 active 行现场匹配。

use sqlx::SqlitePool;

use super::b2i;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct EmailDomainRuleRow {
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

const SELECT: &str = "SELECT id, name, display_name, match_pattern, priority, is_active, color, builtin, created_at FROM email_domain_rules";

pub async fn list(pool: &SqlitePool) -> Result<Vec<EmailDomainRuleRow>, sqlx::Error> {
    let sql = format!("{SELECT} ORDER BY priority, id");
    sqlx::query_as(&sql).fetch_all(pool).await
}

/// 启用的规则(priority, id 序 = 先匹配序)。
pub async fn list_active(pool: &SqlitePool) -> Result<Vec<EmailDomainRuleRow>, sqlx::Error> {
    let sql = format!("{SELECT} WHERE is_active = 1 ORDER BY priority, id");
    sqlx::query_as(&sql).fetch_all(pool).await
}

pub async fn get(pool: &SqlitePool, id: i64) -> Result<Option<EmailDomainRuleRow>, sqlx::Error> {
    let sql = format!("{SELECT} WHERE id = ?");
    sqlx::query_as(&sql).bind(id).fetch_optional(pool).await
}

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
) -> Result<Option<EmailDomainRuleRow>, sqlx::Error> {
    let res = sqlx::query(
        "INSERT INTO email_domain_rules \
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

#[allow(clippy::too_many_arguments)]
pub async fn update(
    pool: &SqlitePool,
    id: i64,
    display_name: Option<&str>,
    match_pattern: Option<&str>,
    priority: Option<i64>,
    color: Option<Option<&str>>,
    is_active: Option<bool>,
) -> Result<Option<EmailDomainRuleRow>, sqlx::Error> {
    if get(pool, id).await?.is_none() {
        return Ok(None);
    }
    if let Some(v) = display_name {
        sqlx::query("UPDATE email_domain_rules SET display_name = ? WHERE id = ?")
            .bind(v)
            .bind(id)
            .execute(pool)
            .await?;
    }
    if let Some(v) = match_pattern {
        sqlx::query("UPDATE email_domain_rules SET match_pattern = ? WHERE id = ?")
            .bind(v)
            .bind(id)
            .execute(pool)
            .await?;
    }
    if let Some(v) = priority {
        sqlx::query("UPDATE email_domain_rules SET priority = ? WHERE id = ?")
            .bind(v)
            .bind(id)
            .execute(pool)
            .await?;
    }
    if let Some(v) = color {
        sqlx::query("UPDATE email_domain_rules SET color = ? WHERE id = ?")
            .bind(v)
            .bind(id)
            .execute(pool)
            .await?;
    }
    if let Some(v) = is_active {
        sqlx::query("UPDATE email_domain_rules SET is_active = ? WHERE id = ?")
            .bind(b2i(v))
            .bind(id)
            .execute(pool)
            .await?;
    }
    get(pool, id).await
}

pub async fn delete(pool: &SqlitePool, id: i64) -> Result<bool, sqlx::Error> {
    Ok(sqlx::query("DELETE FROM email_domain_rules WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?
        .rows_affected()
        > 0)
}

pub async fn delete_many(pool: &SqlitePool, ids: &[i64]) -> Result<u64, sqlx::Error> {
    if ids.is_empty() {
        return Ok(0);
    }
    let placeholders = vec!["?"; ids.len()].join(",");
    let sql = format!("DELETE FROM email_domain_rules WHERE id IN ({placeholders})");
    let mut q = sqlx::query(&sql);
    for id in ids {
        q = q.bind(id);
    }
    Ok(q.execute(pool).await?.rows_affected())
}

pub async fn set_active_many(
    pool: &SqlitePool,
    ids: &[i64],
    active: bool,
) -> Result<u64, sqlx::Error> {
    if ids.is_empty() {
        return Ok(0);
    }
    let placeholders = vec!["?"; ids.len()].join(",");
    let sql = format!("UPDATE email_domain_rules SET is_active = ? WHERE id IN ({placeholders})");
    let mut q = sqlx::query(&sql).bind(b2i(active));
    for id in ids {
        q = q.bind(id);
    }
    Ok(q.execute(pool).await?.rows_affected())
}

/// 首启种子专用(迁移连接上执行;禁在单连接迁移期走 pool = `database is locked`)。
#[allow(clippy::too_many_arguments)]
pub async fn insert_conn(
    conn: &mut sqlx::SqliteConnection,
    name: &str,
    display_name: &str,
    match_pattern: &str,
    priority: i64,
    builtin: bool,
    now_epoch: i64,
) -> Result<bool, sqlx::Error> {
    let res = sqlx::query(
        "INSERT INTO email_domain_rules \
         (name, display_name, match_pattern, priority, is_active, color, builtin, created_at) \
         VALUES (?, ?, ?, ?, 1, NULL, ?, ?)",
    )
    .bind(name)
    .bind(display_name)
    .bind(match_pattern)
    .bind(priority)
    .bind(b2i(builtin))
    .bind(now_epoch)
    .execute(&mut *conn)
    .await;
    match res {
        Ok(r) => Ok(r.rows_affected() > 0),
        Err(e) if super::is_unique_violation(&e) => Ok(false),
        Err(e) => Err(e),
    }
}

/// 内置种子(空表首启一次;与旧硬编码闭集逐条等值 + WO-152 令⑦扩充)。
///
/// WO-152 令⑦(业主 2026-11-26):「补充邮箱识别的内置数据。即市面上的权威、
/// 基础设施邮箱名(包括经典邮箱、各邮箱平台的会员邮箱等)」—— 在 v1 十家经典
/// 免费邮箱之上补齐:国际主流(gmx/yandex/zoho/fastmail/tuta/hushmail/aol/
/// mail.com)、中国运营商(139/189/wo)、门户与会员域(vip.qq / 188 / vip.163 /
/// vip.sina / vip.sohu / 21cn / 263 / china.com)。
///
/// 纪律:内置 = 普通数据(WO-120 令⑦),可改名/停用/删除;存量库按
/// [`builtin_seed_v1`] 差异做一次性 top-up(db_init),只补缺失与未被管理员
/// 改过的 v1 行,不覆盖自定义、不复活已删。
pub fn builtin_seed() -> Vec<(String, String, String)> {
    [
        ("google", "Google", "exact:gmail.com|googlemail.com"),
        (
            "microsoft",
            "Microsoft",
            "exact:outlook.com|hotmail.com|live.com|live.cn|msn.com|outlook.jp|hotmail.co.jp",
        ),
        ("apple", "Apple", "exact:icloud.com|me.com|mac.com"),
        (
            "tencent",
            "Tencent",
            "exact:qq.com|foxmail.com|vip.qq.com|vip.foxmail.com",
        ),
        (
            "netease",
            "NetEase",
            "exact:163.com|126.com|netease.com|yeah.net|188.com|vip.163.com",
        ),
        ("sina", "Sina", "exact:sina.com|sina.cn|vip.sina.com"),
        ("sohu", "Sohu", "exact:sohu.com|vip.sohu.com"),
        ("aliyun", "Alibaba Cloud", "exact:aliyun.com"),
        (
            "yahoo",
            "Yahoo",
            "exact:yahoo.com|yahoo.co.jp|yahoo.co.uk|ymail.com|rocketmail.com",
        ),
        ("proton", "Proton", "exact:proton.me|protonmail.com|pm.me"),
        ("aol", "AOL", "exact:aol.com|aim.com"),
        ("gmx", "GMX", "exact:gmx.com|gmx.net|gmx.de"),
        ("mailcom", "Mail.com", "exact:mail.com|email.com"),
        ("yandex", "Yandex", "exact:yandex.ru|yandex.com|ya.ru"),
        ("zoho", "Zoho", "exact:zoho.com|zohomail.com"),
        ("fastmail", "Fastmail", "exact:fastmail.com|fastmail.fm"),
        ("tutanota", "Tuta", "exact:tutanota.com|tutanota.de|tuta.io"),
        ("hushmail", "Hushmail", "exact:hushmail.com"),
        ("chinamobile", "China Mobile", "exact:139.com"),
        ("chinatelecom", "China Telecom", "exact:189.cn"),
        ("chinaunicom", "China Unicom", "exact:wo.cn"),
        ("21cn", "21CN", "exact:21cn.com"),
        ("263", "263", "exact:263.net"),
        ("chinacom", "China.com", "exact:china.com"),
        ("tom", "TOM", "exact:tom.com"),
    ]
    .into_iter()
    .map(|(n, d, p)| (n.to_string(), d.to_string(), p.to_string()))
    .collect()
}

/// v1 内置种子(WO-152 前的十家/二十五域;存量库 top-up 的差异基线)。
///
/// 只在升级判定里使用:行内容与 v1 完全一致(builtin=1 ∧ 展示名/模式未改)才
/// 升级到 [`builtin_seed`] 的新模式;管理员改过的行一律不动。
pub fn builtin_seed_v1() -> Vec<(String, String, String)> {
    [
        ("google", "Google", "exact:gmail.com|googlemail.com"),
        (
            "microsoft",
            "Microsoft",
            "exact:outlook.com|hotmail.com|live.com|live.cn|msn.com",
        ),
        ("apple", "Apple", "exact:icloud.com|me.com|mac.com"),
        ("tencent", "Tencent", "exact:qq.com|foxmail.com"),
        (
            "netease",
            "NetEase",
            "exact:163.com|126.com|netease.com|yeah.net",
        ),
        ("sina", "Sina", "exact:sina.com|sina.cn"),
        ("sohu", "Sohu", "exact:sohu.com"),
        ("aliyun", "Alibaba Cloud", "exact:aliyun.com"),
        ("yahoo", "Yahoo", "exact:yahoo.com|yahoo.co.jp|yahoo.co.uk"),
        ("proton", "Proton", "exact:proton.me|protonmail.com"),
    ]
    .into_iter()
    .map(|(n, d, p)| (n.to_string(), d.to_string(), p.to_string()))
    .collect()
}

/// 单条规则是否命中域名(域名由调用方小写归一)。
pub fn rule_matches(pattern: &str, domain: &str) -> bool {
    pattern.split(',').any(|seg| {
        let Some((mode, needles)) = seg.split_once(':') else {
            return false;
        };
        let mode = mode.trim();
        needles.split('|').any(|needle| {
            let needle = needle.trim().to_ascii_lowercase();
            if needle.is_empty() {
                return false;
            }
            match mode {
                "exact" => domain == needle,
                "suffix" => {
                    let needle = needle.trim_start_matches('.');
                    domain == needle || domain.ends_with(&format!(".{needle}"))
                }
                "contains" => domain.contains(&needle),
                _ => false,
            }
        })
    })
}

/// 先匹配序的第一条命中规则(未命中 = `None` ⇒ 调用方归 `other`)。
pub fn classify<'a>(
    rules: &'a [EmailDomainRuleRow],
    domain: &str,
) -> Option<&'a EmailDomainRuleRow> {
    let domain = domain.trim().to_ascii_lowercase();
    rules
        .iter()
        .find(|r| rule_matches(&r.match_pattern, &domain))
}

/// WO-162 令④:把「按识别条目筛选」下推为 SQL 谓词(与 [`classify`] 语义逐字等价)。
///
/// * `key = "other"` ⇒ 全部启用规则均不命中;
/// * `key = <规则 name>` ⇒ **该规则命中 ∧ 更高优先级规则不命中**(先匹配序不可被
///   低优先级规则抢走;与 `classify` 的顺序语义等值);
/// * 未知键(规则已删)⇒ `1 = 0`(过滤为空,**不得静默放开**成全量)。
///
/// 返回 `(条件, 绑定值)`;条件自带外括号,`store::list` 直接以 AND 拼接。
/// 域表达式 = `LOWER(SUBSTR(email, INSTR(email, '@') + 1))`(与 `email_domain_counts`
/// 同口径;无 `@` 的脏行不命中任何规则 ⇒ 落 `other`)。
pub fn filter_predicate(rules: &[EmailDomainRuleRow], key: &str) -> (String, Vec<String>) {
    const DOMAIN: &str = "LOWER(SUBSTR(email, INSTR(email, '@') + 1))";
    if key == "other" {
        let mut parts = Vec::new();
        let mut binds = Vec::new();
        for rule in rules {
            if let Some((cond, b)) = rule_condition(&rule.match_pattern, DOMAIN) {
                parts.push(cond);
                binds.extend(b);
            }
        }
        if parts.is_empty() {
            return ("(1 = 1)".to_string(), Vec::new());
        }
        return (format!("(NOT ({}))", parts.join(" OR ")), binds);
    }
    let Some(idx) = rules
        .iter()
        .position(|r| r.name.eq_ignore_ascii_case(key.trim()))
    else {
        return ("(1 = 0)".to_string(), Vec::new());
    };
    let (target, mut binds) = rule_condition(&rules[idx].match_pattern, DOMAIN)
        .unwrap_or_else(|| ("(1 = 0)".to_string(), Vec::new()));
    let mut conds = vec![target];
    for rule in &rules[..idx] {
        if let Some((cond, b)) = rule_condition(&rule.match_pattern, DOMAIN) {
            conds.push(format!("NOT {cond}"));
            binds.extend(b);
        }
    }
    (format!("({})", conds.join(" AND ")), binds)
}

fn like_escape(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

/// 单条规则的 SQL 条件(`exact`/`suffix`/`contains`,`,` 分段,`|` 多备选)。
fn rule_condition(pattern: &str, domain_expr: &str) -> Option<(String, Vec<String>)> {
    let mut parts = Vec::new();
    let mut binds = Vec::new();
    for seg in pattern.split(',') {
        let Some((mode, needles)) = seg.split_once(':') else {
            continue;
        };
        let mode = mode.trim();
        for needle in needles.split('|') {
            let needle = needle.trim().to_ascii_lowercase();
            if needle.is_empty() {
                continue;
            }
            match mode {
                "exact" => {
                    parts.push(format!("{domain_expr} = ?"));
                    binds.push(needle);
                }
                "suffix" => {
                    let needle = needle.trim_start_matches('.').to_string();
                    if needle.is_empty() {
                        continue;
                    }
                    parts.push(format!(
                        "({domain_expr} = ? OR {domain_expr} LIKE ? ESCAPE '\\')"
                    ));
                    binds.push(needle.clone());
                    binds.push(format!("%.{}", like_escape(&needle)));
                }
                "contains" => {
                    parts.push(format!("{domain_expr} LIKE ? ESCAPE '\\'"));
                    binds.push(format!("%{}%", like_escape(&needle)));
                }
                _ => {}
            }
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some((format!("({})", parts.join(" OR ")), binds))
    }
}

/// 补种内置规则(restore):缺名补名;同名自定义行标记 builtin=1。返回新建数。
pub async fn restore_builtins(pool: &SqlitePool, now_epoch: i64) -> Result<u64, sqlx::Error> {
    let mut created = 0u64;
    for (i, (name, display, pattern)) in builtin_seed().into_iter().enumerate() {
        let existing: Option<(i64, i64)> = sqlx::query_as(
            "SELECT id, builtin FROM email_domain_rules WHERE name = ? COLLATE NOCASE",
        )
        .bind(&name)
        .fetch_optional(pool)
        .await?;
        match existing {
            Some((id, builtin)) => {
                if builtin == 0 {
                    sqlx::query("UPDATE email_domain_rules SET builtin = 1 WHERE id = ?")
                        .bind(id)
                        .execute(pool)
                        .await?;
                }
            }
            None => {
                if create(
                    pool,
                    &name,
                    &display,
                    &pattern,
                    100 + i as i64,
                    None,
                    true,
                    now_epoch + i as i64,
                )
                .await?
                .is_some()
                {
                    created += 1;
                }
            }
        }
    }
    Ok(created)
}

#[cfg(test)]
mod tests {
    use super::{
        builtin_seed, builtin_seed_v1, classify, filter_predicate, rule_matches, EmailDomainRuleRow,
    };
    use std::collections::HashMap;

    fn rule(name: &str, pattern: &str, priority: i64) -> EmailDomainRuleRow {
        EmailDomainRuleRow {
            id: priority,
            name: name.to_string(),
            display_name: name.to_string(),
            match_pattern: pattern.to_string(),
            priority,
            is_active: 1,
            color: None,
            builtin: 1,
            created_at: 0,
        }
    }

    /// WO-162 令④:SQL 谓词 ⇄ 内存 `classify` 逐邮件等值(含重叠规则/子域/Other)。
    #[tokio::test]
    async fn sql_filter_predicate_matches_classify() {
        let pool = sqlx::SqlitePool::connect("sqlite::memory:").await.unwrap();
        sqlx::query("CREATE TABLE users (id INTEGER PRIMARY KEY, email TEXT)")
            .execute(&pool)
            .await
            .unwrap();
        let emails = [
            "a@gmail.com",
            "b@mail.gmail.com",
            "c@tsinghua.edu.cn",
            "d@corp.example",
            "e@x.com",
            "f@edu.cn",
            "g@corp-mail.net",
            "h@example.org",
        ];
        for (i, e) in emails.iter().enumerate() {
            sqlx::query("INSERT INTO users (id, email) VALUES (?, ?)")
                .bind(i as i64 + 1)
                .bind(e)
                .execute(&pool)
                .await
                .unwrap();
        }
        let rules = vec![
            rule("mail", "exact:gmail.com", 1),
            rule("edu", "suffix:edu.cn", 2),
            rule("corp", "contains:corp", 3),
            // 低优先级宽规则:不得抢走 corp/edu/mail 已命中的域
            rule("broad", "contains:example|contains:x.com", 4),
        ];
        for key in ["mail", "edu", "corp", "broad", "other", "deleted-rule"] {
            let (sql, binds) = filter_predicate(&rules, key);
            let query = format!("SELECT email FROM users WHERE {sql} ORDER BY email");
            let mut q = sqlx::query_scalar::<_, String>(&query);
            for b in &binds {
                q = q.bind(b.clone());
            }
            let got = q.fetch_all(&pool).await.unwrap();
            let expected: Vec<String> = emails
                .iter()
                .filter(|e| {
                    let domain = e.split_once('@').map(|(_, d)| d).unwrap_or("");
                    match classify(&rules, domain) {
                        Some(r) => r.name == key,
                        None => key == "other",
                    }
                })
                .map(|e| e.to_string())
                .collect();
            assert_eq!(got, expected, "key={key} 谓词与 classify 不等值");
        }
    }

    #[test]
    fn exact_and_suffix_and_contains() {
        assert!(rule_matches("exact:gmail.com|googlemail.com", "gmail.com"));
        assert!(!rule_matches("exact:gmail.com", "mail.gmail.com"));
        assert!(rule_matches("suffix:edu.cn", "mail.tsinghua.edu.cn"));
        assert!(rule_matches("suffix:edu.cn", "edu.cn"));
        assert!(!rule_matches("suffix:edu.cn", "badedu.cn"));
        assert!(rule_matches("contains:mail.", "webmail.example.org"));
        assert!(!rule_matches("bogus:x", "x"));
        assert!(!rule_matches("exact:", "x"));
    }

    #[test]
    fn comma_segments_are_alternatives() {
        assert!(rule_matches("exact:a.com,contains:b.", "xb.y"));
        assert!(!rule_matches("exact:a.com,suffix:z.cn", "b.com"));
    }

    /// WO-152 令⑦:经典邮箱 + 会员域 + 运营商域必须在内置种子里。
    #[test]
    fn builtin_seed_covers_membership_and_carrier_domains() {
        let seed: HashMap<String, String> = builtin_seed()
            .into_iter()
            .map(|(name, _display, pattern)| (name, pattern))
            .collect();
        for (provider, domain) in [
            ("tencent", "vip.qq.com"),
            ("netease", "188.com"),
            ("netease", "vip.163.com"),
            ("sina", "vip.sina.com"),
            ("sohu", "vip.sohu.com"),
            ("yahoo", "ymail.com"),
            ("proton", "pm.me"),
            ("chinamobile", "139.com"),
            ("chinatelecom", "189.cn"),
            ("chinaunicom", "wo.cn"),
            ("21cn", "21cn.com"),
            ("263", "263.net"),
        ] {
            let pattern = seed
                .get(provider)
                .unwrap_or_else(|| panic!("内置邮箱提供商 {provider} 应在册"));
            assert!(
                rule_matches(pattern, domain),
                "{provider} 规则应命中 {domain}: {pattern}"
            );
        }
        assert!(seed.len() >= 25, "内置邮箱提供商应 ≥25 家: {}", seed.len());
    }

    /// 存量 top-up 差异基线:v1 十家全部仍在新种子里,且至少一家模式/展示名有升级。
    #[test]
    fn v1_seed_is_upgrade_subset() {
        let new_seed: HashMap<String, (String, String)> = builtin_seed()
            .into_iter()
            .map(|(name, display, pattern)| (name, (display, pattern)))
            .collect();
        let v1 = builtin_seed_v1();
        assert_eq!(v1.len(), 10, "v1 基线 = 十家");
        let upgraded = v1
            .iter()
            .filter(|(name, display, pattern)| {
                new_seed
                    .get(name)
                    .is_some_and(|(d, p)| d != display || p != pattern)
            })
            .count();
        assert!(upgraded >= 5, "v1→v2 至少五家模式升级: {upgraded}");
        for (name, _, _) in v1 {
            assert!(new_seed.contains_key(&name), "v1 提供商 {name} 不得丢");
        }
    }
}
