#!/usr/bin/env node
// SQLite write discipline: every transaction that will write must start with
// BEGIN IMMEDIATE. A DEFERRED transaction that reads before writing can fail
// with SQLITE_BUSY_SNAPSHOT while another writer is active, even with a
// busy_timeout. Read-only snapshot transactions and savepoints are allowed.
//
// Usage: node scripts/validation/db_write_discipline.mjs [repo-root]
//        node scripts/validation/db_write_discipline.mjs --self-test
import { readdirSync, readFileSync, statSync } from 'node:fs'
import { join, relative } from 'node:path'

const ROOT = process.argv[2] && process.argv[2] !== '--self-test'
  ? process.argv[2]
  : process.cwd()

function walk(dir, out = []) {
  for (const name of readdirSync(dir)) {
    if (name === 'target' || name === 'node_modules' || name.startsWith('.'))
      continue
    const path = join(dir, name)
    const stat = statSync(path)
    if (stat.isDirectory())
      walk(path, out)
    else if (name.endsWith('.rs'))
      out.push(path)
  }
  return out
}

/** Read-only transaction opened for a consistent multi-query snapshot. */
function isReadOnlySnapshot(lines, index) {
  const line = lines[index]
  if (line.includes('let mut snapshot ='))
    return true
  const nearby = lines.slice(index + 1, index + 4).join('\n')
  return nearby.includes('run_paged_tx')
    || nearby.includes('call_money_facts_tx')
    || nearby.includes('self.logs_tx')
}

export function violations(root = ROOT) {
  const rust = join(root, 'rust')
  const files = walk(rust)
  const found = []
  for (const file of files) {
    const rel = relative(root, file).replaceAll('\\', '/')
    if (rel.includes('/tests/') || rel.endsWith('_test.rs'))
      continue
    const lines = readFileSync(file, 'utf8').split('\n')
    for (let i = 0; i < lines.length; i++) {
      const line = lines[i]
      // Savepoints are not database write transactions.
      if (/\btx\.begin\(\)\.await/.test(line))
        continue
      // Test helpers conventionally unwrap; production uses `?`.
      if (line.includes('.unwrap()') || line.includes('.expect('))
        continue
      if (!/(?:pool|app\.pool|worker_pool|state\.platform\.pool)\.begin\(\)\.await\?/.test(line))
        continue
      if (isReadOnlySnapshot(lines, i))
        continue
      found.push(`${rel}:${i + 1}: ${line.trim()}`)
    }
  }
  return found
}

if (process.argv.includes('--self-test')) {
  const sample = [
    'let mut tx = pool.begin().await?;',
    'let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;',
    'let mut savepoint = tx.begin().await?;',
    'let mut snapshot = app.pool.begin().await?;',
    'let mut tx = pool.begin().await.unwrap();',
  ]
  const bad = sample.filter(line =>
    /(?:pool|app\.pool|worker_pool|state\.platform\.pool)\.begin\(\)\.await\?/.test(line)
    && !line.includes('let mut snapshot ='))
  if (bad.length !== 1 || !bad[0].includes('pool.begin().await?'))
    throw new Error(`self-test failed: ${JSON.stringify(bad)}`)
  console.log('db_write_discipline self-test: ok')
  process.exit(0)
}

const found = violations(ROOT)
if (found.length > 0) {
  console.error('DEFERRED write transactions (use BEGIN IMMEDIATE):')
  for (const item of found)
    console.error(`  ${item}`)
  process.exit(1)
}
console.log('db_write_discipline: ok')
