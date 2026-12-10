#!/usr/bin/env node
/**
 * theme_contract.mjs — UNHEXBIUM_V1 W3（第一百五十九次业主九令③）。
 *
 * 为什么存在：令牌体系早已单源（`index.css`），但**成对关系无人守** ——
 * 业务面出现过 `bg-muted` 配 `text-muted-foreground`（同调底字）、浮层反色散落
 * `bg-foreground text-background`、遮罩/滑杆裸 `bg-black`/`bg-white`、`bg-muted/30|40|50`
 * 三档手写。逐点手修 = 第二事实源，故本件把「底↔字成对 + 浮层专属令牌 + 裸色禁入」
 * 做成静态契约。
 *
 * 判据（任一命中 = 红，退出码 1）：
 *   TC-A 业务面禁同调底字：同一属性串内 `bg-muted`(不带透明度) 与 `text-muted-foreground`
 *        并存；`bg-accent` 与 `text-muted-foreground` 并存。
 *   TC-B 业务面禁反色面：`bg-foreground` / `text-background` —— 反色只准住浮层基元
 *        （`components/ui/tooltip`），业务面一律 `bg-tooltip` 族。
 *   TC-C 业务面禁裸色与手写透明度档：`bg-white|bg-black|text-white|text-black`、
 *        `bg-muted/<n>`、`bg-[#…]`；唯一例外 = 邮件预览 iframe 白底（本文件 ALLOW）。
 *   TC-D 令牌齐全：`index.css` 的 `:root` 与 `.dark` 双档都必须声明
 *        tooltip / tooltip-foreground / tooltip-muted / overlay / overlay-strong / slider-thumb，
 *        且 `@theme inline` 有对应 `--color-*` 映射（消费面才用得上工具类）。
 *
 * 扫描面 = `webui/src/pages/**` + `webui/src/components/{app,console,account,oauth}/**`
 * （基座 `components/ui/**` 是 vendored 官方件，不在判据面）。
 * 注释先剥（`<!-- -->`、`/* *\/`、`//` 行）—— 注释里讲旧形态是合法文档行为。
 * shortcut: TC-A 按**单个属性串**判同调底字（跨元素父子不判），升级时机 = 引入 SFC AST 扫描；
 *
 * 用法：node scripts/validation/theme_contract.mjs [repoRoot]
 * 负控：node --test scripts/validation/tests/theme_contract.test.mjs
 */
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'

const DEFAULT_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..')

const DIRS = ['webui/src/pages', 'webui/src/components/app', 'webui/src/components/console', 'webui/src/components/account', 'webui/src/components/layout', 'webui/src/components/oauth']

/** 唯一例外：邮件预览 iframe 必须白底（邮件内容自带配色，主题不参与）。 */
const ALLOW = new Map([
  ['webui/src/pages/console/MailTemplateEditPage.vue', ['bg-white']],
])

