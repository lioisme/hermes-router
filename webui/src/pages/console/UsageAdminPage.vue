<script setup lang="ts">
import { amountModeOf, directionKeyOf } from '@/lib/direction'
import { FilterX } from 'lucide'
import { MorphIcon } from 'morphicons/vue'
import { computed, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { usageAdminApi, virtualModelsApi } from '@/api'
import type { CallLogDto, CallMatchesDto } from '@/api'
import { useAsyncData } from '@/composables/useAsyncData'
import { useTimeoutFn } from '@vueuse/core'
import { useTabView } from '@/composables/useTabView'
import { t } from '@/locales'
import { summaryCallSide, usageFilters as buildUsageFilters, usageFiltersCamel } from '@/lib/domain/usage'
import { defaultRangeYmd, detailRangeYmd, formatDateTime, formatLatency, formatThroughputTps, EMPTY_VALUE } from '@/lib/format'
import { formatNumber, formatUsd } from '@/lib/money'
import { formatBytes, formatQty } from '@/lib/number'
import { callStatusBadge, errorSourceBadge, settlementStatusBadge } from '@/lib/status'
import { FilterBar, CopyButton, FilterSelect, SearchInput } from '@/lib/components'
import { DIRECTION_FILTERS, ERROR_SOURCE_FILTERS, MODEL_TIER_FILTERS } from '@/lib/filterOptions'
import { KvGroup } from '@/lib/components'
import { KvRow } from '@/lib/components'
import { LoadingOverlay } from '@/lib/components'
import { DateRangePicker } from '@/lib/components'
import { ChartCard, ModelCallsCard, UsageDailyTable } from '@/lib/components'
import { AmountPair } from '@/lib/components'
import { PageHeader } from '@/lib/components'
import { PagerBar } from '@/lib/components'
import { TruncatedText } from '@/lib/components'
import { ModelIcon } from '@/lib/components'
import { DriverIcon } from '@/lib/components'
import { DETAIL_GROUP_LABEL } from '@/lib/domain/metrics'
import { StatCards } from '@/lib/components'
import { TrendChart } from '@/lib/components'
import { ModelTrendLegend, TrendSeriesLegend } from '@/lib/components'
import { buildModelTrend, TOKEN_SERIES, TREND_VIEW_LABEL, TREND_VIEWS, type ModelMetric, type ModelTrend, type TrendView } from '@/lib/domain/trend'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import {
  Card,
  CardContent,
  CardAction,
  CardHeader,
  CardTitle,
} from '@/components/ui/card'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Skeleton } from '@/components/ui/skeleton'
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'
import { DIALOG_WIDTH } from '@/lib/dialog'
import { useUiStore } from '@/stores/ui'

const ui = useUiStore()
// UNQUADUNIUM_V1 令⑫:单一用户搜索框 —— 用户名 / 邮箱 / UUID 同框。
// 后端 `resolve_usage_user` 对 UUID 与邮箱做精确/唯一命中升级,其余走用户名 LIKE;
// 旧「用户 UUID」独立输入框与其 Apply 按钮退役。
const filterUsername = ref('')

// GRANITE_V1 D8:用户管理页深链(?user_id=…)— 挂载时预填用户筛选一次。
// ORION_V1 D9:消费后立即清参(router.replace 不留历史)—— 筛选器**不持久化**:
// 深链只承载入口语义,刷新页面回到默认值(usage 域禁 URL 与本地持久化状态)。
const route = useRoute()
const router = useRouter()
{
  const deep = route.params.userId
  if (typeof deep === 'string' && deep.trim() !== '') {
    filterUsername.value = deep.trim()
    // 深链是一次性事实(CAESIUM D8 口径):消费后把路径段收回,刷新即默认
    void router.replace({ path: '/console/usage' })
  }
}

// UNTRITRIUM 批3 C1(WO-131 T2 令②):内容三 Tab 化(业主裁决 Q4)—— 六路取数/reload
// 与筛选区零改动,Tab 只切视图;词面避「看板」(Q2 已废该命名域)。
// UNTRITRIUM 批3U(追加令③/Q8 改判,推翻批3 C1/Q4 三 Tab):两 Tab 总览/记录;
// 日明细降为总览末板块;旧 board/daily 深链经 fallback 落总览(批3 未部署零书签负担)。
const TABS = ['overview', 'logs'] as const
const { tab } = useTabView(TABS, 'overview')

// FULL_V1 G-4:日期区间 + 虚拟模型筛选(与 /v1/usage/logs 对齐)
const filterModel = ref<string>('')
// CREST_V1 D9(业主要求⑨,取代 AURUM D12「今天..今天」):日期区间缺省 =
// 当天向前共一周(today-6..today);本地日单源 defaultRangeYmd(HARMONY F22 口径维持)
const rangeDef = defaultRangeYmd()
const filterFrom = ref<string>(rangeDef.from)
const filterTo = ref<string>(rangeDef.to)

const page = ref(1)
const pageSize = computed({ get: () => ui.listPageSize, set: v => { ui.listPageSize = v; page.value = 1 } })

// ZENITH D9:KPI(7 卡)与日明细和调用日志明细同界 —— 三路请求共用同一筛选集。
// SELENIUM_V1 D6(V178):聚合轨与明细轨送**同一对 epoch 界** —— 旧形态明细轨另用
// RFC3339 全日界(「等价而非分叉」的两形态)自此合一,V45「整份透传」名实相符。
// APOGEE_V1 D2.5:参集单源(lib/usage.ts)—— tz 取点与空值剔除统一,
// 全站口径可对账(E14 散点退役)。
// WO-141 令⑫:模型档位(类型)筛选四路同界(KPI/日明细/趋势/台账)。
const filterTier = ref('')
const usageFilters = computed(() => buildUsageFilters({
  username: filterUsername.value,
  model: filterModel.value,
  modelTier: filterTier.value || undefined,
  dateFrom: filterFrom.value,
  dateTo: filterTo.value,
}))
// GALLIUM_V1 D5:主责域筛选(闭集 Select;'all' = 呈现层哨兵,清除 = 谓词归零同 V32)
const filterSource = ref('')
// ZINC_V1 D2b（令②；ADR-ZN-02 / Q-3 A）：方向轴筛选 —— '' = 不落参（后端缺省 =
// 全量）；类型由 record_type 决定，direction 仅用于筛选。
const filterDirection = ref<'' | 'consumed' | 'produced' | 'called'>('')
// UNTRIHEXIUM_V1 令⑦:用户名筛选 300ms 防抖(UpstreamModelsPanel D5 同式)——
// 旧 v-model 直连 = 逐键触发 6 路全量重取,长关键词打字 = 键键一张全表。
const usernameDraft = ref('')
const { start: commitUsername } = useTimeoutFn(
  () => { filterUsername.value = usernameDraft.value.trim() },
  300,
  { immediate: false },
)
// GALLIUM_V1 D6:失败分诊卡(与 KPI 同界;error_source 维由后端强制清零)
const sourcesHandle = useAsyncData(signal => usageAdminApi.usageSources(usageFilters.value, signal))

