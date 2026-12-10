<script setup lang="ts">
/**
 * 行内启停开关单源(ProvidersPage / CredentialsPage 同款)。
 * busy 语义 = `disabled`;切换由调用方落实 API。
 */
import { Switch } from '@/components/ui/switch'

const props = withDefaults(defineProps<{
  active: boolean
  disabled?: boolean
  label?: string
  testid?: string
}>(), {
  disabled: false,
  label: undefined,
  testid: undefined,
})

const emit = defineEmits<{ (e: 'update:active', value: boolean): void }>()
</script>

<template>
  <Switch
    :model-value="props.active"
    :disabled="props.disabled"
    :aria-label="props.label"
    :data-testid="props.testid"
    @update:model-value="(v: boolean) => emit('update:active', v)"
  />
</template>
