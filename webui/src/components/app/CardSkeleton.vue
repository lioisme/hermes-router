<script setup lang="ts">
/**
 * 卡片骨架(统一轮廓):Card 外壳 + 标题/说明 + N 行内容或一整块图表区。
 *
 * 只用于首载占位;尺寸与真实 Card/CardHeader/CardContent 同源,避免骨架→内容
 * 的轮廓跳动。业务面禁止再手写裸 Skeleton 拼卡片轮廓。
 */
import { Card, CardContent, CardHeader } from '@/components/ui/card'
import { Skeleton } from '@/components/ui/skeleton'

withDefaults(defineProps<{
  rows?: number
  header?: boolean
  /** 图表/封面等整块内容的高度类;给出时替代行骨架 */
  block?: string
}>(), {
  rows: 4,
  header: true,
  block: undefined,
})
</script>

<template>
  <Card data-testid="card-skeleton">
    <CardHeader v-if="header" class="gap-2">
      <Skeleton class="h-5 w-40" />
      <Skeleton class="h-4 w-64 max-w-full" />
    </CardHeader>
    <CardContent class="flex flex-col gap-3">
      <Skeleton v-if="block" :class="block" />
      <template v-else>
        <Skeleton
          v-for="i in rows"
          :key="i"
          class="h-10 w-full"
        />
      </template>
    </CardContent>
  </Card>
</template>
