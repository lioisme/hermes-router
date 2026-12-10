#!/usr/bin/env node
//! phase_a.mjs — Phase A 执行器(T0–T7 = 功能档;THZ = HORIZON 契约门禁档;
//! T8 = 负载档需 release 与长挂钟;webUI e2e 走 e2e_run.mjs 自有入口)。
//! 用法:node scripts/validation/phase_a.mjs --task T0 [--filter X-] [--keep] [--release] [--all]
//! 每轮:随机端口 + 全新临时库 + 随机密钥;mock 上游 + 网关双进程;证据落 target/validation/<run-id>/。

import { spawn, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import net from 'node:net';
import path from 'node:path';
import crypto from 'node:crypto';
import { fileURLToPath } from 'node:url';
import { Http, createT, summarize, ok } from './lib/util.mjs';
import { seed } from './lib/seed.mjs';
import { SmtpSink } from './lib/smtp.mjs';
import { refreshIsolation } from './lib/isolation.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, '..', '..');

const argOf = (k, d) => {
  const i = process.argv.indexOf('--' + k);
  return i > 0 ? process.argv[i + 1] : d;
};
const has = (k) => process.argv.includes('--' + k);
const task = argOf('task', 'T0');
const filter = argOf('filter', '');
const keep = has('keep');
const release = has('release');
// 功能档顺序(T8 负载档需 release 构建与长挂钟,单独显式指定,不进 all 聚合)
const TASK_ORDER = ['T0', 'T1', 'T2', 'T3', 'T4', 'T5', 'T6', 'T7', 'T10', 'THZ'];
const tasks = task === 'all' || task === 'g6' ? TASK_ORDER : [task];
// 任务 id 白名单 = T0..T8 + THZ(HORIZON 契约门禁)+ 聚合档(all/g6)+ 探针/核验器
// (PROBE*/T7INV);核验器与探针共用同一引导与种子,保证「独立可跑」与环境同构。
ok(/^(T[0-9]|T10|all|g6|PROBE[0-9]*|T7INV|THZ)$/.test(task), `unknown task ${task}`);

function pickPort() {
  return new Promise((resolve, reject) => {
    const srv = net.createServer();
    srv.listen(0, '127.0.0.1', () => {
      const p = srv.address().port;
      srv.close(() => resolve(p));
    });
    srv.on('error', reject);
  });
}
const waitHealthy = async (url, timeoutMs, label) => {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    try {
      const r = await fetch(url);
      if (r.ok) return;
    } catch { /* not yet */ }
    await new Promise((r) => setTimeout(r, 300));
  }
  throw new Error(`${label} not healthy: ${url}`);
};

const runId = new Date().toISOString().replace(/[:.]/g, '-').slice(0, 19) + '-' + task;
const runDir = path.join(root, 'target', 'validation', runId);
fs.mkdirSync(runDir, { recursive: true });
// 二进制名随平台(与 e2e_boot.mjs 同式):硬编码 `.exe` 让这套 339 例契约跑在 Linux/CI 上
// 直接以「binary missing」终止 = 判据跑不起来等于没有判据(实测本仓 CI 跑 Linux)。
const bin = path.join(root, 'target', release ? 'release' : 'debug',
  process.platform === 'win32' ? 'hermes-router.exe' : 'hermes-router');
if (!fs.existsSync(bin)) throw new Error(`server binary missing: ${bin} (先构建,注意 webui/dist 前置)`);

const mockPort = await pickPort();
const port = await pickPort();
const mockBase = `http://127.0.0.1:${mockPort}`;
const base = `http://127.0.0.1:${port}`;
const log = (p) => fs.openSync(path.join(runDir, p), 'a');

console.log(`[phase_a] run-id=${runId} task=${tasks.join(',')} gateway=${base} mock=${mockBase}`);

const mockProc = spawn(process.execPath, [path.join(root, 'scripts', 'validation', 'mock_upstream.mjs'), '--port', String(mockPort)],
  { stdio: ['ignore', log('mock.log'), log('mock.log')] });
const hex = () => crypto.randomBytes(32).toString('hex');
const jwtSecret = hex();
const channelSecret = hex();
const smtp = new SmtpSink();
const smtpPort = await smtp.start();
const srvEnv = {
  ...process.env,
  BIND_ADDR: '127.0.0.1', PORT: String(port),
  DATABASE_URL: path.join(runDir, 'db.sqlite'),
  JWT_SECRET: jwtSecret, HERMES_ROUTER_CHANNEL_SECRET: channelSecret,
  HERMES_ROUTER_ENV: 'dev', RUST_LOG: 'info',
};
// 运行期自动迁移已退役(schema guard 对未初始化库 fail-closed)⇒ 起服前一次性 migrate。
const mig = spawnSync(bin, ['migrate'], {
  cwd: runDir, env: srvEnv,
  stdio: ['ignore', log('server.log'), log('server.log')],
});
if (mig.status !== 0) {
  throw new Error(`migrate 失败(exit ${mig.status});证据见 ${path.join(runDir, 'server.log')}`);
}
const srvProc = spawn(bin, [], {
  cwd: runDir, // 脱离仓库根:dotenvy 不读仓库 .env
  env: srvEnv,
  stdio: ['ignore', log('server.log'), log('server.log')],
});

let code = 0;
try {
  await waitHealthy(mockBase + '/__health', 15000, 'mock upstream');
  await waitHealthy(base + '/health', 90000, 'gateway');
  const http = new Http(base);
  console.log('[phase_a] seeding...');
  const S = await seed({ http, mockBase, smtpPort });
  console.log('[phase_a] seeded. running cases...');

  const all = [];
  for (const id of tasks) {
    const mod = await import(`./tasks/${id}.mjs`);
    const t = createT(id, filter);
    process.stdout.write(`\n=== ${id} ${mod.meta?.title || ''} ===\n`);
    // 任务边界隔离:令牌重取(FERRUM_V1 后计划限流域退役,无窗口需复位)
    await refreshIsolation({ http, seed: S });
    await mod.run({ http, base, mockBase, seed: S, t, filter, runDir, jwtSecret, channelSecret, smtp });
    const s = summarize(id, t.results);
    all.push({ task: id, results: t.results, ...s });
  }
  fs.writeFileSync(path.join(runDir, 'results.json'), JSON.stringify({ runId, base, mockBase, tasks: all }, null, 2));
  const totalFail = all.reduce((a, b) => a + b.failed, 0);
  const totalSkip = all.reduce((a, b) => a + b.skipped, 0);
  const totalPass = all.reduce((a, b) => a + b.pass, 0);
  console.log(`\n[phase_a] TOTAL pass=${totalPass} fail=${totalFail} skip=${totalSkip} evidence=${runDir}`);
  code = totalFail > 0 ? 1 : 0;
} catch (err) {
  console.error(`[phase_a] FATAL: ${err?.stack || err}`);
  code = 2;
} finally {
  srvProc.kill();
  mockProc.kill();
  smtp.stop();
}
process.exit(code);
