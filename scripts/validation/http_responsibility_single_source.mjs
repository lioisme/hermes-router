#!/usr/bin/env node
/**
 * http_responsibility_single_source.mjs — HTTP 状态码责任单一实现门禁。
 *
 * 2026-12-12 业主令②:上游状态码 → 责任（用户/上游/网关）只能由
 * `hermes-core` 的 `fault` 责任官解释一次。宿主的路由/计费/平台错误层
 * 禁止再写状态码区间、白名单或 `status == 4xx` 分支。
 *
 * 判据（任一命中 = 红）：
 *   HR-01 状态码区间比较（`status >= 400` / `status < 500` / `400..=499`）。
 *   HR-02 SQL 状态区间扣减（`http_status BETWEEN 400 AND 499` 等）。
 *   HR-03 逐状态码比较/matches 白名单（`status == 429`、`matches!(status, 401 | ...)`）。
 *   HR-04 客户端/服务端错误快捷判定（`is_client_error` / `is_server_error`）。
 *
 * 扫描面 = 路由 invoke、usage、platform error。GitHub 第三方 API 的
 * `repo_stats.rs` 是外部服务边界，单独豁免并在文档中注明。
 *
 * 用法：node scripts/validation/http_responsibility_single_source.mjs [repoRoot]
 * 负控：node scripts/validation/http_responsibility_single_source.mjs --self-test
 */
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const arg = process.argv[2]
const ROOT = arg && !arg.startsWith('--')
  ? path.resolve(arg)
  : path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..')
const SCAN = [
  'rust/interface/api/src/router/invoke',
  'rust/interface/api/src/usage',
  'rust/core/usage-sqlite/src',
  'rust/db/schema_baseline.sql',
  'rust/interface/platform/src/error.rs',
]

function stripComments(src) {
  return src
    .replace(/\/\*[\s\S]*?\*\//g, '')
    .replace(/\/\/[^\n]*/g, '')
}

export function checkSource(rel, raw) {
  const code = stripComments(raw)
  const failures = []
  const lines = code.split('\n')
  const rules = [
    [/\b(?:status|upstream_status|http_status)\s*(?:>=|<=|>|<)\s*(?:400|500)\b/, 'HR-01 状态码区间比较'],
    [/(?:\b(?:status|upstream_status|http_status)\b[^\n]{0,20}\b400\s*\.\.=?\s*499\b|BETWEEN\s+400\s+AND\s+499)/i, 'HR-02 SQL 状态区间扣减'],
    [/\b(?:status|upstream_status)\s*==\s*(?:400|401|402|403|404|408|409|413|415|422|429|500|502|503|504)\b/, 'HR-03 逐状态码比较'],
    [/matches!\s*\(\s*(?:status|upstream_status)\s*,/, 'HR-03 matches 状态白名单'],
    [/\b(?:is_client_error|is_server_error)\b/, 'HR-04 客户端/服务端错误快捷判定'],
  ]
  for (let i = 0; i < lines.length; i += 1) {
    for (const [re, rule] of rules) {
      if (re.test(lines[i])) failures.push({ file: rel, line: i + 1, rule })
    }
  }
  return failures
}

function walk(dir, out) {
  if (!fs.existsSync(dir)) return
  const stat = fs.statSync(dir)
  if (stat.isFile()) {
    if (dir.endsWith('.rs')) out.push(dir)
    return
  }
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name)
    if (entry.isDirectory()) walk(full, out)
    else if (entry.name.endsWith('.rs')) out.push(full)
  }
}

if (process.argv.includes('--self-test')) {
  const cases = [
    { name: 'range', src: 'if status >= 400 { x }', want: 'HR-01' },
    { name: 'sql range', src: 'AND http_status BETWEEN 400 AND 499', want: 'HR-02' },
    { name: 'literal', src: 'if upstream_status == 429 { retry() }', want: 'HR-03' },
    { name: 'matches', src: 'matches!(status, 401 | 403 | 429)', want: 'HR-03' },
    { name: 'shortcut', src: 'if e.status.is_client_error() {}', want: 'HR-04' },
    { name: 'clean', src: 'let class = fault::classify_full(status, code, param, message);', want: null },
  ]
  let failed = 0
  for (const c of cases) {
    const got = checkSource('x.rs', c.src)
    const hit = c.want ? got.some(f => f.rule.startsWith(c.want)) : got.length === 0
    if (!hit) {
      failed += 1
      console.error(`self-test FAIL: ${c.name} want=${c.want} got=${JSON.stringify(got)}`)
    }
  }
  if (failed) process.exit(1)
  console.log('http_responsibility_single_source self-test: PASS')
  process.exit(0)
}

const files = []
for (const rel of SCAN) walk(path.join(ROOT, rel), files)
const failures = files.flatMap(file => checkSource(path.relative(ROOT, file), fs.readFileSync(file, 'utf8')))
if (failures.length) {
  for (const f of failures) console.error(`${f.file}:${f.line}: ${f.rule}`)
  console.error(`http_responsibility_single_source: ${failures.length} violation(s)`)
  process.exit(1)
}
console.log(`http_responsibility_single_source: PASS (${files.length} files)`)
