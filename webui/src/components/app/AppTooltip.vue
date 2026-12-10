<script setup lang="ts">
/**
 * 全站唯一「悬停/轻点提示」件(OBSIDIAN_V2 D9;业主要求⑪)。
 *
 * 存在理由(两条硬事实,不是风格偏好):
 *  1. reka-ui `TooltipTrigger` 对 `pointerType === 'touch'` 直接 return —— 触屏**永远**
 *     开不出纯 hover 浮层。故 coarse 指针档由本件自管开合,并补齐点外/Esc 关闭
 *     (旧 `HintTooltip` 宣称该能力但未实现:单向 `:open` 而 reka `onClose` 仅 emit)。
 *  2. 宿主(Provider)与延迟参数若由每个单元格自带,`skipDelayDuration` 逐格失效
 *     ⇒ 相邻格之间移动必然「忽隐忽现」。宿主因此收归 App.vue 一处,时序常量入 `lib/float.ts`。
 *
 * 契约:业务面禁再 import `@/components/ui/tooltip`(断言 OV2-10);默认插槽 = 触发元素,
 * `content` 插槽 = 结构化浮层内容(与 `label` 二选一)。
 */
import { useMediaQuery } from '@vueuse/core'
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import { TOOLTIP_SIDE_OFFSET_PX, TOOLTIP_TOUCH_AUTO_CLOSE_MS, hasActionableTrigger } from '@/lib/float'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'

const props = withDefaults(defineProps<{
  /** 纯文本提示;复杂内容用 `content` 插槽 */
  label?: string
  /** 呈现方位(缺省 top;贴近视口边缘时可改 bottom) */
  side?: 'top' | 'bottom' | 'left' | 'right'
  /** 浮层附加类(宽度/换行等) */
  contentClass?: string
  /** 置 true 关闭提示(如值未真截断) */
  disabled?: boolean
  /**
   * IODINE_V1 D2/D4（令③）：共享浮层场景的真实锚点元素。
   * 给出时浮层定位到该元素（而非触发槽）；缺省 = 原行为（触发槽即锚点）。
   * 禁止用 0×0 合成 span + 坐标复制冒充锚点。
   */
  anchorEl?: HTMLElement | null
  /**
   * SILICON_V1 D1:显式受控开合。给出时**完全**接管开合(细/粗指针一致),
   * 供「共享浮层」场景使用(如 `ActivityHeatmap` 的 364 格收口为单枚浮层 ——
   * 锚点由调用方按格移动,开合由调用方按指针/焦点驱动)。缺省 = 现行为:
   * 细指针交 reka 非受控、粗指针由本件自管轻点开合。
   */
  open?: boolean
  /**
   * AMERICIUM_V1 D7(令⑦):浮层内容是否可 hover。共享浮层(UptimeBars/ActivityHeatmap)
   * 传 `false` ⇒ `disableHoverableContent` + `pointer-events-none`,浮层翻转盖住条轨时
   * 不会抢走指针造成「开→关→开」振荡。普通提示缺省 `true`(长文本仍可移入阅读)。
   */
  interactive?: boolean
}>(), {
  label: undefined,
  side: 'top',
  contentClass: undefined,
  disabled: false,
  anchorEl: null,
  open: undefined,
  interactive: true,
})

/**
 * 触屏无 hover;SSR / 无 matchMedia 时按桌面处理(交回 reka 的 hover/focus 语义)。
 * RHODIUM_V1 D12(要求⑫):必须是**反应式**判据 —— 旧形态在 setup 里读一次
 * `matchMedia().matches`,转屏/混合输入设备(触屏笔电拔外接屏)后
 * `:open="coarse ? tapped : undefined"` 会被永久钉在错误一支 ⇒ 提示「有时开、
 * 有时开了不关」这类无法复现的偏移感正是这么来的。`useMediaQuery` 已装,零新依赖。
 */
const coarse = useMediaQuery('(pointer: coarse)')
/** coarse 档自管开合;fine 档传 undefined 交回 reka 非受控 */
const tapped = ref(false)

