<script setup lang="ts">
/**
 * 趋势图纯视觉体(APEX_V1 D3-R4 抽取;HORIZON_V1 D9 线集反转;OBSIDIAN_V2 要求④再反转):
 * 图形语言单源 = 恰三视图(请求数 1 线 + 渐变面积 / 成功率 2 线钉 [0,100] /
 * **Token 四线 = 全部 + 输入 + 输出 + 缓存**,symlog 共轴,序列定义单源
 * `lib/trend.ts::TOKEN_SERIES`,折线/图例/Tooltip/表内悬停四处同源)。
 * 契约反转留痕:HORIZON D9「total 出线集」的成因是 total≈prompt 像素重合,而现行
 * 线集含 uncached_input(非 prompt),重合条件不存在 ⇒ total 升回线集首位。
 * tooltip 与线集同源后不再需要派生汇总行(TREND_DERIVED_SUMMARY 已退役)。
 * 轴刻度单位轨外侧(VANTAGE D2)+ autoMargin 缺省 + X 轴 show-grid + h-64 +
 * crosshair/tooltip 全序列(SUMMIT D6 外侧基线维持,O7 光晕/图例禁令不触)。
 * 消费方:UsageTrendCard(装配筛选与取数)/ 提供商 ⑧ 用量区 / 全局用量页。
 * 取数与视图解耦归消费方(切换零重取,SPECTRUM D5 不回退)。
 */
import { VisArea, VisAxis, VisLine, VisXYContainer } from '@unovis/vue'
import { computed, reactive, ref, watchEffect } from 'vue'
import type { UsagePoint } from '@/api'
import { lang, t } from '@/locales'
import { formatAxisDay, formatAxisHour, formatAxisPercent, formatPercent } from '@/lib/format'
import { formatQty, formatAxisQty } from '@/lib/number'
import { adaptiveScale, logScale, percentScale, type AxisScale } from '@/lib/chart'
import {
  parseBucket,
  pickAxisTicks,
  toTrendRows,
  TREND_VIEWS,
  trendViewPercentAxis,
  type TrendRow,
  type TrendSeries,
  type TrendView,
} from '@/lib/domain/trend'
import ChartViewport from '@/components/app/ChartViewport.vue'
import { useChartCrosshair, type ChartContainerHandle, type ChartCrosshairHandle } from '@/composables/useChartCrosshair'
import { useRevealGate } from '@/composables/useRevealGate'
import { Skeleton } from '@/components/ui/skeleton'
import HScroll from '@/components/app/HScroll.vue'
import { componentToString } from '@/components/ui/chart'
import {
  ChartContainer,
  ChartCrosshair,
  ChartTooltip,
  ChartTooltipContent,
  type ChartConfig,
} from '@/components/ui/chart'

const props = defineProps<{
  points: UsagePoint[]
  view: TrendView
  granularity: 'day' | 'hour'
  /**
   * 通用序列覆盖(WO-141 令⑨的模型维 + MAGNESIUM_V1 用户分析);
   * 给出时线集与数据行整体取此(`points` 仍作空态/宽度兜底判据)。
   */
  series?: TrendSeries[]
  rows?: Array<Record<string, number | string> & { bucket: string }>
}>()

const activeSeries = computed(() => props.series ?? TREND_VIEWS[props.view])
// 通用行(动态键 = 线集 key)桶行;访问器全部 `Number(p[key] ?? 0)` 兜底,
// 此处按 TrendRow 断言(缺省计量字段不被访问,运行时安全)。
const activeRows = computed(() => (props.rows ?? toTrendRows(props.points)) as TrendRow[])
const percentView = computed(() => trendViewPercentAxis(props.view))
/** 通用序列视图(线性共轴;单值轨 Token 视图的 symlog 不适用动态线集) */
const grouped = computed(() => !!props.series)

