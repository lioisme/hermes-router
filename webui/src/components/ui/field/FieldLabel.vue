<script setup lang="ts">
import type { HTMLAttributes } from 'vue'
import { cn } from '@/lib/utils'
import { Label } from '@/components/ui/label'
import { t } from '@/locales'

const props = withDefaults(defineProps<{
  class?: HTMLAttributes['class']
  /**
   * STRONTIUM_V1 D13(业主令⑮):必填标注 —— true = 尾随红色星号 + 读屏「必填」文案。
   * FULLVALIDATION_V1 D6(A11-05):**不再在 `<label>` 上挂 `aria-required`** ——
   * 该属性不允许落在 label 角色上(axe `aria-allowed-attr` critical),且语义已由星号内的
   * `sr-only` 文案承载(见模板),故删除即零损失。
   */
  required?: boolean
}>(), {
  required: false,
})
</script>

<template>
  <Label
    data-slot="field-label"
    :class="cn(
      'has-data-[state=checked]:bg-primary/5 has-data-[state=checked]:border-primary/30 dark:has-data-[state=checked]:border-primary/20 dark:has-data-[state=checked]:bg-primary/10 gap-2 group-data-[disabled=true]/field:opacity-[var(--disabled-opacity)] has-[>[data-slot=field]]:rounded-md has-[>[data-slot=field]]:border *:data-[slot=field]:p-3 group/field-label peer/field-label flex w-fit leading-snug',
      'has-[>[data-slot=field]]:w-full has-[>[data-slot=field]]:flex-col',
      props.class,
    )"
  >
    <slot />
    <!-- 必填星号:视觉 = text-destructive;读屏 = 星号前置 sr-only「必填」文案 -->
    <span
      v-if="props.required"
      class="text-destructive"
      data-slot="field-label-required"
    ><span class="sr-only">{{ t('validation.required') }}</span>*</span>
  </Label>
</template>
