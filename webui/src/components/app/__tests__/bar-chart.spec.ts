import { describe, expect, it, vi } from 'vitest'
import { mount } from '@vue/test-utils'
import { nextTick } from 'vue'
import BarChart from '@/components/app/BarChart.vue'
import { linearScale } from '@/lib/chart'

/**
 * ZIRCONIUM_V1 D3:柱状统计基元契约(业主令②「专业的柱状统计图」)。
 * Unovis 渲染依赖 jsdom 不可得的布局 ⇒ mock @unovis/vue 为惰性哑组件
 * (usage-trend-card.spec 同式);锁的是**接线契约**而非像素:
 * 1. 官方件形态:VisStackedBar + 双 VisAxis + crosshair/tooltip 全序列,
 *    零自绘 SVG(模板内无 <svg>/<path>);
 * 2. 横向形态:值在 X(域 = lib/chart.ts 自适应,顶刻度 ≥ 数据峰值)、
 *    类别在 Y(标签 = 数据行 label,一一对应);
 * 3. 纵向形态:值在 Y、类别在 X(同一条刻度单源);
 * 4. tooltip = payload 原值(labelKey 通道;零自算);
 * 5. 色板 = token(--chart-1),零硬编码色值。
 */

vi.mock('@unovis/vue', () => {
  type Slots = Record<string, (() => unknown) | undefined>
  const stub = (name: string, props: string[] = []) => ({
    name,
    props,
    setup: (_: unknown, { slots }: { slots: Slots }) => () => slots.default?.(),
  })
  return {
    VisXYContainer: stub('VisXYContainer', ['data', 'margin', 'xDomain', 'yDomain']),
    // RUBIDIUM_V1 D3:barStyle 进桩声明表(否则 props('barStyle') 恒 undefined,
    // 悬停高亮的接线判据空转)
    VisStackedBar: stub('VisStackedBar', ['orientation', 'x', 'y', 'color', 'barStyle']),
    VisAxis: stub('VisAxis', ['type', 'tickFormat', 'tickValues', 'tickTextHideOverlapping', 'domainLine', 'showGrid']),
    // SILICON_V1 D2/D5a:yStacked 保留在**桩声明表**里(否则 `props('yStacked')` 恒 undefined,
    // 「不得再传 yStacked」的负控就成了空断言);新增 y / visibilityThreshold / circleRadius
    VisCrosshair: stub('VisCrosshair', ['x', 'y', 'yStacked', 'template', 'color', 'visibilityThreshold', 'circleRadius']),
    VisTooltip: stub('VisTooltip', ['template']),
  }
})

vi.mock('@/components/ui/chart/utils', async (importOriginal) => {
  const original = await importOriginal<typeof import('@/components/ui/chart/utils')>()
  return { ...original }
})

const items = [
  { label: 'zcode', value: 120 },
  { label: 'claude-code', value: 60 },
  { label: 'other', value: 20 },
]

function axes(wrapper: ReturnType<typeof mount>, type: 'x' | 'y') {
  const list = wrapper.findAllComponents({ name: 'VisAxis' })
  return list.find(a => a.props('type') === type)
}

