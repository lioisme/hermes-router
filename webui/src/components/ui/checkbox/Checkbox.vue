<script setup lang="ts">
import type { CheckboxRootEmits, CheckboxRootProps } from 'reka-ui'

import type { HTMLAttributes } from 'vue'
import { Check } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { reactiveOmit } from '@vueuse/core'
import { CheckboxRoot, useForwardPropsEmits } from 'reka-ui'
import { cn } from '@/lib/utils'

const props = defineProps<CheckboxRootProps & { class?: HTMLAttributes['class'] }>()
const emits = defineEmits<CheckboxRootEmits>()

const delegatedProps = reactiveOmit(props, 'class')

const forwarded = useForwardPropsEmits(delegatedProps, emits)
</script>

<template>
  <CheckboxRoot
    v-slot="slotProps"
    data-slot="checkbox"
    v-bind="forwarded"
    :class="cn('border-input dark:bg-input/30 data-[state=checked]:bg-primary data-[state=checked]:text-primary-foreground dark:data-[state=checked]:bg-primary data-[state=checked]:border-primary aria-invalid:aria-checked:border-primary aria-invalid:border-destructive dark:aria-invalid:border-destructive/50 focus-visible:border-ring focus-visible:ring-ring/50 aria-invalid:ring-destructive/20 dark:aria-invalid:ring-destructive/40 flex size-4 items-center justify-center rounded-[4px] border shadow-xs transition-shadow group-has-disabled/field:opacity-[var(--disabled-opacity)] focus-visible:ring-3 aria-invalid:ring-3 peer relative shrink-0 outline-none after:absolute after:-inset-x-3 after:-inset-y-2 pointer-coarse:after:-inset-3.5 disabled:cursor-not-allowed disabled:opacity-[var(--disabled-opacity)]', props.class)"
  >
    <!-- OSMIUM_V1 D1(不变量 V64,性能腿):
         上游这里包一层 `CheckboxIndicator` = reka `Presence`,而 `usePresence` 每次显隐都读
         `getComputedStyle(el).animationName`。单选无感,**表头全选 100 行**时变成
         「改一格 DOM → 强制样式重算」交替 100 次 = O(n²) 布局抖动(CPU profile 实测该一枚
         函数占 85.7% 自身时间,单次点击 480–2000ms,正是业主点名的「全选一卡一卡」)。
         指标改直出:`aria-checked` 才是状态真身(在 root 上),图标是装饰 ⇒ 零 Presence、
         零额外读取。`data-slot="checkbox-indicator"` 与上游 class 串原样保留(外部选择器不破)。 -->
    <slot v-if="slotProps.state !== false" v-bind="slotProps">
      <span
        data-slot="checkbox-indicator"
        class="[&>svg]:size-3.5 grid place-content-center text-current transition-none"
      >
        <MorphIcon :icon="Check" reducedMotion="user" />
      </span>
    </slot>
  </CheckboxRoot>
</template>
