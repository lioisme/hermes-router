//! APOGEE_V1 §11.4/§11.7 查询门面契约:双轨恒等 · 额度与报表同轨 · E5 复验 · 信封单形。
//!
//! 与 `usage_spec.rs` 内单测的分工:单测锁算子(谓词生成/桶键/日界),此处锁
//! **契约** —— 在真实库 + 真实写入路径(AFTER INSERT 触发器维护 rollup)上,
//! 以随机维度组合压双轨一致性,并用 HTTP 端点断言信封与 E5 的 P0 回归。

use hermes_router_usage_sqlite::UsageSpecExec;
mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use hermes_core_data::epoch::Outcome;
use hermes_core_data::PageWindow;
use hermes_router_gateway::{build_app, db, AppState};
use hermes_router_usage_sqlite::spec::{Grain, GroupDim, UsageRange, UsageScope, UsageSpec};
use http_body_util::BodyExt;
use serde_json::Value;
use sqlx::SqlitePool;
use tower::ServiceExt;

// ─── 夹具 ───────────────────────────────────────────────────────────────────

/// 固定基准时(2026-03-05T00:00:00Z),避免依赖 `now` 导致用例随时间漂移。
fn base_day() -> i64 {
    chrono::DateTime::parse_from_rfc3339("2026-03-05T00:00:00Z")
        .unwrap()
        .timestamp()
}

struct Fixture {
    pool: SqlitePool,
    user_a: String,
    user_b: String,
    vm1: i64,
    vm2: i64,
    channel: i64,
    pm: i64,
}

/// 播种覆盖各维度组合的明细行。**经真实写入路径**:`call_logs` 的 AFTER INSERT
/// 触发器同步 upsert rollup —— 恒等断言因此覆盖「触发器与回填两写入点同构」,
/// 而非仅仅测查询算子。
async fn seed_fixture() -> (Fixture, tempfile::TempDir) {
    let (pool, dir) = setup_db().await;
    let seed = seed_full(&pool, "http://127.0.0.1:1", "priority_weight", 1).await;
    let vm2 = db::virtual_models::create(&pool, "vm-b", "", 1_000, 2_000, 0, "normal", true)
        .await
        .unwrap();
    let user_b = db::users::register_auto(&pool, "bob", None, "hash")
        .await
        .unwrap();

    let f = Fixture {
        pool: pool.clone(),
        user_a: seed.user_id,
        user_b: user_b.id,
        vm1: seed.virtual_model_id,
        vm2: vm2.id,
        channel: seed.channel_id,
        pm: seed.physical_model_ids[0],
    };

    // 维度笛卡尔积 × 小时分布(跨两个 UTC 日,供区间维筛选)
    let hours = [0i64, 1, 2, 3, 4, 5, 19, 20, 21, 22, 23, 24];
    let mut counter = 0usize;
    for uid in [Some(f.user_a.clone()), Some(f.user_b.clone()), None] {
        for vmid in [Some(f.vm1), Some(f.vm2), None] {
            for status in [1, 0] {
                for ch in [Some(f.channel), None] {
                    for pm in [Some(f.pm), None] {
                        let hour = hours[counter % hours.len()];
                        let cost = (counter as i64 % 7) * 1_000 + 1;
                        sqlx::query(
                            "WITH wo121_fixture(f0,f1,f2,f3,f4,f5,f6,f7,f8,f9,f10,f11,f12) AS (VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)) INSERT INTO call_logs (request_id,user_id,virtual_model_id,channel_id,physical_model_id,prompt_tokens,completion_tokens,total_tokens,cached_tokens,quote_micros,list_micros,status,created_at,record_type,attempt_no,started_at,started_at_source,finished_at,settlement_ref) SELECT f0,f1,f2,f3,f4,f5,f6,f7,f8,f9,f10,f11,f12,'consumption',0,f12,'unknown',f12,NULL FROM wo121_fixture",
                        )
                        .bind(format!("req-{counter}"))
                        .bind(uid.clone())
                        .bind(vmid)
                        .bind(ch)
                        .bind(pm)
                        .bind(counter as i64 % 11)
                        .bind(counter as i64 % 5)
                        .bind(counter as i64 % 13)
                        .bind(counter as i64 % 3)
                        .bind(cost)
                        .bind(cost)
                        .bind(status)
                        .bind(base_day() + hour * 3600 + (counter as i64 % 60) * 60)
                        .execute(&pool)
                        .await
                        .unwrap();
                        counter += 1;
                    }
                }
            }
        }
    }
    assert_eq!(counter, 72, "夹具行数为维度笛卡尔积 3×3×2×2×2");
    (f, dir)
}

// ─── ① 双轨恒等:同一 Spec 谓词下 rollup 与 detail 全指标相等 ──────────────────