// D5:尝试轨迹逐 id 解析为上游模型名(vendor_model_id;复用目录,页宽上限)

// ASTATINE_V1 D8（令⑧）：方向轴作用于**同一份账单的全部投影**（KPI/日明细/趋势/
// 台账）—— 旧形态只筛台账，KPI 仍恒全量 ⇒「筛了但没筛」。缺省 '' = 全量（服务端
// `all`），存量视图逐字节不变。
const directionFilter = computed(() => filterDirection.value || 'all')
// WO-151(业主令②):KPI 缺省口径 = all(后端三向 + total 信封);kpis 消费
// total 腿(调用侧全量 = 消费 + own,生产行不计防双计 —— 原「只取消费」的
// 防双计意图由后端 total 单源承担)。
const metricDirection = computed(() => filterDirection.value || 'all')
const summaryHandle = useAsyncData(signal =>
  usageAdminApi.usageSummary({ ...usageFilters.value, direction: metricDirection.value }, signal))
// PLATINUM_V2 D6:速度 / 首字中位数(精确档;和除口径,非逐条平均)
// UNBIOCTIUM 批5 令⑧:速度口径随筛选器(user/username/model/from/to 与 summary
// 同名同义),不再硬编码「近 7 天」;窗口缺省仍 7 天(后端 normalize_range)。
const speedHandle = useAsyncData(signal => usageAdminApi.usageSpeed({
  user_id: usageFilters.value.user_id,
  username: usageFilters.value.username,
  virtual_model: usageFilters.value.virtual_model,
  channel_id: usageFilters.value.channel_id,
  from: usageFilters.value.from,
  to: usageFilters.value.to,
  tz_offset_minutes: usageFilters.value.tz_offset_minutes,
  tz_transitions: usageFilters.value.tz_transitions,
}, signal))
const logsHandle = useAsyncData(signal => usageAdminApi.usageLogs({
  ...usageFilters.value,
  error_source: filterSource.value || undefined,
  // ASTATINE_V1 D8：方向轴四路同界（台账/KPI/日明细/趋势均落参）。
  direction: directionFilter.value,
  page: page.value,
  page_size: pageSize.value,
}, signal), {
  arrayKey: 'items',
  // UNTRIHEXIUM_V1 令⑦(2026-11-19):调用记录轮询 2s→30s —— 根因修复第一权重:
  // 每 2s 整表重渲染(20-100 行 × 11 列,行无 v-memo)= 侧栏折叠/滚动掉帧主因。
  // 30s + tanstack `refetchIntervalInBackground: false`(composable 定档)=
  // document.hidden 自动暂停;进行时呼吸点的实时性取舍 → 30s 粒度(状态词面
  // 不变,已耗时粒度随之放宽,与告警窗同量级)。
  refetchInterval: 60_000,
})

const rows = computed(() => logsHandle.data.value?.items ?? [])
const total = computed(() => logsHandle.data.value?.total ?? 0)

// MOSCOVIUM_V1 D5(令①):撮合轨迹全量(详情抽屉懒取;管理面含归因位呈现由后端裁)
const matchTrail = ref<CallMatchesDto | null>(null)
async function openDetail(log: CallLogDto): Promise<void> {
  detail.value = log
  matchTrail.value = null
  try {
    matchTrail.value = await usageAdminApi.usageMatches(log.request_id)
  } catch {
    // 轨迹缺行 = 静默不展示;详情主体不受影响
  }
}

// 模型筛选项:管理端虚拟模型全量目录(AURUM_V1 D10:分页返回形态,筛选项取页宽上限)
const vmsHandle = useAsyncData(signal => virtualModelsApi.virtualModels(1, 100, undefined, undefined, signal))
const vms = computed(() => vmsHandle.data.value?.virtual_models ?? [])
const modelFilterOptions = computed(() => [
  { value: 'all', label: t('adminUsage.filterAllModels') },
  ...vms.value.map(vm => ({ value: vm.name, label: vm.name })),
])
const sourceFilterOptions = computed(() => [
  { value: 'all', label: t('adminUsage.filterAllSources') },
  ...ERROR_SOURCE_FILTERS.map(o => ({ value: o.value, label: t(o.labelKey) })),
])
const tierFilterOptions = computed(() => [
  { value: 'all', label: t('adminUsage.filterAllTiers') },
  ...MODEL_TIER_FILTERS.map(o => ({ value: o.value, label: t(o.labelKey) })),
])
const directionFilterOptions = computed(() => [
  { value: 'all', label: t('adminUsage.filterAllDirections') },
  ...DIRECTION_FILTERS.map(o => ({ value: o.value, label: t(o.labelKey) })),
])