describe('BarChart (ZIRCONIUM_V1 D3)', () => {
  it('horizontal-form: VisStackedBar horizontal;值轴 X 吃自适应刻度,类别轴 Y 吃数据标签', async () => {
    const wrapper = mount(BarChart, {
      props: { items, seriesLabel: '调用次数' },
    })
    await nextTick()
    const bar = wrapper.findComponent({ name: 'VisStackedBar' })
    expect(bar.props('orientation')).toBe('horizontal')

    const valueAxis = axes(wrapper, 'x')!
    const expected = linearScale(120)
    expect(valueAxis.props('tickValues')).toEqual(expected.ticks)
    // D4 同律:值轴域顶 = nice 上界 ≥ 数据峰值
    const xDomain = wrapper.findComponent({ name: 'VisXYContainer' }).props('xDomain') as [number, number]
    expect(xDomain[1]).toBeGreaterThanOrEqual(120)
    expect(xDomain).toEqual(expected.domain)

    const categoryAxis = axes(wrapper, 'y')!
    const fmt = categoryAxis.props('tickFormat') as (i: number) => string
    expect(items.map((_, i) => fmt(i))).toEqual(items.map(i => i.label))
    wrapper.unmount()
  })

  it('accessors-map-value-to-bars: x 访问器吃原值(域自适应判据的绘制半边)', async () => {
    const wrapper = mount(BarChart, { props: { items, seriesLabel: '调用次数' } })
    await nextTick()
    const bar = wrapper.findComponent({ name: 'VisStackedBar' })
    // MOLYBDENUM_V1 D16:值访问器恒为**数组**(Unovis 的 x/y 接受访问器数组 ⇒
    // 单序列 = 长度 1 的数组)。XENON_V1 D1:绘制行改以**序列名**为键(旧形
    // `{label, values}` 会让 ChartTooltipContent 逐键取不到 config ⇒ 悬停只出标题
    // 不出值);调用方契约(`series`/`items`)不变,投影在组件内完成。
    // WO-141 令⑭改判:unovis 语义铁律 = **x 恒类别、y 恒值**(orientation 只决定
    // 绘制几何,值恒从 yAccessors 读 —— grouped-bar/stacked-bar 源码实证);
    // 旧形横向对调 x/y 是分布图空白的根因。
    const x = bar.props('x') as (d: Record<string, number | string>, i: number) => number
    expect(typeof x).toBe('function')
    expect(x({ __label__: 'claude-code', '调用次数': 60 }, 0)).toBe(0)
    const ys = bar.props('y') as Array<(d: Record<string, number | string>) => number>
    expect(ys).toHaveLength(1)
    expect(ys[0]!({ __label__: 'claude-code', '调用次数': 60 })).toBe(60)
    // 色板单源:token,零硬编码色值
    expect(bar.props('color')).toEqual(['var(--chart-1)'])
    wrapper.unmount()
  })

  it('multi-series-stacked: 多序列走同一条刻度单源,色板按序列展开', async () => {
    const series = [
      { label: '2026-03-01', values: [30, 12] },
      { label: '2026-03-02', values: [10, 4] },
    ]
    const wrapper = mount(BarChart, {
      props: { series, seriesLabel: ['gpt', 'claude'], orientation: 'vertical' },
    })
    await nextTick()
    const bar = wrapper.findComponent({ name: 'VisStackedBar' })
    // XENON_V1 D1:访问器吃「序列名键」的绘制行(见上一例)
    const acc = bar.props('y') as Array<(d: Record<string, number | string>) => number>
    expect(acc).toHaveLength(2)
    const row0 = { __label__: '2026-03-01', gpt: 30, claude: 12 }
    expect(acc[0]!(row0)).toBe(30)
    expect(acc[1]!(row0)).toBe(12)
    // 值轴域顶 = 堆叠总高的 nice 上界(30+12 = 42)
    const yDomain = wrapper.findComponent({ name: 'VisXYContainer' }).props('yDomain') as [number, number]
    expect(yDomain[1]).toBeGreaterThanOrEqual(42)
    // 色板按**序列**展开(chart 色区分序列而非类别)
    expect(bar.props('color')).toEqual(['var(--chart-1)', 'var(--chart-2)'])
    // 无障碍摘要(图形对读屏不可读 ⇒ 至少一句)
    const container = wrapper.find('[role="img"]')
    expect(container.exists()).toBe(true)
    expect(container.attributes('aria-label')).toContain('gpt')
    wrapper.unmount()
  })

  it('vertical-form: 值轴换 Y、类别轴换 X,刻度单源不变', async () => {
    const wrapper = mount(BarChart, {
      props: { items, seriesLabel: '调用次数', orientation: 'vertical' },
    })
    await nextTick()
    expect(wrapper.findComponent({ name: 'VisStackedBar' }).props('orientation')).toBe('vertical')
    const expected = linearScale(120)
    expect(axes(wrapper, 'y')!.props('tickValues')).toEqual(expected.ticks)
    const yDomain = wrapper.findComponent({ name: 'VisXYContainer' }).props('yDomain') as [number, number]
    expect(yDomain).toEqual(expected.domain)
    const categoryFmt = axes(wrapper, 'x')!.props('tickFormat') as (i: number) => string
    expect(items.map((_, i) => categoryFmt(i))).toEqual(items.map(i => i.label))
    wrapper.unmount()
  })

  // XENON_V1 D1(业主第四十次后令①):悬停链两处结构性缺陷的正身判据 ——
  // 缺任一枚,悬停要么不触发(十字线无访问器)要么出空 tooltip(载荷键与 config 错位)。
  // SILICON_V1 D2/D5a 改判:值访问器由 `yStacked`(逐层)改为**单值 `y`**(桶内合计),
  // 并显式钉 `visibilityThreshold: 0`(视口闸静默)与 `circleRadius: 0`(柱是整体)。
  it('crosshair-wired: 纵向形态必挂十字线且给足访问器(分类轴 X + 桶内合计单值 y)', async () => {
    const wrapper = mount(BarChart, {
      props: { items, seriesLabel: '调用次数', orientation: 'vertical' },
    })
    await nextTick()
    const cross = wrapper.findComponent({ name: 'VisCrosshair' })
    expect(cross.exists(), '纵向时段柱必须挂十字线(业主令①的唯一交互出口)').toBe(true)
    // 分类访问器:吃行序
    const x = cross.props('x') as (d: unknown, i: number) => number
    expect(x({}, 3)).toBe(3)
    // 值访问器 = **单值函数**(D5a/V273:柱是整体,禁逐层出圈)
    const y = cross.props('y') as (d: Record<string, number | string>) => number
    expect(typeof y).toBe('function')
    expect(y({ __label__: 'x', '调用次数': 42 })).toBe(42)
    // 柱图不得再传 yStacked(结构臂 SI-06b 的组件级同款)
    expect(cross.props('yStacked')).toBeUndefined()
    // D2:显式关掉视口闸(缺省 0.35 是**静默**的,而容器几何随档位变)
    expect(cross.props('visibilityThreshold')).toBe(0)
    // D5a:圆点不画(明细由 tooltip 承载)
    expect(cross.props('circleRadius')).toBe(0)
    wrapper.unmount()
    // 横向形态不挂:unovis 十字线只沿 X 吸附,横向柱的 X 是数值轴 ⇒ 吸附语义不成立
    const horiz = mount(BarChart, { props: { items, seriesLabel: 'x' } })
    await nextTick()
    expect(horiz.findComponent({ name: 'VisCrosshair' }).exists()).toBe(false)
    horiz.unmount()
  })

  // SILICON_V1 D3/V275:零量桶(该口径全量为 0)必须画**中性满高轨** + 「无调用」提示,
  // 禁 0 高柱(0 高会把「无数据」读成「份额为 0」—— 两个不同事实)。
  it('empty-bucket-neutral-track: 零量桶出中性满高轨且 tooltip 只给「无调用」', async () => {
    const wrapper = mount(BarChart, {
      props: {
        series: [{ label: '3/1', values: [7, 3] }, { label: '3/2', values: [0, 0] }],
        seriesLabel: ['gpt', 'claude'],
        orientation: 'vertical',
        empty: [false, true],
      },
    })
    await nextTick()
    // 两枚堆叠柱层:中性轨(先画)+ 数据轨(叠其上)
    const bars = wrapper.findAllComponents({ name: 'VisStackedBar' })
    expect(bars, '零量桶必须叠一层中性满高轨').toHaveLength(2)
    const neutral = bars.find(b => JSON.stringify(b.props('color')) === JSON.stringify(['var(--muted)']))
    expect(neutral, '两枚层里必须恰有一枚中性满高轨').toBeTruthy()
    const acc = (neutral!.props('y') as Array<(d: Record<string, unknown>, i: number) => number>)[0]!
    const scale = wrapper.findComponent({ name: 'VisXYContainer' }).props('yDomain') as [number, number]
    expect(acc({}, 1), '零量桶的中性轨高 = 域上界(满高)').toBe(scale[1])
    expect(acc({}, 0), '有数据桶不画中性轨').toBe(0)
    // 零量桶的绘制行**不带**逐段键(逐段 0 值行是噪声),只带标签 + 标记键
    const data = wrapper.findComponent({ name: 'VisXYContainer' }).props('data') as Array<Record<string, unknown>>
    expect(data[1]!.gpt).toBeUndefined()
    expect(data[1]!.__empty__).toBeNull()
    wrapper.unmount()
    // 无零量桶时不叠中性轨(零回归)
    const plain = mount(BarChart, { props: { items, seriesLabel: 'x', orientation: 'vertical' } })
    await nextTick()
    expect(plain.findAllComponents({ name: 'VisStackedBar' })).toHaveLength(1)
    plain.unmount()
  })

  it('tooltip-payload-keys: 绘制行以序列名为键 + 保留标签键(config 取得到值)', async () => {
    const wrapper = mount(BarChart, {
      props: { series: [{ label: '3/1', values: [7, 3] }], seriesLabel: ['gpt', 'claude'], orientation: 'vertical' },
    })
    await nextTick()
    const data = wrapper.findComponent({ name: 'VisXYContainer' }).props('data') as Array<Record<string, unknown>>
    expect(data).toHaveLength(1)
    // 标签通道(保留键)+ 逐序列键 —— 两者齐备时 ChartTooltipContent 才逐行取值
    expect(data[0]!.__label__).toBe('3/1')
    expect(data[0]!.gpt).toBe(7)
    expect(data[0]!.claude).toBe(3)
    wrapper.unmount()
  })

  it('no-hand-drawn-svg: 模板零 <svg>/<path>(官方件唯一图形出口)', async () => {
    const source = (await import('@/components/app/BarChart.vue?raw')).default
    expect(source).not.toMatch(/<svg[\s>]/)
    expect(source).not.toMatch(/<path[\s>]/)
    expect(source).toContain('VisStackedBar')
  })

  it('grows-with-data: 数据峰值上抬 ⇒ 域随之上抬(D4 负控的组件半边)', async () => {
    const small = mount(BarChart, { props: { items, seriesLabel: 'x' } })
    const big = mount(BarChart, {
      props: { items: [...items, { label: 'giant', value: 1_172_000_000 }], seriesLabel: 'x' },
    })
    await nextTick()
    const dSmall = (small.findComponent({ name: 'VisXYContainer' }).props('xDomain') as [number, number])[1]
    const dBig = (big.findComponent({ name: 'VisXYContainer' }).props('xDomain') as [number, number])[1]
    expect(dBig).toBeGreaterThan(dSmall)
    expect(dBig).toBeGreaterThanOrEqual(1_172_000_000)
    small.unmount()
    big.unmount()
  })

  // RUBIDIUM_V1 D3(V361,第五十一次业主后令④):悬停选中效果接线契约。
  // 桩不渲染真实 SVG ⇒ 锁三件:**barStyle 访问器在位**(config 通道)、
  // **highlight 缺省 false 时恒返回 undefined**(趋势图族零变化)、
  // **crosshairMove 回调驱动 hoverIndex**(悬停柱全亮 / 其余压暗 0.35)。
  describe('highlight (RUBIDIUM_V1 D3)', () => {
    const vertical = { series: [{ label: '3/1', values: [7, 3] }], seriesLabel: ['gpt', 'claude'], orientation: 'vertical' as const }

    it('default-off: 缺省不传 highlight ⇒ barStyle 恒 undefined(零视觉变化)', async () => {
      const wrapper = mount(BarChart, { props: { ...vertical } })
      await nextTick()
      const barStyle = wrapper.findComponent({ name: 'VisStackedBar' }).props('barStyle') as (d: unknown, i: number) => Record<string, string> | undefined
      expect(barStyle).toBeTypeOf('function')
      expect(barStyle({}, 0)).toBeUndefined()
      wrapper.unmount()
    })

    it('hover-dims-others: crosshairMove(i=1) ⇒ 第 2 桶全亮(undefined)、其余压暗 0.35', async () => {
      const wrapper = mount(BarChart, { props: { ...vertical, highlight: true } })
      await nextTick()
      const cross = wrapper.findComponent({ name: 'VisCrosshair' })
      const barStyle = wrapper.findComponent({ name: 'VisStackedBar' }).props('barStyle') as (d: unknown, i: number) => Record<string, string> | undefined
      // 未悬停 = 全亮
      expect(barStyle({}, 0)).toBeUndefined()
      // 触发 move(datumIndex=1):unovis vue 封装把 onCrosshairMove 并入 config
      ;(cross.vm as unknown as { $emit: (e: string, ...a: unknown[]) => void }).$emit('crosshairMove', 0, undefined, 1)
      await nextTick()
      expect(barStyle({}, 1)).toBeUndefined()
      expect(barStyle({}, 0)).toEqual({ opacity: '0.35' })
      // 离图(datumIndex=undefined)⇒ 清态回全亮
      ;(cross.vm as unknown as { $emit: (e: string, ...a: unknown[]) => void }).$emit('crosshairMove', undefined, undefined, undefined)
      await nextTick()
      expect(barStyle({}, 0)).toBeUndefined()
      wrapper.unmount()
    })

    it('off-guard: highlight=false 时回调不改状态(趋势图族零回归)', async () => {
      const wrapper = mount(BarChart, { props: { ...vertical } })
      await nextTick()
      const cross = wrapper.findComponent({ name: 'VisCrosshair' })
      const barStyle = wrapper.findComponent({ name: 'VisStackedBar' }).props('barStyle') as (d: unknown, i: number) => Record<string, string> | undefined
      ;(cross.vm as unknown as { $emit: (e: string, ...a: unknown[]) => void }).$emit('crosshairMove', 0, undefined, 1)
      await nextTick()
      expect(barStyle({}, 0)).toBeUndefined()
      wrapper.unmount()
    })
  })
})
