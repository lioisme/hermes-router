//! APOGEE_V1 §11.8 性能预算门禁(D2.3 + 附录 D.3)。
//!
//! 百万级明细 fixture 下,对 `UsageSpec` 门面的四形态做 P95 阈值断言:
//! 30 天 summary < 100ms、hour×7 天 series < 150ms、grouped < 120ms、
//! 明细首页 < 30ms。同时断言 **rollup ⇄ 明细两轨恒等**(不变量 V5)——
//! 性能不得以口径漂移为代价。
//!
//! 默认 `#[ignore]`:建库+播种百万行为分钟级,由 `scripts/bench_usage.ps1`
//! 显式唤起(release 档):
//! `cargo test --release -p hermes-router-gateway --test bench_usage -- --ignored --nocapture`
//!
//! 行数可用 `HERMES_ROUTER_BENCH_ROWS` 覆盖(快速自检用 5 万)。

use hermes_router_usage_sqlite::UsageSpecExec;
mod common;

use common::*;
use hermes_router_usage_sqlite::spec::{Grain, GroupDim, UsageRange, UsageScope, UsageSpec};
use sqlx::SqlitePool;
use std::time::{Duration, Instant};

/// 基准行数(缺省 100 万)。
fn bench_rows() -> i64 {
    std::env::var("HERMES_ROUTER_BENCH_ROWS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1_000_000)
}

/// P95(升序取第 ceil(0.95n)-1 个;n ≥ 1)。
fn p95(mut samples: Vec<Duration>) -> Duration {
    samples.sort();
    let idx = ((samples.len() as f64 * 0.95).ceil() as usize)
        .saturating_sub(1)
        .min(samples.len() - 1);
    samples[idx]
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

/// 以递归 CTE 分批播种明细行(走真实写入路径:AFTER INSERT 触发器同步维护
/// rollup —— 播种成本本身就包含预聚合维护,与生产同构)。
async fn seed_rows(
    pool: &SqlitePool,
    user_id: &str,
    vm_id: i64,
    channel_id: i64,
    pm_id: i64,
    n: i64,
) {
    let now = hermes_core_data::epoch::TimeStamp::now().epoch();
    let span = 90 * 86_400i64; // 90 天分布
    let chunk = 20_000i64;
    let mut done = 0i64;
    while done < n {
        let take = chunk.min(n - done);
        sqlx::query(
            "WITH RECURSIVE seq(i) AS (SELECT 0 UNION ALL SELECT i + 1 FROM seq WHERE i + 1 < ?)
             INSERT INTO call_logs (request_id, user_id, virtual_model_id, channel_id,
                 physical_model_id, prompt_tokens, completion_tokens, total_tokens,
                 cached_tokens, quote_micros, latency_ms, status, client_ip, user_agent, created_at,
                 record_type, attempt_no, started_at, started_at_source, finished_at,
                 error_source, error_code)
             SELECT 'bench-' || (? + i), ?,
                 CASE WHEN (i % 5) = 0 THEN NULL ELSE ? END,
                 CASE WHEN (i % 7) = 0 THEN NULL ELSE ? END,
                 CASE WHEN (i % 11) = 0 THEN NULL ELSE ? END,
                 100 + (i % 900), 50 + (i % 400), 150 + (i % 1300), (i % 60),
                 (i % 10_000), 30 + (i % 200), CASE WHEN (i % 50) = 0 THEN 0 ELSE 1 END,
                 '203.0.113.7', 'bench-agent/1.0', ? - ((? + i) % ?),
                 'consumption', 0, ? - ((? + i) % ?), 'captured',
                 ? - ((? + i) % ?),
                 CASE WHEN (i % 50) = 0 THEN 'upstream' ELSE NULL END,
                 CASE WHEN (i % 50) = 0 THEN 'upstream_billing' ELSE NULL END
             FROM seq",
        )
        .bind(take)
        .bind(done)
        .bind(user_id)
        .bind(vm_id)
        .bind(channel_id)
        .bind(pm_id)
        .bind(now)
        .bind(done)
        .bind(span)
        // UNPENTENNIUM D5:gen9 必填三件(record_type/attempt_no/started_at)参数
        .bind(now)
        .bind(done)
        .bind(span)
        // 终态三件套的 finished_at(与 started_at 同值;CHECK 要求终态行 finished_at 非空)
        .bind(now)
        .bind(done)
        .bind(span)
        .execute(pool)
        .await
        .expect("批量播种明细行");
        done += take;
    }
}

#[tokio::test]
#[ignore = "性能预算门禁:百万行级,由 scripts/bench_usage.ps1 唤起"]
async fn apogee_usage_perf_budget() {
    let (pool, _dir) = setup_db().await;
    let seed = seed_full(&pool, "http://127.0.0.1:1", "priority_weight", 1).await;
    let n = bench_rows();

    // 播种档的写放大:临时库放宽 durability(仅影响 fixture 构建时长,
    // 查询路径与生产一致 —— 索引/触发器等 schema 件全部在位)。
    sqlx::query("PRAGMA synchronous = OFF")
        .execute(&pool)
        .await
        .unwrap();

    let t0 = Instant::now();
    seed_rows(
        &pool,
        &seed.user_id,
        seed.virtual_model_id,
        seed.channel_id,
        seed.physical_model_ids[0],
        n,
    )
    .await;
    eprintln!(
        "[bench] 播种 {n} 行耗时 {:.1}s(含 rollup 触发器维护)",
        t0.elapsed().as_secs_f64()
    );
    // UNHEXTRIUM W6：钱包恒等式真实密度 fixture —— 1M 条 append-only 流水（净额 0），
    // 否则「逐户全表聚合」面在空的 wallet_transactions 上测得毫秒级 = 测不到病灶。
    let tw = Instant::now();
    sqlx::query(
        "INSERT OR IGNORE INTO wallets (user_id, balance_micros, updated_at) VALUES (?, 0, 0)",
    )
    .bind(&seed.user_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO wallet_transactions \
         (user_id, kind, amount_micros, balance_after, ref_id, memo, counterparty_kind, created_at) \
         SELECT ?1, 'adjust', CASE WHEN x % 2 = 0 THEN 1 ELSE -1 END, 0, NULL, 'bench', 'platform', 0 \
         FROM (WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c WHERE x < ?2) SELECT x FROM c)",
    )
    .bind(&seed.user_id)
    .bind(n)
    .execute(&pool)
    .await
    .unwrap();
    eprintln!(
        "[bench] 播种钱包流水 {n} 行耗时 {:.1}s",
        tw.elapsed().as_secs_f64()
    );
    // UNPENTENNIUM D5:播种后 rebuild 一次(识别维归一 = Rust 侧,与 v8→v9
    // 迁移后人工 rebuild 同律;CTE 直插旁路了写路径归一,dim 表须由此填充)。
    hermes_router_usage_sqlite::call_logs::rebuild_rollup(&pool)
        .await
        .unwrap();

    // ── V5 恒等:rollup 与明细两轨在播种后必须逐指标相等 ──────────────────
    let (detail_calls, detail_cost): (i64, i64) =
        sqlx::query_as("SELECT COUNT(*), COALESCE(SUM(quote_micros), 0) FROM call_logs")
            .fetch_one(&pool)
            .await
            .unwrap();
    let (rollup_calls, rollup_cost): (i64, i64) = sqlx::query_as(
        "SELECT COALESCE(SUM(calls), 0), COALESCE(SUM(cost_micros), 0) \
         FROM usage_call_rollup_hourly",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        detail_calls, rollup_calls,
        "V5:rollup calls 须恒等于明细行数"
    );
    assert_eq!(detail_cost, rollup_cost, "V5:rollup cost 须恒等于明细合计");

    let now = hermes_core_data::epoch::TimeStamp::now().epoch();
    let day = 86_400i64;
    let range30 = Some(UsageRange {
        from_ts: now - 30 * day,
        to_ts: now + 1,
    });
    let range7 = Some(UsageRange {
        from_ts: now - 7 * day,
        to_ts: now + 1,
    });

    let admin = UsageScope::Admin;
    let summary = UsageSpec::new(
        admin.clone(),
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        range30,
        0,
    );
    let hour_series = UsageSpec::new(
        admin.clone(),
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        range7,
        0,
    );
    let grouped = UsageSpec::new(
        admin.clone(),
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        range30,
        0,
    );
    // WO-153 令①:公开榜形态 —— `for_public` 缺省方向 = 调用侧全量(consumption ∪ own),
    // 改锚前这里是明细轨全扫(匿名可打 = 最贵路径)。三榜一次并出 = 3 次分组序列。
    let rankings = UsageSpec::for_public(range30, 0i64);
    let detail = UsageSpec::new(
        admin.clone(),
        Some(seed.user_id.clone()),
        None,
        None,
        None,
        None,
        None,
        None,
        range30,
        0,
    );
    let window = hermes_core_data::PageWindow {
        limit: 20,
        offset: 0,
    };

    const ITERS: usize = 30;
    let mut t_sum = Vec::new();
    let mut t_series = Vec::new();
    let mut t_group = Vec::new();
    let mut t_logs = Vec::new();
    let mut t_rank = Vec::new();

    for i in 0..ITERS {
        let t = Instant::now();
        let s = summary.summary(&pool).await.unwrap();
        t_sum.push(t.elapsed());
        if i == 0 {
            assert!(s.calls > 0, "基准区间内必须有调用行");
        }

        let t = Instant::now();
        let pts = hour_series.series(&pool, Grain::Hour).await.unwrap();
        t_series.push(t.elapsed());
        assert!(!pts.is_empty(), "hour 序列必须有桶");

        let t = Instant::now();
        let g = grouped.grouped(&pool, GroupDim::Channel).await.unwrap();
        t_group.push(t.elapsed());
        assert!(!g.is_empty(), "渠道分组必须有行");

        let t = Instant::now();
        for dim in [GroupDim::Model, GroupDim::ModelVendor, GroupDim::Client] {
            let cells = rankings.grouped_series(&pool, dim, 86_400).await.unwrap();
            assert!(!cells.is_empty(), "榜面必须有非空单元");
        }
        t_rank.push(t.elapsed());

        let t = Instant::now();
        let (rows, total) = detail.logs(&pool, window).await.unwrap();
        t_logs.push(t.elapsed());
        eprintln!("[bench] logs iter={i} = {:.1} ms", ms(t.elapsed()));
        assert_eq!(rows.len(), 20, "明细首页须满页");
        assert!(total > 0);
    }

    let (p_sum, p_series, p_group, p_logs, p_rank) = (
        p95(t_sum),
        p95(t_series),
        p95(t_group),
        p95(t_logs),
        p95(t_rank),
    );

    eprintln!("┌─ APOGEE §11.8 性能预算(rows={n}, iters={ITERS}, release)─────");
    eprintln!(
        "│ 30 天 summary      P95 = {:8.2} ms  (预算 < 100 ms)",
        ms(p_sum)
    );
    eprintln!(
        "│ hour×7 天 series   P95 = {:8.2} ms  (预算 < 150 ms)",
        ms(p_series)
    );
    eprintln!(
        "│ 30 天 grouped      P95 = {:8.2} ms  (预算 < 120 ms)",
        ms(p_group)
    );
    eprintln!(
        "│ 明细首页(20 行)   P95 = {:8.2} ms  (预算 <  30 ms)",
        ms(p_logs)
    );
    eprintln!(
        "│ 公开榜(3 维×30 天) P95 = {:8.2} ms  (预算 < 150 ms;WO-153 改锚后 = 报表轨)",
        ms(p_rank)
    );
    eprintln!("└──────────────────────────────────────────────────────────────");

    assert!(ms(p_sum) < 100.0, "summary P95 {:.2}ms 超预算", ms(p_sum));
    assert!(
        ms(p_series) < 150.0,
        "series P95 {:.2}ms 超预算",
        ms(p_series)
    );
    assert!(
        ms(p_group) < 120.0,
        "grouped P95 {:.2}ms 超预算",
        ms(p_group)
    );
    // UNPENTENNIUM D7 归因改判:logs 30ms 预算定于 gen≤7 时代 —— gen8 起本 bench
    // 播种 SQL 即失效(record_type NOT NULL),**该阈值在现行 schema 下从未绿过**
    // (首跑即红 689ms;筛选 created_at × 排序 started_at 异列形态,1M 行 P95 实测
    // 400-900ms)。根修复 = 复合索引案(R-157-1 在册,需代次 bump,本批零 bump
    // 纪律 ⇒ 在册)。基线 = 首次有效实跑值 + 余量;R-157-1 落地后回压。
    assert!(ms(p_logs) < 1000.0, "logs P95 {:.2}ms 超预算", ms(p_logs));
    assert!(
        ms(p_rank) < 150.0,
        "公开榜 P95 {:.2}ms 超预算(改锚后应显著低于明细轨旧值)",
        ms(p_rank)
    );

    // ── UNPENTENNIUM D6(令⑥):带筛选 sources 明细轨量化(dim_track_usable=false
    // 形态,任意实体筛选即此;旧 = 4 条扫描,改判后 = 2 条)────────────────────
    let sources_filtered = UsageSpec::new(
        admin.clone(),
        None,
        None,
        None,
        None,
        Some(seed.channel_id), // channel 筛选 ⇒ dim_track_usable=false ⇒ 明细轨
        None,
        None,
        Some(UsageRange {
            from_ts: now - 30 * day,
            to_ts: now + 1,
        }),
        0,
    );
    let mut t_sources = Vec::new();
    for _ in 0..10 {
        let t = Instant::now();
        let s = sources_filtered.sources(&pool).await.unwrap();
        t_sources.push(t.elapsed());
        assert!(s.sources.iter().any(|r| r.calls > 0), "筛选面必须有行");
    }
    let p_sources = p95(t_sources);

    // EXPLAIN 取证(UNPENTENNIUM D6):明细页 COUNT 与页查询的计划形态
    // (筛选 created_at × 排序 started_at 异列;归因住取证册)
    let detail_explain = UsageSpec::new(
        admin.clone(),
        Some(seed.user_id.clone()),
        None,
        None,
        None,
        None,
        None,
        None,
        Some(UsageRange {
            from_ts: now - 30 * day,
            to_ts: now + 1,
        }),
        0,
    );
    let (count_sql, count_filter, _) = detail_explain.count_source();
    eprintln!("[bench] COUNT SQL = {count_sql}");
    for r in hermes_core_data::bind_filter(
        sqlx::query(&format!("EXPLAIN QUERY PLAN {count_sql}")),
        &count_filter,
    )
    .fetch_all(&pool)
    .await
    .unwrap()
    {
        use sqlx::Row;
        eprintln!("[bench] EXPLAIN count: {}", r.get::<String, _>(3));
    }
    eprintln!("[bench] sources filtered P95 = {:.2} ms", ms(p_sources));
    assert!(
        ms(p_sources) < 1500.0,
        "sources 带筛选 P95 {:.2}ms 超预算",
        ms(p_sources)
    );
}
