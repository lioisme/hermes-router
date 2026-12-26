//! # hermes-router-db — 宿主数据库适配层(T4 数据库抽象基座)
//!
//! 自 `hermes-core-data` 迁出的 **SQLite 执行助手**:动态过滤绑定、count+page
//! 两段式执行器、双轨分页、列名提取。核心 crate 自此只保留方言中立类型
//! ([`Filter`]/[`Bind`]/[`Page`]/[`PagedArgs`]/[`TimeStamp`]),不再出现
//! `Sqlite*` 类型或 `sqlx::sqlite`。
//!
//! ## 分层
//!
//! * `hermes-core-data` — 中立类型与分页窗口数学(零驱动依赖);
//! * 本 crate — SQLite 绑定/执行适配(宿主侧;PostgreSQL Phase 2 的落点);
//! * 业务仓储 — 只拼 SQL 文本、消费 [`Filter`] 与 [`run_paged`];
//! * 方言助手 — `platform::db::dialect`(纯函数,仅供后续迁移)。
//!
//! SQL 文本、绑定顺序与错误形态(`sqlx::Error`)与原实现逐字一致:本次只做
//! 物理位移,零行为变化。`paged_ro` 在当前工作树无消费方,未凭空新增。
//!
//! 详见 `docs/private/audits/DATABASE_ABSTRACTION_V1.md`。

pub mod changes;

pub use hermes_core_data::{
    clamp_page_depth, Bind, Filter, Outcome, Page, PageMeta, PageQuery, PageWindow, PagedArgs,
    TimeStamp, MAX_PAGE_DEPTH,
};

/// SQLite pool alias for host repositories.
pub type Pool = sqlx::Pool<sqlx::Sqlite>;

use sqlx::sqlite::{Sqlite, SqliteArguments, SqliteRow};
use sqlx::{Acquire, Column, FromRow, Row};

/// sqlx 三种查询包装器(Query/QueryAs/QueryScalar)的统一绑定口:
/// 各自持有固有 `bind` 返回 Self,泛型收敛需此 trait(避免 Deref 后类型塌缩)。
pub trait BindOne<'q>: Sized {
    fn bind_one(self, b: Bind) -> Self;
}

macro_rules! bind_one_match {
    ($self:expr, $b:expr) => {
        match $b {
            Bind::I64(v) => $self.bind(v),
            Bind::F64(v) => $self.bind(v),
            Bind::Text(v) => $self.bind(v),
        }
    };
}

impl<'q> BindOne<'q> for sqlx::query::Query<'q, Sqlite, SqliteArguments<'q>> {
    fn bind_one(self, b: Bind) -> Self {
        bind_one_match!(self, b)
    }
}

impl<'q, O: Send + Unpin> BindOne<'q> for sqlx::query::QueryAs<'q, Sqlite, O, SqliteArguments<'q>> {
    fn bind_one(self, b: Bind) -> Self {
        bind_one_match!(self, b)
    }
}

impl<'q, O: Send + Unpin> BindOne<'q>
    for sqlx::query::QueryScalar<'q, Sqlite, O, SqliteArguments<'q>>
{
    fn bind_one(self, b: Bind) -> Self {
        bind_one_match!(self, b)
    }
}

