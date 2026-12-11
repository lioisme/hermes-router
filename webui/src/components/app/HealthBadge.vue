<script setup lang="ts">
/**
 * 凭证/上游模型健康徽标(TELLURIUM_V1)。
 *
 * 纯呈现:状态文案由调用方按域翻译,本件只负责色板与详情浮层。
 * `state` 闭集 = active/cooling/disabled;`detail` = 原因/到期时间等可读说明。
 */
import { computed } from 'vue'
import { Badge } from '@/components/ui/badge'
import AppTooltip from '@/components/app/AppTooltip.vue'

const props = withDefaults(defineProps<{
  state: 'active' | 'cooling' | 'open' | 'retired'
  label: string
  detail?: string
}>(), {
  detail: '',
})

const variant = computed<'secondary' | 'outline' | 'destructive'>(() => {
  switch (props.state) {
    case 'active':
      return 'secondary'
    case 'cooling':
    case 'open':
      return 'outline'
    default:
      return 'destructive'
  }
})

const tone = computed(() => {
  switch (props.state) {
    case 'active':
      return 'border-transparent bg-success/10 text-success-foreground'
    case 'cooling':
    case 'open':
      return 'border-transparent bg-warning/10 text-warning-foreground'
    default:
      return ''
  }
})
</script>

<template>
  <AppTooltip v-if="detail" :label="detail">
    <Badge :variant="variant" :class="tone" data-testid="health-badge">{{ label }}</Badge>
  </AppTooltip>
  <Badge v-else :variant="variant" :class="tone" data-testid="health-badge">{{ label }}</Badge>
</template>
