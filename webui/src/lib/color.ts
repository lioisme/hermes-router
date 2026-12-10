/**
 * 颜色算术单源(WCAG 相对亮度与比值 + 品牌色派生)。
 *
 * 为什么存在:品牌色自 IRIDIUM D4 起承担**动作与选中身份**(按钮填充 / 开关「开」态 /
 * 选中态…),而 D5 允许管理员填任意 `#RRGGBB` ⇒ 「什么文字色压在什么底上可读」从
 * 一次性的手工核对变成**每次输入都要重算**的问题。这类判断只能有一处实现:
 *  · `relLuminance` / `wcag` 的唯一住址 = 本文件(原先另有**一处**用于「按图墨实测挑图标底衬」,
 *    该测量随 MOLYBDENUM_V1 D23 退役,算术在此合流;同一条 WCAG 公式出现第二份
 *    即第二个真相源 —— 本仓反复踩过:文案副本、预置值副本、日界副本)。
 *  · 配对色取 **argmax**(白 vs 近黑),不设「浅于某阈值就拒绝」的人工门槛:
 *    管理员要的是能改色,不是被一个说不清理由的边界挡住;而 argmax 与 HZ-13 同理,
 *    把可读性变成**结构保证**而非配置纪律。
 *  · 暗档品牌 = 同色相提亮(L 抬到 ≥60%)。存在理由是实测:活跃度 α 阶梯
 *    (brand 的 20%~90% 叠在 `--card` 上)若沿用亮档橙,20% 档与底几乎同亮、
 *    阶梯不可辨(CHROMA §13:Y 0.18 → 0.29 才可读)。缺省串 `#ef6c33` 即该规则下
 *    实测选定的值,派生式与它同源。
 */

/** 近黑文本对(与 `--brand-fg-dark` 缺省同值)。 */
const INK = [10, 10, 10] as const
/** 暗档品牌的最小相对亮度分量(HSL 光亮度分量,非 WCAG 亮度)。 */
const DARK_L_MIN = 0.6

export function relLuminance(r: number, g: number, b: number): number {
  const [x, y, z] = [r, g, b].map(v => {
    const s = v / 255
    return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4
  })
  return 0.2126 * (x as number) + 0.7152 * (y as number) + 0.0722 * (z as number)
}

/** WCAG 2.1 对比度比值(输入为两侧相对亮度)。 */
export function wcag(a: number, b: number): number {
  return (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05)
}

/**
 * `#RGB` / `#RRGGBB` → `[r,g,b]`(0–255);形状不合法 → null。
 *
 * 3 位缩写必须吃:管理员提交值由服务端校验为 6 位,但**从 CSS 读回**的值会被
 * 构建期压缩器就地缩短(`#ffffff` → `#fff` 实测发生在 vite/lightningcss 产物里),
 * 只认 6 位会让读回路径静默解析失败。
 */
export function hexToRgb(hex: string): [number, number, number] | null {
  const m = /^#?([0-9a-fA-F]{6}|[0-9a-fA-F]{3})$/.exec(hex.trim())
  if (!m) return null
  const body = m[1] ?? ''
  const full = body.length === 3 ? [...body].map(c => c + c).join('') : body
  const n = Number.parseInt(full, 16)
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255]
}

/**
 * 读回归一:`#RGB` / `#RRGGBB` → 小写 6 位串;形状不合法 → null。
 *
 * 消费者是 `<input type="color">` —— 它只认 `#rrggbb`,而**从 CSS 读回**的值
 * 可能被构建期压缩器缩短。服务端入参校验仍是 6 位严格档(四端同形),
 * 本式只负责「读回」这条腿,不放宽输入面。
 */
export function toHex6(hex: string): string | null {
  const rgb = hexToRgb(hex)
  if (!rgb) return null
  return `#${rgb.map(v => v.toString(16).padStart(2, '0')).join('')}`
}

