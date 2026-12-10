#!/usr/bin/env node
//! webui_sprite.mjs — 品牌素材产线(XENON_V1 D7,第四十次业主后令④)。
//!
//! 范式(YTTRIUM_V1 D4.3/V238 不变):「除站点图标外全站品牌图标 = **内联 SVG**」
//! (`<use href="#{key}">` 引用构建期合成的 sprite),禁 `<img>`/远程 URL。
//!
//! 产物(均入仓提交;`--check` 为门禁):
//!  * `webui/public/brand-sprite.svg` —— 逐枚 `<symbol id="{key}">`,键 = 池基名,
//!    **color 档优先**(`{k}-color.svg` 存在则用其内容,否则 `{k}.svg` 单色
//!    `currentColor`)。消费 = 全站 `BrandIcon`/`ModelIcon`/`DriverIcon`。
//!  * `webui/src/lib/poolKeys.gen.ts` —— 键 → 档位(color|mono)登记;未命中判定 =
//!    键不在本表(零网络探测、零 DOM 测量)。
//!  * `webui/src/lib/brandAssets.gen.ts` —— **品牌素材池**(V254/V255;NEODYMIUM N-01 正名,跨域中立名 brand):键 →
//!    { icon, text, textCn, brand, color, title, url, category, lineColors }。
//!  * `webui/src/assets/vendor-variants.gen.svg` —— **变体全量轨**(XENON_V1 D7.3):
//!    `t:{k}` 字标 / `b:{k}` 徽记 / `c:{k}` 中文横标,**全池一枚不漏**(业主令④
//!    「全面拉取并利用全部素材」)。仅图鉴页经 `?raw` 懒载 ⇒ 首帧文档预算不破。
//!
//! XENON_V1 D7 修的三处产线缺陷(在册):
//!  1. **off-by-one**:`-brand.svg` 后缀长 10,旧代码按 11 剥离 ⇒
//!     17/18 徽记键错、`b:` 轨恒空。现改为**长度派生**(`stemOf`),字面量数字禁入。
//!  2. **`-text-cn` 全量失效**:旧 `endsWith('-text.svg')` 分支对 `-text-cn.svg` 恒假
//!     ⇒ 10 枚中文横标从未进产物。现独立成 `textCn` 轨(`c:` 命名空间)。
//!  3. **`--check` 只验确定性不验正确性**:语义错(如 off-by-one)可静默通过。现增
//!     §`--check` 语义自证三条(键 ⊆ 池、symbol 主干 ∈ POOL_KEYS、存在位 ⇔ symbol)。
//!
//! 用法:`node scripts/webui_sprite.mjs`(重产)/ `--check`(门禁)。
//! 依赖解析锚 = webui/package.json;颜色/元数据源 = React 包 `es/<Brand>/`(同批钉版)。

import { readdirSync, readFileSync, writeFileSync, existsSync } from 'node:fs'
import { join, dirname } from 'node:path'
import { fileURLToPath } from 'node:url'
import { createHash } from 'node:crypto'

const root = join(dirname(fileURLToPath(import.meta.url)), '..')
const poolDir = join(root, 'webui', 'src', 'assets', 'lobe')
const spritePath = join(root, 'webui', 'public', 'brand-sprite.svg')
const genPath = join(root, 'webui', 'src', 'lib', 'poolKeys.gen.ts')
const gen2Path = join(root, 'webui', 'src', 'lib', 'brandAssets.gen.ts')
const variantSpritePath = join(root, 'webui', 'src', 'assets', 'vendor-variants.gen.svg')
const reactBase = join(root, '.local', 'lobe-react')
/** WO-123 令⑪:品牌图标通道(dashboard-icons)—— 非 AI 生态品牌(github/gitlab/
 * linux.do/qq/telegram/google 等)一律走业主钦定的 dashboard-icons 源,lobe 池
 * 仅限 AI 生态位;独立目录 + lock 台账(纪律见 dashboard-icons/NOTICE.md)。
 * 旧 PROTACTINIUM oauth-brands 通道随本令整体退役(gitlab 并入本通道)。 */
const oauthBrandsDir = join(root, 'webui', 'src', 'assets', 'dashboard-icons')

const lock = JSON.parse(readFileSync(join(poolDir, 'lock.json'), 'utf8'))
const poolFiles = Object.keys(lock.files)
/** 第一方 OAuth 品牌锁(缺目录 = 空集;键 = 文件基名,= OAuth 平台 id)。 */
const oauthLock = existsSync(join(oauthBrandsDir, 'lock.json'))
  ? JSON.parse(readFileSync(join(oauthBrandsDir, 'lock.json'), 'utf8'))
  : { files: {}, meta: {} }
const oauthFiles = Object.keys(oauthLock.files)
/** dashboard 通道键集 = oauth 键中 lobe 池没有的。UNTRISEPTIUM_V1 令⑥(135 次
 * 业主令,2026-11-19):非 AI 生态品牌(github/google/apple/googlecloud 等)迁出
 * lobe 池、素材归 dashboard-icons 通道(lobe_assets.mjs EXCLUDED_STEMS 执法);
 * 本判定保证这些键的 sprite 取材恒走 dashboard 目录 —— 即使将来 lobe 排除清单
 * 漏更,同名键也不会被 lobe 素材二义顶替。 */
