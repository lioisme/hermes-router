import { describe, expect, it } from 'vitest'
import type { AdminUserAnalyticsDto } from '@/api'
import { activityRows, emailSlices, growthItems, oauthItems, ratio } from '../userAnalytics'

const dto: AdminUserAnalyticsDto = {
  days: 7,
  from: '2026-11-30',
  to: '2026-12-06',
  new_users_total: 5,
  active_users_window: 4,
  growth: [
    { date: '2026-11-30', new_users: 2, total_users: 102 },
    { date: '2026-12-06', new_users: 3, total_users: 105 },
  ],
  activity: [
    { date: '2026-11-30', active_users: 4 },
    { date: '2026-12-06', active_users: 1 },
  ],
  email: { total: 10, with_email_verified: 6, with_email_unverified: 1, without_email: 3 },
  oauth: {
    bound_users: 4,
    unbound_users: 6,
    providers: [{ provider: 'example', label: 'Example', users: 3 }],
  },
}

describe('用户分析呈现映射 (MAGNESIUM_V1 D5)', () => {
  it('增长柱 = 日 MM-DD + 当日新增(零换算)', () => {
    expect(growthItems(dto)).toEqual([
      { label: '11-30', value: 2 },
      { label: '12-06', value: 3 },
    ])
  })

  it('活跃行 = 桶日 + 去重人数', () => {
    expect(activityRows(dto)).toEqual([
      { bucket: '2026-11-30', active_users: 4 },
      { bucket: '2026-12-06', active_users: 1 },
    ])
  })

  it('邮箱三扇含未绑定,合计守恒 = total', () => {
    const slices = emailSlices(dto, { verified: '已验证', unverified: '未验证', unbound: '未绑定' })
    expect(slices.map(s => s.label)).toEqual(['已验证', '未验证', '未绑定'])
    expect(slices.reduce((a, s) => a + s.value, 0)).toBe(dto.email.total)
    expect(slices[2]!.value).toBe(3)
  })

  it('第三方柱逐平台;比率分母 0 不产 NaN', () => {
    expect(oauthItems(dto)).toEqual([{ label: 'Example', value: 3 }])
    expect(ratio(1, 0)).toBe(0)
    expect(ratio(1, 4)).toBe(0.25)
  })
})
