import { describe, expect, it, vi } from 'vitest'
import { mountInHost } from '@/tests/host'
import { nextTick } from 'vue'
import UsagePage from '@/pages/UsagePortalPage.vue'
import { detailRangeYmd } from '@/lib/format'
import { t } from '@/locales'

/**
 * VANTAGE_V1 D1 契约(业主要求①:用量总览的用量明细仅最近一周,且不纵向滑动):
 * - 明细板块取数窗口 = `detailRangeYmd()`(今天向前共 7 天,日期算术单源);
 * - 明细表**不得**再被高度上限容器包裹(`max-h-*`)⇒ 零纵向滚动条;
 * - KPI 口径 = 全期累计(WO-123 令③废除「近 30 天」),与热力图 52 周是各自板块口径。
 */

vi.mock('@/api', async (importOriginal) => {
  const original = await importOriginal<typeof import('@/api')>()
  return {
    ...original,
    gatewayApi: {
      ...original.gatewayApi,
      usageSummaryRange: vi.fn(async () => ({
        calls: 0, prompt_tokens: 0, completion_tokens: 0, total_tokens: 0,
        cached_tokens: 0, success_count: 0, error_count: 0, success_rate: 0,
        active_days: 0, cost: 0, by_model: [],
      })),
      usageDaily: vi.fn(async (f?: Record<string, number | string | undefined>) => {
        // 夹具 = 上游按窗口返回:给了 date_from 就只返回该窗内的日子
        // (与后端 `normalize_range` 语义一致),使「明细行数 ≤ 7」成为真断言而非镜像。
        // 夹具日历必须**相对今天**生成:旧形态钉死 2026-09-01..30,一旦跨过
        // 月界(实测 09-30 23:5x 绿、10-01 00:5x 红 = 7 天窗里只剩 6 个九月日),
        // 「明细行数 = 7」判的就不再是版面契约而是跑测试的日期。
        const localDay = (back: number) => {
          const d = new Date()
          d.setDate(d.getDate() - back)
          return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`
        }
        const localDayReverse = (epoch: number) => {
          const d = new Date(epoch * 1000)
          return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`
        }
        const all = Array.from({ length: 30 }, (_, i) => localDay(29 - i))
        // SELENIUM_V1 D6(V178):界 = epoch 秒(本地日零点位)⇒ 夹具按界反推日历日
        const dayOf = (epoch?: number | string) => (typeof epoch === 'number' ? localDayReverse(epoch) : undefined)
        const from = dayOf(f?.from) ?? all[0] ?? ''
        const to = dayOf(f?.to) ?? all.at(-1) ?? ''
        return {
          object: 'list', granularity: 'day', total: 0,
          points: all.filter(d => d >= from && d <= to).map(date => ({
            // POLONIUM_V1 D1:夹具按**真 wire** 造数(`date`;旧夹具按错镜像造 `bucket`
            // ⇒ 自证循环恒绿,见审计 UD-05/NE-09)
            date,
            calls: 1, prompt_tokens: 2, completion_tokens: 1, total_tokens: 3,
            cached_tokens: 0, success_count: 1, error_count: 0, success_rate: 1, cost: 0,
          })),
        }
      }),
    },
  }
})

vi.mock('@/stores/session', () => ({
  useSessionStore: () => ({ fetchMe: vi.fn(async () => ({})) }),
}))

function mountPage(stubHeatmap = false) {
  return mountInHost(UsagePage, {
    global: {
      // POLONIUM_V1 D1(UD-06):热力图**不 stub** —— 旧 spec 把它 stub 掉,恰好遮蔽了
      // `activity.ts::aggregateByDay` 对 `undefined` 调 `.slice` 的 TypeError(令① 板块空白)。
      stubs: { Transition: true, UsageTrendCard: true, RouterLink: true, ...(stubHeatmap ? { ActivityHeatmap: true } : {}) },
    },
  })
}

