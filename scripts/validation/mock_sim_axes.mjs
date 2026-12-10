#!/usr/bin/env node
//! mock_sim_axes.mjs — 上游模拟**五轴**自包含验证件(FULLVALIDATION_V1 D2)。
//!
//! 判据 = 对 mock 上游**逐轴实测断言**(不依赖网关、不调真实模型):
//!   A 弱网:RTT / 抖动 / 丢包 / 带宽
//!   B 故障转移:通道恒失败(契约 /fail-a 失败 · /fail-b 正常)+ 多通道 + 熔断半开恢复
//!   C 权重与优先级:通道/档位身份可分辨 + 逐通道计数可对账
//!   D 概率化成功率:实测比例落配置区间
//!   E 可复现:同 seed 同序列 ⇒ 决策逐条相同
//!   F 可观测:决策环 + 计数自洽
//!   G 向后兼容:既有 mode/前缀语义不变(phase_a / e2e / T0–T8 读数不受影响)
//!
//! 用法:`node scripts/validation/mock_sim_axes.mjs [--port 25199] [--verbose]`
//! 退出码 = 失败数(0 = 全绿)。零依赖(node 内置)。

import { spawn } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import path from 'node:path';

const here = path.dirname(fileURLToPath(import.meta.url));
const VERBOSE = process.argv.includes('--verbose');
const arg = (k, d) => { const i = process.argv.indexOf('--' + k); return i > 0 ? process.argv[i + 1] : d; };
const PORT = Number(arg('port', 25199));
const BASE = `http://127.0.0.1:${PORT}`;

const fails = [];
const readings = [];
const ok = (name, detail) => { readings.push(`PASS ${name}${detail ? ' — ' + detail : ''}`); if (VERBOSE) console.log(`PASS ${name} — ${detail}`); };
const bad = (name, detail) => { fails.push(`${name}: ${detail}`); console.log(`FAIL ${name} — ${detail}`); };
const check = (name, cond, detail) => { cond ? ok(name, detail) : bad(name, detail); };

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** 发一次请求,返回 {status, ms, text, threw}。 */
async function call(pathname, init = {}) {
  const t0 = Date.now();
  try {
    const r = await fetch(BASE + pathname, { method: 'POST', body: JSON.stringify({ model: 'mock-chat' }), ...init });
    const text = await r.text();
    return { status: r.status, ms: Date.now() - t0, text, threw: false, headers: r.headers };
  }
  catch (e) {
    return { status: 0, ms: Date.now() - t0, text: String(e), threw: true };
  }
}

const getJson = async (p) => (await fetch(BASE + p)).json();
const setCfg = (patch) => fetch(BASE + '/__config', { method: 'POST', body: JSON.stringify(patch) }).then((r) => r.json());
const reset = () => fetch(BASE + '/__reset', { method: 'POST' }).then((r) => r.json());

const mock = spawn(process.execPath, [path.join(here, 'mock_upstream.mjs'), '--port', String(PORT)], { stdio: ['ignore', 'pipe', 'pipe'] });
mock.stdout.on('data', () => {});
mock.stderr.on('data', (d) => process.stderr.write(`[mock] ${d}`));

const stop = () => { try { mock.kill(); } catch { /* noop */ } };
process.on('exit', stop);

// 等健康
for (let i = 0; i < 60; i++) {
  try { if ((await fetch(BASE + '/__health')).ok) break; } catch { /* retry */ }
  await sleep(100);
}

