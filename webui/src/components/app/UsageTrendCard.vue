<script setup lang="ts">
/**
 * 用量趋势卡(PORTAL_V2 §5.6.3;UI_V4 D5/D6;WO-141 令⑨;T2 修复):
 * - 三档视图(请求数/成功率/Token 用量,`lib/trend.ts` 单源):
 *   请求数与 Token 档 = **模型维**(`group_by=model` 分组轨,Top5+其它;
 *   单模型也出图例),两档仅换 metric,切档零重取;
 *   成功率档 = 单值双线(请求成功率 + 缓存命中率);
 * - 分组轨是前两档的唯一数据源:取数失败/后端返回非分组形态 ⇒ 显式错误/空态,
 *   绝不回退单值轨伪装成正常图表(T2 根因:「请求数→请求数」);
 * - 图形语言/装配在 `TrendChart.vue`(D3-R4 抽取,消费方含提供商 ⑧ 用量区 D4);
 * - 取数与指标解耦(SPECTRUM D5 不回退:切档零重取、零遮罩闪烁);
 * - 时间档(今天=小时粒度/近 7 天/近 30 天/本月/自定义)+ 指标双控件内嵌卡头;
 * - 图表实例常驻渲染(UI_V4 D5):刷新旧数据可见 + LoadingOverlay(250ms 延迟
 *   单源);仅「首次无数据」呈骨架、「区间无数据/失败」呈空态/错误叠加层(ATLAS D3)。
 */
import { computed, ref, watch } from 'vue'
import DateRangePicker from '@/components/app/DateRangePicker.vue'
import RangeToggle from '@/components/app/RangeToggle.vue'
import UsageTrendPanel from '@/components/app/UsageTrendPanel.vue'
import { gatewayApi } from '@/api'
import { useAsyncData } from '@/composables/useAsyncData'
import { defaultRangeYmd } from '@/lib/format'
import { RANGE_ORDER, calendarRangeYmd, isRollingRange, rollingWindowEpoch, type RangeKey } from '@/lib/ranges'
import { usageFilters } from '@/lib/domain/usage'
import { t, type MessageKey } from '@/locales'
import { buildModelTrend, TREND_VIEW_LABEL, type ModelMetric, type ModelTrend, type TrendView } from '@/lib/domain/trend'
import TrendMetricMenu from '@/components/app/TrendMetricMenu.vue'
import ChartCard from '@/components/app/ChartCard.vue'

/** 时间档定义与词面单源 `lib/ranges.ts`(SILICON_V1 D4/D10.4) */
const RANGE_OPTIONS = RANGE_ORDER.trend

// HORIZON_V1 D9(REQ-07):恰三视图(请求数 / 成功率双线 / Token 可加分区三线)
const VIEW_OPTIONS: Array<{ value: TrendView, label: MessageKey }> = (
  ['requests', 'successRate', 'tokens'] as TrendView[]
).map(value => ({ value, label: TREND_VIEW_LABEL[value] }))

const range = ref<RangeKey>('7d')
const view = ref<TrendView>('requests')
// CREST_V1 D9(业主要求⑨):自定义档输入框挂载即预填「今天向前共一周」
// (today-6..today,与 7d 档同源;取代 AURUM D12「今天..今天」)
const customFrom = ref(defaultRangeYmd().from)
const customTo = ref(defaultRangeYmd().to)

// 兜底:切入 custom 档且两框皆空时再预填(RECTIFY_V2 D7 语义保留)
watch(range, (v) => {
  if (v === 'custom' && !customFrom.value && !customTo.value) {
    const def = defaultRangeYmd()
    customFrom.value = def.from
    customTo.value = def.to
  }
})

/**
 * 区间 → 取数参集(SILICON_V1 D4):
 *  * 「近 24 小时」= **滚动窗**(`now-86400 .. now`,末桶 = 当前小时)—— 旧形态是本地
 *    日历日「今天」,凌晨看只有 1 根柱有数据(业主读作「用量崩了」),且词面说谎;
 *  * 其余档 = 本地日历日(date-only;日切界由后端按 `tz_offset_minutes` 归一);
 *  * 自定义 = 调用方两框。
 */
const resolvedWindow = computed<{ dateFrom?: string, dateTo?: string, fromEpoch?: number, toEpoch?: number } | null>(() => {
  if (range.value === 'custom') {
    return customFrom.value && customTo.value
      ? { dateFrom: customFrom.value, dateTo: customTo.value }
      : null
  }
  if (isRollingRange(range.value)) {
    const { from, to } = rollingWindowEpoch()
    return { fromEpoch: from, toEpoch: to }
  }
  const ymd = calendarRangeYmd(range.value)
  return ymd ? { dateFrom: ymd[0], dateTo: ymd[1] } : null
})

const granularity = computed<'day' | 'hour'>(() => (range.value === '24h' ? 'hour' : 'day'))

const handle = useAsyncData(async (signal) => {
  const w = resolvedWindow.value
  if (!w) return []
  // APOGEE_V1 D2.5:参集与 tz 取点单源(lib/usage.ts;E14 散点退役)
  const series = await gatewayApi.usageSeries(
    {
      ...usageFilters(w),
      granularity: granularity.value,
    },
    signal,
  )
  // 单值轨调用不会返回分组形态(未传 groupBy);防御性收窄
  return 'group_by' in series ? [] : series.points
})

