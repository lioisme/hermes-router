import { describe, expect, it, vi } from 'vitest'
import { mount } from '@vue/test-utils'
import { nextTick } from 'vue'
import UsageTrendCard from '@/components/app/UsageTrendCard.vue'
import TrendChart from '@/components/app/TrendChart.vue'
import TrendSeriesLegend from '@/components/app/TrendSeriesLegend.vue'
import { t } from '@/locales'
import { gatewayApi } from '@/api'
import { cacheHitRate, toTrendRows, uncachedInput } from '@/lib/domain/trend'

/**
 * WO-141 令⑨ + T2 契约:
 * - 请求数 / Token 用量视图 = **模型维**(groupBy=model 分组轨,Top5+其它;
 *   切视图只换 metric,零重取);单模型也出模型图例;
 * - 成功率视图 = 单值双线(请求成功率 + 缓存命中率,轴域钉 [0,100],payload
 *   原始 0..1 → tooltip formatPercent;无流量桶 calls=0 置 null 断线,TRD-05);
 * - 分组轨失败 ⇒ 显式错误叠加,不得回退单值轨伪装成正常图表;
 * - chartConfig 原位换键(视图内多键),引用稳定(ATLAS D1 componentToString 契约);
 * - 图形语言 = ATLAS 基线:外侧 formatAxisQty 单位轨(禁负 tickPadding)、
 *   margin {8,8,4,8} + autoMargin 缺省、X 轴 show-grid、h-64;渐变面积仅单线视图;
 * - 切视图零重取(取数与视图解耦,SPECTRUM D5 不回退);
 * - 自定义档挂载即预填今天..今天(AURORA D6/AURUM D12);
 * - blank 相位图表常驻 + 空态叠加(ATLAS D3)。
 *
 * Token 四指标单值轨的 symlog 断言仍直挂 `TrendChart`(无分组消费方契约)。
 * Unovis 渲染依赖 ResizeObserver/jsdom 不可得的布局,故 mock @unovis/vue 为
 * 惰性哑组件;ChartCrosshair/ChartTooltip 由 ui/chart 桶导出,一并打桩。
 */

vi.mock('@unovis/vue', () => {
  type Slots = Record<string, (() => unknown) | undefined>
  const stub = (name: string, props: string[] = []) => ({
    name,
    props,
    setup: (_: unknown, { slots }: { slots: Slots }) => () => slots.default?.(),
  })
  return {
    VisXYContainer: stub('VisXYContainer', ['data', 'margin', 'autoMargin', 'yDomain']),
    VisArea: stub('VisArea', ['color']),
    VisLine: stub('VisLine', ['x', 'y', 'color', 'lineWidth']),
    // URANIUM D9:TrendSeriesLegend 改用引擎图例(VisBulletLegend) ⇒ 白名单随动
    VisBulletLegend: stub('VisBulletLegend', ['items', 'labelClassName']),
    // LUMEN D2:刻度改由 `tickValues`(真实桶)+ `tickTextHideOverlapping`(兜底)驱动,
    // 白名单必须随动,否则新 prop 落到 attrs 而非 props,卡片级契约不可观测。
    VisAxis: stub('VisAxis', ['type', 'tickFormat', 'numTicks', 'tickValues', 'tickTextHideOverlapping', 'tickSize', 'tickPadding', 'tickLine', 'domainLine', 'gridLine', 'showGrid']),
  }
})

vi.mock('@/components/ui/chart', async (importOriginal) => {
  const original = await importOriginal<typeof import('@/components/ui/chart')>()
  return { ...original, ChartCrosshair: { name: 'ChartCrosshair', template: '<div />' }, ChartTooltip: { name: 'ChartTooltip', template: '<div />' } }
})

vi.mock('@/api', async (importOriginal) => {
  const original = await importOriginal<typeof import('@/api')>()
  const grouped = (granularity: 'day' | 'hour') => ({
    object: 'list' as const,
    granularity,
    group_by: 'model' as const,
    models: ['gpt-test'],
    points: [
      { date: '2026-01-01', model: 'gpt-test', calls: 3, total_tokens: 30 },
      { date: '2026-01-02', model: 'gpt-test', calls: 4, total_tokens: 40 },
    ],
    total: 2,
  })
  return {
    ...original,
    gatewayApi: {
      ...original.gatewayApi,
      usageSeries: vi.fn(async (range: { granularity?: 'day' | 'hour', groupBy?: 'model' }) => (
        range?.groupBy === 'model'
          ? grouped(range.granularity ?? 'day')
          : { object: 'list' as const, granularity: range?.granularity ?? 'day', points: [], total: 0 }
      )),
    },
  }
})

