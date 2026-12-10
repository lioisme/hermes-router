import { describe, expect, it, vi } from 'vitest'
import { mount } from '@vue/test-utils'
import { h, nextTick } from 'vue'
import BarChart from '@/components/app/BarChart.vue'

/**
 * WO-141 令⑭:分布数据图表空白复现面 —— `BarChart` 的 horizontal 形态全站仅
 * 邮箱分布一处消费、无先例。本测试把横向形态的**配置面**钉住:域/访问器/序列
 * 对样例数据的输出逐项断言(unovis 本体 mock 为透传哑组件,可查组件树 props)。
 */

vi.mock('@unovis/vue', () => {
  const stub = (name: string, props: string[] = []) => ({
    name,
    props,
    template: '<div />',
  })
  // 容器件渲染默认 slot(子图元进组件树,findComponent 可达)
  const host = (name: string, props: string[] = []) => ({
    name,
    props,
    setup: (_: unknown, { slots }: { slots: Record<string, (() => unknown) | undefined> }) =>
      () => h('div', [slots.default?.() as never]),
  })
  return {
    VisXYContainer: host('VisXYContainer', ['data', 'margin', 'autoMargin', 'xDomain', 'yDomain']),
    VisStackedBar: stub('VisStackedBar', ['orientation', 'x', 'y', 'color', 'data', 'duration', 'barStyle']),
    VisAxis: stub('VisAxis', ['type', 'tickFormat', 'tickValues', 'tickTextHideOverlapping', 'domainLine', 'showGrid']),
  }
})

vi.mock('@/components/ui/chart', async (importOriginal) => {
  const original = await importOriginal<typeof import('@/components/ui/chart')>()
  return {
    ...original,
    ChartCrosshair: { name: 'ChartCrosshair', template: '<div />' },
    ChartTooltip: { name: 'ChartTooltip', template: '<div />' },
  }
})

describe('BarChart horizontal 形态(令⑭ 分布数据修复的配置面)', () => {
  it('横向:类别在 y(索引域)、值在 x(数据域),accessor 对样例输出正确', async () => {
    const wrapper = mount(BarChart, {
      props: {
        items: [
          { label: 'gmail', value: 30 },
          { label: 'qq', value: 20 },
          { label: 'other', value: 10 },
        ],
        seriesLabel: '用户数',
        orientation: 'horizontal',
      },
    })
    await nextTick()

    const container = wrapper.findComponent({ name: 'VisXYContainer' })
    expect(container.exists(), 'VisXYContainer 必须挂载').toBe(true)
    // 值轴域 = linearScale(峰值 30) 的 nice 上界(=40);x = 值、y = 类别索引
    const xDomain = container.props('xDomain') as [number, number]
    expect(xDomain?.[0]).toBe(0)
    expect(xDomain?.[1]).toBeGreaterThanOrEqual(30)
    expect(container.props('yDomain')).toEqual([-0.5, 2.5])

    const bar = wrapper.findComponent({ name: 'VisStackedBar' })
    expect(bar.exists(), 'VisStackedBar 必须挂载').toBe(true)
    expect(bar.props('orientation')).toBe('horizontal')
    // 数据由 VisXYContainer 持有(unovis 容器向子图元下发;mock 无 inject ⇒ 查容器)
    const data = container.props('data') as Array<Record<string, unknown>>
    expect(data).toHaveLength(3)
    expect(data[0]!['__label__']).toBe('gmail')

    // 访问器(unovis 语义铁律:x 恒类别、y 恒值;orientation 只决定绘制几何):
    // 横向 x = 行索引、y = 逐序列值
    const x = bar.props('x') as (d: unknown, i: number) => number
    const y = bar.props('y') as Array<(d: unknown) => number>
    expect(typeof x).toBe('function')
    expect(x(data[1], 1)).toBe(1)
    expect(Array.isArray(y)).toBe(true)
    expect(y[0]!(data[0])).toBe(30)

    wrapper.unmount()
  })

  it('纵向(对照):时段柱的 x = 类别索引、y = 值', async () => {
    const wrapper = mount(BarChart, {
      props: {
        items: [{ label: '09-01', value: 5 }],
        seriesLabel: '调用量',
        orientation: 'vertical',
      },
    })
    await nextTick()
    const bar = wrapper.findComponent({ name: 'VisStackedBar' })
    expect(bar.exists(), 'VisStackedBar 必须挂载').toBe(true)
    expect(bar.props('orientation')).toBe('vertical')
    const x = bar.props('x') as (d: unknown, i: number) => number
    expect(x({}, 0)).toBe(0)
    const y = bar.props('y') as Array<(d: unknown) => number>
    expect(y[0]!({ '调用量': 5 })).toBe(5)
    wrapper.unmount()
  })
})
