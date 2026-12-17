//! MEITNERIUM_V1 D2(WO-106 令② TG03/M9/M10/M11)真实 IP 治理集成测试:
//! 全部经**真实 login 流**(auth_events 落库)取证,覆盖
//!   ① D2 追加改判 best-available:受信代理且无可用转发头 ⇒ 记对端地址;
//!   ② M10 CDN 单值头:CF-Connecting-IP 仅受信采纳;
//!   ③ M11 `::ffff:` 规范化:受信判定与落库双侧;
//!   ④ 直连不受信伪造 XFF 忽略 + 私网直连 = 真实记录(治理语义锚)。
//! 执行面键(节流)回退逻辑已由 `http-auth::client_ip` 单测钉住。

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::{build_app, AppState};
use hermes_router_platform::config::Config;
use http_body_util::BodyExt;
use serde_json::json;
use tower::ServiceExt;

/// 受信 127.0.0.0/8 的应用状态(其余对端不受信)。
async fn trusted_state(pool: sqlx::SqlitePool, cfg: Config) -> AppState {
    let mut cfg = cfg;
    cfg.trusted_proxies = vec!["127.0.0.0/8".into()];
    build_state(pool, cfg, String::new()).await
}

/// 错密码登录一次(触发 `login_failed` auth_event),回读最新事件 ip 落库值。
async fn login_ip(
    state: &AppState,
    username: &str,
    peer: &str,
    headers: &[(&str, &str)],
) -> String {
    let pool = &state.platform.pool;
    let mut b = Request::builder()
        .method("POST")
        .uri("/api/v1/auth/login")
        .header("content-type", "application/json");
    for (k, v) in headers {
        b = b.header(*k, *v);
    }
    // IPv6 对端需方括号宿主形态(`[::ffff:127.0.0.1]:40000`)
    let host = if peer.contains(':') {
        format!("[{peer}]")
    } else {
        peer.to_string()
    };
    let addr: std::net::SocketAddr = format!("{host}:40000").parse().unwrap();
    b = b.extension(axum::extract::ConnectInfo(addr));
    let resp = build_app(state.clone())
        .oneshot(
            b.body(Body::from(
                json!({ "username": username, "password": "wrong-pass-xyz" }).to_string(),
            ))
            .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let _ = serde_json::from_slice::<serde_json::Value>(&bytes);
    let (ip,): (String,) = sqlx::query_as("SELECT ip FROM auth_events ORDER BY id DESC LIMIT 1")
        .fetch_one(pool)
        .await
        .unwrap();
    ip
}

#[tokio::test]
async fn meitnerium_best_available_recording() {
    let (pool, _dir) = setup_db().await;
    let state = trusted_state(pool.clone(), test_config(&pool_path(&_dir))).await;
    // D9 改判:对端受信(127.0.0.1)但无转发头 ⇒ 记对端地址(best-available;
    // unknown 语义废除 —— 代理/网关地址的归因价值恒高于 unknown)
    assert_eq!(login_ip(&state, "mu1", "127.0.0.1", &[]).await, "127.0.0.1");
    // 对端受信 + 可解析 XFF ⇒ 真实客户端
    assert_eq!(
        login_ip(
            &state,
            "mu2",
            "127.0.0.1",
            &[("x-forwarded-for", "198.51.100.23")]
        )
        .await,
        "198.51.100.23"
    );
    // 对端受信 + 头全无效 ⇒ 兜底对端(解析失败 ≠ 直连豁免)
    assert_eq!(
        login_ip(
            &state,
            "mu3",
            "127.0.0.1",
            &[("x-forwarded-for", "not-an-ip")]
        )
        .await,
        "127.0.0.1"
    );
}

#[tokio::test]
async fn meitnerium_cf_header_adopted_only_when_trusted() {
    let (pool, _dir) = setup_db().await;
    let state = trusted_state(pool.clone(), test_config(&pool_path(&_dir))).await;
    // M10:CF-Connecting-IP 受信采纳
    assert_eq!(
        login_ip(
            &state,
            "mc1",
            "127.0.0.1",
            &[("cf-connecting-ip", "198.51.100.77")]
        )
        .await,
        "198.51.100.77"
    );
    // M10:True-Client-IP 次优(CF 缺位时生效)
    assert_eq!(
        login_ip(
            &state,
            "mc2",
            "127.0.0.1",
            &[("true-client-ip", "198.51.100.88")]
        )
        .await,
        "198.51.100.88"
    );
    // 直连不受信:CDN 头一律忽略(可伪造),恒取对端
    assert_eq!(
        login_ip(
            &state,
            "mc3",
            "203.0.113.9",
            &[("cf-connecting-ip", "198.51.100.77")]
        )
        .await,
        "203.0.113.9"
    );
}

#[tokio::test]
async fn meitnerium_mapped_v6_canonicalized_end_to_end() {
    let (pool, _dir) = setup_db().await;
    let state = trusted_state(pool.clone(), test_config(&pool_path(&_dir))).await;
    // M11:`::ffff:127.0.0.1` 对端规范化后命中受信 127.0.0.1 ⇒ 进转发头链
    assert_eq!(
        login_ip(
            &state,
            "mv1",
            "::ffff:127.0.0.1",
            &[("x-forwarded-for", "198.51.100.55")]
        )
        .await,
        "198.51.100.55"
    );
    // M11:不受信 mapped 对端落库 = 规范化 v4(禁 ::ffff: 前缀入库)
    assert_eq!(
        login_ip(&state, "mv2", "::ffff:203.0.113.9", &[]).await,
        "203.0.113.9"
    );
}

#[tokio::test]
async fn meitnerium_forged_xff_ignored_and_private_direct_is_real() {
    let (pool, _dir) = setup_db().await;
    let state = trusted_state(pool.clone(), test_config(&pool_path(&_dir))).await;
    // 直连不受信:伪造 XFF 链无效果
    assert_eq!(
        login_ip(
            &state,
            "mf1",
            "203.0.113.66",
            &[("x-forwarded-for", "1.1.1.1, 10.0.0.9")]
        )
        .await,
        "203.0.113.66"
    );
    // M9 语义锚:私网直连(不经代理)= 真实 TCP 对端,照实记录(非 unknown)
    assert_eq!(login_ip(&state, "mf2", "10.50.1.2", &[]).await, "10.50.1.2");
}
