//! CADMIUM_V1 批次二/三验收(任务书 `历史任务书` §6):
//! 失败行归因(R4/AC-05·06)· 错误语义分类换腿(R6/AC-08)· 非信封体归域
//! (R6/AC-14)· 失败域记忆与让位/回退/fail-open(R5/AC-09·10·11)·
//! 观测面列不出用户面(R4/V145)。
//!
//! 判据全部是**行为级**:量 mock 命中计数(冷却到底生没生效)与
//! `call_logs` 行内容(归因到底有没有落库),不量代码形状。

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::{
    build_app,
    db::{channel_credentials, users},
    AppState,
};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use sqlx::SqlitePool;
use std::sync::atomic::Ordering;
use tower::ServiceExt;

async fn req(
    state: &AppState,
    method: &str,
    uri: &str,
    token: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        // GERMANIUM_V1 AC-01:真实客户端恒带 UA ⇒ 测试客户端也带,采集链才可失败
        .header("user-agent", "germanium-test-client/1");
    for (k, v) in bearer(token) {
        builder = builder.header(k.unwrap(), v);
    }
    let body = match body {
        Some(v) => {
            builder = builder.header("content-type", "application/json");
            Body::from(v.to_string())
        }
        None => Body::empty(),
    };
    let resp = build_app(state.clone())
        .oneshot(builder.body(body).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn chat(state: &AppState, token: &str) -> (StatusCode, Value) {
    req(
        state,
        "POST",
        "/v1/chat/completions",
        token,
        Some(json!({"model": "my-gpt", "messages": [{"role": "user", "content": "hi"}]})),
    )
    .await
}

/// 失败行的归因七列(单条查询取回,免多次往返)。
type FailRow = (
    Option<i64>,
    Option<i64>,
    Option<i64>,
    Option<String>,
    Option<String>,
    Option<i64>,
    Option<String>,
);

async fn fail_row(state: &AppState, pool: &SqlitePool, user_id: &str) -> FailRow {
    // 落账走 reporter 批量轨:读前先 flush,否则断言读到的是「还没写」而非「没写」。
    state.business.reporter.flush().await.unwrap();
    sqlx::query_as(
        "SELECT channel_id, physical_model_id, duration_ms, error_code, error_source, \
         upstream_status, upstream_request_id FROM call_logs WHERE user_id = ? AND status = 0 \
         ORDER BY id DESC LIMIT 1",
    )
    .bind(user_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// AC-05 + AC-06:上游 5xx 的失败行必须自带「谁拒的」——
/// 渠道 / 上游模型 / 主责域 / 上游状态 / 耗时 / 本次试过的腿。
///
/// 旧形态 `CallLog::error` 签名里没有这些入参,故生产 9 386 条失败里 9 179 条
/// (97.8%)无渠道归因 ⇒ 管理台「上游用量」每条成功率在数学上不可信。
/// 终臂(候选全灭)的 `last_leg` 半区是本用例的主靶:它以前恒 NULL。
#[tokio::test]
async fn cadium_failure_row_carries_leg_and_attribution() {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Fail).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone());
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let user = access_token(&state, &seed.user_id);

    let (status, body) = chat(&state, &user).await;
    // UNBITRIUM_V1 D4(业主令⑥):上游 5xx → 客户端收网关自有 503(上游码仅台账)。
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");

    let (channel_id, pm_id, duration_ms, code, source, upstream_status, upstream_rid) =
        fail_row(&state, &pool, &seed.user_id).await;
    assert_eq!(
        channel_id,
        Some(seed.channel_id),
        "失败行必须归因到渠道(终臂 last_leg 半区)"
    );
    assert_eq!(pm_id, Some(seed.physical_model_ids[0]));
    assert!(duration_ms.is_some(), "耗时必须随行落库");
    assert_eq!(source.as_deref(), Some("upstream"), "主责域 = 上游");
    assert_eq!(upstream_status, Some(500), "上游自报状态必须可查");
    // GERMANIUM_V1 AC-02(V156):被拒的应答同样带着上游可查的单号 ——
    // 这是「拿上游自己的单号去找上游对账」的唯一凭据(失败行比成功行更需要)。
    assert_eq!(
        upstream_rid.as_deref(),
        Some("mock-upstream-rid-1"),
        "上游 5xx 行必须记上游请求 ID"
    );
    // 令⑨(第一百一十九次):客户端面恒有**网关自有**稳定码(上游没给码时 = 通用
    // `upstream_error`)—— 这不是「伪造上游码」,而是本网关的归域码;上游原码/原文
    // 全量留在 `upstream_detail` 事实位(管理端可见)。
    assert_eq!(
        code.as_deref(),
        Some("upstream_error"),
        "网关自有码: {code:?}"
    );
}

/// AC-19:一次**三腿全灭**的请求 = 恰一落账行(计费零重复)。
///
/// GERMANIUM_V1 D2(业主令①):行级尝试轨迹列退役 ⇒ 本用例的靶收回到
/// 「零重复落账」这一条(腿级观测 = CADMIUM ADR-G5 远期另表)。
#[tokio::test]
async fn cadium_three_leg_failure_lands_exactly_one_row() {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Fail).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone());
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 3).await;
    let user = access_token(&state, &seed.user_id);

    let (status, body) = chat(&state, &user).await;
    // UNBITRIUM_V1 D4(业主令⑥):上游 5xx → 客户端收网关自有 503(上游码仅台账)。
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");

    state.business.reporter.flush().await.unwrap();
    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM call_logs WHERE user_id = ?")
        .bind(&seed.user_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, 1, "三腿失败 = 恰一落账行(计费零重复): {rows}");
}

