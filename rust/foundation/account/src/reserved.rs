//! 保留用户名仓储(AURUM_V1 D6/D7 群组化):
//! * **群组 = 管理维度**(分类展示 / 一键操作 / 归属),**名单 = 强制维度**
//!   (平铺唯一,跨组查重,归一小写 + NOCASE 比较 —— users.username UNIQUE
//!   无 COLLATE NOCASE,应用层显式 lower 归一防变体绕过,与 017 口径一致);
//! * **内置目录单源** = 本模块 [`BUILTIN_GROUPS`] 常量(五组 105 名):
//!   逐组一键添加([`seed_group`])与全局一键恢复([`restore_builtin`])均为
//!   幂等重播,已删名重现;迁移 1003 只建表 + 存量归组,SQL 不复制名单;
//! * 作用域不变 = 注册与自助改名;管理员改资料豁免(受信角色,名单由其维护)。

use sqlx::{FromRow, SqliteConnection, SqlitePool};

/// 内置保留名目录(AURUM_V1 D7 单源;增删成员 = 改常量 + restore,零迁移):
/// 公共占位 / 系统角色 / RFC 2142 / 科技品牌 / 游戏娱乐分类,用户点名名单全覆盖。
/// PLATINUM_V1 D10:本目录 = **平台通用词**(任何复用方都该保留的词);
/// 业务专属词(产品名/厂商名)由业务装配层经 [`ensure_business_names`]
/// 注册(启动幂等播种,行数据等价迁移,零迁移脚本)。
pub const BUILTIN_GROUPS: &[(&str, &[&str])] = &[
    (
        "RFC 2142 邮箱角色",
        &[
            "postmaster",
            "hostmaster",
            "webmaster",
            "abuse",
            "security",
            "noc",
            "usenet",
            "news",
            "uucp",
            "ftp",
            "mailer-daemon",
        ],
    ),
    (
        "系统与官方角色",
        &[
            "admin",
            "administrator",
            "root",
            "superuser",
            "support",
            "help",
            "billing",
            "payments",
            "team",
            "staff",
            "official",
            "system",
            "api",
            "www",
            "mail",
            "smtp",
            "imap",
            "pop",
            "noreply",
            "no-reply",
            "donotreply",
        ],
    ),
    (
        "公共占位与测试",
        &[
            "test",
            "testing",
            "tester",
            "demo",
            "temp",
            "tmp",
            "example",
            "sample",
            "fake",
            "placeholder",
            "foo",
            "bar",
            "baz",
            "qux",
            "guest",
            "anonymous",
            "user",
            "username",
            "null",
            "undefined",
            "none",
            "void",
            "draft",
            "backup",
            "archive",
        ],
    ),
    (
        "科技与云品牌",
        &[
            "apple",
            "icloud",
            "cloud",
            "cloudflare",
            "google",
            "microsoft",
            "azure",
            "aws",
            "amazon",
            "github",
            "gitlab",
            "bitbucket",
            "docker",
            "kubernetes",
            "nvidia",
            "huggingface",
            "vercel",
            "netlify",
            "linux",
            "windows",
            "android",
            "ios",
            "python",
            "javascript",
            "rust",
        ],
    ),
    (
        "游戏与娱乐平台",
        &[
            "epic",
            "steam",
            "valve",
            "riot",
            "mojang",
            "minecraft",
            "roblox",
            "ubisoft",
            "ea",
            "blizzard",
            "battlenet",
            "rockstar",
            "nintendo",
            "playstation",
            "xbox",
            "twitch",
            "youtube",
            "discord",
            "telegram",
            "reddit",
            "twitter",
            "netflix",
            "spotify",
        ],
    ),
];

/// 内置组名 → 名单(供 seed/restore 与测试计数;组序 = 目录序)。
pub fn builtin_group_names() -> impl Iterator<Item = &'static str> {
    BUILTIN_GROUPS.iter().map(|(name, _)| *name)
}

#[derive(Debug, Clone, FromRow, serde::Serialize)]
pub struct GroupRow {
    pub id: i64,
    pub name: String,
    pub is_builtin: i64,
    pub created_at: hermes_core_data::TimeStamp,
}

