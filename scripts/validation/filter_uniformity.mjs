#!/usr/bin/env node
/**
 * filter_uniformity.mjs — 数据筛选器统一静态门禁。
 *
 * 判据:`<FilterBar>` 块内的**下拉筛选**只准用统一筛选器 `FilterSelect`(及
 * SearchInput / DateRangePicker / Button 等非下拉件)。出现 `<Select` /
 * `<NativeSelect` = 红。
 *
 * 2026-12-13 业主更正:统一的是「菜单形态」(提供商式可搜索单选);原有的
 * **时间档/分类/视图分段控件**保持原状 ⇒ `RangeToggle` 与 `ToggleGroup` 在
 * FilterBar 内合法,不得再被本门禁判红。
 *
 * 扫描面 = `webui/src/pages/**` + `webui/src/components/{app,console,layout,oauth}/**`
 * (vendored `components/ui/**` 不在判据面;`__tests__` 跳过)。
 *
 * 用法: node scripts/validation/filter_uniformity.mjs [repoRoot]
 * 负控: node scripts/validation/filter_uniformity.mjs --self-test
 */
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const arg = process.argv[2]
const ROOT = arg && !arg.startsWith('--')
  ? path.resolve(arg)
  : path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..')
const DIRS = [
  'webui/src/pages',
  'webui/src/components/app',
  'webui/src/components/console',
  'webui/src/components/layout',
  'webui/src/components/oauth',
]
const WHITELIST = []
const FILTER_BAR = /<FilterBar\b[^>]*>([\s\S]*?)<\/FilterBar>/g
/** 精确标签名:前缀不符不得命中(`Select` 不会吃掉 `SelectTrigger`)。 */
const BANNED = /<(Select|NativeSelect)(?=[\s/>])/g

export function stripComments(src) {
  return src
    .replace(/<!--[\s\S]*?-->/g, '')
    .replace(/\/\*[\s\S]*?\*\//g, '')
    .split('\n')
    .map(line => (/^\s*(\/\/|\*)/.test(line) ? '' : line))
    .join('\n')
}

export function checkFile(rel, raw) {
  const code = stripComments(raw)
  const failures = []
  for (const block of code.matchAll(FILTER_BAR)) {
    for (const tag of block[1].matchAll(BANNED)) {
      failures.push(`FF-01 FilterBar 内禁 <${tag[1]}>;数据筛选必须用 FilterSelect`)
    }
  }
  return failures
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

function load() {
  const files = []
  for (const dir of DIRS) walk(path.join(ROOT, dir), files)
  return files.map(file => ({
    rel: path.relative(ROOT, file),
    raw: fs.readFileSync(file, 'utf8'),
  }))
}

if (process.argv.includes('--self-test')) {
  const samples = [
    ['FilterBar 内裸 Select', '<FilterBar><Select v-model="x" /></FilterBar>', true],
    ['FilterBar 内 RangeToggle(分段合法)', '<FilterBar><RangeToggle v-model="x" /></FilterBar>', false],
    ['FilterBar 内 ToggleGroup(分段合法)', '<FilterBar><ToggleGroup><ToggleGroupItem /></ToggleGroup></FilterBar>', false],
    ['FilterBar 内 NativeSelect', '<FilterBar><NativeSelect /></FilterBar>', true],
    ['FilterBar 内 FilterSelect', '<FilterBar><FilterSelect v-model="x" /></FilterBar>', false],
    ['Select 在 FilterBar 外', '<div><Select /></div><FilterBar><SearchInput /></FilterBar>', false],
    ['SelectTrigger 不是 Select', '<FilterBar><SelectTrigger /></FilterBar>', false],
  ]
  let failed = 0
  for (const [name, src, shouldFail] of samples) {
    const hit = checkFile('x.vue', src).length > 0
    if (hit !== shouldFail) {
      console.error(`self-test FAIL: ${name}(预期 ${shouldFail ? '红' : '绿'})`)
      failed += 1
    }
  }
  const marketing = checkFile('webui/src/pages/console/MarketingAdminPage.vue',
    '<FilterBar><Select /></FilterBar>')
  if (marketing.length === 0) {
    console.error('self-test FAIL: 营销页未被扫描')
    failed += 1
  }
  if (failed) process.exit(1)
  console.log('filter_uniformity self-test: PASS')
  process.exit(0)
}

const files = load()
const failures = []
let bars = 0
for (const file of files) {
  bars += (stripComments(file.raw).match(/<FilterBar\b/g) ?? []).length
  for (const hit of checkFile(file.rel, file.raw)) failures.push(`${file.rel}: ${hit}`)
}
if (files.length < 100) failures.push(`自证失败:扫描文件 ${files.length} < 100`)
if (bars < 10) failures.push(`自证失败:<FilterBar> ${bars} < 10`)
if (failures.length) {
  console.error(failures.join('\n'))
  console.error(`filter_uniformity: ${failures.length} failure(s)`)
  process.exit(1)
}
console.log(`filter_uniformity: PASS(${files.length} 文件 · ${bars} FilterBar)`)