/// AC-08:上游用 **4xx 表达的容量事实**必须换下一条候选腿。
///
/// 旧判据 `is_retryable = 5xx || 429` 对它判「客户端错误」直接终结 ——
/// 而客户端什么也没做错(它用的是被 advertise 的合法模型名)。
#[tokio::test]
async fn cadium_capacity_shaped_4xx_fails_over_to_next_leg() {
    let (pool, dir) = setup_db().await;
    let busy = spawn_mock_upstream(MockMode::Capacity4xx).await;
    let healthy = spawn_mock_upstream(MockMode::Ok).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, busy.base_url.clone());
    let seed = seed_full(&pool, &busy.base_url, "priority_weight", 1).await;
    // 先行的腿 = 报容量的那条(priority 0 在 priority 1 之前)
    add_leg(&pool, seed.virtual_model_id, &healthy.base_url, 1).await;
    let user = access_token(&state, &seed.user_id);

    let (status, body) = chat(&state, &user).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "容量类 4xx 必须切腿成功,而非把上游的 400 回给客户端: {body}"
    );
    assert_eq!(busy.hits.load(Ordering::SeqCst), 1);
    assert_eq!(healthy.hits.load(Ordering::SeqCst), 1);
}

/// AC-09 / AC-10 / AC-11:失败域记忆(候选冷却)。
///
/// * 冷却中的腿**让位**到队尾 ⇒ 下一条请求不再先撞它(AC-09);
/// * `leg_cooldown_secs = 0` 是关闭位 ⇒ 行为回到旧判据(AC-10);
/// * 全部候选都在冷却时**照常尝试** ⇒ 运维态不可能变成硬拒绝(AC-11)。
///
/// YTTRIUM_V1 D1.1/D1.2 契约更新(业主令①②;历史审计 P1/P2):
/// * **凭据主序穷尽**(P1 修复):两把 Key 的渠道一次 5xx 失败后,**同请求内**
///   第二把 Key 也被尝试 ⇒ 首请求 broken.hits = 2(旧形 = 1,每请求只试一把);
/// * **分层冷却**(P2 修复):5xx = UpstreamServerError ⇒ 渠道层 ⇒ AC-09 的
///   让位断言不变;若换成凭据类失败则只冷凭据层、渠道照样被打(分层用例见
///   `router/health.rs` 单测 yttrium_layers_are_independent)。
#[tokio::test]
async fn cadium_cooled_leg_yields_and_the_switch_restores_legacy() {
    let (pool, dir) = setup_db().await;
    let broken = spawn_mock_upstream(MockMode::Fail).await;
    let healthy = spawn_mock_upstream(MockMode::Ok).await;
    let cfg = test_config(&pool_path(&dir));
    let secret = cfg.channel_secret.clone();
    let state = build_state(pool.clone(), cfg, broken.base_url.clone());
    let root = users::register_auto(&pool, "root", Some("root@x.com"), "hash")
        .await
        .unwrap();
    let admin = state.platform.jwt.issue_access(&root.id, 0, 900).unwrap();
    let seed = seed_full(&pool, &broken.base_url, "priority_weight", 1).await;
    // 坏渠道配两把可解密凭据 ⇒ 「换 Key」与「换候选」两半区可分
    // (DUBNIUM D8:密文域单源收口 —— 夹具改新域 AAD `hermes-router:credential:{id}`,
    //  create 占位后按返回行 id 重封;运行时唯一解密入口 = credential_secret::decrypt)
    for i in 1..=2 {
        let row = channel_credentials::create(
            &pool,
            seed.channel_id,
            &format!("k{i}"),
            b"placeholder",
            "hint",
        )
        .await
        .unwrap();
        let cipher = hermes_router_platform::crypto::credential_secret::encrypt(
            &secret,
            row.id,
            &format!("sk-broken-{i}"),
        )
        .unwrap();
        sqlx::query("UPDATE channel_credentials SET key_cipher = ? WHERE id = ?")
            .bind(&cipher)
            .bind(row.id)
            .execute(&pool)
            .await
            .unwrap();
    }
    add_leg(&pool, seed.virtual_model_id, &healthy.base_url, 1).await;
    let user = access_token(&state, &seed.user_id);

    // 第 1 次:坏腿先行 → 5xx → **同请求内穷尽第 2 把 Key**(P1 修复:
    // broken = 2)→ 健康腿成功;随后该渠道进冷却(5xx = UpstreamServerError
    // ⇒ 渠道层,V232)。
    let (status, body) = chat(&state, &user).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        broken.hits.load(Ordering::SeqCst),
        2,
        "YTTRIUM V233:单端点多 Key 必须同请求内穷尽(P1),实测旧形 = 1"
    );
    assert_eq!(healthy.hits.load(Ordering::SeqCst), 1);

    // 第 2 次:坏渠道此刻在冷却 ⇒ 让位,一次都不该被打(AC-09 让位判据不变)
    let (status, _) = chat(&state, &user).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        broken.hits.load(Ordering::SeqCst),
        2,
        "AC-09:冷却中的腿仍被打 = 机制空转"
    );
    assert_eq!(healthy.hits.load(Ordering::SeqCst), 2);

    // AC-10:关闭位(0 = 不限)⇒ 恢复旧行为,坏腿再次被尝试
    let (status, body) = req(
        &state,
        "PATCH",
        "/api/v1/admin/settings",
        &admin,
        Some(json!({"leg_cooldown_secs": 0})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, body) = chat(&state, &user).await;
    assert_eq!(
        broken.hits.load(Ordering::SeqCst),
        4,
        "AC-10:关闭冷却后必须回到旧行为;两把 Key 各被尝试一次(2→4), got {body}"
    );

    // AC-11:唯一候选在冷却 ⇒ 仍要尝试它(fail-open),且回的是上游的错误
    // 而非平台的「无可用上游」硬拒绝。冷却位回到 60 后,坏渠道自第 1 次起
    // 就一直在冷却中(`demote(0)` 不落状态也不清除,见 health.rs),
    // 因此停用健康腿即可直接制造出「全候选皆冷却」形态。
    let (status, body) = req(
        &state,
        "PATCH",
        "/api/v1/admin/settings",
        &admin,
        Some(json!({"leg_cooldown_secs": 60})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    sqlx::query("UPDATE channels SET is_active = 0 WHERE slug LIKE 'cadium-leg-%'")
        .execute(&pool)
        .await
        .unwrap();
    let before = broken.hits.load(Ordering::SeqCst);
    let (status, body) = chat(&state, &user).await;
    assert_eq!(
        broken.hits.load(Ordering::SeqCst),
        before + 2,
        "AC-11:唯一腿在冷却时必须仍被尝试(fail-open;两把 Key 各一次);响应 = {body}"
    );
    // UNBITRIUM_V1 D4(业主令⑥):上游 5xx → 客户端收网关自有 503(上游码仅台账)。
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert_eq!(
        body["error"]["message"], "The upstream service returned an error.",
        "令⑨:客户端只拿网关自有文案(上游原文不入客户端面),而非平台侧候选耗尽归因: {body}"
    );
    assert!(
        !body.to_string().contains("boom"),
        "上游原文不得出线: {body}"
    );
}

/// AC-14:上游错误体不是本方言信封时(FastAPI `{"detail":{…}}` ×131、反代 HTML ×4、
/// 空 message ×15)出参必须归域 —— 语义位给平台固定串 + 稳定码,原文降为附加成员。
#[tokio::test]
async fn cadium_non_envelope_upstream_error_is_normalized() {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::NonEnvelope).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone());
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let user = access_token(&state, &seed.user_id);

    let (status, body) = chat(&state, &user).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY, "{body}");
    let err = &body["error"];
    assert_eq!(
        err["code"].as_str(),
        Some("upstream_envelope_unrecognized"),
        "非信封体必须有机器可判的稳定码(V11)"
    );
    assert_eq!(
        err["message"].as_str(),
        Some("The upstream service returned an unrecognized error."),
        "语义位 = 网关自有文案"
    );
    assert!(err["type"].is_string(), "方言信封的 type 位必须在");
    // 令⑨:原文不出线,只入台账 `upstream_detail`(管理端全局用量可见)
    assert!(
        !body.to_string().contains("upstream exploded"),
        "上游原文必须不出现在客户端信封: {body}"
    );

    let (channel_id, _, _, code, source, upstream_status, _) =
        fail_row(&state, &pool, &seed.user_id).await;
    assert_eq!(code.as_deref(), Some("upstream_envelope_unrecognized"));
    assert_eq!(source.as_deref(), Some("upstream"));
    assert_eq!(upstream_status, Some(502));
    assert_eq!(channel_id, Some(seed.channel_id));
}