// WO-141 令⑧:KPI 卡 = 请求数 / Token 数(hint 面全部·输入·输出·缓存四值)/
// 峰值 Token / 活跃人数 / 峰值活跃人数 / 速率(tok/s)/ 首字中位数 / 费用。
// WO-149 令③:追加 流量 / 节约流量 两卡。
// WO-151 业主令④:骨架数量 = kpis.length 派生(「八卡」硬编码曾落后于追加的
// 两卡 → 10 板块只显 8 骨架;数量随数组派生后构造上免疫漂移)。
// UNQUADQUADIUM 令③:hint 一律携**有效数据**(构成/人均/占比/量纲/参照值),
// 弃口径解释与样本数文案(业主:用户不是傻子)。
const kpis = computed(() => {
  // WO-151(业主令②):all 响应 = 三向 + total 信封;KPI 消费 total 腿。
  const raw = summaryHandle.data.value
  const s = raw ? summaryCallSide(raw) : undefined
  const speed = speedHandle.data.value
  const avgPerDay = s && s.active_days > 0 ? s.total_tokens / s.active_days : null
  const perUser = s && s.active_users ? s.calls / s.active_users : null
  const peakUserPct =
    s && s.active_users ? ((s.peak_active_users ?? 0) / s.active_users) * 100 : null
  const perCallCost = s && s.calls > 0 ? s.cost / s.calls : null
  const genSecs = speed?.exact.generation_ms != null ? speed.exact.generation_ms / 1000 : null
  return [
    {
      label: t('usageKpi.kpiRequests'),
      value: formatQty(s?.calls),
      hint: s
        ? t('adminUsage.hintRequestsPeak', { n: formatQty(s.peak_requests) })
        : undefined,
    },
    {
      label: t('adminUsage.kpiTokensTotal'),
      value: formatQty(s?.total_tokens),
      hint: [
        t('adminUsage.hintTokensAll', { n: formatQty(s?.total_tokens ?? 0) }),
        t('adminUsage.hintTokensInput', { n: formatQty(s?.prompt_tokens ?? 0) }),
        t('adminUsage.hintTokensOutput', { n: formatQty(s?.completion_tokens ?? 0) }),
        t('adminUsage.hintTokensCached', { n: formatQty(s?.cached_tokens ?? 0) }),
      ],
    },
    {
      // WO-149 令③(业主令③):流量 = 上行 + 下行总和,tooltip 细分上/下行
      label: t('adminUsage.kpiTraffic'),
      value: formatBytes((s?.upstream_bytes ?? 0) + (s?.downstream_bytes ?? 0)),
      hint: [
        t('adminUsage.hintTrafficUp', { n: formatBytes(s?.upstream_bytes ?? 0) }),
        t('adminUsage.hintTrafficDown', { n: formatBytes(s?.downstream_bytes ?? 0) }),
      ],
    },
    {
      label: t('usageKpi.kpiPeakTokens'),
      value: formatQty(s?.peak_tokens),
      hint: avgPerDay == null ? undefined : t('usageKpi.hintPeakTokens', { n: formatQty(Math.round(avgPerDay)) }),
    },
    {
      label: t('adminUsage.kpiActiveUsers'),
      value: formatQty(s?.active_users),
      hint: perUser == null ? undefined : t('adminUsage.hintActiveUsers', { n: formatQty(Math.round(perUser)) }),
    },
    {
      label: t('adminUsage.kpiPeakActiveUsers'),
      value: formatQty(s?.peak_active_users),
      hint: peakUserPct == null ? undefined : t('adminUsage.hintPeakActiveUsers', { pct: Math.round(peakUserPct) }),
    },
    {
      label: t('adminUsage.kpiTokensPerSecond'),
      value: speed?.exact.tokens_per_second == null
        ? EMPTY_VALUE
        : formatThroughputTps(speed.exact.tokens_per_second),
      hint: genSecs == null ? undefined : t('adminUsage.hintSpeed', { tokens: formatQty(speed?.exact.output_tokens ?? 0), secs: genSecs.toFixed(1) }),
    },
    {
      label: t('adminUsage.kpiFirstTokenMedian'),
      value: formatLatency(speed?.exact.first_token_median_ms),
      hint: speed?.estimated.first_token_median_ms == null
        ? undefined
        : t('adminUsage.hintFirstToken', { ms: formatLatency(speed.estimated.first_token_median_ms) }),
    },
    {
      label: t('adminUsage.kpiCost'),
      value: formatUsd(s?.cost),
      hint: perCallCost == null ? undefined : t('adminUsage.hintCost', { usd: perCallCost.toFixed(4) }),
    },
  ]
})

// PORTAL_V1 §8.6:管理端日明细表(复用 /admin/usage/daily)
// UNBIOCTIUM 批5 令⑧:用量明细板块**恒定最近 7 天窗**(窗口轨单源 detailRangeYmd,
// VANTAGE D1),不随筛选日期漂移;用户/模型/方向维仍随筛选器。
const detailRange = detailRangeYmd()
const detailFilters = computed(() => buildUsageFilters({
  username: filterUsername.value,
  model: filterModel.value,
  modelTier: filterTier.value || undefined,
  dateFrom: detailRange.from,
  dateTo: detailRange.to,
}))
const dailyHandle = useAsyncData(signal =>
  usageAdminApi.usageDaily({ ...detailFilters.value, direction: metricDirection.value }, signal))
const dailyRows = computed(() => [...(dailyHandle.data.value?.points ?? [])].reverse().slice(0, 14))

// PINNACLE_V1 D7·R5(业主要求⑦):全局用量页并入趋势三视图卡(与 KPI/明细同界;
// 取数与视图解耦 —— 切视图零重取)。
const usageView = ref<TrendView>('requests')
const timeseriesHandle = useAsyncData(signal => usageAdminApi.usageTimeseriesRange({
  granularity: 'day',
  direction: metricDirection.value,
  modelTier: filterTier.value || undefined,
  ...usageFiltersCamel({
    username: filterUsername.value,
    model: filterModel.value,
    dateFrom: filterFrom.value,
    dateTo: filterTo.value,
  }),
  signal,
}))
// WO-141 令⑨:分组轨(模型 Top5+其它)与单值轨并行取数,切视图零重取(SPECTRUM D5)
const groupedSeriesHandle = useAsyncData(async (signal) => {
  const data = await usageAdminApi.usageTimeseriesRange({
    granularity: 'day',
    direction: metricDirection.value,
    groupBy: 'model',
    modelTier: filterTier.value || undefined,
    ...usageFiltersCamel({
      username: filterUsername.value,
      model: filterModel.value,
      dateFrom: filterFrom.value,
      dateTo: filterTo.value,
    }),
    signal,
  })
  // 后端未返回分组形态(旧版/参数丢失)⇒ 响亮失败:空态不得伪装「区间无用量」。
  if (!('group_by' in data)) throw new Error('grouped usage series unavailable')
  return data.points
})
/** 成功率视图 = 单值双线;请求数/Token 视图 = 模型维(分组轨唯一数据源) */
const isGroupedView = computed(() => usageView.value !== 'successRate')
const trendPoints = computed(() => {
  // 分组视图不走单值轨(分组失败也不回退,见 groupError 叠加层)
  if (isGroupedView.value) return []
  const d = timeseriesHandle.data.value
  // 单值轨调用不返回分组形态;防御性收窄(分组点走 groupedSeriesHandle)
  return d && !('group_by' in d) ? d.points : []
})
const groupedPoints = computed(() => groupedSeriesHandle.data.value ?? [])
/** 模型维指标:Token 用量视图 = total_tokens,请求数视图 = calls */
const trendMetric = computed<ModelMetric>(() => (usageView.value === 'tokens' ? 'total_tokens' : 'calls'))
/** 令⑨:非成功率视图 = 模型维(前五 + 其它,六对象封顶;图例带图标置图表上方) */
const modelTrend = computed<ModelTrend | null>(() => {
  if (!isGroupedView.value || groupedPoints.value.length === 0) return null
  return buildModelTrend(groupedPoints.value, trendMetric.value)
})
const trendLoading = computed(() => (isGroupedView.value
  ? groupedSeriesHandle.phase.value === 'loading'
  : timeseriesHandle.phase.value === 'loading'))
