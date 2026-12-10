<script setup lang="ts">
/**
 * 柱状统计组合件(ZIRCONIUM_V1 D3 / ADR-ZR-3,业主令②「专业的柱状统计图」;
 * XENON_V1 D1 修悬停链,第四十次业主后令①;SILICON_V1 D1/D2/D3/D5a):
 * `@unovis/vue` 官方 `VisStackedBar` 的 shadcn 式薄封装 —— 零自绘 SVG、零第二
 * 图表引擎;主题(ChartContainer 钉色)/tooltip(ChartCrosshair + ChartTooltip)
 * 与 `ui/chart` 全套接线复用,与 TrendChart 同一图形语言。
 *
 * 形态:横向分类柱(调用分布排行榜,缺省)与纵向时段柱,经 `orientation` 切换。
 * * **域自适应(ZIRCONIUM_V1 D4 同律)**:值轴域/刻度单源 `lib/chart.ts`
 *   (`linearScale`,顶刻度必达数据峰值的 nice 上界;禁写死上限);
 * * **tooltip 恒吃 payload 原值**(SPECTRUM D2 红线;label = 数据行 label,
 *   经 `ChartTooltipContent` 的 `labelKey` 通道,零自算占比);
 * * **色板单源** = `--chart-*` token;单序列恒 `--chart-1`
 *   (chart 色区分**序列**而非类别 —— Coded Status/Brand-Is-Action 同族纪律)。
 * 空数据态归调用方(四相位 + `ui/empty`,V113);本件只吃就绪数据。
 *
 * ── XENON_V1 D1:悬停链两处结构性缺陷修复(业主令①「悬停哪个柱就显示哪个柱的
 *    时间与模型情况」—— 该令此前**结构上不可达**) ────────────────────────────
 *  ① **十字线缺访问器**:`VisCrosshair` 只给 template/color,未给 `x`/`y` ⇒
 *     unovis 静默不触发(实测控制台告警「Y accessors have not been configured」)。
 *     现按柱体同源补 `:x`(分类轴)与值访问器。**横向形态不挂十字线**:unovis 的
 *     十字线只沿 X 轴吸附,而横向柱的 X 是数值轴 ⇒ 吸附语义不成立(宁缺勿错)。
 *  ② **载荷形状错位**:数据行是 `{label, values: []}`,而 `ChartTooltipContent`
 *     按 `config` 的**键**逐行取 payload ⇒ 每个键都取不到 config,payload 被过滤成
 *     空 = 悬停只出标题不出值。现绘制行以**序列名**为键(+ 保留标签键),三处同源。
 *
 * ── SILICON_V1 增量(业主第四十二次后令)──────────────────────────────────────
 *  * **D1/V278 图表宿主唯一**:`VisXYContainer` 一律经 `ChartViewport` 挂载,
 *    横滚宿主一律 `HScroll`(旧形态本件自写一份横滚容器 + 自挂豁免锚);
 *    侧栏折叠的每帧整图重建收敛为过渡结束一次。
 *  * **D2/V276 悬停可达与几何无关**:十字线显式 `visibilityThreshold: 0` ——
 *    unovis 缺省 0.35 是**静默**视口闸,而图表容器几何随档位变(桶数 → 内容宽 →
 *    横滚条 → 高度)⇒「能不能出提示」被时间区间间接决定(业主令③的真身)。
 *  * **D3/V275 份额柱恒满高**:`empty` 标记为真的桶(该口径全量 = 0)画**中性满高轨**
 *    + tooltip 一行「该时段无调用」,**禁 0 高柱**(0 高会把「无数据」读成「份额 0」)。
 *    标记由服务端直出(`analytics.rs` 桶 `empty` 键,V223「口径属事实不属呈现」)。
 *  * **D5a/V273 柱是整体**:十字线改传**单值** `y`(桶内合计)而非 `yStacked`
 *    (逐层出圈且同色 = 「这些点是一组同类标记」的假信息);圆点 `circleRadius: 0`
 *    (明细由 tooltip 承载),颜色取中性轨,禁吃 `--chart-*`。
 */
import { VisAxis, VisStackedBar, VisXYContainer } from '@unovis/vue'
import { computed, reactive, ref, watchEffect } from 'vue'
import { listFormat } from '@/lib/locale'
import { chartSeriesColor, linearScale, type AxisScale } from '@/lib/chart'
import { pickAxisTicks } from '@/lib/domain/trend'
import { formatAxisQty } from '@/lib/number'
import { t } from '@/locales'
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

