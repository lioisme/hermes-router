#!/usr/bin/env node
/**
 * driver_genericity.mjs — 宿主零提供商/驱动名分派门禁(T8,2026-12-15 令⑧)。
 *
 * 判据:宿主代码(interface/assembly/core,排除 `rust/drivers/**` 与测试)不得以
 * 具体驱动名做分派或回落 —— 驱动能力必须经 manifest/inventory 声明消费。
 * 扫描形态:
 *   ① `registry.get|get_for|manifest_of|driver_for|driver_for_instance("name"…)`
 *   ② `driver_name == "name"` / `resolved_driver_name() == "name"`(双向)
 *   ③ `driver_name.starts_with("name")`
 *   ④ `match driver_name { "name" => … }`(含 `|` 多臂)
 *   ⑤ `matches!(driver_name, "name" | …)`
 *   ⑥ `names.contains(&"name")`(注册集合断言)
 * 白名单只允许框架概念 `"custom"`(通用逃生舱,legacy 回落;每处标 shortcut)。
 * 业务词汇(driver 无关的保留用户名等)按「文件 + 词汇」精确放行,
 * 不再整文件跳过(`db_init.rs` 的保留词数组属业务数据,不是驱动分派)。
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
/** 业务词汇精确放行:文件 → 词集(不是整文件跳过)。 */
const BUSINESS_ALLOW = new Map([
  [
    'rust/interface/api/src/db_init.rs',
    new Set([
      'token',
      'hermes-router',
      'tokenrs',
      'model',
      'models',
      'openai',
      'anthropic',
      'claude',
      'gemini',
      'deepseek',
      'openrouter',
    ]),
  ],
])
const NAME = '"([a-z0-9_-]+)"'
const REGISTRY_CALL = new RegExp(
  `(?:registry|drivers)\\.(?:get|get_for|manifest_of|driver_for|driver_for_instance)\\(\\s*${NAME}`,
  'g',
)
const DRIVER_REF =
  '(?:[A-Za-z_][\\w]*\\.)*(?:driver_name|resolved_driver_name\\s*\\(\\s*\\)|manifest\\.name)' +
  '(?:\\s*\\.\\s*as_str\\(\\s*\\))?'
const DRIVER_EQ = new RegExp(`${DRIVER_REF}\\s*(?:==|!=)\\s*${NAME}`, 'g')
const DRIVER_EQ_REVERSED = new RegExp(`${NAME}\\s*(?:==|!=)\\s*${DRIVER_REF}`, 'g')
const DRIVER_STR_METHOD = new RegExp(
  `${DRIVER_REF}\\s*\\.\\s*(?:starts_with|ends_with|contains|eq|ne)\\(\\s*${NAME}`,
  'g',
)
const NAMES_CONTAINS = new RegExp(
  `\\b(?:driver_)?names\\s*\\.\\s*contains\\(\\s*&?\\s*(?:String::from\\()?\\s*${NAME}`,
  'g',
)
const MATCH_DRIVER = new RegExp(`match\\s+&?\\s*${DRIVER_REF}\\s*\\{`, 'g')
const MATCHES_DRIVER = new RegExp(`matches!\\s*\\(\\s*&?\\s*${DRIVER_REF}\\s*,\\s*([^)]*)\\)`, 'g')

