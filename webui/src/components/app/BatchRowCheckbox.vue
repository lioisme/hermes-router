<script setup lang="ts">
/**
 * 批量勾选行内复选框（UNTRITRIUM 批5 / O-99 根修切面）。
 *
 * 选择态经**键级响应式**在组件内自取（`ids.has(id)`，ids 恒为同一 Set 引用
 * —— NEXUS_V2 D7 原位增删），父行 v-memo 因此**免携带选择依赖**：
 * toggleAll 不再触发整表行 re-patch，只有本组件各自轻量更新。
 */
import { computed } from 'vue'
import { Checkbox } from '@/components/ui/checkbox'

const props = defineProps<{
  /** 当前页可选 id 集（响应式 Set；原位增删） */
  ids: Set<number | string>
  id: number | string
  label?: string
  disabled?: boolean
}>()

const emit = defineEmits<{ (e: 'toggle'): void }>()

const checked = computed(() => props.ids.has(props.id))
</script>

<template>
  <Checkbox
    :model-value="checked"
    :disabled="disabled"
    :aria-label="label"
    @update:model-value="emit('toggle')"
  />
</template>
