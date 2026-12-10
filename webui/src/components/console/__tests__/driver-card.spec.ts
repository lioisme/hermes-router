import { describe, expect, it } from 'vitest'
import { mount } from '@vue/test-utils'
import type { ProviderDriver } from '@/api'
import DriverCard from '@/components/console/DriverCard.vue'

/**
 * ACTINIUM_V1 D7:驱动卡「整卡即导航」判据(任务书 AC-01/AC-02/AC-03)。
 *
 * 业主令①逐字:「提供商驱动列表中要求不要有『选择此驱动』的标志。而是点击卡片
 * 即可进入编辑配置界面」。判据 = 卡片渲染为**唯一一枚链接**(href 带 `?driver=`),
 * 卡内**零按钮**,可访问名由相邻驱动名承担。
 */
const DRIVER: ProviderDriver = {
  name: 'opencode',
  display_name: 'OpenCode',
  description: 'Zen / Go inference',
  protocols: ['openai-completions', 'anthropic-messages'],
  credential_acquisition: ['api_key'],
  account_kinds: [],
  credential_schema: [],
  form_schema: [],
  icon_key: 'opencode',
}

const mountCard = () => mount(DriverCard, {
  props: { driver: DRIVER },
  global: {
    stubs: {
      RouterLink: {
        props: ['to'],
        template: '<a :href="typeof to === \'string\' ? to : `${to.path}?driver=${to.query.driver}`"><slot /></a>',
      },
    },
  },
})

describe('DriverCard(ACTINIUM D7)', () => {
  it('整卡 = 唯一链接,且 href 指向配置态(令①)', () => {
    const wrapper = mountCard()
    const links = wrapper.findAll('a[href]')
    expect(links).toHaveLength(1)
    expect(links[0]!.attributes('href')).toBe('/console/providers/new?driver=opencode')
    wrapper.unmount()
  })

  it('卡内零按钮(旧「选择此驱动」标志不得回潮)', () => {
    const wrapper = mountCard()
    expect(wrapper.findAll('button')).toHaveLength(0)
    wrapper.unmount()
  })

  it('卡面承载身份三件:驱动图标 / 展示名 / 协议徽标', () => {
    const wrapper = mountCard()
    expect(wrapper.text()).toContain('OpenCode')
    expect(wrapper.text()).toContain('OpenAI Chat Completions')
    expect(wrapper.text()).toContain('opencode')
    // 图标:池内命中 ⇒ 内联 sprite;未命中 ⇒ 本项目图标兜底(ACTINIUM D8)
    const hasGlyph = wrapper.find('[data-brand-icon]').exists() || wrapper.find('[data-brand-fallback]').exists()
    expect(hasGlyph, '驱动卡必须呈现图标(命中或兜底)').toBe(true)
    wrapper.unmount()
  })

  it('选中态以 aria-current 暴露(URL 驱动的选择态)', () => {
    const wrapper = mount(DriverCard, {
      props: { driver: DRIVER, selected: true },
      global: { stubs: { RouterLink: { props: ['to'], template: '<a><slot /></a>' } } },
    })
    expect(wrapper.find('a').attributes('aria-current')).toBe('true')
    wrapper.unmount()
  })
})
