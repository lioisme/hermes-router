//! DATA_RETENTION_V1: default TTL sweep removes expired marketing/audit rows
//! and keeps rows inside the window.

#[path = "common/mod.rs"]
mod common;

use hermes_router_gateway::db::retention;

const DAY: i64 = 86_400;

#[tokio::test]
async fn default_ttl_sweep_removes_only_expired_rows() {
    let (pool, _dir) = common::setup_db().await;
    let now = hermes_core_primitives::time::now_epoch();
    sqlx::raw_sql(&format!(
        "INSERT INTO auth_events (user_id, username, event, created_at) VALUES \
             (NULL,'alice','login',{old_auth}), (NULL,'alice','login',{now}); \
         INSERT INTO admin_events (actor_id, method, path, at) VALUES \
             ('a1','POST','/api/v1/admin/x',{old_admin}), ('a1','POST','/api/v1/admin/x',{now}); \
         INSERT INTO debug_captures (request_id, created_at) VALUES \
             ('old-cap',{old_debug}), ('new-cap',{now}); \
         INSERT INTO announcements (uid, title, body, status, created_at, updated_at, expires_at) VALUES \
             ('old-ann','old','body','published',{now},{now},{old_ann}), \
             ('new-ann','new','body','published',{now},{now},{future});",
        old_auth = now - 200 * DAY,
        old_admin = now - 400 * DAY,
        old_debug = now - 10 * DAY,
        old_ann = now - 40 * DAY,
        future = now + DAY,
    ))
    .execute(&pool)
    .await
    .unwrap();

    retention::run(&pool, now).await.unwrap();

    let auth: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM auth_events")
        .fetch_one(&pool)
        .await
        .unwrap();
    let admin: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM admin_events")
        .fetch_one(&pool)
        .await
        .unwrap();
    let debug: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM debug_captures")
        .fetch_one(&pool)
        .await
        .unwrap();
    let announcements: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM announcements")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(auth, 1, "auth_events old row purged, current kept");
    assert_eq!(admin, 1, "admin_events old row purged, current kept");
    assert_eq!(debug, 1, "debug_captures old row purged, current kept");
    assert_eq!(
        announcements, 1,
        "expired announcement released, live one kept"
    );
}