/** 首载失败相(已有旧数据的后台刷新失败沿用静默刷新纪律) */
const groupError = computed(() => isGroupedView.value && groupedSeriesHandle.phase.value === 'error')
const trackError = computed(() => !isGroupedView.value && timeseriesHandle.phase.value === 'error')

const hasFilters = computed(() =>
  Boolean(filterModel.value || filterFrom.value || filterTo.value
    || filterUsername.value.trim() || filterSource.value || filterTier.value
    || filterDirection.value),
)

function reload() {
  void logsHandle.run()
  void summaryHandle.run()
  void sourcesHandle.run()
  void dailyHandle.run()
  // UNBIOCTIUM 批5 令⑧:速度/首字 KPI 与其它指标同随筛选器(纳入统一刷新)
  void speedHandle.run()
  // PINNACLE D7·R5:趋势取数与筛选同界(四路一致);WO-141 令⑨:分组轨同界
  void timeseriesHandle.run()
  void groupedSeriesHandle.run()
}

// 模型/日期/用户名筛选即时生效(防抖由既有 watch 语义承接:同步刷新)
watch([filterModel, filterFrom, filterTo, filterUsername, filterSource, filterDirection, filterTier], () => {
  page.value = 1
  reload()
})

function clearFilters() {
  usernameDraft.value = ''
  filterModel.value = ''
  // STRATUM_V1 D2(业主要求②,否决 VANTAGE VU-03「回落缺省一周窗」):清除 = 谓词归零,
  // **日期不设置**。挂载预填(`rangeDef`)与「清除」是两件事,后者不得偷偷留下窗口。
  // 旧否决理由「置空 = 全表扫性能坑」已被 APOGEE 索引 + rollup 双轨消解
  // (明细首页反向扫描 LIMIT 短路,实测 1.62ms);后端对无日期恒合法(range=None)。
  filterFrom.value = ''
  filterTo.value = ''
  filterUsername.value = ''
  filterSource.value = ''
  filterTier.value = ''
  filterDirection.value = ''
  page.value = 1
  reload()
}

const detail = ref<CallLogDto | null>(null)

function badgeOf(log: CallLogDto) {
  return callStatusBadge(log.status)
}


</script>