#[tokio::test]
async fn apogee_tracks_agree_on_same_filter() {
    let (f, _dir) = seed_fixture().await;
    let day = 86_400;
    let ranges = [
        None,
        Some(UsageRange {
            from_ts: base_day(),
            to_ts: base_day() + day,
        }),
        Some(UsageRange {
            from_ts: base_day() + day,
            to_ts: base_day() + 2 * day,
        }),
    ];

    let mut combos = 0usize;
    for vm in [None, Some(f.vm1), Some(f.vm2)] {
        for status in [None, Some(Outcome::SUCCESS), Some(Outcome::ERROR)] {
            for range in ranges {
                for ch in [None, Some(f.channel)] {
                    for pm in [None, Some(f.pm)] {
                        for uid in [None, Some(f.user_a.clone()), Some(f.user_b.clone())] {
                            combos += 1;
                            let spec = UsageSpec::new(
                                UsageScope::Admin,
                                uid.clone(),
                                None,
                                vm,
                                status,
                                ch,
                                pm,
                                None,
                                range,
                                0,
                            );
                            // 报表轨(rollup)
                            let s = spec.summary(&f.pool).await.unwrap();
                            // 明细轨(call_logs)
                            let (rows, total) = spec
                                .logs(
                                    &f.pool,
                                    PageWindow {
                                        limit: 10_000,
                                        offset: 0,
                                    },
                                )
                                .await
                                .unwrap();

                            // UNHEXHEXIUM_V1 W7:聚合面 = 有效调用(请求侧预期失败
                            // 不入统计);明细列表为诊断面可含噪音 ⇒ 比较前先按同口径过滤。
                            let effective =
                                |r: &&hermes_router_usage_sqlite::call_logs::CallLogRow| {
                                    !(r.status == Some(Outcome::ERROR)
                                        && (matches!(
                                            r.error_source.as_deref(),
                                            Some("client" | "offer" | "routing" | "driver")
                                        ) || (r.error_source.as_deref() == Some("upstream")
                                            && r.http_status
                                                .is_some_and(|s| (400..500).contains(&s))
                                            && r.error_code.as_deref()
                                                != Some("upstream_billing"))))
                                };
                            let eff_rows: Vec<_> = rows.iter().filter(|r| effective(r)).collect();
                            let d_calls = eff_rows.len() as i64;
                            let sum_ok = |pick: fn(
                                &hermes_router_usage_sqlite::call_logs::CallLogRow,
                            ) -> i64| {
                                eff_rows
                                    .iter()
                                    .filter(|r| r.status == Some(Outcome::SUCCESS))
                                    .map(|r| pick(r))
                                    .sum::<i64>()
                            };
                            let d_cost: i64 = eff_rows.iter().map(|r| r.quote_micros).sum();
                            let d_ok = eff_rows
                                .iter()
                                .filter(|r| r.status == Some(Outcome::SUCCESS))
                                .count() as i64;

                            let ctx = format!("combo vm={vm:?} status={status:?} ch={ch:?} pm={pm:?} user={uid:?} range={range:?}");
                            assert_eq!(total, rows.len() as i64, "count 与 total 必须一致 {ctx}");
                            assert_eq!(
                                (
                                    s.calls,
                                    s.prompt_tokens,
                                    s.completion_tokens,
                                    s.total_tokens,
                                    s.cached_tokens,
                                ),
                                (
                                    d_calls,
                                    sum_ok(|r| r.prompt_tokens),
                                    sum_ok(|r| r.completion_tokens),
                                    sum_ok(|r| r.total_tokens),
                                    sum_ok(|r| r.cached_tokens),
                                ),
                                "rollup 与明细指标必须恒等(W7 有效调用口径) {ctx}"
                            );
                            assert_eq!(
                                (s.cost * 1_000_000.0).round() as i64,
                                d_cost,
                                "rollup 与明细 cost 必须逐微分相等(V3/V5) {ctx}"
                            );
                            assert_eq!(
                                (s.success_count, s.error_count),
                                (d_ok, d_calls - d_ok),
                                "成功/失败计数必须恒等 {ctx}"
                            );
                        }
                    }
                }
            }
        }
    }
    assert!(combos >= 200, "维度组合数须 ≥200(实测 {combos})");
}

// ─── ② 趋势/分组轨同样与明细恒等(逐桶与逐组)────────────────────────────────