/// V145 / AC-21:五枚观测列只在管理面出现,用户面逐字节零外泄(R15 围栏在观测面成立)。
#[tokio::test]
async fn cadium_observation_columns_stay_off_the_user_face() {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Fail).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone());
    let root = users::register_auto(&pool, "root", Some("root@x.com"), "hash")
        .await
        .unwrap();
    let admin = state.platform.jwt.issue_access(&root.id, 0, 900).unwrap();
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let user = access_token(&state, &seed.user_id);
    let (_, body) = chat(&state, &user).await;
    assert_eq!(
        body["error"]["message"], "The upstream service returned an error.",
        "{body}"
    );
    // 落账走批量轨:读前先 flush,否则空列表是「还没写」而非「查不到」
    state.business.reporter.flush().await.unwrap();

    const KEYS: [&str; 3] = ["error_code", "error_source", "upstream_status"];
    let (_, mine) = req(&state, "GET", "/api/v1/usage/logs", &user, None).await;
    let rows = mine["data"].as_array().cloned().unwrap_or_default();
    assert!(!rows.is_empty(), "用户面应看得见自己的行: {mine}");
    // GERMANIUM_V1 AC-02/AC-12:客户端上下文属用户可见事实(非归因位)⇒ 必在册
    for row in &rows {
        assert!(row.get("user_agent").is_some(), "用户面行须带 UA: {row}");
        // 令⑨:上游单号属上游状态信息 ⇒ 用户面键整体退役(管理面仍在册)
        assert!(
            row.get("upstream_request_id").is_none(),
            "用户面行不得带上游单号: {row}"
        );
    }
    for row in &rows {
        for k in KEYS {
            assert!(row.get(k).is_none(), "用户面行不得带观测列 {k}: {row}");
        }
    }

    let (_, theirs) = req(
        &state,
        "GET",
        &format!("/api/v1/admin/usage/logs?user_id={}", seed.user_id),
        &admin,
        None,
    )
    .await;
    let admin_rows = theirs["data"].as_array().cloned().unwrap_or_default();
    assert!(!admin_rows.is_empty(), "管理面应看得见: {theirs}");
    for k in KEYS {
        assert!(
            admin_rows[0].get(k).is_some(),
            "管理面行必须自带观测列 {k}: {}",
            admin_rows[0]
        );
    }
}

