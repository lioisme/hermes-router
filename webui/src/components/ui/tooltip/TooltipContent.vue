<script setup lang="ts">
import type { TooltipContentEmits, TooltipContentProps } from 'reka-ui'
import type { HTMLAttributes } from 'vue'
import { reactiveOmit } from '@vueuse/core'
import { TooltipArrow, TooltipContent, TooltipPortal, useForwardPropsEmits } from 'reka-ui'
import { cn } from '@/lib/utils'

defineOptions({
  inheritAttrs: false,
})

/**
 * CHROMIUM_R38(业主第三十一次后令 R7「提示要在消费者中间显示」):
 * 上游不给 `align` / `collisionPadding` 缺省 ⇒ floating-ui 走自己的缺省
 * (`align:'center'` 其实是 floating-ui 的 align,但 reka 声明为 `required:false`
 * 且**无本地默认**,调用点 0/14 传值 ⇒ 实际几何由库隐式决定,近边时贴边、
 * 靠上时上下飘)。对中与边距是**呈现一致性**问题,只有基元能给缺省 ——
 * 逐调用点手写 = 第二事实源(本仓 `side` 使用率 0/14 已证调用点不会主动传)。
 *
 * UNPENTENNIUM D4(令④):反色底上的次级文本弱化档 —— 内容插槽里 `text-muted-foreground`
 * (KvRow/UptimeBars 等内容骨架)原值坐在反色深底上仅 3.59:1(日)/2.48:1(夜) ⇒ 作用域覆写。
 * UNHEXBIUM W3(令③):覆写值改为**令牌** `--tooltip-muted`(唯一声明位 index.css),
 * 本文件不再手算 color-mix;底/字亦改吃 `--tooltip`/`--tooltip-foreground`(全站唯一浮层面)。
 * 门禁 = `scripts/validation/theme_contract.mjs`(令牌齐全 + 成对对比度) + `icon_contrast.mjs`。
 */
const props = withDefaults(defineProps<TooltipContentProps & { class?: HTMLAttributes['class'] }>(), {
  sideOffset: 0,
  align: 'center',
  collisionPadding: 8,
})

const emits = defineEmits<TooltipContentEmits>()

const delegatedProps = reactiveOmit(props, 'class')
const forwarded = useForwardPropsEmits(delegatedProps, emits)
</script>

<template>
  <TooltipPortal>
    <TooltipContent
      data-slot="tooltip-content"
      v-bind="{ ...forwarded, ...$attrs }"
      :class="cn('data-open:animate-in data-open:fade-in-0 data-open:zoom-in-95 data-[state=delayed-open]:animate-in data-[state=delayed-open]:fade-in-0 data-[state=delayed-open]:zoom-in-95 data-closed:animate-out data-closed:fade-out-0 data-closed:zoom-out-95 data-[side=bottom]:slide-in-from-top-2 data-[side=left]:slide-in-from-right-2 data-[side=right]:slide-in-from-left-2 data-[side=top]:slide-in-from-bottom-2 inline-flex items-center gap-1.5 rounded-md px-3 py-1.5 text-xs has-data-[slot=kbd]:pr-1.5 **:data-[slot=kbd]:relative **:data-[slot=kbd]:isolate **:data-[slot=kbd]:z-50 **:data-[slot=kbd]:rounded-sm [--muted-foreground:var(--tooltip-muted)] bg-tooltip text-tooltip-foreground z-50 w-fit max-w-xs origin-(--reka-tooltip-content-transform-origin)', props.class)"
    >
      <slot />

      <TooltipArrow class="size-2.5 rotate-45 rounded-xs bg-tooltip fill-tooltip z-50 translate-y-[calc(-50%_-_2px)]" />
    </TooltipContent>
  </TooltipPortal>
</template>
