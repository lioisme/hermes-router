import { describe, expect, it } from 'vitest'
import { usagePointTime } from '@/lib/domain/usagePoint'
import type { UsageDayPoint, UsageHourPoint } from '@/api'

/**
 * POLONIUM_V1 D1(令③):时间桶取键单源。
 *
 * 判据成立的充要条件 = 两粒度各自正确 ∧ **旧错形态必被暴露**(敏感度负控)——
 * PLUMBUM D2 把镜像写成后端结构体字段名 `bucket`,两界面「用量明细」首列因此恒空;
 * 本 spec 的第三条用例把那个形态钉成「取键 = undefined」,使该类漂移不可能再静默。
 */
const metrics = {
  calls: 1, prompt_tokens: 2, completion_tokens: 1, total_tokens: 3,
  cached_tokens: 0, success_count: 1, error_count: 0, success_rate: 1, cost: 0,
}

describe('usagePointTime (wire 时间桶取键单源)', () => {
  it('day 点位取 `date`(wire 事实源 = reports.rs::point_json)', () => {
    const p: UsageDayPoint = { date: '2026-10-16', ...metrics }
    expect(usagePointTime(p)).toBe('2026-10-16')
  })

  it('hour 点位取 `datetime`(同出口在 hour 粒度改名)', () => {
    const p: UsageHourPoint = { datetime: '2026-10-16T03:00:00+08:00', ...metrics }
    expect(usagePointTime(p)).toBe('2026-10-16T03:00:00+08:00')
  })

  it('negative-control: 旧 `bucket` 形态 ⇒ 取键为 undefined（证明本取键器对漂移敏感）', () => {
    const drifted = { bucket: '2026-10-16', ...metrics } as unknown as UsageDayPoint
    expect(usagePointTime(drifted)).toBeUndefined()
  })
})
