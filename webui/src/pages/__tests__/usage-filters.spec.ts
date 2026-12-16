import { describe, expect, it, vi } from 'vitest'
import { mountInHost } from '../../tests/host'
import { nextTick } from 'vue'
import UsagePage from '@/pages/console/UsageAdminPage.vue'
import { t } from '@/locales'

/**
 * ORION_V1 D9 契约(用量筛选器非持久化):
 * - UsersPage「查看用量」深链 ?user_id=… 挂载消费一次(预填用户筛选);
 * - 消费后立即 router.replace({ path }) 收回路径段 —— 刷新页面回到默认值,
 *   URL 不再承载筛选状态(usage 域禁 localStorage/URL 持久化)。
 */

const replace = vi.fn()

vi.mock('vue-router', () => ({
  // UNTRITRIUM 批3 C1(WO-131 T2 令②):页面 Tab 化后 PagerBar/台账住 logs 档 ⇒ 深链
  // ?view=logs 挂载即落该 Tab(分页写回两臂的可达性前提);筛选区在 Tabs 上方,两态皆可达。
  useRoute: () => ({ params: { userId: '7' }, query: { view: 'logs' } }),
  useRouter: () => ({ replace }),
}))

/** 可断言的 API 替身(vi.hoisted 让用例能读到最后一次调用的参集)。 */
const api = vi.hoisted(() => {
  const zeroSummary = {
    calls: 0, prompt_tokens: 0, completion_tokens: 0, total_tokens: 0,
    cached_tokens: 0, success_count: 0, error_count: 0, success_rate: 0,
    active_days: 0, cost: 0, by_model: [],
  }
  return {
    usageSummary: vi.fn(async (_p: Record<string, unknown>) => zeroSummary),
    usageLogs: vi.fn(async (_p: Record<string, unknown>) => ({ logs: [], total: 0, page: 1, page_size: 20 })),
    usageDaily: vi.fn(async (_p: Record<string, unknown>) => ({ object: 'list', granularity: 'day', points: [], total: 0 })),
    usageTimeseriesRange: vi.fn(async (_p: Record<string, unknown>) => ({ object: 'list', granularity: 'day', points: [], total: 0 })),
    virtualModels: vi.fn(async () => ({ virtual_models: [], total: 0, page: 1, page_size: 100 })),
  }
})

vi.mock('@/api', async (importOriginal) => {
  const original = await importOriginal<typeof import('@/api')>()
  return {
    ...original,
    usageAdminApi: {
      ...original.usageAdminApi,
      usageSummary: api.usageSummary,
      usageLogs: api.usageLogs,
      usageDaily: api.usageDaily,
      usageTimeseriesRange: api.usageTimeseriesRange,
    },
    virtualModelsApi: { ...original.virtualModelsApi, virtualModels: api.virtualModels },
  }
})

describe('UsageAdminPage 深链消费与清参 (ORION_V1 D9)', () => {
  it('deep-link-prefills-then-clears-path: 预填 userId 后立即收回路径段', async () => {
    const wrapper = mountInHost(UsagePage, { global: { stubs: { Transition: true } } })
    await nextTick()
    // users.id 为 UUIDv7 文本(PORTAL_V3 D8),user_id 筛选按文本承载
    // (后端 AdminUsageQuery.user_id = Option<String>;数字强转会 NaN 令深链失效)。
    // UNQUADBIUM 改判:独立 UUID 框已删(139 批令⑫单搜索框),深链消费 = 统一筛选框预填
    const vm = wrapper.findComponent(UsagePage).vm as unknown as { filterUsername: string }
    expect(vm.filterUsername).toBe('7')
    // 立即清参(刷新后即默认;replace 不追加历史)
    expect(replace).toHaveBeenCalledTimes(1)
    expect(replace).toHaveBeenCalledWith({ path: '/console/usage' })
    wrapper.unmount()
  })
})