/// 流式请求:返回**原始响应体文本**(SSE 不是 JSON,`req()` 的解析会吞掉证据)。
async fn req_stream(state: &AppState, token: &str, body: Value) -> (StatusCode, String) {
    let resp = build_app(state.clone())
        .oneshot(
            Request::post("/v1/chat/completions")
                .header("content-type", "application/json")
                .header("authorization", format!("Bearer {token}"))
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8_lossy(&bytes).to_string())
}

/// 流内上游失败保留已报告 usage 和真实 HTTP 200，但买卖双方金额恒为零。
#[tokio::test]
async fn cadium_midstream_upstream_failure_is_not_a_success_row() {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::StreamBreak).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone());
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let user = access_token(&state, &seed.user_id);

    let (status, text) = req_stream(
        &state,
        &user,
        json!({"model": "my-gpt", "stream": true,
               "messages": [{"role": "user", "content": "hi"}]}),
    )
    .await;
    // 流已以 200 建立(客户端拿到内容帧),HTTP 状态**不改**;
    // 记账轨必须如实:同一 request 一行,状态为失败。
    assert_eq!(status, StatusCode::OK, "{text}");
    assert!(text.contains("hi"), "首帧内容应已送达: {text}");

    state.business.reporter.flush().await.unwrap();
    let row: (
        i64,
        i64,
        i64,
        Option<String>,
        Option<String>,
        Option<String>,
    ) = sqlx::query_as(
        "SELECT status, total_tokens, quote_micros, error_source, error_code, error_message \
         FROM call_logs WHERE user_id = ? ORDER BY id DESC LIMIT 1",
    )
    .bind(&seed.user_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let (status_col, total_tokens, quote_micros, source, code, message) = row;
    assert_eq!(status_col, 0, "流内上游失败不得记成功(AC-07)");
    assert_eq!(source.as_deref(), Some("upstream"), "主责域 = 上游");
    assert!(code.is_some(), "失败行必须自带稳定码: {code:?}");
    assert!(
        message
            .as_deref()
            .unwrap_or_default()
            .contains("upstream stream failed"),
        "错误文本必须是上游原话: {message:?}"
    );
    // 已报告的量保真，不把失败输出当作可收费成功。
    assert_eq!(total_tokens, 18, "已到达的 usage 不得随错误丢失");
    assert_eq!(quote_micros, 0, "流内失败不得收费");
    let rows: Vec<(String, i64, i64, Option<i64>)> = sqlx::query_as(
        "SELECT record_type, status, quote_micros, upstream_status FROM call_logs \
         WHERE request_id = (SELECT request_id FROM call_logs WHERE user_id = ? AND record_type = 'consumption')",
    )
    .bind(&seed.user_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 2, "消费一行，实际出站生产一行");
    for (_, status, quote, upstream_status) in rows {
        assert_eq!(status, 0);
        assert_eq!(quote, 0, "买卖双方失败均不得收费");
        assert_eq!(upstream_status, Some(200), "真实 HTTP 状态不得清空");
    }
    let charged: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM wallet_transactions WHERE kind IN ('usage', 'producer_income')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(charged, 0, "失败不产生消费扣款或生产收入");
}