const dashOwnedKeys = new Set(
  oauthFiles.filter((f) => f.endsWith('.svg')).map((f) => f.slice(0, -'.svg'.length))
    .filter((k) => !plainStems().has(k)),
)

/** 键空间 = `{k}.svg` 与 `{k}-color.svg` 两形;其余变体不产键(V238 逐字同形)。 */
const VARIANT_SUFFIX = /-(text|color|brand|text-cn)$/

/**
 * 素材彩色判定(WO-141 令②):fill/stroke/stop-color(属性与 style 内联)出现
 * ≥2 种色,或仅 1 色且非中性 ⇒ 彩色素材。中性集 = 黑/白/GitHub 官方墨
 * (#1b1f23)/GitHub 灰 (#24292f) —— 这些是品牌本来的单色设计,升 color 档
 * 反而破坏夜间的 currentColor 自适应(133次令⑥ 已修的暗档可见性)。
 */
const NEUTRAL_HEX = new Set(['#000', '#000000', '#fff', '#ffffff', '#1b1f23', '#24292f'])
function isColorful(raw) {
  const hexes = new Set([
    ...[...raw.matchAll(/(?:fill|stroke|stop-color)="(#[0-9a-fA-F]{3,8})"/g)].map(m => m[1].toLowerCase()),
    ...[...raw.matchAll(/(?:fill|stroke|stop-color):\s*(#[0-9a-fA-F]{3,8})/g)].map(m => m[1].toLowerCase()),
  ])
  if (hexes.size === 0) return false
  if (hexes.size >= 2) return true
  return !NEUTRAL_HEX.has([...hexes][0])
}
function plainStems() {
  const set = new Set()
  for (const f of poolFiles) if (f.endsWith('.svg')) set.add(f.slice(0, -'.svg'.length))
  return set
}

/** 后缀剥除 = **长度派生**(XENON D7.1:手数字面量正是 off-by-one 的成因)。 */
const stemOf = (file, suffix) => file.slice(0, -suffix.length)

function buildTable() {
  const plain = new Set()
  const color = new Set()
  const stems = plainStems()
  for (const f of poolFiles) {
    if (!f.endsWith('.svg')) continue
    if (f.endsWith('-color.svg')) {
      const stem = stemOf(f, '-color.svg')
      // 变体档的品牌色形(-brand-color / -text-cn-color)不产 color 键,
      // 除非剥变体后的主干不在池内(主干独占键不受影响)。
      const m2 = VARIANT_SUFFIX.exec(stem)
      if (!m2 || !stems.has(stem.replace(VARIANT_SUFFIX, ''))) color.add(stem)
    } else {
      const stem = stemOf(f, '.svg')
      // 变体档(-text 横向字标 / -brand 徽记 / -text-cn)不产键:键空间与旧解析器
      // 逐字同形(候选只有 {k} 与 {k}-color 两形)。判据 = 剥变体后的品牌主干
      // **自身也是池内键**(ai21-brand 全族 + 裸名 ai21.svg 同池 ⇒ ai21-brand
      // 是 ai21 的图文变体;主干独占的键不受影响)。
      const m2 = VARIANT_SUFFIX.exec(stem)
      if (!m2) plain.add(stem)
      else if (!stems.has(stem.replace(VARIANT_SUFFIX, ''))) plain.add(stem)
    }
  }
  const keys = []
  for (const k of color) keys.push([k, 'color'])
  for (const k of plain) if (!color.has(k)) keys.push([k, 'mono'])
  // 第一方 OAuth/通用品牌键(dashboard-icons 通道;与 lobe 键空间冲突即红 ——
  // 命名空间不可合并)。WO-141 令②改判:档位随**素材实际色彩**判定 —— 体内含
  // 非中性固定色(品牌彩)的键登记 color 档(取材即本文件,不剥色不补
  // currentColor);真单色键(apple/github 等)仍 mono(currentColor 随主题)。
  // 旧「一律 mono」把 google/gitlab/telegram/qq 等天生彩色素材强制黑白,
  // 正是业主令②点名的病灶。
  for (const f of oauthFiles) {
    if (!f.endsWith('.svg')) continue
    const k = f.slice(0, -'.svg'.length)
    // 仅登记 dashboard 通道键(lobe 池同名键已按 UNTRISEPTIUM 令⑥迁出;见 dashOwnedKeys)
    if (!dashOwnedKeys.has(k)) continue
    const variant = isColorful(readFileSync(join(oauthBrandsDir, f), 'utf8')) ? 'color' : 'mono'
    keys.push([k, variant])
  }
  keys.sort((a, b) => a[0].localeCompare(b[0]))
  return keys
}

function svgInner(name) {
  // 第一方 OAuth 品牌文件优先(仅 dashboard **独占**键;同名键归 lobe 池,见 dashOwnedKeys)
  const dir = name.endsWith('.svg') && dashOwnedKeys.has(name.slice(0, -'.svg'.length)) ? oauthBrandsDir : poolDir
  const raw = readFileSync(join(dir, name), 'utf8')
  const root = /<svg\b[^>]*>/.exec(raw)?.[0] ?? ''
  const inner = raw.replace(/^[\s\S]*?<svg[^>]*>/, '').replace(/<\/svg>\s*$/, '')
  const vb = /viewBox="([^"]+)"/.exec(raw)?.[1] ?? '0 0 24 24'
  // PROMETHIUM_V1 D10(业主第五十五次令⑰):mono 素材的 `fill="currentColor"` 住在
  // **根标签**上,旧 svgInner 整体剥根 ⇒ 115 枚 mono 符号零 fill 回落 SVG 缺省黑,
  // 夜间模式纯黑不可见(业主点名「单色默认显示黑色」)。修 = 根上的 fill 属性
  // **提升到 <symbol>**(color 档素材根上无 fill,提升为无操作;symbol 属性
  // 可被 <use> 继承,currentColor 随消费端文字色 = 主题着色恢复)。
  const rootFill = /\bfill="([^"]*)"/.exec(root)?.[1]
  return { inner, vb, rootFill }
}

