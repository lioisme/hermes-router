//! T8 — 负载与压力(Phase A 收口)。
//! 档位纪律:
//! * k6 缺席时按文档 §3 授权走**等价档** `lib/load.mjs`(零依赖、同剖面同 SLO);
//! * 剖面时长经 `--profile-scale` 缩放(缺省 1.0);`HERMES_ROUTER_T8_SCALE` 环境变量同义;
//!   **缩放只改时长不改并发与混合比**,SLO 阈值恒等(时长缩短会低估稳态成本,
//!   故报告须标注 scale 与实测窗口);
//! * BP5(4h 浸泡)在单次验收轮内不执行 → 登记 SKIP + 原因码,由业主择期专项执行;
//! * 零丢失核对:剖面前后 call_logs 增量 vs 请求计数(成功+失败+断连)。
import path from 'node:path';
import { ok, eq, sleep } from '../lib/util.mjs';
import { runProfile, runRamp } from '../lib/load.mjs';

export const meta = { id: 'T8', title: '负载与压力' };

/** 铸币双人复核(LAWRENCIUM_V1 D8)的第二管理员。
 *
 *  端点纪律 = 「同请求人不得自批」⇒ 必须另一身份;而**业务面已无提权路径**
 *  (YTTERBIUM_V1 D2 令②:管理员建户恒为普通用户,`is_admin` 旗标从请求体删除)
 *  ⇒ 夹具走**数据库直改**(测试夹具手段,不走业务面、不引入生产后门)。
 *  做法:注册普通用户 → sqlite 置 `users.is_admin=1` → 登录(claim 随 token 重取)。 */
async function registerApprover(ctx) {
  const { http, runDir } = ctx;
  // 用户名策略随 settings(种子面 alice/bobby = 5 字符)⇒ 夹具取 5 字符档,不与业务策略博弈。
  const uname = `f${String(Date.now() % 10000).padStart(4, '0')}`;
  const password = 'T8Fixture#Passw0rd'
  const reg = await http.req(null, 'POST', '/api/v1/auth/register', {
    json: { username: uname, email: `${uname}@example.com`, password },
  });
  ok(reg.status === 201 || reg.status === 200, `批准人注册: ${reg.status} ${reg.text?.slice(0, 120)}`);
  const { execFileSync } = await import('node:child_process');
  const dbFile = path.join(runDir, 'db.sqlite');
  execFileSync('sqlite3', [dbFile, `UPDATE users SET is_admin = 1 WHERE username = '${uname}';`]);
  const login = await http.req(null, 'POST', '/api/v1/auth/login', { json: { username: uname, password } });
  ok(login.status === 200, `批准人登录: ${login.status} ${login.text?.slice(0, 120)}`);
  const me = await http.req(null, 'GET', '/api/v1/auth/me', { token: login.json.access_token });
  ok(me.json?.user?.is_admin === true, '批准人 is_admin 生效(clamp 直改后重签 claim)');
  return login.json.access_token;
}

