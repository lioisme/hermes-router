#!/usr/bin/env node
//! mock_upstream.mjs — 可编程 mock 上游(Phase A 基础设施,零依赖)。
//! Behavior catalog for the inference scenarios.
//! 路由约定(路径后缀驱动,与接入点 base 无关):
//!   GET  /models              → OpenAI 目录
//!   POST */chat/completions   → OpenAI chat(缺省随请求体 `stream` 标志回话 = 真上游语义;?mode=stream|nousage|http4|http5|slow|streamcut|badframe 为强制档)
//! 路径前缀开关(网关 `base_url` 只拼路径、不透传 query,故行为一律走前缀):
//!   /p<prompt>[-c<cached>]    → 可编程 usage(确定性计费对账)
//!   /mode-<mode>              → 等价 ?mode=(stream|nousage|http4|http5|hang|streamcut|badframe)
//!   /slow-<ms>                → 与 /mode-stream 组合:每帧间隔 ms(客户端断连演练)
//!   /hang                     → 流式发头后静默(空闲超时演练)
//!   /r<status>                → 强制状态码(4xx 透传演练)
//!   前缀可叠加,如 /mode-stream/slow-300/chat/completions
//!   POST */responses          → OpenAI Responses(缺省随请求体 `stream` 标志;?mode=stream|http5|slow 为强制档)
//!   POST */v1/messages        → Anthropic messages(非流式)
//!   POST */images/generations → OpenAI Images
//!   GET/POST /oauth/*         → generic OAuth 提供方(authorize 发码/token 换票/userinfo 档案)
//! 路径首段 /fail-a → 恒 502(故障转移演练);/fail-b → 正常(契约保留)。
//! usage 参数:?prompt=120&completion=30&cached=0(可编程计费对账)。
//!
//! ─────────────────────────────────────────────────────────────────────────
//! FULLVALIDATION_V1 D2(第七十三次业主令⑤):**专业上游模拟五轴**(禁调真实模型)。
//!
//! 五轴设计口径:
//!   * **弱网**:`/rtt-<ms>` 基础时延 · `/jitter-<ms>` 均匀抖动 · `/loss-<pct>` 丢包
//!     (直接断连 = 传输层丢包语义) · `/bw-<kbps>` 带宽上限(响应体/帧按速率整形);
//!   * **故障转移**:`/fail-a` 通道恒失败(既有契约)+ 配置 `fail_channels:[…]`
//!     与 `/ch-<name>` 组合 ⇒ **多通道可并存失败** + `/flap-<n>` 前 n 次失败随后恢复
//!     (**熔断半开恢复**演练);
//!   * **权重 / 优先级**:mock 侧给**通道身份 + 档位身份**(`/ch-<name>` · `/tier-<name>`,
//!     响应头 `x-mock-channel` / `x-mock-tier` 逐请求可见)+ `/__stats` 计数 ——
//!     权重配比与优先级偏好在**网关路由侧**配置,mock 只负责「可分辨 + 可计数」,
//!     两侧读数由用例逐条对账(不在此处自证路由正确);
//!   * **成功率**:`/rate-<pct>` 概率化成功(0–100),失败以 5xx 或断连表达;
//!   * **可复现**:`/seed-<n>` + 全局 `seed` ⇒ 同一序列可回放(伪随机 mulberry32);
//!   * **可观测**:逐请求注入决策进有界环(`/__decisions`,上界 512)+ 计数(`/__stats`)
//!     + 响应头 `x-mock-decision` / `x-mock-channel` / `x-mock-tier` / `x-mock-seed`。
//!
//! 控制面(全部零依赖 JSON):
//!   GET  /__health    存活 · GET/POST /__config 读写全局配置
//!   GET  /__stats     计数 + 延迟分位 · GET /__decisions 决策环
//!   POST /__reset     清计数/环/配置复位 · GET /__last 最近一次 chat 请求体(既有)
//!
//!   GET/POST/DELETE /__gates/<token>、POST /__gates/<token>/release → 独有SSE尾闸(不reset)
//!   /gate-<token>/chat/completions → 首内容帧即时,尾帧等释放;其它请求正常
//! **向后兼容**:缺省配置中性(success_rate 100 / 零丢包 / 零抖动 / 零带宽 / 零 RTT),
//! 既有前缀与 mode 语义一字不变 ⇒ phase_a / e2e / T0–T8 读数不受影响;
//! `/fail-b` 仍为**正常**通道(契约保留),多通道失败改走 `fail_channels` 配置。

