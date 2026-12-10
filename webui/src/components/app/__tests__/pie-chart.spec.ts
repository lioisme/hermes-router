import { describe, expect, it, vi } from 'vitest'
import { mount } from '@vue/test-utils'
import { h, nextTick } from 'vue'
import { Donut } from '@unovis/ts'
import PieChart from '@/components/app/PieChart.vue'

/**
 * UNQUADQUADIUM 令⑥:邮箱分布改扇形图 —— `PieChart`(VisDonut 薄装配,arcWidth 0
 * = 纯扇形)的**配置面**钉死:数据直通、扇形形态、逐扇图例(标签+值+占比)与
 * 悬停高亮的访问器行为(unovis 本体 mock 为透传哑组件,可查组件树 props)。
 * WO-152 令④:扇区悬停 tooltip 必须复用 ChartTooltipContent。
 */

vi.mock('@unovis/vue', () => {
  const stub = (name: string, props: string[] = []) => ({
    name,
    props,
    template: '<div />',
  })
  const host = (name: string, props: string[] = []) => ({
    name,
    props,
    setup: (_: unknown, { slots }: { slots: Record<string, (() => unknown) | undefined> }) =>
      () => h('div', [slots.default?.() as never]),
  })
  return {
    VisSingleContainer: host('VisSingleContainer', ['data', 'margin']),
    VisDonut: stub('VisDonut', ['value', 'color', 'arcWidth', 'padAngle', 'cornerRadius', 'duration']),
    VisTooltip: stub('VisTooltip', ['triggers']),
  }
})

const ITEMS = [
  { label: 'gmail', value: 30 },
  { label: 'qq', value: 20 },
  { label: 'other', value: 10 },
]

describe('PieChart 扇形统计件(令⑥ 邮箱分布扇形化)', () => {
  it('数据直通单容器;arcWidth 0 = 纯扇形;value 访问器吃原值', async () => {
    const wrapper = mount(PieChart, { props: { items: ITEMS } })
    await nextTick()

    const container = wrapper.findComponent({ name: 'VisSingleContainer' })
    expect(container.exists(), 'VisSingleContainer 必须挂载').toBe(true)
    expect(container.props('data')).toEqual(ITEMS)

    const donut = wrapper.findComponent({ name: 'VisDonut' })
    expect(donut.exists(), 'VisDonut 必须挂载').toBe(true)
    expect(donut.props('arcWidth')).toBe(0)
    const value = donut.props('value') as (d: { label: string; value: number }) => number
    expect(value(ITEMS[1]!)).toBe(20)
    wrapper.unmount()
  })

  it('逐扇数据图例 = 标签 + 值 + 占比(占比按合计派生)', async () => {
    const wrapper = mount(PieChart, {
      props: { items: ITEMS, valueFormat: (v: number) => `N${v}` },
    })
    await nextTick()
    const legend = wrapper.find('[data-testid="pie-legend"]')
    expect(legend.exists(), '逐扇图例必须渲染').toBe(true)
    const text = legend.text()
    for (const d of ITEMS) {
      expect(text).toContain(d.label)
      expect(text).toContain(`N${d.value}`)
    }
    // 占比 = 值/合计(30/60=50%,20/60≈33.3%,10/60≈16.7%)—— formatPercent 单源
    expect(text).toContain('50.0%')
    wrapper.unmount()
  })

  it('悬停图例 = color 访问器压淡非命中扇(命中/未悬停恒全亮)', async () => {
    const wrapper = mount(PieChart, { props: { items: ITEMS } })
    await nextTick()
    const donut = wrapper.findComponent({ name: 'VisDonut' })
    const color = donut.props('color') as (d: unknown, i: number) => string
    // 未悬停:逐扇吃 chart 色板(var(--chart-N))
    expect(color(ITEMS[0], 0)).toBe('var(--chart-1)')
    // 悬停第 1 行:命中扇全亮,其余压淡(color-mix)
    await wrapper.find('[data-testid="pie-legend"] li:nth-child(2)').trigger('mouseenter')
    expect(color(ITEMS[1], 1)).toBe('var(--chart-2)')
    expect(color(ITEMS[0], 0)).toContain('color-mix')
    await wrapper.find('[data-testid="pie-legend"] li:nth-child(2)').trigger('mouseleave')
    expect(color(ITEMS[0], 0)).toBe('var(--chart-1)')
    wrapper.unmount()
  })

  it('WO-152 令④:扇区悬停挂 ChartTooltip,模板 = 标签 + 数值', async () => {
    const wrapper = mount(PieChart, {
      props: { items: ITEMS, valueFormat: (v: number) => `N${v}` },
    })
    await nextTick()
    const tooltip = wrapper.findComponent({ name: 'VisTooltip' })
    expect(tooltip.exists(), 'ChartTooltip 必须挂载(与折线/柱状同轨)').toBe(true)
    const triggers = tooltip.props('triggers') as Record<string, (d: unknown, i: number) => string>
    expect(Donut.selectors.segment, 'unovis 扇区选择器必须为真值').toBeTruthy()
    const render = triggers[Donut.selectors.segment]!
    expect(typeof render, '扇区选择器触发器必须就位').toBe('function')
    // 扇区 datum = unovis pie arc({data,index,...});标签/数值同图例单源
    const html = render({ data: ITEMS[1], index: 1 }, 1)
    expect(html).toContain('qq')
    expect(html).toContain('N20')
    wrapper.unmount()
  })
})
