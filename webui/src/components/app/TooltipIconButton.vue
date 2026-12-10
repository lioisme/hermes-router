<script setup lang="ts">
/**
 * 图标动作钮 + 提示(UNQUADUNIUM_V1 令②):全站唯一「带 tooltip 的图标按钮」工厂。
 *
 * 与 `HintIcon` 的分工:有动作(校验/查看/刷新/改名/删除)用本件;纯口径提示用 HintIcon。
 * 焦点环收为 1px(`focus-visible:ring-1` 覆盖 Button cva 的 3px),鼠标点击零选中框,
 * 键盘仍可见;禁用态由 Button 原生语义承担。
 */
import type { VariantProps } from 'class-variance-authority'
import type { Component } from 'vue'
import { MorphIcon, type IconInput } from 'morphicons/vue'
import { Button } from '@/components/ui/button'
import type { buttonVariants } from '@/components/ui/button'
import AppTooltip from './AppTooltip.vue'

type Bv = VariantProps<typeof buttonVariants>

const props = withDefaults(defineProps<{
  /** 无障碍名 + 浮层文本 */
  label: string
  icon: Component
  variant?: Bv['variant']
  size?: Bv['size']
  disabled?: boolean
  testId?: string
  class?: string
}>(), {
  variant: 'ghost',
  size: 'icon-sm',
  disabled: false,
  testId: undefined,
  class: '',
})

const emit = defineEmits<{ click: [] }>()

function iconOf(): IconInput {
  return props.icon as unknown as IconInput
}
</script>

<template>
  <AppTooltip :label="props.label">
    <Button
      :variant="props.variant"
      :size="props.size"
      :disabled="props.disabled"
      :aria-label="props.label"
      :data-testid="props.testId"
      :class="['focus-visible:ring-1', props.class]"
      @click="emit('click')"
    >
      <MorphIcon
        :icon="iconOf()"
        reducedMotion="user"
      />
    </Button>
  </AppTooltip>
</template>