async function mountCard() {
  const wrapper = mount(UsageTrendCard, { global: { stubs: { Card: false, Transition: true } } })
  await nextTick()
  return wrapper
}

type VmWithView = { view: string }
type TrendChartVm = { chartConfig: Record<string, unknown> }

function trendChart(wrapper: Awaited<ReturnType<typeof mountCard>>) {
  return wrapper.findComponent({ name: 'TrendChart' })
}

async function setView(wrapper: Awaited<ReturnType<typeof mountCard>>, v: string) {
  ;(wrapper.vm as unknown as VmWithView).view = v
  await nextTick()
  await nextTick()
}

function dateStr(offsetDays: number): string {
  const d = new Date()
  d.setDate(d.getDate() + offsetDays)
  const y = d.getFullYear()
  const m = String(d.getMonth() + 1).padStart(2, '0')
  const day = String(d.getDate()).padStart(2, '0')
  return `${y}-${m}-${day}`
}

/** 等图表进入 ready/blank 常驻相位(VisXYContainer 已挂载) */
async function waitForChart(wrapper: Awaited<ReturnType<typeof mountCard>>) {
  await vi.waitFor(() => {
    expect(wrapper.findComponent({ name: 'VisXYContainer' }).exists()).toBe(true)
  })
}

describe('UsageTrendCard (PINNACLE_V1 D7 three views)', () => {
  it('default-view-requests-model-series: 缺省请求数视图 = 模型线 + 单模型图例', async () => {
    const wrapper = await mountCard()
    await waitForChart(wrapper)
    expect((wrapper.vm as unknown as VmWithView).view).toBe('requests')
    // 默认分组轨仅一个模型:线键 = 模型名(不再是「请求数→请求数」)
    expect(Object.keys((trendChart(wrapper).vm as unknown as TrendChartVm).chartConfig)).toEqual(['gpt-test'])
    expect(wrapper.findComponent({ name: 'ModelTrendLegend' }).exists()).toBe(true)
    expect(wrapper.text()).toContain('gpt-test')
  })

  it('view-config-in-place-multi-key-stable-reference: 切视图原位换键且引用稳定', async () => {
    const wrapper = await mountCard()
    await waitForChart(wrapper)
    const configA = (trendChart(wrapper).vm as unknown as TrendChartVm).chartConfig
    expect(Object.keys(configA)).toEqual(['gpt-test'])
    await setView(wrapper, 'successRate')
    const configB = (trendChart(wrapper).vm as unknown as TrendChartVm).chartConfig
    expect(configB).toBe(configA) // 同一 reactive 引用(componentToString 捕获随动)
    expect(Object.keys(configB)).toEqual(['success_rate', 'cache_hit_rate'])
    await setView(wrapper, 'tokens')
    // 请求数/Token 两档的分析对象同为模型:键集 = 模型名(metric 只换取值器)
    expect(Object.keys((trendChart(wrapper).vm as unknown as TrendChartVm).chartConfig))
      .toEqual(['gpt-test'])
  })

  it('line-count-per-view: 模型单线 / 成功率双线;图例按视图切换', async () => {
    const wrapper = await mountCard()
    await waitForChart(wrapper)
    expect(wrapper.findAllComponents({ name: 'VisLine' })).toHaveLength(1)
    expect(wrapper.findAllComponents({ name: 'VisArea' })).toHaveLength(1)
    // 单模型也出模型图例(业主读的是「模型 + 对应量」)
    expect(wrapper.findComponent({ name: 'ModelTrendLegend' }).exists()).toBe(true)
    await setView(wrapper, 'successRate')
    expect(wrapper.findAllComponents({ name: 'VisLine' })).toHaveLength(2)
    expect(wrapper.findAllComponents({ name: 'VisArea' })).toHaveLength(0)
    // 图外色点行(D7·R6):多线单值视图呈现
    expect(wrapper.findComponent({ name: 'TrendSeriesLegend' }).exists()).toBe(true)
    await setView(wrapper, 'tokens')
    // Token 视图 = 模型维单线(默认一个模型),不再回退四指标单值线集
    expect(wrapper.findAllComponents({ name: 'VisLine' })).toHaveLength(1)
    expect(wrapper.findAllComponents({ name: 'VisArea' })).toHaveLength(1)
    expect(wrapper.html()).toContain('fillUsageHubTrend')
  })

  it('success-rate-view-pinned-domain-and-percent-axis: [0,100] 钉域 + 百分号刻度', async () => {
    const wrapper = await mountCard()
    await waitForChart(wrapper)
    await setView(wrapper, 'successRate')
    const container = wrapper.findComponent({ name: 'VisXYContainer' })
    expect(container.props('yDomain')).toEqual([0, 100])
    const axes = wrapper.findAllComponents({ name: 'VisAxis' })
    const yAxis = axes.find(a => a.props('type') === 'y')
    const fmt = yAxis!.props('tickFormat') as (v: number) => string
    expect(fmt(95)).toBe('95%')
  })

  it('tokens-view-model-metric-values: 模型维 Token = total_tokens 原值(线性共轴)', async () => {
    const wrapper = await mountCard()
    await waitForChart(wrapper)
    await setView(wrapper, 'tokens')
    const lines = wrapper.findAllComponents({ name: 'VisLine' })
    expect(lines).toHaveLength(1)
    const y = lines[0]!.props('y') as (p: Record<string, number>) => number | null
    // 分组轨不做 symlog 变换:绘制值 = 原值(metric 切到 total_tokens)
    expect(y({ 'gpt-test': 1_250_000 } as never)).toBe(1_250_000)
    const axes = wrapper.findAllComponents({ name: 'VisAxis' })
    const yAxis = axes.find(a => a.props('type') === 'y')
    const fmt = yAxis!.props('tickFormat') as (v: number) => string
    expect(fmt(1_500_000)).toBe('1.5M')
    expect(fmt(0)).toBe('0')
  })

  it('trend-series-legend-prefers-model-label: 图例不再回退到 i18n 指标名', () => {
    const wrapper = mount(TrendSeriesLegend, {
      props: {
        series: [{
          key: 'gpt-x',
          label: 'usageKpi.kpiRequests',
          modelLabel: 'gpt-x',
          color: 'var(--chart-1)',
          value: () => 0,
        }],
      },
    })
    const items = wrapper.findComponent({ name: 'VisBulletLegend' }).props('items') as Array<{ name: string }>
    expect(items).toEqual([{ name: 'gpt-x', color: 'var(--chart-1)' }])
    expect(items[0]!.name).not.toBe(t('usageKpi.kpiRequests'))
  })

  it('cache-hit-rate-derivation: cached/prompt 单源口径 + 零分母安全 + 无流量 null', () => {
    const p = { date: 'x', calls: 1, prompt_tokens: 8, completion_tokens: 1, total_tokens: 9, cached_tokens: 2, success_count: 1, error_count: 0, success_rate: 1, cost: 0 }
    expect(cacheHitRate(p)).toBe(0.25)
    expect(cacheHitRate({ ...p, prompt_tokens: 0 })).toBe(0)
    // TRD-05:空桶(calls=0)= 无流量 → null 断线,不再画 0%
    expect(cacheHitRate({ ...p, calls: 0 })).toBeNull()
    // HORIZON D9:uncached_input 派生列单源物化进 TrendRow(8 − 2 = 6)
    expect(uncachedInput(p)).toBe(6)
    expect(toTrendRows([p])[0]!.cache_hit_rate).toBe(0.25)
    expect(toTrendRows([p])[0]!.uncached_input).toBe(6)
  })

  it('no-traffic-bucket-breaks-success-rate-line: 空桶断线 + 有流量照常画点(TRD-05)', async () => {
    const wrapper = await mountCard()
    await waitForChart(wrapper)
    await setView(wrapper, 'successRate')
    const lines = wrapper.findAllComponents({ name: 'VisLine' })
    const yRate = lines[0]!.props('y') as (p: Record<string, number | null>) => number | null
    // 补零空桶(calls=0,后端 success_rate=0.0)= 无流量 → null,VisLine 断线
    expect(yRate({ calls: 0, success_rate: 0 } as never)).toBeNull()
    // 有流量桶:payload 0..1 → 绘制域 ×100
    expect(yRate({ calls: 4, success_rate: 0.25 } as never)).toBe(25)
    const yCache = lines[1]!.props('y') as (p: Record<string, number | null>) => number | null
    expect(yCache({ calls: 0, prompt_tokens: 100, cached_tokens: 50 } as never)).toBeNull()
    expect(yCache({ calls: 2, prompt_tokens: 8, cached_tokens: 2 } as never)).toBe(25)
  })

  it('view-switch-does-not-refetch: 取数与视图无关,切视图零请求(SPECTRUM D5 不回退)', async () => {
    const wrapper = await mountCard()
    const fn = vi.mocked(gatewayApi.usageSeries)
    const before = fn.mock.calls.length
    await setView(wrapper, 'tokens')
    await setView(wrapper, 'successRate')
    expect(fn.mock.calls.length).toBe(before)
    // 时间档切换仍正常触发取数
    const vm = wrapper.vm as unknown as { range: string }
    vm.range = '30d'
    await nextTick()
    await nextTick()
    await vi.waitFor(() => {
      expect(fn.mock.calls.length).toBeGreaterThan(before)
    })
  })

  it('custom-range-prefilled-on-mount: 自定义档挂载即预填「今天向前共一周」(CREST_V1 D9)', async () => {
    const wrapper = await mountCard()
    // 旧形态(两个拆开的 input[type=date])退役;区间选择器按钮展示预填区间
    expect(wrapper.findAll('input[type="date"]')).toHaveLength(0)
    // CREST_V1 D9(业主要求⑨):缺省 = today-6 .. today(取代 AURUM D12 今天..今天)
    expect(wrapper.text()).toContain(`${dateStr(-6)} ~ ${dateStr(0)}`)
  })

  it('trend-chart-persists-through-blank: blank 相位图表常驻 + 空态叠加', async () => {
    const fn = vi.mocked(gatewayApi.usageSeries)
    const original = fn.getMockImplementation()!
    fn.mockImplementation(async (range: { groupBy?: 'model' }) => (
      range?.groupBy === 'model'
        ? { object: 'list' as const, granularity: 'day' as const, group_by: 'model' as const, models: [], points: [], total: 0 }
        : { object: 'list' as const, granularity: 'day' as const, points: [], total: 0 }
    ))
    const wrapper = await mountCard()
    const emptyText = t('usageKpi.empty')
    await vi.waitFor(() => {
      // 两轨皆空(分组信封形态合法)→ phase = blank;图表容器不得卸载
      expect(wrapper.findComponent({ name: 'VisXYContainer' }).exists()).toBe(true)
      expect(wrapper.text()).toContain(emptyText)
    })
    fn.mockImplementation(original)
  })

  it('grouped-fetch-failure-is-explicit: 分组失败不伪装单值图', async () => {
    const fn = vi.mocked(gatewayApi.usageSeries)
    const original = fn.getMockImplementation()!
    // 单值轨正常、分组轨失败:请求数视图必须呈错误叠加,不得回退 calls 单线
    fn.mockImplementation(async (range: { groupBy?: 'model' }) => {
      if (range?.groupBy === 'model') throw new Error('grouped unavailable')
      return { object: 'list', granularity: 'day', points: [], total: 0 }
    })
    const wrapper = await mountCard()
    await vi.waitFor(() => {
      expect(wrapper.find('[data-trend-error]').exists()).toBe(true)
    })
    expect(wrapper.text()).toContain(t('common.loadingError'))
    expect(wrapper.findComponent({ name: 'ModelTrendLegend' }).exists()).toBe(false)
    fn.mockImplementation(original)
    wrapper.unmount()
  })
})

