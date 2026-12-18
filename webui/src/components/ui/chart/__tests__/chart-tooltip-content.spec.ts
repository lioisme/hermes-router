import { describe, expect, it } from 'vitest'
import { mount } from '@vue/test-utils'
import ChartTooltipContent from '@/components/ui/chart/ChartTooltipContent.vue'

/**
 * T2:tooltip 的序列标签回落必须是**字段键**,绝不回落数值。
 *
 * 旧形态 `itemConfig?.label || value` 在空模型名(label='')时把请求数当标签,
 * 图上就出现「请求数 → 请求数」;此用例按标签 span 单独断言。
 */
describe('ChartTooltipContent label fallback', () => {
  const labelSpan = (wrapper: ReturnType<typeof mount>) =>
    wrapper.find('span.break-words.text-muted-foreground')

  it('label-missing → 字段键,不是数值', () => {
    const wrapper = mount(ChartTooltipContent, {
      props: { payload: { calls: 42 }, config: { calls: { color: 'var(--chart-1)' } } },
    })
    expect(labelSpan(wrapper).text()).toBe('calls')
    expect(labelSpan(wrapper).text()).not.toBe('42')
  })

  it('label-empty → 字段键(空模型名不再产空标签)', () => {
    const wrapper = mount(ChartTooltipContent, {
      props: {
        payload: { __other_models__: 7 },
        config: { __other_models__: { label: '', color: 'var(--chart-2)' } },
      },
    })
    expect(labelSpan(wrapper).text()).toBe('__other_models__')
  })

  it('label-present → 原样呈现(纯文本模型名/modelLabel)', () => {
    const wrapper = mount(ChartTooltipContent, {
      props: {
        payload: { gpt: 3 },
        config: { gpt: { label: 'gpt-x', color: 'var(--chart-3)' } },
      },
    })
    expect(labelSpan(wrapper).text()).toBe('gpt-x')
  })
})
