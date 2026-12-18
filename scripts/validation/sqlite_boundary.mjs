#!/usr/bin/env node
/**
 * sqlite_boundary.mjs — SQLite 耦合边界门禁(T4 数据库抽象,2026-12-18 升级)。
 *
 * 判据:
 *  1. hermes-core 任何文件不得出现 SQLite 类型(`SqlitePool`/`SqliteConnection`/
 *     `sqlx::sqlite`/`Database = Sqlite`);core-data 已中立化,旧白名单退役。
 *  2. 宿主平台端口(ports.rs)不得出现 SQLite 类型名。
 *  3. **ratchet**:宿主 `rust/**` 每个文件出现的 SQLite 次数不得高于
 *     `scripts/validation/db_coupling_baseline.json`;基线里没有的新文件一旦
 *     出现即红。基线只允许架构评审后用 `--update-baseline` 更新(只降不升)。
 *
 * 用法:
 *   node scripts/validation/sqlite_boundary.mjs .              # 校验
 *   node scripts/validation/sqlite_boundary.mjs --self-test     # 负控
 *   node scripts/validation/sqlite_boundary.mjs . --update-baseline
 */
import { readFileSync, readdirSync, statSync, existsSync, writeFileSync } from 'node:fs'
import { join, relative, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const HERE = fileURLToPath(new URL('.', import.meta.url))
const BASE = resolve(HERE, 'db_coupling_baseline.json')
const PATTERNS = [/SqlitePool/, /SqliteConnection/, /sqlx::sqlite/, /Database = Sqlite/]

function hitsIn(file, text) {
  const hits = []
  for (const [i, line] of text.split(/\r?\n/).entries()) {
    if (PATTERNS.some(re => re.test(line))) hits.push({ file, line: i + 1, text: line.trim() })
  }
  return hits
}

function walk(dir, out) {
  if (!existsSync(dir)) return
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

/** base: 文件 → 允许命中数;counts: Map<文件, 命中数>。返回违规行。 */
function ratchetCheck(base, counts) {
  const out = []
  for (const [file, n] of counts) {
    if (!Object.hasOwn(base, file)) {
      out.push(`${file}: 新增文件引入 SQLite 耦合(${n} 处);请在 db adapter 层收敛后再提交`)
    } else if (n > base[file]) {
      out.push(`${file}: SQLite 耦合 ${n} > 基线 ${base[file]}(ratchet 只降不升)`)
    }
  }
  return out
}

const args = process.argv.slice(2)
if (args.includes('--self-test')) {
  const failures = []
  if (hitsIn('sample.rs', 'let pool: &SqlitePool = x;\nlet ok = 1;').length !== 1) {
    failures.push('检测未命中 SqlitePool')
  }
  if (hitsIn('sample.rs', 'let pool: &DbPool = x;').length !== 0) {
    failures.push('DbPool 别名被误判')
  }
  if (ratchetCheck(Object.create(null), new Map([['rust/new.rs', 1]])).length !== 1) {
    failures.push('ratchet 未拦截新文件')
  }
  if (ratchetCheck({ 'rust/a.rs': 2 }, new Map([['rust/a.rs', 3]])).length !== 1) {
    failures.push('ratchet 未拦截增长')
  }
  if (ratchetCheck({ 'rust/a.rs': 3 }, new Map([['rust/a.rs', 2]])).length !== 0) {
    failures.push('ratchet 误拦收缩')
  }
  if (failures.length) {
    for (const f of failures) console.error(`FAIL  ${f}`)
    process.exit(1)
  }
  console.log('PASS  sqlite-boundary self-test')
  process.exit(0)
}

const updateBaseline = args.includes('--update-baseline')
const root = args.find(a => !a.startsWith('--')) ?? '.'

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
  failures.push(...hitsIn(`hermes-core/${rel}`, readFileSync(file, 'utf8')))
}

const portFile = join(root, 'rust/interface/platform/src/ports.rs')
if (existsSync(portFile)) {
  failures.push(...hitsIn('rust/interface/platform/src/ports.rs', readFileSync(portFile, 'utf8')))
}

const hostFiles = []
walk(join(root, 'rust'), hostFiles)
const counts = new Map()
for (const file of hostFiles) {
  const rel = relative(root, file).replaceAll('\\', '/')
  const n = hitsIn(rel, readFileSync(file, 'utf8')).length
  if (n > 0) counts.set(rel, n)
}

if (updateBaseline) {
  const sorted = Object.fromEntries([...counts].sort(([a], [b]) => a.localeCompare(b)))
  writeFileSync(BASE, JSON.stringify(sorted, null, 2) + '\n')
  const total = [...counts.values()].reduce((a, b) => a + b, 0)
  console.log(`sqlite_boundary: baseline updated (${counts.size} files, ${total} hits)`)
  process.exit(0)
}

const baseline = existsSync(BASE) ? JSON.parse(readFileSync(BASE, 'utf8')) : {}
failures.push(...ratchetCheck(baseline, counts))

if (failures.length) {
  for (const f of failures) {
    if (typeof f === 'string') console.error(`FAIL  ${f}`)
    else console.error(`FAIL  ${f.file}:${f.line}  ${f.text}`)
  }
  console.error(`\n${failures.length} SQLite boundary violation(s)`)
  process.exit(1)
}
const total = [...counts.values()].reduce((a, b) => a + b, 0)
console.log(`PASS  sqlite boundary (core 零 SQLite;宿主 ratchet ${counts.size} 文件 / ${total} 处 ≤ 基线)`)
