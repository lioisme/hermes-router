import { describe, expect, it } from 'vitest'
import { parseBucket, pickAxisTicks } from '@/lib/domain/trend'
import { formatAxisDay, formatAxisHour, localYmd } from '@/lib/format'

/**
 * LUMEN_V1 D2(业主要求①:趋势板块 X 轴时间重叠显示)。
 *
 * 旧形态把刻度交回 unovis/d3:`scaleLinear`(epoch-ms 域)+ `num-ticks` ⇒ `ticks(n)`
 * 给的是「毫秒数值轴上的整数量级步长」。7 天窗 domain ≈5.18e8ms 被 nice 到 1e8ms
 * (≈27.8h),相邻刻度因此可落同一日历日,`formatAxisDay` 打出两个 `9/16` = 重字。
 * 本件锁死新契约的三条判据:刻度必须是**真实桶**、标签必须**唯一**、含末桶。
 */

/** 近 n 天的日桶(本地零点 epoch ms,与 parseBucket 同口径) */
function dayBuckets(n: number, end = new Date()): number[] {
  return Array.from({ length: n }, (_, i) => {
    const d = new Date(end)
    d.setDate(end.getDate() - (n - 1 - i))
    return parseBucket(localYmd(d))
  })
}

const dayLabel = (v: number) => formatAxisDay(new Date(v))
const hourLabel = (v: number) => formatAxisHour(new Date(v))

describe('pickAxisTicks (LUMEN D2)', () => {
  it('ticks-are-real-buckets: 刻度恒为输入桶的子集(不可能落在非桶时刻)', () => {
    const buckets = dayBuckets(90)
    const out = pickAxisTicks(buckets, dayLabel, 720)
    expect(out.length).toBeGreaterThan(0)
    expect([...new Set(out)].every(v => buckets.includes(v))).toBe(true)
  })

  it('labels-unique-at-default-window: 7 天窗(业主缺省)零重字', () => {
    const buckets = dayBuckets(7)
    const out = pickAxisTicks(buckets, dayLabel, 560)
    const labels = out.map(dayLabel)
    expect(new Set(labels).size).toBe(labels.length)
    // 全桶即出(7 ≤ 560/(4*8+16)=11),首末桶都在
    expect(out).toEqual(buckets)
  })

  it('short-window-no-dup-pairs: 短窗实测重字档(2–5 天)归零', () => {
    // 对照实测(d3-scale `scaleLinear.ticks(min(8,max(2,N)))`,epoch-ms 域):
    //   N=2 → 2 刻度 1 对重字;N=3 → 4 刻度 2 对;N=4 → 6 刻度 3 对;N=5 → 7 刻度 3 对。
    // 刻度即数据点 ⇒ 每枚标签各占一日,重字在构造上不可达。
    for (const n of [2, 3, 4, 5]) {
      const buckets = dayBuckets(n)
      const labels = pickAxisTicks(buckets, dayLabel, 560).map(dayLabel)
      expect(new Set(labels).size, `N=${n}`).toBe(labels.length)
      expect(labels.length).toBeLessThanOrEqual(n)
    }
  })

  it('hour-view-slots-fit-label-width: 小时粒度按标签实占收敛刻度数', () => {
    // 旧形态实测:560px / 8 枚 = 70px 槽,而 `9/22 03:46` 标签需 ≈104px ⇒ 物理压盖。
    const start = dayBuckets(1)[0]!
    const buckets = Array.from({ length: 24 }, (_, i) => start + i * 3_600_000)
    const out = pickAxisTicks(buckets, hourLabel, 560)
    const slotPx = 560 / out.length
    const widest = Math.max(...out.map(v => hourLabel(v).length)) * 8 + 16
    expect(slotPx).toBeGreaterThanOrEqual(widest)
  })

  it('labels-unique-at-hour-granularity: 24 小时桶 + 长标签亦零重字', () => {
    const start = dayBuckets(1)[0]!
    const buckets = Array.from({ length: 24 }, (_, i) => start + i * 3_600_000)
    const out = pickAxisTicks(buckets, hourLabel, 560)
    expect(new Set(out.map(hourLabel)).size).toBe(out.length)
    expect(out.length).toBeLessThan(buckets.length)
    expect(out[out.length - 1]).toBe(buckets[23])
  })

  it('thins-monotonically-and-always-keeps-last: 宽→窄刻度数单调不增且恒含末桶', () => {
    const buckets = dayBuckets(180)
    const wide = pickAxisTicks(buckets, dayLabel, 1600)
    const narrow = pickAxisTicks(buckets, dayLabel, 320)
    expect(narrow.length).toBeLessThanOrEqual(wide.length)
    for (const out of [wide, narrow]) {
      expect(out[out.length - 1]).toBe(buckets[179])
      // 相邻刻度不得挤在同一像素槽内(留白常量下限 = 单标签槽宽)
      const gaps = out.slice(1).map((v, i) => v - out[i]!)
      expect(Math.min(...gaps)).toBeGreaterThanOrEqual(86_400_000)
    }
  })

  it('empty-and-non-finite-safe: 空序列 / NaN 桶不炸且不产刻度', () => {
    expect(pickAxisTicks([], dayLabel, 560)).toEqual([])
    expect(pickAxisTicks([Number.NaN], dayLabel, 560)).toEqual([])
  })
})