/**
 * mono 素材的**体内**固定色剥离(UNQUADUNIUM_V1 令③)。
 *
 * 根 `fill` 提升到 `<symbol>` 只解决「根无 fill」;github 这类素材把
 * `style="...;fill:#1b1f23"` 写在 `<path>` 上 ⇒ 体内固定色**盖过** symbol 的
 * currentColor,夜间模式近黑不可见(业主点名的 GitHub 图标即此形)。
 * color 档不调用本函数(品牌色保真);`fill="none"` 保留(几何语义)。
 */
function stripMonoFixedFill(inner) {
  return inner
    .replace(/\sstyle="([^"]*)"/g, (_, css) => {
      const kept = css
        .split(';')
        .filter(decl => !/^\s*fill\s*:/i.test(decl))
        .join(';')
        .trim()
      return kept ? ` style="${kept}"` : ''
    })
    .replace(/\sfill="(?!none")[^"]*"/gi, '')
}

function buildSprite(keys) {
  const parts = [
    '<?xml version="1.0" encoding="UTF-8"?>',
    '<!-- 产物:scripts/webui_sprite.mjs 由 lobe 全量池合成(勿手改;门禁 --check)。',
    '   键 = 池基名;color 档优先。消费 = <use href="#{key}">(V238 内联;同文档引用)。',
    '   YTTERBIUM_V1 D1(业主令①):图标**彩色优先**—— 上游有彩色素材(color 档)的键',
    '   直引主干保品牌色;仅单色键(mono 档)走 currentColor 随主题。旧 THULIUM_V1 D9',
    '   的 `#{k}-mono` 平行符号(黑白化专用)随令① 改判退役。',
    '   变体域(t: 字标 / b: 徽记 / c: 中文横标)走 assets/vendor-variants.gen.svg。 -->',
    // ⚠ 外链 sprite 的根上禁任何尺寸/隐藏样式(display:none 与 width/height=0
    // 都会把被引用文档视口压没 —— 首产两轮实测:<use> 恒 0 几何)。标准形态 =
    // 根 svg 裸属性(无 width/height/style),sprite 本身不参与渲染文档布局,
    // `<symbol>` 由消费端 `<use>` 的盒尺寸实例化。
    '<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink">',
  ]
  for (const [k, variant] of keys) {
    // dashboard 独占键素材即本文件;lobe 键 color 档取 -color.svg、mono 档取主干。
    // 档位语义一致:color = 品牌彩保真,mono = currentColor。
    // UNPENTENNIUM D2:`{k}-badge` 派生键的源 = 同品牌 dashboard 素材(走 mono
    // 管线;见 collectKeys 伴生注释)。
    const badgeBase = k.endsWith('-badge') ? k.slice(0, -'-badge'.length) : null
    const name = badgeBase && dashOwnedKeys.has(badgeBase)
      ? `${badgeBase}.svg`
      : dashOwnedKeys.has(k)
        ? `${k}.svg`
        : variant === 'color' ? `${k}-color.svg` : `${k}.svg`
    const { inner, vb, rootFill } = svgInner(name)
    // UNTRIPENTIUM_V1(133次令⑥):mono 素材根上**无 fill** 时补种 `currentColor`
    // —— dashboard-icons 家族的 github/gitlab 根与路径均无 fill ⇒ SVG 缺省黑,
    // 夜间模式黑上黑不可见(业主点名);补种在 <symbol> 上,<use> 继承消费端文字色
    // = 日/夜自适应。素材本体禁改(NOTICE.md),只能产线补种。color 档不补
    // (品牌色素材保真,YTTERBIUM D1 彩色优先;其显色路径自带 fill 不受影响)。
    const fillAttr = rootFill !== undefined
      ? ` fill="${rootFill}"`
      : (variant === 'mono' ? ' fill="currentColor"' : '')
    // mono:体内固定 fill 必须剥离(currentColor 才能穿透);color:原样保真
    const body = variant === 'mono' ? stripMonoFixedFill(inner) : inner
    parts.push(`<symbol id="${k}" viewBox="${vb}"${fillAttr}>${body}</symbol>`)
    // YTTERBIUM_V1 D1(业主令①):**禁再增发 `#{k}-mono` 平行符号** —— 旧形态
    // (THULIUM_V1 D9 令⑥「徽标统一黑白」)已改判:本身有彩色素材的键回潮引主干。
    // plain 伴生素材仍留池(其存在性是 `-color.svg` 判据的一部分),但不进 sprite。
  }
  parts.push('</svg>', '')
  return parts.join('\n')
}

