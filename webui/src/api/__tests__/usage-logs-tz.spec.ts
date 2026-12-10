import type { InternalAxiosRequestConfig } from 'axios'
import { beforeEach, describe, expect, it } from 'vitest'
import { http } from '../http'
import { gatewayApi, usageAdminApi } from '../index'
import { usageFilters } from '@/lib/domain/usage'

/**
 * IRIDIUM D1(业主要求①:账单选「今天」列表为空)。
 *
 * 根因不在页面、不在后端,而在 API 边界:`usageLogs` 曾以逐键白名单重序列化查询参数,
 * 把 `usageFilters()` 恒附的 `tz_offset_minutes` 丢掉 ⇒ 后端按 UTC 日界切「今天」,
 * 东八区凌晨的真实调用全部落在窗口之前(且该时段被查询窗口整体还在未来)= 恒 0 行。
 *
 * 页级用例全部 mock 在 `gatewayApi` **之上**,结构上观察不到 URL ⇒ 本用例是唯一判据,
 * 故必须在这一层以真实 axios adapter 取证(aplus `api/__tests__/http.spec.ts` 同法)。
 */
const requestedUrls: string[] = []

http.defaults.adapter = async (config: InternalAxiosRequestConfig) => {
  requestedUrls.push(config.url ?? '')
  return {
    data: { object: 'list', data: [], total: 0, page: 1, page_size: 20 },
    status: 200,
    statusText: 'OK',
    headers: {},
    config,
  }
}

beforeEach(() => requestedUrls.splice(0))

describe('用量明细查询参数贯通(IRIDIUM D1)', () => {
  it('账单「今天」预置窗请求必须携带 tz_offset_minutes', async () => {
    // 与 BillingPage 完全同构的入参构造(单源 usageFilters)
    await gatewayApi.usageLogs(usageFilters({ dateFrom: '2026-09-24', dateTo: '2026-09-24' }))

    const url = requestedUrls[0] ?? ''
    const params = new URL(url, 'http://local').searchParams
    // SELENIUM_V1 D6(V178):界 = epoch 整数秒,单日窗 = [本地零点, 次日零点) 半开
    const from = Number(params.get('from'))
    const to = Number(params.get('to'))
    expect(Number.isInteger(from) && from > 0, `from 必须是 epoch 整数秒: ${url}`).toBe(true)
    expect(to - from, '单日窗右界必须是次日零点(排他),跨度恰 86400s').toBe(86_400)
    expect(url, 'tz 参数丢失 = 后端按 UTC 切桶 = 业主所见空列表').toContain('tz_offset_minutes=')
  })

  it('偏移值随浏览器时区派生,且日期/分页参数一并透传', async () => {
    await gatewayApi.usageLogs({
      virtual_model: 'gpt-test',
      from: 1_756_675_200,
      to: 1_758_451_200,
      tz_offset_minutes: 480,
      page: 2,
      page_size: 50,
    })

    const params = new URL(requestedUrls[0]!, 'http://local').searchParams
    expect(params.get('tz_offset_minutes')).toBe('480')
    expect(params.get('virtual_model')).toBe('gpt-test')
    expect(params.get('page')).toBe('2')
    expect(params.get('page_size')).toBe('50')
  })

  it('axios 层不得把未知/空参拼进查询串(qs 剔除语义维持)', async () => {
    await gatewayApi.usageLogs({ from: 1_758_691_200, virtual_model: '', page: undefined })
    const url = requestedUrls[0] ?? ''
    expect(url).not.toContain('virtual_model=')
    expect(url).not.toContain('page=')
    expect(url).toContain('from=1758691200')
  })

  it('扫描器自证:adapter 确实拦截了 http 实例(否则本文件空转)', async () => {
    await http.get('/__probe__')
    expect(requestedUrls, '未捕获任何请求 = 上面三条断言全部无效').toContain('/__probe__')
  })
})

/**
 * STACK_V1 DA-04：`tz_transitions` 走的是**同一根绳子**。
 *
 * 管理端报表函数至今仍是逐键白名单重序列化(IRIDIUM D1 的根因形态在这里没被整链根除),
 * 新参数只要有一处忘了抄就静默降级成单偏移 —— 而症状是「日界差一小时」,
 * 没人会怀疑到参数丢了。故逐函数点验,不是「有一处带上就行」。
 */
describe('切换点日程贯通管理端报表轨 (DA-04)', () => {
  const snake = {
    from: 1_774_566_000,
    to: 1_774_938_000,
    tz_offset_minutes: 60,
    tz_transitions: '1774566000:60,1774746000:120',
  }
  const calls: Array<[string, () => unknown]> = [
    ['usageSummary', () => usageAdminApi.usageSummary(snake)],
    ['usageDaily', () => usageAdminApi.usageDaily(snake)],
    [
      'usageTimeseriesRange',
      () => usageAdminApi.usageTimeseriesRange({
        granularity: 'day',
        from: snake.from,
        to: snake.to,
        tzOffsetMinutes: snake.tz_offset_minutes,
        tzTransitions: snake.tz_transitions,
      }),
    ],
    ['usageLogs', () => usageAdminApi.usageLogs(snake)],
  ]

  for (const [name, call] of calls) {
    it(`${name} 的查询串必须带上 tz_transitions`, async () => {
      requestedUrls.splice(0)
      await call()
      const url = requestedUrls[0] ?? ''
      const params = new URL(url, 'http://local').searchParams
      expect(
        params.get('tz_transitions'),
        `参数被白名单丢掉 = 静默退回单偏移 = 日界错一小时；实际请求: ${url}`,
      ).toBe('1774566000:60,1774746000:120')
      expect(params.get('tz_offset_minutes')).toBe('60')
    })
  }
})