function rgbToHsl(r: number, g: number, b: number): [number, number, number] {
  const [rn, gn, bn] = [r / 255, g / 255, b / 255]
  const max = Math.max(rn, gn, bn)
  const min = Math.min(rn, gn, bn)
  const l = (max + min) / 2
  const d = max - min
  if (d === 0) return [0, 0, l]
  const s = l > 0.5 ? d / (2 - max - min) : d / (max + min)
  const h = max === rn
    ? (gn - bn) / d + (gn < bn ? 6 : 0)
    : max === gn
      ? (bn - rn) / d + 2
      : (rn - gn) / d + 4
  return [h / 6, s, l]
}

function hslToRgb(h: number, s: number, l: number): [number, number, number] {
  if (s === 0) {
    const v = Math.round(l * 255)
    return [v, v, v]
  }
  const q = l < 0.5 ? l * (1 + s) : l + s - l * s
  const p = 2 * l - q
  const channel = (t: number) => {
    let x = t
    if (x < 0) x += 1
    if (x > 1) x -= 1
    if (x < 1 / 6) return p + (q - p) * 6 * x
    if (x < 1 / 2) return q
    if (x < 2 / 3) return p + (q - p) * (2 / 3 - x) * 6
    return p
  }
  return [channel(h + 1 / 3), channel(h), channel(h - 1 / 3)].map(v => Math.round(v * 255)) as
    [number, number, number]
}

/**
 * HSL 三元组(h ∈ [0,360) 度;数脚本) → 小写 6 位 `#rrggbb`。
 *
 * OPAL_V1 D8:文本派生色引擎需要自色相合成填充色,而 HSL→RGB 算术唯一住址在
 * 本文件(同一条公式出现第二份即第二个真相源);此处只加导出,不另写实现。
 */
export function hslHex(h: number, s: number, l: number): string {
  const [r, g, b] = hslToRgb(((h % 360) + 360) % 360 / 360, Math.min(1, Math.max(0, s)), Math.min(1, Math.max(0, l)))
  return `#${[r, g, b].map(v => v.toString(16).padStart(2, '0')).join('')}`
}

/**
 * 压在该色上的文字色 —— 白与近黑取对比度更优者(argmax,无手挑阈值)。
 *
 * 出厂橙 `#d34516`:白 4.53 / 近黑 4.66 ⇒ 近黑险胜,但两档皆过 AA;
 * 任意管理员色都至少拿到两者中的较优值 ⇒ 「填了浅色配白字」这一整类缺陷不可达。
 */
export function onColorFg(hex: string): '#ffffff' | '#0a0a0a' {
  const rgb = hexToRgb(hex)
  if (!rgb) return '#ffffff'
  const l = relLuminance(...rgb)
  return wcag(l, 1) >= wcag(l, relLuminance(...INK)) ? '#ffffff' : '#0a0a0a'
}

/** 暗档品牌 = 同色相提亮到可读阶梯档(仅动 L,不动色相与饱和)。 */
export function liftForDark(hex: string): string {
  const rgb = hexToRgb(hex)
  if (!rgb) return hex
  const [h, s, l] = rgbToHsl(...rgb)
  const [r, g, b] = hslToRgb(h, s, Math.max(l, DARK_L_MIN))
  return `#${[r, g, b].map(v => v.toString(16).padStart(2, '0')).join('')}`
}

/**
 * 把品牌色**沿明度分量**推到同时满足两条对比阈的形状(STACK_V1 AC-05)。
 *
 * 为什么必须有第三支:`onColorFg` 的 argmax 只保证「白与近黑里较优的那支」,
 * 而实测 16,777,216 色里有 **185,555 个(1.11%)** 两支同时 <4.5:1(如 `#3f8730`、
 * `#6067f2`)—— 中等明度的饱和色正是「按钮看着鲜艳、压在上面的字读不清」那一族。
 * 同时,极亮/极暗的色会让**填充本身**与同档主题表面失去边界(WCAG 1.4.11 非文本 3:1,
 * 管理员填 `#ffffff` = 主操作钮对白底 1.0:1 完全隐形)。
 *
 * 修法取**构造式**而非拒绝式:只动 HSL 的 L,色相与饱和一分不改(品牌识别不位移),
 * 朝该档表面方向走到两条阈同时达标。理由有两条,都是本仓的既有纪律:
 *  ① 拒绝式(表单 400)只挡住管理台,直写 `PUT /admin/settings` 照样能存进非法值 ⇒
 *     保证落在错误的一侧;构造式对两条腿都成立。
 *  ② 服务端要判「对背景的对比」就得知道两档 `--background` 的值 —— 那是把前端主题常量
 *     抄进 Rust,第二个事实源(本仓反复付过学费的那类)。
 * 表面用纯白/近黑当**保守包络**:亮档表面近白、暗档表面近黑,与真实值差 <2%,
 * 包络达标 ⇒ 真实值必达标。
 */