#[tokio::test]
async fn apogee_series_and_grouped_match_detail() {
    let (f, _dir) = seed_fixture().await;

    // 趋势:day 桶逐桶 calls/cost 与明细按 UTC 日聚合一致
    let spec = UsageSpec::new(
        UsageScope::Admin,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        0,
    );
    let points = spec.series(&f.pool, Grain::Day).await.unwrap();
    let p_calls: i64 = points.iter().map(|p| p.calls).sum();
    let p_cost: i64 = points
        .iter()
        .map(|p| (p.cost * 1_000_000.0).round() as i64)
        .sum();
    let (d_calls, d_cost): (i64, i64) =
        sqlx::query_as("SELECT COUNT(*), COALESCE(SUM(quote_micros),0) FROM call_logs")
            .fetch_one(&f.pool)
            .await
            .unwrap();
    assert_eq!(p_calls, d_calls, "趋势桶 calls 合计 = 明细(V5)");
    assert_eq!(p_cost, d_cost, "趋势桶 cost 合计 = 明细(V5)");

    // 分组:四维逐维 calls 合计 = 全量(未归因行必须进「未归因」桶,不蒸发)
    // FERRUM_V1 D3:供给厂商维随 vendors 表退役,rollup 轨代表维 = channel。
    for dim in [
        GroupDim::Channel,
        GroupDim::PhysicalModel,
        GroupDim::Credential,
        GroupDim::ApiKey,
    ] {
        let groups = spec.grouped(&f.pool, dim).await.unwrap();
        let g_calls: i64 = groups.iter().map(|g| g.calls).sum();
        assert_eq!(
            g_calls,
            d_calls,
            "group_by={} 分组合计 = 明细(无行蒸发)",
            dim.as_str()
        );
    }
}

// ─── ③ 额度预检与报表同轨(E4 口径分叉根除)──────────────────────────────────

#[tokio::test]
async fn apogee_vendor_group_no_longer_500() {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into());
    let admin = db::users::register_auto(&pool, "root", Some("root@x.com"), "hash")
        .await
        .unwrap();
    let token = state.platform.jwt.issue_access(&admin.id, 0, 900).unwrap();

    // E5 原缺陷:`SELECT v.display_name` 命中不存在的列 → 500。
    // FERRUM_V1 D3 改判:供给厂商维随 vendors 命名表退役 ⇒ 该维是**闭集拒绝**
    // (400 `invalid_usage_group_by`,不是 500 也不是 200 空桶)。
    // 「空数据态不得 500」的回归面由在役维(channel)两态断言继续钉住。
    let (status, body) = admin_get(
        &state,
        "/api/v1/admin/usage/summary?group_by=vendor",
        &token,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "退役维必须稳定 400: {body}"
    );
    assert_eq!(body["error"]["code"], "invalid_usage_group_by");

    let (status, body) = admin_get(
        &state,
        "/api/v1/admin/usage/summary?group_by=channel",
        &token,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "空数据态 group_by=channel 不得 500: {body}"
    );
    assert_eq!(body["group_by"], "channel");

    // 有数据态:归因到渠道两桶(渠道维 = 提供商维退役后的代表维)
    let seed = seed_full(&pool, "http://127.0.0.1:1", "priority_weight", 1).await;
    sqlx::query(
        "WITH wo121_fixture(f0,f1,f2,f3,f4,f5,f6,f7,f8) AS (VALUES ('v-1', ?, ?, ?, ?, 1234, 1234, 1, ?)) INSERT INTO call_logs (request_id,user_id,virtual_model_id,channel_id,physical_model_id,quote_micros,list_micros,status,created_at,record_type,attempt_no,started_at,started_at_source,finished_at,settlement_ref) SELECT f0,f1,f2,f3,f4,f5,f6,f7,f8,'consumption',0,f8,'unknown',f8,NULL FROM wo121_fixture",
    )
    .bind(&seed.user_id)
    .bind(seed.virtual_model_id)
    .bind(seed.channel_id)
    .bind(seed.physical_model_ids[0])
    .bind(base_day())
    .execute(&pool)
    .await
    .unwrap();
    let (status, body) = admin_get(
        &state,
        // WO-151(业主令②):缺省方向 = all(三向信封);本测意图 = 分组单列表
        // 可用性,显式 consumed 维持旧形态锚。
        "/api/v1/admin/usage/summary?group_by=channel&direction=consumed",
        &token,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "有数据态 group_by=channel 不得 500: {body}"
    );
    let groups = body["groups"].as_array().expect("groups 数组");
    assert!(!groups.is_empty(), "归因行必须落入渠道桶");

    // 有数据态:退役维仍是稳定 400(与空数据态同码,不因数据面改变)
    let (status, body) = admin_get(
        &state,
        "/api/v1/admin/usage/summary?group_by=vendor",
        &token,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "退役维两态同判: {body}");
    assert_eq!(body["error"]["code"], "invalid_usage_group_by");
}

// ─── ⑤ 信封单形:明细/点位/分组三族键名全域一致 ──────────────────────────────