/** 单条柱数据:类别标签 + 值(原值直出;派生比例归调用方/后端) */
export interface BarDatum {
  label: string
  value: number
}

/** 多序列柱数据(MOLYBDENUM_V1 D16):类别标签 + 各序列值(序列序 = 调用方声明序) */
export interface SeriesBarDatum {
  label: string
  values: number[]
}

/** 保留标签键(tooltip 的标题通道;与序列名同域 ⇒ 取一个序列名不可能撞的形态) */
const LABEL_KEY = '__label__'
/** 零量桶标记键(D3):值恒 `null` ⇒ `ChartTooltipContent` 只出标签不出数字 */
const EMPTY_KEY = '__empty__'

/** 绘制行:以**序列名**为键(ChartTooltipContent 逐键取 config 的前提) */
type DrawnRow = Record<string, number | string | null>

const props = withDefaults(
  defineProps<{
    /** 单序列形态(缺省);与 `series` 二选一 */
    items?: BarDatum[]
    /** 多序列形态:每桶 N 个序列(堆叠柱;色板按**序列**展开) */
    series?: SeriesBarDatum[]
    /** 序列名(tooltip/无障碍;多序列时逐项) */
    seriesLabel: string | string[]
    /** 形态:horizontal = 分类在 Y、值在 X(横排行榜);vertical = 时段柱 */
    orientation?: 'horizontal' | 'vertical'
    /** 值格式化轨(轴与 tooltip 同一格式器,禁两把尺) */
    valueFormat?: (v: number) => string
    /** 值轴域(缺省 = linearScale(堆叠总高);百分比钉域等调用方自派域由此传入) */
    scale?: AxisScale
    /** 每根柱的最小像素宽(时段柱形态;触达即容器横向滑动,TECHNETIUM_V1 业主令②) */
    minBarWidth?: number
    /**
     * 序列色板覆写(THALLIUM_V1 D4.3/业主令⑦):厂商维传逐段品牌色
     * (`brandAssetColor(key) ?? chartSeriesColor(i)` 回落由调用方合成);缺省 =
     * `chartSeriesColor` chart 色板循环(趋势图族零回归)。
     */
    seriesColors?: string[]
    /**
     * D3 零量桶标记(与绘制行序对齐):true = 该桶**该口径全量为 0** ⇒ 画中性满高轨
     * + tooltip「该时段无调用」,不渲染 0 高柱。**只对份额维有意义**(绝对量维的
     * 0 高柱是正确读数);调用方按维语义决定传不传。
     */
    empty?: boolean[]
    /**
     * 口径维(COBALT_V1 D3,第四十九次业主后令③):**回连依赖**的显式声明 ——
     * 名次口径(`calls|tokens`)与时间粒度(`hour|day|week|month`)变更时,
     * 即便序列名/桶数不变,十字线也必须重连(份额档值轴恒 `percentScale`,
     * 无 `:y-domain` 旁路 ⇒ 旧形态切口径后 tooltip 永久失效)。
     */
    metric?: string
    granularity?: string
    /**
     * 悬停选中效果(RUBIDIUM_V1 D3/V361,第五十一次业主后令④):十字线吸附的桶
     * **保持全亮、其余柱压暗**(opacity 0.35,unovis `barStyle` 走 smartTransition
     * = 平滑过渡)。缺省 false —— 趋势图族零变化;只有榜单类调用方显式开启。
     */
    highlight?: boolean
  }>(),
  {
    items: undefined,
    series: undefined,
    orientation: 'horizontal',
    valueFormat: (v: number) => formatAxisQty(v),
    empty: undefined,
    metric: undefined,
    granularity: undefined,
    highlight: false,
  },
)

/** 序列名数组(单/多形态归一) */
const seriesNames = computed<string[]>(() =>
  Array.isArray(props.seriesLabel) ? props.seriesLabel : [props.seriesLabel],
)
/** 序列键(图表内部身份:访问器 / config / tooltip 三处同源;空名补稳定哨兵) */
const seriesKeys = computed<string[]>(() =>
  Array.from({ length: Math.max(1, seriesNames.value.length) }, (_, i) => seriesNames.value[i] ?? `__series_${i}__`),
)
/** 序列数(域/访问器/色板三处的同一事实) */
const seriesCount = computed(() => seriesKeys.value.length)

