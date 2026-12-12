//! ZIRCONIUM_V1 D1/D2 契约:客户端身份归一目录(`client_key`)+ 开放调用分布
//! 分析(`/v1/analytics/*`)。
//!
//! 与单测的分工:`shared::client` 单测锁**目录本体**(闭集自洽 + 黄金 UA);
//! 此处锁**契约** —— 真实库 + 真实写路径上的归一落账、分组键反转、管理端回填、
//! 公开面的围栏(总闸 / 维度闭集 / PII 零外泄)。

use hermes_router_usage_sqlite::UsageSpecExec;
mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_core_data::epoch::{Outcome, TimeStamp};
use hermes_core_data::Outcome as _OutcomeAlias;
use hermes_router_gateway::usage::SqliteAttributionExistence;
use hermes_router_gateway::{build_app, db, AppState};
use hermes_router_usage_sqlite::call_logs;
use hermes_router_usage_sqlite::call_logs::RecordType;
use hermes_router_usage_sqlite::spec as usage_spec;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use sqlx::SqlitePool;

/// WO-150 T4:厂商识别注册表 = 进程内全局单例 ⇒ 依赖它的四个用例(d15 合并
/// 恒等 / d15 厂商键 / d16 模型维投影 / d17 份额桶)以互斥锁串行化,消除
/// 并行 reload 的快照竞态(实测:d15 的名称断言被 d17 的规则窗口撞翻)。
static VENDOR_REGISTRY_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// 组合根探活适配器(BOHRIUM D9 步骤③):测试走真实写路径与真实探活。
fn gateway_usage_existence() -> SqliteAttributionExistence {
    SqliteAttributionExistence
}
use tower::ServiceExt;

// 抑制未用别名(Outcome 经 hermes_core_data 引入;alias 行仅证明同型)。
#[allow(unused_imports)]
use _OutcomeAlias as _;

// ─── 夹具 ───────────────────────────────────────────────────────────────────

fn base_ts() -> TimeStamp {
    TimeStamp(
        chrono::DateTime::parse_from_rfc3339("2026-03-05T00:00:00Z")
            .unwrap()
            .timestamp(),
    )
}

struct Fixture {
    pool: SqlitePool,
    state: AppState,
    user_a: String,
    user_b: String,
    #[allow(dead_code)] // 归因锚点;断言经分组行出参消费
    vm: i64,
    /// MOLYBDENUM_V1 D15:series 追加种行所需的归因锚(与夹具同渠道/同物理模型)
    channel_id: i64,
    physical_model_id: i64,
}

/// 两用户 × 三种 UA 形态的成功调用(经**真实写路径** `insert_once` 落账;
/// rollup 触发器同事务维护 = 报表轨可见)。
async fn seed_fixture() -> (Fixture, tempfile::TempDir) {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into());
    let seed = seed_full(&pool, "http://127.0.0.1:1", "priority_weight", 1).await;
    let user_b = db::users::register_auto(&pool, "bob", None, "hash")
        .await
        .unwrap();

    let rows = [
        // (request_id, user_id, ua, cost_micros)
        ("z-1", seed.user_id.clone(), "ZCode/1.4.2", 1_000),
        ("z-2", seed.user_id.clone(), "ZCode/2.0.0", 2_000),
        ("cc-1", user_b.id.clone(), "claude-cli/1.0.60", 4_000),
        ("xx-1", user_b.id.clone(), "MySecretAgent/9.9", 8_000),
    ];
    for (rid, uid, ua, cost) in rows {
        let log = call_logs::CallLog {
            request_id: rid.into(),
            record_type: RecordType::Consumption,
            credential_ownership: hermes_router_usage_sqlite::CredentialOwnership::Other,
            attempt_no: Some(0),
            settlement_ref: None,
            started_at_source: "captured".into(),
            user_id: uid,
            caller_user_id: None,
            caller_api_key_id: None,
            api_key_id: None,
            virtual_model_id: Some(seed.virtual_model_id),
            physical_model_id: Some(seed.physical_model_ids[0]),
            channel_id: Some(seed.channel_id),
            credential_id: None,
            prompt_tokens: 100,
            completion_tokens: 10,
            total_tokens: 110,
            cached_tokens: 0,
            cache_write_tokens: 0,
            cache_write_1h_tokens: 0,
            reasoning_tokens: 0,
            list_micros: cost,
            multiplier_ppm: 1_000_000,
            quote_micros: cost,
            payer_kind: "none".into(),
            payee_kind: "none".into(),
            settlement_status: "zero_value".into(),
            price_version_id: None,
            billing_mode: "per_token".into(),
            rate_input_micros: Some(0),
            rate_output_micros: Some(0),
            rate_cache_read_micros: Some(0),
            rate_cache_write_micros: Some(0),
            conversion_json: None,
            latency_ms: Some(5),
            ttft_ms: None,
            duration_ms: Some(7),
            usage_estimated: 0,
            status: Outcome::SUCCESS,
            error_message: None,
            started_at: 0,
            error_code: None,
            error_source: None,
            upstream_status: None,
            http_status: Some(200),
            client_ip: "10.0.0.1".into(),
            user_agent: ua.into(),
            upstream_request_id: None,
            request_path: "/v1/chat/completions".into(),
            stream: Some(0),
            reasoning_effort: None,
            upstream_detail: None,
            upstream_bytes: 0,
            downstream_bytes: 0,
            created_at: base_ts(),
        };
        call_logs::insert_once(&pool, &gateway_usage_existence(), &log)
            .await
            .unwrap();
    }

    let f = Fixture {
        pool,
        state,
        user_a: seed.user_id,
        user_b: user_b.id,
        vm: seed.virtual_model_id,
        channel_id: seed.channel_id,
        physical_model_id: seed.physical_model_ids[0],
    };
    (f, dir)
}

// ─── HTTP 辅助 ──────────────────────────────────────────────────────────────

