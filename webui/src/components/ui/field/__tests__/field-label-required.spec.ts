import { describe, expect, it } from 'vitest'
import { mount } from '@vue/test-utils'
import FieldLabel from '@/components/ui/field/FieldLabel.vue'

/**
 * STRONTIUM_V1 D13(业主令⑮;V371):必填标注。
 *
 * 判据:FieldLabel `required` = 尾随红色星号 + sr-only 必填文案。
 * **FULLVALIDATION_V1 D6(a11y A11-05)改指**:root **禁挂** `aria-required` ——
 * 该属性不允许落在 `label` 角色上(axe `aria-allowed-attr`,critical;/console/models/
 * platform/new 与 /1/edit 各 3 节点实测命中)。必填语义由星号内 `sr-only` 文案承载
 * (下条断言),控件侧的 `required`/`aria-required` 由消费方给 —— 这是 ARIA 的正确归属。
 * (引擎面「提交时才显错」的判据 = `composables/__tests__/use-zod-form.spec.ts`
 * V371 契约组;本件不 import composables —— V26 基元层纯净判据对基元测试同律。)
 */
describe('FieldLabel required 星号(V371)', () => {
  it('required = 星号 + sr-only 文案(root 禁 aria-required);缺省无星号', () => {
    const w = mount(FieldLabel, { props: { required: true, for: 'x' }, slots: { default: '名称' } })
    const star = w.find('[data-slot="field-label-required"]')
    expect(star.exists()).toBe(true)
    expect(star.text()).toContain('*')
    expect(star.find('.sr-only').text().length).toBeGreaterThan(0)
    // 负控:label 角色不允许 aria-required(旧形在此断言 'true' ⇒ 与 axe 判据相悖)
    expect(w.attributes('aria-required')).toBeUndefined()
    const plain = mount(FieldLabel, { props: { for: 'y' }, slots: { default: '备注' } })
    expect(plain.find('[data-slot="field-label-required"]').exists()).toBe(false)
    expect(plain.attributes('aria-required')).toBeUndefined()
  })
})