/** 行数(空桶标记的判据面) */
const sourceRows = computed<SeriesBarDatum[]>(() =>
  props.series ?? (props.items ?? []).map(i => ({ label: i.label, values: [i.value] })),
)
/** 第 i 行是否为零量桶(D3) */
const isEmptyRow = (i: number): boolean => props.empty?.[i] === true
/** 是否存在零量桶(决定是否挂中性轨与标记键) */
const hasEmpty = computed(() => sourceRows.value.some((_, i) => isEmptyRow(i)))

/** 绘制行(多序列 = 原行;单序列 = 兼容投影;键 = 序列名 + 保留标签键) */
const rows = computed<DrawnRow[]>(() =>
  sourceRows.value.map((r, i) => {
    const out: DrawnRow = { [LABEL_KEY]: r.label }
    // D3:零量桶只带标签 + 标记键 —— 逐段 0 值行是噪声(业主令⑥「柱是整体」同律)
    if (isEmptyRow(i)) {
      out[EMPTY_KEY] = null
      return out
    }
    seriesKeys.value.forEach((key, s) => { out[key] = r.values?.[s] ?? 0 })
    return out
  }),
)

/** 行堆叠总量(域与无障碍摘要共用;键面 = seriesKeys ⇒ 标签键不参与) */
const rowTotal = (r: DrawnRow): number =>
  seriesKeys.value.reduce((a, k) => a + Number(r[k] ?? 0), 0)

// componentToString 契约:稳定 reactive 引用原位更新(ATLAS_V1 D1 / G-V1a)。
const chartConfig = reactive<ChartConfig>({})
watchEffect(() => {
  for (const k of Object.keys(chartConfig)) delete chartConfig[k]
  // 多序列:键按序列名 ⇒ ChartTooltipContent 逐序列出值。
  // TOPAZ_V1 D13(令⑭):tooltip 色点与柱色**同源** —— 旧形态色点吃调色板
  // `chartSeriesColor(i)` 而柱色吃调用方覆写(`seriesColors`)⇒ 色点 ≠ 柱色。
  // 现两者同吃 `props.seriesColors?.[i] ?? chartSeriesColor(i)`(与 `seriesColors`
  // computed 逐字同式;此处内联以避 TDZ —— watchEffect 先于该 computed 求值)。
  seriesKeys.value.forEach((key, i) => {
    chartConfig[key] = {
      label: seriesNames.value[i] ?? key,
      color: props.seriesColors?.[i] ?? chartSeriesColor(i),
    }
  })
  // D3:零量桶提示行(仅在该图表确有零量桶时登记 —— 无消费方不进 config)
  if (hasEmpty.value) {
    chartConfig[EMPTY_KEY] = { label: t('ranking.emptyBucket'), color: 'var(--muted)' }
  }
})

/** 分类访问器(类别 = 行序;柱与十字线共用) */
const categoryAccessor = (_d: DrawnRow, i: number) => i
/** 值访问器数组(Unovis 的 `y` 接受数组 ⇒ 每序列一段堆叠) */
const valueAccessors = computed<Array<(d: DrawnRow) => number>>(() =>
  seriesKeys.value.map(key => (d: DrawnRow) => Number(d[key] ?? 0)),
)
/**
 * 序列配色:调用方覆写(品牌色)优先,缺省 = chart 色板单源
 * (`lib/chart.ts::chartSeriesColor`,与图外色点行同式 —— 两侧各写一遍
 * `--chart-N` 就是「图例色 ≠ 柱色」的成因;覆写值与图例同吃此 computed)。
 */
const seriesColors = computed(() =>
  props.seriesColors ?? Array.from({ length: seriesCount.value }, (_, i) => chartSeriesColor(i)),
)
/** 值轴域:调用方钉域(百分比)优先,缺省 = linearScale(堆叠总高)(D4 自适应律) */
const scale = computed<AxisScale>(() =>
  props.scale ?? linearScale(Math.max(0, ...rows.value.map(rowTotal))),
)
/** 类别轴域(半档外边距 = 首末柱不裁边)。
 *  时段柱带 `minBarWidth` 时按柱宽外扩 = **内容宽随数据增长**,由外层横滚宿主
 *  承接(TECHNETIUM_V1 业主令②:与折线图同范式的单向滑动,移动端不挤压)。
 *  桶数 × minBarWidth ≤ 容器 ⇒ 归一(桌面端照常吃满)。 */
