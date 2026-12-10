import { describe, expect, it } from 'vitest'
import { adaptiveScale, linearScale, logScale, niceStep, percentScale } from '@/lib/chart'

/**
 * ZIRCONIUM_V1 D4(业主令④):图表轴域/刻度单源的自适应律。
 *
 * 判据(每条都有负控形态):
 * 1. **顶刻度必达数据峰值** —— 业主所见「Token 上限 485.2M 而峰值 1.172B」
 *    复现向量:1.172e9 进任何轨,顶位(线性 = topValue;对数 = expm1(域上界))
 *    必须 ≥ 1.172e9(旧 d3 nice 顶刻度可停在 485.2M = 病灶);
 * 2. 刻度全在域内且含 0;线性轨刻度 = [0..4]×step 全整值;
 * 3. 对数轨(P6 symlog 维持)顶位 = log1p(nice 上界),中间刻度在变换空间均分;
 * 4. 零/空数据安全回落(不产 NaN / Infinity / 负域);
 * 5. successRate 有界钉域 [0,100] 是唯一例外(非数据自适应范畴)。
 */

describe('niceStep', () => {
  it('returns the smallest 1/2/2.5/5×10^n step ≥ v', () => {
    expect(niceStep(0.4)).toBe(0.5)
    expect(niceStep(1)).toBe(1)
    expect(niceStep(1.2)).toBe(2)
    expect(niceStep(3)).toBe(5)
    expect(niceStep(6)).toBe(10)
    expect(niceStep(120_000_000)).toBe(200_000_000)
  })

  it('is safe for zero and negative input (empty-data fallback)', () => {
    expect(niceStep(0)).toBe(1)
    expect(niceStep(-5)).toBe(1)
  })
})

describe('linearScale', () => {
  it('top tick reaches the data max (485.2M vs 1.172B repro vector)', () => {
    const s = linearScale(1_172_000_000)
    expect(s.topValue).toBeGreaterThanOrEqual(1_172_000_000)
    // 4×step 台阶:顶值 = 4×step 且全部刻度整值
    const step = s.topValue / 4
    expect(s.ticks).toEqual([0, 1, 2, 3, 4].map(i => i * step))
    expect(s.domain).toEqual([0, s.topValue])
  })

  it('grows with data — no fixed cap anywhere (negative control)', () => {
    // 注入「历史假设上限」超一档的数据,域必须随之上抬,不得截断
    const small = linearScale(485_200_000)
    const big = linearScale(1_172_000_000)
    expect(big.topValue).toBeGreaterThan(small.topValue)
    expect(big.domain[1]).toBeGreaterThanOrEqual(1_172_000_000)
  })

  it('falls back safely on zero data', () => {
    const s = linearScale(0)
    expect(s.domain).toEqual([0, 1])
    expect(s.ticks.every(Number.isFinite)).toBe(true)
  })
})

describe('logScale', () => {
  it('top tick position = domain top; expm1(top) = nice ceiling ≥ data max', () => {
    const s = logScale(1_172_000_000)
    expect(s.domain[1]).toBeCloseTo(Math.log1p(s.topValue))
    expect(s.ticks.at(-1)).toBeCloseTo(s.domain[1])
    expect(s.topValue).toBeGreaterThanOrEqual(1_172_000_000)
    // 业主向量:顶刻度经 expm1 反变换后读数 ≥ 1.172B(不再是 485.2M 假上限)
    expect(Math.expm1(s.ticks.at(-1)!)).toBeGreaterThanOrEqual(1_172_000_000)
  })

  it('intermediate ticks are evenly spaced in drawn (log) space', () => {
    const s = logScale(1_172_000_000)
    const [a, b] = s.ticks
    const gaps = s.ticks.slice(1).map((t, i) => t - s.ticks[i]!)
    for (const g of gaps) {
      expect(g).toBeCloseTo((b! - a!) as number, 6)
    }
  })

  it('keeps the small-value range visible (log space, not value space)', () => {
    // 值空间均分刻度会把小值段挤成空白;变换空间均分保证首档 < 域的 1/3
    const s = logScale(1_172_000_000)
    expect(s.ticks[1]).toBeLessThan(s.domain[1] / 3)
  })

  it('falls back safely on zero data', () => {
    const s = logScale(0)
    expect(s.domain).toEqual([0, 1])
    expect(s.ticks.every(Number.isFinite)).toBe(true)
  })
})

describe('percentScale', () => {
  it('is the only bounded pinned domain (rate semantics)', () => {
    const s = percentScale()
    expect(s.domain).toEqual([0, 100])
    expect(s.ticks).toEqual([0, 25, 50, 75, 100])
  })
})

/**
 * TOPAZ_V1 D8(令⑨ / V308):非百分比纵轴按量自适应 —— 高位窄幅数据去 0 基,
 * 0 基仅在 min 与 0 同量级时保留;空数据零域不崩。
 */
describe('adaptiveScale (TOPAZ_V1 D8)', () => {
  it('高位窄幅:tokens 全落在 1.0M–1.05M 不再被压成平线(下界去 0)', () => {
    const s = adaptiveScale(1_000_000, 1_050_000)
    expect(s.domain[0], '下界不再恒锁 0').toBeGreaterThan(0)
    expect(s.domain[0]).toBeLessThanOrEqual(1_000_000)
    expect(s.topValue).toBeGreaterThanOrEqual(1_050_000)
    // 区间随量级伸缩:域跨度为峰值量级,而非 0..峰值
    expect(s.domain[1] - s.domain[0]).toBeLessThan(1_050_000)
  })

  it('0 基保留:min 与 0 同量级(≤ 峰值 10%)时退化为既有 0 基线性轨', () => {
    const s = adaptiveScale(0, 500)
    expect(s.domain[0]).toBe(0)
    expect(s).toEqual(linearScale(500))
    // 负值被钳 0
    expect(adaptiveScale(-5, 500).domain[0]).toBe(0)
  })

  it('空数据零域不崩', () => {
    const s = adaptiveScale(0, 0)
    expect(s.domain).toEqual([0, 1])
    expect(s.ticks.every(Number.isFinite)).toBe(true)
  })
})