/**
 * STRATUM_V1 D2(业主要求②,否决 VANTAGE VU-03):「清除筛选」= 谓词归零,
 * **日期不设置**;而挂载预填(当天-6..当天)属另一件事,必须保留。
 * 旧实现把两者混为一谈:清筛偷偷留下 7 天窗 ⇒ 用户按「清除」看到的仍是一周数据。
 */
describe('UsageAdminPage 清除筛选语义 (STRATUM D2)', () => {
  it('挂载即预填一周窗(CREST D9 要求⑨不回退)', async () => {
    const wrapper = mountInHost(UsagePage, { global: { stubs: { Transition: true } } })
    await nextTick()
    const vm = wrapper.findComponent(UsagePage).vm as unknown as { filterFrom: string, filterTo: string }
    expect(vm.filterFrom).toMatch(/^\d{4}-\d{2}-\d{2}$/)
    expect(vm.filterTo).toMatch(/^\d{4}-\d{2}-\d{2}$/)
    wrapper.unmount()
  })

  /**
   * OSMIUM_V1 D8(业主要求⑧):全局用量的模型筛选必须与账单页同构 =
   * **显式「全部」哨兵档且为缺省选中**,不得由 placeholder 充当全选(HORIZON D6)。
   *
   * 两臂各判一层:`text()` 判「屏幕上真写着全部」(缺省态),
   * 参集判「上送侧仍是零谓词」(`virtual_model` 不得以空串出现 —— 后端
   * `resolve_vm_id_global` 对给了名字却解析不到的形态给 404,空串必须整个丢弃)。
   */
  it('模型筛选缺省 = 显式「全部」且不上送 virtual_model', async () => {
    api.usageLogs.mockClear()
    const wrapper = mountInHost(UsagePage, { global: { stubs: { Transition: true } } })
    await nextTick()
    const vm = wrapper.findComponent(UsagePage).vm as unknown as { filterModel: string }
    expect(vm.filterModel, '内部谓词必须仍是空串(V32 清除 = 归零)').toBe('')
    const trigger = wrapper.find('[data-testid="admin-usage-model-filter"]')
    expect(trigger.exists(), '模型筛选触发钮必须在位').toBe(true)
    expect(trigger.text().trim(), '缺省态屏幕上是「全部模型」而非 placeholder(WO-141 令⑫:首项禁裸「全部」)').toBe(t('adminUsage.filterAllModels'))
    const params = api.usageLogs.mock.lastCall?.[0] as Record<string, unknown>
    expect(params.virtual_model ?? '', '「全部」不得作为空参上送').toBe('')
    wrapper.unmount()
  })

  it('模型筛选 = FilterSelect:选中写回谓词、回第一页并重取', async () => {
    api.usageLogs.mockClear()
    const wrapper = mountInHost(UsagePage, { global: { stubs: { Transition: true } } })
    await nextTick()
    const vm = wrapper.findComponent(UsagePage).vm as unknown as { filterModel: string, page: number }
    vm.page = 3
    const filter = wrapper.findComponent({ name: 'FilterSelect' })
    expect(filter.exists(), '筛选行必须用统一 FilterSelect').toBe(true)
    await filter.vm.$emit('update:modelValue', 'vm-a')
    await nextTick()
    expect(vm.filterModel).toBe('vm-a')
    expect(vm.page, '筛选变更必须回第一页').toBe(1)
    await vi.waitFor(() => {
      const params = api.usageLogs.mock.lastCall?.[0] as Record<string, unknown>
      expect(params).toMatchObject({ virtual_model: 'vm-a', page: 1 })
    })
    wrapper.unmount()
  })

  it('清筛后日期为空且请求参集不含 date_from/date_to', async () => {
    api.usageLogs.mockClear()
    const wrapper = mountInHost(UsagePage, { global: { stubs: { Transition: true } } })
    await nextTick()
    const vm = wrapper.findComponent(UsagePage).vm as unknown as {
      filterFrom: string
      filterTo: string
      clearFilters: () => void
    }
    vm.clearFilters()
    await nextTick()

    expect(vm.filterFrom).toBe('')
    expect(vm.filterTo).toBe('')
    const params = api.usageLogs.mock.lastCall?.[0] as Record<string, unknown>
    expect(params).toBeTruthy()
    expect(params.date_from ?? '').toBe('')
    expect(params.date_to ?? '').toBe('')
    // 空串必须被剔除(禁落 `date_from=` 空参形态)
    expect(JSON.stringify(params)).not.toContain('date_from')
    wrapper.unmount()
  })
})

