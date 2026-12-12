#!/usr/bin/env node
/**
 * skeleton_standard.mjs — 列表骨架统一规范门禁（2026-12-12）。
 *
 * 判据（任一命中 = 红）：
 *   SK-01 列表面（含 `<StackTable`）禁止用单块空白 Skeleton 冒充表格。
 *   SK-02 `TablePanelSkeleton bare` 必须显式声明 `:gap`（0/3/4），不得吃默认盲盒。
 *   SK-03 真实有 `PagerBar` 的列表禁止把骨架行数写成 3/4/6 字面量，必须取页大小。
 *   SK-04 列表面禁止手写 `<Skeleton v-for>` 行循环（必须走共享列表骨架）。
 *   SK-05 `StackTable` 禁止再使用 `:loading` / `#loading`（列表骨架只有
 *         `TablePanelSkeleton` 一套；旧内建槽已退役）。
 *
 * 例外：`components/ui/**`、骨架组件自身、`StackTable.vue`、`MobileCardList.vue`
 * （后两者是共享基元，本身就是规范实现）。
 *
 * 用法：node scripts/validation/skeleton_standard.mjs [repoRoot]
 * 负控：node scripts/validation/skeleton_standard.mjs --self-test
 */
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const arg = process.argv[2]
const ROOT = arg && !arg.startsWith('--')
  ? path.resolve(arg)
  : path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..')
const SCAN_DIRS = ['webui/src/pages', 'webui/src/components']
const EXEMPT = new Set([
  'webui/src/components/app/TablePanelSkeleton.vue',
  'webui/src/components/app/CardSkeleton.vue',
  'webui/src/components/ui/skeleton/Skeleton.vue',
  'webui/src/components/app/StackTable.vue',
  'webui/src/components/app/MobileCardList.vue',
])

export function stripComments(src) {
  return src
    .replace(/<!--[\s\S]*?-->/g, '')
    .replace(/\/\*[\s\S]*?\*\//g, '')
    .split('\n')
    .map(line => (/^\s*(\/\/|\*)/.test(line) ? '' : line))
    .join('\n')
}

function panelTags(code) {
  return [...code.matchAll(/<TablePanelSkeleton\b([\s\S]*?)\/>/g)].map(m => m[1])
}

export function checkSource(rel, raw) {
  const code = stripComments(raw)
  if (EXEMPT.has(rel) || rel.includes('/components/ui/')) return []
  const failures = []
  const hasStack = /<StackTable\b/.test(code)
  const hasPanel = /<TablePanelSkeleton\b/.test(code)
  const hasPager = /<PagerBar\b/.test(code)

  // SK-01：列表面用 h-16..h-40 的单块空白骨架冒充表格。
  if (
    hasStack
    && !hasPanel
    && /<Skeleton\b[^>]*\bclass="[^"]*\bh-(?:16|20|24|32|40)\b/.test(code)
  ) {
    failures.push('SK-01 列表面单块空白骨架（应使用 TablePanelSkeleton）')
  }

  // SK-04：列表面手写 Skeleton 行循环。
  if (
    hasStack
    && !hasPanel
    && /<Skeleton\b[^>]*\bv-for=/.test(code)
  ) {
    failures.push('SK-04 列表面手写 Skeleton v-for（应使用 TablePanelSkeleton）')
  }

  // SK-05：StackTable 内建 loading 槽已退役。
  if (/<StackTable\b[^>]*\b(?::loading|loading)=/.test(code)) {
    failures.push('SK-05 StackTable 不得再使用 :loading（列表骨架统一 TablePanelSkeleton）')
  }

  for (const attrs of panelTags(code)) {
    const bare = /\bbare\b/.test(attrs)
    const hasGap = /(?::gap|gap)=/.test(attrs)
    if (bare && !hasGap) {
      failures.push('SK-02 TablePanelSkeleton bare 缺少显式 :gap')
    }
    const rowsLiteral = attrs.match(/:rows="([346])"/)
    if (rowsLiteral && hasPager) {
      failures.push(`SK-03 列表骨架行数硬编码 ${rowsLiteral[1]}（应取页大小/默认 PAGE_SIZE_DEFAULT）`)
    }
  }
  return failures
}

function walk(dir, out) {
  if (!fs.existsSync(dir)) return
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name)
    if (entry.isDirectory()) {
      walk(full, out)
    } else if (entry.name.endsWith('.vue')) {
      out.push(full)
    }
  }
}

function load() {
  const files = []
  for (const dir of SCAN_DIRS) walk(path.join(ROOT, dir), files)
  return files.map(file => ({
    rel: path.relative(ROOT, file),
    raw: fs.readFileSync(file, 'utf8'),
  }))
}

if (process.argv.includes('--self-test')) {
  const cases = [
    {
      name: 'single block table skeleton',
      rel: 'webui/src/pages/X.vue',
      src: '<StackTable /><Skeleton class="h-24 w-full" />',
      want: 'SK-01',
    },
    {
      name: 'hand written loop',
      rel: 'webui/src/pages/X.vue',
      src: '<StackTable /><Skeleton v-for="i in 6" :key="i" class="h-9" />',
      want: 'SK-04',
    },
    {
      name: 'bare without gap',
      rel: 'webui/src/pages/X.vue',
      src: '<CardContent><TablePanelSkeleton bare :rows="pageSize" /></CardContent>',
      want: 'SK-02',
    },
    {
      name: 'literal rows with pager',
      rel: 'webui/src/pages/X.vue',
      src: '<PagerBar /><TablePanelSkeleton bare :gap="4" :rows="4" />',
      want: 'SK-03',
    },
    {
      name: 'retired stack table loading',
      rel: 'webui/src/pages/X.vue',
      src: '<StackTable :loading="pending" />',
      want: 'SK-05',
    },
    {
      name: 'clean shared skeleton',
      rel: 'webui/src/pages/X.vue',
      src: '<PagerBar /><TablePanelSkeleton bare :gap="4" :rows="pageSize" />',
      want: null,
    },
  ]
  let failed = 0
  for (const c of cases) {
    const got = checkSource(c.rel, c.src)
    const hit = c.want ? got.some(f => f.startsWith(c.want)) : got.length === 0
    if (!hit) {
      failed += 1
      console.error(`self-test FAIL: ${c.name} want=${c.want} got=${JSON.stringify(got)}`)
    }
  }
  if (failed) process.exit(1)
  console.log('skeleton_standard self-test: PASS')
  process.exit(0)
}

const files = load()
let failures = 0
for (const file of files) {
  const hits = checkSource(file.rel, file.raw)
  for (const hit of hits) {
    failures += 1
    console.error(`${file.rel}: ${hit}`)
  }
}
if (failures) {
  console.error(`skeleton_standard: ${failures} violation(s)`)
  process.exit(1)
}
console.log(`skeleton_standard: PASS (${files.length} files)`)
