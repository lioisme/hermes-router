<script setup lang="ts">
/**
 * 可见性行内切换单源(ProvidersPage / CredentialsPage 同款)。
 * `public = true` ⇔ 公开;`false` ⇔ 私有。切换调用方负责 API 与 busy 状态。
 */
import type { AcceptableValue } from '@/components/ui/select'
import { Select, SelectContent, SelectItem, SelectTrigger } from '@/components/ui/select'
import { t } from '@/locales'

const props = withDefaults(defineProps<{
  public: boolean
  disabled?: boolean
  label?: string
}>(), {
  disabled: false,
  label: undefined,
})

const emit = defineEmits<{ (e: 'update:public', value: boolean): void }>()
</script>

<template>
  <Select
    :model-value="props.public ? 'public' : 'private'"
    :disabled="props.disabled"
    @update:model-value="(v: AcceptableValue) => emit('update:public', v === 'public')"
  >
    <SelectTrigger class="w-full" :aria-label="props.label ?? t('provider.visibility')">
      <span class="min-w-0">{{ props.public ? t('provider.visibilityPublic') : t('provider.visibilityPrivate') }}</span>
    </SelectTrigger>
    <SelectContent>
      <SelectItem value="public">{{ t('provider.visibilityPublic') }}</SelectItem>
      <SelectItem value="private">{{ t('provider.visibilityPrivate') }}</SelectItem>
    </SelectContent>
  </Select>
</template>
