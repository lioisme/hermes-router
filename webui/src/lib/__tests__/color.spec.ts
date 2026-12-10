import { describe, expect, it } from 'vitest'
import {
  applyBrandVars,
  brandVarsFor,
  hexToRgb,
  liftForDark,
  onColorFg,
  relLuminance,
  toHex6,
  wcag,
} from '@/lib/color'

/**
 * IRIDIUM_V1 D4/D5(业主要求④⑤)的颜色算术闸。
 *
 * 为什么必须有测试:管理员现在能填任意 hex,「按钮文字压在品牌色上是否可读」
 * 从一次性人工核对变成**每次输入都要成立**的不变式。判据取 WCAG 绝对阈值,
 * 不比对我自己生成的中间串(那是把实现细节当契约)。
 */
const AA_TEXT = 4.5

function contrastOn(hex: string, over: string): number {
  const a = hexToRgb(hex)
  const b = hexToRgb(over)
  expect(a, `hex 解析失败: ${hex}`).not.toBeNull()
  expect(b, `hex 解析失败: ${over}`).not.toBeNull()
  return wcag(relLuminance(...a!), relLuminance(...b!))
}

describe('hex 解析与配对色(lib/color.ts 单源)', () => {
  // 解析器**宽**、入参校验**严**是刻意的分工:管理员输入侧由 `brandColorInvalid()`
  // 与后端 `is_valid_brand_color` 双档把守(只收 `#RRGGBB`),而读回侧的值来自
  // `getComputedStyle` —— 构建期压缩器会把 `#ffffff` 就地写成 `#fff`(实测于产物
  // `dist/assets/index-*.css`),只认 6 位会让读回静默解出**另一个颜色**
  // (`fff` 按 6 位补零解析 = `#000fff` 纯蓝 ⇒ v04 曾把白底报成 1.84:1 不达 AA)。
  it('吃 6 位与 3 位缩写,角色名与残串一律拒', () => {
    expect(hexToRgb('#d34516')).toEqual([211, 69, 22])
    expect(hexToRgb('d34516')).toEqual([211, 69, 22])
    expect(hexToRgb('#fff')).toEqual([255, 255, 255])
    expect(hexToRgb('abc')).toEqual([170, 187, 204])
    expect(hexToRgb('rebeccapurple')).toBeNull()
    expect(hexToRgb('#abcd')).toBeNull()
    expect(hexToRgb('')).toBeNull()
  })

  it('toHex6 归一为小写 6 位串(color input 与读回路径的唯一合法形状)', () => {
    expect(toHex6('#fff')).toBe('#ffffff')
    expect(toHex6('abc')).toBe('#aabbcc')
    expect(toHex6('#D34516')).toBe('#d34516')
    expect(toHex6('nan')).toBeNull()
    // 压缩器往返:可短写的 6 位串必被归一还原(否则 `<input type=color>` 拿到脏值)
    const shorten = (hex: string) => {
      const b = hex.slice(1)
      return b[0] === b[1] && b[2] === b[3] && b[4] === b[5] ? `#${b[0]}${b[2]}${b[4]}` : hex
    }
    for (const hex of ['#ffffff', '#000000', '#aabbcc', '#112233']) {
      const short = shorten(hex)
      expect(short, `${hex} 应可短写(否则本用例空转)`).not.toBe(hex)
      expect(toHex6(short), `短写 ${short} 归一`).toBe(hex)
    }
  })

  it('出厂橙两档取 argmax 后仍达 AA 文本阈', () => {
    expect(contrastOn('#d34516', onColorFg('#d34516'))).toBeGreaterThanOrEqual(AA_TEXT)
  })

  it('任意方向都不失配:极亮与极暗两端的文字色必然反向', () => {
    expect(onColorFg('#ffffff')).toBe('#0a0a0a')
    expect(onColorFg('#000000')).toBe('#ffffff')
    expect(onColorFg('#0a0a0a')).toBe('#ffffff')
    // 中位亮度是最坏情况:仍须达阈(否则「浅橙配白字」那类缺陷可达)
    expect(contrastOn('#d34516', onColorFg('#d34516'))).toBeGreaterThanOrEqual(AA_TEXT)
  })

  it('暗档提亮必然更亮,且派生结果自身可达 AA', () => {
    const lifted = liftForDark('#d34516')
    expect(relLuminance(...hexToRgb(lifted)!), `派生暗档 ${lifted}`).toBeGreaterThan(
      relLuminance(211, 69, 22),
    )
    expect(contrastOn(lifted, onColorFg(lifted))).toBeGreaterThanOrEqual(AA_TEXT)
    // 已是高亮色时不得再提(色相不动,只抬 L)
    expect(liftForDark('#ffffff')).toBe('#ffffff')
  })

  it('暗档缺省串与派生式同源:两者相对亮度同档(±0.06)', () => {
    // CHROMA §13 实测 `#ef6c33` 的 Y = 0.29;派生式若漂出该档,活跃度 α 阶梯即不可读
    expect(Math.abs(relLuminance(...hexToRgb(liftForDark('#d34516'))!) - 0.29)).toBeLessThan(0.06)
  })

  it('brandVarsFor 产出四枚覆写位,键名与 index.css 登记面逐一对应', () => {
    expect(Object.keys(brandVarsFor('#d34516')).sort()).toEqual([
      '--brand-fg',
      '--brand-fg-dark',
      '--brand-in',
      '--brand-in-dark',
    ])
  })

  /**
   * STACK_V1 AC-05:**全色相扫描断「配对支 ≥4.5,否则触发第三支(压深/提亮)」**。
   *
   * 旧构造保证只到 argmax 为止,而实测 16.7M 色里 185,555 个(1.11%)两支同时 <4.5:1
   * —— 台账点名的 `#3f8730` / `#6067f2` 正在其中。本例把「任意管理员色都必读」
   * 变成穷举判据:每枚采样色都要过「文字对填充 ≥AA(4.5)」与「填充对同档表面 ≥1.4.11(3)」,
   * 表面用纯白/近黑当保守包络(亮档表面近白、暗档近黑,差 <2%)。
   */
  it('AC-05 全色相扫描:任意入色经派生后两档必读且有边界', () => {
    const lum = (hex: string) => {
      const rgb = hexToRgb(hex)
      expect(rgb, `派生产物必须是可解析 hex: ${hex}`).toBeTruthy()
      return relLuminance(...rgb!)
    }
    const nearBlack = lum('#0a0a0a')
    const surface = { light: 1, dark: nearBlack }
    // 采样:RGB 立方体每 16 级取一(4096 色)+ 台账点名的反例 + 两个极端
    const samples = ['#3f8730', '#6067f2', '#ffffff', '#000000', '#d34516', '#ef6c33']
    for (let r = 0; r < 256; r += 16) {
      for (let g = 0; g < 256; g += 16) {
        for (let b = 0; b < 256; b += 16) {
          samples.push(`#${[r, g, b].map(v => v.toString(16).padStart(2, '0')).join('')}`)
        }
      }
    }
    let nudged = 0
    for (const hex of samples) {
      const vars = brandVarsFor(hex)
      for (const tier of ['light', 'dark'] as const) {
        const fill = vars[tier === 'light' ? '--brand-in' : '--brand-in-dark'] ?? ''
        const fg = vars[tier === 'light' ? '--brand-fg' : '--brand-fg-dark'] ?? ''
        const l = lum(fill)
        expect(wcag(l, lum(fg)), `${hex} → ${tier} 档文字 ${fg}/${fill} 不达 AA`).toBeGreaterThanOrEqual(4.5)
        expect(wcag(l, surface[tier]), `${hex} → ${tier} 档填充与表面无边界:${fill}`).toBeGreaterThanOrEqual(3)
      }
      if (vars['--brand-in'] !== hex) nudged += 1
    }
    // 第三支真的被触发(全零 = 判据空转):1.11% 量级的色空间需要改写
    expect(nudged).toBeGreaterThan(50)
    // 出厂橙不得被改写(品牌识别不位移;它本就两支都达标)
    expect(brandVarsFor('#d34516')['--brand-in']).toBe('#d34516')
  })
})

describe('覆写位写入与清除(首帧重放与「恢复默认」的路径)', () => {
  it('写入后可被清除(空 vars = 回 CSS 出厂色,不留残值)', () => {
    applyBrandVars(brandVarsFor('#123456'))
    expect(document.documentElement.style.getPropertyValue('--brand-in')).toBe('#123456')
    applyBrandVars(null)
    expect(document.documentElement.style.getPropertyValue('--brand-in')).toBe('')
  })

  it('一次调用即一份终态:未提供的覆写位必须被清回 CSS 出厂色(禁残值)', () => {
    applyBrandVars(brandVarsFor('#abcdef'))
    // 部分覆写图(如只带 foreign key)= 四枚品牌位全部缺席 ⇒ 全部清除,
    // 否则「上一次的颜色」会残留成不可复现的混合态(与 V22 品牌零兜底同纪律)。
    applyBrandVars({ '--not-a-brand-token': 'x' })
    expect(document.documentElement.style.getPropertyValue('--brand-in')).toBe('')
    expect(document.documentElement.style.getPropertyValue('--brand-fg')).toBe('')
  })
})
