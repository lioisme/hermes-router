import { describe, expect, it } from 'vitest'
import { deriveColorOf, type DerivedColors } from '../deriveColor'
import { hslHex, liftForDark, onColorFg, relLuminance, wcag } from '../color'
import { MODEL_VENDOR_KEYS } from '@/lib/domain/modelvendor'

/**
 * OPAL_V1 D8(第四十三次业主后令⑧)文本派生色引擎单测。
 *
 * 判据(任务书 §D8 与 OP-08 臂):稳定哈希 FNV-1a 32bit + 黄金角 137.5° 递进,
 * 同串恒同色;禁随机/种子;哨兵(other/unknown)与空值禁派生;构造性对比保证
 * 亮/暗两档字形 ≥4.5:1(全空间扫描,非样本抽查)。
 *
 * 测试侧参考实现说明:本文件内的 `refFnv1a32` 仅供**分布质检**的参考哈希 ——
 * 生产侧唯一哈希实现住 deriveColor.ts(OP-08 禁第二实现指运行时数据面,测试对照
 * 是验钞机不是真相源副本;臂的静态扫描身份将在批次一门禁落脚本时排除 __tests__)。
 */

/** 测试侧参考实现(验钞机;生产侧唯一实现见 deriveColor.ts)。 */
function refFnv1a32(s: string): number {
  let h = 0x811c9dc5
  for (const byte of new TextEncoder().encode(s)) {
    h ^= byte
    h = Math.imul(h, 0x01000193) >>> 0
  }
  return h >>> 0
}

const REF_GOLDEN_ANGLE = 137.50776405003785
const BUCKET_COUNT = 24

/** 参考色相(度);桶边界 = 15°×N。 */
const refHueOf = (k: string) => (refFnv1a32(k) * REF_GOLDEN_ANGLE) % 360
const refBucketOf = (k: string) =>
  Math.min(BUCKET_COUNT - 1, Math.floor((refHueOf(k) / 360) * BUCKET_COUNT))

/** 两枚 6 位 hex 前景/底色的 WCAG 对比(算术取 color.ts,零副本)。 */
function contrastOf(hex: string, fg: string): number {
  const bg = hexToRgbLocal(hex)
  const ink = hexToRgbLocal(fg)
  if (!bg || !ink) throw new Error(`bad hex in contrast: ${hex} / ${fg}`)
  return wcag(relLuminance(...bg), relLuminance(...ink))
}

function hexToRgbLocal(hex: string): [number, number, number] | null {
  const m = /^#([0-9a-f]{6})$/.exec(hex)
  if (!m) return null
  const n = Number.parseInt(m[1] ?? '', 16)
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255]
}

const WIRE_KEYS = MODEL_VENDOR_KEYS.filter(k => k !== 'other' && k !== 'unknown')
const HEX_RE = /^#[0-9a-f]{6}$/

describe('golden 向量(钉值;引擎算术改动即红)', () => {
  const pins: Array<[string, string]> = [
    ['openai', '#7990d2'],
    ['anthropic', '#79d28f'],
    ['google', '#ca79d2'],
    ['deepseek', '#d279b4'],
    ['meta', '#a7d279'],
    ['agnesai', '#a779d2'],
    ['zhipu', '#79d2a0'],
    ['张三', '#d279ce'],
    ['gemini-2.5-pro', '#c2d279'],
    ['chatgpt', '#79d29d'],
    ['claude', '#d2b279'],
    ['bard', '#799ad2'],
    ['llama', '#79c0d2'],
    ['qwen', '#79a0d2'],
    ['moonshot', '#d2b779'],
    ['yi-34b', '#c7d279'],
    ['glm-4', '#d27988'],
    ['kimi', '#aa79d2'],
    ['阿里云', '#8f79d2'],
  ]

  for (const [key, hex] of pins) {
    it(`"${key}" → ${hex}`, () => {
      const c = deriveColorOf(key)
      expect(c?.light).toBe(hex)
      expect(c?.dark).toBe(hex) // L=0.65 ≥ DARK_L_MIN ⇒ liftForDark 恒等
    })
  }

  // 已观察到的 8 位量化碰撞对(色相不同但 hex 收敛同一格):钉住而非掩盖
  it('quasar-alpha 与 zhipu 同为 #79d2a0(量化碰撞,文档化钉值)', () => {
    expect(deriveColorOf('quasar-alpha')?.light).toBe('#79d2a0')
    expect(deriveColorOf('zhipu')?.light).toBe('#79d2a0')
  })
})

