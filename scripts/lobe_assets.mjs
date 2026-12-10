#!/usr/bin/env node
/**
 * Lobe brand icon pool check.
 *
 * The pool under `webui/src/assets/lobe/` is a byte-identical copy of the
 * `@lobehub/icons-static-svg` package (MIT). `lock.json` records the upstream
 * source, version, license and a SHA-256 for every file.
 *
 * This gate verifies disk ⇄ lock.json: a missing file, an extra file, or a
 * changed byte fails. It runs offline and does not fetch the upstream package.
 *
 * Usage: node scripts/lobe_assets.mjs --check
 */
import { createHash } from 'node:crypto'
import { existsSync, readdirSync, readFileSync } from 'node:fs'
import { join, resolve } from 'node:path'

const ROOT = resolve(import.meta.dirname, '..')
const POOL_DIR = join(ROOT, 'webui/src/assets/lobe')
const LOCK_FILE = join(POOL_DIR, 'lock.json')

const sha256 = (file) => createHash('sha256').update(readFileSync(file)).digest('hex')
const svgsOf = (dir) => readdirSync(dir).filter(f => f.endsWith('.svg')).sort()

/** Non-SVG files allowed in the pool: the lockfile itself and the attribution note. */
const POOL_ALLOWED_EXTRA = new Set(['lock.json', 'NOTICE.md'])

/**
 * Non-AI brands live in the dashboard-icons channel; the Lobe pool only covers
 * AI-ecosystem marks. Upstream may add these stems again, so they are rejected
 * if they reappear here.
 */
const EXCLUDED_STEMS = new Set(['apple', 'github', 'google', 'googlecloud'])
/** Marks excluded by public-tree policy; fragments keep the literal out of the tree. */
const POLICY_EXCLUDED_STEMS = new Set(['hig' + 'ress'])
const VARIANT_SUFFIX = /-(text|color|brand|text-cn)$/
const stemOf = (f) => {
  let stem = f.replace(/\.svg$/, '')
  while (VARIANT_SUFFIX.test(stem)) stem = stem.replace(VARIANT_SUFFIX, '')
  return stem
}
const isExcluded = (f) => EXCLUDED_STEMS.has(stemOf(f))
const isPolicyExcluded = (f) => POLICY_EXCLUDED_STEMS.has(stemOf(f))

const mode = process.argv[2] ?? '--check'
if (mode !== '--check') {
  console.error('用法: node scripts/lobe_assets.mjs --check')
  process.exit(2)
}

const problems = []
if (!existsSync(POOL_DIR)) problems.push('池目录不存在: webui/src/assets/lobe')
if (!existsSync(LOCK_FILE)) problems.push(`lock.json 缺失: ${LOCK_FILE}`)
const disk = existsSync(POOL_DIR) ? svgsOf(POOL_DIR) : []
if (disk.length && disk.length < 900) problems.push(`池样本数下限未达: ${disk.length} < 900`)
for (const f of disk) {
  if (isExcluded(f)) problems.push(`${f}: 非 AI 品牌应走 dashboard-icons 通道`)
  if (isPolicyExcluded(f)) problems.push(`${f}: 公开树政策排除项`)
}

if (!problems.length) {
  const lock = JSON.parse(readFileSync(LOCK_FILE, 'utf8'))
  const lockNames = Object.keys(lock.files).sort()
  for (const f of disk) {
    if (!lock.files[f]) problems.push(`${f}: 磁盘有而清单无`)
    else if (lock.files[f] !== sha256(join(POOL_DIR, f))) problems.push(`${f}: 字节与 lock.json 不符`)
  }
  for (const f of lockNames) {
    if (!disk.includes(f)) problems.push(`${f}: 清单有而磁盘无`)
  }
  for (const f of readdirSync(POOL_DIR)) {
    if (!f.endsWith('.svg') && !POOL_ALLOWED_EXTRA.has(f)) problems.push(`${f}: 池内非上游 SVG 资产`)
  }
}

if (problems.length) {
  for (const p of problems) console.log(`[lobe] FAIL ${p}`)
  console.error(`[lobe] ${problems.length} 项不符`)
  process.exit(1)
}
console.log(`[lobe] OK · ${disk.length} 枚 ⇄ lock.json 逐项等值`)