// RECTIFY_V1 T6.2(G-R7a)+ ATLAS_V1 D1(G-V1a):componentToString 在 setup 期
// 捕获 config 引用,契约要求「同一引用原位更新」(chart/utils.ts)—— 禁用
// computed(每次求值新对象 → 捕获值永久 stale);稳定 reactive 对象原位换键。
// PINNACLE D7:单键 → 视图内多键;HORIZON D9:再补派生汇总键 —— config 键集
// ⊇ VisLine 线集(多出的派生键只进 tooltip,不产生折线/图例)。
const chartConfig = reactive<ChartConfig>({})
watchEffect(() => {
  for (const k of Object.keys(chartConfig)) delete chartConfig[k]
  // OBSIDIAN_V2 要求②④:config 键集 == VisLine 线集(派生汇总行已退役),
  // 故折线、图例、Tooltip 三者序列数与序恒一致(旧形态 tooltip 4 行 / 线 3 条)。
  // WO-141 令⑨:模型维序列 label = 纯文本模型名(modelLabel 优先)。
  for (const s of activeSeries.value) {
    chartConfig[s.key] = { label: s.modelLabel ?? t(s.label), color: s.color }
  }
})

// POLONIUM_V1 D1:桶键经单源取键器(day=`date` / hour=`datetime`),禁直读字段名
// 绘制面吃 `TrendRow`(P0LONIUM D1:行内 `bucket` 已由 `usagePointTime` 归一,
// 故此处不再依赖 wire 的时间键形态)
const xAccessor = (p: TrendRow) => parseBucket(p.bucket)

// PINNACLE D7·P6(symlog 维持)+ HORIZON D9:Token 视图三线绘制域 log1p(v)
// (单调、零值兼容、绝对值语义经 expm1 反刻度还原);无流量桶的 null 原样
// 透传 → VisLine 断线(fallbackValue 缺省 undefined,unovis 语义)。
// 成功率视图绘制 ×100(轴域 0..100);tooltip 恒吃 payload 原始值,互不污染。
const yFor = (key: string) => (p: TrendRow): number | null => {
  const s = activeSeries.value.find(x => x.key === key)
  if (!s) return 0
  const v = s.value(p)
  if (v === null) return null
  return !grouped.value && props.view === 'tokens' ? Math.log1p(v) : v
}

// ZIRCONIUM_V1 D4(业主令④):Y 域与刻度**由数据派生且顶刻度必达数据峰值的
// nice 上界** —— 旧 `num-ticks=5` 交 d3 nice-step 的隐式顶刻度可低于数据峰值
// (Token 视图读起来像被钉死在 485.2M 而峰值 1.172B),整体退役。
// 域/刻度单源 = `lib/chart.ts`(线性/对数/有界钉域三轨);successRate [0,100]
// 是唯一合法例外(比率语义,非数据自适应范畴)。
const yScale = computed<AxisScale>(() => {
  if (props.view === 'successRate') return percentScale()
  let max = 0
  let min = Number.POSITIVE_INFINITY
  for (const p of activeRows.value) {
    for (const s of activeSeries.value) {
      const v = s.value(p)
      if (v === null) continue
      if (v > max) max = v
      if (v < min) min = v
    }
  }
  const minV = Number.isFinite(min) ? min : 0
  // TOPAZ_V1 D8:非百分比轨按量自适应(高位窄幅去 0 基);tokens 仍走 symlog,
  // 但下界同样自适应(log 空间 niceFloor)。WO-141 令⑨:模型维视图 = 线性自适应。
  return !grouped.value && props.view === 'tokens'
    ? logScale(max, minV)
    : adaptiveScale(minV, max)
})

function axisLabel(d: number | Date): string {
  const date = new Date(d)
  return props.granularity === 'hour' ? formatAxisHour(date) : formatAxisDay(date)
}

// SPECTRUM_V1 D2 红线:tooltip 吃 payload 原始值 —— 成功率视图 0..1 直接
// formatPercent(视图二两线同单位 %;视图一/三同单位绝对量,formatQty)。
const crosshairTemplate = componentToString(
  chartConfig,
  ChartTooltipContent,
  {
    labelFormatter: (d: number | Date) => axisLabel(d),
    valueFormatter: (v: number) => (percentView.value ? formatPercent(v) : formatQty(v)),
  },
  () => `${props.view}-${props.series?.map(s => s.key).join('|') ?? ''}-${lang.value}`,
)