/**
 * 变体存在性表(XENON_V1 D7.1/D7.2):字标(`-text`)/ 中文横标(`-text-cn`)/
 * 徽记(`-brand`)三轨。键 = 池基名(变体主干必须在池内 —— 主干独占的变体文件
 * 是它自己的键,不是别人的变体)。后缀剥除一律长度派生。
 */
function buildVariants() {
  const text = new Set()
  const textCn = new Set()
  const brand = new Set()
  const stems = plainStems()
  for (const f of poolFiles) {
    if (!f.endsWith('.svg')) continue
    if (f.endsWith('-text-cn.svg')) {
      const stem = stemOf(f, '-text-cn.svg')
      if (stems.has(stem)) textCn.add(stem)
    } else if (f.endsWith('-text.svg')) {
      const stem = stemOf(f, '-text.svg')
      if (stems.has(stem)) text.add(stem)
    } else if (f.endsWith('-brand.svg')) {
      const stem = stemOf(f, '-brand.svg')
      if (stems.has(stem)) brand.add(stem)
    }
  }
  return { text, textCn, brand }
}

/** 变体命名空间(V261):`t:` 字标 / `b:` 徽记 / `c:` 中文横标。 */
const VARIANT_NS = { text: 't', brand: 'b', textCn: 'c' }
const VARIANT_FILE = { text: '-text.svg', brand: '-brand.svg', textCn: '-text-cn.svg' }

/**
 * 变体全量 sprite(XENON_V1 D7.3):池内**每一枚**字标/徽记/中文横标都产 symbol,
 * 一枚不漏(业主令④「全面拉取并利用全部素材」;旧 48 枚取材轨已整体退役)。
 * 仅图鉴页经 `?raw` 懒载 ⇒ 首帧文档(TH-12 预算)不受影响。
 * 根零几何收口 = 内联进文档时不成参与布局的替换元素(V242 同律)。
 */
function buildVariantSprite(keys, variants) {
  const keySet = new Set(keys.map(([k]) => k))
  const chosen = []
  const parts = [
    '<!-- 产物:scripts/webui_sprite.mjs 变体全量轨(勿手改;--check 门禁)。',
    '   t:{key} 字标 · b:{key} 徽记 · c:{key} 中文横标;键集 = 池全量(零取材裁量)。',
    '   消费 = 模型厂商图鉴页经 ?raw 懒载(路由级 chunk,首帧零成本)。 -->',
    '<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" aria-hidden="true" style="position:absolute;width:0;height:0;overflow:hidden">',
  ]
  for (const kind of ['text', 'brand', 'textCn']) {
    const set = variants[kind]
    for (const k of [...set].sort((a, b) => a.localeCompare(b))) {
      if (!keySet.has(k)) continue
      const file = `${k}${VARIANT_FILE[kind]}`
      if (!poolFiles.includes(file)) continue
      const { inner, vb, rootFill } = svgInner(file)
      const id = `${VARIANT_NS[kind]}:${k}`
      // ERBIUM_V1 D7(第六十六次业主令④;与图标轨 PROMETHIUM_V1 D10 同律):
      // mono 素材的根 fill(`fill="currentColor"`)剥根后必须提升到 <symbol>,
      // 否则变体轨(字标/徽记/中文横标)回落 SVG 缺省黑 = 暗档纯色徽标不可见
      // (icon 轨已修、变体轨迟修 = X-3)。color 档素材根上无 fill 或带品牌色,
      // 提升为无操作或原样保留 —— 两种都严格优于「剥根丢 fill」。
      const fillAttr = rootFill !== undefined ? ` fill="${rootFill}"` : ''
      parts.push(`<symbol id="${id}" viewBox="${vb}"${fillAttr}>${inner}</symbol>`)
      chosen.push(id)
    }
  }
  parts.push('</svg>', '')
  return { sprite: parts.join('\n'), chosen }
}

