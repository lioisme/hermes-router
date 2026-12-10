#!/usr/bin/env node
//! invariants.mjs — G5 不变量核验器独立入口(V1–V8)。
//! 与 phase_a 共用引导/种子/执行器:同一环境、同一断言实现(单源,零漂移)。
//! 用法:node scripts/validation/invariants.mjs

import { spawn } from 'node:child_process';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const phaseA = path.join(here, 'phase_a.mjs');
const args = process.argv.slice(2);
const child = spawn(process.execPath, [phaseA, '--task', 'T7INV', ...args], { stdio: 'inherit' });
child.on('exit', (code) => process.exit(code ?? 1));
