import { describe, expect, it } from 'vitest'
import { RANGE_LABEL, RANGE_ORDER, calendarRangeYmd, isRollingRange, rollingWindowEpoch } from '@/lib/ranges'
import { usageFilters, usageTzTransitionsEpoch } from '@/lib/domain/usage'

/**
 * SILICON_V1 D4/V274:时间档定义单源。
 *
 * 病根是「词面与窗口语义各写一遍」:同一份 `RANGES` 在三个消费面各写一份,
 * 而图表档写「今天」却给本地日历日窗口 —— 凌晨 1 点看只有 1 根柱有数据,
 * 业主读作「用量崩了」。本 spec 钉两条:
 *  ① 图表语境**取不到**「今天」这个词(词表里根本没有 rangeToday);
 *  ② 「近 24 小时」是**滚动窗**(now-86400..now),不是本地日历日。
 */

describe('档位单源(RANGE_LABEL / RANGE_ORDER)', () => {
  it('图表语境零「今天」档:词表不含 rangeToday', () => {
    const keys = Object.values(RANGE_LABEL)
    expect(keys).not.toContain('usageKpi.rangeToday')
    expect(RANGE_LABEL['24h']).toBe('usageKpi.range24h')
  })

  it('三消费面档位集合与展示序固定(序 = 声明序,禁重排)', () => {
    expect(RANGE_ORDER.trend).toEqual(['24h', '7d', '30d', 'month', 'custom'])
    expect(RANGE_ORDER.ranking).toEqual(['24h', '7d', '30d', '365d'])
    expect(RANGE_ORDER.billing).toEqual(['24h', '7d', '30d', 'month', 'custom'])
  })

  it('滚动档 = 仅「近 24 小时」一档(其余为自然日窗)', () => {
    expect(isRollingRange('24h')).toBe(true)
    for (const k of ['7d', '30d', '365d', 'month', 'custom'] as const) {
      expect(isRollingRange(k), `${k} 不是滚动档`).toBe(false)
    }
  })
})

describe('滚动窗与自然日窗(两条语义不混用)', () => {
  it('近 24 小时 = now-86400..now(to 排他),末桶 = 当前小时', () => {
    const nowMs = Date.UTC(2026, 9, 7, 3, 15, 0) // 凌晨 3:15 —— 正是旧「今天」档最谎的时刻
    const { from, to } = rollingWindowEpoch(nowMs)
    expect(to).toBe(Math.floor(nowMs / 1000))
    expect(to - from).toBe(86_400)
    // 旧形态同刻窗口 = 本地日历日 [00:00, 24:00) ⇒ 只有 3 小时 15 分有数据;
    // 滚动窗恒 24 小时 ⇒ 与「近 24 小时」词面同指。
    expect(to - from).toBeGreaterThan(3 * 3600)
  })

  it('自然日窗档给出本地日历日两端;滚动/自定义档不给', () => {
    const today = new Date(2026, 9, 7, 12, 0, 0)
    expect(calendarRangeYmd('7d', today)).toHaveLength(2)
    expect(calendarRangeYmd('month', today)?.[1]).toBe('2026-10-07')
    expect(calendarRangeYmd('24h', today)).toBeNull()
    expect(calendarRangeYmd('custom', today)).toBeNull()
  })

  it('usageFilters 吃 epoch 直入(滚动窗),且切换点日程走 epoch 版单源', () => {
    const nowMs = Date.UTC(2026, 9, 7, 3, 15, 0)
    const { from, to } = rollingWindowEpoch(nowMs)
    const p = usageFilters({ fromEpoch: from, toEpoch: to })
    expect(p.from).toBe(from)
    expect(p.to).toBe(to)
    // 同一区间两条腿(直调 epoch 版 vs 经 usageFilters)必须逐字节相同 = 单源
    expect(p.tz_transitions).toBe(usageTzTransitionsEpoch(from, to) || undefined)
    // 半给 = 忽略(不得出现「只钉左界」的静默半态)
    const half = usageFilters({ fromEpoch: from, dateFrom: '2026-10-01', dateTo: '2026-10-07' })
    expect(half.to).not.toBe(to)
  })
})