// WO-141 令⑨:请求数/Token 用量视图的分析对象 = 模型(前五 + 其它)—— 分组轨
// 与单值轨并行取数,切视图零重取(SPECTRUM D5 纪律不回退)。分组轨是这两个
// 视图的**唯一**数据源:取数失败 ⇒ 显式错误相,绝不回退单值图伪装成功。
const groupedHandle = useAsyncData(async (signal) => {
  const w = resolvedWindow.value
  if (!w) return []
  const series = await gatewayApi.usageSeries(
    {
      ...usageFilters(w),
      granularity: granularity.value,
      groupBy: 'model',
    },
    signal,
  )
  // 后端未返回分组形态(旧版/参数丢失)⇒ 响亮失败:空态不得伪装「区间无用量」。
  if (!('group_by' in series)) throw new Error('grouped usage series unavailable')
  return series.points
})

// SPECTRUM_V1 D5(V-D5-5):取数参数与指标无关 —— view 不入 watch 依赖,
// 切视图零重取、零遮罩闪烁(APEX 回滚不回退此项;D7 三视图延续)。
watch([range, customFrom, customTo], () => {
  void handle.run()
  void groupedHandle.run()
})

/** 成功率视图 = 单值双线;请求数/Token 视图 = 模型维(分组轨唯一数据源) */
const isGroupedView = computed(() => view.value !== 'successRate')
const points = computed(() => (isGroupedView.value ? [] : (handle.data.value ?? [])))
const groupedPoints = computed(() => groupedHandle.data.value ?? [])
/** 模型维指标:Token 用量视图 = total_tokens,请求数视图 = calls */
const metric = computed<ModelMetric>(() => (view.value === 'tokens' ? 'total_tokens' : 'calls'))
/** 令⑨:非成功率视图 = 模型维(Top5 + 其它,六对象封顶) */
const modelTrend = computed<ModelTrend | null>(() => {
  if (!isGroupedView.value || groupedPoints.value.length === 0) return null
  return buildModelTrend(groupedPoints.value, metric.value)
})

/** 首载失败相(已有旧数据的后台刷新失败沿用 useAsyncData 静默刷新纪律) */
const groupError = computed(() => isGroupedView.value && groupedHandle.phase.value === 'error')
const trackError = computed(() => !isGroupedView.value && handle.phase.value === 'error')
const loading = computed(() =>
  isGroupedView.value ? groupedHandle.loading.value : handle.loading.value,
)

/** 渲染状态(D5):empty=首次无数据呈骨架;ready=常驻图表;blank=区间无数据空态 */
const phase = computed<'empty' | 'ready' | 'blank'>(() => {
  const source = isGroupedView.value ? groupedHandle.phase.value : handle.phase.value
  if (source === 'loading') return 'empty'
  if (source === 'error') return 'ready' // 图表壳常驻,错误叠加层显式呈现
  if (source === 'empty') return 'blank'
  return 'ready'
})
</script>

<template>
  <!-- 卡壳 = `ChartCard` 单源(SILICON_V1 D10.4;旧形态本件自写一份卡装配) -->
  <ChartCard title-class="flex flex-wrap items-center gap-x-4 gap-y-2">
    <template #title>
        <span class="text-base">{{ t('usageHub.trendTitle') }}</span>
        <!-- 时间与类型双控件:本板块专属(PORTAL_V2 需求 8);
             时间档 = `RangeToggle` 单源(SILICON_V1 D10.4) -->
        <RangeToggle
          v-model="range"
          :ranges="RANGE_OPTIONS"
          test-id-prefix="trend-range"
        />
        <!-- CREST_V1 D1(业主要求①):指标 = 下拉菜单(平铺按钮退役) -->
        <TrendMetricMenu
          :model-value="view"
          :options="VIEW_OPTIONS"
          :aria-label="t('usageKpi.metricMenuAria')"
          @update:model-value="v => view = v as TrendView"
        />
    </template>
    <!-- 自定义区间(CRAFT_V1 D8/要求⑰:日期输入常驻渲染,非自定义置灰,
         消除 v-if 注入导致的表头/图表移位);TOPAZ_V1 D13:间距归 ChartCard 槽单点 -->
    <template #header-extra>
      <div class="flex flex-wrap items-center gap-2">
        <DateRangePicker
          :from="customFrom || null"
          :to="customTo || null"
          :placeholder="t('common.dateRangePlaceholder')"
          :disabled="range !== 'custom'"
          @update:from="(v) => (customFrom = v ?? '')"
          @update:to="(v) => (customTo = v ?? '')"
        />
      </div>
    </template>
    <!-- CAESIUM_V1 D6:正文块上收到 `UsageTrendPanel`(与提供商模型页共用一份
         骨架/图外色点/常驻图表/空态叠加层/延迟遮罩的装配);本件只留
         「卡 + 时间档 + 指标档」这层页面语义。 -->
    <UsageTrendPanel
      :points="points"
      :view="view"
      :granularity="granularity"
      :series="isGroupedView ? (modelTrend?.series ?? []) : undefined"
      :rows="isGroupedView ? (modelTrend?.rows ?? []) : undefined"
      :loading="loading"
      :phase="phase === 'empty' ? 'empty' : 'chart'"
      :blank="phase === 'blank'"
      :error="groupError || trackError"
    />
  </ChartCard>
</template>