const minContentWidth = computed(() =>
  Math.max(0, (props.minBarWidth ?? 0) * rows.value.length),
)
/** 柱宽外扩的换算槽位(仅用于域;图形按槽位绘制 ⇒ 每柱 ≥ minBarWidth) */
const SLOT_PX = 36
/** 内容宽下界(px;交给 ChartViewport 钉宽):槽位取整 × 柱宽 */
const contentMinWidth = computed(() =>
  minContentWidth.value > 0 ? Math.ceil(minContentWidth.value / SLOT_PX) * SLOT_PX : 0,
)
const categoryDomain = computed<[number, number]>(() => {
  if (minContentWidth.value <= 0) return [-0.5, Math.max(0, rows.value.length - 0.5)]
  const slots = Math.ceil(minContentWidth.value / SLOT_PX)
  return [-0.5, Math.max(rows.value.length - 0.5, slots - 0.5)]
})
/** 轴宽预算(YTTRIUM_V1 D3.3):横滚态 = 内容宽(槽位换算),归一态 = 容器
 *  下界 560(与 TrendChart 同律:保守低估刻度数,宁少不叠)。 */
const axisWidth = computed(() =>
  Math.max(560, minContentWidth.value),
)
/** 类别轴刻度 = `lib/trend.ts::pickAxisTicks` 单源(LUMEN D2 在仓修法 ——
 *  旧形每桶一枚刻度 + 零重叠隐藏 = 30 日档标签必然相压,R-03 病灶根因):
 *  候选只从真实桶取、数量上限由最长标签实占反推、恒含末桶。 */
const categoryTicks = computed(() =>
  pickAxisTicks(
    rows.value.map((_, i) => i),
    i => String(rows.value[i]?.[LABEL_KEY] ?? ''),
    axisWidth.value,
  ),
)
const categoryLabel = computed(() => (i: number) => String(rows.value[i]?.[LABEL_KEY] ?? ''))

/** D3 中性满高轨访问器:零量桶 = 域上界(满高),其余 = 0(不画) */
const emptyAccessors = computed<Array<(d: DrawnRow, i: number) => number>>(() => [
  (_d: DrawnRow, i: number) => (isEmptyRow(i) ? scale.value.domain[1] : 0),
])

/** D5a 十字线锚点 = 桶内合计(单值 ⇒ 柱是整体,不逐层出圈) */
const rowTotalAccessor = (d: DrawnRow) => rowTotal(d)

/** tooltip 模板(label = 数据行标签;值行吃原值 + 调用方格式化轨) */
const crosshairTemplate = componentToString(
  chartConfig,
  ChartTooltipContent,
  { labelKey: LABEL_KEY, valueFormatter: (v: number) => props.valueFormat(v) },
  // COBALT_V1 D3:缓存键纳入口径维 —— 切口径/粒度后模板重建(与回连 deps 同源)
  () => `${props.granularity ?? ''}-${props.metric ?? ''}-${seriesNames.value.join('-')}-${rows.value.length}-${hasEmpty.value}`,
)

const fmt = (v: number) => props.valueFormat(v)
/** 无障碍摘要(图形对读屏不可读 ⇒ 至少给一句总量与序列名;分隔符 = 语种制式) */
/**
 * 回连契约(NICKEL D3/V335;COBALT_V1 D3 扩面):依赖 = 图表**结构身份 + 口径维**。
 * 序列名/桶数之外必须含 `granularity` 与 `metric` —— 份额档(厂商/客户端榜)值轴
 * 恒 `percentScale`,切口径时序列名与桶数**均不变**,若 deps 不含口径维则显式回连
 * 不触发 ⇒ tooltip 是否存活取决于无关旁路(审计 V-028)。
 * `orientation` 不列:横向形态不挂十字线(且运行期恒定)。
 */
