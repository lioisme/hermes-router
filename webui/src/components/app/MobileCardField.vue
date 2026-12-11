<script setup lang="ts">
/**
 * MobileCardField(业主令 2026-12-11 第二批⑥):
 * 卡内字段——标签在上、值在下；`span="full"` 独占整行（密钥/长文本/地址），
 * 缺省半宽入两列网格。值允许换行，禁单行省略关键信息（调用点用 TruncatedText
 * 时必须配全值载体，见既有纪律）。
 */
import { computed } from 'vue'
import { cn } from '@/lib/utils'

const props = withDefaults(defineProps<{
  label: string
  span?: 'half' | 'full'
  mono?: boolean
}>(), { span: 'half', mono: false })

const cls = computed(() => cn('min-w-0 space-y-0.5', props.span === 'full' && 'col-span-2'))
</script>

<template>
  <div :class="cls">
    <p class="text-xs font-medium tracking-wide text-muted-foreground uppercase">{{ label }}</p>
    <div class="min-w-0 text-sm leading-snug break-words" :class="mono && 'font-mono text-xs'">
      <slot />
    </div>
  </div>
</template>
