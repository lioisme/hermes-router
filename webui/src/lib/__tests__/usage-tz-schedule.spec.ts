import { describe, expect, it } from 'vitest'
import { usageTzTransitions } from '@/lib/domain/usage'

/**
 * STACK_V1 DA-04（P3）：切换点日程的枚举器。
 *
 * 缺陷：`tz_offset_minutes` 是**一个瞬时**的偏移，套整段区间时，区间一跨夏令时切换,
 * 前后半段的本地日界与小时桶就统一错一小时（pt/en/ja/ko 用户每年两次命中）。
 *
 * `offsetAt` 可注入 ⇒ 判据与宿主时区无关：这里造一把「北半球式」假时区
 * （冬 +01:00 / 夏 +02:00，切换点 2026-03-29T01:00Z 与 2026-10-25T01:00Z），
 * 测的是**枚举与二分定位算术**，不是本机钟。真时区那一侧由后端 `TzRules` 用例与
 * `usage-logs-tz.spec`（参数真的落到 URL）合起来覆盖。
 */
const SPRING = Date.parse('2026-03-29T01:00:00Z') / 1000
const AUTUMN = Date.parse('2026-10-25T01:00:00Z') / 1000
const lisbonish = (d: Date) => {
  const t = d.getTime() / 1000
  return t >= SPRING && t < AUTUMN ? 120 : 60
}
/** 首项的 epoch = 实现自己算的「本地挂钟零点」⇒ 与宿主时区无关的**等式**成立 */
const startOf = (ymd: string) => Date.parse(`${ymd}T00:00:00`) / 1000

describe('切换点日程枚举 (DA-04)', () => {
  it('两侧界缺一侧 = 不上送（无界区间不做无界采样）', () => {
    expect(usageTzTransitions(undefined, '2026-03-31', 60, lisbonish)).toBe('')
    expect(usageTzTransitions('2026-03-27', undefined, 60, lisbonish)).toBe('')
    expect(usageTzTransitions('', '', 60, lisbonish)).toBe('')
  })

  it('全程同一偏移且与基准相同 = 不上送（与单偏移语义等价，少一枚参数）', () => {
    expect(usageTzTransitions('2026-01-05', '2026-01-06', 60, lisbonish)).toBe('')
    expect(usageTzTransitions('2026-06-05', '2026-06-06', 120, lisbonish)).toBe('')
  })

  it('夏令时内开台查冬季区间：首项钉住当时生效的偏移（这就是旧契约算错的那一支）', () => {
    const out = usageTzTransitions('2026-01-05', '2026-01-06', 120, lisbonish)
    expect(out).toBe(`${startOf('2026-01-05')}:60`)
    // 旧契约（只有 tz_offset_minutes=120）会把这一天的日界整体推后一小时
    expect(out.split(':')[1], '偏移必须是冬季的 60').toBe('60')
  })

  it('跨春季切换：两点日程，切换点被二分定位到**秒**', () => {
    const steps = usageTzTransitions('2026-03-27', '2026-03-31', 60, lisbonish).split(',')
    expect(steps).toHaveLength(2)
    expect(steps[0]).toBe(`${startOf('2026-03-27')}:60`)
    // 采样本征 6 小时一步 ⇒ 二分必须回到真切换瞬时，容不得量化误差
    expect(steps[1]).toBe(`${SPRING}:120`)
  })

  it('跨两次切换的整年区间：三点日程、严格升序、偏移交替', () => {
    const ats: number[] = []
    const offs: number[] = []
    for (const s of usageTzTransitions('2026-01-01', '2026-12-31', 60, lisbonish).split(',')) {
      const [at, off] = s.split(':')
      ats.push(Number(at))
      offs.push(Number(off))
    }
    expect(offs, '偏移交替 = 日程不是把同一个值抄三遍').toEqual([60, 120, 60])
    // 首项 epoch 随宿主时区(本地挂钟零点)，两个切换瞬时是 UTC 常量 ⇒ 只比尾部
    expect(ats.slice(1), '切换点必须被定位到秒').toEqual([SPRING, AUTUMN])
    expect([...ats].sort((a, b) => a - b), 'epoch 必须严格升序').toEqual(ats)
  })

  it('切换正好落在区间最后一格也要出项（否则尾段日界仍是错的）', () => {
    // 区间终点 = 切换后一小时：采样栅格走到切换前停下，尾部补探一次才抓得到
    const to = '2026-03-29'
    const out = usageTzTransitions('2026-03-28', to, 60, lisbonish).split(',')
    expect(out[out.length - 1]).toBe(`${SPRING}:120`)
  })

  it('后端契约上限：切换点超过 8 段宁可不上送（400 不是用户该看到的）', () => {
    // 每 12 小时翻一次次的病态时区（真实世界不存在，用来压上限分支）
    let flip = 0
    const crazy = (d: Date) => {
      flip = Math.floor(d.getTime() / 1000 / 43_200) % 2 === 0 ? 60 : 120
      return flip
    }
    expect(usageTzTransitions('2026-01-01', '2026-03-01', 60, crazy)).toBe('')
  })
})
