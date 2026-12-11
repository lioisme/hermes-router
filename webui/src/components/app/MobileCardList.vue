<script setup lang="ts">
/**
 * MobileCardList(业主令 2026-12-11 第二批⑥⑦):
 * 移动端卡片列表宿主——单边框容器 + 分隔线行 + 新 API 范式
 * (mobile-card-list:单容器 divide-y、卡内标题+徽标、两列字段网格)。
 * 页面只给 `rows` 与默认插槽(行模板),骨架/空态在本件内统一,不各页现拼。
 * 渲染分支由 StackTable 的 `#mobile` 槽在窄容器 (<46rem) 时启用;
 * 桌面仍走同一 StackTable 的官方 Table,不产生双 DOM、不双份状态。
 */
import { Database } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { computed } from 'vue'
import { Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from '@/components/ui/empty'
import { Skeleton } from '@/components/ui/skeleton'

const props = withDefaults(defineProps<{
  rows: unknown[]
  loading?: boolean
  /** 空态标题/描述(默认 common.noResults 由页面给;本件只承载官方 Empty 习语)。 */
  emptyTitle?: string
  emptyDescription?: string
  testid?: string
}>(), { loading: false, emptyTitle: undefined, emptyDescription: undefined, testid: 'mobile-card-list' })

const showLoading = computed(() => props.loading)
const isEmpty = computed(() => !props.loading && props.rows.length === 0)

</script>

<template>
  <div
    v-if="showLoading"
    class="divide-y overflow-hidden rounded-lg border"
    :data-testid="`${testid}-loading`"
    aria-busy="true"
  >
    <div v-for="i in 4" :key="i" class="flex flex-col gap-2.5 px-3.5 py-3">
      <div class="flex items-center justify-between gap-3">
        <Skeleton class="h-4 w-32" />
        <Skeleton class="h-5 w-16 rounded-md" />
      </div>
      <div class="grid grid-cols-2 gap-x-4 gap-y-2.5">
        <div v-for="j in 4" :key="j" class="min-w-0 space-y-1">
          <Skeleton class="h-3 w-10" />
          <Skeleton class="h-4 w-full" />
        </div>
      </div>
    </div>
  </div>
  <div
    v-else-if="isEmpty"
    class="rounded-lg border p-6"
    :data-testid="`${testid}-empty`"
  >
    <Empty class="border-none p-0">
      <EmptyHeader>
        <EmptyMedia variant="icon">
          <MorphIcon :icon="Database" reducedMotion="user" class="size-6" />
        </EmptyMedia>
        <EmptyTitle v-if="emptyTitle">{{ emptyTitle }}</EmptyTitle>
        <EmptyDescription v-if="emptyDescription">{{ emptyDescription }}</EmptyDescription>
      </EmptyHeader>
      <slot name="empty" />
    </Empty>
  </div>
  <div
    v-else
    class="divide-y overflow-hidden rounded-lg border"
    :data-testid="testid"
  >
    <slot />
  </div>
</template>
