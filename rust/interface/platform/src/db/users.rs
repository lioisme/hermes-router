//! users 仓储(RECTIFY_V3 D7/P6):领域实现迁至 `hermes-router-account::store`,
//! 本模块为兼容 re-export(网关内部调用点渐进收敛,类型面 user_id: String)。

pub use hermes_router_account::store::{
    bump_token_version, count, delete_user, delete_user_tx, email_domain_counts, find_by_email,
    find_by_id, find_by_username, ids_by_username_pattern, list, list_auth_events, new_user_id,
    now_ts, record_auth_event, register, register_auto, register_ip, set_active, set_password,
    set_tester, touch_login_snapshot, unbind_email, update_profile, usernames_for_ids,
    AuthEventRow, SqlTextFilter, UserPublic, UserRow,
};

/// 管理端用户列表排序(业主令⑮):闭集由 handler 校验后落到此处。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserListSort {
    UsernameAsc,
    UsernameDesc,
    BalanceAsc,
    BalanceDesc,
}

/// 管理端用户列表排序分页(业主令⑮)。
///
/// 余额在 commerce 域 `wallets`,identity store 不跨域 JOIN —— 故排序查询落
/// 本层;过滤谓词复用 account store 的 `list_filter`,两路径零语义漂移。
/// 余额排序 tie-break = `username COLLATE NOCASE, id`(恒升序,余额相同按名)。
pub async fn list_ordered(
    pool: &sqlx::SqlitePool,
    window: hermes_core_data::PageWindow,
    q: Option<&str>,
    oauth_provider: Option<&str>,
    status: Option<&str>,
    email_domain_filter: Option<&SqlTextFilter>,
    sort: UserListSort,
) -> Result<(Vec<UserRow>, i64), sqlx::Error> {
    let f =
        hermes_router_account::store::list_filter(q, oauth_provider, status, email_domain_filter);
    let dir = match sort {
        UserListSort::UsernameDesc | UserListSort::BalanceDesc => "DESC",
        UserListSort::UsernameAsc | UserListSort::BalanceAsc => "ASC",
    };
    let (from, order_by) = match sort {
        UserListSort::BalanceAsc | UserListSort::BalanceDesc => (
            "users LEFT JOIN wallets w ON w.user_id = users.id",
            format!(
                "ORDER BY COALESCE(w.balance_micros, 0) {dir}, \
                 users.username COLLATE NOCASE ASC, users.id ASC"
            ),
        ),
        UserListSort::UsernameAsc | UserListSort::UsernameDesc => (
            "users",
            format!("ORDER BY users.username COLLATE NOCASE {dir}, users.id {dir}"),
        ),
    };
    let page = hermes_core_data::run_paged(
        pool,
        hermes_core_data::PagedArgs {
            count_sql: &format!("SELECT COUNT(*) FROM users{}", f.where_sql()),
            list_sql: &format!("SELECT users.* FROM {from}{} {order_by}", f.where_sql()),
            filter: &f,
            window,
        },
    )
    .await?;
    Ok((page.items, page.meta.total))
}
