<script lang="ts">
import type { HTMLAttributes } from 'vue'
import type { ChartConfig } from '.'
import { useId } from 'reka-ui'
import { computed, toRefs } from 'vue'
import { cn } from '@/lib/utils'
import { provideChartContext } from '.'
import ChartStyle from './ChartStyle.vue'
</script>

<script setup lang="ts">
const props = defineProps<{
  id?: HTMLAttributes['id']
  class?: HTMLAttributes['class']
  config: ChartConfig
  cursor?: boolean
}>()

defineSlots<{
  default: {
    id: string
    config: ChartConfig
  }
}>()

const { config } = toRefs(props)
const uniqueId = useId()
const chartId = computed(() => `chart-${props.id || uniqueId.replace(/:/g, '')}`)

provideChartContext({
  id: uniqueId,
  config,
})
</script>

<template>
  <div
    data-slot="chart"
    :data-chart="chartId"
    :class="cn(
      // NOVA_V1 D5:轴文字仅取色 + tabular-nums(工作选择器);ORION v5 卡片色
      // 光晕描边五件套撤销 —— 4px 描边在网格线/折线穿越文字处挖出断口,构成
      // 相对 aafdb67 基线的观感回归;网格色显式钉牌 --border,消除对 unovis
      // 内建默认(#e8e9ef/#6c778c)的隐式依赖,亮暗双主题跟随。
      `cn-chart [&_[axis-type]_text]:!fill-muted-foreground [&_[axis-type]_text]:tabular-nums flex flex-col aspect-video justify-center text-xs [&_[data-vis-xy-container]]:h-full [&_[data-vis-single-container]]:h-full h-full [&_[data-vis-xy-container]]:w-full [&_[data-vis-single-container]]:w-full w-full `,
      props.class,
    )"
    :style="{
      '--vis-tooltip-padding': '0px',
      '--vis-tooltip-background-color': 'transparent',
      '--vis-tooltip-border-color': 'transparent',
      '--vis-tooltip-text-color': 'none',
      '--vis-tooltip-shadow-color': 'none',
      '--vis-tooltip-backdrop-filter': 'none',
      '--vis-crosshair-circle-stroke-color': 'transparent',
      '--vis-crosshair-line-stroke-width': cursor ? '1px' : '0px',
      '--vis-axis-grid-color': 'var(--border)',
      '--vis-font-family': 'var(--font-sans)',
    }"
  >
    <slot :id="uniqueId" :config="config" />
    <ChartStyle :id="chartId" />
  </div>
</template>
