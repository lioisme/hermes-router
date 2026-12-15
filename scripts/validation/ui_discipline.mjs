#!/usr/bin/env node
/**
 * ui_discipline.mjs — 业务面 UI 纪律静态门禁。
 *
 * 判据(任一命中 = 红):
 *   UD-01 业务面禁裸原生控件(button/input/select/textarea):一律走 `components/ui`。
 *   UD-02 列表堆叠断点禁裸字面量:只准 `@min-stack` / `@max-stack`。
 *   UD-03 `CardTitle` 禁重复声明基座字号(`class="text-base"`)。
 *   UD-04 Button 内禁自拼 `<Spinner>`:忙态唯一载体 = `LoadingButton`。
 *   UD-05 禁 arbitrary 字号(`text-[13px]`):字号来自注册 ramp。
 *   UD-06 禁 Tailwind 调色板类与 class 内 hex/rgb/hsl:颜色只走 token。
 *
 * 扫描面 = `webui/src/pages/**` + `webui/src/components/{app,console,account,layout,oauth}/**`
 * (vendored `components/ui/**` 不在判据面)。
 *
 * 用法: node scripts/validation/ui_discipline.mjs [repoRoot]
 * 负控: node scripts/validation/ui_discipline.mjs --self-test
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
  'webui/src/components/account',
  'webui/src/components/layout',
  'webui/src/components/oauth',
]

const PALETTE = /\b(?:bg|text|border|ring|from|to|via)-(?:slate|gray|zinc|neutral|stone|red|orange|amber|yellow|lime|green|emerald|teal|cyan|sky|blue|indigo|violet|purple|fuchsia|pink|rose)-\d{2,3}\b/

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
  if (/<(button|input|select|textarea)\b/.test(code)) failures.push('UD-01 裸原生控件')
  if (/@min-\[46rem\]|@max-\[46rem\]/.test(code)) failures.push('UD-02 裸 46rem 断点')
  if (/<CardTitle\b[^>]*\bclass="[^"]*\btext-base\b/.test(code)) failures.push('UD-03 CardTitle 重复字号')
  if (!rel.endsWith('LoadingButton.vue') && /<Button\b[^>]*>\s*<Spinner\b/.test(code)) {
    failures.push('UD-04 Button 内自拼 Spinner')
  }
  if (/text-\[\d+(?:\.\d+)?(?:px|rem)\]/.test(code)) failures.push('UD-05 arbitrary 字号')
  if (/\bclass="[^"]*\[#[0-9a-fA-F]{3,8}\]/.test(code) || /class="[^"]*rgb\(/.test(code) || /class="[^"]*hsl\(/.test(code)) {
    failures.push('UD-06 class 内裸色值')
  }
  if (PALETTE.test(code)) failures.push('UD-06 Tailwind 调色板类')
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
    ['裸控件', '<template><button>x</button></template>', 'UD-01'],
    ['裸断点', '<div class="@min-[46rem]:w-4" />', 'UD-02'],
    ['卡题字号', '<CardTitle class="flex items-center text-base">x</CardTitle>', 'UD-03'],
    ['自拼 Spinner', '<Button><Spinner />x</Button>', 'UD-04'],
    ['任意字号', '<span class="text-[13px]">x</span>', 'UD-05'],
    ['调色板', '<span class="bg-red-500">x</span>', 'UD-06'],
  ]
  let failed = 0
  for (const [name, src, rule] of samples) {
    if (!checkFile('x.vue', src).some(f => f.startsWith(rule))) {
      console.error(`self-test FAIL: ${name} 未命中 ${rule}`)
      failed += 1
    }
  }
  if (failed) process.exit(1)
  console.log('ui_discipline self-test: PASS')
  process.exit(0)
}

const files = load()
const failures = []
let buttons = 0
for (const file of files) {
  buttons += (stripComments(file.raw).match(/<Button\b/g) ?? []).length
  for (const hit of checkFile(file.rel, file.raw)) failures.push(`${file.rel}: ${hit}`)
}
if (files.length < 150) failures.push(`自证失败:扫描文件 ${files.length} < 150`)
if (buttons < 100) failures.push(`自证失败:<Button> ${buttons} < 100`)
if (failures.length) {
  console.error(failures.join('\n'))
  console.error(`ui_discipline: ${failures.length} failure(s)`)
  process.exit(1)
}
console.log(`ui_discipline: PASS(${files.length} 文件 · ${buttons} 按钮 · UD-01…06)`)