const FG_AA = 4.5
const FILL_AA = 3
const SURFACE_LIGHT = 1 // 纯白的相对亮度
const SURFACE_DARK = relLuminance(...INK) // 与暗档表面同侧的近黑

function hexOf(r: number, g: number, b: number): string {
  return `#${[r, g, b].map(v => Math.max(0, Math.min(255, v)).toString(16).padStart(2, '0')).join('')}`
}

/** 该形状在此档是否同时满足「文字可读」与「填充有边界」。 */
function readableOn(hex: string, surface: number): boolean {
  const rgb = hexToRgb(hex)
  if (!rgb) return false
  const l = relLuminance(...rgb)
  const fgBest = Math.max(wcag(l, 1), wcag(l, SURFACE_DARK))
  return fgBest >= FG_AA && wcag(l, surface) >= FILL_AA
}

/**
 * 朝该档表面方向单步压深/提亮,直到达标;走到端点仍不达(理论上不存在:
 * 纯白对近黑 19:1)则取走过的最优值 ⇒ 本函数**永不返回更差的形状**,也永不抛。
 */
function ensureFill(hex: string, surface: number): string {
  if (readableOn(hex, surface)) return hex
  const rgb = hexToRgb(hex)
  if (!rgb) return hex
  const [h, s, l0] = rgbToHsl(...rgb)
  // 亮档要更暗(拉大与白的差),暗档要更亮(拉大与近黑的差)
  const dir = surface > 0.5 ? -1 : 1
  let best = hex
  let bestScore = -1
  for (let step = 1; step <= 50; step += 1) {
    const l = Math.min(1, Math.max(0, l0 + dir * step * 0.02))
    const cand = hexOf(...hslToRgb(h, s, l))
    if (readableOn(cand, surface)) return cand
    const lc = relLuminance(...(hexToRgb(cand) ?? rgb))
    const score = Math.max(wcag(lc, 1), wcag(lc, SURFACE_DARK)) + wcag(lc, surface)
    if (score > bestScore) { bestScore = score; best = cand }
    if (l === 0 || l === 1) break
  }
  return best
}

/**
 * 品牌覆写位映射(与 `assets/index.css` 的四枚 `--brand-*` 变量一一对应)。
 *
 * 刻意导出「纯数据」而非「副作用」:同一份映射既要能被 JS 即时写入,
 * 也要能原样进 localStorage 缓存,由 `index.html` 的首帧内联脚本在挂载前重放
 * —— 内联脚本里没有也不该有第二份颜色算术(同 `brand_name` 的首帧真名双闸纪律)。
 */
export function brandVarsFor(hex: string): Record<string, string> {
  // 两档各自过一遍构造保证:AC-05 之前这里直接用原色,中等明度的饱和色会让
  // 按钮上的文字两支持都不达 AA(1.11% 色空间),极亮色还会让填充与表面糊在一起。
  const light = ensureFill(hex, SURFACE_LIGHT)
  const dark = ensureFill(liftForDark(hex), SURFACE_DARK)
  return {
    '--brand-in': light,
    '--brand-in-dark': dark,
    '--brand-fg': onColorFg(light),
    '--brand-fg-dark': onColorFg(dark),
  }
}

/** 写入(或全部清除 = 回 CSS 出厂色)覆写位。null/空 = 未设置。 */
export function applyBrandVars(vars: Record<string, string> | null | undefined): void {
  const root = document.documentElement
  for (const key of ['--brand-in', '--brand-in-dark', '--brand-fg', '--brand-fg-dark']) {
    const value = vars?.[key]
    if (value) root.style.setProperty(key, value)
    else root.style.removeProperty(key)
  }
}
