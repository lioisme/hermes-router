<script setup lang="ts">
/**
 * 详情弹窗的分组标题条(GERMANIUM_V1 D3 / V158,业主令①「指标按类型分类排序」)。
 *
 * 存在的理由:详情弹窗曾把 16 枚 `KvRow` 平铺成一列 —— 同一类事实(时效 / 计量 /
 * 成本)彼此不相邻,读的时候要自己归类。分组顺序唯一声明位 =
 * `lib/metrics.ts::DETAIL_GROUP_ORDER`(判据 = metrics.spec 的序列断言)。
 *
 * 只组合官方件(`Separator` + 排版令牌),不写任何新样式机制。
 */
import { Separator } from '@/components/ui/separator'

defineProps<{ label: string }>()
</script>

<template>
  <div class="flex flex-col gap-1">
    <Separator />
    <p class="text-2xs font-medium tracking-wide text-muted-foreground uppercase">
      {{ label }}
    </p>
  </div>
</template>
