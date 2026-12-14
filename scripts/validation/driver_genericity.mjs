#!/usr/bin/env node
/**
 * driver_genericity.mjs — 宿主零提供商/驱动名分派门禁(T8,2026-12-15 令⑧)。
 *
 * 判据:宿主代码(interface/assembly/core,排除 `rust/drivers/**` 与测试)不得以
 * 具体驱动名做分派或回落 —— 驱动能力必须经 manifest/inventory 声明消费。
 * 扫描形态:
 *   ① `registry.get|get_for|manifest_of|driver_for|driver_for_instance("name"…)`
 *   ② `driver_name == "name"` / `resolved_driver_name() == "name"`
 * 白名单只允许框架概念 `"custom"`(通用逃生舱,legacy 回落;每处标 shortcut)。
 *
 * 用法:node scripts/validation/driver_genericity.mjs [repoRoot]
 * 负控:node scripts/validation/driver_genericity.mjs --self-test
 */
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const DEFAULT_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..')
const DIRS = [
  'rust/interface/api/src',
  'rust/interface/platform/src',
  'rust/interface/platform-core/src',
  'rust/interface/iam/src',
  'rust/interface/http-auth/src',
  'rust/interface/server/src',
  'rust/assembly/bootstrap/src',
  'rust/core/usage-sqlite/src',
]
/** 框架概念(非提供商):通用逃生舱驱动。 */
const ALLOW = new Set(['custom'])
const REGISTRY_CALL = /(?:registry|drivers)\.(get|get_for|manifest_of|driver_for|driver_for_instance)\(\s*"([a-z0-9_]+)"/g
const DRIVER_EQ = /(?:driver_name|resolved_driver_name\(\))\s*==\s*"([a-z0-9_]+)"/g

export function stripComments(src) {
  return src
    .replace(/\/\*[\s\S]*?\*\//g, '')
    .split('\n')
    .map(line => (/^\s*(\/\/|\*)/.test(line) ? '' : line))
    .join('\n')
}

export function checkSource(rel, raw) {
  if (rel.includes('/tests/') || rel.endsWith('/tests.rs') || rel.includes('db_init.rs')) return []
  const code = stripComments(raw)
  const hits = []
  for (const re of [REGISTRY_CALL, DRIVER_EQ]) {
    re.lastIndex = 0
    for (const m of code.matchAll(re)) {
      const name = m[2] ?? m[1]
      if (!ALLOW.has(name)) hits.push(`${rel}: 以驱动名 "${name}" 分派/回落;驱动能力须经 manifest 声明`)
    }
  }
  return hits
}

function walk(dir, out) {
  if (!fs.existsSync(dir)) return
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name)
    if (entry.isDirectory()) {
      if (entry.name === 'tests' || entry.name === 'target') continue
      walk(full, out)
    }
    else if (entry.name.endsWith('.rs')) out.push(full)
  }
}

if (process.argv.includes('--self-test')) {
  const cases = [
    ['具体驱动回落 = 红', 'let d = app.registry.get_for("deepseek", true);', 1],
    ['具体驱动等值 = 红', 'if row.driver_name == "lingxi2api" { ok() }', 1],
    ['custom 逃生舱 = 绿', 'let d = app.registry.get_for("custom", true);', 0],
    ['动态名 = 绿', 'let d = app.registry.get_for(&row.driver_name, true);', 0],
    ['注释里的驱动名 = 绿', '// registry.get_for("deepseek") 是历史写法', 0],
  ]
  let failed = 0
  for (const [name, src, want] of cases) {
    const got = checkSource('x.rs', src).length
    if (got !== want) {
      console.error(`self-test FAIL: ${name}(预期 ${want},实得 ${got})`)
      failed += 1
    }
  }
  if (failed) process.exit(1)
  console.log('driver_genericity self-test: PASS')
  process.exit(0)
}

const root = process.argv[2] && !process.argv[2].startsWith('--') ? path.resolve(process.argv[2]) : DEFAULT_ROOT
const files = []
for (const dir of DIRS) walk(path.join(root, dir), files)
const failures = []
for (const file of files) {
  failures.push(...checkSource(path.relative(root, file), fs.readFileSync(file, 'utf8')))
}
if (files.length < 100) failures.push(`自证失败:宿主扫描文件 ${files.length} < 100`)
if (failures.length) {
  for (const f of failures) console.error(`FAIL  ${f}`)
  console.error(`driver_genericity: ${failures.length} failure(s)`)
  process.exit(1)
}
console.log(`driver_genericity: PASS(${files.length} 宿主文件 · 零未登记驱动名分派)`)
