<script setup lang="ts">
/**
 * 图外序列色点行(PINNACLE_V1 D7·R6 / MOLYBDENUM_V1 D16):多序列视图的序列标识。
 * 静态 HTML、不进 ChartContainer —— ORION v3「图例占位高度致折线区移位」根因
 * 隔离(O7 禁的是 SVG 内 ChartLegendContent,本件与其无关)。
 *
 * 两种来源同一呈现:`series`(词典键的趋势线集)或 `names`(数据派生序列名,
 * 如堆叠柱的模型名 —— 名称来自载荷,不可能有 MessageKey)。色板两侧同吃
 * `lib/chart.ts::chartSeriesColor`,禁「图例色 ≠ 图形色」的第二份色序。
 */
import { computed } from 'vue'
import { VisBulletLegend } from '@unovis/vue'
import type { TrendSeries } from '@/lib/domain/trend'
import { chartSeriesColor } from '@/lib/chart'
import { t } from '@/locales'

const props = defineProps<{
  series?: TrendSeries[]
  names?: string[]
}>()

/**
 * URANIUM_V1 D9(令⑩):图例改由在册图表引擎的 `VisBulletLegend` 渲染
 * (成熟开源组件库;本件只做「数据 → items 形状」的纯映射,零视觉图元)。
 */
const items = computed(() =>
  props.names
    ? props.names.map((n, i) => ({ name: n, color: chartSeriesColor(i) }))
    // 模型维序列的呈现名是纯文本 modelLabel(不可翻译);i18n 键只作兜底。
    : (props.series ?? []).map(s => ({ name: s.modelLabel ?? t(s.label), color: s.color })),
)
</script>

<template>
  <VisBulletLegend
    class="text-xs text-muted-foreground"
    :items="items"
  />
</template>