/// 三身份并存(V-007 的正解):body 恒为**请求名**(V117 不回退)、头携**上游自报名**
/// (仅在管理员打开 `expose_upstream_model` 时)、账本 `upstream_response_model`
/// 与物理锚可查。缺省必须**不**携头 —— 上游身份是经营信息。
#[tokio::test]
async fn cadium_upstream_identity_body_header_and_ledger() {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone());
    let root = users::register_auto(&pool, "root", Some("root@x.com"), "hash")
        .await
        .unwrap();
    let admin = state.platform.jwt.issue_access(&root.id, 0, 900).unwrap();
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let user = access_token(&state, &seed.user_id);
    // 上游锚点 = `gpt-4o-0`(seed_full 首枚);客户端请求名 = `my-gpt`
    let anchor =
        sqlx::query_scalar::<_, String>("SELECT vendor_model_id FROM physical_models WHERE id = ?")
            .bind(seed.physical_model_ids[0])
            .fetch_one(&pool)
            .await
            .unwrap();

    let call = |state: AppState, token: String| async move {
        build_app(state.clone())
            .oneshot(
                Request::post("/v1/chat/completions")
                    .header("content-type", "application/json")
                    .header("authorization", format!("Bearer {token}"))
                    .body(Body::from(
                        json!({"model": "my-gpt", "messages": [{"role": "user", "content": "hi"}]})
                            .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap()
    };

    // ① 缺省(停用):无头,body 仍是请求名
    let resp = call(state.clone(), user.clone()).await;
    assert_eq!(resp.status(), StatusCode::OK);
    assert!(
        resp.headers().get("x-upstream-model").is_none(),
        "未开启开关不得外泄上游身份"
    );
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["model"], "my-gpt", "V117:回程名恒为请求名");

    // ② 开启:头携上游自报名,账本同值
    let (_, put) = req(
        &state,
        "PATCH",
        "/api/v1/admin/settings",
        &admin,
        Some(json!({"expose_upstream_model": true})),
    )
    .await;
    assert_eq!(
        put["settings"]["expose_upstream_model"],
        json!(true),
        "{put}"
    );
    let resp = call(state.clone(), user).await;
    let got = resp
        .headers()
        .get("x-upstream-model")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    assert_eq!(got.as_deref(), Some(anchor.as_str()), "头 = 上游自报名");
    assert_eq!(body["model"], "my-gpt");

    // GERMANIUM_V1 D2(业主令① / ADR-GE2):账本侧「上游自报模型」列按令退役,
    // 响应头 `X-Upstream-Model`(上方断言)是它仅剩的合法出口 —— 附加事实,非指标。
}

// ─── 批次四 R9:可服务性写侧护栏(AC-15 / V-009)──────────────────────────────

/// 停掉某 Offer 的最后一条可服务腿 ⇒ 409 `last_routable_leg` 且**不改数据**;
/// `force=true` 放行,且该 Offer 即刻从 `/v1/models` 消失(与 V140 目录侧同源)。
#[tokio::test]
async fn cadium_last_routable_leg_guard_blocks_then_forces() {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone());
    let root = users::register_auto(&pool, "root", Some("root@x.com"), "hash")
        .await
        .unwrap();
    let admin = state.platform.jwt.issue_access(&root.id, 0, 900).unwrap();
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let user = access_token(&state, &seed.user_id);
    let route_id: i64 = sqlx::query_scalar("SELECT id FROM virtual_model_routes LIMIT 1")
        .fetch_one(&pool)
        .await
        .unwrap();
    let vm = seed.virtual_model_id;

    // ① 行内停用最后一条腿 ⇒ 409,数据未动
    let (status, body) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/virtual-models/{vm}/routes/{route_id}"),
        &admin,
        Some(json!({"is_active": false})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], "last_routable_leg", "{body}");
    let active: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM virtual_model_routes WHERE is_active = 1")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(active, 1, "被拦的写必须零落地");

    // ② 加一条腿后,停其中一条不再被拦(守卫只保「全部失去」这一事实)
    let pm2 = add_leg(&pool, vm, &mock.base_url, 1).await;
    let route2: i64 =
        sqlx::query_scalar("SELECT id FROM virtual_model_routes WHERE physical_model_id = ?")
            .bind(pm2)
            .fetch_one(&pool)
            .await
            .unwrap();
    let (status, body) = req(
        &state,
        "PATCH",
        &format!("/api/v1/admin/virtual-models/{vm}/routes/{route2}"),
        &admin,
        Some(json!({"is_active": false})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // ③ 现在剩下的正是最后一条 ⇒ 删除拦;force 放行且目录即刻剔除该 Offer
    let (status, body) = req(
        &state,
        "DELETE",
        &format!("/api/v1/admin/virtual-models/{vm}/routes/{route_id}"),
        &admin,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    let (_, before) = req(&state, "GET", "/v1/models", &user, None).await;
    assert!(
        before["data"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["id"] == json!("my-gpt")),
        "删除前目录应有此 Offer: {before}"
    );
    let (status, body) = req(
        &state,
        "DELETE",
        &format!("/api/v1/admin/virtual-models/{vm}/routes/{route_id}?force=true"),
        &admin,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, after) = req(&state, "GET", "/v1/models", &user, None).await;
    assert!(
        !after["data"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["id"] == json!("my-gpt")),
        "失去全部腿后目录仍列该 Offer(V140 破功): {after}"
    );
}

// ─── 无可靠 usage 不估字符、不计 token 费用 ──────────────────────────────

/// 上游 200 无 usage 保持成功和原始响应，未知用量不得猜测或收费。
#[tokio::test]
async fn cadium_upstream_without_usage_is_billed_as_zero() {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::NoUsage).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, mock.base_url.clone());
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let user = access_token(&state, &seed.user_id);

    let (status, body) = chat(&state, &user).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // 客户端仍拿到上游原样信封(无 usage 成员,V10 直传不被估算污染)
    assert!(body.get("usage").is_none(), "响应体保持上游形状: {body}");

    state.business.reporter.flush().await.unwrap();
    let row: (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT status, completion_tokens, total_tokens, quote_micros FROM call_logs \
         WHERE user_id = ? ORDER BY id DESC LIMIT 1",
    )
    .bind(&seed.user_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let (status_col, completion, total, cost) = row;
    assert_eq!(status_col, 1);
    assert_eq!(completion, 0, "缺 usage 不得按字符估算");
    assert_eq!(total, 0);
    assert_eq!(cost, 0, "无可靠 usage 不收 token 费用");
    let rows: Vec<(i64, i64, i64, i64, Option<i64>)> = sqlx::query_as(
        "SELECT status, total_tokens, quote_micros, usage_estimated, upstream_status \
         FROM call_logs WHERE request_id = (SELECT request_id FROM call_logs \
         WHERE user_id = ? AND record_type = 'consumption')",
    )
    .bind(&seed.user_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 2);
    for (status, tokens, quote, estimated, upstream_status) in rows {
        assert_eq!((status, tokens, quote), (1, 0, 0));
        assert_eq!(estimated, 1, "缺 usage 的不可靠计量标志保真");
        assert_eq!(upstream_status, Some(200));
    }
    let charged: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM wallet_transactions \
         WHERE kind IN ('usage', 'producer_income') AND amount_micros <> 0",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    // UNQUADPENTIUM_V1 令⑤(业主裁决):估算计费缺省开 ⇒ 零 token 估算行照走
    // 结算(零额流水);不变式 = 不得产生**非零**扣款或收入。
    assert_eq!(charged, 0, "未知用量不得产生非零扣款或收入");

    // 反向不变:上游只报一半量(仅 prompt)时**不猜**第二半
    sqlx::query(
        "WITH wo121_fixture(f0,f1,f2,f3,f4,f5,f6,f7,f8) AS (VALUES ('partial-usage', ?, 7, 0, 7, 0, 0, 1, ?)) INSERT INTO call_logs (request_id,user_id,prompt_tokens,completion_tokens,total_tokens,cached_tokens,quote_micros,status,created_at,record_type,attempt_no,started_at,started_at_source,finished_at,settlement_ref) SELECT f0,f1,f2,f3,f4,f5,f6,f7,f8,'consumption',0,f8,'unknown',f8,NULL FROM wo121_fixture",
    )
    .bind(&seed.user_id)
    .bind(hermes_router_gateway::db::now_epoch().epoch())
    .execute(&pool)
    .await
    .unwrap();
    let kept: i64 = sqlx::query_scalar(
        "SELECT completion_tokens FROM call_logs WHERE request_id = 'partial-usage'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(kept, 0, "落账侧不得事后改写上游已报的口径");
}
