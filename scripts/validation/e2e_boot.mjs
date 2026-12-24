#!/usr/bin/env node
//! e2e_boot.mjs — Phase B(webUI e2e)网关/上游/种子引导器。
//! 与 phase_a 同源复用(`lib/seed.mjs` 等),但**常驻**:Playwright globalSetup
//! 拉起本进程,globalTeardown 终止;期间导出 `webui/e2e/.state/` 三角色 storage
//! state 与 `env.json`(baseURL / mockBase / run-id)。
//!
//! 纪律:dist 新鲜度预检(源码新于 dist 即 fail-fast)、动态端口、随机密钥、
//! 临时库、证据落 `target/validation/<run-id>-E2E/`。

import { spawn, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import net from 'node:net';
import nodeHttp from 'node:http';
import path from 'node:path';
import crypto from 'node:crypto';
import { fileURLToPath } from 'node:url';
import { resolveSources, sourceScanPaths } from './driver_sources.mjs';
import { Http } from './lib/util.mjs';
import { seed } from './lib/seed.mjs';
import { SmtpSink } from './lib/smtp.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, '..', '..');
// OGANESSON_V1 T2.4:前端源码/产物在 hermes-web 同级检出(WEB_DIR 可覆盖)。
const webui = process.env.WEB_DIR
  ? path.resolve(root, process.env.WEB_DIR)
  : path.join(root, '..', 'hermes-web');
const stateDir = path.join(webui, 'e2e', '.state');

const pickPort = () => new Promise((resolve, reject) => {
  const srv = net.createServer();
  srv.listen(0, '127.0.0.1', () => { const p = srv.address().port; srv.close(() => resolve(p)); });
  srv.on('error', reject);
});
const waitHealthy = async (url, timeoutMs, label) => {
  const dl = Date.now() + timeoutMs;
  while (Date.now() < dl) {
    try { const r = await fetch(url); if (r.ok) return; } catch { /* not yet */ }
    await new Promise((r) => setTimeout(r, 300));
  }
  throw new Error(`${label} not healthy: ${url}`);
};

/** dist 新鲜度预检:webui/src 最新 mtime > webui/dist 最新 mtime → fail-fast。 */
function assertDistFresh() {
  const dist = path.join(webui, 'dist', 'index.html');
  if (!fs.existsSync(dist)) throw new Error('webui/dist 缺失:先 `cd webui && npm run build`');
  const distMtime = fs.statSync(dist).mtimeMs;
  let newest = 0;
  const walk = (dir) => {
    for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
      const p = path.join(dir, e.name);
      if (e.isDirectory()) walk(p);
      else newest = Math.max(newest, fs.statSync(p).mtimeMs);
    }
  };
  walk(path.join(webui, 'src'));
  if (newest > distMtime) {
    throw new Error(`dist 过期: webui/src 最新 ${new Date(newest).toISOString()} > dist ${new Date(distMtime).toISOString()};先重建前端`);
  }
}

assertDistFresh();
fs.mkdirSync(stateDir, { recursive: true });

const runId = new Date().toISOString().replace(/[:.]/g, '-').slice(0, 19) + '-E2E';
const runDir = path.join(root, 'target', 'validation', runId);
fs.mkdirSync(runDir, { recursive: true });

// QG-01:CI 跑在 ubuntu runner 上 ⇒ 二进制名不得硬编码 `.exe`(Windows 本地照旧)。
// WO-153:允许显式指定二进制(性能门禁必须在 release 形态上量;缺省仍是 debug)。
const bin = process.env.HERMES_ROUTER_SERVER_BIN
  ? path.resolve(root, process.env.HERMES_ROUTER_SERVER_BIN)
  : path.join(root, 'target', 'debug', process.platform === 'win32' ? 'hermes-router.exe' : 'hermes-router');
if (!fs.existsSync(bin)) throw new Error(`server binary missing: ${bin}`);

/**
 * INDIUM_V1 批次五(与 assertDistFresh 同一条纪律的**另一半**):二进制陈旧预检。
 *
 * 触发形态就是本仓实跑过的那次:e2e 全矩阵红在三枚「分布面板」旅程上,而红的原因
 * 不是代码错 —— `target/debug/hermes-router` 还是批次二**之前**的产物,五个新维
 * 在跑起来的网关里根本不存在 ⇒ 5 路 grouped 请求全 400。判据读的是旧实现,却记在
 * 新提交的账上(比红更糟的是**绿**:旧二进制上跑出的绿,证明不了任何新代码)。
 */