async fn get_json(state: &AppState, uri: &str, token: Option<&str>) -> (StatusCode, Value) {
    let mut builder = Request::builder().uri(uri);
    if let Some(t) = token {
        for (k, v) in bearer(t) {
            builder = builder.header(k.unwrap(), v);
        }
    }
    let resp = build_app(state.clone())
        .oneshot(builder.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn post_json(state: &AppState, uri: &str, token: &str) -> (StatusCode, Value) {
    let mut builder = Request::builder().method("POST").uri(uri);
    for (k, v) in bearer(token) {
        builder = builder.header(k.unwrap(), v);
    }
    let resp = build_app(state.clone())
        .oneshot(builder.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn put_json(state: &AppState, uri: &str, token: &str, body: Value) -> (StatusCode, Value) {
    let mut builder = Request::builder()
        .method("PATCH")
        .uri(uri)
        .header("content-type", "application/json");
    for (k, v) in bearer(token) {
        builder = builder.header(k.unwrap(), v);
    }
    let resp = build_app(state.clone())
        .oneshot(builder.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

// ─── D1:客户端统计键 = 识别条目键 + 名称壳投影(WO-152 令① 改判)────────────

/// WO-152 令①(业主 2026-11-26):客户端统计键 = **识别管理条目键** ——
/// ZCode 两个版本串合并为 zai(一规则表达多 UA),claude-cli → claudecode,
/// 未收录的 UA 统一归 `other`(入「其它」,不占前五);名称 = 规则展示名(壳)。
#[tokio::test]
async fn d1_client_stats_group_by_identity_key() {
    let (f, _dir) = seed_fixture().await;
    // 事实列 = user_agent 原串(逐行保真,不被归组改写)
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT request_id, user_agent FROM call_logs ORDER BY request_id")
            .fetch_all(&f.pool)
            .await
            .unwrap();
    let by_id: std::collections::HashMap<String, String> = rows.into_iter().collect();
    assert_eq!(by_id["z-1"], "ZCode/1.4.2");
    assert_eq!(by_id["z-2"], "ZCode/2.0.0");
    assert_eq!(by_id["cc-1"], "claude-cli/1.0.60");
    assert_eq!(by_id["xx-1"], "MySecretAgent/9.9");

    // 分组:组键 = 识别条目键;同名壳 = 规则 display_name;未命中 → other
    let spec = usage_spec::UsageSpec::for_public(None, 0);
    let groups = spec
        .grouped(&f.pool, usage_spec::GroupDim::Client)
        .await
        .unwrap();
    assert_eq!(groups.len(), 3, "条目粒度:zai / claudecode / other");
    let calls: std::collections::HashMap<&str, i64> = groups
        .iter()
        .map(|g| (g.name.as_deref().unwrap_or(""), g.calls))
        .collect();
    let zai = hermes_router_usage_sqlite::client_registry::name_of("zai")
        .expect("zai 规则在位")
        .display_name;
    let cc = hermes_router_usage_sqlite::client_registry::name_of("claudecode")
        .expect("claudecode 规则在位")
        .display_name;
    assert_eq!(
        calls.get(zai.as_str()),
        Some(&2),
        "两 UA 版本合并: {calls:?}"
    );
    assert_eq!(calls.get(cc.as_str()), Some(&1), "claude-cli 归 claudecode");
    assert_eq!(
        calls.get("other"),
        Some(&1),
        "未收录 UA 归「其它」: {calls:?}"
    );
    let names: Vec<&str> = groups.iter().filter_map(|g| g.name.as_deref()).collect();
    assert!(
        !names.iter().any(|n| n.contains("ZCode/")),
        "榜面不得再出现 UA 原串: {names:?}"
    );
    assert_eq!(groups.iter().map(|g| g.calls).sum::<i64>(), 4);
}

#[tokio::test]
async fn retired_backfill_endpoint_cannot_rewrite_history() {
    let (f, _dir) = seed_fixture().await;
    let token = f
        .state
        .platform
        .jwt
        .issue_access(&f.user_b, 0, 900)
        .unwrap();
    let (status, _) = post_json(&f.state, "/api/v1/admin/usage/backfill-client-keys", &token).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

// ─── MOLYBDENUM_V1 D15 → TECHNETIUM_V1:系列(分组 × 日/周/月;公开面 + 厂商维)──

/// 追加种行(与夹具同归因锚;`off` = 相对 base_ts 的秒偏移)。
async fn seed_extra(f: &Fixture, rows: &[(&str, i64, &str)]) {
    for (rid, off, ua) in rows {
        let log = call_logs::CallLog {
            request_id: (*rid).into(),
            record_type: RecordType::Consumption,
            credential_ownership: hermes_router_usage_sqlite::CredentialOwnership::Other,
            attempt_no: Some(0),
            settlement_ref: None,
            started_at_source: "captured".into(),
            user_id: f.user_a.clone(),
            caller_user_id: None,
            caller_api_key_id: None,
            api_key_id: None,
            virtual_model_id: Some(f.vm),
            physical_model_id: Some(f.physical_model_id),
            channel_id: Some(f.channel_id),
            credential_id: None,
            prompt_tokens: 10,
            completion_tokens: 1,
            total_tokens: 11,
            cached_tokens: 0,
            cache_write_tokens: 0,
            cache_write_1h_tokens: 0,
            reasoning_tokens: 0,
            list_micros: 100,
            multiplier_ppm: 1_000_000,
            quote_micros: 100,
            payer_kind: "none".into(),
            payee_kind: "none".into(),
            settlement_status: "zero_value".into(),
            price_version_id: None,
            billing_mode: "per_token".into(),
            rate_input_micros: Some(0),
            rate_output_micros: Some(0),
            rate_cache_read_micros: Some(0),
            rate_cache_write_micros: Some(0),
            conversion_json: None,
            latency_ms: None,
            ttft_ms: None,
            duration_ms: None,
            usage_estimated: 0,
            status: Outcome::SUCCESS,
            error_message: None,
            started_at: 0,
            error_code: None,
            error_source: None,
            upstream_status: None,
            http_status: Some(200),
            client_ip: "10.0.0.2".into(),
            user_agent: (*ua).into(),
            upstream_request_id: None,
            request_path: "/v1/chat/completions".into(),
            stream: None,
            reasoning_effort: None,
            upstream_detail: None,
            upstream_bytes: 0,
            downstream_bytes: 0,
            created_at: TimeStamp(base_ts().0 + off),
        };
        call_logs::insert_once(&f.pool, &gateway_usage_existence(), &log)
            .await
            .unwrap();
    }
}

// ─── D2/TK:公开排行榜面(围栏 + PII 零外泄 + 三维并出 + 两级占比)──────────

/// EINSTEINIUM_V1 D4:出厂开(令④);运营急停关闸后无 JWT 禁入
/// (分析面匿名闸 = `rankings_public`;API 密钥同拒口径)。
#[tokio::test]
async fn d2_requires_jwt() {
    let (f, _dir) = seed_fixture().await;
    // 出厂开:匿名 200
    let (status, _) = get_json(&f.state, "/api/v1/analytics/rankings", None).await;
    assert_eq!(status, StatusCode::OK);

    sqlx::query("UPDATE users SET is_admin = 1, admin_role = 'super_admin' WHERE id = ?")
        .bind(&f.user_a)
        .execute(&f.pool)
        .await
        .unwrap();
    let admin = f
        .state
        .platform
        .jwt
        .issue_access(&f.user_a, 0, 900)
        .unwrap();
    let (status, _) = put_json(
        &f.state,
        "/api/v1/admin/settings",
        &admin,
        json!({ "rankings_public": false }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = get_json(&f.state, "/api/v1/analytics/rankings", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    // 恢复出厂开(不污染同文件后续用例)
    let (status, _) = put_json(
        &f.state,
        "/api/v1/admin/settings",
        &admin,
        json!({ "rankings_public": true }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

/// 三维一次并出(ADR-TK4):跨用户合计、名次 = calls 降序、`rank_by` 自述、
/// 两级占比恒 0..1 且 Σ ≡ 1;出参零 PII 零经营信息(键集与整串双闸)。
#[tokio::test]
async fn d2_rankings_three_boards_share_and_pii_free() {
    let (f, _dir) = seed_fixture().await;
    let base = base_ts().0;
    let token = f
        .state
        .platform
        .jwt
        .issue_access(&f.user_a, 0, 900)
        .unwrap();
    let (status, body) = get_json(
        &f.state,
        &format!(
            "/api/v1/analytics/rankings?from={}&to={}",
            base - 86_400,
            base + 86_400
        ),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["object"], "list");
    assert_eq!(body["rank_by"], "calls", "名次口径必须自述(ADR-TK3)");
    assert_eq!(body["top"], 5, "榜长 = 服务端常量回显(V223)");

    let boards = body["boards"].as_array().unwrap();
    let dims: Vec<&str> = boards.iter().map(|b| b["dim"].as_str().unwrap()).collect();
    // YTTRIUM_V1 D2:厂商维重锚为模型厂商(model_vendor;业主令⑧「模型厂商 ≠ 提供商」)
    assert_eq!(
        dims,
        ["model", "model_vendor", "client"],
        "业主点名三维并出"
    );

    // 模型榜:单模型 4 次 ⇒ share = 1.0;桶内 bucket_share = 1.0
    let model = &boards[0];
    let rank = model["rank"].as_array().unwrap();
    assert_eq!(rank.len(), 1);
    assert_eq!(rank[0]["calls"], 4);
    assert_eq!(rank[0]["total_tokens"], 440);
    assert!((rank[0]["share"].as_f64().unwrap() - 1.0).abs() < 1e-9);
    let rest = &model["rest"];
    assert_eq!(rest["calls"], 0);
    assert!((rest["share"].as_f64().unwrap() - 0.0).abs() < 1e-9);
    // XENON_V1 D3/V252:榜级**区间全量**直出(业主第四十次后令⑨「模型榜右上角
    // 展示总 Token 用量」)—— 单模型盘面下全量 ≡ 榜行合计,且恒等于 rest + top
    assert_eq!(model["total_calls"], 4, "榜级 total_calls = 区间全量");
    assert_eq!(model["total_tokens"], 440, "榜级 total_tokens = 区间全量");
    for b in boards {
        let tc = b["total_calls"].as_i64().unwrap();
        let tt = b["total_tokens"].as_i64().unwrap();
        let rt: i64 = b["rank"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["total_tokens"].as_i64().unwrap())
            .sum();
        assert_eq!(
            tt,
            rt + b["rest"]["total_tokens"].as_i64().unwrap(),
            "全量恒等:total = Σtop + rest(三维同律): {b}"
        );
        assert_eq!(tc, 4, "三维同窗口 ⇒ 调用全量一致: {b}");
    }
    for p in model["buckets"].as_array().unwrap() {
        let seg: f64 = p["segments"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x["bucket_share"].as_f64().unwrap())
            .sum();
        let r = p["rest"]["bucket_share"].as_f64().unwrap();
        if p["total_calls"].as_i64().unwrap() > 0 {
            assert!(
                (seg + r - 1.0).abs() < 1e-9,
                "有调用桶 Σ段+rest ≡ 1.0(满 100% 堆叠): {p}"
            );
        } else {
            assert_eq!(seg + r, 0.0, "补零桶 = 零份额(空桶无分布): {p}");
        }
    }

    // 客户端榜(WO-152 令① 改判):组键 = **识别管理条目键** —— ZCode 两个版本
    // 合并为 zai(一规则表达多 UA),claude-cli → claudecode;未收录 UA 归
    // `other` 哨兵(恒不入前五,并入「其它」)。名次按 calls 降序、键序次键。
    let client = &boards[2];
    let rank = client["rank"].as_array().unwrap();
    let keys: Vec<&str> = rank.iter().map(|r| r["key"].as_str().unwrap()).collect();
    assert_eq!(
        keys,
        ["zai", "claudecode"],
        "识别条目键成组(ZCode 两版本合一): {client}"
    );
    assert_eq!(rank[0]["calls"], 2, "同客户端多 UA 合并: {client}");
    assert_eq!(rank[1]["calls"], 1);
    assert_eq!(
        client["rest"]["calls"].as_i64().unwrap(),
        1,
        "未收录 UA 归 other ⇒ 只入「其它」: {client}"
    );

    // 出参键集白名单(行为判据,非 grep):身份/经营键结构性缺席
    let keys: Vec<String> = body.as_object().unwrap().keys().map(String::from).collect();
    for forbidden in ["cost", "username", "user_id", "client_ip", "user_agent"] {
        assert!(!keys.contains(&forbidden.into()), "禁出顶层键 {forbidden}");
    }
    let blob = body.to_string();
    for forbidden in [
        "client_ip",
        "user_agent",
        "username",
        "request_id",
        "cost_micros",
        "error_source",
    ] {
        assert!(!blob.contains(forbidden), "公开面出参禁含 {forbidden}");
    }
}

/// UNBIOCTIUM 批2(令⑤):`metric=users` 真库回归 —— 修复前 grouped 两 None
/// 分支漏 `key` 列 ⇒ sqlx ColumnNotFound → 恒 500 `db_unavailable`(市场观测
/// 「数据库暂时不可用」根因);修复后两窗 200 出数且人数/占比口径正确。
#[tokio::test]
async fn d2_rankings_users_metric_window_rows() {
    let (f, _dir) = seed_fixture().await;
    let base = base_ts().0;
    let token = f
        .state
        .platform
        .jwt
        .issue_access(&f.user_a, 0, 900)
        .unwrap();
    let (status, body) = get_json(
        &f.state,
        &format!(
            "/api/v1/analytics/rankings?metric=users&from={}&to={}",
            base - 86_400,
            base + 86_400
        ),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["rank_by"], "users", "名次口径自述");
    let boards = body["boards"].as_array().unwrap();
    assert_eq!(boards.len(), 3);

    // 模型榜:单模型两用户 ⇒ users=2,share=1.0
    let model = &boards[0];
    let rank = model["rank"].as_array().unwrap();
    assert_eq!(rank.len(), 1);
    assert_eq!(rank[0]["users"], 2);
    assert!((rank[0]["share"].as_f64().unwrap() - 1.0).abs() < 1e-9);
    assert_eq!(model["total_users"], 2);

    // 客户端榜(users 口径,WO-152 令①):组键 = 识别条目键 —— zai 合并两 UA
    // (同一用户/不同 UA ⇒ 窗口去重只算 1 人),claudecode 1 人;未收录归 other
    // (不占前五,入 rest)。share 分母 = Σ 各组人数 = 3。
    let client = &boards[2];
    let rank = client["rank"].as_array().unwrap();
    let keys: Vec<&str> = rank.iter().map(|r| r["key"].as_str().unwrap()).collect();
    assert_eq!(
        keys,
        ["claudecode", "zai"],
        "条目键成组(人数并列 ⇒ 键序次键): {client}"
    );
    assert_eq!(rank[0]["users"], 1);
    assert_eq!(rank[1]["users"], 1);
    assert!(
        (rank[0]["share"].as_f64().unwrap() - 1.0 / 3.0).abs() < 1e-9,
        "share 分母 = Σ 各组窗口去重人数: {client}"
    );
    assert_eq!(client["rest"]["users"], 1);
    assert_eq!(client["total_users"], 3);
}

/// 桶语义:day/week/month 三档 Σ 恒等;周 = 周一锚定;月 = 日历月;补零桶在场
/// (TECHNETIUM_V1 承接 MOLYBDENUM D15 的既有判据,改指新端点)。
#[tokio::test]
async fn d15_rankings_day_week_month_merge_is_identity() {
    let _registry_guard = VENDOR_REGISTRY_LOCK.lock().await;
    let (f, _dir) = seed_fixture().await;
    let base = base_ts().0;
    // base = 2026-03-05(周四)。追加:3/1(周日)/3/2(周一)/3/20/4/2(新月)。
    seed_extra(
        &f,
        &[
            ("s-0301", -4 * 86_400, "ZCode/1.4.2"),
            ("s-0302", -3 * 86_400, "ZCode/1.4.2"),
            ("s-0320", 15 * 86_400, "ZCode/1.4.2"),
            ("s-0402", 28 * 86_400, "claude-cli/1.0.60"),
        ],
    )
    .await;
    let token = f
        .state
        .platform
        .jwt
        .issue_access(&f.user_b, 0, 900)
        .unwrap();
    let from = base - 10 * 86_400;
    let to = base + 40 * 86_400;
    let url =
        |gran: &str| format!("/api/v1/analytics/rankings?granularity={gran}&from={from}&to={to}");
    let (st, day) = get_json(&f.state, &url("day"), Some(&token)).await;
    assert_eq!(st, StatusCode::OK, "{day}");
    let (st, week) = get_json(&f.state, &url("week"), Some(&token)).await;
    assert_eq!(st, StatusCode::OK, "{week}");
    let (st, month) = get_json(&f.state, &url("month"), Some(&token)).await;
    assert_eq!(st, StatusCode::OK, "{month}");
    assert_eq!(day["granularity"], "day");
    assert_eq!(week["granularity"], "week");
    assert_eq!(month["granularity"], "month");

    let bucket_total = |v: &Value, dim: &str, label: &str| -> i64 {
        v["boards"]
            .as_array()
            .unwrap()
            .iter()
            .find(|b| b["dim"] == dim)
            .unwrap()["buckets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["label"] == label)
            .unwrap_or_else(|| panic!("桶 {label} 不在 buckets: {v}"))["total_calls"]
            .as_i64()
            .unwrap()
    };
    let board_total = |v: &Value, dim: &str| -> i64 {
        let b = v["boards"]
            .as_array()
            .unwrap()
            .iter()
            .find(|b| b["dim"] == dim)
            .unwrap();
        b["buckets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["total_calls"].as_i64().unwrap())
            .sum()
    };
    // 恒等:三档 Σ 相同(= 全部 8 行,客户端维)
    assert_eq!(board_total(&day, "client"), 8);
    assert_eq!(board_total(&week, "client"), 8);
    assert_eq!(board_total(&month, "client"), 8);
    // 周一锚定:3/2 与 3/5 同周(周桶标签 = 2026-03-02);3/1 属前一周
    assert_eq!(bucket_total(&week, "client", "2026-03-02"), 5);
    assert_eq!(bucket_total(&week, "client", "2026-02-23"), 1);
    assert_eq!(bucket_total(&week, "client", "2026-03-16"), 1);
    assert_eq!(bucket_total(&week, "client", "2026-03-30"), 1);
    // 日历月
    assert_eq!(bucket_total(&month, "client", "2026-03"), 7);
    assert_eq!(bucket_total(&month, "client", "2026-04"), 1);
    // 补零桶在场(起始边界日存在且为 0)
    assert_eq!(bucket_total(&day, "client", "2026-02-23"), 0);
}

/// 模型厂商维(YTTRIUM_V1 D2;WO-150 T4 改判):组键 = **事实键**
/// `vendor_model_id`(经 pm_name_snapshot/JOIN),榜行 name = 注册表对事实
/// 实时匹配的展示名(壳)+ 非法粒度/metric 400 + hour 档越窗 fail-closed。
#[tokio::test]
async fn d15_rankings_vendor_key_and_validation() {
    let _registry_guard = VENDOR_REGISTRY_LOCK.lock().await;
    let (f, _dir) = seed_fixture().await;
    // 厂商规则 = 识别管理数据行(命中夹具物理模型的 vendor_model_id 事实);
    // 内置种子可能同名 ⇒ upsert 确保本测规则生效。
    sqlx::query(
        "INSERT INTO model_vendor_rules (name, display_name, match_pattern, priority, is_active, color, builtin, created_at) \
         VALUES ('chatglm', 'ChatGLM (智谱)', 'starts:gpt-4o', 10, 1, NULL, 0, 0) \
         ON CONFLICT(name) DO UPDATE SET display_name = excluded.display_name, \
         match_pattern = excluded.match_pattern, priority = excluded.priority, is_active = 1",
    )
    .execute(&f.pool)
    .await
    .unwrap();
    let active = hermes_router_usage_sqlite::vendor_registry::reload(&f.pool)
        .await
        .unwrap();
    let (pat, act): (String, i64) = sqlx::query_as(
        "SELECT match_pattern, is_active FROM model_vendor_rules WHERE name = 'chatglm'",
    )
    .fetch_one(&f.pool)
    .await
    .unwrap();
    eprintln!("DIAG vendor active={active} chatglm=({pat},{act})");
    assert_eq!(
        hermes_router_usage_sqlite::vendor_registry::classify("gpt-4o-0").as_ref(),
        "chatglm",
        "注册表快照须含本测规则(reload 后即刻生效)"
    );
    // WO-153 令①:识别维在写入期归一 ⇒ 规则改动后必须重算维表,历史才回溯正确
    // (生产侧同一动作挂在 `ClientRegistryPort::reload_*` 端口上)。
    hermes_router_usage_sqlite::call_logs::rebuild_dim_rollup(&f.pool)
        .await
        .unwrap();
    let base = base_ts().0;
    let token = f
        .state
        .platform
        .jwt
        .issue_access(&f.user_a, 0, 900)
        .unwrap();

    let (st, body) = get_json(
        &f.state,
        &format!(
            "/api/v1/analytics/rankings?from={}&to={}",
            base - 86_400,
            base + 86_400
        ),
        Some(&token),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let vendor = body["boards"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["dim"] == "model_vendor")
        .unwrap();
    let rank = vendor["rank"].as_array().unwrap();
    assert_eq!(
        rank[0]["key"], "chatglm",
        "厂商维组键 = 识别条目键(WO-152 令①;按厂商合并多模型)"
    );
    assert_eq!(
        rank[0]["name"], "ChatGLM (智谱)",
        "榜行 name = 条目展示名(壳): {vendor}"
    );
    assert_eq!(rank[0]["icon_key"], "chatglm", "图标键 = 条目键");

    // 非法粒度 / 非法口径
    let (st, err) = get_json(
        &f.state,
        "/api/v1/analytics/rankings?granularity=year",
        Some(&token),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(err["error"]["code"], "invalid_analytics_granularity");
    let (st, err) = get_json(
        &f.state,
        "/api/v1/analytics/rankings?metric=billing",
        Some(&token),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(err["error"]["code"], "invalid_analytics_metric");

    // hour 档窗口守:fail-closed 400(不静默降级,V227 同律)
    let (st, err) = get_json(
        &f.state,
        &format!(
            "/api/v1/analytics/rankings?granularity=hour&from={}&to={}",
            base - 3 * 86_400,
            base
        ),
        Some(&token),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(err["error"]["code"], "invalid_analytics_granularity_range");

    // WO-153 令①:桶数预算 —— hour 档虽受 2 天窗守卫,day 档长区间同样可能铺出
    // 上万单元 ⇒ 超预算 fail-closed(400 invalid_usage_range,不静默降采样)。
    let (st, err) = get_json(
        &f.state,
        &format!(
            "/api/v1/analytics/rankings?granularity=day&from={}&to={}",
            base - 2000 * 86_400,
            base
        ),
        Some(&token),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "超桶预算必须 400: {err}");
    assert_eq!(err["error"]["code"], "invalid_usage_range");

    // hour 档 ≤ 2 天窗口 = 200,小时桶在场(今天/24h 档的形态)
    let (st, hour_body) = get_json(
        &f.state,
        &format!(
            "/api/v1/analytics/rankings?granularity=hour&from={}&to={}",
            base - 3600,
            base
        ),
        Some(&token),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{hour_body}");
    assert_eq!(hour_body["granularity"], "hour");
    let model = hour_body["boards"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["dim"] == "model")
        .unwrap();
    assert!(
        !model["buckets"].as_array().unwrap().is_empty(),
        "hour 档补零桶在场(单柱病灶根除)"
    );
}

/// OPAL_V1 D9(第四十三次业主后令⑨):模型维每行增 `vendor_key` 呈现投影
/// (= `classify(vm.name)`,不动统计口径)。正控 = 可分类模型名 → google;
/// 负控 = 不可分类名(my-gpt)→ `other` 哨兵;厂商/客户端两维无此键(纯模型维投影)。
#[tokio::test]
async fn d16_rankings_model_dim_vendor_key_projection() {
    let _registry_guard = VENDOR_REGISTRY_LOCK.lock().await;
    let (pool, dir) = setup_db().await;
    // 注册表 = 进程内单例 ⇒ 本测在锁内自建快照(内置种子,本测无追加规则),
    // 免受并行用例 reload 翻动。
    hermes_router_usage_sqlite::vendor_registry::reload(&pool)
        .await
        .unwrap();
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into());
    let seed = seed_full(&pool, "http://127.0.0.1:1", "priority_weight", 1).await;
    // 第二枚平台模型(可分类名);挂同一计划 ⇒ 与 my-gpt 同权同轨
    let vm2 = db::virtual_models::create(
        &pool,
        "gemini-2.5-pro",
        "virtual",
        10_000_000,
        30_000_000,
        2_000_000,
        "normal",
        true,
    )
    .await
    .unwrap();
    // 落账:gemini-2.5-pro × 2(calls 榜首)+ 种子模型 my-gpt × 1(负控)
    let ts = base_ts().0;
    for (rid, vm) in [
        ("d16-google-1", vm2.id),
        ("d16-google-2", vm2.id),
        ("d16-other-1", seed.virtual_model_id),
    ] {
        let log = call_logs::CallLog {
            request_id: rid.into(),
            record_type: RecordType::Consumption,
            credential_ownership: hermes_router_usage_sqlite::CredentialOwnership::Other,
            attempt_no: Some(0),
            settlement_ref: None,
            started_at_source: "captured".into(),
            user_id: seed.user_id.clone(),
            caller_user_id: None,
            caller_api_key_id: None,
            api_key_id: None,
            virtual_model_id: Some(vm),
            physical_model_id: Some(seed.physical_model_ids[0]),
            channel_id: Some(seed.channel_id),
            credential_id: None,
            prompt_tokens: 100,
            completion_tokens: 10,
            total_tokens: 110,
            cached_tokens: 0,
            cache_write_tokens: 0,
            cache_write_1h_tokens: 0,
            reasoning_tokens: 0,
            list_micros: 1_000,
            multiplier_ppm: 1_000_000,
            quote_micros: 1_000,
            payer_kind: "none".into(),
            payee_kind: "none".into(),
            settlement_status: "zero_value".into(),
            price_version_id: None,
            billing_mode: "per_token".into(),
            rate_input_micros: Some(0),
            rate_output_micros: Some(0),
            rate_cache_read_micros: Some(0),
            rate_cache_write_micros: Some(0),
            conversion_json: None,
            latency_ms: Some(5),
            ttft_ms: None,
            duration_ms: Some(7),
            usage_estimated: 0,
            status: Outcome::SUCCESS,
            error_message: None,
            started_at: 0,
            error_code: None,
            error_source: None,
            upstream_status: None,
            http_status: Some(200),
            client_ip: "10.0.0.1".into(),
            user_agent: "d16-agent/1.0".into(),
            upstream_request_id: None,
            request_path: "/v1/chat/completions".into(),
            stream: Some(0),
            reasoning_effort: None,
            upstream_detail: None,
            upstream_bytes: 0,
            downstream_bytes: 0,
            created_at: TimeStamp(ts),
        };
        call_logs::insert_once(&pool, &gateway_usage_existence(), &log)
            .await
            .unwrap();
    }
    // UNQUADPENTIUM_V1:全局注册表快照按本测库热重建(进程内 OnceLock 首取
    // 即空快照;并行测试下先到者会冻住空面 ⇒ 本测显式 reload 消除序差)。
    hermes_router_usage_sqlite::vendor_registry::reload(&pool)
        .await
        .unwrap();
    let token = state
        .platform
        .jwt
        .issue_access(&seed.user_id, 0, 900)
        .unwrap();
    let (status, body) = get_json(
        &state,
        &format!(
            "/api/v1/analytics/rankings?from={}&to={}",
            ts - 86_400,
            ts + 86_400
        ),
        Some(&token),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let boards = body["boards"].as_array().unwrap();
    // 模型维:每行带 vendor_key = classify(vm.name)
    let model = &boards[0];
    let rank = model["rank"].as_array().unwrap();
    assert_eq!(rank.len(), 2, "两模型入榜(calls 降序)");
    assert_eq!(rank[0]["key"], "gemini-2.5-pro");
    assert_eq!(
        rank[0]["vendor_key"], "gemini",
        "classify 正控(PLUMBUM D1:值域 = lobe 模型方键)"
    );
    assert_eq!(rank[1]["key"], "my-gpt");
    assert_eq!(
        rank[1]["vendor_key"], "other",
        "不可分类名 → other 哨兵(负控)"
    );
    // 桶段不带 vendor_key —— 投影只上 rank 行(色按榜行键取,段与榜行同键)
    assert!(model["buckets"][0]["segments"][0]
        .get("vendor_key")
        .is_none());
    // 厂商/客户端维:无 vendor_key 键(纯模型维投影)。逐行判(榜可空 ——
    // COBALT_V1 D2 起哨兵键不入前五 ⇒ 全 `other` 维的 rank 合法为空)。
    for b in [&boards[1], &boards[2]] {
        for r in b["rank"].as_array().unwrap() {
            assert!(r.get("vendor_key").is_none(), "非模型维禁带 vendor_key");
        }
    }
}

/// OPAL_V1 D10(第四十三次业主后令⑩):份额桶内独立 + `empty` 与 metric 正交。
/// 桶布局(day 粒度,区间 = 4 天):① 单主体桶 zhipu×2(tok 220);
/// ② **calls>0 但 tok=0** 桶(google×1 —— 旧判据 `bucket_total==0` 在 tokens 口径
/// 误标空,现以 calls==0 判定 ⇒ 该桶非空);③ 再次单主体 zhipu×1(tok 110 ——
/// 100% 重演 = 跨桶互不影响);④ 零行空桶(empty=true)。
#[tokio::test]
async fn d17_share_bucket_local_norm() {
    let _registry_guard = VENDOR_REGISTRY_LOCK.lock().await;
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into());
    // WO-150 T4(业主令①):厂商维键 = vendor_model_id 事实 ⇒ 两个物理模型
    // (gpt-4o-0/gpt-4o-1)+ 两条厂商规则构成两主体。(gpt-4o-0 的规则与 d15
    // 同一条 —— 注册表为进程内单例,两测规则一致即免并行重建竞态。)
    let seed = seed_full(&pool, "http://127.0.0.1:1", "priority_weight", 2).await;
    for (name, display, pattern) in [
        ("chatglm", "ChatGLM (智谱)", "starts:gpt-4o-0"),
        ("google", "Google", "starts:gpt-4o-1"),
    ] {
        // 内置种子可能同名 ⇒ upsert 确保本测规则生效(与 d15 同一 chatglm 规则,
        // 注册表为进程内单例,两测规则一致即免并行重建竞态)。
        sqlx::query(
            "INSERT INTO model_vendor_rules (name, display_name, match_pattern, priority, is_active, color, builtin, created_at) \
             VALUES (?, ?, ?, 10, 1, NULL, 0, 0) \
             ON CONFLICT(name) DO UPDATE SET display_name = excluded.display_name, \
             match_pattern = excluded.match_pattern, priority = excluded.priority, is_active = 1",
        )
        .bind(name)
        .bind(display)
        .bind(pattern)
        .execute(&pool)
        .await
        .unwrap();
    }
    hermes_router_usage_sqlite::vendor_registry::reload(&pool)
        .await
        .unwrap();
    let ts = base_ts().0;
    let rows = [
        ("d17-a1", "chatglm", ts, 100, 10, 110),
        ("d17-a2", "chatglm", ts, 100, 10, 110),
        ("d17-g1", "google", ts + 86_400, 0, 0, 0),
        ("d17-a3", "chatglm", ts + 2 * 86_400, 100, 10, 110),
    ];
    for (rid, vendor, at, p, c, t) in rows {
        let log = call_logs::CallLog {
            request_id: rid.into(),
            record_type: RecordType::Consumption,
            credential_ownership: hermes_router_usage_sqlite::CredentialOwnership::Other,
            attempt_no: Some(0),
            settlement_ref: None,
            started_at_source: "captured".into(),
            user_id: seed.user_id.clone(),
            caller_user_id: None,
            caller_api_key_id: None,
            api_key_id: None,
            virtual_model_id: Some(seed.virtual_model_id),
            physical_model_id: Some(
                seed.physical_model_ids[if vendor == "chatglm" { 0 } else { 1 }],
            ),
            channel_id: Some(seed.channel_id),
            credential_id: None,
            prompt_tokens: p,
            completion_tokens: c,
            total_tokens: t,
            cached_tokens: 0,
            cache_write_tokens: 0,
            cache_write_1h_tokens: 0,
            reasoning_tokens: 0,
            list_micros: 1_000,
            multiplier_ppm: 1_000_000,
            quote_micros: 1_000,
            payer_kind: "none".into(),
            payee_kind: "none".into(),
            settlement_status: "zero_value".into(),
            price_version_id: None,
            billing_mode: "per_token".into(),
            rate_input_micros: Some(0),
            rate_output_micros: Some(0),
            rate_cache_read_micros: Some(0),
            rate_cache_write_micros: Some(0),
            conversion_json: None,
            latency_ms: Some(5),
            ttft_ms: None,
            duration_ms: Some(7),
            usage_estimated: 0,
            status: Outcome::SUCCESS,
            error_message: None,
            started_at: 0,
            error_code: None,
            error_source: None,
            upstream_status: None,
            http_status: Some(200),
            client_ip: "10.0.0.1".into(),
            user_agent: "d17-agent/1.0".into(),
            upstream_request_id: None,
            request_path: "/v1/chat/completions".into(),
            stream: Some(0),
            reasoning_effort: None,
            upstream_detail: None,
            upstream_bytes: 0,
            downstream_bytes: 0,
            created_at: TimeStamp(at),
        };
        call_logs::insert_once(&pool, &gateway_usage_existence(), &log)
            .await
            .unwrap();
    }
    let token = state
        .platform
        .jwt
        .issue_access(&seed.user_id, 0, 900)
        .unwrap();
    for metric in ["tokens", "calls"] {
        let (status, body) = get_json(
            &state,
            &format!(
                "/api/v1/analytics/rankings?granularity=day&metric={}&from={}&to={}",
                metric,
                ts,
                ts + 4 * 86_400
            ),
            Some(&token),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        // 厂商维(组键 = model_vendor;份额语义面)
        let board = body["boards"]
            .as_array()
            .unwrap()
            .iter()
            .find(|b| b["dim"] == "model_vendor")
            .unwrap();
        let buckets = board["buckets"].as_array().unwrap();
        assert_eq!(buckets.len(), 4, "区间桶齐备(含补零桶)");
        // empty 与 metric 正交:同一批桶在两口径下 empty 恒同
        assert_eq!(buckets[3]["empty"], true, "零行桶 = 真空");
        assert_eq!(
            buckets[1]["empty"], false,
            "calls>0 即使 tok=0 = 有数据(旧判据误标空)"
        );
        assert_eq!(buckets[1]["total_calls"], 1);
        assert_eq!(buckets[1]["total_tokens"], 0);
        // 栈段与 rank 序对齐(区间 calls 3>1 ⇒ [chatglm, google]);闭包 = (桶下标, 段下标)
        let seg = |b: &[Value], bi: usize, si: usize| b[bi]["segments"][si].clone();
        let sum3 = |b: &[Value]| {
            b[0]["segments"][0]["bucket_share"].as_f64().unwrap()
                + b[0]["segments"][1]["bucket_share"].as_f64().unwrap()
                + b[0]["rest"]["bucket_share"].as_f64().unwrap()
        };
        assert_eq!(seg(buckets, 0, 0)["key"], "chatglm");
        assert_eq!(
            seg(buckets, 0, 0)["bucket_share"].as_f64().unwrap(),
            1.0,
            "桶①单主体 100%"
        );
        assert_eq!(seg(buckets, 2, 0)["key"], "chatglm");
        assert_eq!(
            seg(buckets, 2, 0)["bucket_share"].as_f64().unwrap(),
            1.0,
            "桶③单主体 100%"
        );
        // 跨桶互不影响:①②两桶同为 zhipu 满份额,彼此独立(无跨桶摊薄)
        assert!(
            (sum3(buckets) - 1.0).abs() < 1e-9,
            "有调用桶 Σ 恒 ≡ 1.0(V288)"
        );
        assert_eq!(buckets[0]["rest"]["bucket_share"].as_f64().unwrap(), 0.0);
        // ② tokens 口径分母为 0 ⇒ 各段 0(但桶非空);calls 口径 = 单主体 100%
        assert_eq!(seg(buckets, 1, 1)["key"], "google");
        let gshare = seg(buckets, 1, 1)["bucket_share"].as_f64().unwrap();
        if metric == "calls" {
            assert_eq!(gshare, 1.0, "桶② calls 口径单主体 100%");
        } else {
            assert_eq!(
                gshare, 0.0,
                "tok=0 桶 tokens 口径分母 0 ⇒ 份额 0,但 empty=false"
            );
        }
    }
}

/// 总闸:settings `usage_analytics_public` 关 ⇒ 403 `analytics_disabled`
/// (经 PUT /admin/settings 运行时切换 = 四端对等的写半边)。
#[tokio::test]
async fn d2_gate_toggle_runtime() {
    let (f, _dir) = seed_fixture().await;
    sqlx::query("UPDATE users SET is_admin = 1, admin_role = 'super_admin' WHERE id = ?")
        .bind(&f.user_a)
        .execute(&f.pool)
        .await
        .unwrap();
    let admin = f
        .state
        .platform
        .jwt
        .issue_access(&f.user_a, 0, 900)
        .unwrap();
    let user = f
        .state
        .platform
        .jwt
        .issue_access(&f.user_b, 0, 900)
        .unwrap();

    let (status, body) = put_json(
        &f.state,
        "/api/v1/admin/settings",
        &admin,
        json!({ "usage_analytics_public": false }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, body) = get_json(&f.state, "/api/v1/analytics/rankings", Some(&user)).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"]["code"], "analytics_disabled");

    // 重开恢复(GET 回读 = 四端对等的读半边)
    let (status, body) = put_json(
        &f.state,
        "/api/v1/admin/settings",
        &admin,
        json!({ "usage_analytics_public": true }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = get_json(&f.state, "/api/v1/admin/settings", Some(&admin)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body["settings"]["usage_analytics_public"], true,
        "四端对等读半边:GET 回读 {body}"
    );
    let (status, _) = get_json(&f.state, "/api/v1/analytics/rankings", Some(&user)).await;
    assert_eq!(status, StatusCode::OK);
}

/// SILICON_V1 D7/V272:per-user 节流腿**整条退役** —— 本端点只读、仅 JWT,
/// 且已有运营总闸 `usage_analytics_public`;per-user 闸只会制造无法自诊的 429。
/// 判据 = 连打 N 次**恒 200**(旧形态第 3 次即 429),且 settings 面不再收该键。
#[tokio::test]
async fn tk_rankings_no_per_user_throttle() {
    let (f, _dir) = seed_fixture().await;
    sqlx::query("UPDATE users SET is_admin = 1, admin_role = 'super_admin' WHERE id = ?")
        .bind(&f.user_a)
        .execute(&f.pool)
        .await
        .unwrap();
    let admin = f
        .state
        .platform
        .jwt
        .issue_access(&f.user_a, 0, 900)
        .unwrap();
    let user = f
        .state
        .platform
        .jwt
        .issue_access(&f.user_b, 0, 900)
        .unwrap();
    let base = base_ts().0;
    let url = format!(
        "/api/v1/analytics/rankings?from={}&to={}",
        base - 86_400,
        base + 86_400
    );
    for _ in 0..12 {
        let (st, body) = get_json(&f.state, &url, Some(&user)).await;
        assert_eq!(
            st,
            StatusCode::OK,
            "只读端点不得有 per-user 隐性节流: {body}"
        );
    }
    // 键面整体退役:GET 回读不再有该键(键常量/播种/GET/PUT/文案 五端同批清算)
    let (st, body) = get_json(&f.state, "/api/v1/admin/settings", Some(&admin)).await;
    assert_eq!(st, StatusCode::OK);
    assert!(
        body["settings"].get("analytics_rate_limit_rpm").is_none(),
        "退役键不得再出现在 GET /admin/settings: {body}"
    );
    assert!(
        body["bounds"].get("analytics_rate_limit_rpm").is_none(),
        "退役键不得再出现在 bounds 快照: {body}"
    );
}

/// OPAL_V1 D7:排行榜公网开放两级 AND + 匿名 per-IP 节流。
///
/// EINSTEINIUM_V1 D4 起出厂 `rankings_public=true`(令④:与门户同地位);
/// 本用例显式关闸验 401 缺凭证稳定码 `invalid_api_key`(V286),登录用户恒 200
/// (只吃用户面总闸 `usage_analytics_public`)。开 → 匿名 200 + GET 回读四端对等;
/// 匿名 per-IP 节流已退役(BERKELIUM D5),登录用户同窗不受闸(与 V272 口径一致)。
#[tokio::test]
async fn opal_d7_rankings_public_two_gate_and_anon_throttle() {
    let (f, _dir) = seed_fixture().await;
    sqlx::query("UPDATE users SET is_admin = 1, admin_role = 'super_admin' WHERE id = ?")
        .bind(&f.user_a)
        .execute(&f.pool)
        .await
        .unwrap();
    let admin = f
        .state
        .platform
        .jwt
        .issue_access(&f.user_a, 0, 900)
        .unwrap();
    let user = f
        .state
        .platform
        .jwt
        .issue_access(&f.user_b, 0, 900)
        .unwrap();
    let base = base_ts().0;
    let url = format!(
        "/api/v1/analytics/rankings?from={}&to={}",
        base - 86_400,
        base + 86_400
    );

    // ① 显式关闸(运营急停):匿名 401(缺凭证稳定码,与 JWT-only 现状逐字节兼容)
    //    EINSTEINIUM_V1 D4 起出厂为 true,故此处先关再验负控。
    let (status, body) = put_json(
        &f.state,
        "/api/v1/admin/settings",
        &admin,
        json!({ "rankings_public": false }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = get_json(&f.state, &url, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    assert_eq!(body["error"]["code"], "invalid_api_key");
    // 登录用户恒 200(公网总闸不出现在用户面判定)
    let (status, _) = get_json(&f.state, &url, Some(&user)).await;
    assert_eq!(status, StatusCode::OK);

    // ② 开公网总闸(四端对等写半边/读半边)→ 匿名 200
    let (status, body) = put_json(
        &f.state,
        "/api/v1/admin/settings",
        &admin,
        json!({ "rankings_public": true }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = get_json(&f.state, "/api/v1/admin/settings", Some(&admin)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body["settings"]["rankings_public"], true,
        "四端对等读半边:GET 回读 {body}"
    );
    let (status, body) = get_json(&f.state, &url, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // ③ BERKELIUM_V1 D5(令④)改判:匿名 per-IP 节流**已退役** —— 6 连打恒 200
    //    (零 429),settings 面(回显/边界)不再收该键;总闸仍单点管匿名面。
    for _ in 0..6 {
        let (status, body) = get_json(&f.state, &url, None).await;
        assert_eq!(status, StatusCode::OK, "匿名面不得限流: {body}");
    }
    let (_, body) = get_json(&f.state, "/api/v1/admin/settings", Some(&admin)).await;
    assert!(
        body["settings"]
            .get("rankings_anon_rate_limit_rpm")
            .is_none(),
        "退役键不得回显: {body}"
    );
    assert!(
        body["settings"]["bounds"]
            .get("rankings_anon_rate_limit_rpm")
            .is_none(),
        "退役键不得入边界: {body}"
    );

    // ④ 登录用户同窗不受匿名闸约束(身份面免减,V272 口径)
    let (status, body) = get_json(&f.state, &url, Some(&user)).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // ⑤ 恢复出厂关 → 匿名回到 401(负载测试不破坏后续用例)
    let (status, _) = put_json(
        &f.state,
        "/api/v1/admin/settings",
        &admin,
        json!({ "rankings_public": false }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = get_json(&f.state, &url, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}