/** D1:受控档(调用方给 `open`)⇒ 本件的轻点自管逻辑整体让位 */
const controlled = computed(() => props.open !== undefined)
const openState = computed(() => (controlled.value ? props.open : (coarse.value ? tapped.value : undefined)))

/** 触发元素(由 click 的 currentTarget 捕获,供「点外即关」判定) */
let triggerEl: HTMLElement | null = null
let closeTimer: ReturnType<typeof setTimeout> | null = null

/**
 * LUMEN D7(业主要求⑥b「操作时不得既调出 Tooltip 又可操作」):触屏档按触发器**性质**分流。
 *
 * 旧形态无条件 `stopPropagation()` + 翻转 `tapped` —— 但 `stopPropagation` 只阻断
 * **向上**冒泡,被包元素自身的 `@click` 在同一元素上照跑 ⇒ 轻点「复制/改名/删除/解绑」
 * 时**动作与提示同时发生**(reka 自身 `click → onClose` 还额外与 `tapped` 互相覆盖)。
 *
 * 现规则(四象限与裁决函数单源 `lib/float.ts::hasActionableTrigger`):
 *  - 可动作(交互元素且未禁用)⇒ **只执行动作**,本件完全不介入(不开合、不阻断冒泡);
 *  - 静态值 / 禁用件 ⇒ 轻点开合提示(禁用件无动作可竞争,而「为何不可点」恰是最需要
 *    解释的时刻 —— 旧形态此处因不派发 click 而永不可达)。
 */
function onTriggerClick(event: MouseEvent): void {
  if (controlled.value || !coarse.value || props.disabled) return
  if (hasActionableTrigger(event.currentTarget)) return
  // 静态值/禁用件:轻点归提示,且不得连带触发行级动作(实测「点账单行 Token 格」
  // 会连带打开该行详情 ⇒ 浮层刚要关就被遮罩吞掉,业主所见「一闪而过」的另一半成因)
  event.stopPropagation()
  if (event.currentTarget instanceof HTMLElement) triggerEl = event.currentTarget
  tapped.value = !tapped.value
}

function isInside(node: Node | null): boolean {
  const el = node instanceof Element ? node : (node?.parentElement ?? null)
  if (!el) return false
  return !!el.closest('[data-slot="tooltip-content"]') || !!triggerEl?.contains(el)
}

function onPointerDown(event: PointerEvent): void {
  if (isInside(event.target as Node | null)) return
  tapped.value = false
}

function onKeyDown(event: KeyboardEvent): void {
  if (event.key === 'Escape') tapped.value = false
}

function teardown(): void {
  document.removeEventListener('pointerdown', onPointerDown, true)
  document.removeEventListener('keydown', onKeyDown, true)
  if (closeTimer !== null) {
    clearTimeout(closeTimer)
    closeTimer = null
  }
}

watch(tapped, (on) => {
  teardown()
  if (!on) return
  document.addEventListener('pointerdown', onPointerDown, true)
  document.addEventListener('keydown', onKeyDown, true)
  if (TOOLTIP_TOUCH_AUTO_CLOSE_MS > 0) {
    closeTimer = setTimeout(() => { tapped.value = false }, TOOLTIP_TOUCH_AUTO_CLOSE_MS)
  }
})

/** 兄弟浮层互斥:同屏只留一个 tap 开合态 */
watch(() => props.disabled, (off) => { if (off) tapped.value = false })

onBeforeUnmount(teardown)

defineExpose({ close: () => { tapped.value = false } })
</script>

<template>
  <Tooltip
    :open="openState"
    :disabled="props.disabled"
    :disable-hoverable-content="!props.interactive"
  >
    <TooltipTrigger
      as-child
      :reference="props.anchorEl ?? undefined"
      @click="onTriggerClick"
    >
      <slot />
    </TooltipTrigger>
    <TooltipContent
      :side="props.side"
      :side-offset="TOOLTIP_SIDE_OFFSET_PX"
      :class="[props.contentClass, props.interactive ? undefined : 'pointer-events-none']"
    >
      <slot name="content">{{ props.label }}</slot>
    </TooltipContent>
  </Tooltip>
</template>
