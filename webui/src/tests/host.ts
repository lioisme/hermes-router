/**
 * STACK_V1 QG-03:单元级挂载的**浮层宿主**替身。
 *
 * 为什么需要它:`TooltipProvider` 的唯一宿主是 `App.vue`(不变量 V61 / 臂 `RH-12a` 禁止
 * `components/**` 自带第二枚 Provider),而单测从不挂 `App.vue` ⇒ 旧形态只能在
 * `tests/setup.ts` 里把 `ui/tooltip` 四件套整体打桩。代价是**组件面结构上观察不到开合**
 * (内容恒在 DOM),凡「必须真 Provider 才暴露」的缺陷(宿主缺失、延迟时序、触发器不是叶子、
 * 禁用态不派发)全都要等到 e2e 那一层才可能红 —— 而 e2e 是最贵的一层。
 *
 * 本文件把「宿主」显式化:被测件坐在与 `App.vue` **同一份延迟常量**(`lib/float.ts`)的真
 * Provider 里,reka 的 Portal 缺省把浮层挂到 `document.body`(与旧桩同位 ⇒ `wrapper.text()`
 * 仍不会把提示正文算进单元格文本)。差别只在于**浮层内容现在要先开出来才存在** ——
 * 这正是 QG-03 要的能力:能断言显隐,也就真能失败。
 *
 * 用法:`mountInHost(Page, { props, slots, global: { plugins: [router] } })`;
 * 需要被测实例本身时用 `wrapper.findComponent(Page).vm`(宿主只是外层,不是被测根)。
 */
import { mount } from '@vue/test-utils'
import { defineComponent, h } from 'vue'
import type { Component, Slot, VNodeProps } from 'vue'
import type { ComponentMountingOptions } from '@vue/test-utils'
import { TooltipProvider } from '@/components/ui/tooltip'
import { TOOLTIP_DELAY_MS, TOOLTIP_SKIP_DELAY_MS } from '@/lib/float'

export function mountInHost<C extends Component>(
  sut: C,
  options: ComponentMountingOptions<C> = {},
) {
  const { props, slots, ...rest } = options as {
    props?: Record<string, unknown>
    slots?: Record<string, unknown>
  } & Record<string, unknown>
  const Host = defineComponent({
    name: 'AppTestHost',
    setup() {
      return () =>
        h(TooltipProvider, {
          delayDuration: TOOLTIP_DELAY_MS,
          skipDelayDuration: TOOLTIP_SKIP_DELAY_MS,
        }, {
          default: () => h(sut, (props ?? {}) as VNodeProps, toRawSlots(slots)),
        })
    },
  })
  return mount(Host, rest as Parameters<typeof mount>[1])
}

/** 槽对象转成 Vue 的原始槽形态(调用方给的是「名 → 渲染函数」,与 reka/VT 同形) */
function toRawSlots(slots: Record<string, unknown> | undefined): Record<string, Slot> {
  return Object.fromEntries(
    Object.entries(slots ?? {}).map(([name, render]) => [name, render as Slot]),
  )
}