describe('UsagePortalPage 用量明细板块 (VANTAGE_V1 D1)', () => {
  it('detail-derives-from-single-daily-request: 明细由 52 周序列派生,零第二请求', async () => {
    const { gatewayApi } = await import('@/api')
    const call = gatewayApi.usageDaily as unknown as { mock: { calls: unknown[][] } }
    call.mock.calls.length = 0
    const wrapper = mountPage()
    await nextTick()
    const seen = call.mock.calls.map(a => a[0] as Record<string, number | undefined>)
    // AMERICIUM D11(令⑩):旧形态对同一窗口再发一次 7 天请求;现只有 52 周热图一条。
    expect(seen).toHaveLength(1)
    expect(typeof seen[0]?.from).toBe('number')
    expect(typeof seen[0]?.to).toBe('number')
    expect(detailRangeYmd().from.length).toBe(10)
    wrapper.unmount()
  })

  it('detail-table-has-no-vertical-scroll-container: 明细表零高度上限容器', async () => {
    const wrapper = mountPage()
    // 明细卡渲染依赖首载数据落地(骨架 → 表格);VTU 的 find() 在未命中时是
    // 一次性错误包装,必须在等待回调内**重复查询**当前 DOM。
    await vi.waitFor(() =>
      expect(wrapper.find('[data-testid="usage-detail"]').exists()).toBe(true))
    const detail = wrapper.find('[data-testid="usage-detail"]')
    expect(wrapper.html()).not.toContain('max-h-')
    expect(detail.attributes('class') ?? '').not.toMatch(/max-h|overflow-auto/)
    // 上游按窗口返回 ⇒ 明细行数 = 7(业主口径「仅最近一周」的行数侧证据)
    expect(detail.findAll('tbody tr').length).toBe(7)
    wrapper.unmount()
  })

  /**
   * POLONIUM_V1 D1(令③ / 审计 UD-04/UD-07):**首格是时间**且形如 `YYYY-MM-DD`。
   * 旧判据只数行数 —— 空单元格的行同样 `toBeVisible`,故七行全空也能全绿。
   */
  it('detail-first-cell-is-iso-date: 明细首列 = 真 wire 的 `date` 且形如 ISO 日', async () => {
    const wrapper = mountPage()
    await vi.waitFor(() =>
      expect(wrapper.find('[data-testid="usage-detail"] tbody tr').exists()).toBe(true))
    const cell = wrapper.find('[data-testid="usage-detail"] tbody tr td')
    const text = cell.text()
    expect(text, '首格不得为空(旧 bucket 形态恒空)').not.toBe('')
    expect(text).toMatch(/^\d{4}-\d{2}-\d{2}$/)
    wrapper.unmount()
  })

  /**
   * **敏感度负控**(判据成立的充要条件 = 干净绿 ∧ 注入必红):把上游换成
   * `bucket` 旧形态(PLUMBUM D2 错镜像),首格必须变空 —— 证明上一条断言真的
   * 拦得住该类漂移,而不是「恰好今天有数据」。
   */
  it('negative-control: 旧 bucket 形态 ⇒ 首格必空（上一条断言的敏感度自证）', async () => {
    const { gatewayApi } = await import('@/api')
    const mocked = gatewayApi.usageDaily as unknown as {
      getMockImplementation: () => unknown
      mockImplementation: (fn: unknown) => void
    }
    const original = mocked.getMockImplementation()
    mocked.mockImplementation(async () => ({
      object: 'list', granularity: 'day', total: 1,
      points: [{
        bucket: '2026-10-01',
        calls: 1, prompt_tokens: 1, completion_tokens: 0, total_tokens: 1,
        cached_tokens: 0, success_count: 1, error_count: 0, success_rate: 1, cost: 0,
      }],
    }))
    try {
      // 本用例刻意 stub 热力图:缺键同时会让热力图抛错,而本用例只证「明细首格」的敏感度。
      // AMERICIUM D11:明细改由同一序列按 `date` 过滤 ⇒ 旧 `bucket` 形态被过滤为零行,
      // 呈现中性空态(比「一行空首格」更强:畸形点不进表)。
      const wrapper = mountPage(true)
      await vi.waitFor(() =>
        expect(wrapper.text()).toContain(t('usageKpi.empty')))
      expect(wrapper.find('[data-testid="usage-detail"] tbody tr').exists()).toBe(false)
      wrapper.unmount()
    } finally {
      mocked.mockImplementation(original as never)
    }
  })

  /**
   * POLONIUM_V1 D1 令① 连带面:活跃度热力图**真挂载**零控制台错误。
   * 旧 spec 用 `ActivityHeatmap: true` 遮蔽了 `row.date.slice` 的 TypeError。
   */
  it('activity-heatmap-mounts-without-console-error: 活跃度真挂载零 console.error', async () => {
    const errors: unknown[] = []
    const spy = vi.spyOn(console, 'error').mockImplementation((...a: unknown[]) => { errors.push(a) })
    try {
      const wrapper = mountPage()
      await vi.waitFor(() =>
        expect(wrapper.find('[data-testid="usage-detail"] tbody tr').exists()).toBe(true))
      await nextTick()
      expect(errors, `控制台错误: ${JSON.stringify(errors)}`).toHaveLength(0)
      wrapper.unmount()
    } finally {
      spy.mockRestore()
    }
  })
})