/**
 * 色域格数自校准(禁魔数):填色 = 固定 S/L 上的 8 位量化闭曲线,格数有限 ⇒
 * 碰撞是**生日效应**而非缺陷。PLUMBUM_V1 D1 把闭集 79 → 90(识别值域重键到
 * lobe 模型方),旧「≤2」是按 79 键钉死的**样本读数**,键数一变即失真 ——
 * 判据改为按实测色域格数 P 的生日界 `n²/(2P)`(均匀哈希的安全上界;
 * 实测 n=90 ⇒ 4 次碰撞,远低于界 8)。
 */
function paletteSize(pick: (c: DerivedColors) => string): number {
  const set = new Set<string>()
  for (let i = 0; i < 50_000; i++) set.add(pick(deriveColorOf(`derive-probe-${i}`)!))
  return set.size
}
const birthdayBound = (n: number, p: number) => Math.max(2, Math.ceil((n * n) / (2 * p)))

describe('全量 wire 键分布(90 非哨兵)', () => {
  it('90 键全部产出非 null', () => {
    for (const k of WIRE_KEYS) expect(deriveColorOf(k)).not.toBeNull()
  })

  it('light 填充碰撞 ≤ 生日界(自校准色域)', () => {
    const p = paletteSize(c => c.light)
    expect(p, '色域采样下限自证').toBeGreaterThan(200)
    const seen = new Set<string>()
    for (const k of WIRE_KEYS) seen.add(deriveColorOf(k)!.light)
    const collisions = WIRE_KEYS.length - seen.size
    expect(collisions, `碰撞 ${collisions} vs 生日界 ${birthdayBound(WIRE_KEYS.length, p)}(色域 ${p} 格)`).toBeLessThanOrEqual(
      birthdayBound(WIRE_KEYS.length, p),
    )
  })

  it('dark 填充碰撞 ≤ 生日界(自校准色域)', () => {
    const p = paletteSize(c => c.dark)
    expect(p, '色域采样下限自证').toBeGreaterThan(200)
    const seen = new Set<string>()
    for (const k of WIRE_KEYS) seen.add(deriveColorOf(k)!.dark)
    const collisions = WIRE_KEYS.length - seen.size
    expect(collisions, `碰撞 ${collisions} vs 生日界 ${birthdayBound(WIRE_KEYS.length, p)}(色域 ${p} 格)`).toBeLessThanOrEqual(
      birthdayBound(WIRE_KEYS.length, p),
    )
  })

  it('24/24 分桶全覆盖(桶宽 15°,黄金角不塌缩)', () => {
    const buckets = new Set(WIRE_KEYS.map(refBucketOf))
    expect(buckets.size).toBe(BUCKET_COUNT)
  })

  it('桶深无退化聚集(最深 ≤8、最浅 ≥1)', () => {
    const counts = new Array<number>(BUCKET_COUNT).fill(0)
    for (const k of WIRE_KEYS) counts[refBucketOf(k)]! += 1
    expect(Math.max(...counts)).toBeLessThanOrEqual(8)
    expect(Math.min(...counts)).toBeGreaterThanOrEqual(1)
  })

  it('参考色相 79/79 互异(32bit FNV 散列不塌缩)', () => {
    const hues = new Set(WIRE_KEYS.map(k => refHueOf(k).toFixed(6)))
    expect(hues.size).toBe(WIRE_KEYS.length)
  })

  it('dark===light 全体成立(liftForDark 在 L=0.65 ≥ DARK_L_MIN 恒等)', () => {
    for (const k of WIRE_KEYS) {
      const c = deriveColorOf(k)!
      expect(c.dark).toBe(c.light)
    }
  })

  it('亮档字形 ≥4.5:1(全体 wire 键)', () => {
    for (const k of WIRE_KEYS) {
      const c = deriveColorOf(k)!
      expect(contrastOf(c.light, c.onLight)).toBeGreaterThanOrEqual(4.5)
    }
  })

  it('暗档字形 ≥4.5:1(全体 wire 键)', () => {
    for (const k of WIRE_KEYS) {
      const c = deriveColorOf(k)!
      expect(contrastOf(c.dark, c.onDark)).toBeGreaterThanOrEqual(4.5)
    }
  })
})

describe('构造性对比保证(全空间扫描,非样本抽查)', () => {
  const L_EDGES = [0.62, 0.65, 0.68]
  const S_EDGES = [0.45, 0.5, 0.55]

  for (const l of L_EDGES) {
    it(`亮档 L=${l} 全色相扫描字形 ≥4.5:1`, () => {
      for (let h = 0; h < 360; h += 1) {
        const fill = hslHex(h, 0.5, l)
        const fg = onColorFg(fill)
        expect(contrastOf(fill, fg)).toBeGreaterThanOrEqual(4.5)
      }
    })
  }

  for (const s of S_EDGES) {
    it(`亮档 S=${s} 全色相扫描字形 ≥4.5:1`, () => {
      for (let h = 0; h < 360; h += 1) {
        const fill = hslHex(h, s, 0.65)
        const fg = onColorFg(fill)
        expect(contrastOf(fill, fg)).toBeGreaterThanOrEqual(4.5)
      }
    })
  }

  it('全扫描 liftForDark 恒等(暗档同像的构造证明)', () => {
    for (let h = 0; h < 360; h += 1) {
      const fill = hslHex(h, 0.5, 0.65)
      expect(liftForDark(fill)).toBe(fill)
    }
  })
})

