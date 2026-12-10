import { describe, expect, it } from 'vitest'
import { h, nextTick } from 'vue'
import { mountInHost } from '@/tests/host'
import AppTooltip from '@/components/app/AppTooltip.vue'
import { TooltipTrigger } from '@/components/ui/tooltip'

/**
 * AMERICIUM_V1 D7(第九十二次业主令⑦):共享浮层的 `anchorEl` 必须落到
 * reka 的 `TooltipTrigger.reference`(而不是 `TooltipContent` 的未知属性)。
 *
 * 旧形态把 `reference` 绑在 `TooltipContent` 上 ⇒ 锚点恒为整组触发器,
 * UptimeBars 的浮层在条轨上方/下方摆动,叠加内容可 hover 就形成闪烁。
 */
describe('AppTooltip 共享锚点 (AMERICIUM D7 令⑦)', () => {
  it('anchorEl 绑到 TooltipTrigger.reference', async () => {
    const anchor = document.createElement('span')
    anchor.id = 'anchor-cell'
    document.body.appendChild(anchor)
    const wrapper = mountInHost(AppTooltip, {
      props: { open: true, anchorEl: anchor, label: 'x' },
      slots: { default: () => h('span', { id: 'trigger' }, 'v') },
    })
    const trigger = wrapper.findComponent(TooltipTrigger)
    expect(trigger.exists()).toBe(true)
    expect(trigger.props('reference')).toBe(anchor)
    await nextTick()
    // 内容节点不得再带 reference 属性(旧绑错位的可观察残留)
    const content = document.body.querySelector('[data-slot="tooltip-content"]')
    expect(content).not.toBeNull()
    expect(content?.getAttribute('reference')).toBeNull()
    wrapper.unmount()
    anchor.remove()
    document.body.innerHTML = ''
  })

  it('无 anchorEl 时 reference 回落 undefined(触发槽自身 = 原行为)', () => {
    const wrapper = mountInHost(AppTooltip, {
      props: { open: true, label: 'x' },
      slots: { default: () => h('span', { id: 'trigger' }, 'v') },
    })
    const trigger = wrapper.findComponent(TooltipTrigger)
    expect(trigger.props('reference')).toBeUndefined()
    wrapper.unmount()
    document.body.innerHTML = ''
  })
})