import http from 'node:http';

const arg = (k, d) => {
  const i = process.argv.indexOf('--' + k);
  return i > 0 ? process.argv[i + 1] : d;
};
const PORT = Number(arg('port', 25100));
/** 监听地址(缺省环回;NAS 测试腿需容器可达 ⇒ `--bind 0.0.0.0`)。 */
const BIND = arg('bind', '127.0.0.1');
/** 引导器传入的网关基址(浏览器面 OAuth 302 落点;缺省 = 纯 API 面) */
const GATEWAY = arg('gateway', '');
let lastChatBody = null;

// ─── 模拟配置(全局,可被路径前缀逐请求覆盖) ────────────────────────────────
const DEFAULT_CFG = {
  seed: 1, // 伪随机种子(同种子同序列 ⇒ 证据可回放)
  success_rate: 100, // 概率化成功率 0..100
  rtt_ms: 0, // 基础时延
  jitter_ms: 0, // 均匀抖动 ±ms
  loss_pct: 0, // 丢包率 0..100(断连语义)
  bandwidth_kbps: 0, // 带宽上限(0 = 不限)
  fail_disconnect: false, // 概率失败以断连表达(true)或 5xx(false)
  fail_channels: [], // 恒失败通道名(与 /ch-<name> 组合 ⇒ 多通道故障转移)
};
let CFG = { ...DEFAULT_CFG, fail_channels: [] };

// ─── 计数与决策环(均设有界) ───────────────────────────────────────────────
const DECISION_MAX = 512;
const LATENCY_MAX = 2048;
const stats = { total: 0, ok: 0, loss: 0, rate_fail: 0, flap_fail: 0, channel_fail: 0, byChannel: {}, byTier: {}, latencies: [] };
const decisions = [];
let reqSeq = 0;
const flapCounters = new Map();
// S05:每旅程独有 gate,仅握住其 SSE 尾帧;不重置共享统计/配置。
const gates = new Map();

const resetAll = () => {
  CFG = { ...DEFAULT_CFG, fail_channels: [] };
  stats.total = 0; stats.ok = 0; stats.loss = 0; stats.rate_fail = 0; stats.flap_fail = 0; stats.channel_fail = 0;
  stats.byChannel = {}; stats.byTier = {}; stats.latencies = [];
  decisions.length = 0;
  flapCounters.clear();
  reqSeq = 0;
  lastChatBody = null;
};

/** mulberry32:小、快、可播种(同一 seed + 同一序号 ⇒ 同一判定序列)。 */
function rng(seed, n) {
  let t = (seed + n * 0x6d2b79f5) >>> 0;
  t = Math.imul(t ^ (t >>> 15), t | 1);
  t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
}

