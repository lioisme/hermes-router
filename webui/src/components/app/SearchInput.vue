<script setup lang="ts">
/**
 * SearchInput(UNHEXBIUM W1,业主令①):搜索框**唯一实现**。
 *
 * 旧形态 5 种宽度写法 + 图标 class 词序两版(`w-64` / `w-full max-w-56` /
 * `w-full max-w-xs` / `ml-auto w-full sm:w-64` / Input 自带 `pl-8`)。
 * 本件收口 = 官方 `Input` + `MorphIcon(Search)` 固定 `pl-8`、缺省宽 `w-full sm:w-64`;
 * 宽度只经 `width` prop 表达(禁调用点再拼尺寸类)。
 */
import { MorphIcon } from 'morphicons/vue'
import { Search } from 'lucide'
import { Input } from '@/components/ui/input'

const props = withDefaults(defineProps<{
  modelValue: string
  placeholder: string
  testid?: string
  /** 宽度档(整类串,单源由调用方给语义宽度;缺省 = 常规表搜索) */
  width?: string
  /** MAGNESIUM_V1(令④):数据源未就绪 = 语义性禁用,与同排筛选器同一视觉 */
  disabled?: boolean
}>(), {
  testid: undefined,
  width: 'w-full sm:w-64',
  disabled: false,
})

const emit = defineEmits<{ 'update:modelValue': [string] }>()

function onInput(v: string | number) {
  emit('update:modelValue', String(v))
}
</script>

<template>
  <div class="relative" :class="props.width">
    <MorphIcon
      :icon="Search"
      reducedMotion="user"
      class="pointer-events-none absolute top-1/2 left-2.5 size-4 -translate-y-1/2 text-muted-foreground"
    />
    <Input
      :model-value="props.modelValue"
      class="pl-8"
      :placeholder="props.placeholder"
      :aria-label="props.placeholder"
      :data-testid="props.testid"
      :disabled="props.disabled"
      autocomplete="off"
      @update:model-value="onInput"
    />
  </div>
</template>
