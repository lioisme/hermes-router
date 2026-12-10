import { mount } from '@vue/test-utils'
import { describe, expect, it } from 'vitest'
import { nextTick } from 'vue'
import { Eye, EyeOff } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import PasswordInput from '@/components/app/PasswordInput.vue'
import { t } from '@/locales'

/**
 * DYSPROSIUM_V1 D2(V-DY-01):密码显隐 = 单枚 MorphIcon **单实例** prop 驱动变形。
 * 旧 v-if/v-else 双实例 = 换件(零变形过渡面);CopyButton 范式(PROMETHIUM D9)=
 * 动态 `:icon` 交 morphicons spring 衔接。判据 = 实例数恒 1 ∧ `icon` prop 随
 * visible 切换(Eye⇄EyeOff)∧ aria-label 随态(common.show/hide)∧ defaultVisible 契约保持。
 */

describe('PasswordInput 显隐切换 (DYSPROSIUM V-DY-01)', () => {
  it('single-instance-icon-morph: 恰一枚 MorphIcon 且 icon prop 随 visible 驱动(Eye⇄EyeOff)', async () => {
    const wrapper = mount(PasswordInput)
    const morph = wrapper.findComponent(MorphIcon)

    expect(morph.exists(), '密码框图标必须经 MorphIcon 渲染').toBe(true)
    expect(wrapper.findAll('svg'), '显隐切换必须是同一枚 MorphIcon 实例变形(禁双实例换件)').toHaveLength(1)
    // 缺省掩码态:展示「显示(Eye)」语义 —— 图标 = 即将执行的隐/显动作
    expect(morph.props('icon'), '掩码态图标 = Eye').toBe(Eye)

    const btn = wrapper.find('button')
    expect(btn.attributes('aria-label'), '掩码态按钮语义 = 显示').toBe(t('common.show'))

    await btn.trigger('click')
    await nextTick()

    expect(morph.props('icon'), '点击后 = EyeOff(«隐藏»语义)').toBe(EyeOff)
    expect(btn.attributes('aria-label'), '明文态按钮语义 = 隐藏').toBe(t('common.hide'))
    expect(wrapper.findAll('svg'), '切换前后实例数恒 1').toHaveLength(1)
    wrapper.unmount()
  })

  it('default-visible-contract: defaultVisible 初态明文,图标语义反向', async () => {
    const wrapper = mount(PasswordInput, { props: { defaultVisible: true } })
    const morph = wrapper.findComponent(MorphIcon)

    expect(morph.props('icon'), 'defaultVisible=true 初态 = EyeOff(«隐藏»提示)').toBe(EyeOff)
    expect(wrapper.find('button').attributes('aria-label')).toBe(t('common.hide'))
    expect(wrapper.findAll('svg')).toHaveLength(1)
    wrapper.unmount()
  })
})