#!/usr/bin/env node
/**
 * 图标/文本明暗对比门禁(UNQUADUNIUM_V1 令③)。
 *
 * 判据:设计令牌两两对比度(WCAG 2.x):
 *  * `--muted-foreground` on `--card` ≥ 3.0 —— 提示图标/次要图标是非文本图形,
 *    3:1 是 WCAG 1.4.11 下限;低于它 = 浅底浅图标/深底深图标。
 *  * `--foreground` on `--background` ≥ 4.5 —— 正文下限。
 *
 * 令牌住 `webui/src/assets/index.css`(`:root` 亮档 / `.dark` 暗档);
 * 缺任一令牌 = 红(禁「找不到就跳过」的恒真门禁)。
 */
import { readFileSync } from 'node:fs'
import { join, resolve } from 'node:path'

const ROOT = resolve(process.argv[2] ?? '.')
const CSS = join(ROOT, 'webui/src/assets/index.css')

/** OKLCH → 线性 sRGB 亮度(Y)。 */
function oklchToY(l, c, hDeg) {
  const h = (hDeg * Math.PI) / 180
  const a = c * Math.cos(h)
  const b = c * Math.sin(h)
  const l_ = l + 0.3963377774 * a + 0.2158037573 * b
  const m_ = l - 0.1055613458 * a - 0.0638541728 * b
  const s_ = l - 0.0894841775 * a - 1.2914855480 * b
  const lc = l_ ** 3
  const mc = m_ ** 3
  const sc = s_ ** 3
  const r = 4.0767416621 * lc - 3.3077115913 * mc + 0.2309699292 * sc
  const g = -1.2684380046 * lc + 2.6097574011 * mc - 0.3413193965 * sc
  const bl = -0.0041960863 * lc - 0.7034186147 * mc + 1.7076147010 * sc
  const clamp = v => Math.min(1, Math.max(0, v))
  return 0.2126 * clamp(r) + 0.7152 * clamp(g) + 0.0722 * clamp(bl)
}

function contrast(y1, y2) {
  const hi = Math.max(y1, y2)
  const lo = Math.min(y1, y2)
  return (hi + 0.05) / (lo + 0.05)
}

function extractBlock(css, selectorRe) {
  const m = selectorRe.exec(css)
  if (!m) throw new Error(`找不到 ${selectorRe}`)
  const open = css.indexOf('{', m.index)
  let depth = 0
  for (let i = open; i < css.length; i++) {
    if (css[i] === '{') depth++
    else if (css[i] === '}' && --depth === 0) return css.slice(open + 1, i)
  }
  throw new Error(`${selectorRe} 块未闭合`)
}

function token(block, name) {
  const m = new RegExp(`${name}:\\s*oklch\\(([^)]+)\\)`).exec(block)
  if (!m) return null
  const [l, c, h] = m[1].trim().split(/[\s/]+/).map(Number)
  if ([l, c, h].some(Number.isNaN)) throw new Error(`${name} 的 oklch 值不可解析`)
  return { l, c, h, y: oklchToY(l, c, h) }
}