export function stripComments(src) {
  return src
    .replace(/\/\*[\s\S]*?\*\//g, '')
    .split('\n')
    .map(line => (/^\s*(\/\/|\*)/.test(line) ? '' : line))
    .join('\n')
}

/** 从 `{` 起取配平块(跳过字符串/字符字面量),找不到返回空串。 */
function balancedBlock(src, openAt) {
  let depth = 0
  let quote = ''
  let escaped = false
  for (let i = openAt; i < src.length; i += 1) {
    const ch = src[i]
    if (quote) {
      if (escaped) escaped = false
      else if (ch === '\\') escaped = true
      else if (ch === quote) quote = ''
      continue
    }
    if (ch === '"') {
      quote = ch
      continue
    }
    if (ch === '{') depth += 1
    else if (ch === '}') {
      depth -= 1
      if (depth === 0) return src.slice(openAt, i + 1)
    }
  }
  return ''
}

function quotedMatches(re, code) {
  const names = []
  re.lastIndex = 0
  for (const m of code.matchAll(re)) names.push(m[1])
  return names
}

function matchArms(code) {
  const names = []
  MATCH_DRIVER.lastIndex = 0
  for (const m of code.matchAll(MATCH_DRIVER)) {
    const open = code.indexOf('{', m.index)
    const block = balancedBlock(code, open)
    names.push(...quotedMatches(new RegExp(`${NAME}\\s*(?:\\||=>)`, 'g'), block))
  }
  return names
}

function concreteNames(code) {
  const names = []
  for (const re of [REGISTRY_CALL, DRIVER_EQ, DRIVER_EQ_REVERSED, DRIVER_STR_METHOD, NAMES_CONTAINS]) {
    names.push(...quotedMatches(re, code))
  }
  MATCHES_DRIVER.lastIndex = 0
  for (const m of code.matchAll(MATCHES_DRIVER)) names.push(...quotedMatches(new RegExp(NAME, 'g'), m[1]))
  names.push(...matchArms(code))
  return names
}

export function checkSource(rel, raw) {
  if (rel.includes('/tests/') || rel.endsWith('/tests.rs')) return []
  const code = stripComments(raw)
  const business = BUSINESS_ALLOW.get(rel) ?? new Set()
  const hits = []
  for (const name of concreteNames(code)) {
    if (ALLOW.has(name) || business.has(name)) continue
    hits.push(`${rel}: 以驱动名 "${name}" 分派/回落;驱动能力须经 manifest 声明`)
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
    ['具体驱动反向等值 = 红', 'if "gemini" == row.driver_name { ok() }', 1],
    ['具体驱动前缀 = 红', 'if driver_name.starts_with("open") { ok() }', 1],
    ['具体驱动 as_str 等值 = 红', 'if driver_name.as_str() == "gemini" { ok() }', 1],
    ['具体驱动 eq = 红', 'if row.driver_name.eq("deepseek") { ok() }', 1],
    ['具体驱动 match 臂 = 红', 'match driver_name { "opencode-zen" | "opencode-go" => ok(), _ => {} }', 2],
    ['具体驱动 matches! = 红', 'if matches!(driver_name, "openai" | "anthropic") { ok() }', 2],
    ['清单名 matches! = 红', 'if matches!(reg.manifest.name, "openai" | "deepseek") { ok() }', 2],
    ['清单名 match = 红', 'match reg.manifest.name { "gemini" => ok(), _ => {} }', 1],
    ['清单名等值 = 红', 'if manifest.name == "anthropic" { ok() }', 1],
    ['注册集合断言 = 红', 'assert!(names.contains(&"agnes"));', 1],
    ['custom 逃生舱 = 绿', 'let d = app.registry.get_for("custom", true);', 0],
    ['动态名 = 绿', 'let d = app.registry.get_for(&row.driver_name, true);', 0],
    ['非 driver_name 的 match = 绿', 'match kind { "openai" => 1, _ => 0 };', 0],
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
  const dbInit = 'rust/interface/api/src/db_init.rs'
  const allowlisted = checkSource(dbInit, 'match driver_name { "openai" => {} }').length
  const notListed = checkSource(dbInit, 'match driver_name { "unknownvendor" => {} }').length
  if (allowlisted !== 0) {
    console.error('self-test FAIL: db_init 业务词汇白名单未生效')
    failed += 1
  }
  if (notListed !== 1) {
    console.error('self-test FAIL: db_init 白名单外的驱动名未报红')
    failed += 1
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
