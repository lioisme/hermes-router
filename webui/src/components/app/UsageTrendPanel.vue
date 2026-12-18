<script setup lang="ts">
/**
 * CAESIUM_V1 D6(业主要求⑥「折线图不要在列表中,而是在上方有一个通用的组件」)。
 *
 * 趋势图**正文块**的唯一载体:图外色点行(多线/模型视图)+ `TrendChart`(图形语言
 * 单源,PN7/V21)+ 「区间无数据」空态叠加层 / 「分组失败」错误叠加层(互斥)
 * + 250ms 延迟遮罩(`LoadingOverlay` 单源)。
 * 此前这段在两份卡里各写一遍(门户趋势卡 + 提供商模型页),即「一个板块两份骨架」。
 *
 * 刻意**不含** Card 外壳与控件行:时间档/指标菜单属各页自己的表头语义(门户卡有
 * 五档时间档,提供商页只吃页级区间),硬并成一件会把两种布局挤成第三种。
 * 「取数与指标解耦」(SPECTRUM D5 切档零重取)属数据层纪律,由调用方持有。
 *
 * 相位(UI_V4 D5 / ATLAS D3 不回退):`phase=empty` 首次无数据呈骨架(与 ready 同高
 * h-64 ⇒ 零位移);`phase=chart` 图表**常驻渲染**,刷新不卸载;`blank` 区间零点位
 * 时图表仍在、空态以叠加层呈现(禁 v-if 摘除图表造成表头/图表移位)。
 */
import { computed } from 'vue'
import type { UsagePoint } from '@/api'
import LoadingOverlay from '@/components/app/LoadingOverlay.vue'
import ModelTrendLegend from '@/components/app/ModelTrendLegend.vue'
import TrendChart from '@/components/app/TrendChart.vue'
import TrendSeriesLegend from '@/components/app/TrendSeriesLegend.vue'
import { t } from '@/locales'
import { TREND_VIEWS, type TrendSeries, type TrendView } from '@/lib/domain/trend'
import { Skeleton } from '@/components/ui/skeleton'

const props = withDefaults(defineProps<{
  points: UsagePoint[]
  view: TrendView
  granularity?: 'day' | 'hour'
  loading?: boolean
  /** `empty` = 数据从未到过(骨架);`chart` = 图表常驻。 */
  phase?: 'empty' | 'chart'
  /** 区间内零点位 ⇒ 空态叠加层(仅 `phase=chart` 时有意义)。 */
  blank?: boolean
  emptyText?: string
  /** 分组轨取数失败 ⇒ 显式错误叠加(严禁回退单值轨伪装成正常图表)。 */
  error?: boolean
  errorText?: string
  /** WO-141 令⑨ + MAGNESIUM_V1 D5:通用序列覆盖(给出时图例换序列图例) */
  series?: TrendSeries[]
  rows?: Array<Record<string, number | string> & { bucket: string }>
}>(), {
  granularity: 'day',
  loading: false,
  phase: 'chart',
  blank: false,
})

const activeSeries = computed(() => props.series ?? TREND_VIEWS[props.view])
</script>

<template>
  <div
    v-if="props.phase === 'empty'"
    class="flex h-64 items-center justify-center"
    data-trend-phase="empty"
  >
    <Skeleton class="h-full w-full" />
  </div>
  <div
    v-else
    class="relative"
    data-trend-phase="chart"
  >
    <!-- WO-141 令⑨:模型维视图 = 模型图例(色点 + ModelIcon + 模型名,置图表上方)。
         单模型也出图例:业主读的是「模型 + 对应请求数」,一条线同样需要指名。 -->
    <ModelTrendLegend
      v-if="props.series && props.series.length > 0"
      :items="props.series.map(s => ({ key: s.key, label: s.modelLabel ?? s.key, color: s.color, model: s.key }))"
      class="mb-1"
    />
    <TrendSeriesLegend
      v-else-if="activeSeries.length > 1"
      :series="activeSeries"
      class="mb-1"
    />
    <TrendChart
      :points="props.points"
      :view="props.view"
      :granularity="props.granularity"
      :series="props.series"
      :rows="props.rows"
    />
    <div
      v-if="props.error"
      class="absolute inset-0 z-10 flex items-center justify-center text-sm text-muted-foreground"
      role="alert"
      data-trend-error
    >
      {{ props.errorText ?? t('common.loadingError') }}
    </div>
    <div
      v-else-if="props.blank"
      class="absolute inset-0 z-10 flex items-center justify-center text-sm text-muted-foreground"
    >
      {{ props.emptyText ?? t('usageKpi.empty') }}
    </div>
    <LoadingOverlay :active="props.loading" />
  </div>
</template>