export function stripComments(src) {
  return src
    .replace(/<!--[\s\S]*?-->/g, '')
    .replace(/\/\*[\s\S]*?\*\//g, '')
    .split('\n')
    .map((l) => (/^\s*(\/\/|\*)/.test(l) ? '' : l))
    .join('\n')
}

const RULES = [
  ['TC-A 同调底字(bg-muted × text-muted-foreground)', /(?<![\w-])bg-muted(?![\w/-])[^"'`]*?(?<![\w-])text-muted-foreground(?![\w-])|(?<![\w-])text-muted-foreground(?![\w-])[^"'`]*?(?<![\w-])bg-muted(?![\w/-])/],
  ['TC-A 同调底字(bg-accent × text-muted-foreground)', /(?<![\w-])bg-accent(?![\w/-])[^"'`]*?(?<![\w-])text-muted-foreground(?![\w-])|(?<![\w-])text-muted-foreground(?![\w-])[^"'`]*?(?<![\w-])bg-accent(?![\w/-])/],
  ['TC-B 业务面反色面(bg-foreground)', /(?<![\w-])bg-foreground(?![\w/-])/],
  ['TC-B 业务面反色面(text-background)', /(?<![\w-])text-background(?![\w-])/],
  ['TC-C 裸色(bg/text white|black)', /(?<![\w-])(bg|text)-(white|black)(?![\w-])/],
  ['TC-C 手写透明度档(bg-muted/N)', /(?<![\w-])bg-muted\/\d+/],
  ['TC-C arbitrary 色值', /(?:bg|text|border)-\[#/],
]

/** 纯函数：files = [rel, src][] → {failures, scanned}。 */
export function checkTheme(files) {
  const failures = []
  let scanned = 0
  for (const [rel, raw] of files) {
    scanned++
    const src = stripComments(raw)
    const allow = new Set(ALLOW.get(rel) ?? [])
    for (const [rule, re] of RULES) {
      if (allow.has('bg-white') && rule.includes('裸色')) {
        // 例外文件只豁免 bg-white 单枚：其余裸色仍判。
        const scrubbed = src.replace(/(?<![\w-])bg-white(?![\w/-])/g, 'bg--allowed')
        if (re.test(scrubbed)) failures.push(`${rel}: ${rule}`)
        continue
      }
      if (re.test(src)) failures.push(`${rel}: ${rule}`)
    }
  }
  return { failures, scanned }
}

export function checkTokens(css) {
  const out = []
  const block = (re) => {
    const m = re.exec(css)
    if (!m) return ''
    const start = m.index + m[0].length
    const end = css.indexOf('}', start)
    return end < 0 ? css.slice(start) : css.slice(start, end)
  }
  const root = block(/^:root\s*\{/m)
  const dark = block(/^\.dark\s*\{/m)
  const theme = block(/@theme inline\s*\{/)
  const need = ['--tooltip:', '--tooltip-foreground:', '--tooltip-muted:', '--overlay:', '--overlay-strong:', '--slider-thumb:']
  for (const [name, body] of [[':root', root], ['.dark', dark]]) {
    if (!body) out.push(`TC-D ${name} 块缺失`)
    for (const t of need) if (!body.includes(t)) out.push(`TC-D ${name} 缺令牌 ${t}`)
  }
  for (const t of ['--color-tooltip:', '--color-tooltip-foreground:', '--color-tooltip-muted:', '--color-overlay:', '--color-overlay-strong:', '--color-slider-thumb:']) {
    if (!theme.includes(t)) out.push(`TC-D @theme inline 缺映射 ${t}`)
  }
  // 弱化档必须从主前景派生（值与对比度由 icon_contrast 复算；此处钉派生式防漂）。
  if (!/--tooltip-muted:\s*color-mix\(in oklab, var\(--tooltip-foreground\) \d+%, var\(--tooltip\)\)/.test(root)) {
    out.push('TC-D --tooltip-muted 非「主前景混底」派生式')
  }
  return out
}

function walk(abs, out = []) {
  if (!fs.existsSync(abs)) return out
  for (const e of fs.readdirSync(abs, { withFileTypes: true })) {
    const p = path.join(abs, e.name)
    if (e.isDirectory()) walk(p, out)
    else if (e.name.endsWith('.vue')) out.push(p)
  }
  return out
}

export function run(root = DEFAULT_ROOT) {
  const files = []
  for (const d of DIRS) {
    for (const abs of walk(path.join(root, d))) {
      files.push([path.relative(root, abs), fs.readFileSync(abs, 'utf8')])
    }
  }
  const { failures, scanned } = checkTheme(files)
  const cssPath = path.join(root, 'webui/src/assets/index.css')
  const tokenFails = fs.existsSync(cssPath) ? checkTokens(fs.readFileSync(cssPath, 'utf8')) : ['TC-D index.css 缺失']
  // 自证：扫描面必须真有文件（解析器空转 = 假绿）。
  const self = scanned < 40 ? [`自证失败：业务面 SFC 仅 ${scanned} 件(< 40 = 解析器空转)`] : []
  return [...self, ...failures, ...tokenFails]
}

const isMain = process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href
if (isMain) {
  const root = process.argv[2] ?? DEFAULT_ROOT
  const fails = run(root)
  if (fails.length) {
    for (const f of fails) console.error(`FAIL  ${f}`)
    process.exit(1)
  }
  console.log('PASS  TC-A/B/C 业务面底字成对与裸色零命中；TC-D 浮层/遮罩/滑杆令牌双档齐全')
}