/** Y 轴外侧刻度基线(APEX D3 回滚口径;D7 不改轴基线) */
describe('UsageTrendCard (axis baseline invariants)', () => {
  it('y-axis-labels-outside-plot: 外侧刻度(禁负 tickPadding/tickSize 0)+ margin {8,8,4,8}', async () => {
    const wrapper = await mountCard()
    await waitForChart(wrapper)
    const container = wrapper.findComponent({ name: 'VisXYContainer' })
    // autoMargin 缺省 true(显式 false 的内侧化方案禁回潮)
    expect(container.props('autoMargin')).not.toBe(false)
    expect(container.props('margin')).toEqual({ top: 8, right: 8, bottom: 4, left: 8 })
    const axes = wrapper.findAllComponents({ name: 'VisAxis' })
    const yAxis = axes.find(a => a.props('type') === 'y')
    expect(yAxis).toBeTruthy()
    expect(yAxis!.props('tickSize')).toBeUndefined()
    const padding = yAxis!.props('tickPadding') as number | undefined
    expect(padding == null || padding >= 0).toBe(true)
    // 轴刻度 = formatAxisQty 单位轨(VANTAGE D2;请求数视图;tooltip 维持 formatQty 轨)
    const fmt = yAxis!.props('tickFormat') as (v: number) => string
    expect(fmt(1_500_000)).toBe('1.5M')
    expect(fmt(0)).toBe('0')
    expect(fmt(0.3)).toBe('0.3')
  })

  it('x-axis-grid-revived: X 轴 show-grid 回到 ATLAS 基线形态', async () => {
    const wrapper = await mountCard()
    await waitForChart(wrapper)
    const axes = wrapper.findAllComponents({ name: 'VisAxis' })
    const xAxis = axes.find(a => a.props('type') === 'x')
    expect(xAxis).toBeTruthy()
    // stub 为无类型 props 声明,裸 `show-grid` 属性按 Vue 语义落为 ''(string coercion)
    expect(xAxis!.props('showGrid')).not.toBeUndefined()
  })
})