#[tokio::test]
async fn apogee_envelope_single_shape() {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into());
    let seed = seed_full(&pool, "http://127.0.0.1:1", "priority_weight", 1).await;
    let user_token = state
        .platform
        .jwt
        .issue_access(&seed.user_id, 0, 900)
        .unwrap();
    // seed_full 的首用户 = 初始管理员(register_auto 首行成管),同一身份兼负
    // 普通用户(明细分页)与管理员(管理态四处)两侧断言。
    let admin_token = state
        .platform
        .jwt
        .issue_access(&seed.user_id, 0, 900)
        .unwrap();

    // 明细信封:/v1 与 /admin 同为 `{object,data,total,page,page_size}`(E3b 分叉退役)
    for (uri, token) in [
        (
            "/api/v1/usage/logs?page=1&page_size=10",
            user_token.as_str(),
        ),
        (
            "/api/v1/admin/usage/logs?page=1&page_size=10",
            admin_token.as_str(),
        ),
    ] {
        let (status, body) = get_json(&state, uri, token).await;
        assert_eq!(status, StatusCode::OK, "{uri} → {body}");
        assert_eq!(body["object"], "list", "{uri} 信封 object 键");
        assert!(body["data"].is_array(), "{uri} 必须有 data 数组");
        assert!(body["total"].is_number(), "{uri} 必须有 total");
        assert!(body["page"].is_number(), "{uri} 必须有 page");
        assert!(body["page_size"].is_number(), "{uri} 必须有 page_size");
        assert!(
            body.get("logs").is_none(),
            "{uri} 退役的双信封 `logs` 键不得复现"
        );
    }

    // 点位信封:{object,granularity,points,total}(`{days,points}` 兼容形已退役)
    for uri in [
        "/api/v1/usage/timeseries?granularity=day",
        "/api/v1/usage/daily",
        "/api/v1/admin/usage/timeseries?granularity=day",
        "/api/v1/admin/usage/daily",
    ] {
        let token = if uri.starts_with("/admin") {
            admin_token.as_str()
        } else {
            user_token.as_str()
        };
        let (status, body) = get_json(&state, uri, token).await;
        assert_eq!(status, StatusCode::OK, "{uri} → {body}");
        assert_eq!(body["object"], "list", "{uri} 点位信封 object 键");
        assert!(body["points"].is_array(), "{uri} 必须有 points 数组");
        assert!(body["total"].is_number(), "{uri} 必须有 total");
        assert!(
            body.get("days").is_none(),
            "{uri} 退役的 `days` 兼容键不得复现"
        );
    }

    // 分组信封:{object,group_by,groups}(WO-151:缺省方向 = all 三向信封,
    // 单列表形态锚显式 consumed)。
    let (status, body) = admin_get(
        &state,
        "/api/v1/admin/usage/summary?group_by=channel&direction=consumed",
        &admin_token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["object"], "list");
    assert_eq!(body["group_by"], "channel");
    assert!(body["groups"].is_array());

    // 汇总:consumed = 消费单形;缺省(WO-151 业主令②)= all 三向信封。
    // UNTRITRIUM 批4:success_rate 分母 0 ⇒ null(率位单列,不求数值闭包)。
    let (status, body) = admin_get(
        &state,
        "/api/v1/admin/usage/summary?direction=consumed",
        &admin_token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    for k in [
        "calls",
        "prompt_tokens",
        "completion_tokens",
        "total_tokens",
        "cached_tokens",
        "success_count",
        "error_count",
        "success_rate",
        "active_days",
        "cost",
    ] {
        assert!(
            body[k].is_number() || (k == "success_rate" && body[k].is_null()),
            "summary.{k} 必须是数值或(率位)null: {body}"
        );
    }
    assert!(body["by_model"].is_array(), "summary.by_model 必须是数组");
    let (status, envelope) = admin_get(
        &state,
        "/api/v1/admin/usage/summary?direction=all",
        &admin_token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{envelope}");
    assert_eq!(
        envelope["direction"], "all",
        "显式 all = 两向信封: {envelope}"
    );
    for side in ["consumed", "produced"] {
        let s = &envelope[side];
        for k in [
            "calls",
            "prompt_tokens",
            "completion_tokens",
            "total_tokens",
            "cached_tokens",
            "success_count",
            "error_count",
            "success_rate",
            "active_days",
            "cost",
        ] {
            assert!(
                s[k].is_number() || (k == "success_rate" && s[k].is_null()),
                "summary.{side}.{k} 必须是数值或(率位)null: {envelope}"
            );
        }
        assert!(
            s["by_model"].is_array(),
            "summary.{side}.by_model 必须是数组"
        );
    }
}

// ─── ⑥ 用户域围栏:上游三维对普通用户不可见(R15 前移)────────────────────────

#[tokio::test]
async fn apogee_user_scope_forbids_upstream_dims() {
    let (f, _dir) = seed_fixture().await;
    let spec = UsageSpec::new(
        UsageScope::User {
            user_id: f.user_a.clone(),
        },
        None,
        None,
        None,
        None,
        Some(f.channel),
        None,
        None,
        None,
        0,
    );
    assert!(
        spec.violates_user_scope(),
        "用户域携带上游三维须被判违规(R15 围栏前移至构造期)"
    );
    let clean = UsageSpec::for_user(f.user_a.clone(), Some(f.vm1), None, None, 0);
    assert!(!clean.violates_user_scope(), "仅本人 + 模型/状态 = 合法");
}

// ─── HTTP 辅助 ──────────────────────────────────────────────────────────────

async fn get_json(state: &AppState, uri: &str, token: &str) -> (StatusCode, Value) {
    let mut builder = Request::builder().uri(uri);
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

async fn admin_get(state: &AppState, uri: &str, token: &str) -> (StatusCode, Value) {
    get_json(state, uri, token).await
}

// ─── INDIUM_V1 D10:分组维扩 11 值 + 轨道声明 + share 单源(V219/AC-01..03)────

/// 明细轨(client)与聚合轨(model)在同一数据集上 calls 恒等(V5 同族恒等式),
/// share 全集和 ≈ 1(窗口式分母 = LIMIT 前全部分组),client 组名 = 归一键
/// (ZIRCONIUM_V1 D1:裸 SQL 播种行落 058 缺省 'unknown' ⇒ 先走管理端回填,
/// 与生产升级路径同形)。
#[tokio::test]
async fn indium_grouped_detail_and_rollup_tracks_agree() {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into());
    let admin = db::users::register_auto(&pool, "root", Some("root@x.com"), "hash")
        .await
        .unwrap();
    let token = state.platform.jwt.issue_access(&admin.id, 0, 900).unwrap();
    let seed = seed_full(&pool, "http://127.0.0.1:1", "priority_weight", 1).await;

    // 三行明细:同一 UA 两行成功 + 另一 UA 一行失败(成功行归因列 NULL = 生产形态)
    for (i, (rid, ua, status)) in [
        ("i-1", "ZCode/3.14.4", 1),
        ("i-2", "ZCode/3.14.4", 1),
        ("i-3", "undici", 0),
    ]
    .into_iter()
    .enumerate()
    {
        sqlx::query(
            "WITH wo121_fixture(f0,f1,f2,f3,f4,f5,f6,f7,f8,f9,f10,f11,f12) AS (VALUES (?, ?, ?, 1, 1, 1000, 1000, ?, ?, ?, ?, ?, ?)) INSERT INTO call_logs (request_id,user_id,virtual_model_id,channel_id,physical_model_id,quote_micros,list_micros,status,error_code,error_source,user_agent,created_at,record_type,attempt_no,started_at,started_at_source,finished_at,settlement_ref) SELECT f0,f1,f2,f3,f4,f5,f6,f7,f8,f9,f10,f11,'consumption',0,f11,'unknown',f11,NULL FROM wo121_fixture",
        )
        .bind(rid)
        .bind(&seed.user_id)
        .bind(seed.virtual_model_id)
        .bind(status)
        .bind(if status == 0 {
            Some("upstream_transport")
        } else {
            None
        })
        .bind(if status == 0 { Some("driver") } else { None })
        .bind(ua)
        .bind(1_700_000_000 + i as i64)
        .execute(&pool)
        .await
        .unwrap();
    }

    // WO-153 令①:识别维预聚合由**写入路径**维护;夹具直插 call_logs 绕过它 ⇒
    // 先重建(与生产「重建 = 写入路径同源」一致),再验读面。
    hermes_router_usage_sqlite::call_logs::rebuild_rollup(&pool)
        .await
        .unwrap();

    // WO-152 令①:分组键 = 识别条目键(同条目多 UA 合并),组名 = 条目展示名;

    let (s1, b1) = admin_get(
        &state,
        "/api/v1/admin/usage/summary?group_by=client&direction=consumed",
        &token,
    )
    .await;
    assert_eq!(s1, StatusCode::OK, "{b1}");
    assert_eq!(b1["group_by"], "client");
    let groups = b1["groups"].as_array().unwrap();
    let total_calls: i64 = groups.iter().map(|g| g["calls"].as_i64().unwrap()).sum();
    assert_eq!(
        total_calls, 2,
        "W7:明细轨分组合计 = 有效调用(driver 失败不入统计)"
    );
    let share_sum: f64 = groups.iter().map(|g| g["share"].as_f64().unwrap()).sum();
    assert!(
        (share_sum - 1.0).abs() < 1e-9,
        "share 全集和必须为 1(窗口式分母): {share_sum}"
    );
    // 客户端组名 = 注册表对 UA 事实实时匹配的展示名(WO-150 T4 业主令①:名称是壳;
    // Z.ai 官方 CLI 的 UA `ZCode/3.14.4` 经注册表命中 `zai` 规则)。
    // ZCode 组 = 2 行(同一 UA 串 = 同一组)
    let zai_display = hermes_router_usage_sqlite::client_registry::name_of(
        &hermes_router_usage_sqlite::client_registry::classify("ZCode/3.14.4"),
    )
    .unwrap()
    .display_name;
    let zcode = groups
        .iter()
        .find(|g| g["name"] == zai_display)
        .unwrap_or_else(|| panic!("client 组名 = 注册表展示名({zai_display}): {groups:?}"));
    assert_eq!(zcode["calls"], 2);
    assert_eq!(zcode["share"], 1.0, "有效调用全集 = ZCode 两行");

    // 两轨恒等(AC-03):聚合轨 model 维的 calls 合计与明细轨一致
    let (s2, b2) = admin_get(
        &state,
        "/api/v1/admin/usage/summary?group_by=model&direction=consumed",
        &token,
    )
    .await;
    assert_eq!(s2, StatusCode::OK, "{b2}");
    let model_calls: i64 = b2["groups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["calls"].as_i64().unwrap())
        .sum();
    assert_eq!(model_calls, total_calls, "两轨同数据集 calls 恒等(V5 同族)");
    assert_eq!(
        b2["groups"][0]["id"], seed.virtual_model_id,
        "model 维 id = 平台模型行"
    );

    // 失败码维:只有失败行入组(成功行 = error_code NULL 落未归因组)
    let (s3, b3) = admin_get(
        &state,
        "/api/v1/admin/usage/summary?group_by=error_code&direction=consumed",
        &token,
    )
    .await;
    assert_eq!(s3, StatusCode::OK, "{b3}");
    let by_code: Vec<&Value> = b3["groups"].as_array().unwrap().iter().collect();
    let transport = by_code
        .iter()
        .find(|g| g["name"] == "upstream_transport")
        .expect("失败码组");
    assert_eq!(transport["calls"], 1, "失败码维只数失败行");

    // stream 维(明细轨)
    let (s4, b4) = admin_get(
        &state,
        "/api/v1/admin/usage/summary?group_by=stream&direction=consumed",
        &token,
    )
    .await;
    assert_eq!(s4, StatusCode::OK, "{b4}");
    assert!(b4["groups"].is_array());
}

/// 用户面 group_by 白名单(R15 围栏):model/client/endpoint 可用,
/// 上游归因维(vendor/channel/credential)越集 = invalid_usage_group_by。
#[tokio::test]
async fn indium_user_grouped_allowlist_enforced() {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into());
    let seed = seed_full(&pool, "http://127.0.0.1:1", "priority_weight", 1).await;
    let token = state
        .platform
        .jwt
        .issue_access(&seed.user_id, 0, 900)
        .unwrap();

    let (status, body) = get_json(&state, "/api/v1/usage/summary?group_by=client", &token).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["group_by"], "client");
    assert!(body["groups"]
        .as_array()
        .unwrap()
        .iter()
        .all(|g| g.get("client_failure_count").is_none()));

    let (status, body) = get_json(&state, "/api/v1/usage/summary?group_by=channel", &token).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "invalid_usage_group_by", "{body}");
}