function assertBinaryFresh() {
  const binMtime = fs.statSync(bin).mtimeMs;
  let newest = 0;
  let newestFile = '';
  const walk = (dir) => {
    for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
      if (e.name === 'target' || e.name === 'node_modules') continue;
      const p = path.join(dir, e.name);
      if (e.isDirectory()) {
        // 测试目录不参与「二进制新鲜度」：改动 `tests/**` 不会重建二进制
        // （cargo 指纹同理）⇒ 计入就会把「改了一个用例」判成「二进制过期」，
        // 逼人做无意义的全量重建 = 测量失真（WO-153 实证）。
        if (e.name === 'tests' || e.name === 'benches') continue;
        walk(p);
      } else if (e.name.endsWith('.rs') && /\.(rs|toml)$/.test(e.name) && fs.statSync(p).mtimeMs > newest) {
        newest = fs.statSync(p).mtimeMs;
        newestFile = p;
      }
    }
  };
  const sources = resolveSources(root);
  for (const dir of sourceScanPaths(sources, 'rust')) walk(dir);
  walk(path.join(root, 'tools', 'boundary'));
  for (const p of [path.join(root, 'Cargo.toml'), path.join(root, 'Cargo.lock'), ...new Set(sources.drivers.filter(d => d.external).map(d => path.resolve(d.dir, '../..', 'Cargo.toml')))]) {
    if (fs.statSync(p).mtimeMs > newest) {
      newest = fs.statSync(p).mtimeMs;
      newestFile = p;
    }
  }
  if (newest > binMtime) {
    throw new Error(
      `server binary 过期: ${path.relative(root, newestFile)} 新于 ${path.relative(root, bin)}` +
      `;先 \`cargo build -p hermes-router-server -j 2\` 再跑 e2e(旧二进制上跑出的读数不属于本次改动)`,
    );
  }
}
assertBinaryFresh();

const mockPort = await pickPort();
const port = await pickPort();
const mockBase = `http://127.0.0.1:${mockPort}`;
const base = `http://127.0.0.1:${port}`;
const log = (p) => fs.openSync(path.join(runDir, p), 'a');

const mockProc = spawn(process.execPath, [path.join(root, 'scripts', 'validation', 'mock_upstream.mjs'), '--port', String(mockPort), '--gateway', base],
  { stdio: ['ignore', log('mock.log'), log('mock.log')] });
const smtp = new SmtpSink();
const smtpPort = await smtp.start();
const srvEnv = {
  ...process.env,
  BIND_ADDR: '127.0.0.1', PORT: String(port),
  // TENNESSINE_V1:上游授权回跳 redirect 需要浏览器可达的公网基址 —— dev 沙箱
  // 里即本绑定地址(缺省时 resolve_oauth_base 会推导出 https 前缀,浏览器不可达)。
  HERMES_ROUTER_PUBLIC_BASE_URL: `http://127.0.0.1:${port}`,
  // UNTRIQUADIUM_V1 E2:HERMES_ROUTER_E2E_DB 覆盖库路径(默认 runDir/db.sqlite)——
  // 供「预播种生产规模库」的内存复现实验挂载(实验先离线播种再由此引导)。
  DATABASE_URL: process.env.HERMES_ROUTER_E2E_DB ?? path.join(runDir, 'db.sqlite'),
  JWT_SECRET: crypto.randomBytes(32).toString('hex'),
  HERMES_ROUTER_CHANNEL_SECRET: crypto.randomBytes(32).toString('hex'),
  HERMES_ROUTER_ENV: 'dev', RUST_LOG: 'info',
};
// UNQUADBIUM_V1 令③:运行期自动迁移已退役(schema guard 对未初始化库 fail-closed)
// ⇒ 起服前先执行一次性手动迁移(空库建基线;与 deploy.ps1 -Migrate 同一部署模型)。
const mig = spawnSync(bin, ['migrate'], {
  cwd: runDir, env: srvEnv,
  stdio: ['ignore', log('server.log'), log('server.log')],
});
if (mig.status !== 0) {
  throw new Error(`hermes-router migrate 失败(exit ${mig.status});证据见 ${path.join(runDir, 'server.log')}`);
}
const srvProc = spawn(bin, [], {
  cwd: runDir,
  env: srvEnv,
  stdio: ['ignore', log('server.log'), log('server.log')],
});

const cleanup = () => { try { srvProc.kill(); } catch { /* noop */ } try { mockProc.kill(); } catch { /* noop */ } smtp.stop(); };
process.on('SIGTERM', () => { cleanup(); process.exit(0); });
process.on('SIGINT', () => { cleanup(); process.exit(0); });

await waitHealthy(mockBase + '/__health', 15000, 'mock upstream');
await waitHealthy(base + '/health', 90000, 'gateway');
const http = new Http(base);
const S = await seed({ http, mockBase, smtpPort });
// 全矩阵 4 worker 跑 ~24min > 默认 access TTL 15min;过期后并发刷新会种族
// ⇒ 大批 401。TTL 是 DB 设置键(env 通道已退役),用 admin PATCH 拉到 4h。
// 并行旅程还会同时为同一用户建钥;默认 10 枚配额会让合法用例 409,故 e2e 面
// 把上限放宽(phase_a 仍按产品默认 10 验证,产品默认值不变)。
const ttlRes = await http.req(null, 'PATCH', '/api/v1/admin/settings', {
  token: S.admin,
  json: { jwt_access_ttl_secs: 14400, max_api_keys_per_user: 100 },
});
if (ttlRes.status !== 200) throw new Error(`seed jwt access ttl: ${ttlRes.status} ${ttlRes.text?.slice(0, 150)}`);