function buildGen(keys) {
  const rows = keys.map(([k, v]) => `  '${k}': '${v}',`).join('\n')
  return `/**
 * 产物:scripts/webui_sprite.mjs 由 lobe 全量池合成(勿手改;门禁 --check)。
 * 键 → 档位(color = 品牌色档,mono = 单色 currentColor 档);未命中判定 =
 * 键不在本表(YTTRIUM_V1 D4.3/V238:零网络探测、零 DOM 测量)。
 */
export const POOL_KEYS: Record<string, 'color' | 'mono'> = {
${rows}
}

export const POOL_SIZE = ${keys.length}
`
}

/** 3 位缩写归一成 6 位(#03F → #0033FF;lib/color.ts::toHex6 同律)。 */
function toHex6(raw) {
  const up = raw.toUpperCase()
  return up.length === 4 ? '#' + [...up.slice(1)].map((c) => c + c).join('') : up
}

function reactVersion() {
  try {
    return readdirSync(reactBase)
      .find((d) => d.startsWith('icons-react-'))?.replace('icons-react-', '') ?? 'none'
  } catch { return 'none' }
}

function esDir() {
  const base = reactVersion()
  if (base === 'none') return null
  const dir = join(reactBase, `icons-react-${base}`, 'es')
  return existsSync(dir) ? dir : null
}

/**
 * 品牌色提取(D4.2/V246):React 包 `es/<Dir>/style.js` 的 `COLOR_PRIMARY`。
 * 无效色(`#000`/`#FFFFFF` 两档 = mono 标志,上柱不可辨)= null。
 */
function extractColors() {
  const colors = new Map()
  const dir = esDir()
  if (!dir) {
    console.error('[sprite] WARN React package not found under .local/lobe-react ⇒ brandAssets colour track is empty')
    return colors
  }
  for (const d of readdirSync(dir)) {
    let txt
    // UNTRIHEXIUM_V1 令⑫:v6 style 产物 = style.mjs(js 优先兼容 5.x)
    try { txt = readFileSync(join(dir, d, 'style.js'), 'utf8') } catch { try { txt = readFileSync(join(dir, d, 'style.mjs'), 'utf8') } catch { continue } }
    const m = /COLOR_PRIMARY = ["']([^"']+)["']/.exec(txt)
    if (!m) continue
    const norm = toHex6(m[1])
    colors.set(d.toLowerCase(), norm === '#000000' || norm === '#FFFFFF' ? null : norm)
  }
  return colors
}

/**
 * 逐线色提取(XENON D7.2/F-14):同 `style.js` 的 `COLOR_<LINE>`(如 `COLOR_GPT_3`)。
 * 与 `COLOR_PRIMARY` 分义:前者是**型号线**色(GPT-3/4/5、o1、OSS…),后者是品牌主色。
 *  * 值只做 6 位归一(色板展示位,不做 mono 无效色剔除 —— 那是上柱语义,V246 只管主色);
 *  * **只收纯色**:上游部分 `COLOR_*` 值是渐变表达式(`LINEAR-GRADIENT(...)`)——
 *    渐变属另一素材类(本站呈现层只画纯色块),不入表 = 在册裁定,禁静默转义。
 */