/// e2e 全矩阵照出的回归位(INDIUM_V1 批次五):分布面板发的是**浏览器真实形态**
/// 的查询串(`from`/`to` epoch + 正 `tz_offset_minutes`,无 `tz_transitions`),
/// 而既有测试只发过裸 `?group_by=x` ⇒ 五个新维在真机形态下是否可用从未被验过。
/// 逐维试一遍并断 200 + share 随行出参。
#[tokio::test]
async fn indium_grouped_summary_accepts_the_browser_query_shape() {
    let (pool, dir) = setup_db().await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into());
    let admin = db::users::register_auto(&pool, "root", Some("root@x.com"), "hash")
        .await
        .unwrap();
    let token = state.platform.jwt.issue_access(&admin.id, 0, 900).unwrap();
    let seed = seed_full(&pool, "http://127.0.0.1:1", "priority_weight", 1).await;
    let now = hermes_router_gateway::db::now_epoch();
    sqlx::query(
        "WITH wo121_fixture(f0,f1,f2,f3,f4,f5,f6,f7,f8,f9) AS (VALUES ('shape-1', ?, ?, 1, 1, 1000, 1000, 1, 'ZCode/1.0', ?)) INSERT INTO call_logs (request_id,user_id,virtual_model_id,channel_id,physical_model_id,quote_micros,list_micros,status,user_agent,created_at,record_type,attempt_no,started_at,started_at_source,finished_at,settlement_ref) SELECT f0,f1,f2,f3,f4,f5,f6,f7,f8,f9,'consumption',0,f9,'unknown',f9,NULL FROM wo121_fixture",
    )
    .bind(&seed.user_id)
    .bind(seed.virtual_model_id)
    .bind(now)
    .execute(&pool)
    .await
    .unwrap();

    // WO-153 令①:识别维(客户端等)读面走预聚合表 ⇒ 直插夹具先重建。
    hermes_router_usage_sqlite::call_logs::rebuild_rollup(&pool)
        .await
        .unwrap();

    // 与 webui/src/lib/usage.ts::usageFilters 逐键同形(snake_case + 7 天窗 + tz)
    let to = now.epoch() + 3600;
    let from = to - 7 * 86_400;
    for dim in ["model", "user", "client", "endpoint", "error_code"] {
        let uri = format!(
            "/api/v1/admin/usage/summary?from={from}&to={to}&tz_offset_minutes=480&group_by={dim}&direction=consumed"
        );
        let (status, body) = get_json(&state, &uri, &token).await;
        assert_eq!(status, StatusCode::OK, "{dim} 维浏览器形态被拒: {body}");
        assert_eq!(body["group_by"], Value::String(dim.into()), "{body}");
        assert!(
            body["groups"].as_array().is_some_and(|a| !a.is_empty()),
            "{dim} 维分组结果非空: {body}"
        );
        assert!(
            body["groups"][0].get("share").is_some(),
            "占比随行出参(唯一住址 = rollup 外层窗口式): {body}"
        );
    }

    // 用户面同形(白名单三维;越集仍是 400,不因新维松动 R15 围栏)
    for dim in ["model", "client", "endpoint"] {
        let uri = format!("/api/v1/usage/summary?from={from}&to={to}&group_by={dim}");
        let (status, body) = get_json(&state, &uri, &token).await;
        assert_eq!(status, StatusCode::OK, "用户面 {dim} 维被拒: {body}");
    }
}