/// count + page 两段式统一执行器:同连接先 COUNT 后截窗查询,行映射交给
/// 调用方类型(`T: FromRow`,元组与结构体皆可)。
///
/// `A: Acquire` 同时接受 `&SqlitePool` 与 `&mut Transaction<Sqlite>`
/// (事务内分页零内联旁路的根因解法)。
pub async fn run_paged<'a, 'e, A, T>(conn: A, args: PagedArgs<'_>) -> sqlx::Result<Page<T>>
where
    A: Acquire<'a, Database = Sqlite>,
    T: for<'r> FromRow<'r, SqliteRow> + Send + Unpin,
{
    let mut c = conn.acquire().await?;
    run_paged_tx(&mut c, args).await
}

/// 明确连接类型避免 `Acquire` 高阶生命周期在 Axum `Send` 边界失配。
pub async fn run_paged_tx<T>(
    c: &mut sqlx::SqliteConnection,
    args: PagedArgs<'_>,
) -> sqlx::Result<Page<T>>
where
    T: for<'r> FromRow<'r, SqliteRow> + Send + Unpin,
{
    let total: i64 = {
        let mut q = sqlx::query_scalar::<_, i64>(args.count_sql);
        for b in args.filter.binds() {
            q = q.bind_one(b.clone());
        }
        q.fetch_one(&mut *c).await?
    };
    let list_sql = format!("{} LIMIT ? OFFSET ?", args.list_sql.trim_end());
    let mut q = sqlx::query_as::<_, T>(&list_sql);
    for b in args.filter.binds() {
        q = q.bind_one(b.clone());
    }
    let items = q
        .bind(args.window.limit)
        .bind(args.window.offset)
        .fetch_all(&mut *c)
        .await?;
    let (page, page_size) = (
        (args.window.offset / args.window.limit.max(1)).max(0) as u64 + 1,
        args.window.limit as u64,
    );
    Ok(Page {
        items,
        meta: PageMeta::of(total, page, page_size),
    })
}

/// 非分页场景的绑定辅助:把 [`Filter`] 收集的参数依序绑到任意执行语句上。
pub fn bind_filter<'q, Q: BindOne<'q>>(mut q: Q, filter: &Filter) -> Q {
    for b in filter.binds() {
        q = q.bind_one(b.clone());
    }
    q
}

/// **双轨分页**:total 与 list 由不同谓词/不同表派生时的统一执行器。
///
/// 背景(APOGEE_V1 D2.2「一切聚合读 rollup」+ 不变量 V5):明细行数在
/// 百万行级区间下由明细扫描得数需 ~75ms,而 `SUM(rollup.calls)` 因 V5
/// 恒等(<1ms)给出同一答案 —— 但 `list` 必须仍读明细(行级第一性数据),
/// 两轨谓词也不相同(rollup 侧归因空值以 `''`/`0` 哨兵落位)。
/// [`run_paged`] 假定两段共用一个 [`Filter`],此处显式接受**两个**谓词。
///
/// `list_sql` 以 ORDER BY 结尾(LIMIT/OFFSET 由本函数追加并绑定)。
pub async fn run_paged_split<'a, 'e, A, T>(
    conn: A,
    count_sql: &str,
    count_filter: &Filter,
    list_sql: &str,
    list_filter: &Filter,
    window: PageWindow,
) -> sqlx::Result<Page<T>>
where
    A: Acquire<'a, Database = Sqlite>,
    T: for<'r> FromRow<'r, SqliteRow> + Send + Unpin,
{
    let mut c = conn.acquire().await?;
    let total: i64 = bind_filter(sqlx::query_scalar::<_, i64>(count_sql), count_filter)
        .fetch_one(&mut *c)
        .await?;
    let list_sql = format!("{} LIMIT ? OFFSET ?", list_sql.trim_end());
    let items = bind_filter(sqlx::query_as::<_, T>(&list_sql), list_filter)
        .bind(window.limit)
        .bind(window.offset)
        .fetch_all(&mut *c)
        .await?;
    let (page, page_size) = (
        (window.offset / window.limit.max(1)).max(0) as u64 + 1,
        window.limit as u64,
    );
    Ok(Page {
        items,
        meta: PageMeta::of(total, page, page_size),
    })
}

/// 连接列名提取(migration/形状断言等测试基建复用;生产路径不依赖)。
pub fn column_names(row: &SqliteRow) -> Vec<String> {
    row.columns().iter().map(|c| c.name().to_string()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::sqlite::SqlitePoolOptions;

    async fn pool() -> (sqlx::SqlitePool, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("router-db.db");
        let p = SqlitePoolOptions::new()
            .max_connections(2)
            .connect_with(
                sqlx::sqlite::SqliteConnectOptions::new()
                    .filename(&path)
                    .create_if_missing(true),
            )
            .await
            .unwrap();
        sqlx::query(
            "CREATE TABLE t (id INTEGER PRIMARY KEY, name TEXT NOT NULL, score INTEGER NOT NULL)",
        )
        .execute(&p)
        .await
        .unwrap();
        for i in 0..37 {
            sqlx::query("INSERT INTO t (name, score) VALUES (?, ?)")
                .bind(format!("row{i:02}"))
                .bind(i)
                .execute(&p)
                .await
                .unwrap();
        }
        (p, dir)
    }

    #[tokio::test]
    async fn run_paged_count_window_and_binds() {
        let (p, _dir) = pool().await;
        let mut f = Filter::new();
        f.cond("score >= ?", Some(Bind::I64(10)));
        let page: Page<(i64, String, i64)> = run_paged(
            &p,
            PagedArgs {
                count_sql: &format!("SELECT COUNT(*) FROM t{}", f.where_sql()),
                list_sql: &format!(
                    "SELECT id, name, score FROM t{} ORDER BY name COLLATE NOCASE, id",
                    f.where_sql()
                ),
                filter: &f,
                window: PageQuery {
                    page: Some(2),
                    page_size: Some(10),
                }
                .window(),
            },
        )
        .await
        .unwrap();
        // score ∈ 10..=36 共 27 行;第 2 页 = row20..row29
        assert_eq!(page.meta.total, 27);
        assert_eq!(page.meta.page, 2);
        assert_eq!(page.meta.page_size, 10);
        assert_eq!(page.items.len(), 10);
        assert_eq!(page.items[0].1, "row20");
        assert_eq!(page.items[9].1, "row29");
    }

    #[tokio::test]
    async fn run_paged_without_filter() {
        let (p, _dir) = pool().await;
        let f = Filter::new();
        let page: Page<(i64,)> = run_paged(
            &p,
            PagedArgs {
                count_sql: "SELECT COUNT(*) FROM t",
                list_sql: "SELECT id FROM t ORDER BY id",
                filter: &f,
                window: PageQuery::default().window(),
            },
        )
        .await
        .unwrap();
        assert_eq!(page.meta.total, 37);
        assert_eq!(page.items.len(), 20);
    }

    #[tokio::test]
    async fn transaction_paging_future_is_send() {
        fn require_send<T: Send>(future: T) -> T {
            future
        }
        let (p, _dir) = pool().await;
        let mut tx = p.begin().await.unwrap();
        let filter = Filter::new();
        let page: Page<(i64,)> = require_send(run_paged_tx(
            &mut tx,
            PagedArgs {
                count_sql: "SELECT COUNT(*) FROM t",
                list_sql: "SELECT id FROM t ORDER BY id",
                filter: &filter,
                window: PageWindow {
                    limit: 5,
                    offset: 0,
                },
            },
        ))
        .await
        .unwrap();
        assert_eq!(page.meta.total, 37);
        assert_eq!(page.items.len(), 5);
        tx.rollback().await.unwrap();
    }

    #[tokio::test]
    async fn run_paged_in_transaction() {
        let (p, _dir) = pool().await;
        let mut tx = p.begin().await.unwrap();
        let f = Filter::new();
        let page: Page<(i64,)> = run_paged(
            &mut tx,
            PagedArgs {
                count_sql: "SELECT COUNT(*) FROM t",
                list_sql: "SELECT id FROM t ORDER BY id",
                filter: &f,
                window: PageQuery {
                    page: Some(1),
                    page_size: Some(5),
                }
                .window(),
            },
        )
        .await
        .unwrap();
        assert_eq!(page.items.len(), 5);
        tx.rollback().await.unwrap();
    }

    /// APOGEE_V1 D2.2:双轨分页 —— total 谓词与 list 谓词可不同源
    /// (total 走预聚合 `''`/`0` 哨兵表,list 走明细真实值)。
    #[tokio::test]
    async fn run_paged_split_uses_independent_filters() {
        let (p, _dir) = pool().await;
        // 哨兵表:模拟 rollup(归因空值以 0 落位),只存「每 score 桶的行数」
        sqlx::query("CREATE TABLE agg (score INTEGER PRIMARY KEY, calls INTEGER NOT NULL)")
            .execute(&p)
            .await
            .unwrap();
        sqlx::query("INSERT INTO agg (score, calls) SELECT score, COUNT(*) FROM t GROUP BY score")
            .execute(&p)
            .await
            .unwrap();

        let mut count_filter = Filter::new();
        count_filter.cond("a.score >= ?", Some(Bind::I64(0)));
        let mut list_filter = Filter::new();
        list_filter.cond("t.score >= ?", Some(Bind::I64(0)));

        let page: Page<(i64, String, i64)> = run_paged_split(
            &p,
            &format!(
                "SELECT COALESCE(SUM(a.calls), 0) FROM agg a{}",
                count_filter.where_sql()
            ),
            &count_filter,
            &format!(
                "SELECT id, name, score FROM t{} ORDER BY name COLLATE NOCASE, id",
                list_filter.where_sql()
            ),
            &list_filter,
            PageQuery {
                page: Some(1),
                page_size: Some(7),
            }
            .window(),
        )
        .await
        .unwrap();
        // 两轨同源:total 由聚合表求和(37 个 score 桶各 1 行),列表由明细
        // 截窗 —— 二者语义一致(此处故意的不同谓词别名即双轨分离的证据)
        assert_eq!(page.meta.total, 37);
        assert_eq!(page.meta.page, 1);
        assert_eq!(page.items.len(), 7);
        assert_eq!(page.items[0].1, "row00");
        assert_eq!(page.items[6].1, "row06");
    }
}
