#!/usr/bin/env node
/**
 * filter_row_budget.mjs — 筛选行单行预算门禁(T1,2026-12-15 令①)。
 *
 * 判据:同一 `<FilterBar>` 内的宽度型控件(FilterSelect / SearchInput /
 * MultiSelectCombobox 的 `width` prop)在 `sm` 档的固定宽度之和 + 默认 gap
 * 不得超过 58rem(928px)—— 公共壳 `max-w-5xl` 去掉 main/card 内边距后,
 * 桌面最窄可用宽约 944px。超预算 = 该行在桌面会折成两行。
 *
 * 豁免:含 `<DateRangePicker>` 的页级密度工具栏(时间范围控件本身宽度由
 * 日历决定,按多行设计)。白名单显式列文件,新增须附理由。
 *
 * 用法:node scripts/validation/filter_row_budget.mjs [repoRoot]
 * 负控:node scripts/validation/filter_row_budget.mjs --self-test
 */
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const DEFAULT_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..')
const DIRS = [
  'webui/src/pages',
  'webui/src/components/app',
  'webui/src/components/console',
  'webui/src/components/layout',
  'webui/src/components/oauth',
]
/** 预算(rem):58rem = 928px;桌面最窄可用宽约 944px。 */
export const BUDGET_REM = 58
/** 已登记的多行密度工具栏(文件相对路径;空 = 无豁免)。 */
const ALLOW = new Set([])

export function stripComments(src) {
  return src
    .replace(/<!--[\s\S]*?-->/g, '')
    .replace(/\/\*[\s\S]*?\*\//g, '')
    .split('\n')
    .map(line => (/^\s*(\/\/|\*)/.test(line) ? '' : line))
    .join('\n')
}

const WIDTH_TAG = /<(FilterSelect|SearchInput|MultiSelectCombobox)\b[^>]*>/g
const WIDTH_PROP = /\bwidth="([^"]*)"/
const SM_WIDTH = /\bsm:w-(\d+)\b/

/** 单个 FilterBar 块的预算检查(纯函数,self-test 共用)。 */
export function checkBar(block) {
  if (/<DateRangePicker\b/.test(block)) return null
  const widths = []
  for (const tag of block.matchAll(WIDTH_TAG)) {
    const width = WIDTH_PROP.exec(tag[0])?.[1] ?? ''
    const m = SM_WIDTH.exec(width)
    if (m) widths.push(Number(m[1]) / 4)
  }
  if (widths.length === 0) return null
  const total = widths.reduce((a, b) => a + b, 0) + (widths.length - 1) * 0.5
  return { total, count: widths.length }
}

export function checkSource(rel, raw) {
  const code = stripComments(raw)
  const failures = []
  let bars = 0
  for (const block of code.matchAll(/<FilterBar\b[^>]*>([\s\S]*?)<\/FilterBar>/g)) {
    bars += 1
    if (ALLOW.has(rel)) continue
    const budget = checkBar(block[1])
    if (budget && budget.total > BUDGET_REM) {
      failures.push(
        `${rel}: FilterBar 宽度预算 ${budget.total}rem > ${BUDGET_REM}rem(${budget.count} 控件,桌面会折行)`,
      )
    }
  }
  return { failures, bars }
}

function walk(dir, out) {
  if (!fs.existsSync(dir)) return
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name)
    if (entry.isDirectory()) {
      if (entry.name === '__tests__' || entry.name === 'ui') continue
      walk(full, out)
    }
    else if (entry.name.endsWith('.vue')) out.push(full)
  }
}

if (process.argv.includes('--self-test')) {
  const cases = [
    ['两枚长筛选(28.5rem)合规', '<FilterBar><FilterSelect width="w-full sm:w-56" /><SearchInput width="w-full sm:w-56" /></FilterBar>', true],
    ['六枚长筛选超预算', '<FilterBar><FilterSelect width="w-full sm:w-56" /><FilterSelect width="w-full sm:w-56" /><FilterSelect width="w-full sm:w-56" /><FilterSelect width="w-full sm:w-56" /><FilterSelect width="w-full sm:w-56" /><SearchInput width="w-full sm:w-56" /></FilterBar>', false],
    ['模型目录修复后(55.5rem)合规', '<FilterBar><FilterSelect width="w-full sm:w-28" /><FilterSelect width="w-full sm:w-44" /><FilterSelect width="w-full sm:w-28" /><FilterSelect width="w-full sm:w-28" /><FilterSelect width="w-full sm:w-40" /><SearchInput width="w-full sm:w-44" /></FilterBar>', true],
    ['含 DateRangePicker 豁免', '<FilterBar><DateRangePicker /><FilterSelect width="w-full sm:w-56" /><FilterSelect width="w-full sm:w-56" /><FilterSelect width="w-full sm:w-56" /><FilterSelect width="w-full sm:w-56" /><SearchInput width="w-full sm:w-56" /></FilterBar>', true],
    ['无宽度控件不判', '<FilterBar><RangeToggle /><Button>x</Button></FilterBar>', true],
    ['注释里的 FilterBar 不判', '<!-- <FilterBar><FilterSelect width="sm:w-56" /></FilterBar> -->', true],
  ]
  let failed = 0
  for (const [name, src, wantPass] of cases) {
    const got = checkSource('x.vue', src).failures.length === 0
    if (got !== wantPass) {
      console.error(`self-test FAIL: ${name}(预期 ${wantPass ? '绿' : '红'})`)
      failed += 1
    }
  }
  if (failed) process.exit(1)
  console.log('filter_row_budget self-test: PASS')
  process.exit(0)
}

const root = process.argv[2] && !process.argv[2].startsWith('--') ? path.resolve(process.argv[2]) : DEFAULT_ROOT
const files = []
for (const dir of DIRS) walk(path.join(root, dir), files)
let bars = 0
const failures = []
for (const file of files) {
  const rel = path.relative(root, file)
  const raw = fs.readFileSync(file, 'utf8')
  const result = checkSource(rel, raw)
  bars += result.bars
  failures.push(...result.failures)
}
if (bars < 15) failures.push(`自证失败:扫描到 FilterBar ${bars} < 15`)
if (failures.length) {
  for (const f of failures) console.error(`FAIL  ${f}`)
  console.error(`filter_row_budget: ${failures.length} failure(s)`)
  process.exit(1)
}
console.log(`filter_row_budget: PASS(${files.length} 文件 · ${bars} FilterBar · 预算 ${BUDGET_REM}rem)`)
