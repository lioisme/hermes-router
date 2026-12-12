<script setup lang="ts">
/**
 * 表格面板骨架（统一轮廓）：Card 外壳 + 工具条 + 表头 + N 行 + 分页条。
 *
 * 与真实面板同构：`CardContent` 纵向节奏（gap 0/3/4）、`TableHead h-10`、
 * `TableCell p-2`（单行 36px，双行 48px）、`PagerBar mt-4`。行体用 `divide-y`
 * 对齐真实表格的 `border-b`，不再用行间 gap 拼第二套节奏。
 *
 * `bare` 供「页面已自有 Card/CardHeader，只缺表体」的场景使用；bare 同样吃
 * `gap`，不再硬编码 `gap-2`。
 */
import { PAGE_SIZE_DEFAULT } from '@/lib/list'
import { Card, CardContent, CardHeader } from '@/components/ui/card'
import { Skeleton } from '@/components/ui/skeleton'

withDefaults(defineProps<{
  rows?: number
  header?: boolean
  toolbar?: boolean
  pager?: boolean
  /** 只渲染面板内容（不套 Card/表头），用于已自有 Card 的页面 */
  bare?: boolean
  /** 真实 CardContent 的纵向节奏：无 / 3 / 4（默认 3） */
  gap?: 0 | 3 | 4
  /** 行高档：单行 36px（默认）或双行 48px */
  rowHeight?: 'compact' | 'two-line'
}>(), {
  rows: PAGE_SIZE_DEFAULT,
  header: false,
  toolbar: true,
  pager: true,
  bare: false,
  gap: 3,
  rowHeight: 'compact',
})

const gapClass = (gap: 0 | 3 | 4) => (gap === 0 ? 'gap-0' : gap === 4 ? 'gap-4' : 'gap-3')
const rowClass = (rowHeight: 'compact' | 'two-line') =>
  rowHeight === 'two-line' ? 'h-12' : 'h-9'
</script>

<template>
  <Card v-if="!bare" data-testid="table-panel-skeleton">
    <CardHeader v-if="header" class="gap-2 pb-4">
      <Skeleton class="h-5 w-48" />
      <Skeleton class="h-4 w-72 max-w-full" />
    </CardHeader>
    <CardContent :class="['flex flex-col', gapClass(gap)]">
      <template v-if="toolbar">
        <div class="flex flex-col items-start gap-2 sm:flex-row sm:flex-wrap sm:items-center">
          <Skeleton class="h-9 w-full sm:w-56" />
          <Skeleton class="h-9 w-full sm:w-32" />
          <Skeleton class="h-9 w-full sm:ml-auto sm:w-28" />
        </div>
      </template>
      <Skeleton class="h-10 w-full" />
      <div class="divide-y overflow-hidden rounded-md border">
        <Skeleton
          v-for="i in rows"
          :key="i"
          :class="['w-full rounded-none', rowClass(rowHeight)]"
        />
      </div>
      <Skeleton v-if="pager" class="mt-4 h-8 w-full" />
    </CardContent>
  </Card>
  <div
    v-else
    :class="['flex flex-col', gapClass(gap)]"
    data-testid="table-panel-skeleton"
  >
    <template v-if="toolbar">
      <div class="flex flex-col items-start gap-2 sm:flex-row sm:flex-wrap sm:items-center">
        <Skeleton class="h-9 w-full sm:w-56" />
        <Skeleton class="h-9 w-full sm:w-32" />
        <Skeleton class="h-9 w-full sm:ml-auto sm:w-28" />
      </div>
    </template>
    <Skeleton class="h-10 w-full" />
    <div class="divide-y overflow-hidden rounded-md border">
      <Skeleton
        v-for="i in rows"
        :key="i"
        :class="['w-full rounded-none', rowClass(rowHeight)]"
      />
    </div>
    <Skeleton v-if="pager" class="mt-4 h-8 w-full" />
  </div>
</template>
