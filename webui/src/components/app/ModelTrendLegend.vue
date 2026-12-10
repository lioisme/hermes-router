<script setup lang="ts">
/**
 * WO-141 令⑨:模型维趋势图例(色点 + 模型图标 + 模型名),置于图表上方 ——
 * 与「全部/输入/输出/缓存」图例同位同形态,分析对象从指标换成模型(前五 + 其它)。
 * 「其它」(空模型名)图标落站点兜底(ModelIcon 未命中 = 本站图标,DESIGN.md 律)。
 */
import ModelIcon from '@/components/app/ModelIcon.vue'

defineProps<{
  items: Array<{ key: string, label: string, color: string, model: string }>
}>()
</script>

<template>
  <div class="flex flex-wrap items-center gap-x-4 gap-y-1">
    <span
      v-for="it in items"
      :key="it.key"
      class="inline-flex items-center gap-1.5 text-xs text-muted-foreground"
    >
      <span
        class="inline-block size-2 shrink-0 rounded-sm"
        :style="{ background: it.color }"
        aria-hidden="true"
      />
      <ModelIcon :name="it.model" size="size-4" />
      <span class="truncate">{{ it.label }}</span>
    </span>
  </div>
</template>