const json = (res, status, obj, extraHeaders = {}) => {
  const body = JSON.stringify(obj);
  res.writeHead(status, {
    'content-type': 'application/json',
    'content-length': Buffer.byteLength(body),
    ...extraHeaders,
  });
  res.end(body);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

function readBody(req) {
  return new Promise((resolve) => {
    const chunks = [];
    req.on('data', (c) => chunks.push(c));
    req.on('end', () => resolve(Buffer.concat(chunks).toString('utf8')));
  });
}

/**
 * SSE 写出:帧间隔 = max(frameDelayMs, 带宽整形推导值)。
 * 带宽模型:`kbps` 折算 bytes/s,每帧按自身字节数索取时间 ⇒ 帧越大间隔越长
 * (确定性、单调,足以表达「带宽受限」对超时/断连分类的影响)。
 */
function sse(res, frames, { end = true, cut = false, frameDelayMs = 5, kbps = 0 } = {}) {
  res.writeHead(200, { 'content-type': 'text/event-stream', 'cache-control': 'no-cache' });
  const bytesPerSec = kbps > 0 ? (kbps * 1024) / 8 : 0;
  let i = 0;
  const step = () => {
    if (i >= frames.length) {
      if (end && !cut) res.write('data: [DONE]\n\n');
      res.end();
      return;
    }
    const f = frames[i++];
    const byBw = bytesPerSec > 0 ? Math.round((Buffer.byteLength(f) / bytesPerSec) * 1000) : 0;
    res.write(f);
    setTimeout(step, Math.max(frameDelayMs, byBw));
  };
  step();
}

/** 非流式响应体的带宽整形:按体字节数延迟发送(单次 end ⇒ 顺序天然保序)。 */
function throttleJsonBody(res, kbps) {
  if (!kbps) return;
  const bytesPerSec = (kbps * 1024) / 8;
  const origEnd = res.end.bind(res);
  res.end = (chunk, ...rest) => {
    const len = chunk ? Buffer.byteLength(chunk) : 0;
    const wait = Math.round((len / bytesPerSec) * 1000);
    if (wait > 0) setTimeout(() => origEnd(chunk, ...rest), wait);
    else origEnd(chunk, ...rest);
    return res;
  };
}

const server = http.createServer(async (req, res) => {
  const u = new URL(req.url, 'http://x');
  let p = u.pathname;
  const q = u.searchParams;
  let mode = q.get('mode') || '';
  let gateToken = null;
  // FERRUM_V1 D12:显式档(前缀/查询)与缺省档要分开记 —— 缺省档随请求体 `stream` 标志回话。
  let modeExplicit = mode !== '';
  let prompt = Number(q.get('prompt') ?? 120);
  let cached = Number(q.get('cached') ?? 0);
  let slowMs = Number(q.get('slow') ?? 0);
  // 逐请求覆盖(缺省继承全局 CFG)
  const ov = { seed: null, rate: null, rtt: null, jitter: null, loss: null, bw: null, channel: null, tier: null, flap: null };
  let channelFail = false;
  // 路径前缀开关(可叠加):既有 /p /mode /slow /hang + 五轴 /rate /rtt /jitter /loss /bw
  // /seed /ch /tier /flap /fail-a(契约:/fail-b = 正常)
  for (;;) {
    const gate = p.match(/^\/gate-([a-z0-9_-]{1,80})(?=\/)/);
    if (gate) { gateToken = gate[1]; p = p.slice(gate[0].length); continue; }
    const mp = p.match(/^\/p(\d+)(?:-c(\d+))?(?=\/)/);
    if (mp) {
      prompt = Number(mp[1]);
      if (mp[2] !== undefined) cached = Number(mp[2]);
      p = p.slice(mp[0].length);
      continue;
    }
    const mm = p.match(/^\/mode-([a-z0-9]+)(?=\/)/);
    if (mm) { mode = mm[1]; modeExplicit = true; p = p.slice(mm[0].length); continue; }
    const ms = p.match(/^\/slow-(\d+)(?=\/)/);
    if (ms) { slowMs = Number(ms[1]); p = p.slice(ms[0].length); continue; }
    const mr = p.match(/^\/rate-(\d+)(?=\/)/);
    if (mr) { ov.rate = Math.min(100, Math.max(0, Number(mr[1]))); p = p.slice(mr[0].length); continue; }
    const mt = p.match(/^\/rtt-(\d+)(?=\/)/);
    if (mt) { ov.rtt = Number(mt[1]); p = p.slice(mt[0].length); continue; }
    const mj = p.match(/^\/jitter-(\d+)(?=\/)/);
    if (mj) { ov.jitter = Number(mj[1]); p = p.slice(mj[0].length); continue; }
    const ml = p.match(/^\/loss-(\d+)(?=\/)/);
    if (ml) { ov.loss = Math.min(100, Math.max(0, Number(ml[1]))); p = p.slice(ml[0].length); continue; }
    const mb = p.match(/^\/bw-(\d+)(?=\/)/);
    if (mb) { ov.bw = Number(mb[1]); p = p.slice(mb[0].length); continue; }
    const mse = p.match(/^\/seed-(\d+)(?=\/)/);
    if (mse) { ov.seed = Number(mse[1]); p = p.slice(mse[0].length); continue; }
    const mc = p.match(/^\/ch-([a-z0-9_-]+)(?=\/)/i);
    if (mc) { ov.channel = mc[1]; p = p.slice(mc[0].length); continue; }
    const mti = p.match(/^\/tier-([a-z0-9_-]+)(?=\/)/i);
    if (mti) { ov.tier = mti[1]; p = p.slice(mti[0].length); continue; }
    const mf = p.match(/^\/flap-(\d+)(?=\/)/);
    if (mf) { ov.flap = Number(mf[1]); p = p.slice(mf[0].length); continue; }
    // 契约:/fail-a 恒失败;/fail-b 正常(不吞前缀,交回原语义)
    const mfa = p.match(/^\/fail-a(?=\/)/);
    if (mfa) { channelFail = true; p = p.slice(mfa[0].length); continue; }
    const mfb = p.match(/^\/fail-b(?=\/)/);
    if (mfb) { p = p.slice(mfb[0].length); continue; }
    if (p.startsWith('/hang/')) {
      p = p.slice('/hang'.length);
      // FERRUM_V1 D12:`/hang` 与 `/mode-*` 同为**显式档** —— 必须置 modeExplicit,
      // 否则下面的「缺省档随请求体 stream 标志」会把 hang 改成 stream(INF-06 实测)。
      if (!mode) { mode = 'hang'; modeExplicit = true; }
      continue;
    }
    break;
  }
  const completion = Number(q.get('completion') ?? 30);
  const forced = p.match(/^\/r(\d{3})(?=\/)/);
  if (forced) { p = p.slice(('/r' + forced[1]).length); }

  // ─── 控制面 ───────────────────────────────────────────────────────────
  const gateControl = p.match(/^\/__gates\/([a-z0-9_-]{1,80})(\/release)?$/);
  if (gateControl) {
    const token = gateControl[1];
    let gate = gates.get(token);
    if (req.method === 'POST' && !gateControl[2]) {
      if (gate) return json(res, 409, { error: 'gate exists' });
      if (gates.size >= 64) return json(res, 409, { error: 'gate limit' });
      gate = { hits: 0, released: false, waiters: new Set() };
      gates.set(token, gate);
      return json(res, 201, { hits: 0, active: 0, released: false });
    }
    if (!gate) return json(res, 404, { error: 'gate not found' });
    if (req.method === 'POST' && gateControl[2]) {
      gate.released = true;
      for (const release of [...gate.waiters]) release();
    } else if (req.method === 'DELETE' && !gateControl[2]) {
      gate.released = true;
      for (const release of [...gate.waiters]) release();
      gates.delete(token);
      return json(res, 200, { deleted: true });
    } else if (req.method !== 'GET') return json(res, 405, { error: 'unsupported gate action' });
    return json(res, 200, { hits: gate.hits, active: gate.waiters.size, released: gate.released });
  }
  if (p === '/__health') return json(res, 200, { ok: true });
  if (p === '/__last') return json(res, 200, lastChatBody ? { raw: lastChatBody } : {});
  if (p === '/__config') {
    if (req.method === 'POST') {
      const raw = await readBody(req);
      try {
        const patch = JSON.parse(raw || '{}');
        for (const k of Object.keys(DEFAULT_CFG)) if (k in patch) CFG[k] = patch[k];
        if (!Array.isArray(CFG.fail_channels)) CFG.fail_channels = [];
      }
      catch { return json(res, 400, { error: 'bad json' }); }
    }
    return json(res, 200, { ...CFG });
  }
  if (p === '/__stats') {
    const lat = [...stats.latencies].sort((a, b) => a - b);
    const pct = (x) => (lat.length ? lat[Math.min(lat.length - 1, Math.floor(lat.length * x))] : 0);
    return json(res, 200, {
      total: stats.total, ok: stats.ok, loss: stats.loss, rate_fail: stats.rate_fail,
      flap_fail: stats.flap_fail, channel_fail: stats.channel_fail,
      byChannel: { ...stats.byChannel }, byTier: { ...stats.byTier },
      latency: { p50: pct(0.5), p95: pct(0.95), p99: pct(0.99), max: lat.length ? lat[lat.length - 1] : 0, samples: lat.length },
      cfg: { ...CFG },
    });
  }
  if (p === '/__decisions') return json(res, 200, { count: decisions.length, items: decisions.slice(-Number(q.get('n') || 50)) });
  if (p === '/__reset') { resetAll(); return json(res, 200, { ok: true }); }

  // ─── OAuth 提供方(generic 驱动对接;**不经五轴注入**,鉴权流不掺弱网) ─────
  // 浏览器面(UI 绑定流):redirect_uri(配置了 public_base_url 时)或引导器传入的
  // 网关基址可作 302 落点;无落点 = 纯 API 面(Phase A/种子仅取 state,不实访)。
  if (p === '/oauth/authorize') {
    const state = q.get('state') || 'x';
    const target = q.get('redirect_uri') || (GATEWAY ? `${GATEWAY}/auth` : '');
    if (target) {
      const sep = target.includes('?') ? '&' : '?';
      res.writeHead(302, { location: `${target}${sep}code=mock-code-${state}&state=${state}` });
      res.end();
      return;
    }
    return json(res, 200, { code: 'mock-code-' + state });
  }
  if (p === '/oauth/token') {
    await readBody(req);
    return json(res, 200, { access_token: 'mock-access-token', token_type: 'bearer' });
  }
  if (p === '/oauth/userinfo') {
    const auth = req.headers.authorization || '';
    if (!auth.includes('mock-access-token')) return json(res, 401, { error: 'bad token' });
    return json(res, 200, { id: 424242, username: 'mockuser', email: 'mockuser@example.com' });
  }

  // ─── 五轴注入管线(全协议统一;先于协议分发) ─────────────────────────────
  const channel = ov.channel ?? 'default';
  const tier = ov.tier ?? 'default';
  const seed = ov.seed ?? CFG.seed;
  const rate = ov.rate ?? CFG.success_rate;
  const rtt = ov.rtt ?? CFG.rtt_ms;
  const jitter = ov.jitter ?? CFG.jitter_ms;
  const loss = ov.loss ?? CFG.loss_pct;
  const bw = ov.bw ?? CFG.bandwidth_kbps;
  const seq = ++reqSeq;
  const r1 = rng(seed, seq * 2 + 1);
  const r2 = rng(seed, seq * 2 + 2);
  const r3 = rng(seed, seq * 2 + 3);

  const t0 = Date.now();
  let decision = 'ok';
  if (channelFail || CFG.fail_channels.includes(channel)) decision = 'channel_fail';
  else if (loss > 0 && r1 * 100 < loss) decision = 'loss';
  else if (ov.flap !== null) {
    const key = `${channel}:${p}`;
    const n = flapCounters.get(key) ?? 0;
    if (n < ov.flap) { flapCounters.set(key, n + 1); decision = 'flap_fail'; }
  }
  else if (rate < 100 && r2 * 100 >= rate) decision = 'rate_fail';

  // 弱网时延:基础 RTT + 均匀抖动(确定性取值)
  const jitterMs = jitter > 0 ? Math.round((r3 * 2 - 1) * jitter) : 0;
  const delayMs = Math.max(0, rtt + jitterMs);

  const headers = { 'x-mock-channel': channel, 'x-mock-tier': tier, 'x-mock-seed': String(seed) };
  stats.total++;
  stats.byChannel[channel] = (stats.byChannel[channel] ?? 0) + 1;
  stats.byTier[tier] = (stats.byTier[tier] ?? 0) + 1;

  const note = (d) => {
    decisions.push({ seq, channel, tier, decision: d, path: p, delayMs });
    if (decisions.length > DECISION_MAX) decisions.shift();
  };
  const fail = async (d, status, body) => {
    note(d);
    if (delayMs > 0) await sleep(delayMs);
    if (CFG.fail_disconnect) return res.destroy();
    return json(res, status, body, { ...headers, 'x-mock-decision': d });
  };

  if (decision === 'loss') { stats.loss++; note('loss'); return res.destroy(); }
  if (decision === 'channel_fail') {
    stats.channel_fail++;
    return fail('channel_fail', 502, { error: { message: `mock channel failed (${channel})`, type: 'api_error' } });
  }
  if (decision === 'flap_fail') {
    stats.flap_fail++;
    return fail('flap_fail', 503, { error: { message: 'mock flap (circuit open)', type: 'api_error' } });
  }
  if (decision === 'rate_fail') {
    stats.rate_fail++;
    return fail('rate_fail', 500, { error: { message: 'mock injected failure (rate)', type: 'api_error' } });
  }

  stats.ok++;
  if (delayMs > 0) await sleep(delayMs);
  throttleJsonBody(res, bw);
  const okHeaders = { ...headers, 'x-mock-decision': 'ok', 'x-mock-latency-ms': String(Date.now() - t0) };
  const record = () => {
    note('ok');
    stats.latencies.push(Date.now() - t0);
    if (stats.latencies.length > LATENCY_MAX) stats.latencies.shift();
  };
  const sseHeaders = (extra = {}) => { for (const [k, v] of Object.entries({ ...okHeaders, ...extra })) res.setHeader(k, v); };

  // ─── 协议分发(既有语义一字不变;仅补观测头与带宽/帧间隔) ────────────────
  if (req.method === 'GET' && p.endsWith('/models')) {
    if (mode === 'http5') { record(); return json(res, Number(q.get('status') || 500), { error: { message: 'mock 5xx', type: 'api_error' } }, okHeaders); }
    if (mode === 'slow') await sleep(slowMs || 3000);
    record();
    return json(res, 200, {
      object: 'list',
      data: ['mock-chat', 'mock-resp', 'mock-claude', 'mock-img', 'mock-free'].map((id) => ({ id, object: 'model' })),
    }, okHeaders);
  }

  if (req.method !== 'POST') { record(); return json(res, 404, { error: { message: 'mock 404' } }, okHeaders); }

  const raw = await readBody(req);
  let bodyModel = 'mock-echo';
  let bodyStream = false;
  try { const b = JSON.parse(raw); bodyModel = b.model || bodyModel; bodyStream = b.stream === true; } catch { /* 保真透传探针允许非 JSON */ }
  // FERRUM_V1 D12(实测修订):缺省模式**随请求体 `stream` 标志**(真上游语义)——
  // 旧形态缺省恒非流式 ⇒ 网关流式腿拿到 JSON 聚合体,`prime_stream` 判「无语义输出」502
  // (j10 三条 + T8 BP2/BP3 实测)。显式 `/mode-*` 前缀与 `?mode=` 仍是**强制档**,
  // 契约测试(T3 INF-03/04、THZ HZ-TTFT-02)逐字不变;plain 前缀到此按客户端语义回话。
  if (!modeExplicit && bodyStream && (p.endsWith('/chat/completions') || p.endsWith('/responses'))) mode = 'stream';
  if (p.endsWith('/chat/completions')) lastChatBody = raw;

  // THORIUM D9(令⑪):社区主流余额双端点档(OpenAI 兼容生态格式;可编程余额
  //   ?balance=<num>&used=<num>)—— deepseek 等驱动 opt-in 的对账面(声明 = 实现)。
  if (p.endsWith('/dashboard/billing/credit_grants')) {
    const bal = Number(q.get('balance') ?? 95.5);
    const used = Number(q.get('used') ?? 0.5);
    json(res, 200, { object: 'list', data: [{ total_available: bal, total_used: used }] });
    return;
  }
  if (p.endsWith('/dashboard/billing/subscription')) {
    const hard = Number(q.get('hard') ?? 96);
    const used = Number(q.get('used') ?? 0.5);
    json(res, 200, { hard_limit_usd: hard, system_hard_limit_usd: hard, total_usage: used });
    return;
  }
  if (p.endsWith('/chat/completions')) {
    if (gateToken) {
      const gate = gates.get(gateToken);
      if (!gate) return json(res, 404, { error: { message: 'isolated gate not found' } });
      gate.hits++;
      if (bodyStream) {
        record();
        res.writeHead(200, { 'content-type': 'text/event-stream', 'cache-control': 'no-cache', ...okHeaders });
        const finish = () => {
          gate.waiters.delete(finish);
          if (res.destroyed) return;
          res.write(`data: ${JSON.stringify({ id: 'chatcmpl-gate', object: 'chat.completion.chunk', model: bodyModel,
            choices: [], usage: { prompt_tokens: prompt, completion_tokens: completion, total_tokens: prompt + completion } })}\n\n`);
          res.end('data: [DONE]\n\n');
        };
        gate.waiters.add(finish);
        res.once('close', () => gate.waiters.delete(finish));
        res.write(`data: ${JSON.stringify({ id: 'chatcmpl-gate', object: 'chat.completion.chunk', model: bodyModel,
          choices: [{ index: 0, delta: { content: 'isolated capacity first frame' }, finish_reason: null }] })}\n\n`);
        if (gate.released) finish();
        return;
      }
    }
    const effMode = forced ? 'http4' : mode;
    const effStatus = forced ? Number(forced[1]) : Number(q.get('status') || 403);
    if (effMode === 'hang') {
      // 流式挂起:发头后静默(供 stream_idle_timeout 演练)。
      // 必须 flushHeaders —— 仅 writeHead 不触发内核发送,客户端/网关会一直
      // 等响应头(表现为上游请求超时),拿不到「已建立流但无数据」的语义。
      record();
      res.writeHead(200, { 'content-type': 'text/event-stream', 'cache-control': 'no-cache', ...okHeaders });
      res.flushHeaders();
      return;
    }
    if (effMode === 'http4') { record(); return json(res, effStatus, { error: { message: 'mock 4xx', type: 'invalid_request_error', code: 'mock_rejected' } }, okHeaders); }
    if (mode === 'http5') { record(); return json(res, Number(q.get('status') || 500), { error: { message: 'mock 5xx', type: 'api_error' } }, okHeaders); }
    if (mode === 'stream' && slowMs > 0) {
      record();
      sseHeaders();
      res.writeHead(200, { 'content-type': 'text/event-stream', 'cache-control': 'no-cache' });
      const frame = (o) => res.write(`data: ${JSON.stringify(o)}\n\n`);
      frame({ id: 'chatcmpl-mock', object: 'chat.completion.chunk', model: bodyModel, choices: [{ index: 0, delta: { role: 'assistant' } }] });
      let n = 0;
      const iv = setInterval(() => {
        n++;
        if (n > 30) { clearInterval(iv); res.write('data: [DONE]\n\n'); res.end(); return; }
        frame({ id: 'chatcmpl-mock', object: 'chat.completion.chunk', model: bodyModel, choices: [{ index: 0, delta: { content: 'x' } }] });
      }, slowMs || 300);
      res.on('close', () => clearInterval(iv));
      return;
    }
    if (mode === 'http4') { record(); return json(res, Number(q.get('status') || 403), { error: { message: 'mock 4xx', type: 'invalid_request_error', code: 'mock_rejected' } }, okHeaders); }
    if (mode === 'http5') { record(); return json(res, Number(q.get('status') || 500), { error: { message: 'mock 5xx', type: 'api_error' } }, okHeaders); }
    if (mode === 'slow') { await sleep(Number(q.get('ms') || 3000)); }
    if (mode === 'stream') {
      const frames = [
        `data: ${JSON.stringify({ id: 'chatcmpl-mock', object: 'chat.completion.chunk', model: bodyModel, choices: [{ index: 0, delta: { role: 'assistant' }, finish_reason: null }] })}\n\n`,
        `data: ${JSON.stringify({ id: 'chatcmpl-mock', object: 'chat.completion.chunk', model: bodyModel, choices: [{ index: 0, delta: { content: 'mock ' }, finish_reason: null }] })}\n\n`,
        `data: ${JSON.stringify({ id: 'chatcmpl-mock', object: 'chat.completion.chunk', model: bodyModel, choices: [{ index: 0, delta: { content: 'stream' }, finish_reason: null }] })}\n\n`,
        `data: ${JSON.stringify({ id: 'chatcmpl-mock', object: 'chat.completion.chunk', model: bodyModel, choices: [{ index: 0, delta: {}, finish_reason: 'stop' }] })}\n\n`,
        `data: ${JSON.stringify({ id: 'chatcmpl-mock', object: 'chat.completion.chunk', model: bodyModel, choices: [], usage: { prompt_tokens: prompt, completion_tokens: completion, total_tokens: prompt + completion, prompt_tokens_details: { cached_tokens: cached } } })}\n\n`,
      ];
      record();
      sseHeaders();
      if (q.get('cut') === '1') return sse(res, frames.slice(0, 2), { end: false, cut: true, kbps: bw });
      if (q.get('bad') === '1') return sse(res, [frames[0], 'data: {invalid json}\n\n', frames[4]], { kbps: bw });
      return sse(res, frames, { kbps: bw });
    }
    if (mode === 'streamcut') { record(); sseHeaders(); return sse(res, [], { end: false, cut: true, kbps: bw }); }
    if (mode === 'badframe') {
      record();
      sseHeaders();
      return sse(res, [
        `data: ${JSON.stringify({ id: 'chatcmpl-mock', object: 'chat.completion.chunk', model: bodyModel, choices: [{ index: 0, delta: { role: 'assistant' } }] })}\n\n`,
        'data: {invalid json}\n\n',
        `data: ${JSON.stringify({ id: 'chatcmpl-mock', object: 'chat.completion.chunk', model: bodyModel, choices: [], usage: { prompt_tokens: prompt, completion_tokens: completion, total_tokens: prompt + completion } })}\n\n`,
      ], { kbps: bw });
    }
    const usage = mode === 'nousage' ? undefined : {
      prompt_tokens: prompt, completion_tokens: completion, total_tokens: prompt + completion,
      ...(cached > 0 ? { prompt_tokens_details: { cached_tokens: cached } } : {}),
    };
    record();
    return json(res, 200, {
      id: 'chatcmpl-mock', object: 'chat.completion', created: Math.floor(Date.now() / 1000), model: bodyModel,
      choices: [{ index: 0, message: { role: 'assistant', content: 'mock ok' }, finish_reason: 'stop' }],
      ...(usage ? { usage } : {}),
    }, okHeaders);
  }

  if (p.endsWith('/responses')) {
    if (mode === 'http5') { record(); return json(res, Number(q.get('status') || 500), { error: { message: 'mock 5xx', type: 'api_error' } }, okHeaders); }
    if (mode === 'slow') await sleep(Number(q.get('ms') || 3000));
    const usage = { input_tokens: prompt, output_tokens: completion, total_tokens: prompt + completion };
    if (mode === 'stream') {
      const rid = 'resp_mock';
      const ev = (type, extra) => `data: ${JSON.stringify({ type, ...extra })}\n\n`;
      record();
      sseHeaders();
      return sse(res, [
        ev('response.created', { response: { id: rid, object: 'response', model: bodyModel, status: 'in_progress', output: [] } }),
        ev('response.output_item.added', { output_index: 0, item: { type: 'message', role: 'assistant', content: [] } }),
        ev('response.output_text.delta', { item_id: 'item0', delta: 'mock ' }),
        ev('response.output_text.delta', { item_id: 'item0', delta: 'stream' }),
        ev('response.completed', { response: { id: rid, object: 'response', model: bodyModel, status: 'completed',
          output: [{ type: 'message', role: 'assistant', content: [{ type: 'output_text', text: 'mock stream' }] }], usage } }),
      ], { kbps: bw });
    }
    record();
    return json(res, 200, {
      id: 'resp_mock', object: 'response', model: bodyModel, status: 'completed',
      output: [{ type: 'message', role: 'assistant', content: [{ type: 'output_text', text: 'mock ok' }] }],
      usage,
    }, okHeaders);
  }

  if (p.endsWith('/v1/messages')) {
    if (mode === 'http5') { record(); return json(res, Number(q.get('status') || 500), { type: 'error', error: { type: 'api_error', message: 'mock 5xx' } }, okHeaders); }
    if (mode === 'slow') await sleep(Number(q.get('ms') || 3000));
    record();
    return json(res, 200, {
      id: 'msg_mock', type: 'message', role: 'assistant', model: bodyModel,
      content: [{ type: 'text', text: 'mock ok' }], stop_reason: 'end_turn', stop_sequence: null,
      usage: { input_tokens: prompt - cached, output_tokens: completion, cache_read_input_tokens: cached, cache_creation_input_tokens: 0 },
    }, okHeaders);
  }

  // RHENIUM_V1 T4.1:原样中继腿回显(转写/翻译/重排/图像编辑)。
  // 断言点 = 网关把 multipart/JSON 里的 model 换成了物理锚。
  if (p.endsWith('/audio/transcriptions') || p.endsWith('/audio/translations')) {
    record();
    const m = /name="model"\r\n\r\n([^\r\n]+)/.exec(raw);
    return json(res, 200, { text: 'mock transcript', model: m ? m[1] : bodyModel, upstream_model: m ? m[1] : bodyModel }, okHeaders);
  }
  if (p.endsWith('/images/edits')) {
    record();
    const m = /name="model"\r\n\r\n([^\r\n]+)/.exec(raw);
    return json(res, 200, {
      created: Math.floor(Date.now() / 1000),
      model: m ? m[1] : bodyModel,
      upstream_model: m ? m[1] : bodyModel,
      data: [{ url: 'http://mock.invalid/edited.png' }],
    }, okHeaders);
  }
  if (p.endsWith('/rerank')) {
    record();
    return json(res, 200, {
      model: bodyModel,
      upstream_model: bodyModel,
      results: [{ index: 0, relevance_score: 0.9 }, { index: 1, relevance_score: 0.1 }],
      usage: { total_tokens: 7 },
    }, okHeaders);
  }

  if (p.endsWith('/images/generations')) {
    if (mode === 'http5') { record(); return json(res, Number(q.get('status') || 500), { error: { message: 'mock 5xx' } }, okHeaders); }
    record();
    return json(res, 200, { created: Math.floor(Date.now() / 1000), data: [{ url: 'http://mock.invalid/img.png' }] }, okHeaders);
  }

  record();
  return json(res, 404, { error: { message: 'mock unknown path ' + p } }, okHeaders);
});

server.listen(PORT, BIND, () => console.log(`mock upstream on ${BIND}:${PORT}`));