try {
  await reset();

  // ─── A 弱网 ────────────────────────────────────────────────────────────
  {
    const r = await call('/rtt-200/chat/completions');
    check('A1 弱网·基础 RTT', r.status === 200 && r.ms >= 180, `rtt-200 ⇒ ${r.ms}ms(status ${r.status})`);
  }
  {
    const samples = [];
    for (let i = 0; i < 12; i++) samples.push((await call('/rtt-200/jitter-100/chat/completions')).ms);
    const min = Math.min(...samples), max = Math.max(...samples);
    const distinct = new Set(samples.map((m) => Math.round(m / 10))).size;
    check('A2 弱网·抖动', min >= 80 && max <= 420 && distinct >= 3, `rtt200±jitter100 ⇒ [${min},${max}]ms,${distinct} 档`);
  }
  {
    const r = await call('/loss-100/chat/completions');
    check('A3 弱网·丢包(100%)', r.threw || r.status === 0, `loss-100 ⇒ 连接断(${r.threw ? 'throw' : 'status ' + r.status})`);
  }
  {
    await reset();
    let lost = 0;
    const N = 60;
    for (let i = 0; i < N; i++) { const r = await call('/loss-40/chat/completions'); if (r.threw) lost++; }
    const ratio = lost / N;
    check('A4 弱网·丢包率', ratio > 0.15 && ratio < 0.65, `loss-40 实测 ${(ratio * 100).toFixed(0)}%(n=${N})`);
  }
  {
    const r = await call('/bw-8/chat/completions'); // 8 kbps ≈ 1 KB/s
    const bytes = Buffer.byteLength(r.text);
    const expectMs = (bytes / ((8 * 1024) / 8)) * 1000;
    check('A5 弱网·带宽整形', r.status === 200 && r.ms >= expectMs * 0.5, `${bytes}B @8kbps ⇒ ${r.ms}ms(理论 ≥${Math.round(expectMs)}ms)`);
  }

  // ─── B 故障转移 ────────────────────────────────────────────────────────
  {
    const a = await call('/fail-a/chat/completions');
    const b = await call('/fail-b/chat/completions');
    check('B1 通道恒失败契约', a.status === 502 && b.status === 200, `/fail-a=${a.status}(应 502) · /fail-b=${b.status}(应 200)`);
  }
  {
    await reset();
    await setCfg({ fail_channels: ['a', 'b'] });
    const a = await call('/ch-a/chat/completions');
    const b = await call('/ch-b/chat/completions');
    const c = await call('/ch-c/chat/completions');
    check('B2 多通道故障转移', a.status === 502 && b.status === 502 && c.status === 200, `ch-a=${a.status} ch-b=${b.status} ch-c=${c.status}`);
    await setCfg({ fail_channels: [] });
  }
  {
    await reset();
    const seq = [];
    for (let i = 0; i < 5; i++) seq.push((await call('/flap-3/chat/completions')).status);
    check('B3 熔断半开恢复', seq.slice(0, 3).every((s) => s === 503) && seq[3] === 200, `flap-3 ⇒ [${seq.join(',')}]`);
  }

  // ─── C 权重 / 优先级(身份 + 计数,网关侧配比由此对账) ────────────────────
  {
    await reset();
    const plan = [['a', 'high', 30], ['b', 'high', 10], ['c', 'low', 20]];
    for (const [ch, tier, n] of plan) for (let i = 0; i < n; i++) await call(`/ch-${ch}/tier-${tier}/chat/completions`);
    const s = await getJson('/__stats');
    const cOk = s.byChannel.a === 30 && s.byChannel.b === 10 && s.byChannel.c === 20;
    const tOk = s.byTier.high === 40 && s.byTier.low === 20;
    check('C1 通道/档位计数可对账', cOk && tOk, `byChannel=${JSON.stringify(s.byChannel)} byTier=${JSON.stringify(s.byTier)}`);
    const h = await call('/ch-a/tier-high/chat/completions');
    check('C2 身份逐请求可见', h.headers.get('x-mock-channel') === 'a' && h.headers.get('x-mock-tier') === 'high', `headers ch=${h.headers.get('x-mock-channel')} tier=${h.headers.get('x-mock-tier')}`);
  }

  // ─── D 概率化成功率 ────────────────────────────────────────────────────
  {
    await reset();
    const N = 200;
    let okN = 0;
    for (let i = 0; i < N; i++) { const r = await call('/rate-70/chat/completions'); if (r.status === 200) okN++; }
    const ratio = okN / N;
    check('D1 成功率落配置区间', ratio > 0.6 && ratio < 0.8, `rate-70 实测 ${(ratio * 100).toFixed(1)}%(n=${N})`);
  }
  {
    await reset();
    const r = await call('/rate-0/chat/completions');
    check('D2 成功率 0% 恒失败', r.status === 500, `rate-0 ⇒ ${r.status}`);
    const r2 = await call('/rate-100/chat/completions');
    check('D3 成功率 100% 恒成功', r2.status === 200, `rate-100 ⇒ ${r2.status}`);
  }

  // ─── E 可复现(同 seed 同序列) ──────────────────────────────────────────
  {
    const runOnce = async () => {
      await reset();
      const out = [];
      for (let i = 0; i < 40; i++) out.push((await call('/seed-7/rate-50/chat/completions')).status);
      return out.join(',');
    };
    const a = await runOnce();
    const b = await runOnce();
    check('E1 同 seed 可回放', a === b, a === b ? '两次序列逐条相同' : `序列不同:\n  A=${a}\n  B=${b}`);
    await reset();
    const c = [];
    for (let i = 0; i < 40; i++) c.push((await call('/seed-8/rate-50/chat/completions')).status);
    check('E2 异 seed 序列可分', c.join(',') !== a, 'seed-7 与 seed-8 序列不同');
  }

  // ─── F 可观测自洽 ──────────────────────────────────────────────────────
  {
    await reset();
    for (let i = 0; i < 10; i++) await call('/rate-50/chat/completions');
    const s = await getJson('/__stats');
    const d = await getJson('/__decisions?n=100');
    const sum = s.ok + s.loss + s.rate_fail + s.flap_fail + s.channel_fail;
    check('F1 计数自洽', sum === s.total && s.total === 10, `total=${s.total} ok=${s.ok} rate_fail=${s.rate_fail} 分类和=${sum}`);
    check('F2 决策环有界且可见', d.items.length === 10 && d.items.every((x) => x.decision), `决策 ${d.items.length} 条,末条=${JSON.stringify(d.items.at(-1)?.decision)}`);
  }

  // ─── G 向后兼容(既有语义不变) ─────────────────────────────────────────
  {
    await reset();
    const stream = await call('/mode-stream/chat/completions');
    check('G1 mode-stream 仍出 SSE', stream.status === 200 && stream.text.includes('[DONE]'), `含 [DONE]=${stream.text.includes('[DONE]')}`);
    const http4 = await call('/mode-http4/chat/completions');
    check('G2 mode-http4 仍 4xx', http4.status === 403, `⇒ ${http4.status}`);
    const http5 = await call('/mode-http5/chat/completions');
    check('G3 mode-http5 仍 5xx', http5.status === 500, `⇒ ${http5.status}`);
    const cut = await call('/mode-streamcut/chat/completions');
    check('G4 mode-streamcut 仍截断', cut.status === 200 && !cut.text.includes('[DONE]'), `含 [DONE]=${cut.text.includes('[DONE]')}`);
    const usage = await call('/p500-c100/chat/completions');
    const u = JSON.parse(usage.text).usage;
    check('G5 可编程 usage 不变', u.prompt_tokens === 500 && u.prompt_tokens_details.cached_tokens === 100, `prompt=${u.prompt_tokens} cached=${u.prompt_tokens_details?.cached_tokens}`);
    const oauth = await fetch(BASE + '/oauth/userinfo', { headers: { authorization: 'Bearer mock-access-token' } });
    check('G6 OAuth 不经注入且可用', oauth.status === 200, `/oauth/userinfo ⇒ ${oauth.status}`);
    const models = await (await fetch(BASE + '/models')).json();
    check('G7 目录端点不变', Array.isArray(models.data) && models.data.length === 5, `${models.data?.length} 枚模型`);
    const neutral = await getJson('/__config');
    check('G8 复位后配置中性', neutral.success_rate === 100 && neutral.loss_pct === 0 && neutral.rtt_ms === 0, JSON.stringify({ rate: neutral.success_rate, loss: neutral.loss_pct, rtt: neutral.rtt_ms }));
  }
}
finally {
  stop();
}

console.log('\n─── 五轴读数 ───');
for (const r of readings) console.log(r);
console.log(`\nmock_sim_axes: ${fails.length} failure(s) / ${readings.length + fails.length} checks`);
if (fails.length) { console.log('\n失败明细:'); for (const f of fails) console.log('  ' + f); }
process.exit(fails.length);