/** 网格不禁关闭 + 图例禁令(SVG 内)+ ChartContainer 钉色/光晕禁令 */
describe('UsageTrendCard (grid & container invariants)', () => {
  it('grid-kept-legend-retired: 双轴不禁 gridLine=false,SVG 内无图例(色点行在图外)', async () => {
    const wrapper = await mountCard()
    await waitForChart(wrapper)
    await setView(wrapper, 'successRate')
    const axes = wrapper.findAllComponents({ name: 'VisAxis' })
    expect(axes.length).toBe(2)
    for (const axis of axes) {
      // 网格 = unovis 默认开启,禁 gridLine 的显式覆盖禁回潮
      expect(axis.props('gridLine')).toBeFalsy()
    }
    // 图例禁令维持:任何视图不渲染 ChartLegendContent(SVG 内);
    // 多线序列标识走图外 TrendSeriesLegend + tooltip 全序列
    expect(wrapper.findComponent({ name: 'ChartLegendContent' }).exists()).toBe(false)
    expect(wrapper.findComponent({ name: 'TrendSeriesLegend' }).exists()).toBe(true)
    wrapper.unmount()
  })

  it('grid-color-pinned-to-token: 网格色钉牌 --border,无轴文字光晕描边', async () => {
    // ChartContainer 直接挂载在 jsdom 下不可行(props 泛型解析),按 SFC 源码
    // 契约断言(与宪法 O7 同源口径,双保险于前端 CI)
    const src = (await import('../../ui/chart/ChartContainer.vue?raw')).default
    expect(src).toContain('--vis-axis-grid-color')
    expect(src).toContain('var(--border)')
    expect(src).not.toContain('paint-order')
    expect(src).not.toContain('stroke-width:4px')
  })
})

