<script setup lang="ts">
/**
 * 扇形统计组合件(UNQUADQUADIUM_V1 令⑥,业主:「邮箱分布用扇形图表,支持查看
 * 每扇的数据」):`@unovis/vue` 官方 `VisDonut` 的 shadcn 式薄封装
 * (`arcWidth: 0` = 纯扇形),零自绘 SVG、零第二图表引擎;色板单源
 * `chartSeriesColor`(`--chart-*` token,与 BarChart/TrendChart 同一图形语言)。
 *
 * 逐扇数据 = 内嵌**图例**(色点 + 标签 + 值 + 占比),悬停图例行高亮对应扇
 * (color 访问器读 activeIndex,非命中扇以 `color-mix` 压淡)—— 取代旧
 * 「柱状图 + 下方明细表」形态(令⑥:明细表退役,逐扇数据由图例承载)。
 * WO-152 令④:扇区悬停另挂 `ChartTooltip`(与折线/柱状同轨,复用
 * `ChartTooltipContent`),显示条目名 + 数值。
 * 空数据态归调用方(四相位 + `ui/empty`,V113);本件只吃就绪数据。
 */
import { VisDonut, VisSingleContainer } from '@unovis/vue'
import { Donut } from '@unovis/ts'
import { computed, reactive, ref, watchEffect } from 'vue'
import { chartSeriesColor } from '@/lib/chart'
import { t } from '@/locales'
import { listFormat } from '@/lib/locale'
import { formatPercent } from '@/lib/format'
import ChartViewport from '@/components/app/ChartViewport.vue'
import { useRevealGate } from '@/composables/useRevealGate'
import { Skeleton } from '@/components/ui/skeleton'
import { ChartContainer, ChartTooltip, ChartTooltipContent, componentToString } from '@/components/ui/chart'
import type { ChartConfig } from '@/components/ui/chart'

/** 单条扇形数据:类别标签 + 值(原值直出;占比由本件按合计派生) */
export interface PieDatum {
  label: string
  value: number
}

const props = withDefaults(
  defineProps<{
    items: PieDatum[]
    /** 值格式化轨(图例与无障碍摘要同一格式器,禁两把尺) */
    valueFormat?: (v: number) => string
  }>(),
  {
    valueFormat: (v: number) => String(v),
  },
)

const total = computed(() => props.items.reduce((a, d) => a + d.value, 0))
const ratioOf = (v: number): number => (total.value > 0 ? v / total.value : 0)

/** 悬停图例行下标(离行 = null ⇒ 全亮) */
const active = ref<number | null>(null)
const colorAccessor = (_d: PieDatum, i: number): string => {
  const base = chartSeriesColor(i)
  return active.value === null || active.value === i
    ? base
    : `color-mix(in srgb, ${base} 35%, transparent)`
}
const valueAccessor = (d: PieDatum): number => d.value

/** 悬停提示配置(WO-152 令④):扇标签 → {label,color};与图例/扇形同吃一张色板。
 *  `ChartTooltipContent` 按 config 键过滤 payload ⇒ 配置必须非空,否则只出标题。 */
const chartConfig = reactive<ChartConfig>({})
watchEffect(() => {
  for (const key of Object.keys(chartConfig)) delete chartConfig[key]
  props.items.forEach((d, i) => {
    chartConfig[d.label] = { label: d.label, color: chartSeriesColor(i) }
  })
})

/** 值轨 = 数值(占比已在图例逐行呈现;tooltip 不把两指标无名单串,见 V29) */
const tooltipValue = (v: number): string => props.valueFormat(v)

/** 扇形 datum 形状 = {label,value};投影成 ChartTooltipContent 期望的 `{标签: 值}`。 */
const tooltipTemplate = componentToString(
  chartConfig,
  ChartTooltipContent,
  { hideLabel: true, valueFormatter: tooltipValue },
  () => props.items.map(d => `${d.label}:${d.value}`).join('|'),
  (d: PieDatum) => ({ [d.label]: d.value }),
)
/** 扇区悬停触发(unovis 官方 `Donut.selectors.segment`;缺省无 tooltip 时不挂空表) */
const tooltipTriggers = tooltipTemplate ? { [Donut.selectors.segment]: tooltipTemplate } : {}

