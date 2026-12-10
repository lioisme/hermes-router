//! PRISM_V1 专项验收(任务书 §6.2):计价倍率 · 额度窗口 · 上游统计 ·
//! 兑换码 · 路由自定义输入 · 邮件主题治理。

#![allow(unused_imports, dead_code, unused_variables)]

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_router_gateway::{build_app, db::users, AppState};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

async fn req(
    state: &AppState,
    method: &str,
    uri: &str,
    token: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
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

/// chat 调用(返回响应状态,不强制 200 —— 额度窗口用例需要观测 429)。
async fn chat_status(state: &AppState, token: &str) -> StatusCode {
    let mut builder = Request::builder()
        .method("POST")
        .uri("/v1/chat/completions")
        .header("content-type", "application/json");
    for (k, v) in bearer(token) {
        builder = builder.header(k.unwrap(), v);
    }
    let resp = build_app(state.clone())
        .oneshot(
            builder
                .body(Body::from(
                    json!({"model":"my-gpt","messages":[{"role":"user","content":"hi"}]})
                        .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    resp.status()
}

struct PrismSeed {
    user_id: String,
    state: AppState,
    pool: sqlx::SqlitePool,
    _dir: tempfile::TempDir,
    admin: String,
    user: String,
    plan_id: i64,
    virtual_model_id: i64,
    channel_id: i64,
    /// 基准单价调用成本(seed 三价 input 10 / output 30 / cache 2)
    baseline_cost: f64,
}

async fn seed_prism() -> PrismSeed {
    let (pool, dir) = setup_db().await;
    let mock = spawn_mock_upstream(MockMode::Ok).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into());
    // 首用户 = 管理员
    let root = users::register_auto(&pool, "root", Some("root@x.com"), "hash")
        .await
        .unwrap();
    let admin = state.platform.jwt.issue_access(&root.id, 0, 900).unwrap();
    let seed = seed_full(&pool, &mock.base_url, "priority_weight", 1).await;
    let user = access_token(&state, &seed.user_id);
    // 基准单价调用(multiplier 缺省 1.0)
    assert_eq!(chat_status(&state, &user).await, StatusCode::OK);
    state.business.reporter.flush().await.unwrap();
    // WO-151(业主令②):缺省方向 = all(三向 + total 信封);基线成本取消费单形。
    let (_, summary) = req(
        &state,
        "GET",
        "/api/v1/usage/summary?direction=consumed",
        &user,
        None,
    )
    .await;
    let baseline_cost = summary["cost"].as_f64().expect("summary cost");
    assert!(baseline_cost > 0.0, "baseline cost must be positive");
    PrismSeed {
        state,
        pool,
        _dir: dir,
        admin,
        user,
        plan_id: seed.plan_id,
        user_id: seed.user_id.clone(),
        virtual_model_id: seed.virtual_model_id,
        channel_id: seed.channel_id,
        baseline_cost,
    }
}

// ─── COBALT_V1 D12 计价单轨(取代 PRISM D1 倍率)─────────────────────────────
//
// 业主第四十九次后令⑫:「平台模型价格**就是原价、没有两种价格**」。旧形态
// 「定价 × 倍率」的第二价格轨整体退役(V352)—— 倍率请求字段被忽略、出参不再
// 含 `price_multiplier`;计费恒吃三价直算。

#[tokio::test]
async fn price_multiplier_field_retired_and_cost_unchanged() {
    let s = seed_prism().await;
    // 携带退役字段 `price_multiplier` 的写请求:被 serde 忽略(零兼容),不报错
    let (status, body) = req(
        &s.state,
        "PATCH",
        &format!("/api/v1/admin/virtual-models/{}", s.virtual_model_id),
        &s.admin,
        Some(json!({"price_multiplier": 2.0})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let body = unw(&body, "virtual_model");
    assert!(
        body.get("price_multiplier").is_none(),
        "出参不得再有 price_multiplier 第二价格轨(V352): {body}"
    );
    // 计费不变(无第二轨 ⇒ 调用 cost 仍 = 基准)
    assert_eq!(chat_status(&s.state, &s.user).await, StatusCode::OK);
    s.state.business.reporter.flush().await.unwrap();
    // WO-151(业主令②):缺省方向 = all(三向 + total 信封);成本取消费单形。
    let (_, summary) = req(
        &s.state,
        "GET",
        "/api/v1/usage/summary?direction=consumed",
        &s.user,
        None,
    )
    .await;
    let total = summary["cost"].as_f64().unwrap();
    assert!(
        (total - s.baseline_cost * 2.0).abs() < 1e-9,
        "倍率字段退役 ⇒ 两笔调用各 = 基准:实得 {total},期望 {}",
        s.baseline_cost * 2.0
    );
}

#[tokio::test]
async fn free_tier_keeps_prices_and_suffix() {
    let s = seed_prism().await;
    // WO-111 S01 改判(判据对齐,非放宽):LAWRENCIUM D6(令⑩)「类型不影响价格
    // 设置 —— free 档保留原价」被 ROENTGENIUM TG07(WO-108)细化 —— free 由售出
    // 倍率实现,free 档倍率仅 0(`free_multiplier_must_be_zero`),基准价仍自由。
    // ① 切 free 缺省保留非 0 倍率 → 400 稳定码(闸判据钉死);
    // ② 显式 sale_multiplier=0 → 200,基准价保留(「类型不影响价格」原判据不变)。
    let (status, body) = req(
        &s.state,
        "PATCH",
        &format!("/api/v1/admin/virtual-models/{}", s.virtual_model_id),
        &s.admin,
        Some(json!({"model_tier": "free"})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "free_multiplier_must_be_zero");

    let (status, body) = req(
        &s.state,
        "PATCH",
        &format!("/api/v1/admin/virtual-models/{}", s.virtual_model_id),
        &s.admin,
        Some(json!({"model_tier": "free", "sale_multiplier": 0})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let body = unw(&body, "virtual_model");
    assert_eq!(body["model_tier"], "free");
    assert!(
        body["input_price"].as_f64().unwrap() > 0.0,
        "free 档不得强制清零价格: {body}"
    );
    assert!(
        body["name"].as_str().unwrap().ends_with(":free"),
        "免费档名自动补 `:free`: {body}"
    );
}

// ─── D3 额度窗口(滚动)────────────────────────────────────────────────────────

#[tokio::test]
async fn upstream_summary_grouped_by_channel_and_physical_model() {
    let s = seed_prism().await;
    // 仅消费种子基准笔(1 条成功落账)
    s.state.business.reporter.flush().await.unwrap();
    // channel 维度(WO-151 业主令②:缺省 all = 多向分组信封;单列表锚显式 consumed)
    let (_, body) = req(
        &s.state,
        "GET",
        "/api/v1/admin/usage/summary?group_by=channel&direction=consumed",
        &s.admin,
        None,
    )
    .await;
    let groups = body["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 1, "{body}");
    assert_eq!(groups[0]["calls"], 1);
    assert!(groups[0]["name"].is_string(), "渠道 slug 应有显示名");
    assert!(groups[0]["success_rate"].as_f64().unwrap() > 0.99);
    // APEX_V1 D4:分组态补 cached_tokens 列(与 totals 轨同口径)
    assert!(groups[0]["cached_tokens"].is_i64(), "{body}");

    // APEX_V1 D4:admin timeseries 新形态 —— channel 筛选 + granularity =
    // {granularity, points} 信封(供应商 ⑧ 用量趋势数据源;缺省 30 天窗覆盖种子)。
    // APOGEE D2.4:days 兼容形态已物理退役。
    let (_, body) = req(
        &s.state,
        "GET",
        &format!(
            "/api/v1/admin/usage/timeseries?channel_id={}&granularity=day",
            s.channel_id
        ),
        &s.admin,
        None,
    )
    .await;
    assert_eq!(body["granularity"], "day", "{body}");
    assert!(body["points"].is_array(), "{body}");
    // APOGEE D2.4:days 兼容信封物理退役(缺省 30 天窗统一信封,无 days 键)
    let (_, body) = req(
        &s.state,
        "GET",
        "/api/v1/admin/usage/timeseries",
        &s.admin,
        None,
    )
    .await;
    assert_eq!(body["granularity"], "day", "{body}");
    assert!(body.get("days").is_none(), "days 兼容键零残留: {body}");
    // 逐 Key 用量 = group_by=credential + channel_id(P10 组合筛选)
    let (_, body) = req(
        &s.state,
        "GET",
        &format!(
            "/api/v1/admin/usage/summary?group_by=credential&channel_id={}&direction=consumed",
            s.channel_id
        ),
        &s.admin,
        None,
    )
    .await;
    assert!(body["groups"].is_array(), "{body}");
    // physical_model 维度
    let (_, body) = req(
        &s.state,
        "GET",
        "/api/v1/admin/usage/summary?group_by=physical_model&direction=consumed",
        &s.admin,
        None,
    )
    .await;
    let groups = body["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0]["calls"], 1);
    // logs 按渠道筛选
    let (_, body) = req(
        &s.state,
        "GET",
        &format!(
            "/api/v1/admin/usage/logs?channel_id={}&direction=consumed",
            s.channel_id
        ),
        &s.admin,
        None,
    )
    .await;
    assert_eq!(body["total"], 1);
    // 非法维度
    let (status, body) = req(
        &s.state,
        "GET",
        "/api/v1/admin/usage/summary?group_by=nope",
        &s.admin,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "invalid_usage_group_by");
    let _ = &s.pool;
}

// ─── D6 兑换码 ───────────────────────────────────────────────────────────────

#[tokio::test]
async fn redeem_code_full_lifecycle() {
    let s = seed_prism().await;
    // 生成(明码一次性返回;展示分组形态)
    let (status, body) = req(
        &s.state,
        "POST",
        "/api/v1/admin/redeem-codes",
        &s.admin,
        Some(json!({"count": 2, "value": 5.0, "memo": "smoke batch"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let codes = body["codes"].as_array().unwrap();
    assert_eq!(codes.len(), 2);
    let code = codes[0].as_str().unwrap();
    assert_eq!(code.len(), "XXXXX-XXXXX-XXXXX-XXXXX".len());
    // 参数校验
    let (status, body) = req(
        &s.state,
        "POST",
        "/api/v1/admin/redeem-codes",
        &s.admin,
        Some(json!({"count": 0, "value": 5.0})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "invalid_redeem_count");
    // LUTETIUM_V2 D3:起始余额(核销断言的基准;夹具注资见 common::fund_wallet)
    let (_, w0) = req(&s.state, "GET", "/api/v1/wallet", &s.user, None).await;
    let before = w0["balance"].as_f64().unwrap();
    // 核销:入账 + 流水
    let (status, body) = req(
        &s.state,
        "POST",
        "/api/v1/wallet/redeem",
        &s.user,
        Some(json!({"code": code})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["value"], 5.0);
    // LUTETIUM_V2 D3:夹具已注资(预授权冻结需要余额)⇒ 断言**增量**而非绝对值
    // (核销本身的可判事实 = 「余额涨了 5.00」,与起始余额无关)。
    assert!(
        (body["balance"].as_f64().unwrap() - (before + 5.0)).abs() < 1e-9,
        "核销入账 = +5.00:开始 {before},结束 {}",
        body["balance"]
    );
    let (_, wallet) = req(&s.state, "GET", "/api/v1/wallet", &s.user, None).await;
    assert!(
        (wallet["balance"].as_f64().unwrap() - (before + 5.0)).abs() < 1e-9,
        "钱包余额随核销入账 +5.00"
    );
    // 重复核销 → 409 redeem_used;未知码 → 404 redeem_invalid;小写输入归一有效
    let (status, body) = req(
        &s.state,
        "POST",
        "/api/v1/wallet/redeem",
        &s.user,
        Some(json!({"code": code})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], "redeem_used");
    let (status, body) = req(
        &s.state,
        "POST",
        "/api/v1/wallet/redeem",
        &s.user,
        Some(json!({"code": "ZZZZZ-ZZZZZ-ZZZZZ-ZZZZZ"})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["error"]["code"], "redeem_invalid");
    // 小写 + 混淆字符(I/L→1,O→0)归一后命中同码
    let lower: String = code.chars().map(|c| c.to_ascii_lowercase()).collect();
    let (status, _) = req(
        &s.state,
        "POST",
        "/api/v1/wallet/redeem",
        &s.user,
        Some(json!({"code": lower})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "归一后命中已核销码");
    // 停用后核销 → 409 redeem_inactive;已核销码删除 → 409
    let (_, list) = req(
        &s.state,
        "GET",
        "/api/v1/admin/redeem-codes?status=unused",
        &s.admin,
        None,
    )
    .await;
    let unused = list["redeem_codes"].as_array().unwrap();
    assert_eq!(unused.len(), 1, "{list}");
    let unused_id = unused[0]["id"].as_i64().unwrap();
    let (status, _) = req(
        &s.state,
        "PATCH",
        &format!("/api/v1/admin/redeem-codes/{unused_id}"),
        &s.admin,
        Some(json!({"is_active": false})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let raw_second = codes[1].as_str().unwrap();
    let (status, body) = req(
        &s.state,
        "POST",
        "/api/v1/wallet/redeem",
        &s.user,
        Some(json!({"code": raw_second})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], "redeem_inactive");
    // CREST_V1 D2:管理端无限制删除 —— 已核销码亦可删(账目史在 wallet_transactions)
    let (_, used_list) = req(
        &s.state,
        "GET",
        "/api/v1/admin/redeem-codes?status=used",
        &s.admin,
        None,
    )
    .await;
    let used_id = used_list["redeem_codes"].as_array().unwrap()[0]["id"]
        .as_i64()
        .unwrap();
    let (status, body) = req(
        &s.state,
        "DELETE",
        &format!("/api/v1/admin/redeem-codes/{used_id}"),
        &s.admin,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, _) = req(
        &s.state,
        "DELETE",
        &format!("/api/v1/admin/redeem-codes/{unused_id}"),
        &s.admin,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

/// UNBIQUADIUM_V1 D7(WO-122 令⑦):一码多兑 —— max_uses=2 的码由两个用户各兑
/// 一次成功;同用户重复兑 / 第三个用户兑 = 409 `redeem_used`(「已核销」文案,
/// 禁落 `redeem_invalid` 无效);admin 列表 uses/max_uses 与 status=used 按
/// claims 计数派生;stats 同口径。
#[tokio::test]
async fn redeem_code_multi_use_lifecycle() {
    let s = seed_prism().await;
    // 生成 max_uses=2 的码(旋钮随响应回显)
    let (status, body) = req(
        &s.state,
        "POST",
        "/api/v1/admin/redeem-codes",
        &s.admin,
        Some(json!({"count": 1, "value": 5.0, "max_uses": 2, "memo": "multi"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["max_uses"], 2, "{body}");
    let code = body["codes"][0].as_str().unwrap().to_string();
    // 越界 max_uses → 400 invalid_redeem_max_uses
    let (status, body) = req(
        &s.state,
        "POST",
        "/api/v1/admin/redeem-codes",
        &s.admin,
        Some(json!({"count": 1, "value": 5.0, "max_uses": 0})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "invalid_redeem_max_uses", "{body}");
    // 用户 B / C(种子用户 = A)
    let b = users::register_auto(&s.pool, "multi-b", None, "h")
        .await
        .unwrap();
    let c = users::register_auto(&s.pool, "multi-c", None, "h")
        .await
        .unwrap();
    let btok = access_token(&s.state, &b.id);
    let ctok = access_token(&s.state, &c.id);
    // A 兑 → 200
    let (status, body) = req(
        &s.state,
        "POST",
        "/api/v1/wallet/redeem",
        &s.user,
        Some(json!({"code": code})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["value"], 5.0);
    // A 再兑 → 409 已核销(同码同人限一次)
    let (status, body) = req(
        &s.state,
        "POST",
        "/api/v1/wallet/redeem",
        &s.user,
        Some(json!({"code": code})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], "redeem_used", "{body}");
    // B 兑 → 200(第二次 = 用尽)
    let (status, body) = req(
        &s.state,
        "POST",
        "/api/v1/wallet/redeem",
        &btok,
        Some(json!({"code": code})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // C 兑 → 409 已核销(次数用尽;禁 404 无效)
    let (status, body) = req(
        &s.state,
        "POST",
        "/api/v1/wallet/redeem",
        &ctok,
        Some(json!({"code": code})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], "redeem_used", "{body}");
    // admin 列表:status=used 命中,uses=2 / max_uses=2
    let (_, list) = req(
        &s.state,
        "GET",
        "/api/v1/admin/redeem-codes?status=used",
        &s.admin,
        None,
    )
    .await;
    let rows = list["redeem_codes"].as_array().unwrap();
    assert_eq!(rows.len(), 1, "{list}");
    assert_eq!(rows[0]["uses"], 2, "{list}");
    assert_eq!(rows[0]["max_uses"], 2, "{list}");
    assert_eq!(rows[0]["status"], "used", "{list}");
    // 统计同口径
    let (_, stats) = req(
        &s.state,
        "GET",
        "/api/v1/admin/redeem-codes/stats",
        &s.admin,
        None,
    )
    .await;
    assert_eq!(stats["stats"]["used"], 1, "{stats}");
    assert_eq!(stats["stats"]["unused"], 0, "{stats}");
}

/// SPECTRUM_V1 D4:兑换码批量管理(部分成功契约)+ 明文回看(reveal)。
#[tokio::test]
async fn redeem_code_batch_and_reveal() {
    let s = seed_prism().await;
    let (status, body) = req(
        &s.state,
        "POST",
        "/api/v1/admin/redeem-codes",
        &s.admin,
        Some(json!({"count": 3, "value": 2.0, "memo": "spectrum batch"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let codes = body["codes"].as_array().unwrap();
    // 列表遮蔽展示;id 倒排(时间序)= 生成序反转
    let (_, list) = req(
        &s.state,
        "GET",
        "/api/v1/admin/redeem-codes?status=unused",
        &s.admin,
        None,
    )
    .await;
    let rows = list["redeem_codes"].as_array().unwrap();
    assert_eq!(rows.len(), 3, "{list}");
    assert!(rows[0]["code"].as_str().unwrap().contains('…'));
    let ids: Vec<i64> = rows.iter().map(|r| r["id"].as_i64().unwrap()).collect();
    // reveal:与生成一次性明码逐字一致(5-5-5-5 分组);rows[0] 为末位生成码
    let (status, revealed) = req(
        &s.state,
        "GET",
        &format!("/api/v1/admin/redeem-codes/{}/reveal", ids[0]),
        &s.admin,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{revealed}");
    assert_eq!(revealed["code"], codes[2]);
    // 未知 id → 404
    let (status, _) = req(
        &s.state,
        "GET",
        "/api/v1/admin/redeem-codes/999999/reveal",
        &s.admin,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // 批量停用全成功;停用生效后核销 → redeem_inactive(证明写库生效)
    let (status, body) = req(
        &s.state,
        "POST",
        "/api/v1/admin/redeem-codes/batch",
        &s.admin,
        Some(json!({"ids": ids, "op": "disable"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["succeeded"], 3);
    let (status, body) = req(
        &s.state,
        "POST",
        "/api/v1/wallet/redeem",
        &s.user,
        Some(json!({"code": codes[0]})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], "redeem_inactive");
    // 批量启用回位;核销 codes[0](id 最小 = ids[2])成功
    let (status, body) = req(
        &s.state,
        "POST",
        "/api/v1/admin/redeem-codes/batch",
        &s.admin,
        Some(json!({"ids": ids, "op": "enable"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["succeeded"], 3);
    let (status, _) = req(
        &s.state,
        "POST",
        "/api/v1/wallet/redeem",
        &s.user,
        Some(json!({"code": codes[0]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // CREST_V1 D2:启停守卫退役 —— 已核销行亦可批量停用/启用(部分成功契约保留,
    // 失败类仅剩「不存在」)。核销史行不受影响(账目在 wallet_transactions)。
    let used_id = ids[2];
    let (status, body) = req(
        &s.state,
        "POST",
        "/api/v1/admin/redeem-codes/batch",
        &s.admin,
        Some(json!({"ids": [used_id, ids[0]], "op": "disable"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["succeeded"], 2);
    assert_eq!(body["failed"], 0);
    // 批量删除:已核销 + 不存在 + 干净行 → succeeded 2,failed 1(唯一失败类 = 不存在)
    let (status, body) = req(
        &s.state,
        "POST",
        "/api/v1/admin/redeem-codes/batch",
        &s.admin,
        Some(json!({"ids": [used_id, 999999, ids[0]], "op": "delete"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["succeeded"], 2);
    assert_eq!(body["failed"], 1);
    let errs: Vec<String> = body["results"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["ok"] == false)
        .map(|r| r["error"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(errs, vec!["resource not found".to_string()], "{body}");
    // 已核销码已随批删移除 → reveal 404(码行删除不连坐流水)
    let (status, _) = req(
        &s.state,
        "GET",
        &format!("/api/v1/admin/redeem-codes/{used_id}/reveal"),
        &s.admin,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "已核销码可删,删后不可回看");
}

// ─── D9 路由自定义输入 ───────────────────────────────────────────────────────

#[tokio::test]
async fn route_custom_input_creates_manual_physical_model() {
    let s = seed_prism().await;
    // 自定义输入(channel_id + vendor_model_id)→ 201 + 附 physical_model 快照
    let (status, body) = req(
        &s.state,
        "POST",
        &format!("/api/v1/admin/virtual-models/{}/routes", s.virtual_model_id),
        &s.admin,
        Some(json!({
            "channel_id": s.channel_id,
            "vendor_model_id": "my-custom-wire-id",
            "weight": 100,
            "priority": 5,
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let body = unw(&body, "route");
    assert_eq!(body["physical_model_id"], body["physical_model"]["id"]);
    assert!(
        body["physical_model"].get("source").is_none(),
        "APEX_V1 D9:自动建模快照出参无 source 键"
    );
    assert_eq!(
        body["physical_model"]["vendor_model_id"],
        "my-custom-wire-id"
    );
    // 同渠道同 wire 锚重复 → 409 physical_model_anchor_conflict(PINNACLE D4:锚即身份)
    let (status, body) = req(
        &s.state,
        "POST",
        &format!("/api/v1/admin/virtual-models/{}/routes", s.virtual_model_id),
        &s.admin,
        Some(json!({
            "channel_id": s.channel_id,
            "vendor_model_id": "my-custom-wire-id",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], "physical_model_anchor_conflict");
    // 目标歧义:双填 / 双空 → 400 route_target_ambiguous
    // DUBNIUM D4:「双填」= 直选(physical_model_uid)∧(channel_id+vendor_model_id)
    // 同时在场 ⇒ 需一枚可解行 uid,先落一枚参照模型取 uid
    let (status, ambig_pm) = req(
        &s.state,
        "POST",
        "/api/v1/admin/physical-models",
        &s.admin,
        Some(json!({"channel_id": s.channel_id, "vendor_model_id": "ambig-ref"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{ambig_pm}");
    let ambig_uid = unw(&ambig_pm, "physical_model")["id"]
        .as_str()
        .unwrap()
        .to_string();
    for payload in [
        json!({"physical_model_uid": ambig_uid, "channel_id": s.channel_id, "vendor_model_id": "x"}),
        json!({}),
        json!({"channel_id": s.channel_id}),
        json!({"vendor_model_id": "x"}),
    ] {
        let (status, body) = req(
            &s.state,
            "POST",
            &format!("/api/v1/admin/virtual-models/{}/routes", s.virtual_model_id),
            &s.admin,
            Some(payload),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(body["error"]["code"], "route_target_ambiguous");
    }
    // 既有模型直选契约不回归:新建一个 manual 物理模型(无路由)再直选 → 201
    let (status, pm) = req(
        &s.state,
        "POST",
        "/api/v1/admin/physical-models",
        &s.admin,
        Some(json!({
            "channel_id": s.channel_id,
            "vendor_model_id": "direct-select-target",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{pm}");
    let pm = unw(&pm, "physical_model");
    let (status, _) = req(
        &s.state,
        "POST",
        &format!("/api/v1/admin/virtual-models/{}/routes", s.virtual_model_id),
        &s.admin,
        Some(json!({"physical_model_uid": pm["id"], "weight": 100, "priority": 0})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
}

// ─── D7 邮件主题治理 ─────────────────────────────────────────────────────────

#[tokio::test]
async fn mail_theme_view_instantiate_and_restore() {
    let s = seed_prism().await;
    // 主题清单(动态)
    let (_, body) = req(&s.state, "GET", "/api/v1/admin/mail-themes", &s.admin, None).await;
    let themes = body["themes"].as_array().unwrap();
    assert!(themes.contains(&json!("classic")));
    // 查看:6 槽样例渲染(subject/html/txt 全非空)
    let (_, body) = req(
        &s.state,
        "GET",
        "/api/v1/admin/mail-themes/classic/content",
        &s.admin,
        None,
    )
    .await;
    let slots = body["slots"].as_array().unwrap();
    assert_eq!(slots.len(), 6, "{body}");
    for slot in slots {
        assert!(!slot["subject"].as_str().unwrap().is_empty());
        assert!(slot["html"].as_str().unwrap().contains('<'));
        assert!(!slot["txt"].as_str().unwrap().is_empty());
    }
    // 未知主题 → 404 theme_not_found
    let (status, body) = req(
        &s.state,
        "GET",
        "/api/v1/admin/mail-themes/nope/content",
        &s.admin,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["error"]["code"], "theme_not_found");
    // 实例化 → 201 快照,6 槽全覆盖(快照契约 = {"set": {...}})
    let (status, body) = req(
        &s.state,
        "POST",
        "/api/v1/admin/mail-themes/minimal/instantiate",
        &s.admin,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let set = &body["set"];
    assert_eq!(set["templates"].as_array().unwrap().len(), 6);
    let set_id = set["id"].as_i64().unwrap();
    // 绑定到 register 场景 → 一键恢复 → 全场景回落内置 classic
    let (status, _) = req(
        &s.state,
        "PATCH",
        "/api/v1/admin/mail-template-bindings",
        &s.admin,
        Some(json!({
            "purpose": "register",
            "target": {"kind": "set", "value": set_id.to_string()}
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, body) = req(
        &s.state,
        "PATCH",
        "/api/v1/admin/mail-template-bindings/restore",
        &s.admin,
        None,
    )
    .await;
    let bindings = body["bindings"].as_array().unwrap();
    assert_eq!(bindings.len(), 3);
    for b in bindings {
        assert_eq!(b["kind"], "builtin");
        assert_eq!(b["theme"], "classic");
    }
}

// ─── 15D D02:按量/按次双计价 ────────────────────────────────────────────────
// 业主第十五次需求②:「按量/按次双计价」。per_request 模式应付恒为按次单价,
// Token 仅观测;free 档按次价也必须 0(免费档「价格恒 0」是事实约束)。

#[tokio::test]
async fn dual_pricing_per_request_charges_fixed_per_call() {
    let s = seed_prism().await;
    // 切到按次:每调用恒 2.5 微 USD(无论 Token),三价保留为观测
    let (status, body) = req(
        &s.state,
        "PATCH",
        &format!("/api/v1/admin/virtual-models/{}", s.virtual_model_id),
        &s.admin,
        Some(json!({"pricing_mode": "per_request", "price_per_request": 2.5})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let vm = unw(&body, "virtual_model");
    assert_eq!(vm["pricing_mode"], "per_request");
    assert_eq!(vm["price_per_request"], 2.5);

    // 按次计费:应付恒 = 2.5(cost_micros 单点分派;额度 0 → 实付 ≡ 应付)。
    // seed_prism 已有一笔 per_token 基准行 —— 断言改用增量,避免浮点混入。
    assert_eq!(chat_status(&s.state, &s.user).await, StatusCode::OK);
    s.state.business.reporter.flush().await.unwrap();
    // WO-151(业主令②):缺省方向 = all(三向 + total 信封);成本取消费单形。
    let (_, summary) = req(
        &s.state,
        "GET",
        "/api/v1/usage/summary?direction=consumed",
        &s.user,
        None,
    )
    .await;
    let cost = summary["cost"].as_f64().expect("summary cost");
    let delta = cost - s.baseline_cost;
    assert!(
        (delta - 2.5).abs() < 1e-6,
        "按次模式应付恒为按次单价,与 Token 无关: delta={delta}"
    );
}

#[tokio::test]
async fn dual_pricing_free_tier_accepts_per_request_price() {
    let s = seed_prism().await;
    // WO-111 S01 改判(判据对齐,非放宽):TG07 下 free 档按次价(基准价族)仍自由
    // 设置,唯档位倍率须 0 —— 显式 sale_multiplier=0 同报 → 200;price_per_request
    // 非 0 保留(payer = 平台,免费由倍率实现)。
    let (status, body) = req(
        &s.state,
        "PATCH",
        &format!("/api/v1/admin/virtual-models/{}", s.virtual_model_id),
        &s.admin,
        Some(
            json!({"model_tier": "free", "sale_multiplier": 0, "pricing_mode": "per_request", "price_per_request": 1.0}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let body = unw(&body, "virtual_model");
    assert_eq!(body["price_per_request"].as_f64().unwrap(), 1.0);
    assert_eq!(body["model_tier"], "free");
}

#[tokio::test]
async fn dual_pricing_rejects_unknown_mode() {
    let s = seed_prism().await;
    let (status, body) = req(
        &s.state,
        "PATCH",
        &format!("/api/v1/admin/virtual-models/{}", s.virtual_model_id),
        &s.admin,
        Some(json!({"pricing_mode": "per_batch"})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "invalid_pricing_mode", "{body}");
}

// ─── 15D D03:订阅只影响价格、超限可配 ──────────────────────────────────────
// 额度窗口命中 = 计划超限;缺省 continue_billing 放行继续计费(实付 = 模型价),
// reject_429 恢复额度窗 429。订阅永不作为访问授权门。