/** ZIRCONIUM_V1 D4(业主令④):Y 域/刻度由数据派生,顶刻度必达数据峰值 */
describe('UsageTrendCard (data-adaptive y domain, ZIRCONIUM_V1 D4)', () => {
  function pointFixture(totalTokens: number) {
    return {
      date: dateStr(0),
      calls: 1,
      prompt_tokens: totalTokens,
      completion_tokens: 0,
      total_tokens: totalTokens,
      cached_tokens: 0,
      success_rate: 1,
      success_count: 1,
      error_count: 0,
      cost: 0,
    }
  }

  it('y-domain-adapts-to-data: 顶刻度 = 域上界且 ≥ 数据峰值(485.2M/1.172B 复现向量)', async () => {
    const big = 1_172_000_000
    const fn = vi.mocked(gatewayApi.usageSeries)
    const original = fn.getMockImplementation()!
    fn.mockImplementation(async (range: { groupBy?: 'model' }) => (
      range?.groupBy === 'model'
        ? {
            object: 'list' as const,
            granularity: 'day' as const,
            group_by: 'model' as const,
            models: ['gpt-big'],
            points: [
              { date: dateStr(-1), model: 'gpt-big', calls: 1, total_tokens: 485_200_000 },
              { date: dateStr(0), model: 'gpt-big', calls: 1, total_tokens: big },
            ],
            total: 2,
          }
        : { object: 'list' as const, granularity: 'day' as const, points: [], total: 0 }
    ))
    const wrapper = await mountCard()
    await waitForChart(wrapper)
    await setView(wrapper, 'tokens')
    const container = wrapper.findComponent({ name: 'VisXYContainer' })
    await vi.waitFor(() => {
      const domain = container.props('yDomain') as [number, number]
      expect(domain?.[1]).toBeGreaterThan(0)
    })
    const domain = container.props('yDomain') as [number, number]
    const axes = wrapper.findAllComponents({ name: 'VisAxis' })
    const yAxis = axes.find(a => a.props('type') === 'y')!
    const ticks = yAxis.props('tickValues') as number[]
    // 模型维 Token = 线性自适应:顶刻度(域上界)必 ≥ 数据峰值,旧 d3 nice
    // 顶刻度(485.2M 假上限)病灶根除
    expect(domain[1]).toBeGreaterThanOrEqual(big)
    expect(ticks.at(-1)).toBeCloseTo(domain[1])
    expect(ticks).toHaveLength(5)
    fn.mockImplementation(original)
    wrapper.unmount()
  })

  it('single-track-token-view-keeps-symlog: 直挂 TrendChart 的四指标线仍走 log1p', async () => {
    // Token 单值四线轨仍服务于无分组消费方(提供商用量区);模型维卡片不再走它。
    const wrapper = mount(TrendChart, {
      props: { points: [pointFixture(1_250_000)], view: 'tokens', granularity: 'day' },
    })
    await nextTick()
    await vi.waitFor(() => {
      expect(wrapper.findComponent({ name: 'VisXYContainer' }).exists()).toBe(true)
    })
    const lines = wrapper.findAllComponents({ name: 'VisLine' })
    expect(lines).toHaveLength(4)
    const yTotal = lines[0]!.props('y') as (p: Record<string, number>) => number | null
    expect(yTotal({ total_tokens: 1_250_000 } as never)).toBeCloseTo(Math.log1p(1_250_000))
    const yUncached = lines[1]!.props('y') as (p: Record<string, number>) => number | null
    expect(yUncached({ prompt_tokens: 1_000_000, cached_tokens: 250_000 } as never))
      .toBeCloseTo(Math.log1p(750_000))
    expect(yUncached({ prompt_tokens: 100, cached_tokens: 250_000 } as never))
      .toBeCloseTo(Math.log1p(0))
    const yCached = lines[3]!.props('y') as (p: Record<string, number>) => number | null
    expect(yCached({ cached_tokens: 250_000 } as never)).toBeCloseTo(Math.log1p(250_000))
    const yAxis = wrapper.findAllComponents({ name: 'VisAxis' })
      .find(a => a.props('type') === 'y')!
    const fmt = yAxis.props('tickFormat') as (v: number) => string
    expect(fmt(Math.log1p(1_500_000))).toBe('1.5M')
    wrapper.unmount()
  })

  it('success-rate-keeps-bounded-domain-with-explicit-ticks: [0,100] 钉域是唯一合法例外', async () => {
    const wrapper = await mountCard()
    await waitForChart(wrapper)
    await setView(wrapper, 'successRate')
    const container = wrapper.findComponent({ name: 'VisXYContainer' })
    expect(container.props('yDomain')).toEqual([0, 100])
    const axes = wrapper.findAllComponents({ name: 'VisAxis' })
    const yAxis = axes.find(a => a.props('type') === 'y')!
    expect(yAxis.props('tickValues')).toEqual([0, 25, 50, 75, 100])
    wrapper.unmount()
  })
})