/** 以 HTTP 登录取 token 对,产出 Playwright storage state(localStorage 键与 webui 单源)。 */
async function storageState(username, password) {
  const r = await http.req(null, 'POST', '/api/v1/auth/login', { json: { username, password } });
  if (r.status !== 200) throw new Error(`login ${username}: ${r.status} ${r.text?.slice(0, 150)}`);
  const origin = new URL(base).origin;
  return {
    cookies: [],
    origins: [{
      origin,
      localStorage: [
        { name: 'hermes-router:access', value: r.json.access_token },
        { name: 'hermes-router:refresh', value: r.json.refresh_token },
      ],
    }],
  };
}

fs.writeFileSync(path.join(stateDir, 'admin.json'), JSON.stringify(await storageState('valadm', 'Admin#12345'), null, 2));
fs.writeFileSync(path.join(stateDir, 'user.json'), JSON.stringify(await storageState('alice', 'User#12345'), null, 2));
fs.writeFileSync(path.join(stateDir, 'anon.json'), JSON.stringify({ cookies: [], origins: [] }, null, 2));

//! PALLADIUM_V1 D2(业主要求②「线路是所有用户都可以看到的」+ 测速须能用):
//! 线路判据要有**非真空**的输入 ⇒ 引导器以管理员身份登记一条备用 origin,
//! 并把它写进 env.json 供 user 角色旅程逐条比对。选 `localhost` 而非虚构域:
//! 它与 `127.0.0.1` 是**不同 origin**(浏览器的 origin 含 host 字面)但同样可达,
//! 于是「异源线路测速」在离线沙箱里既有真跨源路径、又不依赖外网 DNS
//! (虚构域会走 DNS 失败,把判据退化成「等不等得到不可达」的竞态)。
//! 鉴权口径 = `http.req(jarName, method, path, { token })` —— 首参是 **cookie jar 名**,不是令牌;
//! 写成 `http.req(token, …)` 会静默不带 Authorization ⇒ 401(本仓 Http 的既有形状,seed.mjs 同源)。
const altOrigin = base.replace('127.0.0.1', 'localhost');
const lineRes = await http.req(null, 'POST', '/api/v1/admin/ingress-lines', {
  token: S.admin,
  json: { origin: altOrigin, note: 'e2e-alt-origin' },
});
if (lineRes.status !== 201) throw new Error(`seed ingress line: ${lineRes.status} ${lineRes.text?.slice(0, 150)}`);

// J2/J3 验证码投递读口:SMTP 收件池经 HTTP 暴露给 Playwright(Node 侧 page.request)。
const mailPort = await pickPort();
const mailServer = nodeHttp.createServer((req, res) => {
  const u = new URL(req.url, 'http://x');
  if (u.pathname !== '/__mail') {
    res.writeHead(404).end();
    return;
  }
  const to = u.searchParams.get('to') || '';
  const hits = smtp.messages.filter((m) => m.to.some((t) => t.includes(to)));
  const last = hits[hits.length - 1];
  res.writeHead(200, { 'content-type': 'application/json' });
  res.end(JSON.stringify(last ?? null));
});
await new Promise((resolve) => mailServer.listen(mailPort, '127.0.0.1', resolve));

fs.writeFileSync(path.join(stateDir, 'env.json'), JSON.stringify({
  base, mockBase, runId, runDir, smtpPort, mailPort,
  users: { admin: 'valadm', user: 'alice', password: 'User#12345', adminPassword: 'Admin#12345' },
  ids: { alice: S.alice.id, admin: S.adminMe.user.id, bob: S.bob.id, carol: S.carol.id },
  // HORIZON D13 m01 路由矩阵:渠道/平台模型详情页需要实体 id
  channels: { a: S.chA.id },
  instances: { a: S.chA.instance_id },
  vms: { chat: S.vmChat.id },
  redeem: { code: S.redeemCodes[0] },
  // FERRUM_V1:计划/订阅域物理退役 —— 引导状态不再导出 plans 实体。
  // PALLADIUM_V1 D2:引导器登记的备用 origin(user 角色线路判据的非真空输入)
  ingress: { altOrigin },
  // BISMUTH_V1 批次三:支付面种子(通道 id + 密钥已知的 EPay 参数,旅程自算签名)
  payment: S.payment,
}, null, 2));

console.log(`[e2e_boot] ready base=${base} mock=${mockBase} run-id=${runId}`);
console.log('[e2e_boot] storage states exported to webui/e2e/.state');
// 常驻:等待 teardown 终止
setInterval(() => {}, 1 << 30);
