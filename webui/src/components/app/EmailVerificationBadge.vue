<script setup lang="ts">
/**
 * 邮箱验证状态徽标(ATLAS_V1 D5):三态标准化标记 ——
 * 未绑定(email 为 null,优先判定)/ 未验证 / 已验证;
 * 色板经 lib/status toneToVisual(success/warning/muted),说明经 shadcn Tooltip。
 */
import { computed } from 'vue'
import { t } from '@/locales'
import { Badge } from '@/components/ui/badge'
import AppTooltip from '@/components/app/AppTooltip.vue'

const props = defineProps<{
  /** null = 未绑定邮箱 */
  email: string | null
  /** 邮箱验证位(仅 email 非空时有意义) */
  verified: boolean
}>()

const state = computed<'unbound' | 'unverified' | 'verified'>(() => {
  if (props.email === null || props.email === '') return 'unbound'
  return props.verified ? 'verified' : 'unverified'
})

const badgeClass = computed(() => {
  switch (state.value) {
    case 'verified':
      return 'border-transparent bg-success/10 text-success-foreground'
    case 'unverified':
      return 'border-transparent bg-warning/10 text-warning-foreground'
    default:
      return 'bg-muted text-foreground'
  }
})

const label = computed(() => {
  switch (state.value) {
    case 'verified':
      return t('users.emailVerified')
    case 'unverified':
      return t('users.emailUnverified')
    default:
      return t('users.emailUnbound')
  }
})
</script>

<template>
  <AppTooltip :label="label">
    <Badge
      variant="secondary"
      :class="badgeClass"
    >
      {{ label }}
    </Badge>
  </AppTooltip>
</template>