const containerRef = ref<ChartContainerHandle | null>(null)
// MENDELEVIUM_V1 D4(令⑦):一体呈现门(排行榜三榜等宿主同享;未就绪整组遮蔽)。
const engineHost = ref<HTMLElement | null>(null)
const gate = useRevealGate({ host: engineHost })
const crosshairRef = ref<ChartCrosshairHandle | null>(null)
useChartCrosshair(containerRef, crosshairRef, () => [
  props.granularity,
  props.metric,
  seriesNames.value.join('-'),
  rows.value.length,
  hasEmpty.value,
])

const ariaSummary = computed(() =>
  t('usageHub.seriesSummary', {
    series: listFormat().format(seriesNames.value),
    total: fmt(rows.value.reduce((a, r) => a + rowTotal(r), 0)),
  }),
)

// ── RUBIDIUM_V1 D3(V361):悬停选中效果 ──────────────────────────────────────
/** 十字线当前吸附的桶下标(离图 = undefined ⇒ 清态;无 highlight prop 时恒 null) */
const hoverIndex = ref<number | null>(null)
function onCrosshairMove(_x: unknown, _datum: unknown, datumIndex?: number): void {
  hoverIndex.value = props.highlight ? (datumIndex ?? null) : null
}
/**
 * 柱样式访问器(unovis `barStyle`):非悬停柱压暗、悬停柱不返回(保持全亮)。
 * opacity 由 unovis `smartTransition` 接管 = 压暗/恢复平滑;`hoverIndex` 刻意
 * **不进** `useChartCrosshair` 回连 deps 也不进容器 key ⇒ 高亮纯样式层,
 * 不触发实例重建与整图重绘(与 CT-04a「每图每次折叠恰 1 次重建」正交)。
 * 回调形态按 datum+stackIndex 判定:同一柱所有段一起压暗(段色不变,只有透明度)。
 */
const highlightBarStyle = (_d: DrawnRow, i: number): Record<string, string> | undefined => {
  if (!props.highlight || hoverIndex.value === null) return undefined
  return hoverIndex.value === i ? undefined : { opacity: '0.35' }
}
</script>

