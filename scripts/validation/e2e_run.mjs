#!/usr/bin/env node
//! e2e_run.mjs — Phase B(webUI e2e)入口:拉起网关/上游/种子 → 跑 Playwright → 收尾。
//! 用法:`cd webui && npm run test:e2e`(或 `node scripts/validation/e2e_run.mjs [-- <playwright args>]`)。

import { spawn } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, '..', '..');
// OGANESSON_V1 T2.4:前端源码/产物在 hermes-web 同级检出(WEB_DIR 可覆盖)。
const webui = process.env.WEB_DIR
  ? path.resolve(root, process.env.WEB_DIR)
  : path.join(root, '..', 'hermes-web');
const stateDir = path.join(webui, 'e2e', '.state');
const envFile = path.join(stateDir, 'env.json');

// 清掉陈旧状态,避免误连上一轮网关
fs.rmSync(envFile, { force: true });

const boot = spawn(process.execPath, [path.join(here, 'e2e_boot.mjs')], { stdio: ['ignore', 'inherit', 'inherit'] });

const stop = () => { try { boot.kill(); } catch { /* noop */ } };
process.on('SIGINT', () => { stop(); process.exit(130); });
process.on('SIGTERM', () => { stop(); process.exit(143); });

// 等待引导器导出状态(网关健康 + 种子完成)
const deadline = Date.now() + 180_000;
while (!fs.existsSync(envFile)) {
  if (Date.now() > deadline) { stop(); throw new Error('[e2e] 引导超时(180s):网关未就绪'); }
  await new Promise((r) => setTimeout(r, 300));
}

// `--` 是「其余为参数」的约定分隔符,不是 Playwright 的位置参数:
// 原样转发会让它把 `--project=…` 当文件过滤模式 ⇒ 定向 lane 静默退化成全矩阵
// (CI 的 p01 独占 lane 正是这个形态 ⇒ `--workers=1` 从未生效)。此处按约定吃掉它。
const passthrough = process.argv.slice(2);
if (passthrough[0] === '--') passthrough.shift();
const run = (extraArgs, env = {}) => new Promise((resolve) => {
  // 配置位于 webui/e2e/(文档约定);Playwright 默认只查 CWD,故显式 --config
  const args = ['playwright', 'test', '--config', 'e2e/playwright.config.ts', ...extraArgs];
  const p = spawn('npx', args, {
    cwd: webui,
    stdio: 'inherit',
    shell: process.platform === 'win32',
    env: { ...process.env, ...env },
  });
  p.on('exit', (c) => resolve(c ?? 1));
});

// **两 lane 与 CI 同构**:`e2e/playwright.config.ts` 已写明「4 worker 争 CPU 会把同一
// 实现的 82ms 抬到 262ms ⇒ 判据在测邻居」,CI 因此用 `--workers=1` 独占跑 p01,矩阵步
// 再带 `E2E_SKIP_PERF=1` 排除它。本地此前只有单条命令 = 人工跑「全矩阵」必假红,
// 而假红会让人去放宽阈值 —— 所以修的是**调用形态**,不是判据。
// 带参数时视为人工定向调试(含 CI 的 `-- --project=...`),原样单次透传。
let code = 0;
if (passthrough.length === 0) {
  // SAMARIUM D10:E2E_SKIP_PERF=1 透传语义 —— 外部(本机复跑/CI 补跑)已判帧预算
  // 失败并归因后,可直接以该变量跳 lane1 直进全矩阵(与本变量在矩阵内的排除语义同源)。
  if (process.env.E2E_SKIP_PERF === '1') {
    console.log('[e2e] lane 2/2 only(E2E_SKIP_PERF=1):全矩阵(排除帧预算)');
    code = await run([], { E2E_SKIP_PERF: '1' });
  }
  else {
    console.log('[e2e] lane 1/2:帧预算 p01(独占 worker)');
    code = await run(['--project=p01', '--workers=1']);
    if (code === 0) {
      console.log('[e2e] lane 2/2:全矩阵(排除帧预算)');
      code = await run([], { E2E_SKIP_PERF: '1' });
    }
  }
}
else {
  code = await run(passthrough);
}
stop();
process.exit(code);
