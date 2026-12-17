#!/usr/bin/env node
/**
 * SQLite 边界门禁:
 *  1. hermes-core 只允许 `foundation/data` 暂时持有 SQLite 类型(分页原语待
 *     Phase 2 泛化);其余核心 crate 新出现 SQLite 类型即红。
 *  2. 宿主平台端口 trait(ports.rs)与 foundation 层不得出现 SQLite 类型名;
 *     统一用 `crate::db::DbPool` / `DbConnection` 别名。
 *
 * 用法:node scripts/validation/sqlite_boundary.mjs .
 * 自检:node scripts/validation/sqlite_boundary.mjs --self-test
 */
import { readFileSync, readdirSync, statSync, existsSync } from 'node:fs'
import { join } from 'node:path'

const root = process.argv[2] ?? '.'
const selfTest = process.argv[2] === '--self-test'
const CORE_ALLOW = 'foundation/data/src/lib.rs'
const PATTERNS = [/SqlitePool/, /SqliteConnection/, /sqlx::sqlite/, /Database = Sqlite/]

export function violations(file, text) {
  const hits = []
  for (const [i, line] of text.split(/\r?\n/).entries()) {
    if (PATTERNS.some(re => re.test(line))) {
      hits.push({ file, line: i + 1, text: line.trim() })
    }
  }
  return hits
}

function walk(dir, out) {
  for (const name of readdirSync(dir)) {
    if (name === 'target' || name === '.git' || name === 'node_modules') continue
    const full = join(dir, name)
    let st
    try { st = statSync(full) } catch { continue }
    if (st.isSymbolicLink()) continue
    if (st.isDirectory()) { walk(full, out); continue }
    if (name.endsWith('.rs')) out.push(full)
  }
}

if (selfTest) {
  const sample = 'let pool: &SqlitePool = x;\nlet ok = 1;'
  const hits = violations('sample.rs', sample)
  if (hits.length !== 1) {
    console.error(`FAIL  self-test expected 1 hit, got ${hits.length}`)
    process.exit(1)
  }
  if (violations('sample.rs', 'let pool: &DbPool = x;').length !== 0) {
    console.error('FAIL  self-test flagged the DbPool alias')
    process.exit(1)
  }
  console.log('PASS  sqlite-boundary self-test')
  process.exit(0)
}

const coreRoot = join(root, '..', 'hermes-core', 'rust')
if (!existsSync(coreRoot)) {
  console.error(`FAIL  sibling hermes-core not found at ${coreRoot}`)
  process.exit(1)
}
const failures = []
const coreFiles = []
walk(coreRoot, coreFiles)
for (const file of coreFiles) {
  const rel = file.slice(coreRoot.length + 1).replaceAll('\\', '/')
  if (rel === CORE_ALLOW) continue
  failures.push(...violations(`hermes-core/${rel}`, readFileSync(file, 'utf8')))
}

const portFile = join(root, 'rust/interface/platform/src/ports.rs')
if (existsSync(portFile)) {
  failures.push(...violations('rust/interface/platform/src/ports.rs', readFileSync(portFile, 'utf8')))
}

if (failures.length) {
  for (const f of failures) {
    console.error(`FAIL  ${f.file}:${f.line}  ${f.text}`)
  }
  console.error(`\n${failures.length} SQLite boundary violation(s)`)
  process.exit(1)
}
console.log(`PASS  sqlite boundary (core allowlist: ${CORE_ALLOW})`)
