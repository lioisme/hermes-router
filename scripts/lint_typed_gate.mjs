#!/usr/bin/env node
/**
 * STACK_V1 EN-08 判据:类型感知规则**确实生效**(severity ≠ 0)。
 *
 * 为什么不查 eslint.config.js 的字面量:配置里写过规则名 ≠ 该规则最终启用
 * (后面的块可以覆盖、插件没注册会直接启动失败、files 范围不匹配则整块空转)。
 * 本件读 `eslint --print-config` 的**实算结果**,即「这份配置对 src/main.ts
 * 到底开了哪些规则」——与 EN-08 原判据同口径。
 */
import { execFileSync } from 'node:child_process'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const ROOT = path.resolve(process.argv[2] ?? path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..'))
const WEBUI = path.join(ROOT, '..', 'hermes-web')

const REQUIRED = [
  '@typescript-eslint/no-floating-promises',
  '@typescript-eslint/no-misused-promises',
  '@typescript-eslint/no-base-to-string',
  '@typescript-eslint/restrict-template-expressions',
  '@typescript-eslint/await-thenable',
]

// 直接跑本地 eslint 的 JS 入口:Windows 下 `spawn('npx.cmd')` 会 EINVAL
// (Node 24 起 .cmd 需 shell:true),而绕 shell 的写法在 POSIX 上同样成立。
const raw = execFileSync(
  process.execPath,
  [path.join(WEBUI, 'node_modules', 'eslint', 'bin', 'eslint.js'), '--print-config', 'src/main.ts'],
  { cwd: WEBUI, encoding: 'utf8', maxBuffer: 64 << 20, stdio: ['ignore', 'pipe', 'ignore'] },
)
const cfg = JSON.parse(raw)
const rules = cfg.rules ?? {}
let fail = 0
// 自证:整份配置一条规则都没有 = 解析失败,不得当成「全部未启用」判红后了事
const total = Object.keys(rules).length
if (total < 100) {
  console.log(`FAIL 规则总数 ${total} < 100(print-config 解析异常,判据不可信)`)
  process.exit(1)
}
for (const r of REQUIRED) {
  const sev = Array.isArray(rules[r]) ? Number(rules[r][0]) : Number(rules[r] ?? 0)
  const ok = sev !== 0
  if (!ok) fail++
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${r} severity=${sev}`)
}
console.log(fail === 0 ? `类型感知判据通过(${REQUIRED.length} 条规则全开)` : `类型感知判据失败 ${fail} 条`)
process.exit(fail === 0 ? 0 : 1)
