import { describe, expect, it } from 'vitest'
import { mount } from '@vue/test-utils'
import { defineComponent, nextTick, ref } from 'vue'
import { VisCrosshair, VisStackedBar, VisTooltip, VisXYContainer } from '@unovis/vue'
import BarChart from '@/components/app/BarChart.vue'

/**
 * NICKEL_V1 D3(第四十八次业主后令③「切档后悬停没有 tooltip;修复且与切换菜单无关」)
 * —— **回连契约的真容器判据**(V334/V335)。
 *
 * 为什么必须是**真 @unovis** 挂载:`Webui/src/components/app/__tests__/bar-chart.spec.ts`
 * 把 `@unovis/vue` 整体打桩(为锁接线)⇒ 容器-十字线之间的真实接纳链在单测里**不存在**,
 * 缺陷因此长期只在真机暴露(审计 §4 V-013)。本件不打桩,直打三层事实:
 *  ① 容器接纳:`container.config.crosshair` = 当前实例(非空);
 *  ② 元素入树:十字线 `g` 挂在容器 svg 内(`data-vis-xy-container svg`);
 *  ③ 监听绑定:svg 上有 `mousemove.crosshair`(d3 的 `__on` 表)。
 * 末例是**负控**:带数据身份 key 的重挂载必然失联 ⇒ 证明前三例不是恒真空门禁。
 */

/** 结构类型(避开对 @unovis 内部类型面的依赖) */
interface ContainerLike {
  config?: { crosshair?: unknown }
  updateContainer?: (c: Record<string, unknown>, preventRender?: boolean) => void
}
interface CrosshairLike {
  element?: Element
  container?: { node?: () => Element }
}
interface NodeLike extends Element {
  __on?: Array<{ type: string }>
}

function containerOf(wrapper: ReturnType<typeof mount>): ContainerLike | undefined {
  const api = wrapper.findComponent(VisXYContainer)
  if (!api.exists()) return undefined
  return (api.vm as unknown as { component?: ContainerLike }).component
}

function crosshairOf(wrapper: ReturnType<typeof mount>): CrosshairLike | undefined {
  const api = wrapper.findComponent(VisCrosshair)
  if (!api.exists()) return undefined
  return (api.vm as unknown as { component?: CrosshairLike }).component
}

/** 回连三真(容器接纳 + 元素入树 + 监听绑定) */
function wiring(wrapper: ReturnType<typeof mount>) {
  const container = containerOf(wrapper)
  const ch = crosshairOf(wrapper)
  const accepted = !!container?.config?.crosshair
  const attached = !!(ch?.element && ch.element.parentNode)
  const svgNode = ch?.container?.node?.() as NodeLike | undefined
  const bound = !!svgNode?.__on?.some(o => o.type === 'mousemove')
  return { accepted, attached, bound, same: container?.config?.crosshair === ch }
}

const rows = (multiplier: number) => [
  { label: '03-01', values: [10 * multiplier, 4 * multiplier] },
  { label: '03-02', values: [20 * multiplier, 8 * multiplier] },
]

const host = defineComponent({
  components: { BarChart },
  setup() {
    const data = ref(rows(1))
    const bump = () => { data.value = rows(2) }
    return { data, bump }
  },
  template: `
    <div>
      <button data-t="bump" @click="bump" />
      <BarChart :series="data" :series-label="['a', 'b']" orientation="vertical" />
    </div>`,
})

/** 负控宿主:模拟旧形态(十字线挂数据身份 key) */
const keyedHost = defineComponent({
  components: { VisXYContainer, VisStackedBar, VisCrosshair, VisTooltip },
  setup() {
    const key = ref('k1')
    const x = (_d: unknown, i: number) => i
    const y = (d: { values: number[] }) => d.values[0]
    return { key, data: rows(1), x, y, tpl: () => '<div>tip</div>', bump: () => { key.value = 'k2' } }
  },
  template: `
    <div>
      <button data-t="bump-key" @click="bump" />
      <VisXYContainer :data="data" :x-domain="[0, 2]" :y-domain="[0, 30]">
        <VisStackedBar :x="x" :y="[y]" :color="['red']" :duration="0" />
        <VisCrosshair :key="key" :x="x" :y="y" :template="tpl" :visibility-threshold="0" :circle-radius="0" />
        <VisTooltip />
      </VisXYContainer>
    </div>`,
})

async function settle(n = 4) {
  for (let i = 0; i < n; i += 1) await nextTick()
}

describe('图表十字线回连契约(NICKEL D3)', () => {
  it('挂载即回连:三真齐备(容器接纳 + 元素入树 + mousemove 已绑)', async () => {
    const wrapper = mount(host, { attachTo: document.body })
    await settle()
    const w = wiring(wrapper)
    expect(w.accepted, '容器 config.crosshair 必须非空(否则悬停链整条不存在)').toBe(true)
    expect(w.attached, '十字线 g 元素必须入树').toBe(true)
    expect(w.bound, 'svg 上必须绑有 mousemove.crosshair').toBe(true)
    expect(w.same, '容器接纳的必须是当前实例').toBe(true)
    wrapper.unmount()
  })

  it('数据身份变更(切档/切口径)后实例不重挂载且回连保持', async () => {
    const wrapper = mount(host, { attachTo: document.body })
    await settle()
    const first = crosshairOf(wrapper)
    await wrapper.find('[data-t="bump"]').trigger('click')
    await settle()
    const second = crosshairOf(wrapper)
    expect(second, '十字线实例必须跨数据变更存活(禁数据身份 key)').toBe(first)
    const w = wiring(wrapper)
    expect(w.accepted && w.attached && w.bound, '数据变更后回连三真必须保持').toBe(true)
    wrapper.unmount()
  })

  it('负控:带数据身份 key 的重挂载必然失联(证明判据非空转)', async () => {
    const wrapper = mount(keyedHost, { attachTo: document.body })
    await settle()
    expect(wiring(wrapper).accepted, '负控初态必须已回连').toBe(true)
    await wrapper.find('[data-t="bump-key"]').trigger('click')
    await settle()
    const w = wiring(wrapper)
    expect(
      w.accepted || w.attached || w.bound,
      '重挂载后必须失联 —— 本判据失守说明它测不到真实缺陷',
    ).toBe(false)
    wrapper.unmount()
  })
})