<template>
  <div class="flex flex-col gap-6">
    <PageHeader
      :title="t('adminUsage.title')"
    />

    <!-- UNPENTENNIUM D3(令③):页级筛选 = PageHeader 下 FilterBar 行(作用域
         跟随档;旧形态 = 六筛选器塞 PageHeader #actions,页头被拉长)。 -->
    <FilterBar>
          <!-- WO-141 令⑫:筛选器顺序 = 日期 → 模型 → 失败分诊 → 类型 → 方向 → 用户查询;
               首项文案 = 「全部模型」式(禁裸「全部」混淆)。模型档 = OSMIUM_V1 D8 的
               显式哨兵形态不变(内部谓词仍空串,`all` 只是呈现层哨兵)。 -->
          <DateRangePicker
            :from="filterFrom || null"
            :to="filterTo || null"
            :placeholder="t('logs.filterDateRange')"
            @update:from="(v) => (filterFrom = v ?? '')"
            @update:to="(v) => (filterTo = v ?? '')"
          />
          <!-- UNQUADQUADIUM 令①:与 BillingPage 同律(语义性禁用 = 数据源未就绪
               禁空选项可点;筛选器本体常驻,禁骨架/隐藏形态) -->
          <FilterSelect
            searchable
            :model-value="filterModel === '' ? 'all' : filterModel"
            :options="modelFilterOptions"
            :label="t('logs.filterModel')"
            :disabled="!vmsHandle.loadedOnce.value"
            testid="admin-usage-model-filter"
            @update:model-value="(v) => { filterModel = v === 'all' ? '' : v }"
          >
            <template #icon="{ option }">
              <ModelIcon
                v-if="option && option.value !== 'all'"
                :name="option.value"
                size="size-3.5"
              />
            </template>
          </FilterSelect>
          <!-- GALLIUM_V1 D5(业主令②):主责域筛选 —— 运维第一问「这是谁的错」
               从此可点选,不再靠 LIKE 错误文本猜;闭集六值。 -->
          <FilterSelect
            :model-value="filterSource === '' ? 'all' : filterSource"
            :options="sourceFilterOptions"
            :label="t('adminUsage.filterErrorSource')"
            testid="admin-usage-source-filter"
            width="w-full justify-between font-normal sm:w-32"
            @update:model-value="(v) => { filterSource = v === 'all' ? '' : v }"
          />
          <!-- WO-141 令⑫:类型筛选(模型档位三值闭集,与模型目录同词面) -->
          <FilterSelect
            :model-value="filterTier === '' ? 'all' : filterTier"
            :options="tierFilterOptions"
            :label="t('adminUsage.filterAllTiers')"
            testid="admin-usage-tier-filter"
            width="w-full justify-between font-normal sm:w-28"
            @update:model-value="(v) => { filterTier = v === 'all' ? '' : v }"
          />
          <!-- ZINC_V1 D2b（令②）:方向轴筛选 —— 三值,与行首已退役的方向件同源。 -->
          <FilterSelect
            :model-value="filterDirection === '' ? 'all' : filterDirection"
            :options="directionFilterOptions"
            :label="t('adminUsage.filterDirection')"
            testid="admin-usage-direction-filter"
            width="w-full justify-between font-normal sm:w-32"
            @update:model-value="(v) => { filterDirection = v === 'all' ? '' : v as 'consumed' | 'produced' | 'called' }"
          />
          <!-- 令①:搜索与清除留在筛选流内(不右推);清除走 #reset,与搜索相邻。 -->
          <SearchInput
            v-model="usernameDraft"
            width="w-full sm:w-36"
            testid="admin-usage-username"
            :placeholder="t('adminUsage.filterUsernamePlaceholder')"
            @update:model-value="commitUsername()"
          />
          <template #reset>
            <Button
              v-if="hasFilters"
              variant="ghost"
              data-testid="admin-usage-clear-filters"
              @click="clearFilters"
            >
              <MorphIcon :icon="FilterX" reducedMotion="user" data-icon="inline-start" />
              {{ t('common.clearFilters') }}
            </Button>
          </template>
    </FilterBar>

    <!-- UNTRITRIUM 批3 C1（WO-131 T2 令②）：内容 Tab 化；筛选区留 PageHeader
         **全局生效**（六路取数与 reload 零改动）；Tab 身份 = useTabView（本地先行 +
         `?view=` 镜像,THORIUM D3 形态）。
         UNTRITRIUM 批3U（追加令③/Q8 改判）：两 Tab 总览/记录；日明细降为总览末板块；
         总览板块间距 = `flex flex-col gap-4`（全站总览页同款）。
         移入 Tab 的区块保持原缩进（vue/html-indent 不启用；零 whitespace churn）。 -->
    <Tabs v-model="tab">
      <TabsList class="h-auto! flex-wrap gap-1">
        <TabsTrigger class="h-9!" value="overview" data-testid="usage-tab-overview">
          {{ t('adminUsage.tabOverview') }}
        </TabsTrigger>
        <TabsTrigger class="h-9!" value="logs" data-testid="usage-tab-logs">
          {{ t('adminUsage.tabLogs') }}
        </TabsTrigger>
      </TabsList>

      <!-- ── Tab 总览:KPI 板块 + 失败分诊卡 + 趋势三视图 + 日明细(批3U/Q8) ───────── -->
      <TabsContent value="overview">
      <div class="flex flex-col gap-4">

    <!-- CRAFT_V1 D10: 常驻渲染 + 刷新 overlay;骨架仅首载 -->
    <div class="relative">
      <!-- MENDELEVIUM_V1 D4(令⑦):KPI 板块 = summary ∧ speed 双源合取骨架
           (速度/首字两卡旧形先「—」后补数 = 同板块两段式)。 -->
      <StatCards
        :items="kpis"
        :loading="summaryHandle.phase.value === 'loading' || !speedHandle.loadedOnce.value"
        :skeleton-count="kpis.length"
      />
      <LoadingOverlay :active="summaryHandle.loadedOnce.value && summaryHandle.loading.value" />
    </div>

    <!-- GALLIUM_V1 D6(AC-13):失败分诊卡 —— 六值恒六行含零值行(V151);
         unattributed = 045 前存量失败(不可回填,R-07);protection_rejected =
         保护性拒绝合计(D10/ADR-G2:M-P 扣除量的可见性位,扣除不得成隐账)。 -->
    <Card>
      <CardHeader>
        <CardTitle>{{ t('adminUsage.triageTitle') }}</CardTitle>
        <CardAction>
          <Badge variant="outline" data-testid="usage-metric-direction">{{ t(metricDirection === 'produced' ? 'billing.directionProduced' : metricDirection === 'called' ? 'billing.directionCalled' : 'billing.directionConsumed') }}</Badge>
        </CardAction>
      </CardHeader>
      <CardContent class="relative flex flex-col gap-2">
        <div
          v-if="sourcesHandle.phase.value === 'loading'"
          class="flex gap-2"
        >
          <Skeleton
            v-for="i in 6"
            :key="i"
            class="h-6 w-28"
          />
        </div>
        <template v-else>
          <div class="flex flex-wrap gap-2">
            <Badge
              v-for="row in sourcesHandle.data.value?.sources ?? []"
              :key="row.source"
              :variant="errorSourceBadge(row.source)?.variant ?? 'secondary'"
              :class="errorSourceBadge(row.source)?.class"
            >
              {{ errorSourceBadge(row.source)?.label ?? row.source }} · {{ formatNumber(row.calls) }}
            </Badge>
          </div>
          <div class="text-muted-foreground text-xs">
            {{ t('adminUsage.triageUnattributed') }}: {{ formatNumber(sourcesHandle.data.value?.unattributed ?? 0) }}
            ·
            {{ t('adminUsage.triageProtection') }}: {{ formatNumber(sourcesHandle.data.value?.protection_rejected ?? 0) }}
            ·
            <!-- UNTRITRIUM 批4(令⑪):计费扣除并列可见(此前 provider_billing 仅 API 层,呈现缺位) -->
            {{ t('adminUsage.triageBilling') }}: {{ formatNumber(sourcesHandle.data.value?.provider_billing ?? 0) }}
          </div>
        </template>
        <LoadingOverlay :active="sourcesHandle.loadedOnce.value && sourcesHandle.loading.value" />
      </CardContent>
    </Card>

    <!-- PINNACLE_V1 D7·R5(业主要求⑦):趋势三视图(请求数 / 成功率双线 / Token 三线);
         卡壳 = `ChartCard` 单源(SILICON_V1 D10.4;旧形态本页自写一份卡装配) -->
    <ChartCard :title="t('usageHub.trendTitle')">
      <template #action>
        <div class="flex flex-wrap items-center justify-end gap-2">
          <ToggleGroup
            type="single"
            size="sm"
            class="gap-1"
            :model-value="usageView"
            @update:model-value="(v) => { if (v) usageView = v as TrendView }"
          >
            <ToggleGroupItem
              v-for="opt in (['requests', 'successRate', 'tokens'] as TrendView[])"
              :key="opt"
              :value="opt"
              :data-testid="`admin-usage-view-${opt}`"
              class="px-2.5 py-1 text-xs"
            >
              {{ t(TREND_VIEW_LABEL[opt]) }}
            </ToggleGroupItem>
          </ToggleGroup>
        </div>
      </template>
      <!-- MENDELEVIUM_V1 D4(令⑦):趋势卡就绪分相(对齐门户 UsageTrendPanel:
           首载骨架与图表同高,零位移)。WO-141 令⑨:分组轨同相。 -->
      <div
        v-if="trendLoading"
        class="flex items-center"
        data-testid="admin-usage-trend-skeleton"
      >
        <Skeleton class="h-64 w-full" />
      </div>
      <template v-else>
        <div class="relative">
          <!-- WO-141 令⑨:模型图例(色点 + 模型图标 + 模型名,单模型也指名) -->
          <ModelTrendLegend
            v-if="isGroupedView && modelTrend"
            :items="modelTrend.series.map(s => ({ key: s.key, label: s.modelLabel ?? s.key, color: s.color, model: s.key }))"
            class="mb-1"
          />
          <TrendSeriesLegend
            v-else-if="!isGroupedView && TREND_VIEWS[usageView].length > 1"
            :series="TREND_VIEWS[usageView]"
            class="mb-1"
          />
          <TrendChart
            :points="trendPoints"
            :view="usageView"
            granularity="day"
            :series="isGroupedView ? (modelTrend?.series ?? []) : undefined"
            :rows="isGroupedView ? (modelTrend?.rows ?? []) : undefined"
          />
          <!-- 分组失败 = 显式错误叠加(禁止用单值轨伪装成正常图表) -->
          <div
            v-if="groupError || trackError"
            class="absolute inset-0 z-10 flex items-center justify-center text-sm text-muted-foreground"
            role="alert"
          >
            {{ t('common.loadingError') }}
          </div>
          <div
            v-else-if="(isGroupedView && !modelTrend) || (!isGroupedView && trendPoints.length === 0)"
            class="absolute inset-0 z-10 flex items-center justify-center text-sm text-muted-foreground"
          >
            {{ t('usageKpi.empty') }}
          </div>
        </div>
      </template>
    </ChartCard>

      <!-- ── 日明细板块(批3U/Q8:自独立 Tab 降为总览末板块;窗口轨单源 detailRangeYmd)── -->
    <Card>
      <CardHeader>
        <CardTitle>{{ t('usageKpi.dailyTitle') }}</CardTitle>
      </CardHeader>
      <CardContent>
        <!-- DUBNIUM_V1 D7(令⑩):用量明细 = 共享件 `UsageDailyTable`(与用量总览
             同一实现;近 14 天倒序窗口归宿主取数,随筛选联动语义原样)。 -->
        <UsageDailyTable
          :rows="dailyRows"
          :loading="dailyHandle.phase.value === 'loading'"
          :loaded-once="dailyHandle.loadedOnce.value"
          :error="!!dailyHandle.error.value && dailyHandle.data.value === null"
          test-id="admin-usage-detail"
        />
</CardContent>
    </Card>
    </div>
      </TabsContent>

      <!-- ── Tab 记录:台账卡(ModelCallsCard+PagerBar)+ 详情 Dialog ──────────────── -->
      <TabsContent value="logs">

    <Card>
      <!-- OBSIDIAN_V2 D6(要求⑧):页题单源 = PageHeader(趋势/日明细卡的板块标题保留) -->
      <CardContent>
        <!-- CRAFT_V1 D10: 常驻渲染 + 刷新 overlay;骨架仅首载 -->
        <div class="relative">
          <!-- THORIUM D7(令⑦):调用日志表体上收 `ModelCallsCard`(与账单页同源唯一实现);
               指标列 = 用户(用户名上/Key 名下,UserKeyCell;令⑦原文)。行点击 = 用户维深链。 -->
          <ModelCallsCard
            :logs="rows"
            empty-key="adminUsage.empty"
            :loading="logsHandle.loading.value"
            :loaded-once="logsHandle.loadedOnce.value"
            :error="Boolean(logsHandle.error.value) && logsHandle.data.value === null"
            @row-click="openDetail"
          />
          <PagerBar
            class="mt-4"
            :page="page"
            :page-size="pageSize"
            :total="total"
            @update:page="(p: number) => { page = p; reload() }"
            @update:page-size="(s: number) => { pageSize = s; page = 1; reload() }"
          />
        </div>
      </CardContent>
    </Card>

    <Dialog
      :open="detail !== null"
      @update:open="(v: boolean) => { if (!v) detail = null }"
    >
      <DialogContent :class="DIALOG_WIDTH.md">
        <DialogHeader>
          <DialogTitle>{{ t('logs.detailTitle') }}</DialogTitle>
          <DialogDescription>
            {{ detail ? formatDateTime(detail.created_at) : '' }}
          </DialogDescription>
        </DialogHeader>
        <!-- STRATUM_V1 D3(业主要求③,否决 OBSIDIAN_V2 D6「弹窗只留行内没有的」):
             详情弹窗 = 该行的**完整信息面**。取值轨全部复用现成件(TOKEN_SERIES 名与
             取值器 / formatNumber / formatUsd / formatLatency / callStatusBadge),
             禁在框内另写第二份格式化(违反 V21「一指标一名一值一源」)。
             LUMEN D8/V28:一律 KvRow 成对(标签左、值右,窄屏不挤压)。 -->
        <div
          v-if="detail"
          class="flex flex-col gap-2 text-sm"
        >
          <!-- GERMANIUM_V1 D3(V158,业主令①):取值按类型成组、组序唯一由
               `lib/metrics.ts::DETAIL_GROUP_ORDER` 决定。原形态 16 枚 KvRow 平铺,
               时效与计量彼此不相邻 = 读的人自己归类。 -->
          <KvGroup :label="t(DETAIL_GROUP_LABEL.identity)" />
          <KvRow :label="t('metrics.time')">
            <span class="tabular-nums">{{ formatDateTime(detail.created_at) }}</span>
          </KvRow>
          <KvRow :label="t('adminUsage.columnUser')">
            <TruncatedText :text="detail.username ?? EMPTY_VALUE" />
          </KvRow>
          <KvRow :label="t('adminUsage.columnModel')">
            <span class="flex items-center gap-1.5">
              <ModelIcon
                class="shrink-0"
                :name="detail.virtual_model_name"
                :label="detail.virtual_model_name ?? undefined"
                size="size-4"
              />
              <TruncatedText :text="detail.virtual_model_name ?? EMPTY_VALUE" />
            </span>
          </KvRow>
          <KvGroup :label="t(DETAIL_GROUP_LABEL.attribution)" />
          <KvRow :label="t('adminUsage.columnUpstreamModel')">
            <!-- XENON_V1 D12/V260:上游模型身份处必挂 ModelIcon(与表格行同律) -->
            <span class="inline-flex min-w-0 items-center gap-1.5">
              <ModelIcon
                :name="detail.physical_model_name"
                :model-vendor-key="detail.model_vendor"
                size="size-3.5"
              />
              <TruncatedText
                class="font-mono text-xs"
                :text="detail.physical_model_name ?? EMPTY_VALUE"
              />
            </span>
          </KvRow>
          <KvRow :label="t('adminUsage.columnVendor')">
            <!-- THALLIUM_V1 D6.1(V248):提供商身份处必挂 DriverIcon —— 键 = 行级
                 channel_vendor_icon(manifest 声明经 /admin/usage/logs 注入;null =
                 无声明不渲染,V238);slug 恒同现。 -->
            <span class="flex items-center gap-1.5">
              <DriverIcon
                class="shrink-0"
                :icon-key="detail.channel_vendor_icon ?? null"
                :label="detail.channel_slug ?? undefined"
                size="size-4"
              />
              <TruncatedText :text="detail.channel_slug ?? EMPTY_VALUE" />
            </span>
          </KvRow>
          <KvRow :label="t('adminUsage.columnCredential')">
            <TruncatedText :text="detail.credential_label ?? EMPTY_VALUE" />
          </KvRow>
          <KvRow :label="t('keys.title')">
            <TruncatedText :text="detail.api_key_name || EMPTY_VALUE" />
          </KvRow>
          <!-- CADMIUM_V1 R4 三事实仍在册(码 / 主责域 / 上游状态);GALLIUM D5 的
               「尝试轨迹」与「上游自报模型」两行按业主令① 退役(列已 DROP)。 -->
          <KvRow
            v-if="detail.status === 'error'"
            :label="t('adminUsage.detailUpstreamStatus')"
          >
            <span class="tabular-nums">{{ detail.upstream_status ?? EMPTY_VALUE }}</span>
          </KvRow>
          <KvGroup :label="t(DETAIL_GROUP_LABEL.metering)" />
          <KvRow
            v-for="s in TOKEN_SERIES"
            :key="s.key"
            :label="t(s.label)"
          >
            <span class="tabular-nums">{{ formatNumber(s.value(detail)) }}</span>
          </KvRow>
          <KvGroup :label="t(DETAIL_GROUP_LABEL.timing)" />
          <KvRow :label="t('metrics.latency')">
            <span class="tabular-nums">{{ formatLatency(detail.latency_ms) }}</span>
          </KvRow>
          <KvRow :label="t('billing.columnTtft')">
            <span class="tabular-nums">{{ formatLatency(detail.ttft_ms) }}</span>
          </KvRow>
          <KvRow :label="t('metrics.duration')">
            <span class="tabular-nums">{{ formatLatency(detail.duration_ms) }}</span>
          </KvRow>
          <KvGroup :label="t(DETAIL_GROUP_LABEL.cost)" />
          <!-- BERKELIUM D3(令②):弹层语境 = kv 档(V28/V33 键左值右;cell 档只属表格格内) -->
          <AmountPair
            layout="kv"
            :mode="amountModeOf(detail)"
            :primary="detail.list"
            :secondary="detail.record_type === 'production' ? (detail.received ?? null) : (detail.paid ?? null)"
          />
          <KvRow :label="t('billing.recordType')">
            <Badge variant="outline" data-testid="detail-record-type">{{ t(directionKeyOf(detail)) }}</Badge>
          </KvRow>
          <KvRow :label="t('billing.multiplier')">
            <span class="tabular-nums">{{ detail.multiplier }}×</span>
          </KvRow>
          <KvRow :label="t('billing.counterparty')">
            <span>{{ t('billing.counterpartyPlatform') }}</span>
          </KvRow>
          <KvRow :label="t('billing.settlementStatus')">
            <Badge :variant="settlementStatusBadge(detail.settlement_status).variant" :class="settlementStatusBadge(detail.settlement_status).class" data-testid="detail-settlement-status">{{ settlementStatusBadge(detail.settlement_status).label }}</Badge>
          </KvRow>
          <KvRow v-if="(detail.unbilled ?? 0) > 0" :label="t('billing.unbilled')">
            <span class="tabular-nums text-warning-foreground">{{ formatUsd(detail.unbilled) }}</span>
          </KvRow>
          <!-- MOSCOVIUM_V1 D5(令①):撮合轨迹(重匹配证据;管理面同用户面词面) -->
          <template v-if="matchTrail && matchTrail.attempts.length > 0">
            <KvGroup :label="t('billing.matchTrail')" />
            <KvRow
              v-for="a in matchTrail.attempts"
              :key="a.attempt_no"
              :label="t('billing.matchAttempt', { n: a.attempt_no })"
              :data-testid="`detail-match-attempt-${a.attempt_no}`"
            >
              <span class="tabular-nums">
                {{ a.outcome === 'matched'
                  ? t('metrics.callStatus.ok')
                  : (a.upstream_status != null ? `HTTP ${a.upstream_status}` : t('metrics.callStatus.failed')) }}
                <template v-if="a.elapsed_ms != null"> · {{ formatLatency(a.elapsed_ms) }}</template>
              </span>
            </KvRow>
          </template>
          <KvGroup :label="t(DETAIL_GROUP_LABEL.quality)" />
          <!-- PROMETHIUM_V1 D1:主责域从台账列退居明细(令④列闭集),全集口径(V33)不丢 -->
          <KvRow :label="t('adminUsage.columnErrorSource')">
            <template v-if="detail.error_source || detail.error_code">
              <Badge
                v-if="errorSourceBadge(detail.error_source)"
                :variant="errorSourceBadge(detail.error_source)!.variant"
                :class="errorSourceBadge(detail.error_source)!.class"
              >
                {{ errorSourceBadge(detail.error_source)!.label }}
              </Badge>
              <span
                v-if="detail.error_code"
                class="truncate font-mono text-xs text-muted-foreground"
              >{{ detail.error_code }}</span>
            </template>
            <span
              v-else
              class="text-muted-foreground"
            >{{ EMPTY_VALUE }}</span>
          </KvRow>
          <KvRow :label="t('metrics.status')">
            <Badge
              :variant="badgeOf(detail).variant"
              :class="badgeOf(detail).class"
            >
              {{ badgeOf(detail).label }}
            </Badge>
          </KvRow>
          <KvRow
            v-if="detail.error_message"
            :label="t('logs.detailError')"
          >
            <!-- THULIUM_V1 令②(业主 2026-10-13):上游透传的错误串必须**行内标注**
                 —— 否则管理员无法分辨该文本是上游原样返回还是网关自产;判据 =
                 `error_source === 'upstream'`(六值闭集单源,后端 GatewayError)。
                 徽标走 destructive 语义令牌(与主责域「上游」徽标同色同源)。 -->
            <span class="flex min-w-0 flex-wrap items-center gap-1.5">
              <Badge
                v-if="detail.error_source === 'upstream'"
                variant="destructive"
                class="shrink-0"
                :data-testid="`error-upstream-passthrough-${detail.id}`"
              >
                {{ t('adminUsage.upstreamPassthrough') }}
              </Badge>
              <!-- IRIDIUM D6(业主要求⑥):上游错误串含 URL/token 等不可断 token,
                   裸 span 作 flex 子项缺省 `min-width:auto` ⇒ 撑宽单轨 = 整框横滑。
                   详情弹窗按 V33 必须是「域内全集」⇒ 换行呈现全文(不省略)。 -->
              <span class="min-w-0 break-words text-destructive">{{ detail.error_message }}</span>
            </span>
          </KvRow>
          <!-- HYDRARGYUM_V1 D7b(第七十次业主令③ / 审计 V-016):上游错误**原文**。
               分工:上一行 = 客户端语义位(平台渲染后的模板串),本行 = 事实位
               (上游原话,完整不截断)—— 管理员据此与上游对账。
               域内全集 ⇒ 换行 + 限高滚动呈现全文,不做省略(V33 详情弹窗律)。 -->
          <KvRow
            v-if="detail.upstream_detail"
            :label="t('logs.detailUpstreamDetail')"
          >
            <pre
              class="max-h-48 w-full min-w-0 overflow-auto whitespace-pre-wrap break-all rounded-md bg-muted p-2 text-left font-mono text-xs text-foreground"
              :data-testid="`error-upstream-detail-${detail.id}`"
            >{{ detail.upstream_detail }}</pre>
          </KvRow>
          <KvGroup :label="t(DETAIL_GROUP_LABEL.context)" />
          <KvRow :label="t('adminUsage.columnClientIp')">
            <TruncatedText
              class="font-mono text-xs"
              :text="detail.client_ip || EMPTY_VALUE"
            />
          </KvRow>
          <!-- GERMANIUM_V1 D1(V156,业主令①):「用什么发的」与「上游那次的单号」。
               两者都是排障时要粘给别人的值 ⇒ 复制必经 CopyButton(V118 载体律)。 -->
          <KvRow :label="t('metrics.userAgent')">
            <TruncatedText
              class="font-mono text-xs"
              :text="detail.user_agent || EMPTY_VALUE"
            />
          </KvRow>
          <KvRow :label="t('logs.detailRequestId')">
            <span class="flex min-w-0 items-center justify-end gap-1">
              <TruncatedText
                class="min-w-0 break-all font-mono text-xs"
                :text="detail.request_id"
              />
              <CopyButton
                :text="detail.request_id"
                size="icon-xs"
                variant="ghost"
                :label-key="t('logs.copyRequestId')"
                test-id="copy-request-id"
              />
            </span>
          </KvRow>
          <KvRow :label="t('metrics.upstreamRequestId')">
            <span class="flex min-w-0 items-center justify-end gap-1">
              <TruncatedText
                class="min-w-0 break-all font-mono text-xs"
                :text="detail.upstream_request_id ?? EMPTY_VALUE"
              />
              <CopyButton
                v-if="detail.upstream_request_id"
                :text="detail.upstream_request_id"
                size="icon-xs"
                variant="ghost"
                :label-key="t('logs.copyRequestId')"
                test-id="copy-upstream-request-id"
              />
            </span>
          </KvRow>
          <!-- 批3R(Q7):端点指标双行 —— 入站 = 平台协议路径,出站 = 上游路径真值
               (base_url 语义退役,商业机密)。 -->
          <KvRow :label="t('metrics.inbound')">
            <span class="min-w-0">
              <TruncatedText
                class="min-w-0 break-all font-mono text-xs"
                :text="detail.request_path || EMPTY_VALUE"
              />
            </span>
          </KvRow>
          <KvRow :label="t('metrics.outbound')">
            <span class="min-w-0">
              <TruncatedText
                class="min-w-0 break-all font-mono text-xs"
                :text="detail.upstream_endpoint || EMPTY_VALUE"
              />
            </span>
          </KvRow>
          <KvRow :label="t('metrics.stream')">
            <span class="text-xs tabular-nums">{{
              detail.stream == null
                ? EMPTY_VALUE
                : detail.stream
                  ? t('metrics.streamOn')
                  : t('metrics.streamOff')
            }}</span>
          </KvRow>
          <KvRow :label="t('metrics.reasoningEffort')">
            <span class="text-xs tabular-nums">{{ detail.reasoning_effort ?? EMPTY_VALUE }}</span>
          </KvRow>
        </div>
      </DialogContent>
    </Dialog>
      </TabsContent>
    </Tabs>
  </div>
</template>
