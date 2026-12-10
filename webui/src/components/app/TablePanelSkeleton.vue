<script setup lang="ts">
/**
 * 表格面板骨架(统一轮廓):Card 外壳 + 工具条 + 表头 + N 行 + 分页条。
 *
 * 与真实面板同构(FilterBar + StackTable + PagerBar);默认不带 CardHeader ——
 * 台账页的页题由 PageHeader 承担,骨架再画一遍标题就是轮廓漂移。
 * `bare` 供「页面已自有 Card/CardHeader,只缺表体」的场景使用。
 */
import { PAGE_SIZE_DEFAULT } from '@/lib/list'
import { Card, CardContent, CardHeader } from '@/components/ui/card'
import { Skeleton } from '@/components/ui/skeleton'

withDefaults(defineProps<{
  rows?: number
  header?: boolean
  toolbar?: boolean
  pager?: boolean
  /** 只渲染面板内容(不套 Card/表头),用于已自有 Card 的页面 */
  bare?: boolean
  /** 真实 CardContent 的纵向节奏:台账 3、双 Source 面板 4 */
  gap?: 3 | 4
}>(), {
  rows: PAGE_SIZE_DEFAULT,
  header: false,
  toolbar: true,
  pager: true,
  bare: false,
  gap: 3,
})
</script>

<template>
  <Card v-if="!bare" data-testid="table-panel-skeleton">
    <CardHeader v-if="header" class="gap-2 pb-4">
      <Skeleton class="h-5 w-48" />
      <Skeleton class="h-4 w-72 max-w-full" />
    </CardHeader>
    <CardContent :class="['flex flex-col', gap === 4 ? 'gap-4' : 'gap-3']">
      <div v-if="toolbar" class="flex flex-col items-start gap-2 sm:flex-row sm:flex-wrap sm:items-center">
        <Skeleton class="h-9 w-full sm:w-56" />
        <Skeleton class="h-9 w-full sm:w-32" />
        <Skeleton class="h-9 w-full sm:ml-auto sm:w-28" />
      </div>
      <Skeleton class="h-9 w-full" />
      <Skeleton
        v-for="i in rows"
        :key="i"
        class="h-9 w-full"
      />
      <Skeleton v-if="pager" class="mt-2 h-8 w-full" />
    </CardContent>
  </Card>
  <div v-else class="flex flex-col gap-2" data-testid="table-panel-skeleton">
    <div v-if="toolbar" class="flex flex-col items-start gap-2 sm:flex-row sm:flex-wrap sm:items-center">
      <Skeleton class="h-9 w-full sm:w-56" />
      <Skeleton class="h-9 w-full sm:w-32" />
      <Skeleton class="h-9 w-full sm:ml-auto sm:w-28" />
    </div>
    <Skeleton class="h-9 w-full" />
    <Skeleton
      v-for="i in rows"
      :key="i"
      class="h-9 w-full"
    />
    <Skeleton v-if="pager" class="mt-2 h-8 w-full" />
  </div>
</template>