describe('哨兵与空值(禁派生 ⇒ null)', () => {
  it('"other" → null', () => expect(deriveColorOf('other')).toBeNull())

  it('"unknown" → null', () => expect(deriveColorOf('unknown')).toBeNull())

  it('大小写不敏感(OTHER/Unknown 同拒)', () => {
    expect(deriveColorOf('OTHER')).toBeNull()
    expect(deriveColorOf('Unknown')).toBeNull()
    expect(deriveColorOf('UNKNOWN')).toBeNull()
  })

  it('首尾空白不豁免哨兵(" other " 同拒)', () => {
    expect(deriveColorOf(' other ')).toBeNull()
  })

  it('空串与纯空白 → null', () => {
    expect(deriveColorOf('')).toBeNull()
    expect(deriveColorOf('   ')).toBeNull()
    expect(deriveColorOf('\t\n ')).toBeNull()
  })

  it('null / undefined → null', () => {
    expect(deriveColorOf(null)).toBeNull()
    expect(deriveColorOf(undefined)).toBeNull()
  })

  it('近哨兵键不误伤(other123 / unknown-v2 照常派生)', () => {
    expect(deriveColorOf('other123')).not.toBeNull()
    expect(deriveColorOf('unknown-v2')).not.toBeNull()
  })
})

describe('确定性(OP-08 运行时面:同串恒同色)', () => {
  it('同串 100 次调用四值全等', () => {
    const first = deriveColorOf('some-username')!
    for (let i = 0; i < 100; i += 1) {
      expect(deriveColorOf('some-username')).toEqual(first)
    }
  })

  it('不同串产出不同色(openai ≠ anthropic)', () => {
    expect(deriveColorOf('openai')!.light).not.toBe(deriveColorOf('anthropic')!.light)
  })

  it('大小写敏感是"串恒等"的一部分(显示名非 slug)', () => {
    expect(deriveColorOf('OpenAI')!.light).not.toBe(deriveColorOf('openai')!.light)
  })
})

describe('Unicode 与 CJK', () => {
  it('中文名钉值 张三 → #d279ce', () => {
    expect(deriveColorOf('张三')!.light).toBe('#d279ce')
  })

  it('中文名钉值 阿里云 → #8f79d2', () => {
    expect(deriveColorOf('阿里云')!.light).toBe('#8f79d2')
  })

  it('emoji(多字节 UTF-8)合法派生', () => {
    const c = deriveColorOf('👨👩👧👦-admin')
    expect(c).not.toBeNull()
    expect(c!.light).toMatch(HEX_RE)
  })

  it('变音/组合字符串合法派生', () => {
    const c = deriveColorOf('josé-rené')
    expect(c).not.toBeNull()
    expect(c!.light).toMatch(HEX_RE)
  })
})

describe('消费面契约(形状与语义)', () => {
  it('四字段全部小写 6 位 hex', () => {
    for (const k of [...WIRE_KEYS, '任意显示名']) {
      const c = deriveColorOf(k)!
      expect(c.light).toMatch(HEX_RE)
      expect(c.dark).toMatch(HEX_RE)
      expect(c.onLight).toMatch(HEX_RE)
      expect(c.onDark).toMatch(HEX_RE)
    }
  })

  it('字形色 ∈ 白/近黑闭集(argmax 契约)', () => {
    for (const k of WIRE_KEYS) {
      const c = deriveColorOf(k)!
      expect(['#ffffff', '#0a0a0a']).toContain(c.onLight)
      expect(['#ffffff', '#0a0a0a']).toContain(c.onDark)
    }
  })

  it('首尾空白参与裁剪(" openai " == "openai")', () => {
    expect(deriveColorOf(' openai ')!.light).toBe(deriveColorOf('openai')!.light)
  })

  it('返回对象恰好四枚键(无多余旁挂)', () => {
    expect(Object.keys(deriveColorOf('openai')! as DerivedColors).sort()).toEqual([
      'dark',
      'light',
      'onDark',
      'onLight',
    ])
  })

  it('哨兵/空值消费面直接 when 判空即可(免逐字段兜底)', () => {
    const hits = ['other', 'unknown', '', null, undefined]
      .map(deriveColorOf)
      .filter((c): c is DerivedColors => c !== null)
    expect(hits).toHaveLength(0)
  })
})