function extractLineColors() {
  const out = new Map()
  const dir = esDir()
  if (!dir) return out
  for (const d of readdirSync(dir)) {
    let txt
    // UNTRIHEXIUM_V1 令⑫:v6 style 产物 = style.mjs(js 优先兼容 5.x)
    try { txt = readFileSync(join(dir, d, 'style.js'), 'utf8') } catch { try { txt = readFileSync(join(dir, d, 'style.mjs'), 'utf8') } catch { continue } }
    const map = {}
    for (const m of txt.matchAll(/^(?:export var|const) COLOR_([A-Z0-9_]+) = ["']([^"']+)["'];/gm)) {
      if (m[1] === 'PRIMARY') continue
      if (!/^#([0-9a-fA-F]{3}|[0-9a-fA-F]{6})$/.test(m[2])) continue
      const key = m[1].toLowerCase().replace(/_/g, '')
      map[key] = toHex6(m[2])
    }
    if (Object.keys(map).length) out.set(d.toLowerCase(), map)
  }
  return out
}

/**
 * 元数据提取(XENON D7.2/F-15):`es/<Dir>/index.mdx` frontmatter 的
 * `title` / `description`(官网 URL)/ `category`(闭集 Provider|Model|Application)。
 * 未登记的 category 值**原样入表 + 构建期告警**(禁静默丢弃 —— 池升级即暴露)。
 */
const KNOWN_CATEGORIES = new Set(['Provider', 'Model', 'Application'])
function extractMeta() {
  const out = new Map()
  const dir = esDir()
  if (!dir) return out
  // UNTRIHEXIUM_V1 令⑫:@lobehub/icons v6 起 index.mdx(frontmatter)退役,
  // 元数据唯一载体 = `es/toc2.mjs`(JSON 数组:id/fullTitle/desc/docsUrl/group);
  // group 闭集 provider|model|application ⇒ 归一为旧词表 Provider|Model|Application
  // (KNOWN_CATEGORIES 校验面不变;5.x 形态保留为兼容回退)。
  for (const cand of [join(dirname(dir), 'toc2.mjs'), join(dir, 'toc2.mjs')]) {
    try {
      const raw = readFileSync(cand, 'utf8')
      const i = raw.indexOf('[')
      const j = raw.lastIndexOf(']')
      const arr = JSON.parse(raw.slice(i, j + 1))
      for (const e of arr) {
        const group = String(e.group ?? '')
        const cat = group.charAt(0).toUpperCase() + group.slice(1).toLowerCase()
        if (cat && !KNOWN_CATEGORIES.has(cat)) {
          console.error(`[sprite] WARN 未登记的 category「${cat}」(${e.id})—— 原样入表,请核对上游口径`)
        }
        out.set(String(e.id).toLowerCase(), {
          title: e.fullTitle ?? null,
          url: e.desc ?? null,
          category: cat || null,
        })
      }
      return out
    } catch { /* 试下一形态 */ }
  }
  // 5.x 回退:index.mdx frontmatter(旧形态,锁旧版时仍可用)
  for (const d of readdirSync(dir)) {
    let txt
    try { txt = readFileSync(join(dir, d, 'index.mdx'), 'utf8') } catch { continue }
    const fm = /^---\r?\n([\s\S]*?)\r?\n---/.exec(txt)?.[1]
    if (!fm) continue
    const title = /^title:\s*(.+?)\s*$/m.exec(fm)?.[1] ?? null
    const url = /^description:\s*(.+?)\s*$/m.exec(fm)?.[1] ?? null
    const category = /^category:\s*(.+?)\s*$/m.exec(fm)?.[1] ?? null
    if (category && !KNOWN_CATEGORIES.has(category)) {
      console.error(`[sprite] WARN 未登记的 category「${category}」(${d})—— 原样入表,请核对上游口径`)
    }
    out.set(d.toLowerCase(), { title, url, category })
  }
  // 第一方 OAuth 品牌元数据(lock.meta;title/url/category 三轨同形)
  for (const [k, m] of Object.entries(oauthLock.meta ?? {})) {
    out.set(k, { title: m.title ?? null, url: m.url ?? null, category: m.category ?? null })
  }
  return out
}

/**
 * 素材目录 gen 表(V254/V255):键 → 四素材轨 + 四元数据轨。唯一消费面 =
 * `lib/brandIcons.ts` · `lib/brandAssets.ts`(色轨消费入口,N-02)· `lib/ecosystemCatalog.ts`(生态图鉴投影,N-04 → SILICON D6a 正名)。
 */
function buildGen2(keys, variants, colors, meta, lineColors) {
  // UNTRIENNIUM_V1 令⑦⑧:素材通道标记(lobe = AI 生态池;dashboard = 通用品牌池
  // dashboard-icons)。生态图鉴仅投影 lobe 通道(令⑦);通用功能(第三方平台/群组)
  // 禁用 lobe 池(令⑧)—— 守卫测试按本标记判池。UNTRISEPTIUM_V1 令⑥:非 AI 品牌
  // (github/google/apple/googlecloud)已迁出 lobe 池 ⇒ channel 恒 = dashboard。
  const dashStems = new Set(oauthFiles.map((f) => f.replace(/\.svg$/, '').replace(/-(text|color|brand|text-cn)$/, '')))
  const lobeStems = new Set(poolFiles.filter((f) => f.endsWith('.svg')).map((f) => f.slice(0, -'.svg'.length)))
  const rows = keys.map(([k]) => {
    const color = colors.get(k) ?? null
    const m = meta.get(k) ?? { title: null, url: null, category: null }
    const lines = lineColors.get(k)
    const lineStr = lines
      ? `{ ${Object.entries(lines).map(([kk, vv]) => `${kk}: '${vv}'`).join(', ')} }`
      : 'null'
    const channel = dashStems.has(k) && !lobeStems.has(k) ? 'dashboard' : 'lobe'
    return `  '${k}': { icon: ${JSON.stringify(k)}, channel: '${channel}', text: ${variants.text.has(k)}, textCn: ${variants.textCn.has(k)}, brand: ${variants.brand.has(k)}, color: ${color === null ? 'null' : `'${color}'`}, title: ${m.title === null ? 'null' : JSON.stringify(m.title)}, url: ${m.url === null ? 'null' : JSON.stringify(m.url)}, category: ${m.category === null ? 'null' : JSON.stringify(m.category)}, lineColors: ${lineStr} },`
  }).join('\n')
  return `/**
 * 产物:scripts/webui_sprite.mjs 由 lobe 池(lock.json)+ React 包(style.js/index.mdx)
 * 合成(勿手改;门禁 --check)。XENON_V1 D7/V254-V255 + NEODYMIUM_V1 N-01 正名:跨域品牌素材池唯一住址(lobe 340 键 ⊃ 模型厂商/渠道厂商/客户端三域,取中立名 brand,禁「vendor」一词承载两域)——
 *  * 素材轨:icon(图标键,档位见 poolKeys.gen.ts)/ text(字标)/ textCn(中文横标)/
 *    brand(徽记)/ color(品牌主色,colorPrimary;null = 无效色 #000/#FFFFFF 或未收录,V246);
 *  * 元数据轨:title(权威名)/ url(官网)/ category(Provider|Model|Application)/
 *    lineColors(型号线色,如 gpt3/gpt4;无则 null)。
 * 变体 symbol 命名空间:t:{key} 字标 / b:{key} 徽记 / c:{key} 中文横标,
 * 全量在 \`webui/src/assets/vendor-variants.gen.svg\`(图鉴页懒载)。
 * 消费面白名单(TH-03 扩;G-01 收口):lib/brandIcons.ts · lib/brandAssets.ts ·
 * lib/ecosystemCatalog.ts · components/app/EcosystemMarquee.vue(第四消费方:
 * 流动墙 = 全池装饰面,在册增补,V254 禁双轨并存)。
 * 来源:@lobehub/icons-static-svg@${lock.version} + @lobehub/icons@${reactVersion()}(MIT)。
 */
export interface BrandAsset {
  /** 图标键(= 本行键;含在位即渲染由 poolKeys 档位裁定) */
  icon: string
  /** UNTRIENNIUM_V1 令⑦⑧:素材通道(lobe = AI 生态池;dashboard = 通用品牌池 dashboard-icons 独占键)。生态图鉴仅投影 lobe;通用功能禁 lobe 池。 */
  channel: 'lobe' | 'dashboard'
  /** 字标变体(-text)在池 */
  text: boolean
  /** 中文横标变体(-text-cn)在池 */
  textCn: boolean
  /** 徽记变体(-brand)在池 */
  brand: boolean
  /** 品牌主色(#RRGGBB);null = 无效色或未收录(V246:禁 #000/#FFFFFF 上柱) */
  color: string | null
  /** 权威展示名(上游 mdx title);缺 = null */
  title: string | null
  /** 官网(mdx description);缺 = null */
  url: string | null
  /** 上游分类闭集 Provider|Model|Application;缺 = null */
  category: string | null
  /** 型号线色(COLOR_<LINE> 提取);无 = null */
  lineColors: Record<string, string> | null
}

export const BRAND_ASSETS: Record<string, BrandAsset> = {
${rows}
}

export const BRAND_ASSET_COUNT = ${keys.length}
`
}

const keys = buildTable()
const variants = buildVariants()
const colors = extractColors()
const lineColors = extractLineColors()
const meta = extractMeta()
const sprite = buildSprite(keys)
const gen = buildGen(keys)
const { sprite: variantSprite, chosen: variantChosen } = buildVariantSprite(keys, variants)
const gen2 = buildGen2(keys, variants, colors, meta, lineColors)

/**
 * 语义自证(XENON D7.4/F-17):`--check` 原只比对「产物 == 现算字符串」(确定性),
 * 对**语义错**零感知 —— off-by-one 正是在这条门禁下静默通过。下列三条为**正确性**
 * 判据,产/验两路同跑(产前即红 = 不许把错数据写进仓)。
 */
function semanticSelfCheck() {
  const problems = []
  const keySet = new Set(keys.map(([k]) => k))
  const stems = plainStems()
  for (const kind of ['text', 'textCn', 'brand']) {
    for (const k of variants[kind]) {
      if (!keySet.has(k)) problems.push(`${kind} 键「${k}」不在 POOL_KEYS(变体主干须是池键)`)
      if (!stems.has(k)) problems.push(`${kind} 键「${k}」不在池主干集`)
    }
  }
  // symbol id 主干必为池键;且声明位 ⇔ symbol 在位
  const ids = [...variantSprite.matchAll(/id="([tbc]):([a-z0-9-]+)"/g)].map((m) => [m[1], m[2]])
  for (const [ns, k] of ids) {
    if (!keySet.has(k)) problems.push(`变体 symbol ${ns}:${k} 的主干不在 POOL_KEYS`)
  }
  const idSet = new Set(ids.map(([ns, k]) => `${ns}:${k}`))
  const expect = (kind) => {
    const ns = VARIANT_NS[kind]
    for (const k of variants[kind]) {
      if (!idSet.has(`${ns}:${k}`)) problems.push(`声明 ${kind}:true 但缺 symbol ${ns}:${k}`)
    }
  }
  expect('text'); expect('textCn'); expect('brand')
  if (variants.brand.size === 0) problems.push('brand 轨为空(off-by-one 回潮?)')
  if (ids.length !== variants.text.size + variants.textCn.size + variants.brand.size) {
    problems.push(`变体 symbol 数 ${ids.length} ≠ 声明数 ${variants.text.size + variants.textCn.size + variants.brand.size}`)
  }
  // 图标轨:每键必有一枚 symbol 且内容非空
  const spriteIds = new Set([...sprite.matchAll(/<symbol id="([^"]+)"/g)].map((m) => m[1]))
  for (const [k] of keys) if (!spriteIds.has(k)) problems.push(`图标轨缺 symbol ${k}`)
  // YTTERBIUM_V1 D1(业主令①):mono 平行符号**禁回潮** —— 旧 THULIUM_V1 D9 的
  // 黑白化专用符号随令① 改判退役;color 键直引主干(彩色优先),mono 键自身即
  // currentColor。声明 ⇔ 在位:数与键数等值,任何 `-mono` 形态即红。
  if (spriteIds.size !== keys.length) {
    problems.push(`图标 symbol 数 ${spriteIds.size} ≠ 键数 ${keys.length}`)
  }
  for (const id of spriteIds) {
    if (id.endsWith('-mono')) problems.push(`-mono 平行符号回潮(令① 改判):${id}`)
  }
  // ERBIUM_V1 D7(令④):mono 档变体 symbol 必须带 fill 提升 —— 剥根丢 fill 即
  // 回落 SVG 缺省黑(暗档不可见),与图标轨 PROMETHIUM D10 判据同族。
  const monoKeys = new Set(keys.filter(([, v]) => v === 'mono').map(([k]) => k))
  for (const [ns, k] of ids) {
    if (!monoKeys.has(k)) continue
    const sym = new RegExp(`<symbol id="[tbc]:${k}"[^>]*>`).exec(variantSprite)?.[0] ?? ''
    const body = new RegExp(`<symbol id="[tbc]:${k}"[^>]*>([\\s\\S]*?)<\\/symbol>`).exec(variantSprite)?.[1] ?? ''
    if (!/\bfill="/.test(sym) && !/\bfill="/.test(body)) {
      problems.push(`变体 symbol ${ns}:${k} 为 mono 档但缺 fill(根或体内)= 暗档黑墨`)
    }
  }
  // UNTRIPENTIUM_V1(133次令⑥):图标轨 mono 键的 symbol 必带 fill(根提升或
  // currentColor 补种)—— 根上无 fill 的素材(github/gitlab 等)若不补种,
  // <use> 继承回落 SVG 缺省黑 = 夜间模式黑上黑。
  for (const [k, v] of keys) {
    if (v !== 'mono') continue
    const sym = new RegExp(`<symbol id="${k}"[^>]*>`).exec(sprite)?.[0] ?? ''
    if (!/\bfill="/.test(sym)) {
      problems.push(`图标 symbol ${k} 为 mono 档但 symbol 级缺 fill(暗档黑墨;产线须补种 currentColor)`)
    }
    // UNQUADUNIUM_V1 令③:mono 体内不得残留固定 fill(会盖过 currentColor)
    const body = new RegExp(`<symbol id="${k}"[^>]*>([\\s\\S]*?)<\\/symbol>`).exec(sprite)?.[1] ?? ''
    if (/\sfill="(?!none")[^"]*"/i.test(body)) {
      problems.push(`图标 symbol ${k} 为 mono 档但体内含固定 fill(暗档不可见的根因)`)
    }
  }
  return problems
}

const semanticProblems = semanticSelfCheck()

if (process.argv[2] === '--check') {
  let failed = false
  const cmp = (path, expected, label) => {
    let cur = ''
    try { cur = readFileSync(path, 'utf8') } catch { /* 首次 */ }
    if (cur !== expected) {
      console.error(`FAIL  ${label} 与池/基线失配(先跑 node scripts/webui_sprite.mjs 重产)`)
      failed = true
    }
  }
  cmp(spritePath, sprite, 'brand sprite')
  cmp(genPath, gen, 'poolKeys.gen.ts')
  cmp(gen2Path, gen2, 'brandAssets.gen.ts')
  cmp(variantSpritePath, variantSprite, 'vendor-variants.gen.svg')
  if (semanticProblems.length) {
    for (const p of semanticProblems) console.error(`FAIL  语义自证: ${p}`)
    failed = true
  }
  if (failed) process.exit(1)
  console.log(
    `PASS  brand sprite(${keys.length} keys,text ${variants.text.size}/cn ${variants.textCn.size}/brand ${variants.brand.size}/color ${[...colors.values()].filter(Boolean).length},`
    + ` variant symbols ${variantChosen.length}, sha ${createHash('sha256').update(sprite).digest('hex').slice(0, 12)})`,
  )
} else {
  if (semanticProblems.length) {
    for (const p of semanticProblems) console.error(`FAIL  语义自证: ${p}`)
    console.error('产物未写入(先修产线;语义自证不过 = 不许落盘)')
    process.exit(1)
  }
  writeFileSync(spritePath, sprite)
  writeFileSync(genPath, gen)
  writeFileSync(gen2Path, gen2)
  writeFileSync(variantSpritePath, variantSprite)
  console.log(`sprite: ${keys.length} keys → ${spritePath}`)
  console.log(`gen:    poolKeys.gen.ts → ${genPath}`)
  console.log(`gen2:   brandAssets.gen.ts → ${gen2Path}(text ${variants.text.size}/cn ${variants.textCn.size}/brand ${variants.brand.size}/color ${[...colors.values()].filter(Boolean).length}/meta ${meta.size})`)
  console.log(`vars:   vendor-variants.gen.svg(${variantChosen.length} symbols)→ ${variantSpritePath}`)
}