<template>
  <!-- MENDELEVIUM_V1 D4(令⑦):一体呈现门(TrendChart 同范式)。 -->
  <div
    ref="engineHost"
    class="relative h-full w-full"
    :aria-busy="!gate.ready.value"
    :data-content-ready="gate.ready.value ? 'true' : 'false'"
  >
  <div class="h-full" :inert="gate.ready.value ? undefined : true" :aria-hidden="gate.ready.value ? undefined : 'true'">
  <!-- MOLYBDENUM_V1 D16:图形对读屏不可读 ⇒ 容器给一句总量/序列名摘要
       (role=img + aria-label;数据细节仍由相邻表格/提示承载) -->
  <ChartContainer
    :config="chartConfig"
    role="img"
    :aria-label="ariaSummary"
    class="aspect-auto h-full w-full [&_svg]:max-w-full"
  >
    <!-- 横滑宿主 = `HScroll` 单源(SILICON_V1 D10.4;旧形态本件自写一份):
         内容宽 = 域外扩的槽位,触达即单向往右滑;`scrollbar-gutter: stable`
         令横滚条出现不改变本宿主高度(V276)。 -->
    <HScroll :active="minContentWidth > 0">
      <!-- 尺寸稳定宿主(SILICON_V1 D1/V278):侧栏过渡期本件宽不变 ⇒ unovis 的
           ResizeObserver 一次都不触发;过渡结束提交一次 ⇒ 恰一次整图重建。 -->
      <ChartViewport class="h-full" :min-width="contentMinWidth">
        <VisXYContainer
          ref="containerRef"
          :data="rows"
          :margin="{ top: 8, right: 12, bottom: 4, left: 8 }"
          :x-domain="orientation === 'horizontal' ? scale.domain : categoryDomain"
          :y-domain="orientation === 'horizontal' ? categoryDomain : scale.domain"
          :on-render-complete="gate.onRenderComplete"
        >
          <!-- D3:零量桶中性满高轨(先画 ⇒ 数据段叠在其上;份额维柱柱恒满高)
               WO-141 令⑭ 根修:unovis 语义铁律 = **x 恒类别、y 恒值**(orientation
               只决定绘制几何;值恒从 yAccessors 读 —— grouped-bar/stacked-bar 源码
               `getNumber(d, yAccessors[stackIndex])` 实证)。旧形态横向把 x/y 对调
               ⇒ 值被读成类别索引(柱高仅 1-3px 级)、类别被当值落位 = 分布数据
               图表空白的根因。 -->
          <VisStackedBar
            v-if="hasEmpty"
            :orientation="orientation"
            :x="categoryAccessor"
            :y="emptyAccessors"
            :color="['var(--muted)']"
            :duration="0"
          />
          <VisStackedBar
            :orientation="orientation"
            :x="categoryAccessor"
            :y="valueAccessors"
            :color="seriesColors"
            :duration="0"
            :barStyle="highlightBarStyle"
          />
          <!-- 值轴:域/刻度 = lib/chart.ts 单源(D4 自适应律),单位轨 formatAxisQty -->
          <VisAxis
            :type="orientation === 'horizontal' ? 'x' : 'y'"
            :tick-values="scale.ticks"
            :tick-format="fmt"
            :tick-text-hide-overlapping="true"
            show-grid
          />
          <!-- 类别轴:标签 = 数据行 label(标签与柱一一对应,禁另配一份顺序);
               刻度 = pickAxisTicks 挑选 + 库碰撞隐藏兜底(YTTRIUM_V1 D3.3) -->
          <VisAxis
            :type="orientation === 'horizontal' ? 'y' : 'x'"
            :tick-values="categoryTicks"
            :tick-format="categoryLabel"
            :tick-text-hide-overlapping="true"
            :domain-line="false"
          />
          <!-- 十字线(XENON_V1 D1 + SILICON_V1 D2/D5a):
               `x` = 分类轴;`y` = **桶内合计单值**(D5a:柱是整体,不逐层出圈);
               `visibilityThreshold: 0`(D2:视口闸是静默的,而容器几何随档位变);
               `circleRadius: 0`(明细由 tooltip 承载,点上屏只增噪声);
               `color` = 中性轨(禁 `--chart-*` —— 十字线是读数辅助,不是数据序列)。
               ⚠ **必须 camelCase 绑定**:`@unovis/vue` 的 `useForwardProps` 只对
               **已声明 prop** 做 camelize(`VisCrosshair` 仅声明 `data`),其余走
               fallthrough attrs **按键名原样**入 config ⇒ 连字符形态会落成
               `config['y-stacked']`,而 unovis 读的是 `config.yStacked`(实测:
               属性出现在 DOM 上、组件却报「Y accessors have not been configured」)。 -->
          <!-- eslint-disable vue/attribute-hyphenation, vue/v-on-event-hyphenation (camelCase 是 unovis 契约,见上注:
               @unovis/vue 只 camelize 已声明 prop,连字符形态会落成 config['visibility-threshold'];
               事件名 crosshairMove 同为上游 camelCase) -->
          <!-- NICKEL_V1 D3(第四十八次业主后令③「修复且要求和切换这些菜单无关」):
               **十字线不挂数据身份 key** —— TOPAZ_V1 D11 的「key 含桶数 + 首末桶标」把
               「实例复用」换成「重挂载失联」(@unovis 容器不接纳重挂载的新实例,复现见
               组合式件头),切档后悬停**永久**无 tooltip。现由回连契约承接:
               实例跨数据存活 + `useChartCrosshair` 在依赖变化后显式交回容器。 -->
          <ChartCrosshair
            v-if="orientation === 'vertical'"
            ref="crosshairRef"
            :x="categoryAccessor"
            :y="rowTotalAccessor"
            :visibilityThreshold="0"
            :circleRadius="0"
            :template="crosshairTemplate"
            :color="'var(--muted-foreground)'"
            @crosshairMove="onCrosshairMove"
          />
          <!-- eslint-enable vue/attribute-hyphenation, vue/v-on-event-hyphenation -->
          <ChartTooltip />
        </VisXYContainer>
      </ChartViewport>
    </HScroll>
  </ChartContainer>
  </div>
  <div
    v-if="!gate.ready.value && !gate.failed.value"
    class="absolute inset-0 z-10 rounded-md bg-card"
    data-testid="bar-reveal-gate"
  >
    <Skeleton class="h-full w-full" />
  </div>
  <div
    v-else-if="gate.failed.value"
    class="absolute inset-0 z-10 flex flex-col items-center justify-center gap-2 rounded-md bg-card p-4 text-center"
    data-testid="bar-render-error"
  >
    <span class="text-xs text-muted-foreground">{{ t('common.loadingError') }}</span>
  </div>
  </div>
</template>