/**
 * WO-118 令⑤(分页器根修):页码/页宽载荷必须写回 state —— 旧形
 * `@update:page="reload"` 丢弃载荷,`page` ref 永不前进(点页恒拉第 1 页,
 * 全仓唯一漏写回点;后端/参数/total 全链正确)。
 */
describe('UsageAdminPage 分页器写回 (WO-118 令⑤)', () => {
  it('update:page 载荷入参 → 下一跳请求带新页码', async () => {
    api.usageLogs.mockClear()
    const wrapper = mountInHost(UsagePage, { global: { stubs: { Transition: true } } })
    await nextTick()
    const pager = wrapper.findComponent({ name: 'PagerBar' })
    expect(pager.exists()).toBe(true)
    await pager.vm.$emit('update:page', 3)
    await nextTick()
    const params = api.usageLogs.mock.lastCall?.[0] as Record<string, unknown>
    expect(params.page).toBe(3)
    wrapper.unmount()
  })

  it('update:pageSize 载荷入参 → 页宽生效且页码归 1', async () => {
    api.usageLogs.mockClear()
    const wrapper = mountInHost(UsagePage, { global: { stubs: { Transition: true } } })
    await nextTick()
    const pager = wrapper.findComponent({ name: 'PagerBar' })
    await pager.vm.$emit('update:pageSize', 50)
    await nextTick()
    const params = api.usageLogs.mock.lastCall?.[0] as Record<string, unknown>
    expect(params.page_size).toBe(50)
    expect(params.page).toBe(1)
    wrapper.unmount()
  })
})

/**
 * UNQUADTRIUM_V1(令⑧)改判:KPI tooltip 一律给**有效数据或口径**,时间窗口词退役
 * —— 133次令①的 kpiWindow/speedWindow computed 随批拆除(业主令⑧「tooltip 应当
 * 是显示有效的、有价值的数据而不是时间窗口」)。本测试反转为守卫:窗口词禁回潮。
 */
describe('UsageAdminPage KPI tooltip 有效数据化 (WO-141 令⑧)', () => {
  it('kpiWindow/speedWindow 已退役;各卡 hint 不含窗口词(累计/近 7 天)', async () => {
    const wrapper = mountInHost(UsagePage, { global: { stubs: { Transition: true } } })
    await nextTick()
    const vm = wrapper.findComponent(UsagePage).vm as unknown as {
      kpiWindow?: unknown
      speedWindow?: unknown
      kpis: Array<{ hint?: string }>
    }
    expect(vm.kpiWindow, '133次令①窗口词 computed 已随令⑧退役').toBeUndefined()
    expect(vm.speedWindow, '133次令①窗口词 computed 已随令⑧退役').toBeUndefined()
    const hints = vm.kpis.map(k => k.hint ?? '')
    // GZIP_METRIC_RETIRE_V1:理论 GZIP 卡退役;峰值请求并入请求数 tooltip(10 - 1 = 9)
    expect(hints.length, '九卡齐(峰值请求并入请求数 tooltip)').toBe(9)
    for (const h of hints) {
      expect(h.includes('累计'), 'hint 禁「累计」窗口词').toBe(false)
      expect(h.includes('近 7 天'), 'hint 禁「近 7 天」窗口词').toBe(false)
    }
    wrapper.unmount()
  })
})
