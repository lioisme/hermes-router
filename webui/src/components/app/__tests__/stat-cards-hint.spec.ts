import { describe, expect, it } from 'vitest'
import { mount } from '@vue/test-utils'
import StatCards, { type StatItem } from '@/components/app/StatCards.vue'

/** 浮层依赖全站 provider;单测以透传桩保留触发器与 content 槽。 */
const AppTooltipStub = {
  name: 'AppTooltip',
  props: ['label'],
  template: '<div><slot /><slot name="content" /></div>',
}

const mountCards = (items: StatItem[]) =>
  mount(StatCards, {
    props: { items },
    global: { stubs: { AppTooltip: AppTooltipStub } },
  })

/**
 * 业主令⑪:tooltip 多值必须一行一个,禁用 `·` 单行拼接。
 * StatCards → HintIcon 的可访问名以「；」连接(读屏可断句),浮层内容走数组逐行。
 */
describe('StatCards 多值口径提示', () => {
  it('hint 数组不再拼成 `·` 单串;aria-label 逐值分隔', () => {
    const wrapper = mountCards([{
      label: '请求数',
      value: '10',
      hint: ['成功 8', '失败 2'],
    }])
    const hint = wrapper.find('[data-testid="stat-hint"]')
    expect(hint.exists()).toBe(true)
    expect(hint.attributes('aria-label')).toBe('成功 8；失败 2')
    expect(hint.attributes('aria-label')).not.toContain('·')
    // content 槽逐行:两行分别落在独立 span,不使用 `·` 连接。
    const lines = wrapper.findAll('span').map(s => s.text()).filter(Boolean)
    expect(lines).toContain('成功 8')
    expect(lines).toContain('失败 2')
    expect(lines.join('|')).not.toContain('·')
    wrapper.unmount()
  })

  it('单值 hint 保持原文', () => {
    const wrapper = mountCards([{ label: '费用', value: '$1', hint: '单均 $0.01' }])
    expect(wrapper.find('[data-testid="stat-hint"]').attributes('aria-label')).toBe('单均 $0.01')
    wrapper.unmount()
  })
})
