mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::{pool_path, setup_db, test_config};
use hermes_router_gateway::{build_app, db::users, AppState};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

async fn req(
    state: &AppState,
    method: &str,
    uri: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(token) = token {
        builder = builder.header("authorization", format!("Bearer {token}"));
    }
    let response = build_app(state.clone())
        .oneshot(
            builder
                .header("content-type", "application/json")
                .body(Body::from(body.map(|v| v.to_string()).unwrap_or_default()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn stats(state: &AppState, admin: &str) -> Value {
    let (status, body) = req(
        state,
        "GET",
        "/api/v1/admin/redeem-codes/stats",
        Some(admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let stats = common::unw(&body, "stats");
    assert_eq!(
        stats["total"].as_i64().unwrap(),
        stats["used"].as_i64().unwrap()
            + stats["unused"].as_i64().unwrap()
            + stats["inactive"].as_i64().unwrap()
    );
    stats
}

#[tokio::test]
async fn admin_stats_are_global_and_deleted_user_cannot_redeem_again() {
    let (pool, dir) = setup_db().await;
    let state = AppState::new(pool.clone(), test_config(&pool_path(&dir)), vec![]);
    let root = users::register_auto(&pool, "root", Some("root@x.com"), "h")
        .await
        .unwrap();
    let alice = users::register_auto(&pool, "alice", Some("alice@x.com"), "h")
        .await
        .unwrap();
    let bob = users::register_auto(&pool, "bob", Some("bob@x.com"), "h")
        .await
        .unwrap();
    let admin = state.platform.jwt.issue_access(&root.id, 0, 900).unwrap();
    let user = state.platform.jwt.issue_access(&alice.id, 0, 900).unwrap();
    let other = state.platform.jwt.issue_access(&bob.id, 0, 900).unwrap();

    assert_eq!(
        stats(&state, &admin).await,
        json!({"total": 0, "used": 0, "unused": 0, "inactive": 0})
    );
    for token in [None, Some(other.as_str())] {
        let (status, _) = req(
            &state,
            "GET",
            "/api/v1/admin/redeem-codes/stats",
            token,
            None,
        )
        .await;
        assert_eq!(
            status,
            if token.is_some() {
                StatusCode::FORBIDDEN
            } else {
                StatusCode::UNAUTHORIZED
            }
        );
    }

    let (status, issued) = req(
        &state,
        "POST",
        "/api/v1/admin/redeem-codes",
        Some(&admin),
        Some(json!({"count": 4, "value": 5})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{issued}");
    let raw = issued["codes"][0].as_str().unwrap();
    let (status, redeemed) = req(
        &state,
        "POST",
        "/api/v1/wallet/redeem",
        Some(&user),
        Some(json!({"code": raw})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{redeemed}");
    assert_eq!(redeemed["value"], 5.0);

    let (_, used) = req(
        &state,
        "GET",
        "/api/v1/admin/redeem-codes?status=used",
        Some(&admin),
        None,
    )
    .await;
    let used_row = &used["redeem_codes"][0];
    assert_eq!(used["total"], 1);
    assert_eq!(used_row["redeemed_by"], alice.id);
    assert_eq!(used_row["redeemed_by_username"], "alice");
    assert_eq!(used_row["is_active"], true);
    let used_id = used_row["id"].as_i64().unwrap();
    let (status, updated) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/redeem-codes/{used_id}"),
        Some(&admin),
        Some(json!({"is_active": false})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    let mut expected = used_row.clone();
    expected["is_active"] = json!(false);
    assert_eq!(common::unw(&updated, "redeem_code"), expected);

    let (_, unused) = req(
        &state,
        "GET",
        "/api/v1/admin/redeem-codes?status=unused&page_size=1",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(unused["total"], 3);
    assert_eq!(unused["redeem_codes"].as_array().unwrap().len(), 1);
    assert!(unused["redeem_codes"][0]["redeemed_by_username"].is_null());
    let inactive_id = unused["redeem_codes"][0]["id"].as_i64().unwrap();
    let (status, _) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/redeem-codes/{inactive_id}"),
        Some(&admin),
        Some(json!({"is_active": false})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        stats(&state, &admin).await,
        json!({"total": 4, "used": 1, "unused": 2, "inactive": 1})
    );

    // UNHEXTRIUM W6：有余额用户禁止物理删除；本用例先清零钱包（核销得 5 USD）
    sqlx::query("UPDATE wallets SET balance_micros = 0 WHERE user_id = ?")
        .bind(&alice.id)
        .execute(&pool)
        .await
        .unwrap();
    let (status, deleted) = req(
        &state,
        "DELETE",
        &format!("/api/v1/admin/users/{}", alice.id),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{deleted}");
    let (redeemed_by, redeemed_at): (Option<String>, Option<i64>) =
        sqlx::query_as("SELECT redeemed_by, redeemed_at FROM wallet_redeem_codes WHERE id = ?")
            .bind(used_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(
        redeemed_by.is_none(),
        "user delete must exercise FK SET NULL"
    );
    assert!(
        redeemed_at.is_some(),
        "redemption fact must survive deletion"
    );

    for (filter, total) in [("used", 1), ("unused", 2), ("inactive", 1)] {
        let (status, list) = req(
            &state,
            "GET",
            &format!("/api/v1/admin/redeem-codes?status={filter}"),
            Some(&admin),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{list}");
        assert_eq!(list["total"], total);
        if filter == "used" {
            let row = &list["redeem_codes"][0];
            assert_eq!(row["status"], "used");
            assert_eq!(row["is_active"], false);
            assert!(row["redeemed_by"].is_null());
            assert!(row["redeemed_by_username"].is_null());
            assert_eq!(row["redeemed_at"], used_row["redeemed_at"]);
        }
    }
    assert_eq!(
        stats(&state, &admin).await,
        json!({"total": 4, "used": 1, "unused": 2, "inactive": 1})
    );
    let (_, wallet_before) = req(&state, "GET", "/api/v1/wallet", Some(&other), None).await;
    // 已核销且停用仍归类 used；重新启用也不能再次入账。
    for active in [false, true] {
        let (status, updated) = req(
            &state,
            "PATCH",
            &format!("/api/v1/admin/redeem-codes/{used_id}"),
            Some(&admin),
            Some(json!({"is_active": active})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{updated}");
        assert_eq!(updated["redeem_code"]["status"], "used");
        assert_eq!(updated["redeem_code"]["is_active"], active);
        assert!(updated["redeem_code"]["redeemed_by_username"].is_null());
        let (status, error) = req(
            &state,
            "POST",
            "/api/v1/wallet/redeem",
            Some(&other),
            Some(json!({"code": raw})),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{error}");
        assert_eq!(error["error"]["code"], "redeem_used");
    }
    let (_, wallet_after) = req(&state, "GET", "/api/v1/wallet", Some(&other), None).await;
    assert_eq!(wallet_after["balance"], wallet_before["balance"]);
    let topups: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM wallet_transactions WHERE user_id = ? AND kind = 'topup'",
    )
    .bind(&bob.id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        topups, 0,
        "repeat claim must not create a wallet transaction"
    );

    let (status, _) = req(
        &state,
        "DELETE",
        &format!("/api/v1/admin/redeem-codes/{used_id}"),
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        stats(&state, &admin).await,
        json!({"total": 3, "used": 0, "unused": 2, "inactive": 1})
    );
}