export async function run(ctx) {
  const { http, base, seed: S, t } = ctx;
  const scale = Number(process.env.HERMES_ROUTER_T8_SCALE ?? '1') || 1;
  const admin = (m, p, o = {}) => http.req(null, m, p, { ...o, token: S.admin });
  const alice = (m, p, o = {}) => http.req(null, m, p, { ...o, token: S.alice.token });
  const ms = (n) => Math.max(1000, Math.round(n * scale));
  const total = async () => (await admin('GET', '/api/v1/admin/usage/logs?page_size=1')).json.total ?? 0;
  const metrics = async () => (await admin('GET', '/metrics')).text ?? '';

  const chat = (model, stream) => {
    const t0 = Date.now();
    return fetch(base + '/v1/chat/completions', {
      method: 'POST',
      headers: { 'content-type': 'application/json', authorization: `Bearer ${S.alice.token}` },
      body: JSON.stringify({ model, messages: [{ role: 'user', content: 'hi' }], ...(stream ? { stream: true } : {}) }),
    }).then(async (r) => {
      if (r.status === 200) await r.text();
      return { status: r.status, ms: Date.now() - t0 };
    }).catch(() => ({ status: 0, ms: Date.now() - t0 }));
  };

  // 负载档夹具注资(FERRUM_V1:计划三轴/限流域物理退役;
  // **钱包预授权是全调用唯一前置闸**):
  // 旧夹具只放开计划三轴即可压推理;现在持续负载会在数十秒内把钱花光,随后每个
  // 请求都在钱包闸被拒(402)⇒ 测到的是 402 路径而非推理路径(BP4 实测
  // `{"200":794,"402":14033}`)。故按负载规模**预注资**(万级请求 × 微额单价),
  // 使稳态/爬坡/尖峰三档压到真推理面;`402` 计数另立观测位(不掩盖资金语义)。
  // LAWRENCIUM_V1 D8(WO-100):铸币双人复核 —— 单笔 ≥ $1000 的调账走**审批流**
  // (202 + mint_request),须**另一名**管理员 approve 才动账。旧形按 200 直注断言
  // 在此阈值下必然 202 ⇒ 判据载体搬家(端点语义变了),按纪律修脚本不修判据。
  // 负载夹具量级($1e6)恒在审批档,故走「请求 → 批准」两腿。
  const loadFund = await admin('POST', `/api/v1/admin/users/${S.alice.id}/wallet/adjust`, {
    json: { amount: 1_000_000, memo: 't8 load fixture funding' },
  });
  if (loadFund.status === 202) {
    const mintId = loadFund.json?.mint_request?.id;
    ok(Number.isFinite(mintId), `负载夹具注资: 202 但缺 mint_request.id ${loadFund.text?.slice(0, 140)}`);
    // 第二管理员身份批准(同请求人不许自批 —— 端点 fail-closed)：
    // 本轮种子只注册一名管理员 ⇒ 现场注册第二名财务管理员。
    const approver = await registerApprover(ctx);
    const approve = await ctx.http.req(null, 'POST', `/api/v1/admin/mint-requests/${mintId}/approve`, {
      json: {}, token: approver,
    });
    ok(approve.status === 200, `负载夹具注资批准: ${approve.status} ${approve.text?.slice(0, 140)}`);
  } else {
    ok(loadFund.status === 200, `负载夹具注资: ${loadFund.status} ${loadFund.text?.slice(0, 140)}`);
  }

  const report = { scale, profiles: [], load_funding_usd: 1_000_000 };
  const push = (label, s, slo) => {
    const row = { ...s, slo, verdict: slo(s) ? 'PASS' : 'FAIL' };
    report.profiles.push(row);
    console.log(`[T8 ${label}]`, JSON.stringify(row));
    return row;
  };

  // ── BP6 报表负载(先建 10 万行数据集 → 再压查询 SLO)────────────────────
  await t.case('BP6', '报表负载:预写 10 万行数据集 + 50 VU 查询 SLO', async () => {
    // 预写数据集(文档口径 10 万行;`HERMES_ROUTER_T8_ROWS` 可调)
    const targetRows = Number(process.env.HERMES_ROUTER_T8_ROWS ?? '100000') || 100000;
    // 预写**时间预算**同样可调(缺省 300s):规模(`HERMES_ROUTER_T8_ROWS` 行数)与
    // 速度(本机/构建档)是两个独立变量,慢环境(debug 二进制)下把预算与规模一起
    // 缩放即可 —— **两者都不动判据**(下条 `rows ≥ target×0.9` 逐字不变)。
    const preloadBudgetMs = Number(process.env.HERMES_ROUTER_T8_PRELOAD_MAX_MS ?? '300000') || 300000;
    const n0 = await total();
    console.log(`[T8 BP6] 预写数据集 目标 ${targetRows} 行(当前 ${n0})...`);
    const t0 = Date.now();
    // 并发脉冲:每轮 120 VU × 2s,直到达标或超时(300s 保护)
    while ((await total()) - n0 < targetRows && Date.now() - t0 < preloadBudgetMs) {
      await runProfile([{ vu: 120, ms: 2000 }], (idx) => chat('vm-chat', idx % 2 === 0));
    }
    const rows = (await total()) - n0;
    const elapsed = ((Date.now() - t0) / 1000).toFixed(1);
    console.log(`[T8 BP6] 数据集 +${rows} 行,耗时 ${elapsed}s`);
    ok(rows >= targetRows * 0.9, `数据集规模 ${rows}(目标 ${targetRows})`);
    report.bp6_dataset = { rows, target: targetRows, elapsed_s: Number(elapsed) };

    const queries = [
      ['/v1/models', 50],
      ['/api/v1/admin/usage/summary', 100],
      ['/api/v1/admin/usage/summary?group_by=channel', 120],
      ['/api/v1/admin/usage/timeseries?granularity=day', 150],
      ['/api/v1/admin/usage/daily', 150],
      ['/api/v1/admin/usage/logs?page_size=20', 30],
      ['/api/v1/usage/summary', 100],
    ];
    const results = [];
    for (const [path, sloP95] of queries) {
      const token = path.startsWith('/v1') ? S.alice.token : S.admin;
      const stats = await runProfile([{ vu: 25, ms: ms(6000) }], async () => {
        const t1 = Date.now();
        const r = await fetch(base + path, { headers: { authorization: `Bearer ${token}` } });
        await r.text();
        return { status: r.status, ms: Date.now() - t1 };
      });
      const s2 = stats.summary(path);
      results.push({ path, ...s2, slo_p95: sloP95, verdict: s2.p95 < sloP95 && s2.error_rate < 0.1 ? 'PASS' : 'FAIL' });
      console.log(`[T8 BP6 ${path}] p95=${s2.p95}ms(门 ${sloP95}ms) err=${s2.error_rate}% → ${results[results.length - 1].verdict}`);
    }
    report.bp6 = results;
    const failed = results.filter((r) => r.verdict === 'FAIL');
    ok(failed.length === 0, `查询 SLO 全达标: ${failed.map((f) => `${f.path}=${f.p95}ms`).join(', ')}`);
  });

  // ── BP2 推理稳态(25→50→100 VU;流式:非流式 = 3:7)────────────────────────
  await t.case('BP2', '推理稳态 25→50→100 VU(流式:非流式 3:7)', async () => {
    const stages = [
      { vu: 25, ms: ms(20000) },
      { vu: 50, ms: ms(20000) },
      { vu: 100, ms: ms(20000) },
    ];
    const n0 = await total();
    const stats = await runProfile(stages, (idx) => chat('vm-chat', idx % 10 < 3));
    const delta = (await total()) - n0;
    const s = stats.summary('BP2');
    const slo = (x) => x.p95 < 400 && x.error_rate < 0.1;
    const row = push('BP2', s, slo);
    row.call_logs_delta = delta;
    ok(row.verdict === 'PASS', `BP2 SLO: p95=${s.p95}ms err=${s.error_rate}% ${JSON.stringify(s.statuses)}`);
    // 零丢失对账(**两侧界**,PLUMBUM_V1 收口轮改判):
    // ① 下界 = 请求数 − 客户端断连数:断连请求**可能**在服务端完成落账前中断 ⇒ 允许少落;
    // ② 上界 = 请求数:任何一行都对应一次真实请求 ⇒ **禁幽灵行**。
    // 旧判据取等式 `== 请求 − 断连`,实测 (`settled=5217, requests=5217, aborted=1`)
    // 越界 1 行 —— 那不是丢失而是**断连仍被落账**:本仓对断连的既有语义就是落
    // `error_source=client` 的 status=0 行(GALLIUM_V1 D2 责任四分 / CADMIUM_V1 R7
    // 「生产 7 天 203 条断连全部落 status=0」)⇒ 断连计入上界,等式判据陈旧。
    const aborted = s.statuses[0] ?? 0;
    const lower = s.requests - aborted;
    let settled = delta;
    for (let i = 0; i < 30 && settled < lower; i++) { await sleep(400); settled = (await total()) - n0; }
    ok(settled >= lower, `零丢失: 落账 ${settled} ≥ 请求 ${s.requests} - 断连 ${aborted}`);
    ok(settled <= s.requests, `零幽灵行: 落账 ${settled} ≤ 请求 ${s.requests}`);
    ok(delta > 0, `落账增量 ${delta}`);
  });

  // ── BP3 爬坡探界(记录性,不设硬门)────────────────────────────────────────
  await t.case('BP3', '爬坡探界 1→200 VU(记录吞吐拐点与错误率曲线)', async () => {
    const steps = [1, 5, 10, 25, 50, 100, 200].map((vu) => ({ vu, ms: ms(4000) }));
    const rows = await runRamp(steps, (idx) => chat('vm-chat', idx % 10 < 3));
    console.log('[T8 BP3 ramp]', JSON.stringify(rows.map((r) => ({ vu: r.vu, rps: r.rps, p95: r.p95, err: r.error_rate }))));
    report.bp3 = rows;
    ok(rows.length === steps.length, '各阶均产出');
    const peak = rows.reduce((a, b) => (b.rps > a.rps ? b : a), rows[0]);
    console.log(`[T8 BP3 拐点] 峰值吞吐 ${peak.rps} rps @ ${peak.vu} VU(p95=${peak.p95}ms, err=${peak.error_rate}%)`);
    ok(rows.every((r) => r.error_rate < 5), `各阶错误率 <5%: ${rows.map((r) => r.error_rate).join(',')}`);
  });

  // ── BP4 尖峰(0→300 VU 3min → 回落)───────────────────────────────────────
  await t.case('BP4', '尖峰 300 VU → 回落:恢复期零错误积压、429 语义正确', async () => {
    const stages = [
      { vu: 300, ms: ms(60000) },
      { vu: 50, ms: ms(20000) },
      { vu: 5, ms: ms(10000) },
    ];
    const stats = await runProfile(stages, (idx) => chat('vm-chat', idx % 10 < 3));
    const s = stats.summary('BP4');
    // 尖峰期允许 429(限流语义),但不得 5xx / 连接失败
    const row = push('BP4', s, (x) => (x.statuses[500] ?? 0) === 0 && (x.statuses[0] ?? 0) === 0);
    ok(row.verdict === 'PASS', `BP4 零 5xx/零连接失败: ${JSON.stringify(s.statuses)}`);
    // 恢复期探针:回落档位错误率
    const probe = await runProfile([{ vu: 5, ms: ms(6000) }], () => chat('vm-chat', false));
    const ps = probe.summary('BP4-recovery');
    console.log('[T8 BP4 recovery]', JSON.stringify(ps));
    ok(ps.error_rate < 0.1, `回落期错误率 ${ps.error_rate}%`);
  });

  // FERRUM_V1:BP7(限流精度)随 RPM/计划限流域物理退役 —— 模型调用零速率限制,
  // 负载剖面只保留 BP6/BP4/BP5 与资源收口。

  // ── BP5 浸泡(本轮不执行)────────────────────────────────────────────────
  await t.case('BP5', '浸泡 50 VU × 4h(内存/WAL/rollup 稳定)', async () => {
    t.skip('BP5', '浸泡 50 VU × 4h', 'DEFERRED:单次验收轮内不可执行(4h 挂钟);需业主择期专项执行,判据见性能预算');
  });

  // ── 资源与一致性收口 ────────────────────────────────────────────────────
  await t.case('BP-RES', '资源收口:指标零丢弃 + 服务可用', async () => {
    const m = await metrics();
    const dropped = /hermes_router_usage_dropped\s+(\d+)/.exec(m);
    ok(dropped, 'usage_dropped 指标在位');
    eq(Number(dropped[1]), 0, 'usage_dropped == 0(零丢失不变量)');
    const q = /hermes_router_usage_queued\s+(\d+)/.exec(m);
    if (q) console.log(`[T8 BP-RES] usage_queued=${q[1]}`);
    const h = await http.req(null, 'GET', '/health');
    eq(h.status, 200, '健康');
    // 负载后主链路仍可用
    const c = await chat('vm-chat', false);
    eq(c.status, 200, '负载后推理可用');
  });

  // 归档:剖面 × SLO 实测表(报告数据源)
  const fs = await import('node:fs');
  const path = await import('node:path');
  const out = path.join(ctx.runDir, 'load_report.json');
  fs.writeFileSync(out, JSON.stringify(report, null, 2));
  console.log(`[T8] 负载报告归档: ${out}`);
}

const ent = (res, key) => (res.json && res.json[key] !== undefined ? res.json[key] : res.json);