#[derive(Debug, Clone, FromRow, serde::Serialize)]
pub struct NameRow {
    pub name: String,
    pub group_id: i64,
    pub source: String,
    pub reason: String,
    pub created_at: hermes_core_data::TimeStamp,
}

/// NOCASE 保留名检查(注册与自助改名共用;入参按 username 原样,内部归一)。
pub async fn exists(pool: &SqlitePool, name: &str) -> Result<bool, sqlx::Error> {
    let (n,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM reserved_names WHERE name = ? COLLATE NOCASE")
            .bind(name.trim())
            .fetch_one(pool)
            .await?;
    Ok(n > 0)
}

/// 组列表(组按 id 序;组内名按 name 序 —— R8 名称序)。
pub async fn list_groups(pool: &SqlitePool) -> Result<Vec<(GroupRow, Vec<NameRow>)>, sqlx::Error> {
    let groups: Vec<GroupRow> =
        sqlx::query_as("SELECT id, name, is_builtin, created_at FROM reserved_groups ORDER BY id")
            .fetch_all(pool)
            .await?;
    let names: Vec<NameRow> = sqlx::query_as(
        "SELECT name, group_id, source, reason, created_at FROM reserved_names \
         ORDER BY name COLLATE NOCASE, name",
    )
    .fetch_all(pool)
    .await?;
    Ok(groups
        .into_iter()
        .map(|g| {
            let owned = names
                .iter()
                .filter(|n| n.group_id == g.id)
                .cloned()
                .collect();
            (g, owned)
        })
        .collect())
}

/// 新建组(管理自建;None = 重名 NOCASE 冲突)。
pub async fn create_group(pool: &SqlitePool, name: &str) -> Result<Option<GroupRow>, sqlx::Error> {
    let name = name.trim();
    let taken: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM reserved_groups WHERE name = ? COLLATE NOCASE")
            .bind(name)
            .fetch_one(pool)
            .await?;
    if taken > 0 {
        return Ok(None);
    }
    let row = sqlx::query_as::<_, GroupRow>(
        "INSERT INTO reserved_groups (name, is_builtin) VALUES (?, 0) \
         RETURNING id, name, is_builtin, created_at",
    )
    .bind(name)
    .fetch_one(pool)
    .await?;
    Ok(Some(row))
}

/// 改组名(None = 组不存在;NOCASE 冲突以 UNIQUE 错误上抛,端点层归一 409)。
pub async fn rename_group(
    pool: &SqlitePool,
    id: i64,
    name: &str,
) -> Result<Option<GroupRow>, sqlx::Error> {
    let row = sqlx::query_as::<_, GroupRow>(
        "UPDATE reserved_groups SET name = ? WHERE id = ? \
         RETURNING id, name, is_builtin, created_at",
    )
    .bind(name.trim())
    .bind(id)
    .fetch_optional(pool)
    .await?;
    Ok(row)
}

/// 删组(级联删名;返回是否存在)。
pub async fn delete_group(pool: &SqlitePool, id: i64) -> Result<bool, sqlx::Error> {
    let res = sqlx::query("DELETE FROM reserved_groups WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(res.rows_affected() > 0)
}

/// 新增保留名(归一小写入库;false = 重名 NOCASE 冲突;组存在性由端点层预检)。
pub async fn add_name(
    pool: &SqlitePool,
    name: &str,
    group_id: i64,
    reason: &str,
) -> Result<bool, sqlx::Error> {
    let name = name.trim().to_lowercase();
    if exists(pool, &name).await? {
        return Ok(false);
    }
    sqlx::query(
        "INSERT INTO reserved_names (name, group_id, source, reason) VALUES (?, ?, 'custom', ?)",
    )
    .bind(&name)
    .bind(group_id)
    .bind(reason)
    .execute(pool)
    .await?;
    Ok(true)
}

/// 删除保留名(精确小写匹配;返回是否删除了行)。
pub async fn remove_name(pool: &SqlitePool, name: &str) -> Result<bool, sqlx::Error> {
    let name = name.trim().to_lowercase();
    let res = sqlx::query("DELETE FROM reserved_names WHERE name = ?")
        .bind(&name)
        .execute(pool)
        .await?;
    Ok(res.rows_affected() > 0)
}

/// 逐组「一键添加内置」(AURUM_V1 D7):按组名在目录中定位该组的内置名单,
/// 幂等补齐缺失名(source='builtin');组不在目录 → 0。返回新增数。
pub async fn seed_group(pool: &SqlitePool, group_id: i64) -> Result<i64, sqlx::Error> {
    let Some((name,)): Option<(String,)> =
        sqlx::query_as("SELECT name FROM reserved_groups WHERE id = ?")
            .bind(group_id)
            .fetch_optional(pool)
            .await?
    else {
        return Ok(0);
    };
    let Some((_, members)) = BUILTIN_GROUPS.iter().find(|(g, _)| *g == name) else {
        return Ok(0);
    };
    let mut added = 0i64;
    for member in *members {
        let res =
            sqlx::query("INSERT OR IGNORE INTO reserved_names (name, group_id, source) VALUES (?, ?, 'builtin')")
                .bind(member)
                .bind(group_id)
                .execute(pool)
                .await?;
        added += res.rows_affected() as i64;
    }
    Ok(added)
}

/// 全局「一键恢复内置」(AURUM_V1 D7):幂等重播目录 —— 缺组建组
/// (is_builtin=1)、缺名补名(source='builtin');已删名重现,自定义名零感知。
/// 返回 (组建数, 名增数)。连接级实现:迁移后种子(db_init)与管理端点共用。
pub async fn restore_builtin(conn: &mut SqliteConnection) -> Result<(i64, i64), sqlx::Error> {
    let mut groups_created = 0i64;
    let mut names_added = 0i64;
    for (group, members) in BUILTIN_GROUPS {
        let existing: Option<i64> =
            sqlx::query_scalar("SELECT id FROM reserved_groups WHERE name = ? COLLATE NOCASE")
                .bind(group)
                .fetch_optional(&mut *conn)
                .await?;
        let group_id = match existing {
            Some(id) => id,
            None => {
                sqlx::query("INSERT INTO reserved_groups (name, is_builtin) VALUES (?, 1)")
                    .bind(group)
                    .execute(&mut *conn)
                    .await?;
                groups_created += 1;
                sqlx::query_scalar("SELECT last_insert_rowid()")
                    .fetch_one(&mut *conn)
                    .await?
            }
        };
        for member in *members {
            let res = sqlx::query(
                "INSERT OR IGNORE INTO reserved_names (name, group_id, source) \
                 VALUES (?, ?, 'builtin')",
            )
            .bind(member)
            .bind(group_id)
            .execute(&mut *conn)
            .await?;
            names_added += res.rows_affected() as i64;
        }
    }
    Ok((groups_created, names_added))
}

/// 业务属主保留词注册原语(PLATINUM_V1 D10):幂等建组(若无)+ `INSERT OR
/// IGNORE` 播种名单(source = 'builtin' 与内置词同轨;已删名随重启重现 =
/// 业务注册语义,管理员运行期删除在下次启动前有效)。返回 (建组数, 增名数)。
pub async fn ensure_business_names(
    conn: &mut SqliteConnection,
    group: &str,
    names: &[&str],
) -> Result<(i64, i64), sqlx::Error> {
    let existing: Option<i64> =
        sqlx::query_scalar("SELECT id FROM reserved_groups WHERE name = ? COLLATE NOCASE")
            .bind(group)
            .fetch_optional(&mut *conn)
            .await?;
    let group_id = match existing {
        Some(id) => id,
        None => {
            sqlx::query("INSERT INTO reserved_groups (name, is_builtin) VALUES (?, 1)")
                .bind(group)
                .execute(&mut *conn)
                .await?;
            sqlx::query_scalar("SELECT last_insert_rowid()")
                .fetch_one(&mut *conn)
                .await?
        }
    };
    let mut added = 0i64;
    for name in names {
        added += sqlx::query(
            "INSERT OR IGNORE INTO reserved_names (name, group_id, source) \
             VALUES (?, ?, 'builtin')",
        )
        .bind(name)
        .bind(group_id)
        .execute(&mut *conn)
        .await?
        .rows_affected() as i64;
    }
    Ok((if existing.is_none() { 1 } else { 0 }, added))
}

/// 池便捷形态(管理端点用;迁移连接形态见 [`restore_builtin`])。
pub async fn restore_builtin_pool(pool: &SqlitePool) -> Result<(i64, i64), sqlx::Error> {
    let mut conn = pool.acquire().await?;
    restore_builtin(&mut conn).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::SqlitePool;

    async fn pool() -> (SqlitePool, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let pool =
            sqlx::SqlitePool::connect(&format!("sqlite://{}/t.db?mode=rwc", dir.path().display()))
                .await
                .unwrap();
        sqlx::query(
            "CREATE TABLE reserved_groups (\
             id INTEGER PRIMARY KEY AUTOINCREMENT,\
             name TEXT NOT NULL UNIQUE COLLATE NOCASE,\
             is_builtin INTEGER NOT NULL DEFAULT 0,\
             created_at INTEGER NOT NULL DEFAULT (CAST(strftime('%s','now') AS INTEGER)))",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "CREATE TABLE reserved_names (\
             name TEXT PRIMARY KEY,\
             group_id INTEGER NOT NULL REFERENCES reserved_groups(id) ON DELETE CASCADE,\
             source TEXT NOT NULL DEFAULT 'custom',\
             reason TEXT NOT NULL DEFAULT '',\
             created_at INTEGER NOT NULL DEFAULT (CAST(strftime('%s','now') AS INTEGER)))",
        )
        .execute(&pool)
        .await
        .unwrap();
        (pool, dir)
    }

    #[tokio::test]
    async fn restore_builtin_idempotent_and_restores_deleted() {
        let (pool, _dir) = pool().await;
        let (g1, n1) = restore_builtin_pool(&pool).await.unwrap();
        assert_eq!(g1, BUILTIN_GROUPS.len() as i64);
        assert_eq!(
            n1,
            BUILTIN_GROUPS.iter().map(|(_, m)| m.len()).sum::<usize>() as i64
        );
        // 幂等重播:零新增
        let (g2, n2) = restore_builtin_pool(&pool).await.unwrap();
        assert_eq!((g2, n2), (0, 0));
        // 删名 + 删组 → restore 重现(组级联删名,组与名双双重现)
        assert!(remove_name(&pool, "test").await.unwrap());
        let (gid,): (i64,) =
            sqlx::query_as("SELECT id FROM reserved_groups WHERE name = '游戏与娱乐平台'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert!(delete_group(&pool, gid).await.unwrap());
        let (g3, n3) = restore_builtin_pool(&pool).await.unwrap();
        assert_eq!(g3, 1);
        assert_eq!(n3, 1 + 23, "被删名 1 + 被删组成员 23");
        assert!(exists(&pool, "TEST").await.unwrap(), "NOCASE 检查");
        assert!(exists(&pool, "steam").await.unwrap());
    }

    #[tokio::test]
    async fn group_crud_and_name_conflict_nocase() {
        let (pool, _dir) = pool().await;
        restore_builtin_pool(&pool).await.unwrap();
        // 自建组 + 加名
        let g = create_group(&pool, "合作伙伴").await.unwrap().unwrap();
        assert!(
            create_group(&pool, "合作伙伴").await.unwrap().is_none(),
            "NOCASE 重名 → None"
        );
        assert!(add_name(&pool, "Partner", g.id, "合作方").await.unwrap());
        // NOCASE 冲突(归一小写)
        assert!(!add_name(&pool, "PARTNER", g.id, "").await.unwrap());
        // 改组名(冲突 → UNIQUE 错误上抛;成功 → 新名)
        let renamed = rename_group(&pool, g.id, "生态伙伴")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(renamed.name, "生态伙伴");
        // 改名撞内置组名 → UNIQUE 冲突
        assert!(rename_group(&pool, g.id, "科技与云品牌").await.is_err());
        // 删组级联删名
        assert!(delete_group(&pool, g.id).await.unwrap());
        assert!(!exists(&pool, "partner").await.unwrap());
        // 逐组 seed:删一个内置名后 seed 该组只补 1 个
        assert!(remove_name(&pool, "demo").await.unwrap());
        let (demo_gid,): (i64,) =
            sqlx::query_as("SELECT id FROM reserved_groups WHERE name = '公共占位与测试'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(seed_group(&pool, demo_gid).await.unwrap(), 1);
        assert_eq!(seed_group(&pool, demo_gid).await.unwrap(), 0, "幂等");
    }
}