/// **ZINC_V1 D2b**（第八十一次业主令②③；ADR-ZN-02；Q-3 = A）——管理台账的方向维。
///
/// 现场：FERRUM_V1 只给**用户端**账单加了方向（一份账单两向），管理端台账**没有方向轴**
/// —— 管理员看不出某条是「用户花出去」还是「生产者赚进来」。令②把方向从一列降为行属性
/// （`DirectionIndicator`）之后，管理端也必须能按同一维筛选，否则两侧语义再次分叉。
///
/// 判据（四条，全部结果级）：
///  ① 缺省（不带 `direction`）= `all`：两向行都在（管理域缺省与用户域缺省**不同**，
///     这是域感知缺省的落点 —— 用户缺省只看自己的消费，管理员缺省看全量）；
///  ② 逐行带 `direction` wire 值（前端指示器读它，不读中文文案）；
///  ③ `direction=produced` 只留 `record_type='production'` 的记录；
///  ④ `direction=consumed` 只留 `record_type='consumption'` 的记录。
#[tokio::test]
async fn zinc_admin_usage_direction_axis() {
    let (pool, dir) = setup_db().await;
    let seed = seed_full(&pool, "http://127.0.0.1:1", "priority_weight", 1).await;
    let cfg = test_config(&pool_path(&dir));
    let state = build_state(pool.clone(), cfg, "http://127.0.0.1:1".into());
    // seed_full 的首用户 = 初始管理员（同身份兼 admin 读面）
    let token = access_token(&state, &seed.user_id);

    // 两行同刻:一条消费记录、一条生产记录(同表两记录,FLEROVIUM D1)
    for (rid, record_type) in [
        ("zinc-direction-consume", "consumption"),
        ("zinc-direction-produce", "production"),
    ] {
        sqlx::query(
            "WITH wo121_fixture(f0,f1,f2,f3,f4,f5,f6,f7,f8,f9,f10,f11,f12) AS (VALUES (?, ?, ?, ?, ?, ?, 3, 2, 5, 1000, 1000, 1, CAST(strftime('%s','now') AS INTEGER))) INSERT INTO call_logs (request_id,user_id,record_type,virtual_model_id,channel_id,physical_model_id,prompt_tokens,completion_tokens,total_tokens,quote_micros,list_micros,status,created_at,attempt_no,started_at,started_at_source,finished_at,settlement_ref) SELECT f0,f1,f2,f3,f4,f5,f6,f7,f8,f9,f10,f11,f12,CASE WHEN f2='production' THEN 1 ELSE 0 END,f12,'unknown',f12,NULL FROM wo121_fixture",
        )
        .bind(rid)
        .bind(&seed.user_id)
        .bind(record_type)
        .bind(seed.virtual_model_id)
        .bind(seed.channel_id)
        .bind(seed.physical_model_ids[0])
        .execute(&pool)
        .await
        .unwrap();
    }

    let row_direction = |body: &Value, rid: &str| -> Option<String> {
        body["data"].as_array()?.iter().find_map(|r| {
            if r["request_id"] == rid {
                r.get("direction")?.as_str().map(|s| s.to_string())
            } else {
                None
            }
        })
    };

    // ① 缺省 = all：两行都在，且逐行带方向
    let (status, body) = admin_get(
        &state,
        "/api/v1/admin/usage/logs?page=1&page_size=50",
        &token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        row_direction(&body, "zinc-direction-consume").as_deref(),
        Some("consumed"),
        "消费行必须带 direction=consumed: {body}"
    );
    assert_eq!(
        row_direction(&body, "zinc-direction-produce").as_deref(),
        Some("produced"),
        "生产行必须带 direction=produced: {body}"
    );

    // ② direction=produced：生产行在、消费行不在
    let (status, body) = admin_get(
        &state,
        "/api/v1/admin/usage/logs?page=1&page_size=50&direction=produced",
        &token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(
        row_direction(&body, "zinc-direction-produce").is_some(),
        "produced 筛选下生产行必须在: {body}"
    );
    assert!(
        row_direction(&body, "zinc-direction-consume").is_none(),
        "produced 筛选下消费行必须被后端剔除: {body}"
    );

    // ③ direction=consumed：消费行在、生产行不在
    let (status, body) = admin_get(
        &state,
        "/api/v1/admin/usage/logs?page=1&page_size=50&direction=consumed",
        &token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(
        row_direction(&body, "zinc-direction-consume").is_some(),
        "consumed 筛选下消费行必须在: {body}"
    );
    assert!(
        row_direction(&body, "zinc-direction-produce").is_none(),
        "consumed 筛选下生产行必须被后端剔除: {body}"
    );

    // FLEROVIUM D4：聚合显式 consumed = 消费口径（单形）。
    // WO-151(业主令②):缺省 = all **三向**信封(补 called 腿,对齐用户面)。
    let (status, default_summary) = admin_get(&state, "/api/v1/admin/usage/summary", &token).await;
    assert_eq!(status, StatusCode::OK, "{default_summary}");
    assert_eq!(
        default_summary["direction"], "all",
        "缺省 summary = all 三向信封: {default_summary}"
    );
    assert_eq!(
        default_summary["consumed"]["calls"], 1,
        "缺省(=all) consumed 腿: {default_summary}"
    );
    assert_eq!(
        default_summary["produced"]["calls"], 1,
        "缺省(=all) produced 腿: {default_summary}"
    );
    assert_eq!(
        default_summary["called"]["calls"], 0,
        "缺省(=all) called 腿(无 own 调用): {default_summary}"
    );
    let (status, all) =
        admin_get(&state, "/api/v1/admin/usage/summary?direction=all", &token).await;
    assert_eq!(status, StatusCode::OK, "{all}");
    assert_eq!(all["direction"], "all", "显式 all = 三向信封: {all}");
    assert_eq!(all["consumed"]["calls"], 1, "consumed summary: {all}");
    assert_eq!(all["produced"]["calls"], 1, "produced summary: {all}");
    assert_eq!(all["called"]["calls"], 0, "called 腿(无 own): {all}");
    let (_, produced) = admin_get(
        &state,
        "/api/v1/admin/usage/summary?direction=produced",
        &token,
    )
    .await;
    assert_eq!(produced["calls"], 1, "produced summary: {produced}");
    let (_, consumed) = admin_get(
        &state,
        "/api/v1/admin/usage/summary?direction=consumed",
        &token,
    )
    .await;
    assert_eq!(consumed["calls"], 1, "consumed summary: {consumed}");

    let (status, daily) = admin_get(
        &state,
        "/api/v1/admin/usage/daily?direction=produced",
        &token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{daily}");
    let daily_calls: i64 = daily["points"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["calls"].as_i64().unwrap_or(0))
        .sum();
    assert_eq!(daily_calls, 1, "produced daily: {daily}");

    let (status, series) = admin_get(
        &state,
        "/api/v1/admin/usage/timeseries?granularity=day&direction=produced",
        &token,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{series}");
    let series_calls: i64 = series["points"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["calls"].as_i64().unwrap_or(0))
        .sum();
    assert_eq!(series_calls, 1, "produced timeseries: {series}");

    let (status, body) = admin_get(
        &state,
        "/api/v1/admin/usage/summary?direction=bogus",
        &token,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "invalid_direction");
}