/** 无障碍摘要(图形对读屏不可读 ⇒ 给一句类别与总量;分隔符 = 语种制式) */
const ariaSummary = computed(() =>
  t('usageHub.seriesSummary', {
    series: listFormat().format(props.items.map(d => d.label)),
    total: props.valueFormat(total.value),
  }),
)

const engineHost = ref<HTMLElement | null>(null)
const gate = useRevealGate({ host: engineHost })
</script>

<template>
  <div class="flex flex-col gap-4">
    <div
      ref="engineHost"
      class="relative h-64 w-full shrink-0"
      :aria-busy="!gate.ready.value"
      :data-content-ready="gate.ready.value ? 'true' : 'false'"
    >
      <div
        class="h-full"
        :inert="gate.ready.value ? undefined : true"
        :aria-hidden="gate.ready.value ? undefined : 'true'"
      >
        <ChartContainer
          :config="chartConfig"
          role="img"
          :aria-label="ariaSummary"
          class="aspect-auto h-full w-full [&_svg]:max-w-full"
        >
          <ChartViewport class="h-full">
            <!-- eslint-disable vue/attribute-hyphenation (camelCase 是 unovis 契约:
                 @unovis/vue 只 camelize 已声明 prop,连字符形态会落成 config['arc-width']) -->
            <VisSingleContainer
              :data="items"
              :margin="{ top: 8, right: 8, bottom: 8, left: 8 }"
              :on-render-complete="gate.onRenderComplete"
            >
              <VisDonut
                :value="valueAccessor"
                :color="colorAccessor"
                :arcWidth="0"
                :padAngle="0.01"
                :cornerRadius="2"
                :duration="0"
              />
              <!-- WO-152 令④:扇区悬停显示数据详情(标签 + 数值 + 占比) -->
              <ChartTooltip :triggers="tooltipTriggers" />
            </VisSingleContainer>
            <!-- eslint-enable vue/attribute-hyphenation -->
          </ChartViewport>
        </ChartContainer>
      </div>
      <div
        v-if="!gate.ready.value && !gate.failed.value"
        class="absolute inset-0 z-10 rounded-md bg-card"
        data-testid="pie-reveal-gate"
      >
        <Skeleton class="h-full w-full" />
      </div>
      <div
        v-else-if="gate.failed.value"
        class="absolute inset-0 z-10 flex items-center justify-center rounded-md bg-card p-4 text-center"
        data-testid="pie-render-error"
      >
        <span class="text-sm text-muted-foreground">{{ t('common.loadingError') }}</span>
      </div>
    </div>
    <!-- 逐扇数据图例(色点 + 标签 + 值 + 占比;悬停高亮对应扇)。
         词面纪律(LUMEN D8/V28 机检):muted 词面挂容器(li),插值 span 不带
         muted 类 —— 与 ModelTrendLegend 同一合法形态。 -->
    <ul
      class="flex flex-wrap gap-x-5 gap-y-2 text-sm text-muted-foreground"
      data-testid="pie-legend"
    >
      <!-- eslint-disable-next-line vuejs-accessibility/mouse-events-have-key-events, vuejs-accessibility/no-static-element-interactions -- 图例悬停仅高亮扇区;每项标签/值/占比已是常驻文本 -->
      <li
        v-for="(d, i) in items"
        :key="d.label"
        class="flex min-w-0 max-w-full items-start gap-2"
        @mouseenter="active = i"
        @mouseleave="active = null"
      >
        <span
          class="mt-1.5 size-2.5 shrink-0 rounded-full"
          :style="{ background: chartSeriesColor(i) }"
          aria-hidden="true"
        />
        <!-- 业主令④:卡内长标签换行,禁截断(三扇并排时域名/平台名会超一列宽)。 -->
        <span class="min-w-0 break-words">{{ d.label }}</span>
        <span class="font-medium tabular-nums text-foreground">{{ valueFormat(d.value) }}</span>
        <span class="tabular-nums">{{ formatPercent(ratioOf(d.value)) }}</span>
      </li>
    </ul>
  </div>
</template>