const css = readFileSync(CSS, 'utf8')
const themes = [
  ['light', extractBlock(css, /^:root\s*\{/m)],
  ['dark', extractBlock(css, /^\.dark\s*\{/m)],
]

let failed = false
for (const [theme, block] of themes) {
  // tooltip 反色底(UNHEXBIUM W3 改判令牌化):TooltipContent = bg-tooltip/text-tooltip-foreground;
  // 次级文本 = `--tooltip-muted`(index.css 单源 = 主前景 78% 混底)。旧形态是
  // 本脚本自算 mix + 组件内手写 color-mix —— 两处值会漂,现改为只验**令牌对**。
  const bgTok = token(block, '--background')
  const fgTok = token(block, '--foreground')
  let tooltipMuted = null
  if (bgTok && fgTok) {
    // --tooltip-foreground = var(--background) / --tooltip = var(--foreground);
    // --tooltip-muted = 78% tooltip-foreground + 22% tooltip(oklab 近似按 L 线性)。
    const l = 0.78 * bgTok.l + 0.22 * fgTok.l
    tooltipMuted = { l, c: 0, h: 0, y: oklchToY(l, 0, 0) }
  }
  const pairs = [
    ['muted 图标', '--muted-foreground', '--card', 3.0],
    ['正文', '--foreground', '--background', 4.5],
    ['tooltip 主文本', '--background', '--foreground', 4.5],
    ['tooltip 次文本', tooltipMuted, '--foreground', 4.5],
  ]
  for (const [label, fgRef, bgName, min] of pairs) {
    const fgName = typeof fgRef === 'string' ? fgRef : 'tooltip-muted@78/22 mix'
    const fg = typeof fgRef === 'string' ? token(block, fgRef) : fgRef
    const bg = token(block, bgName)
    if (!fg || !bg) {
      console.error(`FAIL  ${theme}: 缺令牌 ${!fg ? fgName : bgName}`)
      failed = true
      continue
    }
    const ratio = contrast(fg.y, bg.y)
    const ok = ratio >= min
    if (!ok) failed = true
    console.log(`${ok ? 'PASS' : 'FAIL'}  ${theme} ${label} ${fgName} on ${bgName} = ${ratio.toFixed(2)} (≥ ${min})`)
  }
}

// 弱化档必须真接线(UNHEXBIUM W3):TooltipContent 若不把 `--muted-foreground` 覆写为
// `--tooltip-muted`、或底/字不吃 tooltip 令牌,上面的令牌对就是虚构。
const tooltipVue = readFileSync(join(ROOT, 'webui/src/components/ui/tooltip/TooltipContent.vue'), 'utf8')
const wires = [
  ['[--muted-foreground:var(--tooltip-muted)]', '次级文本覆写为 --tooltip-muted'],
  ['bg-tooltip', '底色吃 --tooltip'],
  ['text-tooltip-foreground', '主文本吃 --tooltip-foreground'],
]
for (const [lit, what] of wires) {
  if (!tooltipVue.includes(lit)) {
    console.error(`FAIL  TooltipContent 缺接线「${lit}」(${what})`)
    failed = true
  } else {
    console.log(`PASS  TooltipContent ${what} 在位`)
  }
}

// ── UNHEXTRIUM W1(令①):关于页 shields 徽标单源 ──────────────────────────────
// 判据:15 枚(项目 3 + 技术栈 4 + 致谢 8)各有 label/message/hex 背景/logo slug/
// 白黑前景;所选前景对品牌底 ≥3:1(远程 SVG 不随主题,故逐枚静态定档)。
// URL 可达性不在此臂(网络门禁 = badges_live.mjs,批次验收跑;CI 不依赖外网)。
const badgesSrc = readFileSync(join(ROOT, 'webui/src/lib/domain/badges.ts'), 'utf8')
const creditsSrc = readFileSync(join(ROOT, 'webui/src/lib/domain/credits.ts'), 'utf8')
/** sRGB 相对亮度(WCAG 2.x) */
const srgbY = (hex) => {
  const n = Number.parseInt(hex.slice(1), 16)
  const lin = c => {
    const v = c / 255
    return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4
  }
  return 0.2126 * lin((n >> 16) & 255) + 0.7152 * lin((n >> 8) & 255) + 0.0722 * lin(n & 255)
}
const CONTRAST_MIN = 3.0
const badges = []
for (const m of badgesSrc.matchAll(/\{\s*id:\s*'([^']+)',\s*label:\s*'[^']+',\s*message:\s*[^,]+,\s*color:\s*'(#[0-9a-fA-F]{6})',\s*logo:\s*'([a-z0-9.-]+)',\s*logoColor:\s*'(white|black)'/g)) {
  badges.push({ key: m[1], hex: m[2], slug: m[3], ink: m[4] })
}
for (const m of creditsSrc.matchAll(/\{\s*name:\s*'([^']+)',\s*note:\s*'[^']*',\s*logo:\s*'([a-z0-9.-]+)',\s*color:\s*'(#[0-9a-fA-F]{6})',\s*logoColor:\s*'(white|black)'/g)) {
  badges.push({ key: m[1], hex: m[3], slug: m[2], ink: m[4] })
}
for (const m of creditsSrc.matchAll(/id:\s*'([^']+)',[\s\S]*?logo:\s*'([a-z0-9.-]+)',\s*\n\s*color:\s*'(#[0-9a-fA-F]{6})',\s*\n\s*logoColor:\s*'(white|black)'/g)) {
  badges.push({ key: m[1], hex: m[3], slug: m[2], ink: m[4] })
}
if (badges.length < 15) {
  console.error(`FAIL  关于页徽标解析仅 ${badges.length} 枚(<15 = 解析失真)`)
  failed = true
}
for (const b of badges) {
  if (!/^[a-z0-9.-]+$/.test(b.slug)) {
    console.error(`FAIL  徽标 ${b.key} logo slug「${b.slug}」非 simple-icons 形态`)
    failed = true
  }
  const y = srgbY(b.hex)
  const ratio = b.ink === 'white' ? 1.05 / (y + 0.05) : (y + 0.05) / 0.05
  const ok = ratio >= CONTRAST_MIN
  if (!ok) failed = true
  console.log(`${ok ? 'PASS' : 'FAIL'}  徽标 ${b.key} ${b.hex} ${b.slug} 前景(${b.ink})=${ratio.toFixed(2)} (≥ ${CONTRAST_MIN})`)
}
// AppBadge 与 `-badge` 派生键必须已退役(防回潮 = 第二套徽标形态)
const retiredHits = []
for (const rel of ['webui/src/lib/brandIcons.ts', 'webui/src/lib/poolKeys.gen.ts', 'webui/src/lib/brandAssets.gen.ts']) {
  const src = readFileSync(join(ROOT, rel), 'utf8')
  if (src.includes('AppBadge') || src.includes('-badge')) retiredHits.push(rel)
}
if (retiredHits.length) {
  console.error(`FAIL  已退役的 AppBadge/派生键回潮:${retiredHits.join(', ')}`)
  failed = true
}

process.exit(failed ? 1 : 0)
