//! THORIUM D9 余额查询集成测试(mock 双端点;AR-01a 路由归口 = axum Router 只在
//! 独立测试文件,禁进 lib.rs 的 #[cfg(test)] 块)。
use hermes_core_drivers::{ChannelCredential, Driver, DriverError};
use hermes_router_driver_deepseek::DeepSeekDriver;

fn cred(base: String, key: &str) -> ChannelCredential {
    ChannelCredential {
        proxy_url: None,
        base_url: base,
        api_key: key.into(),
        user_agent: String::new(),
        vendor_config: serde_json::Value::Null,
        signing: None,
        envelope: None,
        response_envelope: None,
    }
}

#[tokio::test]
async fn query_balance_normalizes_community_grants() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let app = axum::Router::new()
        .route(
            "/dashboard/billing/credit_grants",
            axum::routing::get(|| async {
                axum::Json(serde_json::json!({
                    "object": "list",
                    "data": [{ "total_available": 95.5, "total_used": 0.5 }],
                }))
            }),
        )
        .route(
            "/dashboard/billing/subscription",
            axum::routing::get(|| async {
                axum::Json(serde_json::json!({ "hard_limit_usd": 96.0, "total_usage": 0.5 }))
            }),
        );
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let driver = DeepSeekDriver::new(reqwest::Client::new());
    let bal = driver
        .query_balance(
            &cred(format!("http://{addr}"), "sk-test"),
            &Default::default(),
        )
        .await
        .expect("grants path must normalize");
    assert_eq!(bal.currency, "usd");
    assert_eq!(bal.balance, "95.50");
    assert_eq!(bal.total_used.as_deref(), Some("0.50"));
}

#[tokio::test]
async fn query_balance_without_endpoints_is_unsupported() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, axum::Router::new()).await.unwrap() });
    let driver = DeepSeekDriver::new(reqwest::Client::new());
    let err = driver
        .query_balance(
            &cred(format!("http://{addr}"), "sk-test"),
            &Default::default(),
        )
        .await;
    assert!(matches!(err, Err(DriverError::Unsupported(_))));
}
