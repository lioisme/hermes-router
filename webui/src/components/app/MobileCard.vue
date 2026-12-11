<script setup lang="ts">
/**
 * MobileCard(业主令 2026-12-11 第二批⑥⑦):
 * 移动端单行卡——标题(身份)+ 状态徽标同行，字段两列网格，动作页脚。
 * 设计基线 = NewAPI mobile-card-list/card-row-content 的信息层级，
 * 落地为本仓令牌与官方基元，不复制 React 代码。
 * 身份可换行或全值直出（禁为凑行宽静默省略）；次要字段入网格、关键字段整行。
 */
import { computed } from 'vue'
import { cn } from '@/lib/utils'

interface Props {
  title?: string
  selected?: boolean
  testid?: string
}

const props = withDefaults(defineProps<Props>(), { title: undefined, selected: false, testid: undefined })

const checked = computed(() => props.selected)
defineSlots<{
  default?: () => unknown
  title?: () => unknown
  badge?: () => unknown
  actions?: () => unknown
  leading?: () => unknown
}>()
</script>

<template>
  <div
    class="px-3.5 py-3"
    :class="cn('[background-color:var(--data-table-card-bg,var(--table-row))]', checked && 'bg-muted/40')"
    :data-testid="testid"
    :data-selected="checked ? '' : undefined"
  >
    <div class="flex min-w-0 items-start gap-2">
      <slot name="leading" />
      <div class="flex min-w-0 flex-1 flex-wrap items-start gap-x-2 gap-y-1">
        <div class="min-w-0 flex-1 basis-40">
          <slot name="title">
            <p v-if="title" class="min-w-0 text-sm leading-snug font-medium break-words">{{ title }}</p>
          </slot>
        </div>
        <slot name="badge" />
      </div>
    </div>
    <div class="mt-2 min-w-0">
      <slot />
    </div>
    <div
      v-if="$slots.actions"
      class="mt-2.5 flex flex-wrap items-center gap-1.5 border-t pt-2.5"
    >
      <slot name="actions" />
    </div>
  </div>
</template>