// 轴刻度单位轨(VANTAGE_V1 D2,业主要求②):一律缩写带单位,禁长串直出。
// symlog 绘制域先反变换回绝对值再缩写(禁对 log 值做单位换算);成功率走百分号轨。
const yTickFormat = (v: number): string => {
  if (percentView.value) return formatAxisPercent(v)
  return !grouped.value && props.view === 'tokens'
    ? formatAxisQty(Math.expm1(v))
    : formatAxisQty(v)
}

/** 横滑最小宽度(UI_V4 D6):每数据点 24px,下限 560、上限 1600 */
const minWidth = computed(() => Math.min(1600, Math.max(560, activeRows.value.length * 24)))

/**
 * X 轴刻度 = **从真实数据桶里挑**(LUMEN D2,业主要求①「时间重叠显示」)。
 * 宽度入参复用上面的 `minWidth`(同源;它是容器真实宽的下界 ⇒ 刻度数保守低估
 * = 不可能重叠),禁在此另估像素或引入 ResizeObserver。
 */
const xTicks = computed<number[]>(() =>
  pickAxisTicks(activeRows.value.map(xAccessor), v => axisLabel(v), minWidth.value))

/** 回连契约(NICKEL D3/V335):依赖 = 视图 + 语言(旧 key 的两枚身份) */
const containerRef = ref<ChartContainerHandle | null>(null)
// MENDELEVIUM_V1 D4(令⑦):一体呈现门 —— 未就绪整组 inert + 骨架盖板,
// 引擎 render pass + 图元落位 + 双 rAF 后同帧揭示(TrendChart 无门史 = 两段式风险面)。
const engineHost = ref<HTMLElement | null>(null)
const gate = useRevealGate({ host: engineHost })
const crosshairRef = ref<ChartCrosshairHandle | null>(null)
useChartCrosshair(containerRef, crosshairRef, () => `${props.view}-${lang.value}`)

/**
 * D5b 十字线吸附点着色 = **该线序列色**(SILICON_V1;业主令⑥「各指标颜色不同但点
 * 统一蓝色,违和」)。`unovis` 的 `getColor` 支持函数色 ⇒ 逐线取 `series[i].color`;
 * 越界兜底中性轨。十字线**竖线**的 stroke 恒中性(见模板 `--vis-crosshair-line-stroke-color`),
 * 禁吃 `--chart-*`(V273:十字线是读数辅助,不是数据序列)。
 */
const crosshairColor = (_d: unknown, i: number): string =>
  activeSeries.value[i]?.color ?? 'var(--muted-foreground)'
</script>

