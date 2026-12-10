/**
 * 令⑤回归:窗口均分桶(3h/3d/缺桶/状态取最坏)。
 */
import { describe, expect, it } from 'vitest'
import { evenBuckets } from '../chartBuckets'

const H = 3600

describe('evenBuckets', () => {
  it('3 小时窗口 × 3 个源桶 ⇒ 每根针都有数据(不是只填末尾)', () => {
    const now = 10_000 * H
    const src = [0, 1, 2].map(i => ({
      start: now - 3 * H + i * H,
      end: now - 3 * H + (i + 1) * H,
      calls: 10,
      success_rate: 0.9,
      state: 'healthy',
      date: `h${i}`,
    }))
    const bins = evenBuckets(src, now - 3 * H, now, 24)
    expect(bins).toHaveLength(24)
    expect(bins.every(b => b.state === 'healthy')).toBe(true)
    // 每桶 10 次摊到 8 根针 ≈ 1.25(时间线性),不出现「只有末尾 3 根有数」
    expect(bins.every(b => b.calls >= 1 && b.calls <= 2)).toBe(true)
  })

  it('3 天窗口 × 3 个日桶 ⇒ 24 槽全覆盖,不出现 21 根灰针', () => {
    const now = 10_000 * H
    const src = [0, 1, 2].map(i => ({
      start: now - 3 * 24 * H + i * 24 * H,
      end: now - 3 * 24 * H + (i + 1) * 24 * H,
      calls: 24,
      success_rate: 1,
      state: 'healthy',
      date: `d${i}`,
    }))
    const bins = evenBuckets(src, now - 3 * 24 * H, now, 24)
    expect(bins.filter(b => b.state === 'unknown')).toHaveLength(0)
    expect(bins.every(b => b.calls === 3)).toBe(true)
  })

  it('缺段 = unknown 灰针(不伪装 0%)', () => {
    const now = 10_000 * H
    // 只有窗口最后 1 小时的桶
    const src = [{ start: now - H, end: now, calls: 5, success_rate: 0.5, state: 'healthy' }]
    const bins = evenBuckets(src, now - 24 * H, now, 24)
    expect(bins.filter(b => b.state === 'unknown')).toHaveLength(23)
    expect(bins[23]!.state).toBe('healthy')
  })

  it('重叠桶状态取最坏且成功率按时间加权', () => {
    const now = 10_000 * H
    const src = [
      { start: now - 2 * H, end: now - H, calls: 10, success_rate: 1, state: 'healthy' },
      { start: now - H, end: now, calls: 10, success_rate: 0, state: 'down' },
    ]
    const bins = evenBuckets(src, now - 2 * H, now, 2)
    expect(bins[0]!.state).toBe('healthy')
    expect(bins[1]!.state).toBe('down')
    expect(bins[1]!.success_rate).toBe(0)
  })

  it('非法参数 = 空集合(不造槽)', () => {
    expect(evenBuckets([], 10, 10, 24)).toEqual([])
    expect(evenBuckets([], 0, 10, 0)).toEqual([])
  })
})
