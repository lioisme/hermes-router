<script setup lang="ts">
/**
 * 用户分析面板的首载骨架(T6):异步 chunk 到达前由 `defineAsyncComponent`
 * 的 `loadingComponent` 直接渲染,与面板内主骨架同形同布局。
 */
import CardSkeleton from '@/components/app/CardSkeleton.vue'
import StatCards from '@/components/app/StatCards.vue'
</script>

<template>
  <div class="flex flex-col gap-4" data-testid="users-analytics-loading">
    <StatCards :items="[]" loading :skeleton-count="5" />
    <div class="grid gap-4 @3xl/main:grid-cols-2">
      <CardSkeleton :rows="3" />
      <CardSkeleton :rows="3" />
    </div>
    <CardSkeleton :rows="5" />
  </div>
</template>