<template>
  <!-- MENDELEVIUM_V1 D4(令⑦):板块一体呈现 —— 门内内容 inert + 不透明骨架盖板,
       揭示前零文本/零图形提前触达。 -->
  <div
    ref="engineHost"
    class="relative w-full"
    :aria-busy="!gate.ready.value"
    :data-content-ready="gate.ready.value ? 'true' : 'false'"
  >
  <div :inert="gate.ready.value ? undefined : true" :aria-hidden="gate.ready.value ? undefined : 'true'">
  <!-- 横滚宿主 = `HScroll` 单源(SILICON_V1 D10.4;`scrollbar-gutter: stable`
       令横滚条出现不改变本宿主高度,V276) -->
  <HScroll>
    <ChartContainer
      :config="chartConfig"
      class="h-64 w-full [&_svg]:max-w-full"
      :style="{ minWidth: `${minWidth}px`, '--vis-crosshair-line-stroke-color': 'var(--muted-foreground)' }"
    >
      <!-- 尺寸稳定宿主(SILICON_V1 D1/V278):过渡期宽不变 ⇒ 恰一次整图重建 -->
      <ChartViewport class="h-full">
        <VisXYContainer
          ref="containerRef"
          :data="activeRows"
          :margin="{ top: 8, right: 8, bottom: 4, left: 8 }"
          :y-domain="yScale.domain"
          :on-render-complete="gate.onRenderComplete"
        >
        <defs>
          <linearGradient
            id="fillUsageHubTrend"
            x1="0"
            y1="0"
            x2="0"
            y2="1"
          >
            <stop
              offset="5%"
              stop-color="var(--chart-1)"
              stop-opacity="0.8"
            />
            <stop
              offset="95%"
              stop-color="var(--chart-1)"
              stop-opacity="0.05"
            />
          </linearGradient>
        </defs>
        <!-- 渐变面积仅单线视图保留(多线面积互相遮挡;APEX 基线口径) -->
        <VisArea
          v-if="activeSeries.length === 1"
          :x="xAccessor"
          :y="yFor(activeSeries[0]!.key)"
          :color="'url(#fillUsageHubTrend)'"
          :bar-padding="0"
        />
        <VisLine
          v-for="s in activeSeries"
          :key="s.key"
          :x="xAccessor"
          :y="yFor(s.key)"
          :color="s.color"
          :line-width="2"
        />
        <!-- LUMEN D2(业主要求①):刻度显式取自真实桶(`pickAxisTicks`),不再交
             `num-ticks` 给 d3 nice-step —— 后者在 epoch-ms 线性域上既会打出从未存在的
             时刻(小时粒度实测出 `9/22 03:46`),又按固定枚数排布而无视标签实占
             (小时标签 ≈104px 需求 vs 560px/8=70px 槽 ⇒ 物理压盖)。三层根因与实测
             数字见 `lib/trend.ts::pickAxisTicks`。
             `tick-text-hide-overlapping` = 库自带碰撞隐藏,缺省 undefined(从未开启),
             本期显式开作第二道闸。 -->
        <VisAxis
          type="x"
          :tick-format="axisLabel"
          :tick-values="xTicks"
          :tick-text-hide-overlapping="true"
          show-grid
        />
        <!-- ZIRCONIUM_V1 D4:Y 刻度 = `lib/chart.ts` 显式集合(顶位 = 域上界 =
             数据峰值的 nice 上界),旧 `num-ticks` d3 nice 隐式顶刻度退役;
             `tick-text-hide-overlapping` 同式为第二道闸。 -->
        <VisAxis
          type="y"
          :tick-values="yScale.ticks"
          :tick-format="yTickFormat"
          :tick-text-hide-overlapping="true"
        />
        <!-- eslint-disable vue/attribute-hyphenation (camelCase 是 unovis 契约,见 BarChart 上注) -->
        <!-- NICKEL_V1 D3:同上 —— 视图/语言切换不再重挂载十字线(旧 `:key` 令实例失联);
             回连由 `useChartCrosshair` 在依赖变化后显式完成。 -->
        <ChartCrosshair
          ref="crosshairRef"
          :template="crosshairTemplate"
          :visibilityThreshold="0"
          :color="crosshairColor"
        />
        <!-- eslint-enable vue/attribute-hyphenation -->
        <ChartTooltip />
        </VisXYContainer>
      </ChartViewport>
    </ChartContainer>
  </HScroll>
  </div>
  <!-- 骨架盖板(未就绪)/ 显式错误态(10s 仍无图元,禁永久骨架) -->
  <div
    v-if="!gate.ready.value && !gate.failed.value"
    class="absolute inset-0 z-10 rounded-md bg-card"
    data-testid="trend-reveal-gate"
  >
    <Skeleton class="h-full w-full" />
  </div>
  <div
    v-else-if="gate.failed.value"
    class="absolute inset-0 z-10 flex flex-col items-center justify-center gap-2 rounded-md bg-card p-4 text-center"
    data-testid="trend-render-error"
  >
    <span class="text-xs text-muted-foreground">{{ t('common.loadingError') }}</span>
  </div>
  </div>
</template>
