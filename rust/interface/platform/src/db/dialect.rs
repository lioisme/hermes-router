//! T4 方言助手(纯函数;PostgreSQL Phase 2 的接入点)。
//!
//! 本期不改变任何存量 SQL:这里只提供**可测试的**方言原语,后续迁移逐处替换,
//! 并受 `db_coupling_baseline.json` ratchet 与 `sqlite_boundary.mjs` 门禁约束。

/// 数据库方言。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dialect {
    Sqlite,
    Postgres,
}

impl Dialect {
    /// 第 `n`(1 起)个绑定占位符:SQLite `?`,PostgreSQL `$n`。
    pub fn placeholder(self, n: usize) -> String {
        match self {
            Dialect::Sqlite => "?".to_string(),
            Dialect::Postgres => format!("${n}"),
        }
    }

    /// 「当前 epoch 秒」SQL 表达式。
    pub fn now_epoch_sql(self) -> &'static str {
        match self {
            Dialect::Sqlite => "CAST(strftime('%s','now') AS INTEGER)",
            Dialect::Postgres => "EXTRACT(EPOCH FROM now())::bigint",
        }
    }

    /// 忽略冲突插入(`INSERT OR IGNORE` vs `ON CONFLICT ... DO NOTHING`)。
    pub fn insert_or_ignore_sql(self, table: &str, columns: &[&str], conflict: &[&str]) -> String {
        let cols = columns.join(", ");
        let marks = columns
            .iter()
            .enumerate()
            .map(|(i, _)| self.placeholder(i + 1))
            .collect::<Vec<_>>()
            .join(", ");
        match self {
            Dialect::Sqlite => format!("INSERT OR IGNORE INTO {table} ({cols}) VALUES ({marks})"),
            Dialect::Postgres => format!(
                "INSERT INTO {table} ({cols}) VALUES ({marks}) ON CONFLICT ({}) DO NOTHING",
                conflict.join(", ")
            ),
        }
    }

    /// 更新插入(`ON CONFLICT ... DO UPDATE SET col = excluded.col`;两方言同写法)。
    pub fn upsert_sql(self, table: &str, columns: &[&str], conflict: &[&str]) -> String {
        let cols = columns.join(", ");
        let marks = columns
            .iter()
            .enumerate()
            .map(|(i, _)| self.placeholder(i + 1))
            .collect::<Vec<_>>()
            .join(", ");
        let updates = columns
            .iter()
            .filter(|c| !conflict.contains(c))
            .map(|c| format!("{c} = excluded.{c}"))
            .collect::<Vec<_>>()
            .join(", ");
        let head = match self {
            Dialect::Sqlite => format!("INSERT INTO {table} ({cols}) VALUES ({marks})"),
            Dialect::Postgres => format!("INSERT INTO {table} ({cols}) VALUES ({marks})"),
        };
        let tail = if updates.is_empty() {
            format!("ON CONFLICT ({}) DO NOTHING", conflict.join(", "))
        } else {
            format!(
                "ON CONFLICT ({}) DO UPDATE SET {updates}",
                conflict.join(", ")
            )
        };
        format!("{head} {tail}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholders_follow_dialect() {
        assert_eq!(Dialect::Sqlite.placeholder(1), "?");
        assert_eq!(Dialect::Postgres.placeholder(3), "$3");
    }

    #[test]
    fn now_epoch_expression_is_dialect_specific() {
        assert!(Dialect::Sqlite.now_epoch_sql().contains("strftime"));
        assert!(Dialect::Postgres.now_epoch_sql().contains("EPOCH"));
    }

    #[test]
    fn insert_or_ignore_shape() {
        let sql = Dialect::Sqlite.insert_or_ignore_sql("t", &["a", "b"], &["a"]);
        assert_eq!(sql, "INSERT OR IGNORE INTO t (a, b) VALUES (?, ?)");
        let sql = Dialect::Postgres.insert_or_ignore_sql("t", &["a", "b"], &["a"]);
        assert_eq!(
            sql,
            "INSERT INTO t (a, b) VALUES ($1, $2) ON CONFLICT (a) DO NOTHING"
        );
    }

    #[test]
    fn upsert_updates_non_conflict_columns() {
        let sql = Dialect::Postgres.upsert_sql("t", &["id", "v"], &["id"]);
        assert_eq!(
            sql,
            "INSERT INTO t (id, v) VALUES ($1, $2) ON CONFLICT (id) DO UPDATE SET v = excluded.v"
        );
        let sql = Dialect::Sqlite.upsert_sql("t", &["id"], &["id"]);
        assert_eq!(
            sql,
            "INSERT INTO t (id) VALUES (?) ON CONFLICT (id) DO NOTHING"
        );
    }
}
